//! Security-sensitive contracts shared by the Outpost Login Manager daemon
//! and its unprivileged greeter.

#![deny(unsafe_op_in_unsafe_fn)]

use std::{
    ffi::{OsStr, OsString},
    fmt, fs,
    io::{self, Read, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

mod authentication;
pub mod configuration;
pub mod handoff;
#[cfg(target_os = "linux")]
pub mod pam;
#[cfg(target_os = "linux")]
pub mod sleep;
#[cfg(target_os = "linux")]
pub mod supervisor;

pub use authentication::{
    AuthenticatedIdentity, AuthenticationBackend, AuthenticationError, ManagedLogin,
};
pub use configuration::{
    AuthenticationMode, AuthenticationPolicy, LoginManagerConfiguration, PresentationPolicy,
    SelinuxTransition,
};

pub const MAX_USERNAME_BYTES: usize = 256;
pub const MAX_PASSWORD_BYTES: usize = 4096;
pub const MAX_SESSION_ID_BYTES: usize = 128;
pub const MAX_PRESENTATION_BACKGROUND_BYTES: usize = 64;
pub const MAX_LOGIN_BACKGROUND_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_FRAME_BYTES: usize = MAX_USERNAME_BYTES
    + MAX_PASSWORD_BYTES
    + MAX_SESSION_ID_BYTES
    + MAX_PRESENTATION_BACKGROUND_BYTES;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LoginClockFormat {
    TwelveHour,
    #[default]
    TwentyFourHour,
}

impl LoginClockFormat {
    pub const fn id(self) -> &'static str {
        match self {
            Self::TwelveHour => "12-hour",
            Self::TwentyFourHour => "24-hour",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "12-hour" => Some(Self::TwelveHour),
            "24-hour" => Some(Self::TwentyFourHour),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LoginPresentation {
    pub background: Option<String>,
    pub clock_format: LoginClockFormat,
    pub reduced_motion: bool,
    pub high_contrast: bool,
}

#[derive(Debug, Eq, PartialEq)]
pub enum ProtocolError {
    Io(io::ErrorKind),
    InvalidHeader,
    InvalidUtf8,
    FieldTooLong(&'static str),
    InvalidSession,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AuthenticationResponse {
    Accepted,
    Denied,
    Failed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SystemAction {
    Restart,
    PowerOff,
}

#[derive(Debug)]
pub enum LoginManagerRequest {
    Authenticate(AuthenticateRequest),
    SystemAction(SystemAction),
    SetLoginBackground(Vec<u8>),
}

pub fn write_authentication_response(
    mut writer: impl Write,
    response: AuthenticationResponse,
) -> io::Result<()> {
    let value = match response {
        AuthenticationResponse::Accepted => "v1 accepted\n",
        AuthenticationResponse::Denied => "v1 denied\n",
        AuthenticationResponse::Failed => "v1 failed\n",
    };
    writer.write_all(value.as_bytes())
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(kind) => write!(formatter, "protocol I/O failed: {kind:?}"),
            Self::InvalidHeader => formatter.write_str("invalid authentication frame"),
            Self::InvalidUtf8 => formatter.write_str("username or session is not UTF-8"),
            Self::FieldTooLong(field) => write!(formatter, "{field} exceeds its limit"),
            Self::InvalidSession => formatter.write_str("invalid session identifier"),
        }
    }
}

impl std::error::Error for ProtocolError {}

impl From<io::Error> for ProtocolError {
    fn from(error: io::Error) -> Self {
        Self::Io(error.kind())
    }
}

/// Password bytes are never printable and are overwritten before release.
pub struct SecretBytes(Vec<u8>);

impl SecretBytes {
    pub fn new(bytes: Vec<u8>) -> Result<Self, ProtocolError> {
        if bytes.len() > MAX_PASSWORD_BYTES {
            return Err(ProtocolError::FieldTooLong("password"));
        }
        Ok(Self(bytes))
    }

    pub fn expose(&self) -> &[u8] {
        &self.0
    }
}

impl Drop for SecretBytes {
    fn drop(&mut self) {
        self.0.fill(0);
        std::hint::black_box(&self.0);
    }
}

impl fmt::Debug for SecretBytes {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretBytes([REDACTED])")
    }
}

pub struct AuthenticateRequest {
    pub username: String,
    pub password: SecretBytes,
    pub session: String,
    pub presentation: Option<LoginPresentation>,
}

impl fmt::Debug for AuthenticateRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AuthenticateRequest")
            .field("username", &self.username)
            .field("password", &"[REDACTED]")
            .field("session", &self.session)
            .field("presentation", &self.presentation)
            .finish()
    }
}

pub fn write_authenticate_request(
    mut writer: impl Write,
    username: &str,
    password: &[u8],
    session: &str,
) -> Result<(), ProtocolError> {
    validate_request_fields(username.as_bytes(), password, session.as_bytes())?;
    writeln!(
        writer,
        "v1 authenticate {} {} {}",
        username.len(),
        password.len(),
        session.len()
    )?;
    writer.write_all(username.as_bytes())?;
    writer.write_all(password)?;
    writer.write_all(session.as_bytes())?;
    Ok(())
}

pub fn write_authenticate_request_with_presentation(
    mut writer: impl Write,
    username: &str,
    password: &[u8],
    session: &str,
    presentation: &LoginPresentation,
) -> Result<(), ProtocolError> {
    validate_request_fields(username.as_bytes(), password, session.as_bytes())?;
    let background = presentation.background.as_deref().unwrap_or("");
    validate_presentation_background(background)?;
    writeln!(
        writer,
        "v1 authenticate-settings {} {} {} {} {} {} {}",
        username.len(),
        password.len(),
        session.len(),
        background.len(),
        presentation.clock_format.id(),
        enabled_id(presentation.reduced_motion),
        enabled_id(presentation.high_contrast),
    )?;
    writer.write_all(username.as_bytes())?;
    writer.write_all(password)?;
    writer.write_all(session.as_bytes())?;
    writer.write_all(background.as_bytes())?;
    Ok(())
}

pub fn write_system_action_request(
    mut writer: impl Write,
    action: SystemAction,
) -> Result<(), ProtocolError> {
    let action = match action {
        SystemAction::Restart => "restart",
        SystemAction::PowerOff => "power-off",
    };
    writeln!(writer, "v1 system-action {action}")?;
    Ok(())
}

pub fn write_login_background_request(
    mut writer: impl Write,
    png: &[u8],
) -> Result<(), ProtocolError> {
    if png.len() > MAX_LOGIN_BACKGROUND_BYTES {
        return Err(ProtocolError::FieldTooLong("login background"));
    }
    writeln!(writer, "v1 set-login-background {}", png.len())?;
    writer.write_all(png)?;
    Ok(())
}

pub fn validate_login_background_png(png: &[u8]) -> Result<(u32, u32), ProtocolError> {
    const SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if png.len() > MAX_LOGIN_BACKGROUND_BYTES || !png.starts_with(SIGNATURE) {
        return Err(ProtocolError::InvalidHeader);
    }
    let mut offset = SIGNATURE.len();
    let mut dimensions = None;
    let mut idat = false;
    let mut ended = false;
    while offset.checked_add(12).is_some_and(|end| end <= png.len()) {
        let length = u32::from_be_bytes(
            png[offset..offset + 4]
                .try_into()
                .map_err(|_| ProtocolError::InvalidHeader)?,
        ) as usize;
        let chunk_end = offset
            .checked_add(12)
            .and_then(|base| base.checked_add(length))
            .filter(|end| *end <= png.len())
            .ok_or(ProtocolError::InvalidHeader)?;
        let kind = &png[offset + 4..offset + 8];
        let data = &png[offset + 8..offset + 8 + length];
        if dimensions.is_none() {
            if kind != b"IHDR" || length != 13 {
                return Err(ProtocolError::InvalidHeader);
            }
            let width = u32::from_be_bytes(
                data[..4]
                    .try_into()
                    .map_err(|_| ProtocolError::InvalidHeader)?,
            );
            let height = u32::from_be_bytes(
                data[4..8]
                    .try_into()
                    .map_err(|_| ProtocolError::InvalidHeader)?,
            );
            if width == 0 || height == 0 || width > 3_840 || height > 2_160 {
                return Err(ProtocolError::InvalidHeader);
            }
            dimensions = Some((width, height));
        } else if kind == b"IHDR" {
            return Err(ProtocolError::InvalidHeader);
        }
        if kind == b"IDAT" {
            idat = true;
        }
        if kind == b"IEND" {
            if length != 0 || chunk_end != png.len() {
                return Err(ProtocolError::InvalidHeader);
            }
            ended = true;
            break;
        }
        offset = chunk_end;
    }
    if !idat || !ended {
        return Err(ProtocolError::InvalidHeader);
    }
    dimensions.ok_or(ProtocolError::InvalidHeader)
}

pub fn read_login_manager_request(
    mut reader: impl Read,
) -> Result<LoginManagerRequest, ProtocolError> {
    let header = read_header(&mut reader)?;
    let mut fields = header.split_ascii_whitespace();
    if fields.next() != Some("v1") {
        return Err(ProtocolError::InvalidHeader);
    }
    match fields.next() {
        Some("authenticate") => read_authenticate_body(reader, fields),
        Some("authenticate-settings") => read_authenticate_settings_body(reader, fields),
        Some("system-action") => {
            let action = match fields.next() {
                Some("restart") => SystemAction::Restart,
                Some("power-off") => SystemAction::PowerOff,
                _ => return Err(ProtocolError::InvalidHeader),
            };
            if fields.next().is_some() {
                return Err(ProtocolError::InvalidHeader);
            }
            Ok(LoginManagerRequest::SystemAction(action))
        }
        Some("set-login-background") => {
            let length = parse_length(
                fields.next(),
                MAX_LOGIN_BACKGROUND_BYTES,
                "login background",
            )?;
            if fields.next().is_some() {
                return Err(ProtocolError::InvalidHeader);
            }
            let mut png = vec![0_u8; length];
            reader.read_exact(&mut png)?;
            Ok(LoginManagerRequest::SetLoginBackground(png))
        }
        _ => Err(ProtocolError::InvalidHeader),
    }
}

pub fn read_authenticate_request(reader: impl Read) -> Result<AuthenticateRequest, ProtocolError> {
    match read_login_manager_request(reader)? {
        LoginManagerRequest::Authenticate(request) => Ok(request),
        LoginManagerRequest::SystemAction(_) | LoginManagerRequest::SetLoginBackground(_) => {
            Err(ProtocolError::InvalidHeader)
        }
    }
}

fn read_header(mut reader: impl Read) -> Result<String, ProtocolError> {
    let mut header = Vec::with_capacity(64);
    loop {
        let mut byte = [0_u8; 1];
        if reader.read_exact(&mut byte).is_err() || header.len() >= 96 {
            return Err(ProtocolError::InvalidHeader);
        }
        if byte[0] == b'\n' {
            break;
        }
        header.push(byte[0]);
    }
    String::from_utf8(header).map_err(|_| ProtocolError::InvalidHeader)
}

fn read_authenticate_body<'a>(
    mut reader: impl Read,
    mut fields: impl Iterator<Item = &'a str>,
) -> Result<LoginManagerRequest, ProtocolError> {
    let username_len = parse_length(fields.next(), MAX_USERNAME_BYTES, "username")?;
    let password_len = parse_length(fields.next(), MAX_PASSWORD_BYTES, "password")?;
    let session_len = parse_length(fields.next(), MAX_SESSION_ID_BYTES, "session")?;
    if fields.next().is_some() || username_len + password_len + session_len > MAX_FRAME_BYTES {
        return Err(ProtocolError::InvalidHeader);
    }
    let mut body = vec![0_u8; username_len + password_len + session_len];
    reader.read_exact(&mut body)?;
    let session_start = username_len + password_len;
    let session = String::from_utf8(body[session_start..].to_vec())
        .map_err(|_| ProtocolError::InvalidUtf8)?;
    validate_session_id(&session)?;
    let username =
        String::from_utf8(body[..username_len].to_vec()).map_err(|_| ProtocolError::InvalidUtf8)?;
    let password = SecretBytes::new(body[username_len..session_start].to_vec())?;
    body.fill(0);
    Ok(LoginManagerRequest::Authenticate(AuthenticateRequest {
        username,
        password,
        session,
        presentation: None,
    }))
}

fn read_authenticate_settings_body<'a>(
    mut reader: impl Read,
    mut fields: impl Iterator<Item = &'a str>,
) -> Result<LoginManagerRequest, ProtocolError> {
    let username_len = parse_length(fields.next(), MAX_USERNAME_BYTES, "username")?;
    let password_len = parse_length(fields.next(), MAX_PASSWORD_BYTES, "password")?;
    let session_len = parse_length(fields.next(), MAX_SESSION_ID_BYTES, "session")?;
    let background_len = parse_length(
        fields.next(),
        MAX_PRESENTATION_BACKGROUND_BYTES,
        "presentation background",
    )?;
    let clock_format = fields
        .next()
        .and_then(LoginClockFormat::parse)
        .ok_or(ProtocolError::InvalidHeader)?;
    let reduced_motion = parse_enabled(fields.next()).ok_or(ProtocolError::InvalidHeader)?;
    let high_contrast = parse_enabled(fields.next()).ok_or(ProtocolError::InvalidHeader)?;
    if fields.next().is_some()
        || username_len + password_len + session_len + background_len > MAX_FRAME_BYTES
    {
        return Err(ProtocolError::InvalidHeader);
    }
    let mut body = vec![0_u8; username_len + password_len + session_len + background_len];
    reader.read_exact(&mut body)?;
    let password_start = username_len;
    let session_start = password_start + password_len;
    let background_start = session_start + session_len;
    let username = String::from_utf8(body[..password_start].to_vec())
        .map_err(|_| ProtocolError::InvalidUtf8)?;
    let password = SecretBytes::new(body[password_start..session_start].to_vec())?;
    let session = String::from_utf8(body[session_start..background_start].to_vec())
        .map_err(|_| ProtocolError::InvalidUtf8)?;
    validate_session_id(&session)?;
    let background = String::from_utf8(body[background_start..].to_vec())
        .map_err(|_| ProtocolError::InvalidUtf8)?;
    validate_presentation_background(&background)?;
    body.fill(0);
    Ok(LoginManagerRequest::Authenticate(AuthenticateRequest {
        username,
        password,
        session,
        presentation: Some(LoginPresentation {
            background: (!background.is_empty()).then_some(background),
            clock_format,
            reduced_motion,
            high_contrast,
        }),
    }))
}

