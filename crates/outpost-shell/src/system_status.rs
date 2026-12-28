use std::{fs, path::Path};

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
    Present { percent: u8, status: String },
    NotPresent,
}

impl BatteryState {
    pub fn icon_name(&self) -> String {
        match self {
            Self::NotPresent => "outpost-ac-adapter-symbolic".into(),
            Self::Present { percent, status } => {
                if status == "Full" {
                    return "outpost-battery-level-100-charged-symbolic".into();
                }
                let charging = status == "Charging";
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
            Self::Present { percent, status } => format!("Battery · {percent}% · {status}"),
        }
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
        return Ok(BatteryState::Present { percent, status });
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
                status: "Discharging".into()
            }
        );
        fs::remove_dir_all(&battery).unwrap();
        assert_eq!(read_battery_state(&root).unwrap(), BatteryState::NotPresent);
        fs::remove_dir_all(root).unwrap();
    }
}
