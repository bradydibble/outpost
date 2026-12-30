use std::{fs, io::ErrorKind, path::Path};

#[derive(Clone, Debug, PartialEq)]
pub struct AudioState {
    pub percent: u8,
    pub muted: bool,
}

impl AudioState {
    pub fn icon_name(&self) -> &'static str {
        if self.muted {
            "outpost-audio-volume-muted-symbolic"
        } else {
            match self.percent {
                0 => "outpost-audio-volume-zero-symbolic",
                1..=33 => "outpost-audio-volume-low-symbolic",
                34..=66 => "outpost-audio-volume-medium-symbolic",
                _ => "outpost-audio-volume-high-symbolic",
            }
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BatteryState {
    Present {
        percent: u8,
        status: String,
        /// Whether a charger is connected. `None` if the kernel does not tell.
        charger: Option<bool>,
        health: Option<u8>,
        cycles: Option<u32>,
    },
    NotPresent,
}

impl BatteryState {
    pub fn icon_name(&self) -> String {
        match self {
            Self::NotPresent => "outpost-ac-adapter-symbolic".into(),
            Self::Present {
                percent, status, ..
            } => {
                let charging = self.plugged_in() == Some(true);
                // Without a word about the charger, "Full" is the only sign of one.
                let unknown = self.plugged_in().is_none() && status == "Full";
                if unknown || (charging && self.is_full()) {
                    return "outpost-battery-level-100-charged-symbolic".into();
                }
                // Outline charging levels share the same geometry as the full-charge icon.
                let level = (percent.min(&100) / 10 * 10).min(if charging { 90 } else { 100 });
                format!(
                    "outpost-battery-level-{level}{}-symbolic",
                    if charging { "-charging" } else { "" }
                )
            }
        }
    }

    pub fn tooltip(&self) -> String {
        match self {
            Self::NotPresent => "External power · No battery".into(),
            Self::Present { percent, .. } => format!("Battery · {percent}% · {}", self.detail()),
        }
    }

    /// The status "Full" is not enough: firmware also reports it at a charge limit.
    fn is_full(&self) -> bool {
        matches!(self, Self::Present { percent, status, .. }
            if *percent >= 100 && status != "Charging")
    }

    /// `None` if neither the charger nor the battery status tells.
    fn plugged_in(&self) -> Option<bool> {
        match self {
            Self::NotPresent => Some(true),
            Self::Present {
                status, charger, ..
            } => match status.as_str() {
                // Some firmware does not report a USB-C charger, but only a
                // connected one can charge the battery.
                "Charging" => Some(true),
                "Discharging" => *charger,
                // For the same reason, no charger online proves nothing here.
                _ => charger.filter(|online| *online),
            },
        }
    }

    /// The power source in words. The status alone does not name it: firmware
    /// reports a battery that rests on the charger as "Not charging", "Full" or
    /// for a while "Discharging".
    pub fn detail(&self) -> String {
        let Self::Present {
            status, charger, ..
        } = self
        else {
            return "This computer is using external power".into();
        };
        match (self.plugged_in(), status.as_str()) {
            (None, _) => status.clone(),
            _ if charger.is_none() => status.clone(),
            (Some(true), "Discharging") => "Plugged in, using battery".into(),
            (Some(true), _) if self.is_full() => "Plugged in, fully charged".into(),
            (Some(true), "Charging") => "Plugged in, charging".into(),
            (Some(true), "Not charging" | "Full") => "Plugged in, not charging".into(),
            (Some(true), _) => "Plugged in".into(),
            _ => "On battery power".into(),
        }
    }

    /// "Health 83% · 213 cycles", or `None` if the kernel does not tell the health.
    pub fn health_text(&self) -> Option<String> {
        let Self::Present {
            health: Some(health),
            cycles,
            ..
        } = self
        else {
            return None;
        };
        let cycles = match cycles {
            Some(1) => " · 1 cycle".into(),
            Some(count) => format!(" · {count} cycles"),
            None => String::new(),
        };
        Some(format!("Health {health}%{cycles}"))
    }
}

pub fn parse_audio_state(output: &str) -> Option<AudioState> {
    let line = output.lines().find(|line| line.contains("Volume:"))?;
    let fraction = line.split_whitespace().nth(1)?.parse::<f64>().ok()?;
    Some(AudioState {
        percent: (fraction.clamp(0.0, 1.5) * 100.0).round() as u8,
        muted: line.contains("[MUTED]"),
    })
}

/// Whether one of the chargers in `root` supplies power. `None` without any, or
/// if none is known to and one supply cannot be read.
fn charger_online(root: &Path) -> Option<bool> {
    let read = |path: &Path, name| {
        fs::read_to_string(path.join(name)).map_or_else(|_| String::new(), |v| v.trim().to_owned())
    };
    fs::read_dir(root)
        .ok()?
        .filter_map(|entry| {
            let Ok(entry) = entry else {
                return Some(None);
            };
            let path = entry.path();
            let kind = read(&path, "type");
            if kind.is_empty() {
                return Some(None);
            }
            // "Mains", "Wireless" and several names that begin with "USB".
            let charger = kind == "Mains" || kind == "Wireless" || kind.starts_with("USB");
            if !charger {
                return None;
            }
            match fs::read_to_string(path.join("scope")) {
                Ok(scope) if scope.trim() == "Device" => return None,
                Ok(scope) if scope.trim() == "System" => {}
                // Without the file it is the system. Another value does not tell.
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                _ => return Some(None),
            }
            Some(match read(&path, "online").as_str() {
                "0" => Some(false),
                // USB chargers with a variable voltage report 2.
                "1" | "2" => Some(true),
                _ => None,
            })
        })
        .reduce(|one, other| match (one, other) {
            (Some(true), _) | (_, Some(true)) => Some(true),
            (Some(false), Some(false)) => Some(false),
            _ => None,
        })
        .flatten()
}

fn read_supply_number(path: &Path, name: &str) -> Option<u64> {
    fs::read_to_string(path.join(name))
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()
}

/// The full charge as a share of the design capacity. Drivers report it in µWh
/// (energy) or in µAh (charge).
fn read_health(path: &Path) -> Option<u8> {
    let (full, design) = read_supply_number(path, "energy_full")
        .zip(read_supply_number(path, "energy_full_design"))
        .or_else(|| {
            read_supply_number(path, "charge_full")
                .zip(read_supply_number(path, "charge_full_design"))
        })?;
    (design > 0).then(|| (full.saturating_mul(100) / design).min(100) as u8)
}

pub fn read_battery_state(root: &Path) -> Result<BatteryState, String> {
    let entries = fs::read_dir(root).map_err(|error| error.to_string())?;
    for entry in entries {
        let path = entry.map_err(|error| error.to_string())?.path();
        let kind = fs::read_to_string(path.join("type")).unwrap_or_default();
        if kind.trim() != "Battery" {
            continue;
        }
        // Peripheral (stylus, mouse, headset) batteries do not power the system.
        // Older system drivers may omit scope; retain those as candidates.
        if fs::read_to_string(path.join("scope"))
            .ok()
            .is_some_and(|scope| scope.trim() == "Device")
        {
            continue;
        }
        let present = fs::read_to_string(path.join("present"))
            .unwrap_or_else(|_| "1".to_owned())
            .trim()
            == "1";
        if !present {
            continue;
        }
        let percent = fs::read_to_string(path.join("capacity"))
            .map_err(|error| error.to_string())?
            .trim()
            .parse::<u8>()
            .map_err(|error| error.to_string())?
            .min(100);
        let status = fs::read_to_string(path.join("status"))
            .unwrap_or_else(|_| "Unknown".to_owned())
            .trim()
            .to_owned();
        let health = read_health(&path);
        // Drivers write 0 when the battery does not count its cycles.
        let cycles = read_supply_number(&path, "cycle_count")
            .filter(|count| *count > 0)
            .and_then(|count| u32::try_from(count).ok());
        return Ok(BatteryState::Present {
            percent,
            status,
            charger: charger_online(root),
            health,
            cycles,
        });
    }
    Ok(BatteryState::NotPresent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_icons_follow_charge_level_and_power_state() {
        for percent in 0..=100 {
            for status in ["Discharging", "Charging", "Not charging", "Full"] {
                let state = BatteryState::Present {
                    percent,
                    status: status.into(),
                    charger: None,
                    health: None,
                    cycles: None,
                };
                let expected = if status == "Full" {
                    "outpost-battery-level-100-charged-symbolic".into()
                } else if status == "Charging" {
                    format!(
                        "outpost-battery-level-{}-charging-symbolic",
                        (percent / 10 * 10).min(90)
                    )
                } else {
                    format!("outpost-battery-level-{}-symbolic", percent / 10 * 10)
                };
                assert_eq!(state.icon_name(), expected);
                assert!(state.tooltip().contains(&format!("{percent}%")));
                assert!(state.tooltip().contains(status));
            }
        }
        assert_eq!(
            BatteryState::NotPresent.icon_name(),
            "outpost-ac-adapter-symbolic"
        );
        assert_eq!(
            BatteryState::NotPresent.tooltip(),
            "External power · No battery"
        );
    }

    /// A power supply directory of its own, removed again when the test ends.
    struct Supplies(std::path::PathBuf);

    impl Supplies {
        fn new(name: &str, battery: (u8, &str)) -> Self {
            let root = std::env::temp_dir().join(format!("outpost-{name}-{}", std::process::id()));
            // Fails when the directory exists, so the end never deletes another one.
            fs::create_dir(&root).unwrap();
            let supplies = Self(root);
            let capacity = battery.0.to_string();
            supplies.set(
                "BAT0",
                &[
                    ("type", "Battery"),
                    ("capacity", &capacity),
                    ("status", battery.1),
                ],
            );
            supplies
        }

        fn set(&self, name: &str, values: &[(&str, &str)]) {
            fs::create_dir_all(self.0.join(name)).unwrap();
            for (file, value) in values {
                fs::write(self.0.join(name).join(file), format!("{value}\n")).unwrap();
            }
        }
    }

    impl Drop for Supplies {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn icon_and_words_name_the_power_source() {
        let supplies = Supplies::new("power-source", (0, "Unknown"));
        for (percent, status, online, icon, detail) in [
            (
                100,
                "Not charging",
                "1",
                "100-charged",
                "Plugged in, fully charged",
            ),
            (
                100,
                "Discharging",
                "1",
                "100-charged",
                "Plugged in, using battery",
            ),
            (100, "Full", "1", "100-charged", "Plugged in, fully charged"),
            (100, "Charging", "1", "90-charging", "Plugged in, charging"),
            (
                85,
                "Not charging",
                "1",
                "80-charging",
                "Plugged in, not charging",
            ),
            (
                85,
                "Discharging",
                "1",
                "80-charging",
                "Plugged in, using battery",
            ),
            (85, "Charging", "1", "80-charging", "Plugged in, charging"),
            (85, "Unknown", "1", "80-charging", "Plugged in"),
            // "Full" at a charge limit.
            (99, "Full", "1", "90-charging", "Plugged in, not charging"),
            (85, "Full", "1", "80-charging", "Plugged in, not charging"),
            // A charger that the firmware does not report.
            (85, "Charging", "0", "80-charging", "Plugged in, charging"),
            (85, "Discharging", "0", "80", "On battery power"),
            // Only "Discharging" proves battery power. The rest stays as before.
            (85, "Not charging", "0", "80", "Not charging"),
            (100, "Full", "0", "100-charged", "Full"),
            (85, "Full", "0", "100-charged", "Full"),
            (85, "Unknown", "0", "80", "Unknown"),
            // No readable charger: the status has to do, as before.
            (100, "Full", "", "100-charged", "Full"),
            (85, "Not charging", "", "80", "Not charging"),
            (85, "Discharging", "", "80", "Discharging"),
            (85, "Charging", "", "80-charging", "Charging"),
            (85, "Unknown", "", "80", "Unknown"),
        ] {
            supplies.set("AC", &[("type", "Mains"), ("online", online)]);
            let capacity = percent.to_string();
            supplies.set("BAT0", &[("capacity", &capacity), ("status", status)]);
            let state = read_battery_state(&supplies.0).unwrap();
            let case = format!("{percent} {status} {online}");
            let icon = format!("outpost-battery-level-{icon}-symbolic");
            assert_eq!(state.icon_name(), icon, "{case}");
            assert_eq!(state.detail(), detail, "{case}");
        }
    }

    #[test]
    fn chargers_count_and_other_supplies_do_not() {
        let supplies = Supplies::new("chargers", (85, "Not charging"));
        assert_eq!(charger_online(&supplies.0), None);
        supplies.set(
            "mouse",
            &[("type", "USB"), ("scope", "Device"), ("online", "1")],
        );
        supplies.set("ups", &[("type", "UPS"), ("online", "1")]);
        assert_eq!(charger_online(&supplies.0), None);
        supplies.set("AC", &[("type", "Mains"), ("online", "0")]);
        assert_eq!(charger_online(&supplies.0), Some(false));
        for (kind, online) in [
            ("USB", "1"),
            ("USB", "2"),
            ("USB_PD", "1"),
            ("Wireless", "1"),
        ] {
            supplies.set("port", &[("type", kind), ("online", online)]);
            assert_eq!(charger_online(&supplies.0), Some(true), "{kind} {online}");
        }
        supplies.set("port", &[("type", "USB"), ("online", "0")]);
        assert_eq!(charger_online(&supplies.0), Some(false));
        // One of two chargers cannot be read, or it is not known what it is.
        for (file, value) in [("online", "broken"), ("type", "")] {
            supplies.set("AC", &[("online", "0")]);
            supplies.set("port", &[("type", "USB"), ("online", "0")]);
            supplies.set("port", &[(file, value)]);
            assert_eq!(charger_online(&supplies.0), None, "{file}");
            supplies.set("AC", &[("online", "1")]);
            assert_eq!(charger_online(&supplies.0), Some(true), "{file}");
        }
        // It is not known whether the port powers the computer or a mouse.
        supplies.set("AC", &[("online", "0")]);
        for (scope, expected) in [
            ("System", Some(true)),
            ("Unknown", None),
            ("", None),
            ("Device", Some(false)),
        ] {
            supplies.set(
                "port",
                &[("type", "USB"), ("online", "1"), ("scope", scope)],
            );
            assert_eq!(charger_online(&supplies.0), expected, "scope {scope}");
        }
        fs::remove_file(supplies.0.join("port/scope")).unwrap();
        assert_eq!(charger_online(&supplies.0), Some(true));
        fs::create_dir(supplies.0.join("port/scope")).unwrap();
        assert_eq!(charger_online(&supplies.0), None);
    }

    #[test]
    fn volume_icons_follow_level_and_mute_overrides_level() {
        for (percent, expected) in [
            (0, "zero"),
            (1, "low"),
            (33, "low"),
            (34, "medium"),
            (66, "medium"),
            (67, "high"),
            (100, "high"),
            (150, "high"),
        ] {
            assert_eq!(
                AudioState {
                    percent,
                    muted: false
                }
                .icon_name(),
                format!("outpost-audio-volume-{expected}-symbolic")
            );
            assert_eq!(
                AudioState {
                    percent,
                    muted: true
                }
                .icon_name(),
                "outpost-audio-volume-muted-symbolic"
            );
        }
    }

    #[test]
    fn audio_output_normalizes_volume_and_mute() {
        assert_eq!(
            parse_audio_state("Volume: 0.68 [MUTED]\n"),
            Some(AudioState {
                percent: 68,
                muted: true
            })
        );
        assert_eq!(parse_audio_state("not a volume"), None);
    }

    #[test]
    fn battery_reader_excludes_peripherals_before_reading_their_charge() {
        let root =
            std::env::temp_dir().join(format!("outpost-power-supply-scope-{}", std::process::id()));
        let peripheral = root.join("stylus");
        fs::create_dir_all(&peripheral).unwrap();
        fs::write(peripheral.join("type"), "Battery\n").unwrap();
        fs::write(peripheral.join("scope"), "Device\n").unwrap();
        fs::write(peripheral.join("capacity"), "0\n").unwrap();
        fs::write(peripheral.join("status"), "Unknown\n").unwrap();
        assert_eq!(read_battery_state(&root).unwrap(), BatteryState::NotPresent);
        // An incomplete peripheral must not make system power unavailable either.
        fs::remove_file(peripheral.join("capacity")).unwrap();
        assert_eq!(read_battery_state(&root).unwrap(), BatteryState::NotPresent);
        let battery = root.join("BAT0");
        fs::create_dir(&battery).unwrap();
        fs::write(battery.join("type"), "Battery\n").unwrap();
        fs::write(battery.join("scope"), "System\n").unwrap();
        fs::write(battery.join("capacity"), "73\n").unwrap();
        fs::write(battery.join("status"), "Discharging\n").unwrap();
        let expected = BatteryState::Present {
            percent: 73,
            status: "Discharging".into(),
            charger: None,
            health: None,
            cycles: None,
        };
        assert_eq!(read_battery_state(&root).unwrap(), expected);
        fs::remove_file(battery.join("scope")).unwrap();
        assert_eq!(read_battery_state(&root).unwrap(), expected);
        fs::write(battery.join("present"), "0\n").unwrap();
        assert_eq!(read_battery_state(&root).unwrap(), BatteryState::NotPresent);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn battery_reader_reports_real_or_absent_hardware() {
        let root = std::env::temp_dir().join(format!(
            "outpost-power-supply-{}-{}",
            std::process::id(),
            std::thread::current().name().unwrap_or("test")
        ));
        let battery = root.join("BAT0");
        fs::create_dir_all(&battery).unwrap();
        fs::write(battery.join("type"), "Battery\n").unwrap();
        fs::write(battery.join("capacity"), "73\n").unwrap();
        fs::write(battery.join("status"), "Discharging\n").unwrap();
        assert_eq!(
            read_battery_state(&root).unwrap(),
            BatteryState::Present {
                percent: 73,
                status: "Discharging".into(),
                charger: None,
                health: None,
                cycles: None,
            }
        );
        fs::remove_dir_all(&battery).unwrap();
        assert_eq!(read_battery_state(&root).unwrap(), BatteryState::NotPresent);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn health_and_cycles_come_from_the_capacity_values() {
        let supplies = Supplies::new("health", (73, "Discharging"));
        for (values, text) in [
            (&[][..], None),
            (
                &[
                    ("charge_full", "3600000"),
                    ("charge_full_design", "4800000"),
                ],
                Some("Health 75%"),
            ),
            (&[("cycle_count", "312")], Some("Health 75% · 312 cycles")),
            (&[("cycle_count", "1")], Some("Health 75% · 1 cycle")),
            // Drivers write 0 when the battery does not count.
            (&[("cycle_count", "0")], Some("Health 75%")),
            // A new battery can hold more than its design capacity.
            (&[("charge_full", "4900000")], Some("Health 100%")),
            (&[("charge_full_design", "0")], None),
            (&[("charge_full_design", "")], None),
            (
                &[
                    ("energy_full", "4000000"),
                    ("energy_full_design", "5000000"),
                ],
                Some("Health 80%"),
            ),
        ] {
            supplies.set("BAT0", values);
            let state = read_battery_state(&supplies.0).unwrap();
            assert_eq!(state.health_text().as_deref(), text, "{values:?}");
        }
    }
}