fn enabled_id(enabled: bool) -> &'static str {
    if enabled { "enabled" } else { "disabled" }
}

fn parse_enabled(value: Option<&str>) -> Option<bool> {
    match value {
        Some("enabled") => Some(true),
        Some("disabled") => Some(false),
        _ => None,
    }
}

fn validate_presentation_background(value: &str) -> Result<(), ProtocolError> {
    if value.len() > MAX_PRESENTATION_BACKGROUND_BYTES {
        return Err(ProtocolError::FieldTooLong("presentation background"));
    }
    if !value.is_empty()
        && !value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Err(ProtocolError::InvalidHeader);
    }
    Ok(())
}

fn parse_length(
    value: Option<&str>,
    limit: usize,
    field: &'static str,
) -> Result<usize, ProtocolError> {
    let value = value
        .ok_or(ProtocolError::InvalidHeader)?
        .parse::<usize>()
        .map_err(|_| ProtocolError::InvalidHeader)?;
    if value > limit {
        return Err(ProtocolError::FieldTooLong(field));
    }
    Ok(value)
}

fn validate_request_fields(
    username: &[u8],
    password: &[u8],
    session: &[u8],
) -> Result<(), ProtocolError> {
    if username.len() > MAX_USERNAME_BYTES {
        return Err(ProtocolError::FieldTooLong("username"));
    }
    if password.len() > MAX_PASSWORD_BYTES {
        return Err(ProtocolError::FieldTooLong("password"));
    }
    if session.len() > MAX_SESSION_ID_BYTES {
        return Err(ProtocolError::FieldTooLong("session"));
    }
    let session = std::str::from_utf8(session).map_err(|_| ProtocolError::InvalidUtf8)?;
    validate_session_id(session)
}

