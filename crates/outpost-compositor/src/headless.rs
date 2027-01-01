//! Test-build memory output. Composition still uses DirectOutput::draw and Pixman.
use super::*;
use smithay::output::{Mode, Output, PhysicalProperties, Scale, Subpixel};

pub(super) fn requested_size() -> Result<Option<Size<i32, Physical>>, Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().collect();
    let Some(index) = args.iter().position(|arg| arg == "--test-headless") else {
        return Ok(None);
    };
    if !cfg!(feature = "test-headless") {
        return Err("headless testing is unavailable in this build".into());
    }
    let value = args.get(index + 1).ok_or("missing headless WIDTHxHEIGHT")?;
    Ok(Some(parse_size(value)?))
}

fn parse_size(value: &str) -> Result<Size<i32, Physical>, Box<dyn std::error::Error>> {
    let (width, height) = value.split_once('x').ok_or("expected WIDTHxHEIGHT")?;
    let (width, height): (i32, i32) = (width.parse()?, height.parse()?);
    if !(320..=4096).contains(&width) || !(240..=2160).contains(&height) {
        return Err("headless dimensions are outside the test limits".into());
    }
    Ok((width, height).into())
}

pub(super) fn memory_output(
    size: Size<i32, Physical>,
    background: &str,
) -> Result<DirectOutput, Box<dyn std::error::Error>> {
    if !cfg!(feature = "test-headless") {
        return Err("headless testing is unavailable in this build".into());
    }
    let chrome_state = OverviewChromeState {
        tint: workspace_tint(background),
        captions: Vec::new(),
        active: vec![true, true],
    };
    let wallpaper = create_overview_wallpaper(size, background)?;
    let chrome = create_overview_chrome(
        size,
        size,
        1.0,
        &wallpaper,
        (0, 0).into(),
        chrome_state.clone(),
    )?;
    Ok(DirectOutput {
        seat_fd: None,
        privacy: false,
        cursor: None,
        gpu: None,
        device: None,
        heads: Vec::new(),
        canvas: std::array::from_fn(|_| vec![0; size.w as usize * size.h as usize * 4]),
        waiting: Vec::new(),
        front: 0,
        flip_pending: false,
        flip_deadline: None,
        pending_damage: [
            vec![Rectangle::from_size(size)],
            vec![Rectangle::from_size(size)],
        ],
        physical_size: size,
        size,
        scale: 1.0,
        overview_wallpaper: wallpaper,
        overview_chrome: chrome,
        overview_chrome_state: chrome_state,
        overview_captions: Vec::new(),
        overview_hover_overlay: None,
        overview_hover_state: (vec![true, true], None),
        overview_menu_buffer: None,
        overview_menu_state: None,
        workspace_close_confirmation_buffer: None,
        workspace_close_confirmation_state: None,
        zoom_notice: None,
        notification_toasts: None,
        session_transition_overlays: vec![create_session_transition_overlay(size)?],
        session_animation_started: Instant::now(),
        session_animation_enabled: true,
        sleep_transition_overlay: MemoryRenderBuffer::from_slice(
            &[0, 0, 0, 255],
            Fourcc::Argb8888,
            (1, 1),
            1,
            Transform::Normal,
            None,
        ),
    })
}

pub(super) fn publish_output(
    monitors: &mut Vec<displays::Monitor>,
    output: &DirectOutput,
    display: &DisplayHandle,
) {
    let bounds = core_rect(output.size);
    if monitors.is_empty() {
        let wl_output = Output::new(
            "headless".into(),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "Outpost test".into(),
                model: "Memory output".into(),
            },
        );
        let global = wl_output.create_global::<State>(display);
        monitors.push(displays::Monitor {
            output: wl_output,
            global,
            bounds,
        });
    }
    let monitor = &mut monitors[0];
    let mode = Mode {
        size: output.physical_size,
        refresh: 60_000,
    };
    monitor.bounds = bounds;
    monitor.output.change_current_state(
        Some(mode),
        Some(Transform::Normal),
        Some(Scale::Fractional(output.scale)),
        Some((0, 0).into()),
    );
    monitor.output.set_preferred(mode);
}

#[cfg(feature = "test-headless")]
fn bind_input(
    runtime: &Path,
) -> Result<std::os::unix::net::UnixListener, Box<dyn std::error::Error>> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let parent = runtime.parent().ok_or("missing runtime directory")?;
    let metadata = fs::symlink_metadata(parent)?;
    if !metadata.is_dir()
        || metadata.uid() != unsafe { libc::geteuid() }
        || metadata.mode() & 0o077 != 0
    {
        return Err("headless runtime must be a private directory owned by the test user".into());
    }
    match fs::DirBuilder::new().mode(0o700).create(runtime) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            let metadata = fs::symlink_metadata(runtime)?;
            if !metadata.is_dir()
                || metadata.uid() != unsafe { libc::geteuid() }
                || metadata.mode() & 0o077 != 0
            {
                return Err("unsafe headless test directory".into());
            }
            // A previous OLM session may have exited while logind retained the
            // user's runtime directory. Never replace a live test endpoint.
            match UnixStream::connect(runtime.join("input.sock")) {
                Ok(_) => return Err("headless test endpoint is already active".into()),
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
                    ) => {}
                Err(error) => return Err(error.into()),
            }
            match fs::remove_file(runtime.join("input.sock")) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        Err(error) => return Err(error.into()),
    }
    let listener = std::os::unix::net::UnixListener::bind(runtime.join("input.sock"))?;
    listener.set_nonblocking(true)?;
    Ok(listener)
}

