/// Kernel suspend-to-RAM selection. Hibernation is deliberately excluded.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SleepMode {
    System,
    #[default]
    Deep,
    Light,
}
impl SleepMode {
    pub const ALL: [Self; 3] = [Self::System, Self::Deep, Self::Light];
    pub fn id(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Deep => "deep",
            Self::Light => "s2idle",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System default",
            Self::Deep => "Deep sleep",
            Self::Light => "Light sleep",
        }
    }
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.id() == value)
    }
    pub fn supported(self, available: &str) -> bool {
        self == Self::System
            || available
                .split_whitespace()
                .any(|word| word.trim_matches(['[', ']']) == self.id())
    }
    /// A computer without the chosen mode sleeps in its own mode. Staying awake
    /// with a closed lid would be worse.
    pub fn resolve(self, available: &str, original: &str) -> Result<String, &'static str> {
        [self.id(), original]
            .into_iter()
            .filter(|mode| matches!(*mode, "deep" | "s2idle" | "shallow"))
            .find(|mode| {
                available
                    .split_whitespace()
                    .any(|word| word.trim_matches(['[', ']']) == *mode)
            })
            .map(str::to_owned)
            .ok_or("This system supports no known sleep mode.")
    }
}

// Shared, bounded global idle and hot-corner preferences.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CornerAction {
    #[default]
    None,
    Lock,
    Saver,
    InhibitSaver,
    InhibitSleep,
    InhibitAll,
    Overview,
    Settings,
}
impl CornerAction {
    pub const ALL: [Self; 8] = [
        Self::None,
        Self::Lock,
        Self::Saver,
        Self::InhibitSaver,
        Self::InhibitSleep,
        Self::InhibitAll,
        Self::Overview,
        Self::Settings,
    ];
    pub fn id(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Lock => "lock",
            Self::Saver => "screensaver",
            Self::InhibitSaver => "inhibit-saver-lock",
            Self::InhibitSleep => "inhibit-sleep",
            Self::InhibitAll => "inhibit-all",
            Self::Overview => "overview",
            Self::Settings => "settings",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "No action",
            Self::Lock => "Lock screen",
            Self::Saver => "Activate screen saver",
            Self::InhibitSaver => "Disable screen saver and automatic lock",
            Self::InhibitSleep => "Disable sleep",
            Self::InhibitAll => "Disable screen saver, lock and sleep",
            Self::Overview => "Show Overview",
            Self::Settings => "Open Global Settings",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.id() == s)
    }
    pub fn inhibits_saver(self) -> bool {
        matches!(self, Self::InhibitSaver | Self::InhibitAll)
    }
    pub fn inhibits_sleep(self) -> bool {
        matches!(self, Self::InhibitSleep | Self::InhibitAll)
    }
}
pub const CORNERS: [(&str, &str); 4] = [
    ("top-left", "Top left"),
    ("top-right", "Top right"),
    ("bottom-left", "Bottom left"),
    ("bottom-right", "Bottom right"),
];
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Settings {
    pub sleep_mode: SleepMode,
    pub corners: [CornerAction; 4],
    pub dwell_seconds: u32,
    pub display_sleep_seconds: Option<u32>,
    pub sleep_ac_seconds: Option<u32>,
    pub sleep_battery_seconds: Option<u32>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            sleep_mode: SleepMode::Deep,
            corners: [CornerAction::None; 4],
            dwell_seconds: 2,
            display_sleep_seconds: Some(1800),
            sleep_ac_seconds: None,
            sleep_battery_seconds: Some(600),
        }
    }
}
pub fn timeout(s: &str) -> Option<Option<u32>> {
    if s == "never" {
        return Some(None);
    }
    s.parse::<u32>()
        .ok()
        .filter(|n| (60..=14400).contains(n))
        .map(Some)
}
pub fn timeout_label(n: Option<u32>) -> String {
    n.map_or_else(|| "never".into(), |n| n.to_string())
}
impl Settings {
    pub fn parse(text: &str) -> Self {
        let mut result = Self::default();
        for line in text.lines() {
            if let Some((key, value)) = line.split_once('=') {
                let _ = result.set(key.trim(), value.trim());
            }
        }
        result
    }
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), &'static str> {
        match key {
            "sleep-mode" => {
                self.sleep_mode = SleepMode::parse(value).ok_or("Invalid sleep mode.")?
            }
            "hot-corner-dwell-seconds" => {
                self.dwell_seconds = value
                    .parse::<u32>()
                    .ok()
                    .filter(|n| (0..=30).contains(n))
                    .ok_or("Choose a dwell time from 0 to 30 seconds.")?
            }
            "display-sleep-seconds" => {
                self.display_sleep_seconds = timeout(value).ok_or("Invalid display timeout.")?
            }
            "sleep-ac-seconds" => {
                self.sleep_ac_seconds = timeout(value).ok_or("Invalid sleep timeout.")?
            }
            "sleep-battery-seconds" => {
                self.sleep_battery_seconds = timeout(value).ok_or("Invalid sleep timeout.")?
            }
            _ => {
                let corner = key
                    .strip_prefix("hot-corner.")
                    .and_then(|id| CORNERS.iter().position(|(c, _)| *c == id))
                    .ok_or("Unknown idle setting.")?;
                self.corners[corner] =
                    CornerAction::parse(value).ok_or("Unknown corner action.")?;
            }
        }
        Ok(())
    }
    pub fn serialize(&self) -> String {
        let mut text = format!(
            "sleep-mode={}\nhot-corner-dwell-seconds={}\ndisplay-sleep-seconds={}\nsleep-ac-seconds={}\nsleep-battery-seconds={}\n",
            self.sleep_mode.id(),
            self.dwell_seconds,
            timeout_label(self.display_sleep_seconds),
            timeout_label(self.sleep_ac_seconds),
            timeout_label(self.sleep_battery_seconds)
        );
        for ((id, _), action) in CORNERS.iter().zip(self.corners) {
            text.push_str(&format!("hot-corner.{id}={}\n", action.id()));
        }
        text
    }
}
/// Reapply and verify on every request. The caller owns privilege and fixed paths.
pub fn apply_sleep_mode(
    mode: SleepMode,
    original: &str,
    mut read: impl FnMut() -> std::io::Result<String>,
    mut write: impl FnMut(&str) -> std::io::Result<()>,
) -> std::io::Result<String> {
    let requested = mode
        .resolve(&read()?, original)
        .map_err(std::io::Error::other)?;
    write(&requested)?;
    if !read()?
        .split_whitespace()
        .any(|word| word == format!("[{requested}]"))
    {
        return Err(std::io::Error::other(
            "Kernel did not select the requested sleep mode.",
        ));
    }
    Ok(requested)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sleep_mode_defaults_and_roundtrips() {
        assert_eq!(
            Settings::parse("sleep-ac-seconds=600").sleep_mode,
            SleepMode::Deep
        );
        for mode in SleepMode::ALL {
            let mut s = Settings::default();
            s.set("sleep-mode", mode.id()).unwrap();
            assert_eq!(Settings::parse(&s.serialize()), s);
        }
        assert!(Settings::default().set("sleep-mode", "hibernate").is_err());
        assert_eq!(
            SleepMode::System
                .resolve("s2idle [deep]", "s2idle")
                .unwrap(),
            "s2idle"
        );
        assert!(!SleepMode::Deep.supported("[s2idle]"));
    }
    #[test]
    fn every_sleep_reapplies_and_verifies_even_after_external_change() {
        use std::cell::RefCell;
        let state = RefCell::new("[s2idle] deep".to_owned());
        let writes = RefCell::new(Vec::new());
        for _ in 0..2 {
            apply_sleep_mode(
                SleepMode::Deep,
                "s2idle",
                || Ok(state.borrow().clone()),
                |value| {
                    writes.borrow_mut().push(value.to_owned());
                    *state.borrow_mut() = "s2idle [deep]".into();
                    Ok(())
                },
            )
            .unwrap();
            *state.borrow_mut() = "[s2idle] deep".into();
        }
        assert_eq!(*writes.borrow(), ["deep", "deep"]);
    }
    #[test]
    fn a_computer_without_the_chosen_mode_sleeps_in_its_own() {
        for (mode, own) in [(SleepMode::Deep, "s2idle"), (SleepMode::Light, "deep")] {
            let mut written = Vec::new();
            let used = apply_sleep_mode(
                mode,
                own,
                || Ok(format!("[{own}]")),
                |value| {
                    written.push(value.to_owned());
                    Ok(())
                },
            );
            assert_eq!(used.unwrap(), own);
            assert_eq!(written, [own]);
        }
    }
    #[test]
    fn unavailable_denied_and_unverified_modes_fail() {
        assert!(
            apply_sleep_mode(
                SleepMode::Deep,
                "s2idle",
                || Ok(String::new()),
                |_| panic!("unsupported mode must not be written")
            )
            .is_err()
        );
        assert!(
            apply_sleep_mode(
                SleepMode::Deep,
                "s2idle",
                || Ok("[s2idle] deep".into()),
                |_| Err(std::io::Error::other("denied"))
            )
            .is_err()
        );
        assert!(
            apply_sleep_mode(
                SleepMode::Deep,
                "s2idle",
                || Ok("[s2idle] deep".into()),
                |_| Ok(())
            )
            .is_err()
        );
    }
    #[test]
    fn defaults_bounds_and_roundtrip() {
        let mut s = Settings::default();
        assert_eq!(s.dwell_seconds, 2);
        assert_eq!(s.display_sleep_seconds, Some(1800));
        assert_eq!(s.sleep_ac_seconds, None);
        assert_eq!(s.sleep_battery_seconds, Some(600));
        s.set("hot-corner.top-left", "inhibit-sleep").unwrap();
        s.set("hot-corner.bottom-right", "lock").unwrap();
        s.set("hot-corner-dwell-seconds", "5").unwrap();
        s.set("sleep-battery-seconds", "never").unwrap();
        assert_eq!(Settings::parse(&s.serialize()), s);
        s.set("hot-corner-dwell-seconds", "0").unwrap();
        assert_eq!(s.dwell_seconds, 0);
        assert_eq!(Settings::parse(&s.serialize()), s);
        for (key, val) in [
            ("hot-corner-dwell-seconds", "31"),
            ("hot-corner-dwell-seconds", "-1"),
            ("sleep-ac-seconds", "-1"),
            ("sleep-ac-seconds", "14401"),
            ("hot-corner.top-left", "unlock"),
        ] {
            let before = s.clone();
            assert!(s.set(key, val).is_err());
            assert_eq!(s, before);
        }
    }
}
