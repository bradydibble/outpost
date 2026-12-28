//! Global Settings editor. Only the compositor applies and confirms display modes.
use super::*;
use outpost_platform::monitors::{Screen, normalize};
use std::cell::RefCell;

type Mode = (u16, u16, u32);
#[derive(Clone)]
struct Display {
    screen: Screen,
    modes: Vec<Mode>,
}
fn inventory(lines: Vec<String>) -> Result<Vec<Display>, String> {
    let displays = lines
        .iter()
        .map(|line| {
            let mut parts = line.split_whitespace();
            let screen = Screen::parse(parts.next()?)?;
            let mut modes = vec![screen.mode];
            for item in parts {
                let mut values = item.split(',');
                let mode = (
                    values.next()?.parse().ok()?,
                    values.next()?.parse().ok()?,
                    values.next()?.parse().ok()?,
                );
                if !modes.contains(&mode) {
                    modes.push(mode);
                }
            }
            Some(Display { screen, modes })
        })
        .collect::<Option<Vec<_>>>()
        .filter(|v| !v.is_empty())
        .ok_or("No connected displays reported.")?;
    Ok(displays)
}
#[derive(Clone, Copy)]
struct Map {
    x: f64,
    y: f64,
    scale: f64,
}
fn map(displays: &[Display], width: i32, height: i32) -> Map {
    let (mut left, mut top, mut right, mut bottom) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for d in displays {
        let s = &d.screen;
        let (w, h) = s.extent();
        left = left.min(s.x);
        top = top.min(s.y);
        right = right.max(s.x + w);
        bottom = bottom.max(s.y + h);
    }
    let scale = ((width - 32) as f64 / f64::from(right - left))
        .min((height - 32) as f64 / f64::from(bottom - top))
        .max(0.0001);
    Map {
        x: (width as f64 - (right + left) as f64 * scale) / 2.,
        y: (height as f64 - (bottom + top) as f64 * scale) / 2.,
        scale,
    }
}
fn snap(displays: &[Display], index: usize, x: i32, y: i32) -> (i32, i32) {
    let (w, h) = displays[index].screen.extent();
    let mut best = (i64::MAX, x, y);
    for (i, d) in displays.iter().enumerate() {
        if i == index {
            continue;
        }
        let s = &d.screen;
        let (u, v) = s.extent();
        let align = |a: i32, b: i32, c: i32| {
            if (a - b).abs() < 60 {
                b
            } else if (a - c).abs() < 60 {
                c
            } else {
                a
            }
        };
        let ax = align(x, s.x, s.x + u - w);
        let ay = align(y, s.y, s.y + v - h);
        for (px, py) in [(s.x - w, ay), (s.x + u, ay), (ax, s.y - h), (ax, s.y + v)] {
            if px + w < s.x
                || px > s.x + u
                || py + h < s.y
                || py > s.y + v
                || ((px + w == s.x || px == s.x + u) && (py + h == s.y || py == s.y + v))
            {
                continue;
            }
            if displays.iter().enumerate().any(|(j, b)| {
                let t = &b.screen;
                let (a, b) = t.extent();
                j != index && px < t.x + a && px + w > t.x && py < t.y + b && py + h > t.y
            }) {
                continue;
            }
            let distance = i64::from(x - px).pow(2) + i64::from(y - py).pow(2);
            best = best.min((distance, px, py));
        }
    }
    (best.1, best.2)
}
fn dropdown(items: Vec<String>, current: usize, change: impl Fn(usize) + 'static) -> gtk::DropDown {
    let d = gtk::DropDown::from_strings(&items.iter().map(String::as_str).collect::<Vec<_>>());
    d.set_selected(current as u32);
    d.connect_selected_notify(move |d| {
        let index = d.selected() as usize;
        if index < items.len() {
            change(index);
        }
    });
    d
}
fn clear(group: &GtkBox) {
    while let Some(child) = group.first_child() {
        group.remove(&child);
    }
}
fn row() -> GtkBox {
    GtkBox::new(Orientation::Horizontal, 8)
}
fn root_status(root: &GtkBox, text: &str) {
    clear(root);
    let info = Label::new(Some(text));
    info.set_wrap(true);
    root.append(&info);
}
fn load(root: &GtkBox) {
    if !root.is_sensitive() {
        return;
    }
    root_status(root, "Reading displays…");
    let weak = root.downgrade();
    settings_work(
        root,
        || {
            let status = request_command("v1 monitors status\n")?;
            if status
                .first()
                .is_some_and(|s| s == "pending" || s.starts_with("confirm "))
            {
                return Ok(None);
            }
            inventory(request_command_with_limit("v1 monitors list\n", 65536)?).map(Some)
        },
        move |result| {
            let Some(root) = weak.upgrade() else { return };
            match result {
                Ok(Some(list)) => editor(&root, list),
                Ok(None) => confirmation(&root),
                Err(e) => {
                    root_status(&root, &e);
                    reload_button(&root, &root);
                }
            }
        },
    );
}
fn reload_button(root: &GtkBox, bar: &GtkBox) {
    let b = settings_action("Refresh");
    let weak = root.downgrade();
    b.connect_clicked(move |_| {
        if let Some(root) = weak.upgrade() {
            load(&root);
        }
    });
    bar.append(&b);
}
fn confirmation(root: &GtkBox) {
    root_status(root, "Applying display settings…");
    let label = root.first_child().unwrap().downcast::<Label>().unwrap();
    let bar = row();
    let failure = Label::new(None);
    failure.set_wrap(true);
    root.append(&failure);
    let keep = settings_action("Keep changes");
    keep.set_sensitive(false);
    let revert = settings_action("Revert");
    bar.append(&keep);
    bar.append(&revert);
    root.append(&bar);
    for (button, command) in [(&keep, "keep"), (&revert, "revert")] {
        let weak = root.downgrade();
        let failure = failure.clone();
        button.connect_clicked(move |_| {
            let Some(root) = weak.upgrade() else { return };
            let weak = root.downgrade();
            let failure = failure.clone();
            settings_work(
                &root,
                move || send_command(&format!("v1 monitors {command}\n")),
                move |result| {
                    let Some(root) = weak.upgrade() else { return };
                    match result {
                        Ok(()) => delayed_load(&root),
                        Err(e) => failure.set_text(&e),
                    }
                },
            );
        });
    }
    let weak = root.downgrade();
    glib::timeout_add_local(Duration::from_millis(500), move || {
        let Some(root) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if label.parent().is_none() || !root.is_mapped() {
            return glib::ControlFlow::Break;
        }
        if !root.is_sensitive() || !label.is_sensitive() {
            return glib::ControlFlow::Continue;
        }
        let weak = root.downgrade();
        let keep = keep.clone();
        let label = label.clone();
        settings_work(
            &label.clone(),
            || request_command("v1 monitors status\n"),
            move |response| {
                let Some(root) = weak.upgrade() else { return };
                if label.parent().is_none() {
                    return;
                }
                match response {
                    Ok(lines) if lines.first().is_some_and(|s| s.starts_with("confirm ")) => {
                        keep.set_sensitive(true);
                        label.set_text(&format!(
                            "Keep this layout? Reverting in {} seconds.",
                            &lines[0][8..]
                        ));
                    }
                    Ok(lines) if lines.first().is_some_and(|s| s == "pending") => {}
                    Ok(_) => delayed_load(&root),
                    Err(e) => {
                        root_status(&root, &e);
                        reload_button(&root, &root);
                    }
                }
            },
        );
        glib::ControlFlow::Continue
    });
}
fn delayed_load(root: &GtkBox) {
    root_status(root, "Refreshing displays…");
    let weak = root.downgrade();
    glib::timeout_add_local_once(Duration::from_millis(700), move || {
        if let Some(root) = weak.upgrade() {
            load(&root);
        }
    });
}

