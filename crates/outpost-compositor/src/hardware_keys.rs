//! Standard desktop hardware keys. OS commands run on one bounded worker,
//! never on the compositor/input thread and never with elevated privileges.
pub use outpost_platform::shortcuts::Action;
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Read},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, SyncSender},
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct HeldKeys {
    down: BTreeSet<u32>,
    repeat: Option<(u32, Action, Instant)>,
}
impl HeldKeys {
    /// The release belongs to this press, even if the press changes focus.
    pub fn intercept(&mut self, code: u32) -> bool {
        self.down.insert(code)
    }

    pub fn release(&mut self, code: u32) -> bool {
        if self.repeat.is_some_and(|(key, _, _)| key == code) {
            self.repeat = None;
        }
        self.down.remove(&code)
    }
    pub fn key(
        &mut self,
        code: u32,
        action: Action,
        pressed: bool,
        now: Instant,
    ) -> Option<Action> {
        if !pressed {
            self.down.remove(&code);
            if self.repeat.is_some_and(|(key, _, _)| key == code) {
                self.repeat = None;
            }
            return None;
        }
        if !self.intercept(code) {
            return None;
        }
        if action.repeats() {
            self.repeat = Some((code, action, now + Duration::from_millis(350)));
        }
        Some(action)
    }
    pub fn tick(&mut self, now: Instant) -> Option<Action> {
        let (_, action, next) = self.repeat.as_mut()?;
        if now < *next {
            return None;
        }
        *next = now + Duration::from_millis(80);
        Some(*action)
    }
    pub fn repeating(&self) -> bool {
        self.repeat.is_some()
    }
}

pub struct Capture {
    pub pixels: Vec<u8>,
    pub width: i32,
    pub height: i32,
    pub stride: i32,
}
enum Request {
    Control(Action),
    Capture(Capture),
    AudioFeedback,
}
pub struct Worker {
    requests: SyncSender<Request>,
    results: Receiver<Result<String, String>>,
    pending: usize,
}
impl Worker {
    pub fn new() -> io::Result<Self> {
        let (tx, rx) = mpsc::sync_channel(8);
        let (results, replies) = mpsc::sync_channel(8);
        std::thread::Builder::new()
            .name("hardware-keys".into())
            .spawn(move || {
                while let Ok(action) = rx.recv() {
                    let result = match action {
                        Request::Control(action) => execute(action),
                        Request::Capture(capture) => save_capture(capture),
                        Request::AudioFeedback => audio_status("@DEFAULT_AUDIO_SINK@", "Volume"),
                    }
                    .map_err(|error| error.to_string());
                    if results.send(result).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            requests: tx,
            results: replies,
            pending: 0,
        })
    }
    pub fn submit(&mut self, action: Action) {
        // Bound the entire pipeline, including results waiting for the UI.
        if self.pending < 8 && self.requests.try_send(Request::Control(action)).is_ok() {
            self.pending += 1;
        }
    }
    pub fn audio_feedback(&mut self) {
        if self.pending < 8 && self.requests.try_send(Request::AudioFeedback).is_ok() {
            self.pending += 1;
        }
    }
    pub fn capture(&mut self, capture: Capture) {
        if self.pending == 0 && self.requests.try_send(Request::Capture(capture)).is_ok() {
            self.pending += 1;
        }
    }
    pub fn poll(&mut self) -> Option<Result<String, String>> {
        let result = self.results.try_recv().ok()?;
        self.pending = self.pending.saturating_sub(1);
        Some(result)
    }
    pub fn pending(&self) -> bool {
        self.pending != 0
    }
}
pub(super) fn run(program: &str, args: &[&str]) -> io::Result<String> {
    let mut child = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                // This sentence is shown on screen; it must not name the command.
                return Err(io::Error::other("This control is unavailable right now"));
            }
            let mut text = String::new();
            if let Some(stdout) = child.stdout.take() {
                stdout.take(4096).read_to_string(&mut text)?;
            }
            return Ok(text.trim().to_owned());
        }
        if start.elapsed() >= Duration::from_secs(2) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "Hardware control timed out",
            ));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