/// Only compiled into explicitly requested test builds. No semantic action RPCs.
#[cfg(feature = "test-headless")]
pub(super) fn install_input(
    event_loop: &EventLoop<State>,
) -> Result<(), Box<dyn std::error::Error>> {
    let runtime = outpost_tokens::runtime_path("outpost-headless-test");
    let listener = bind_input(&runtime)?;
    event_loop.handle().insert_source(
        smithay::reexports::calloop::generic::Generic::new(
            listener,
            smithay::reexports::calloop::Interest::READ,
            smithay::reexports::calloop::Mode::Level,
        ),
        move |_, listener, state| {
            // Bound work even if a faulty test client connects repeatedly.
            for _ in 0..8 {
                let (mut stream, _) = match listener.accept() {
                    Ok(connection) => connection,
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                    Err(error) => return Err(error),
                };
                stream.set_read_timeout(Some(Duration::from_millis(50)))?;
                stream.set_write_timeout(Some(Duration::from_millis(50)))?;
                let result = read_command(&mut stream)
                    .and_then(|command| dispatch(state, &command, &runtime));
                let reply = match result {
                    Ok(reply) => reply,
                    Err(error) => format!("error {error}\n"),
                };
                let _ = stream.write_all(reply.as_bytes());
            }
            Ok(smithay::reexports::calloop::PostAction::Continue)
        },
    )?;
    Ok(())
}

#[cfg(feature = "test-headless")]
fn read_command(stream: &mut UnixStream) -> io::Result<String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    let deadline = Instant::now() + Duration::from_millis(50);
    for _ in 0..256 {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "command deadline exceeded",
            ));
        }
        stream.set_read_timeout(Some(remaining))?;
        let mut byte = [0];
        stream.read_exact(&mut byte)?;
        if byte[0] == b'\n' {
            return String::from_utf8(bytes).map_err(|_| io::Error::other("command is not UTF-8"));
        }
        bytes.push(byte[0]);
    }
    Err(io::Error::other("command exceeds 255 bytes"))
}

#[cfg(any(feature = "test-headless", test))]
fn parse_pointer_button(words: &[&str]) -> Option<(u32, bool)> {
    let (code, action) = match words {
        ["button", action] | ["button", "left", action] => (0x110, *action),
        ["button", "right", action] => (0x111, *action),
        ["button", "middle", action] => (0x112, *action),
        _ => return None,
    };
    match action {
        "down" => Some((code, true)),
        "up" => Some((code, false)),
        _ => None,
    }
}

#[cfg(feature = "test-headless")]
fn dispatch(state: &mut State, command: &str, runtime: &Path) -> io::Result<String> {
    use smithay::backend::input::KeyState;
    let words: Vec<_> = command.split_whitespace().collect();
    let time = state.start_time.elapsed().as_millis() as u32;
    let invalid = || io::Error::other("invalid test input command");
    match words.as_slice() {
        ["pointer", x, y] => {
            let x: f64 = x.parse().map_err(|_| invalid())?;
            let y: f64 = y.parse().map_err(|_| invalid())?;
            if !x.is_finite()
                || !y.is_finite()
                || x < 0.
                || y < 0.
                || x >= f64::from(state.output.physical_size.w)
                || y >= f64::from(state.output.physical_size.h)
            {
                return Err(invalid());
            }
            if state.input_deliverable_for(None, None, true) {
                state.process_absolute_motion(
                    (x / state.output.scale, y / state.output.scale).into(),
                    time,
                );
            }
        }
        ["button", ..] => {
            let (code, pressed) = parse_pointer_button(&words).ok_or_else(invalid)?;
            let button = if pressed {
                ButtonState::Pressed
            } else {
                ButtonState::Released
            };
            if state.input_deliverable_for(Some((1, code, pressed)), Some(button), true) {
                state.process_pointer_button(code, button, time);
            }
        }
        ["key", code, action @ ("down" | "up")] => {
            // XKB keycodes, matching KeyboardKeyEvent::key_code, not keysyms.
            let code: u32 = code.parse().map_err(|_| invalid())?;
            if !(8..=255).contains(&code) {
                return Err(invalid());
            }
            let pressed = *action == "down";
            if state.input_deliverable_for(Some((0, code, pressed)), None, true) {
                state.process_keyboard(
                    code.into(),
                    if pressed {
                        KeyState::Pressed
                    } else {
                        KeyState::Released
                    },
                    time,
                );
            }
        }
        ["snapshot"] => return Ok(snapshot(state)),
        ["capture"] => {
            let size = state.output.physical_size;
            let pixels = state.output.canvas[state.output.front].clone();
            let image = cairo::ImageSurface::create_for_data(
                pixels,
                cairo::Format::Rgb24,
                size.w,
                size.h,
                size.w * 4,
            )
            .map_err(io::Error::other)?;
            let temporary = runtime.join("frame.tmp");
            image
                .write_to_png(&mut File::create(&temporary)?)
                .map_err(io::Error::other)?;
            fs::rename(temporary, runtime.join("frame.png"))?;
        }
        _ => return Err(invalid()),
    }
    Ok("ok\n".into())
}

