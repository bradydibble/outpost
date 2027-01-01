//! Login-only branding, animated by GTK's presentation clock.
use super::*;

const LOGO_PATH: &str = "/etc/outpost/login-logo.png";
const ANIMATION_PATH: &str = "/etc/outpost/login-animation";
const MAX_LOGO_BYTES: u64 = 8 * 1024 * 1024;

fn smooth(value: f64) -> f64 {
    let x = value.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

// One complete pulse is guaranteed before revealing the already-built form.
fn frame(seconds: f64, reduced: bool) -> (f64, f64) {
    let reveal = smooth((seconds - 2.4) / 0.4);
    let logo = if reduced {
        smooth(seconds / 0.4)
    } else if seconds < 0.4 {
        0.8 * smooth(seconds / 0.4)
    } else {
        let phase = ((seconds - 0.4) / 1.0).clamp(0.0, 1.0);
        0.8 + 0.2 * (std::f64::consts::PI * phase).sin().powi(2)
    };
    (logo, 1.0 - reveal)
}

fn valid_png_header(bytes: &[u8]) -> bool {
    if bytes.len() < 33 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return false;
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    width > 0 && height > 0 && width <= 4096 && height <= 4096
}

fn custom_logo(path: &std::path::Path) -> Option<gdk::Texture> {
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_LOGO_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_LOGO_BYTES || !valid_png_header(&bytes) {
        return None;
    }
    gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes)).ok()
}

// Four fixed names keep administrator assets ordered and decoding bounded.
fn sequence(directory: &std::path::Path) -> Option<Vec<gdk::Texture>> {
    (1..=4)
        .map(|index| custom_logo(&directory.join(format!("{index:02}.png"))))
        .collect()
}

fn logo_frames() -> (Vec<gdk::Texture>, bool) {
    if let Some(frames) = sequence(std::path::Path::new(ANIMATION_PATH)) {
        return (frames, false);
    }
    if let Some(texture) = custom_logo(std::path::Path::new(LOGO_PATH)) {
        return (vec![texture], false);
    }
    let frames = [
        include_bytes!("../assets/login-animation/01.png").as_slice(),
        include_bytes!("../assets/login-animation/02.png").as_slice(),
        include_bytes!("../assets/login-animation/03.png").as_slice(),
        include_bytes!("../assets/login-animation/04.png").as_slice(),
    ]
    .into_iter()
    .map(|bytes| {
        gdk::Texture::from_bytes(&glib::Bytes::from_static(bytes)).expect("bundled logo PNG")
    })
    .collect();
    (frames, true)
}

fn sequence_index(seconds: f64, reduced: bool, count: usize) -> usize {
    if reduced || count <= 1 {
        return 0;
    }
    (((seconds - 0.4).max(0.0) / 0.5) as usize) % count
}

fn logo_stack(duration: u32) -> (gtk::Stack, usize, bool) {
    let (frames, caption) = logo_frames();
    let count = frames.len();
    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::Crossfade);
    stack.set_transition_duration(duration);
    stack.set_halign(Align::Center);
    for (index, texture) in frames.iter().enumerate() {
        let image = Image::from_paintable(Some(texture));
        image.set_pixel_size(240);
        stack.add_named(&image, Some(&index.to_string()));
    }
    stack.set_visible_child_name("0");
    (stack, count, caption)
}

pub fn waiting_logo(reduced: Rc<Cell<bool>>, login: &Overlay) -> gtk::Stack {
    let (stack, count, _) = logo_stack(5000);
    let login = login.downgrade();
    let next = Cell::new(0_i64);
    let selected = Cell::new(0_usize);
    stack.add_tick_callback(move |stack, clock| {
        let active = login.upgrade().is_some_and(|login| login.is_sensitive());
        if reduced.get() || !active || count <= 1 {
            stack.set_transition_duration(0);
            // Also finish an in-flight return to frame zero immediately.
            if stack.is_transition_running() && count > 1 {
                stack.set_visible_child_name(&((selected.get() + 1) % count).to_string());
            }
            stack.set_visible_child_name("0");
            selected.set(0);
            next.set(0);
        } else if clock.frame_time() >= next.get() && !stack.is_transition_running() {
            stack.set_transition_duration(5000);
            selected.set((selected.get() + 1) % count);
            stack.set_visible_child_name(&selected.get().to_string());
            next.set(clock.frame_time() + 5_000_000);
        }
        glib::ControlFlow::Continue
    });
    stack
}