fn validate_session_id(session: &str) -> Result<(), ProtocolError> {
    if session.is_empty()
        || !session
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err(ProtocolError::InvalidSession);
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Session {
    pub id: String,
    pub name: String,
    pub command: Vec<OsString>,
}

impl Session {
    pub fn program(&self) -> &OsStr {
        &self.command[0]
    }
}

pub fn load_system_sessions(directory: &Path) -> io::Result<Vec<Session>> {
    let metadata = fs::metadata(directory)?;
    if !trusted_system_metadata(&metadata) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Wayland session directory is not root-owned and protected",
        ));
    }
    let mut paths = fs::read_dir(directory)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension() == Some(OsStr::new("desktop")))
        .collect::<Vec<_>>();
    paths.sort();
    let mut sessions = Vec::new();
    for path in paths {
        match load_system_session(&path) {
            Ok(session) => sessions.push(session),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::InvalidData | io::ErrorKind::PermissionDenied
                ) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(sessions)
}

pub fn load_system_session(path: &Path) -> io::Result<Session> {
    let metadata = fs::metadata(path)?;
    if !metadata.is_file() || !trusted_system_metadata(&metadata) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "session entry is not a protected root-owned regular file",
        ));
    }
    let id = path
        .file_stem()
        .and_then(OsStr::to_str)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid session filename"))?
        .to_owned();
    validate_session_id(&id)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid session identifier"))?;
    let contents = fs::read_to_string(path)?;
    parse_session_entry(&id, &contents)
}