struct Editor {
    list: RefCell<Vec<Display>>,
    selected: Cell<usize>,
    area: gtk::DrawingArea,
    fields: GtkBox,
    status: Label,
    apply: Button,
    drag: Cell<Option<(Map, i32, i32)>>,
}
impl Editor {
    fn update(&self) {
        let mut screens = self
            .list
            .borrow()
            .iter()
            .map(|d| d.screen.clone())
            .collect::<Vec<_>>();
        let result = normalize(&mut screens);
        self.apply.set_sensitive(result.is_ok());
        self.status.set_text(result.err().unwrap_or("Drag screens to arrange them. Shared edges snap together. Changes revert after 20 seconds unless kept."));
        self.area.queue_draw();
    }
    fn controls(self: &Rc<Self>) {
        clear(&self.fields);
        let i = self.selected.get();
        let list = self.list.borrow();
        let d = &list[i];
        let s = &d.screen;
        let chooser = row();
        let weak = Rc::downgrade(self);
        chooser.append(&dropdown(
            list.iter()
                .enumerate()
                .map(|(i, d)| format!("{}  {}", i + 1, d.screen.name))
                .collect(),
            i,
            move |j| {
                if let Some(e) = weak.upgrade() {
                    e.selected.set(j);
                    e.controls();
                }
            },
        ));
        let primary = settings_action(if i == 0 { "Primary" } else { "Make primary" });
        primary.set_sensitive(i != 0);
        let weak = Rc::downgrade(self);
        primary.connect_clicked(move |_| {
            if let Some(e) = weak.upgrade() {
                e.list.borrow_mut().swap(0, i);
                e.selected.set(0);
                e.controls();
            }
        });
        chooser.append(&primary);
        self.fields.append(&chooser);
        let modes = d.modes.clone();
        let weak = Rc::downgrade(self);
        let mode = dropdown(
            modes
                .iter()
                .map(|(w, h, hz)| format!("{w} × {h} · {hz} Hz"))
                .collect(),
            modes.iter().position(|m| *m == s.mode).unwrap(),
            move |j| {
                if let Some(e) = weak.upgrade() {
                    e.list.borrow_mut()[i].screen.mode = modes[j];
                    e.update();
                }
            },
        );
        let angles = [0, 90, 180, 270];
        let weak = Rc::downgrade(self);
        let rotation = dropdown(
            angles.iter().map(|a| format!("{a}°")).collect(),
            angles.iter().position(|a| *a == s.rotation).unwrap(),
            move |j| {
                if let Some(e) = weak.upgrade() {
                    e.list.borrow_mut()[i].screen.rotation = angles[j];
                    e.update();
                }
            },
        );
        let settings = row();
        settings.append(&mode);
        settings.append(&rotation);
        self.fields.append(&settings);
        let offsets = row();
        for (field, v, min, max) in [
            ("X", s.x, -16384, 16384),
            ("Y", s.y, -16384, 16384),
            ("Zoom %", s.zoom.into(), 100, 300),
        ] {
            let spin = gtk::SpinButton::with_range(min.into(), max.into(), 1.);
            spin.set_value(v.into());
            spin.set_width_chars(5);
            let weak = Rc::downgrade(self);
            spin.connect_value_changed(move |b| {
                if let Some(e) = weak.upgrade() {
                    {
                        let mut list = e.list.borrow_mut();
                        let s = &mut list[i].screen;
                        let n = b.value_as_int();
                        match field {
                            "X" => s.x = n,
                            "Y" => s.y = n,
                            _ => s.zoom = n as u16,
                        }
                    }
                    e.update();
                }
            });
            offsets.append(&Label::new(Some(field)));
            offsets.append(&spin);
        }
        self.fields.append(&offsets);
        self.update();
    }
}
fn editor(root: &GtkBox, list: Vec<Display>) {
    clear(root);
    let area = gtk::DrawingArea::new();
    area.set_content_height(208);
    area.set_hexpand(true);
    let e = Rc::new(Editor {
        list: RefCell::new(list),
        selected: Cell::new(0),
        area: area.clone(),
        fields: GtkBox::new(Orientation::Vertical, 6),
        status: Label::new(None),
        apply: settings_action("Test layout"),
        drag: Cell::new(None),
    });
    e.status.set_wrap(true);
    e.status.set_xalign(0.);
    let weak = Rc::downgrade(&e);
    area.set_draw_func(move |_, cr, w, h| {
        let Some(e) = weak.upgrade() else { return };
        let list = e.list.borrow();
        let m = e.drag.get().map_or_else(|| map(&list, w, h), |d| d.0);
        cr.set_source_rgb(0.09, 0.11, 0.15);
        let _ = cr.paint();
        for (i, d) in list.iter().enumerate() {
            let s = &d.screen;
            let (sw, sh) = s.extent();
            let (x, y) = (m.x + s.x as f64 * m.scale, m.y + s.y as f64 * m.scale);
            let (width, height) = (sw as f64 * m.scale, sh as f64 * m.scale);
            if e.selected.get() == i {
                cr.set_source_rgb(0.12, 0.44, 0.68)
            } else {
                cr.set_source_rgb(0.23, 0.30, 0.40)
            }
            cr.rectangle(x + 1., y + 1., (width - 2.).max(1.), (height - 2.).max(1.));
            let _ = cr.fill();
            cr.set_source_rgb(1., 1., 1.);
            let name = if width > 100. {
                format!("{}  {}", i + 1, s.name)
            } else {
                format!("{}", i + 1)
            };
            cr.set_font_size(14.);
            if let Ok(ext) = cr.text_extents(&name) {
                cr.move_to(x + (width - ext.width()) / 2., y + height / 2. + 5.);
                let _ = cr.show_text(&name);
            }
            if i == 0 {
                cr.rectangle(x + 2., y + 2., (width - 4.).max(1.), 3.);
                let _ = cr.fill();
            }
        }
    });
    let drag = gtk::GestureDrag::new();
    let weak = Rc::downgrade(&e);
    drag.connect_drag_begin(move |_, x, y| {
        let Some(e) = weak.upgrade() else { return };
        let list = e.list.borrow();
        let m = map(&list, e.area.width(), e.area.height());
        for (i, d) in list.iter().enumerate().rev() {
            let s = &d.screen;
            let (w, h) = s.extent();
            let (u, v) = (
                (x - m.x) / m.scale - s.x as f64,
                (y - m.y) / m.scale - s.y as f64,
            );
            if u >= 0. && u < w as f64 && v >= 0. && v < h as f64 {
                e.selected.set(i);
                e.drag.set(Some((m, s.x, s.y)));
                e.area.queue_draw();
                break;
            }
        }
    });
    let weak = Rc::downgrade(&e);
    drag.connect_drag_update(move |_, dx, dy| {
        let Some(e) = weak.upgrade() else { return };
        let Some((m, x, y)) = e.drag.get() else {
            return;
        };
        let mut list = e.list.borrow_mut();
        let i = e.selected.get();
        let offset =
            |n: i32, d: f64| (n as f64 + d / m.scale).round().clamp(-16384., 16384.) as i32;
        let (x, y) = snap(&list, i, offset(x, dx), offset(y, dy));
        list[i].screen.x = x;
        list[i].screen.y = y;
        e.area.queue_draw();
    });
    let weak = Rc::downgrade(&e);
    drag.connect_drag_end(move |_, _, _| {
        if let Some(e) = weak.upgrade() {
            e.drag.set(None);
            e.controls();
        }
    });
    area.add_controller(drag);
    root.append(&area);
    root.append(&e.fields);
    root.append(&e.status);
    let bar = row();
    let arrange = settings_action("Arrange in row");
    let weak = Rc::downgrade(&e);
    arrange.connect_clicked(move |_| {
        if let Some(e) = weak.upgrade() {
            let mut x = 0;
            for d in e.list.borrow_mut().iter_mut() {
                d.screen.x = x;
                d.screen.y = 0;
                x += d.screen.extent().0;
            }
            e.controls();
        }
    });
    bar.append(&arrange);
    reload_button(root, &bar);
    let weak = root.downgrade();
    let apply = e.apply.clone();
    let weak_editor = Rc::downgrade(&e);
    apply.connect_clicked(move |_| {
        let (Some(root), Some(e)) = (weak.upgrade(), weak_editor.upgrade()) else {
            return;
        };
        let items = e
            .list
            .borrow()
            .iter()
            .map(|d| d.screen.encode())
            .collect::<Vec<_>>()
            .join(" ");
        let weak = root.downgrade();
        settings_command(&root, format!("v1 monitors test {items}\n"), move |ok| {
            if ok && let Some(root) = weak.upgrade() {
                confirmation(&root);
            }
        });
    });
    bar.append(&apply);
    // Keep the editor alive only while this row belongs to the panel.
    e.controls();
    bar.connect_map(move |_| e.update());
    root.append(&bar);
}
pub fn panel() -> GtkBox {
    let root = GtkBox::new(Orientation::Vertical, 8);
    root.connect_map(load);
    root
}
#[test]
fn snap_vertical_and_horizontal_edges() {
    let list = inventory(vec![
        "DP-1,1920,1080,60,0,100,0,0 1920,1080,60".into(),
        "DP-2,1080,1920,60,0,100,1920,0".into(),
    ])
    .unwrap();
    assert_eq!(snap(&list, 1, 132, -1070), (132, -1920));
    assert_eq!(snap(&list, 1, 1910, 30), (1920, 0));
}