fn save_capture(capture: Capture) -> io::Result<String> {
    use std::os::unix::fs::OpenOptionsExt;
    let home = std::env::var_os("HOME").ok_or_else(|| io::Error::other("No home directory"))?;
    let pictures = run("xdg-user-dir", &["PICTURES"])
        .ok()
        .filter(|path| Path::new(path).is_absolute())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| Path::new(&home).join("Pictures"));
    let directory = pictures.join("Screenshots");
    fs::create_dir_all(&directory)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let path = directory.join(format!("Outpost-{stamp}.png"));
    let image = cairo::ImageSurface::create_for_data(
        capture.pixels,
        cairo::Format::Rgb24,
        capture.width,
        capture.height,
        capture.stride,
    )
    .map_err(io::Error::other)?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    if let Err(error) = image.write_to_png(&mut file) {
        let _ = fs::remove_file(&path);
        return Err(io::Error::other(error));
    }
    Ok(format!("Screenshot saved to {}", path.display()))
}
fn next_brightness(current: u32, maximum: u32, action: Action) -> u32 {
    let step = maximum.div_ceil(20).max(1);
    match action {
        Action::KeyboardToggle => {
            if current == 0 {
                maximum
            } else {
                0
            }
        }
        Action::BrightnessUp | Action::KeyboardUp => current.saturating_add(step).min(maximum),
        // Keep the display readable; keyboard lighting may be fully off.
        _ => current
            .saturating_sub(step)
            .max(if action == Action::BrightnessDown {
                step.min(maximum)
            } else {
                0
            }),
    }
}
fn brightness(action: Action, root: &Path) -> io::Result<String> {
    let keyboard = matches!(
        action,
        Action::KeyboardUp | Action::KeyboardDown | Action::KeyboardToggle
    );
    let subsystem = if keyboard { "leds" } else { "backlight" };
    let mut devices = fs::read_dir(root.join(subsystem))?
        .filter_map(Result::ok)
        .filter(|e| !keyboard || e.file_name().to_string_lossy().ends_with("::kbd_backlight"))
        .collect::<Vec<_>>();
    devices.sort_by_key(|entry| entry.file_name());
    if devices.is_empty() {
        return Err(io::Error::other("No supported brightness device"));
    }
    let mut percent = 0;
    for device in devices {
        let read = |name| -> io::Result<u32> {
            fs::read_to_string(device.path().join(name))?
                .trim()
                .parse()
                .map_err(io::Error::other)
        };
        let maximum = read("max_brightness")?;
        if maximum == 0 {
            return Err(io::Error::other(
                "Brightness device has no adjustable range",
            ));
        }
        let level = next_brightness(read("brightness")?, maximum, action);
        let name = device.file_name();
        let name = name
            .to_str()
            .ok_or_else(|| io::Error::other("Invalid brightness device"))?;
        run(
            "busctl",
            &[
                "--system",
                "--timeout=2",
                "call",
                "org.freedesktop.login1",
                "/org/freedesktop/login1/session/self",
                "org.freedesktop.login1.Session",
                "SetBrightness",
                "ssu",
                subsystem,
                name,
                &level.to_string(),
            ],
        )?;
        percent = ((u64::from(level) * 100) / u64::from(maximum)) as u32;
    }
    Ok(format!(
        "{} brightness {percent}%",
        if keyboard { "Keyboard" } else { "Display" }
    ))
}
fn wpctl(args: &[&str], subject: &str) -> io::Result<String> {
    run("wpctl", args).map_err(|error| audio_error(subject, error))
}

// wpctl does not tell why it failed. A toggle may even have worked before its status
// could not be read, so the text says nothing about the state of the device.
fn audio_error(subject: &str, error: io::Error) -> io::Error {
    match (error.kind(), subject) {
        (io::ErrorKind::TimedOut, _) => error,
        (_, "Microphone") => io::Error::other("The microphone did not respond"),
        _ => io::Error::other("The sound output did not respond"),
    }
}

fn audio_status(target: &str, subject: &str) -> io::Result<String> {
    let status = wpctl(&["get-volume", target], subject)?;
    if subject == "Volume" {
        // Shell rails watch this file; key changes update icons without polling latency.
        let _ = fs::write(outpost_tokens::runtime_path("outpost-audio-state"), &status);
    }
    if status.contains("[MUTED]") {
        return Ok(format!("{subject} muted"));
    }
    let level = status
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|n| n.is_finite())
        .ok_or_else(|| io::Error::other("Audio service returned an invalid volume"))?;
    Ok(format!("{subject} {}%", (level * 100.0).round() as u32))
}

fn volume_feedback(mut play: impl FnMut(&str) -> io::Result<String>) {
    if let Err(error) = play("pw-play")
        && error.kind() == io::ErrorKind::NotFound
    {
        let _ = play("paplay");
    }
}

