use std::{
    fmt, fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use crate::{LoginClockFormat, validate_session_id};

const MAX_BANNER_BYTES: usize = 2048;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AuthenticationMode {
    #[default]
    Password,
    SmartCardOnly,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuthenticationPolicy {
    pub mode: AuthenticationMode,
    pub banner: Option<String>,
    pub maximum_failed_attempts: Option<u16>,
    pub require_screen_lock: bool,
    pub screen_lock_idle_seconds: u32,
    pub power_actions: bool,
}

impl Default for AuthenticationPolicy {
    fn default() -> Self {
        Self {
            mode: AuthenticationMode::Password,
            banner: None,
            maximum_failed_attempts: None,
            require_screen_lock: false,
            screen_lock_idle_seconds: 300,
            power_actions: true,
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SelinuxTransition {
    pub role: Option<String>,
    pub level: Option<String>,
    pub use_current_range: bool,
}

impl SelinuxTransition {
    pub fn is_requested(&self) -> bool {
        self.role.is_some() || self.level.is_some() || self.use_current_range
    }

    pub fn environment(&self) -> Vec<String> {
        let mut values = Vec::new();
        if let Some(role) = &self.role {
            values.push(format!("SELINUX_ROLE_REQUESTED={role}"));
        }
        if let Some(level) = &self.level {
            values.push(format!("SELINUX_LEVEL_REQUESTED={level}"));
        }
        if self.use_current_range {
            values.push("SELINUX_USE_CURRENT_RANGE=1".to_owned());
        }
        values
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LoginManagerConfiguration {
    pub default_session: Option<String>,
    pub background: Option<PathBuf>,
    pub background_locked: bool,
    pub presentation: PresentationPolicy,
    pub selinux: SelinuxTransition,
    pub authentication: AuthenticationPolicy,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PresentationPolicy {
    pub clock_format: LoginClockFormat,
    pub clock_format_locked: bool,
    pub reduced_motion: bool,
    pub reduced_motion_locked: bool,
    pub high_contrast: bool,
    pub high_contrast_locked: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConfigurationError {
    Io(io::ErrorKind),
    Untrusted,
    Invalid,
}

impl fmt::Display for ConfigurationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(kind) => write!(formatter, "configuration I/O failed: {kind:?}"),
            Self::Untrusted => formatter.write_str("configuration is not root-owned and immutable"),
            Self::Invalid => formatter.write_str("configuration is invalid"),
        }
    }
}

impl std::error::Error for ConfigurationError {}

pub fn load_trusted_configuration(
    path: &Path,
) -> Result<LoginManagerConfiguration, ConfigurationError> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(LoginManagerConfiguration::default());
        }
        Err(error) => return Err(ConfigurationError::Io(error.kind())),
    };
    if !metadata.is_file() || metadata.uid() != 0 || metadata.mode() & 0o022 != 0 {
        return Err(ConfigurationError::Untrusted);
    }
    let contents =
        fs::read_to_string(path).map_err(|error| ConfigurationError::Io(error.kind()))?;
    let configuration = parse_configuration(&contents)?;
    if let Some(background) = &configuration.background {
        validate_trusted_background(background)?;
    }
    Ok(configuration)
}

pub fn validate_faillock_policy(
    path: &Path,
    maximum_failed_attempts: u16,
) -> Result<(), ConfigurationError> {
    let metadata = fs::metadata(path).map_err(|error| ConfigurationError::Io(error.kind()))?;
    if !metadata.is_file() || metadata.uid() != 0 || metadata.mode() & 0o022 != 0 {
        return Err(ConfigurationError::Untrusted);
    }
    let contents =
        fs::read_to_string(path).map_err(|error| ConfigurationError::Io(error.kind()))?;
    faillock_policy_satisfies(&contents, maximum_failed_attempts)
}

fn faillock_policy_satisfies(
    contents: &str,
    maximum_failed_attempts: u16,
) -> Result<(), ConfigurationError> {
    let mut configured_deny = None;
    for raw_line in contents.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() != "deny" {
            continue;
        }
        if configured_deny.is_some() {
            return Err(ConfigurationError::Invalid);
        }
        configured_deny = Some(
            value
                .trim()
                .parse::<u16>()
                .map_err(|_| ConfigurationError::Invalid)?,
        );
    }
    match configured_deny {
        Some(deny) if deny > 0 && deny <= maximum_failed_attempts => Ok(()),
        _ => Err(ConfigurationError::Invalid),
    }
}

pub fn parse_configuration(
    contents: &str,
) -> Result<LoginManagerConfiguration, ConfigurationError> {
    let mut configuration = LoginManagerConfiguration::default();
    let mut section = "";
    let mut banner_lines = Vec::new();
    for raw_line in contents.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = &line[1..line.len() - 1];
            if !matches!(
                section,
                "Login" | "Appearance" | "Authentication" | "SELinux"
            ) {
                return Err(ConfigurationError::Invalid);
            }
            continue;
        }
        let (key, value) = line.split_once('=').ok_or(ConfigurationError::Invalid)?;
        let key = key.trim();
        let value = value.trim();
        match (section, key) {
            ("Login", "DefaultSession") if !value.is_empty() => {
                validate_session_id(value).map_err(|_| ConfigurationError::Invalid)?;
                configuration.default_session = Some(value.to_owned());
            }
            ("Appearance", "Background") if valid_background_path(value) => {
                configuration.background = Some(PathBuf::from(value));
            }
            ("Appearance", "BackgroundLocked") => {
                configuration.background_locked = match value {
                    "true" => true,
                    "false" => false,
                    _ => return Err(ConfigurationError::Invalid),
                };
            }
            ("Appearance", "ClockFormat") => {
                configuration.presentation.clock_format = match value {
                    "12-hour" => LoginClockFormat::TwelveHour,
                    "24-hour" => LoginClockFormat::TwentyFourHour,
                    _ => return Err(ConfigurationError::Invalid),
                };
            }
            ("Appearance", "ClockFormatLocked") => {
                configuration.presentation.clock_format_locked = parse_bool(value)?;
            }
            ("Appearance", "ReducedMotion") => {
                configuration.presentation.reduced_motion = parse_bool(value)?;
            }
            ("Appearance", "ReducedMotionLocked") => {
                configuration.presentation.reduced_motion_locked = parse_bool(value)?;
            }
            ("Appearance", "HighContrast") => {
                configuration.presentation.high_contrast = parse_bool(value)?;
            }
            ("Appearance", "HighContrastLocked") => {
                configuration.presentation.high_contrast_locked = parse_bool(value)?;
            }
            ("Authentication", "Mode") => {
                configuration.authentication.mode = match value {
                    "password" => AuthenticationMode::Password,
                    "smart-card-only" => AuthenticationMode::SmartCardOnly,
                    _ => return Err(ConfigurationError::Invalid),
                };
            }
            ("Authentication", "Banner") if valid_banner(value) => {
                configuration.authentication.banner = Some(value.to_owned());
            }
            // An empty line separates two paragraphs.
            ("Authentication", "BannerLine") if value.is_empty() || valid_banner(value) => {
                banner_lines.push(value);
            }
            ("Authentication", "MaximumFailedAttempts") => {
                let attempts = value
                    .parse::<u16>()
                    .map_err(|_| ConfigurationError::Invalid)?;
                if !(1..=100).contains(&attempts) {
                    return Err(ConfigurationError::Invalid);
                }
                configuration.authentication.maximum_failed_attempts = Some(attempts);
            }
            ("Authentication", "RequireScreenLock") => {
                configuration.authentication.require_screen_lock = match value {
                    "true" => true,
                    "false" => false,
                    _ => return Err(ConfigurationError::Invalid),
                };
            }
            ("Authentication", "ScreenLockIdleSeconds") => {
                let seconds = value
                    .parse::<u32>()
                    .map_err(|_| ConfigurationError::Invalid)?;
                if !(30..=86_400).contains(&seconds) {
                    return Err(ConfigurationError::Invalid);
                }
                configuration.authentication.screen_lock_idle_seconds = seconds;
            }
            ("Authentication", "PowerActions") => {
                configuration.authentication.power_actions = parse_bool(value)?;
            }
            ("SELinux", "Role") if valid_role(value) => {
                configuration.selinux.role = Some(value.to_owned());
            }
            ("SELinux", "Level") if valid_level(value) => {
                configuration.selinux.level = Some(value.to_owned());
            }
            ("SELinux", "UseCurrentRange") => {
                configuration.selinux.use_current_range = match value {
                    "true" => true,
                    "false" => false,
                    _ => return Err(ConfigurationError::Invalid),
                };
            }
            _ => return Err(ConfigurationError::Invalid),
        }
    }
    if configuration.selinux.level.is_some() && configuration.selinux.use_current_range {
        return Err(ConfigurationError::Invalid);
    }
    if !banner_lines.is_empty() {
        let first = configuration.authentication.banner.as_deref();
        let banner = first.into_iter().chain(banner_lines).collect::<Vec<_>>();
        let banner = banner.join("\n");
        if banner.len() > MAX_BANNER_BYTES {
            return Err(ConfigurationError::Invalid);
        }
        configuration.authentication.banner = Some(banner).filter(|text| !text.trim().is_empty());
    }
    Ok(configuration)
}