#[cfg(feature = "test-headless")]
fn snapshot(state: &State) -> String {
    let mut result = format!(
        "v1\t{}\t{}\t{}\t{}\n",
        state.output.physical_size.w,
        state.output.physical_size.h,
        state.output.scale,
        state.metrics.output_frames
    );
    let mut record = |surface: &WlSurface, geometry: CoreRect| {
        let Some(client) = surface.client() else {
            return;
        };
        let Ok(credentials) = client.get_credentials(&state.display_handle) else {
            return;
        };
        let title = with_states(surface, |states| {
            states
                .data_map
                .get::<XdgToplevelSurfaceData>()
                .and_then(|data| data.lock().ok())
                .and_then(|data| data.title.clone())
                .unwrap_or_default()
        });
        let title: String = title
            .as_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let origin = surface_tree_origin(geometry, xdg_window_geometry(surface));
        result.push_str(&format!(
            "surface\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            credentials.pid,
            title,
            origin.0,
            origin.1,
            geometry.x,
            geometry.y,
            geometry.width,
            geometry.height
        ));
    };
    if let ViewMode::Workspace(index) = state.view_mode {
        let scene = state.workspace_models[index].scene_plan();
        for entry in scene.entries() {
            let role = match entry.target {
                SceneTarget::Client(window) => SurfaceRole::Client(window),
                SceneTarget::Rail => SurfaceRole::Rail,
                SceneTarget::EmptyState => SurfaceRole::Empty,
                _ => continue,
            };
            if let Some(surface) = state
                .surfaces
                .iter()
                .find(|s| s.workspace == index && s.role == role)
            {
                record(&surface.surface, entry.geometry);
            }
        }
        for popup in state.popups.iter().filter(|p| p.workspace == index) {
            record(&popup.surface, popup.geometry);
        }
    }
    if state.native_shell_drawn() {
        for (surface, geometry) in state.native_shell.surfaces() {
            record(&surface, geometry);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_buttons_preserve_linux_codes_and_reject_invalid_input() {
        assert_eq!(
            parse_pointer_button(&["button", "down"]),
            Some((0x110, true))
        );
        assert_eq!(
            parse_pointer_button(&["button", "middle", "down"]),
            Some((0x112, true))
        );
        assert_eq!(
            parse_pointer_button(&["button", "middle", "up"]),
            Some((0x112, false))
        );
        assert_eq!(
            parse_pointer_button(&["button", "right", "up"]),
            Some((0x111, false))
        );
        assert_eq!(parse_pointer_button(&["button", "middle", "click"]), None);
        assert_eq!(parse_pointer_button(&["button", "unknown", "down"]), None);
    }

    #[test]
    #[cfg(feature = "test-headless")]
    fn input_restart_preserves_live_endpoint_and_rejects_unsafe_directories() {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};
        let root = env::temp_dir().join(format!("outpost-headless-socket-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        let runtime = root.join("input");
        let listener = bind_input(&runtime).unwrap();
        assert!(
            bind_input(&runtime).is_err(),
            "must not replace a live listener"
        );
        drop(listener);
        drop(bind_input(&runtime).expect("stale socket must be recoverable"));
        fs::set_permissions(&runtime, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(
            bind_input(&runtime).is_err(),
            "public input directory must fail"
        );
        fs::remove_dir_all(&runtime).unwrap();
        symlink(&root, &runtime).unwrap();
        assert!(bind_input(&runtime).is_err(), "symlink must fail");
        fs::remove_file(&runtime).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(bind_input(&runtime).is_err(), "public parent must fail");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn dimensions_bound_memory_and_reject_invalid_geometry() {
        assert_eq!(parse_size("1280x800").unwrap(), (1280, 800).into());
        for value in [
            "",
            "1280",
            "0x800",
            "320x0",
            "-1x800",
            "4097x800",
            "1280x2161",
            "1280x800x2",
            "999999999999x800",
        ] {
            assert!(parse_size(value).is_err(), "accepted {value}");
        }
    }

    #[test]
    #[cfg(not(feature = "test-headless"))]
    fn production_build_rejects_memory_output() {
        assert!(memory_output((1280, 800).into(), "default").is_err());
    }
}