fn trusted_system_metadata(metadata: &fs::Metadata) -> bool {
    metadata.uid() == 0 && metadata.mode() & 0o022 == 0
}

pub fn parse_session_entry(id: &str, contents: &str) -> io::Result<Session> {
    validate_session_id(id)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid session identifier"))?;
    let mut in_desktop_entry = false;
    let mut name = None;
    let mut command = None;
    let mut hidden = false;
    let mut try_exec = None;
    for line in contents.lines() {
        let line = line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_desktop_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_desktop_entry || line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key {
            "Name" => name = Some(value.trim().to_owned()),
            "Exec" => command = Some(parse_exec(value.trim())?),
            "TryExec" => try_exec = Some(PathBuf::from(value.trim())),
            "Hidden" | "NoDisplay" if value.eq_ignore_ascii_case("true") => hidden = true,
            _ => {}
        }
    }
    if hidden {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "hidden session"));
    }
    let name = name
        .filter(|name| !name.is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "session entry lacks Name"))?;
    let command = command
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "session entry lacks Exec"))?;
    if let Some(program) = try_exec
        && (!program.is_absolute() || !program.exists())
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "TryExec unavailable",
        ));
    }
    Ok(Session {
        id: id.to_owned(),
        name,
        command,
    })
}

/// Strict subset of the Desktop Entry Exec grammar. Shell operators, variable
/// expansion, command substitution, and redirection are data, never syntax.
pub fn parse_exec(value: &str) -> io::Result<Vec<OsString>> {
    let mut arguments = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut escaped = false;
    for character in value.chars() {
        if escaped {
            current.push(character);
            escaped = false;
        } else {
            match character {
                '\\' => escaped = true,
                '"' => quoted = !quoted,
                ' ' | '\t' if !quoted => {
                    if !current.is_empty() {
                        arguments.push(OsString::from(std::mem::take(&mut current)));
                    }
                }
                '%' if !quoted => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "session Exec field codes are unsupported",
                    ));
                }
                _ => current.push(character),
            }
        }
    }
    if escaped || quoted {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unterminated session Exec quoting",
        ));
    }
    if !current.is_empty() {
        arguments.push(OsString::from(current));
    }
    if arguments.is_empty() || !Path::new(&arguments[0]).is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "session Exec program must be absolute",
        ));
    }
    Ok(arguments)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LifecycleState {
    Starting,
    Greeter,
    Authenticating,
    Transitioning,
    Session,
    Recovering,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LifecycleEvent {
    GreeterReady,
    Authenticate,
    AuthenticationDenied,
    AuthenticationAccepted,
    TransitionComplete,
    ChildExited,
    RecoveryComplete,
    Cancel,
}

pub fn transition(state: LifecycleState, event: LifecycleEvent) -> Option<LifecycleState> {
    use LifecycleEvent as Event;
    use LifecycleState as State;
    match (state, event) {
        (State::Starting, Event::GreeterReady) => Some(State::Greeter),
        (State::Greeter, Event::Authenticate) => Some(State::Authenticating),
        (State::Authenticating, Event::AuthenticationDenied | Event::Cancel) => {
            Some(State::Greeter)
        }
        (State::Authenticating, Event::AuthenticationAccepted) => Some(State::Transitioning),
        (State::Transitioning, Event::TransitionComplete) => Some(State::Session),
        (State::Transitioning | State::Session | State::Greeter, Event::ChildExited) => {
            Some(State::Recovering)
        }
        (State::Recovering, Event::RecoveryComplete) => Some(State::Starting),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authentication_frame_round_trips_without_debugging_the_secret() {
        let mut bytes = Vec::new();
        write_authenticate_request(&mut bytes, "alice", b"correct horse", "outpost").unwrap();
        let request = read_authenticate_request(bytes.as_slice()).unwrap();
        assert_eq!(request.username, "alice");
        assert_eq!(request.password.expose(), b"correct horse");
        assert_eq!(request.session, "outpost");
        assert_eq!(request.presentation, None);
        assert!(!format!("{request:?}").contains("correct horse"));
    }

    #[test]
    fn authentication_settings_are_bounded_and_round_trip_with_the_secret_redacted() {
        let presentation = LoginPresentation {
            background: Some("aurora-fold".to_owned()),
            clock_format: LoginClockFormat::TwelveHour,
            reduced_motion: true,
            high_contrast: false,
        };
        let mut bytes = Vec::new();
        write_authenticate_request_with_presentation(
            &mut bytes,
            "alice",
            b"correct horse",
            "outpost",
            &presentation,
        )
        .unwrap();
        let request = read_authenticate_request(bytes.as_slice()).unwrap();
        assert_eq!(request.username, "alice");
        assert_eq!(request.password.expose(), b"correct horse");
        assert_eq!(request.session, "outpost");
        assert_eq!(request.presentation, Some(presentation));
        assert!(!format!("{request:?}").contains("correct horse"));

        let invalid = LoginPresentation {
            background: Some("../private".to_owned()),
            ..LoginPresentation::default()
        };
        assert_eq!(
            write_authenticate_request_with_presentation(
                Vec::new(),
                "alice",
                b"secret",
                "outpost",
                &invalid,
            )
            .unwrap_err(),
            ProtocolError::InvalidHeader
        );
    }

    #[test]
    fn authentication_frame_rejects_lengths_before_allocating_the_body() {
        let frame = format!("v1 authenticate {} 0 7\n", MAX_USERNAME_BYTES + 1);
        assert_eq!(
            read_authenticate_request(frame.as_bytes()).unwrap_err(),
            ProtocolError::FieldTooLong("username")
        );
    }

    #[test]
    fn authentication_frame_rejects_path_like_session_identifiers() {
        let mut bytes = Vec::new();
        assert_eq!(
            write_authenticate_request(&mut bytes, "alice", b"secret", "../evil").unwrap_err(),
            ProtocolError::InvalidSession
        );
    }

    #[test]
    fn system_actions_are_explicit_bounded_frames() {
        for action in [SystemAction::Restart, SystemAction::PowerOff] {
            let mut bytes = Vec::new();
            write_system_action_request(&mut bytes, action).unwrap();
            assert!(matches!(
                read_login_manager_request(bytes.as_slice()).unwrap(),
                LoginManagerRequest::SystemAction(parsed) if parsed == action
            ));
        }
        assert_eq!(
            read_login_manager_request(b"v1 system-action shell\n".as_slice()).unwrap_err(),
            ProtocolError::InvalidHeader
        );
    }

    #[test]
    fn login_background_frame_is_bounded_and_binary_safe() {
        let png = b"\x89PNG\r\n\x1a\nexample\nbytes";
        let mut frame = Vec::new();
        write_login_background_request(&mut frame, png).unwrap();
        assert!(matches!(
            read_login_manager_request(frame.as_slice()).unwrap(),
            LoginManagerRequest::SetLoginBackground(parsed) if parsed == png
        ));
        let oversized = format!(
            "v1 set-login-background {}\n",
            MAX_LOGIN_BACKGROUND_BYTES + 1
        );
        assert_eq!(
            read_login_manager_request(oversized.as_bytes()).unwrap_err(),
            ProtocolError::FieldTooLong("login background")
        );
    }

    #[test]
    fn login_background_png_requires_bounded_complete_structure() {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend_from_slice(&13_u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&1920_u32.to_be_bytes());
        png.extend_from_slice(&1080_u32.to_be_bytes());
        png.extend_from_slice(&[8, 2, 0, 0, 0]);
        png.extend_from_slice(&[0; 4]);
        png.extend_from_slice(&1_u32.to_be_bytes());
        png.extend_from_slice(b"IDAT");
        png.push(0);
        png.extend_from_slice(&[0; 4]);
        png.extend_from_slice(&0_u32.to_be_bytes());
        png.extend_from_slice(b"IEND");
        png.extend_from_slice(&[0; 4]);
        assert_eq!(validate_login_background_png(&png), Ok((1920, 1080)));
        assert_eq!(
            validate_login_background_png(&png[..png.len() - 1]),
            Err(ProtocolError::InvalidHeader)
        );
        png[16..20].copy_from_slice(&4000_u32.to_be_bytes());
        assert_eq!(
            validate_login_background_png(&png),
            Err(ProtocolError::InvalidHeader)
        );
    }

    #[test]
    fn session_entry_uses_an_argv_without_shell_interpretation() {
        let session = parse_session_entry(
            "outpost",
            "[Desktop Entry]\nName=Outpost\nExec=/usr/local/bin/outpost-session --mode \"normal user\";touch /tmp/no\n",
        )
        .unwrap();
        assert_eq!(session.name, "Outpost");
        assert_eq!(
            session.command,
            [
                OsString::from("/usr/local/bin/outpost-session"),
                OsString::from("--mode"),
                OsString::from("normal user;touch"),
                OsString::from("/tmp/no")
            ]
        );
    }

    #[test]
    fn session_entry_rejects_relative_programs_and_field_codes() {
        for exec in ["outpost-session", "/usr/bin/session %U"] {
            let error =
                parse_session_entry("bad", &format!("[Desktop Entry]\nName=Bad\nExec={exec}\n"))
                    .unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        }
    }

    #[test]
    fn hidden_session_is_not_available() {
        assert_eq!(
            parse_session_entry(
                "hidden",
                "[Desktop Entry]\nName=Hidden\nExec=/usr/bin/true\nHidden=true\n",
            )
            .unwrap_err()
            .kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn lifecycle_requires_authentication_before_transition_and_session() {
        assert_eq!(
            transition(LifecycleState::Starting, LifecycleEvent::GreeterReady),
            Some(LifecycleState::Greeter)
        );
        assert_eq!(
            transition(
                LifecycleState::Greeter,
                LifecycleEvent::AuthenticationAccepted
            ),
            None
        );
        assert_eq!(
            transition(LifecycleState::Greeter, LifecycleEvent::Authenticate),
            Some(LifecycleState::Authenticating)
        );
        assert_eq!(
            transition(
                LifecycleState::Authenticating,
                LifecycleEvent::AuthenticationAccepted
            ),
            Some(LifecycleState::Transitioning)
        );
        assert_eq!(
            transition(
                LifecycleState::Transitioning,
                LifecycleEvent::TransitionComplete
            ),
            Some(LifecycleState::Session)
        );
    }

    #[test]
    fn child_failure_always_enters_bounded_recovery() {
        for state in [
            LifecycleState::Greeter,
            LifecycleState::Transitioning,
            LifecycleState::Session,
        ] {
            assert_eq!(
                transition(state, LifecycleEvent::ChildExited),
                Some(LifecycleState::Recovering)
            );
        }
        assert_eq!(
            transition(LifecycleState::Recovering, LifecycleEvent::RecoveryComplete),
            Some(LifecycleState::Starting)
        );
    }
}