fn parse_bool(value: &str) -> Result<bool, ConfigurationError> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(ConfigurationError::Invalid),
    }
}

fn valid_background_path(value: &str) -> bool {
    value.starts_with('/')
        && value.len() <= 512
        && !value.contains("..")
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'_' | b'-' | b'.'))
}

fn validate_trusted_background(path: &Path) -> Result<(), ConfigurationError> {
    let metadata =
        fs::symlink_metadata(path).map_err(|error| ConfigurationError::Io(error.kind()))?;
    if !metadata.is_file() || metadata.uid() != 0 || metadata.mode() & 0o022 != 0 {
        return Err(ConfigurationError::Untrusted);
    }
    let png = fs::read(path).map_err(|error| ConfigurationError::Io(error.kind()))?;
    crate::validate_login_background_png(&png).map_err(|_| ConfigurationError::Invalid)?;
    Ok(())
}

fn valid_banner(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_BANNER_BYTES
        && !value
            .bytes()
            .any(|byte| byte == 0 || byte == b'\r' || byte == b'\n')
}

fn valid_role(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.ends_with("_r")
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn valid_level(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b':' | b'-' | b'.' | b',')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_default_and_administrator_selinux_transition() {
        let configuration = parse_configuration(
            "[Login]\nDefaultSession=outpost\n[SELinux]\nRole=staff_r\nLevel=s0-s3:c0.c7\n",
        )
        .unwrap();
        assert_eq!(configuration.default_session.as_deref(), Some("outpost"));
        assert_eq!(configuration.selinux.role.as_deref(), Some("staff_r"));
        assert_eq!(
            configuration.selinux.environment(),
            [
                "SELINUX_ROLE_REQUESTED=staff_r",
                "SELINUX_LEVEL_REQUESTED=s0-s3:c0.c7",
            ]
        );
    }

    #[test]
    fn accepts_current_range_without_allocating_a_level() {
        let configuration = parse_configuration("[SELinux]\nUseCurrentRange=true\n").unwrap();
        assert_eq!(
            configuration.selinux.environment(),
            ["SELINUX_USE_CURRENT_RANGE=1"]
        );
    }

    #[test]
    fn parses_bounded_authentication_policy() {
        let configuration = parse_configuration(
            "[Authentication]\nMode=smart-card-only\nBanner=Authorized use only.\nMaximumFailedAttempts=3\nRequireScreenLock=true\n",
        )
        .unwrap();
        assert_eq!(
            configuration.authentication.mode,
            AuthenticationMode::SmartCardOnly
        );
        assert_eq!(
            configuration.authentication.banner.as_deref(),
            Some("Authorized use only.")
        );
        assert_eq!(
            configuration.authentication.maximum_failed_attempts,
            Some(3)
        );
        assert!(configuration.authentication.require_screen_lock);
        assert_eq!(configuration.authentication.screen_lock_idle_seconds, 300);
    }

    #[test]
    fn banner_lines_follow_the_banner_and_a_repeated_banner_replaces_it() {
        let banner = |entries: &str| {
            parse_configuration(&format!("[Authentication]\n{entries}"))
                .map(|configuration| configuration.authentication.banner)
        };
        let text = |text: &str| Ok(Some(text.to_owned()));
        assert_eq!(banner("Banner=First\nBanner=Second\n"), text("Second"));
        assert_eq!(
            banner("BannerLine=C:\\network\nBanner=Authorized use only.\nBannerLine=Last\n"),
            text("Authorized use only.\nC:\\network\nLast")
        );
        assert_eq!(banner("BannerLine=Only\n"), text("Only"));
        assert_eq!(banner("BannerLine=\n").unwrap(), None);
        assert_eq!(
            banner("Banner=First\nBannerLine=\nBannerLine=Second\n"),
            text("First\n\nSecond")
        );
        let half = "x".repeat(1024);
        assert_eq!(
            banner(&format!("Banner={half}\nBanner={half}\n")),
            text(&half)
        );
        assert!(banner(&format!("Banner={}\nBannerLine={half}\n", &half[1..])).is_ok());
        assert_eq!(
            banner(&format!("Banner={half}\nBannerLine={half}\n")),
            Err(ConfigurationError::Invalid)
        );
    }

    #[test]
    fn power_actions_are_allowed_unless_the_administrator_refuses_them() {
        let missing = parse_configuration("[Authentication]\nMode=password\n").unwrap();
        assert!(missing.authentication.power_actions);
        let allowed = parse_configuration("[Authentication]\nPowerActions=true\n").unwrap();
        assert!(allowed.authentication.power_actions);
        let refused = parse_configuration("[Authentication]\nPowerActions=false\n").unwrap();
        assert!(!refused.authentication.power_actions);
    }

    #[test]
    fn parses_root_controlled_login_background_policy() {
        let configuration = parse_configuration(
            "[Appearance]\nBackground=/var/lib/outpost/login-background.png\nBackgroundLocked=true\n",
        )
        .unwrap();
        assert_eq!(
            configuration.background.as_deref(),
            Some(Path::new("/var/lib/outpost/login-background.png"))
        );
        assert!(configuration.background_locked);
    }

    #[test]
    fn parses_root_controlled_login_presentation_policy() {
        let configuration = parse_configuration(
            "[Appearance]\nClockFormat=12-hour\nClockFormatLocked=true\nReducedMotion=true\nReducedMotionLocked=true\nHighContrast=true\nHighContrastLocked=true\n",
        )
        .unwrap();
        assert_eq!(
            configuration.presentation.clock_format,
            LoginClockFormat::TwelveHour
        );
        assert!(configuration.presentation.clock_format_locked);
        assert!(configuration.presentation.reduced_motion);
        assert!(configuration.presentation.reduced_motion_locked);
        assert!(configuration.presentation.high_contrast);
        assert!(configuration.presentation.high_contrast_locked);
    }

    #[test]
    fn faillock_limit_must_be_explicit_and_at_least_as_restrictive() {
        assert_eq!(
            faillock_policy_satisfies("deny = 3\nunlock_time = 900\n", 5),
            Ok(())
        );
        for contents in ["deny = 6\n", "# deny = 3\n", "deny=3\ndeny=2\n"] {
            assert_eq!(
                faillock_policy_satisfies(contents, 5),
                Err(ConfigurationError::Invalid)
            );
        }
    }

    #[test]
    fn rejects_ambiguous_or_unbounded_transitions() {
        for contents in [
            "[SELinux]\nRole=staff_r;evil\n",
            "[SELinux]\nLevel=s0 /tmp/policy\n",
            "[SELinux]\nLevel=s0\nUseCurrentRange=true\n",
            "[SELinux]\nUnknown=value\n",
            "[Unknown]\nValue=true\n",
            "[Authentication]\nMode=unknown\n",
            "[Authentication]\nBanner=\n",
            "[Authentication]\nMaximumFailedAttempts=0\n",
            "[Authentication]\nMaximumFailedAttempts=101\n",
            "[Authentication]\nRequireScreenLock=yes\n",
            "[Authentication]\nScreenLockIdleSeconds=29\n",
            "[Authentication]\nPowerActions=yes\n",
            "[Appearance]\nBackground=relative.png\n",
            "[Appearance]\nBackground=/var/lib/outpost/../shadow.png\n",
            "[Appearance]\nBackgroundLocked=yes\n",
        ] {
            assert_eq!(
                parse_configuration(contents),
                Err(ConfigurationError::Invalid)
            );
        }
    }
}