pub fn install(overlay: &Overlay, login: &Overlay, focus: &Entry, reduced: bool) {
    animate(overlay, login, focus, reduced, false);
}

pub fn depart(overlay: &Overlay, login: &Overlay, focus: &Entry, reduced: bool) {
    animate(overlay, login, focus, reduced, true);
}

fn departure_frame(seconds: f64, reduced: bool) -> (f64, f64) {
    let (logo, _) = frame((seconds - 0.4).clamp(0.0, 1.4), reduced);
    (logo, smooth(seconds / 0.4))
}

fn animate(overlay: &Overlay, login: &Overlay, focus: &Entry, reduced: bool, exiting: bool) {
    let cover = GtkBox::new(Orientation::Vertical, 0);
    cover.add_css_class("startup-cover");
    cover.set_hexpand(true);
    cover.set_vexpand(true);
    let center = GtkBox::new(Orientation::Vertical, 20);
    center.set_halign(Align::Center);
    center.set_valign(Align::Center);
    center.set_hexpand(true);
    center.set_vexpand(true);
    let (stack, count, caption) = logo_stack(if reduced { 0 } else { 200 });
    center.append(&stack);
    if caption {
        let name = Label::new(Some("OUTPOST"));
        name.add_css_class("brand-name");
        center.append(&name);
    }
    center.set_opacity(0.0);
    cover.append(&center);
    cover.set_opacity(if exiting { 0.0 } else { 1.0 });
    overlay.add_overlay(&cover);
    login.set_sensitive(false);
    let overlay = overlay.downgrade();
    let login = login.downgrade();
    let focus = focus.downgrade();
    let started = Cell::new(None);
    let exported = Cell::new(0_u8);
    cover.add_tick_callback(move |cover, clock| {
        let start = started.get().unwrap_or_else(|| {
            let now = clock.frame_time();
            started.set(Some(now));
            now
        });
        let elapsed = (clock.frame_time() - start).max(0) as f64 / 1_000_000.0;
        let (logo_alpha, cover_alpha) = if exiting {
            departure_frame(elapsed, reduced)
        } else {
            frame(elapsed, reduced)
        };
        let sequence_time = if exiting { elapsed - 0.4 } else { elapsed };
        let index = sequence_index(sequence_time, reduced, count).to_string();
        if stack.visible_child_name().as_deref() != Some(index.as_str()) {
            stack.set_visible_child_name(&index);
        }
        // Prepare branding-only frames before authentication. Never export the
        // login form, credentials, or a desktop framebuffer across identities.
        let frame_index = sequence_index(sequence_time, reduced, count);
        if !exiting
            && elapsed >= 0.4
            && !stack.is_transition_running()
            && exported.get() & (1 << frame_index) == 0
            && publish_handoff_frame(cover, frame_index).is_ok()
        {
            exported.set(exported.get() | (1 << frame_index));
        }
        center.set_opacity(logo_alpha);
        cover.set_opacity(cover_alpha);
        if !exiting && elapsed >= 2.8 {
            if let Some(login) = login.upgrade() {
                login.set_sensitive(true);
            }
            if let Some(overlay) = overlay.upgrade() {
                overlay.remove_overlay(cover);
            }
            if let Some(focus) = focus.upgrade() {
                focus.grab_focus();
            }
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
}

fn publish_handoff_frame(cover: &GtkBox, index: usize) -> Result<(), Box<dyn std::error::Error>> {
    // Snapshot only this branding widget. The login form and credentials are
    // siblings and can never be included in the transferred image.
    let snapshot = gtk::Snapshot::new();
    gtk::WidgetPaintable::new(Some(cover)).snapshot(
        &snapshot,
        f64::from(cover.width()),
        f64::from(cover.height()),
    );
    let native = cover
        .native()
        .ok_or("branding widget has no native surface")?;
    let renderer = native.renderer().ok_or("branding widget has no renderer")?;
    let texture = renderer.render_texture(snapshot.to_node().ok_or("empty branding frame")?, None);
    let bytes = texture.save_to_png_bytes();
    outpost_login_manager::handoff::dimensions(bytes.as_ref()).ok_or("branding frame too large")?;
    let path = outpost_login_manager::handoff::frame_path(
        &outpost_tokens::runtime_path(outpost_login_manager::handoff::SOURCE_NAME),
        index,
    );
    let temporary = path.with_extension("new");
    std::fs::write(&temporary, bytes.as_ref())?;
    std::fs::rename(temporary, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequence_keeps_looping_during_slow_startup() {
        for (time, expected) in [
            (0.0, 0),
            (0.4, 0),
            (0.91, 1),
            (1.41, 2),
            (1.91, 3),
            (2.2, 3),
            (2.41, 0),
            (2.91, 1),
            (8.91, 1),
            (9.41, 2),
            (9.91, 3),
            (10.41, 0),
        ] {
            assert_eq!(sequence_index(time, false, 4), expected);
            assert_eq!(sequence_index(time, true, 4), 0);
            assert_eq!(sequence_index(time, false, 1), 0);
        }
    }

    #[test]
    fn black_start_and_full_pulse_precede_login_reveal() {
        assert_eq!(frame(0.0, false), (0.0, 1.0));
        assert_eq!(frame(0.4, false), (0.8, 1.0));
        assert_eq!(frame(0.9, false), (1.0, 1.0));
        assert_eq!(frame(1.4, false), (0.8, 1.0));
        assert!((frame(2.6, false).1 - 0.5).abs() < 1e-9);
        assert_eq!(frame(2.81, false).1, 0.0);
        assert_eq!(frame(10.0, false).1, 0.0);
    }

    #[test]
    fn departure_holds_the_logo_after_one_complete_pulse() {
        assert_eq!(departure_frame(0.0, false), (0.0, 0.0));
        assert_eq!(departure_frame(0.4, false), (0.0, 1.0));
        assert!((departure_frame(1.3, false).0 - 1.0).abs() < 1e-9);
        assert!((departure_frame(1.8, false).0 - 0.8).abs() < 1e-9);
        assert_eq!(
            departure_frame(
                outpost_tokens::LOGIN_HANDOFF_ANIMATION_MS as f64 / 1000.0,
                false
            ),
            (0.8, 1.0)
        );
    }

    #[test]
    fn reduced_motion_has_no_pulse_and_same_readable_hold() {
        assert_eq!(frame(0.0, true), (0.0, 1.0));
        for time in [0.4, 0.9, 1.4] {
            assert_eq!(frame(time, true), (1.0, 1.0));
        }
    }

    #[test]
    fn replacement_logo_accepts_arbitrary_aspect_ratios_with_bounded_decode() {
        let mut header = vec![0; 33];
        header[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        header[12..16].copy_from_slice(b"IHDR");
        for (w, h, valid) in [
            (800_u32, 200_u32, true),
            (200, 800, true),
            (0, 20, false),
            (5000, 100, false),
        ] {
            header[16..20].copy_from_slice(&w.to_be_bytes());
            header[20..24].copy_from_slice(&h.to_be_bytes());
            assert_eq!(valid_png_header(&header), valid);
        }
        assert!(!valid_png_header(b"not an image"));
    }
}

#[cfg(test)]
mod asset_tests {
    use super::*;

    #[test]
    #[ignore = "exports bundled PNG frames from the existing native logo; requires OUTPOST_LOGO_EXPORT_DIR"]
    fn export_logo_frames() {
        gtk::init().unwrap();
        let directory = std::path::PathBuf::from(env::var_os("OUTPOST_LOGO_EXPORT_DIR").unwrap());
        std::fs::create_dir_all(&directory).unwrap();
        let provider = gtk::CssProvider::new();
        provider.load_from_data(&stylesheet());
        gtk::style_context_add_provider_for_display(
            &gdk::Display::default().unwrap(),
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_USER + 2,
        );
        let canvas = GtkBox::new(Orientation::Vertical, 0);
        canvas.set_size_request(256, 256);
        let mark = four_square_mark();
        mark.set_halign(Align::Center);
        mark.set_valign(Align::Center);
        mark.set_vexpand(true);
        canvas.append(&mark);
        let window = gtk::Window::builder()
            .decorated(false)
            .child(&canvas)
            .build();
        window.present();
        for (frame, selected) in [2, 4, 3, 1].into_iter().enumerate() {
            let mut tile = mark.first_child();
            while let Some(child) = tile {
                if child.has_css_class(&format!("tile-{selected}")) {
                    child.add_css_class("emphasized");
                } else {
                    child.remove_css_class("emphasized");
                }
                tile = child.next_sibling();
            }
            for _ in 0..20 {
                while glib::MainContext::default().iteration(false) {}
                std::thread::sleep(Duration::from_millis(5));
            }
            let snapshot = gtk::Snapshot::new();
            gtk::WidgetPaintable::new(Some(&canvas)).snapshot(&snapshot, 256.0, 256.0);
            window
                .renderer()
                .unwrap()
                .render_texture(
                    snapshot.to_node().unwrap(),
                    Some(&gtk::graphene::Rect::new(0.0, 0.0, 256.0, 256.0)),
                )
                .save_to_png(directory.join(format!("{:02}.png", frame + 1)))
                .unwrap();
        }
        window.close();
    }
}

#[cfg(test)]
mod native_tests {
    use super::*;

    #[test]
    #[ignore = "requires isolated GTK display"]
    fn splash_holds_then_releases_login_and_loads_transparent_png() {
        gtk::init().unwrap();
        let provider = gtk::CssProvider::new();
        provider.load_from_data(&stylesheet());
        gtk::style_context_add_provider_for_display(
            &gdk::Display::default().unwrap(),
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_USER + 2,
        );
        let pixels = glib::Bytes::from_owned([255_u8, 180, 40, 128].repeat(16));
        let texture = gdk::MemoryTexture::new(8, 2, gdk::MemoryFormat::R8g8b8a8, &pixels, 32);
        let path = std::env::temp_dir().join(format!("outpost-splash-{}.png", std::process::id()));
        texture.save_to_png(&path).unwrap();
        let decoded = custom_logo(&path).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (8, 2));
        std::fs::write(&path, b"invalid PNG").unwrap();
        assert!(custom_logo(&path).is_none());
        std::fs::remove_file(&path).unwrap();
        assert!(custom_logo(&path).is_none());

        let directory = std::env::temp_dir().join(format!("outpost-frames-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        for index in 1..=4 {
            texture
                .save_to_png(directory.join(format!("{index:02}.png")))
                .unwrap();
        }
        assert_eq!(sequence(&directory).unwrap().len(), 4);
        std::fs::write(directory.join("03.png"), b"invalid").unwrap();
        assert!(sequence(&directory).is_none());
        std::fs::remove_dir_all(directory).unwrap();
        let (frames, _) = logo_frames();
        assert_eq!(frames.len(), 4);

        let login = Overlay::new();
        let entry = Entry::new();
        login.set_child(Some(&entry));
        let overlay = Overlay::new();
        overlay.set_child(Some(&login));
        install(&overlay, &login, &entry, false);
        assert!(!login.is_sensitive());
        let window = gtk::Window::builder()
            .decorated(false)
            .default_width(800)
            .default_height(600)
            .child(&overlay)
            .build();
        window.present();
        let started = std::time::Instant::now();
        let mut captured = false;
        let cover = overlay.last_child().unwrap();
        let stack = cover
            .first_child()
            .unwrap()
            .first_child()
            .unwrap()
            .downcast::<gtk::Stack>()
            .unwrap();
        let mut observed = std::collections::BTreeSet::new();
        let mut crossfaded = false;
        while started.elapsed() < Duration::from_millis(3400) {
            while glib::MainContext::default().iteration(false) {}
            observed.insert(stack.visible_child_name().unwrap().to_string());
            crossfaded |= stack.is_transition_running();
            if started.elapsed() < Duration::from_millis(2400) {
                assert!(!login.is_sensitive());
            }
            if !captured && started.elapsed() >= Duration::from_millis(850) {
                captured = true;
                if let Some(path) = env::var_os("OUTPOST_SPLASH_CAPTURE") {
                    let snapshot = gtk::Snapshot::new();
                    gtk::WidgetPaintable::new(Some(&window)).snapshot(
                        &snapshot,
                        f64::from(window.width()),
                        f64::from(window.height()),
                    );
                    window
                        .renderer()
                        .unwrap()
                        .render_texture(snapshot.to_node().unwrap(), None)
                        .save_to_png(path)
                        .unwrap();
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            observed.into_iter().collect::<Vec<_>>(),
            ["0", "1", "2", "3"]
        );
        assert!(crossfaded);
        assert!(login.is_sensitive());
        assert_eq!(overlay.first_child(), overlay.last_child());
        let reduced = Rc::new(Cell::new(false));
        let waiting = waiting_logo(Rc::clone(&reduced), &login);
        login.add_overlay(&waiting);
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_millis(5300) {
            while glib::MainContext::default().iteration(false) {}
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(waiting.transition_duration(), 5000);
        assert_eq!(waiting.visible_child_name().as_deref(), Some("2"));
        reduced.set(true);
        for _ in 0..20 {
            while glib::MainContext::default().iteration(false) {}
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(waiting.visible_child_name().as_deref(), Some("0"));
        assert!(!waiting.is_transition_running());
        login.remove_overlay(&waiting);
        depart(&overlay, &login, &entry, false);
        let started = std::time::Instant::now();
        let departure_cover = overlay.last_child().unwrap();
        let departure_stack = departure_cover
            .first_child()
            .unwrap()
            .first_child()
            .unwrap()
            .downcast::<gtk::Stack>()
            .unwrap();
        let mut later_frames = std::collections::BTreeSet::new();
        while started.elapsed() < Duration::from_millis(6000) {
            while glib::MainContext::default().iteration(false) {}
            assert!(!login.is_sensitive());
            if started.elapsed() > Duration::from_millis(3400) {
                later_frames.insert(departure_stack.visible_child_name().unwrap().to_string());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            later_frames.len(),
            4,
            "departure must keep looping after the first cycle"
        );
        let cover = overlay.last_child().unwrap();
        assert_ne!(overlay.first_child(), overlay.last_child());
        assert_eq!(cover.opacity(), 1.0);
        assert!((cover.first_child().unwrap().opacity() - 0.8).abs() < 0.01);
        let path = outpost_tokens::runtime_path(outpost_login_manager::handoff::SOURCE_NAME);
        let mut images = Vec::new();
        for index in 0..4 {
            let frame_path = outpost_login_manager::handoff::frame_path(&path, index);
            let texture = custom_logo(&frame_path)
                .unwrap_or_else(|| panic!("branding frame {index} prepared before authentication"));
            assert_eq!((texture.width(), texture.height()), (800, 600));
            images.push(std::fs::read(frame_path).unwrap());
        }
        for pair in images.windows(2) {
            assert_ne!(pair[0], pair[1]);
        }
        if let Some(capture) = env::var_os("OUTPOST_HANDOFF_CAPTURE") {
            std::fs::copy(&path, capture).unwrap();
        }
        window.close();
    }
}