pub fn play_volume_tick() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static PLAYING: AtomicBool = AtomicBool::new(false);
    if PLAYING.swap(true, Ordering::AcqRel) {
        return;
    }
    if std::thread::Builder::new()
        .name("volume-feedback".into())
        .spawn(|| {
            volume_feedback(|player| {
                run(
                    player,
                    &["/usr/share/sounds/freedesktop/stereo/audio-volume-change.oga"],
                )
            });
            PLAYING.store(false, Ordering::Release);
        })
        .is_err()
    {
        PLAYING.store(false, Ordering::Release);
    }
}

fn execute(action: Action) -> io::Result<String> {
    match action {
        Action::VolumeUp | Action::VolumeDown | Action::Mute | Action::MicMute => {
            let (target, subject) = if action == Action::MicMute {
                ("@DEFAULT_AUDIO_SOURCE@", "Microphone")
            } else {
                ("@DEFAULT_AUDIO_SINK@", "Volume")
            };
            match action {
                Action::VolumeUp => {
                    wpctl(&["set-volume", "--limit", "1.0", target, "5%+"], subject)?
                }
                Action::VolumeDown => wpctl(&["set-volume", target, "5%-"], subject)?,
                _ => wpctl(&["set-mute", target, "toggle"], subject)?,
            };
            audio_status(target, subject)
        }

        Action::Screenshot | Action::Overview | Action::Settings | Action::Lock => {
            Err(io::Error::other("Action belongs to the compositor"))
        }
        _ => brightness(action, Path::new("/sys/class")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn volume_tick_uses_pulse_compatibility_only_when_player_missing() {
        for (kind, expected) in [
            (io::ErrorKind::NotFound, vec!["pw-play", "paplay"]),
            (io::ErrorKind::TimedOut, vec!["pw-play"]),
        ] {
            let mut calls = Vec::new();
            volume_feedback(|name| {
                calls.push(name.to_owned());
                Err(kind.into())
            });
            assert_eq!(calls, expected);
        }
    }

    #[test]
    fn unavailable_and_stalled_commands_return_errors() {
        assert!(run("/nonexistent-outpost-command", &[]).is_err());
        assert_eq!(
            run("/bin/false", &[]).unwrap_err().to_string(),
            "This control is unavailable right now"
        );
        let started = Instant::now();
        assert_eq!(
            run("/bin/sleep", &["5"]).unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn audio_errors_name_the_device_and_keep_timeouts() {
        let failed = || io::Error::other("exit 1");
        assert_eq!(
            audio_error("Volume", failed()).to_string(),
            "The sound output did not respond"
        );
        assert_eq!(
            audio_error("Microphone", failed()).to_string(),
            "The microphone did not respond"
        );
        let late = io::Error::from(io::ErrorKind::TimedOut);
        assert_eq!(audio_error("Volume", late).kind(), io::ErrorKind::TimedOut);
    }

    #[test]
    fn toggles_fire_once_and_levels_repeat_until_release() {
        let mut held = HeldKeys::default();
        let now = Instant::now();
        assert_eq!(held.key(1, Action::Mute, true, now), Some(Action::Mute));
        assert_eq!(held.key(1, Action::Mute, true, now), None);
        assert_eq!(held.tick(now + Duration::from_secs(1)), None);
        held.key(1, Action::Mute, false, now);
        assert_eq!(held.key(1, Action::Mute, true, now), Some(Action::Mute));
        held.key(2, Action::VolumeUp, true, now);
        assert_eq!(held.tick(now), None);
        assert_eq!(
            held.tick(now + Duration::from_secs(1)),
            Some(Action::VolumeUp)
        );
        held.key(2, Action::VolumeUp, false, now);
        assert_eq!(held.tick(now + Duration::from_secs(2)), None);
    }
    #[test]
    fn brightness_obeys_driver_ranges_and_keeps_display_readable() {
        for max in [1, 3, 100, 65535, u32::MAX] {
            assert_eq!(next_brightness(max, max, Action::BrightnessUp), max);
            assert!(next_brightness(0, max, Action::BrightnessDown) > 0);
            assert_eq!(next_brightness(0, max, Action::KeyboardDown), 0);
            assert_eq!(next_brightness(0, max, Action::KeyboardToggle), max);
            assert_eq!(next_brightness(max, max, Action::KeyboardToggle), 0);
        }
    }
    #[test]
    fn missing_brightness_devices_report_failure() {
        assert!(
            brightness(
                Action::BrightnessUp,
                Path::new("/nonexistent-outpost-device")
            )
            .is_err()
        );
    }
}