#[test]
#[ignore = "requires a private Wayland session and a test control socket"]
fn display_editor_round_trip() {
    use std::os::unix::net::UnixListener;
    assert_eq!(env::var("OUTPOST_SETTINGS_TEST").as_deref(), Ok("1"));
    let path = outpost_tokens::runtime_path(CONTROL_SOCKET_FILE);
    let listener = UnixListener::bind(&path).unwrap();
    let server = std::thread::spawn(move || {
        let mut tests = 0;
        let mut active = false;
        let mut kept = false;
        let mut reverted = false;
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut command = String::new();
            stream.read_to_string(&mut command).unwrap();
            let response = match command.trim() {
                "v1 monitors list" => {
                    "ok\nDP-1,1920,1080,60,0,100,0,0 1280,720,60\nDP-2,1080,1920,60,0,100,1920,0\n"
                }
                "v1 monitors keep" => {
                    active = false;
                    kept = true;
                    "ok\n"
                }
                "v1 monitors revert" => {
                    reverted = true;
                    "ok\n"
                }
                "v1 monitors status" if active => "ok\nconfirm 19\n",
                "v1 monitors status" => "ok\nidle\n",
                "v1 monitors test DP-1,1920,1080,60,0,100,0,0 DP-2,1080,1920,60,0,100,1920,0" => {
                    active = true;
                    tests += 1;
                    "ok\n"
                }
                other => panic!("unexpected {other}"),
            };
            stream.write_all(response.as_bytes()).unwrap();
            if kept && reverted {
                return tests;
            }
        }
        0
    });
    gtk::init().unwrap();
    let root = panel();
    let window = gtk::Window::new();
    window.set_default_size(530, 550);
    window.set_child(Some(&root));
    window.present();
    fn button(w: &gtk::Widget, name: &str) -> Option<Button> {
        if let Some(b) = w.downcast_ref::<Button>()
            && b.label().as_deref() == Some(name)
            && b.is_sensitive()
        {
            return Some(b.clone());
        }
        let mut child = w.first_child();
        while let Some(c) = child {
            if let Some(b) = button(&c, name) {
                return Some(b);
            }
            child = c.next_sibling();
        }
        None
    }
    for name in [
        "Test layout",
        "Remap",
        "Keep changes",
        "Test layout",
        "Revert",
    ] {
        let start = std::time::Instant::now();
        loop {
            while glib::MainContext::default().iteration(false) {}
            if name == "Remap" && button(root.upcast_ref(), "Keep changes").is_some() {
                root.set_visible(false);
                root.set_visible(true);
                break;
            }
            if let Some(b) = button(root.upcast_ref(), name) {
                b.emit_clicked();
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(4), "missing {name}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    assert_eq!(server.join().unwrap(), 2);
    window.close();
    fs::remove_file(path).unwrap();
}
