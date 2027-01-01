//! Native rail context menu, bound to a stable workspace/window identity.
use super::*;

pub fn attach(button: &Button, workspace: usize, window: u64) {
    let click = GestureClick::new();
    click.set_button(3);
    let weak = button.downgrade();
    click.connect_pressed(move |gesture, _, x, y| {
        gesture.set_state(gtk::EventSequenceState::Claimed);
        if let Some(button) = weak.upgrade() {
            present(&button, workspace, window, x, y);
        }
    });
    button.add_controller(click);
}

fn present(button: &Button, workspace: usize, window: u64, x: f64, y: f64) {
    let popover = gtk::Popover::new();
    popover.add_css_class("outpost-file-context-menu");
    popover.set_has_arrow(false);
    popover.set_autohide(true);
    popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    popover.set_parent(button);
    let actions = GtkBox::new(Orientation::Vertical, 1);
    for (title, action) in [
        ("Show window", "show"),
        ("Minimize", "minimize"),
        ("Maximize", "maximize"),
        ("Restore size", "restore"),
        ("Close window", "close"),
        ("Kill application…", "kill"),
    ] {
        if action == "close" {
            actions.append(&Separator::new(Orientation::Horizontal));
        }
        let item = Button::with_label(title);
        item.add_css_class("outpost-file-context-action");
        let weak = popover.downgrade();
        let owner = button.downgrade();
        item.connect_clicked(move |_| {
            if let Some(popover) = weak.upgrade() {
                popover.popdown();
            }
            if let Some(owner) = owner.upgrade() {
                if action == "kill" {
                    confirm_kill(&owner, workspace, window);
                    return;
                }
                settings_command(
                    &owner,
                    format!("v1 window-action {workspace} {window} {action}\n"),
                    |_| {},
                );
            }
        });
        actions.append(&item);
    }
    popover.set_child(Some(&actions));
    popover.connect_closed(|popover| {
        let popover = popover.clone();
        glib::idle_add_local_once(move || popover.unparent());
    });
    popover.popup();
}

fn confirm_kill(owner: &Button, workspace: usize, window: u64) {
    // Rail dialogs must be Wayland popups, not additional shell toplevels:
    // the compositor reserves shell toplevels for the rail itself.
    let popover = gtk::Popover::new();
    popover.add_css_class("outpost-file-context-menu");
    popover.set_has_arrow(false);
    popover.set_parent(owner);
    let content = GtkBox::new(Orientation::Vertical, 12);
    let warning = Label::new(Some(
        "Kill this application?\nAll its windows will close. Unsaved work will be lost.",
    ));
    warning.set_wrap(true);
    warning.set_max_width_chars(36);
    content.append(&warning);
    let buttons = GtkBox::new(Orientation::Horizontal, 8);
    for (title, kill) in [("Cancel", false), ("Kill application", true)] {
        let action = Button::with_label(title);
        if kill {
            action.add_css_class("destructive-action");
        }
        let weak = popover.downgrade();
        let owner = owner.downgrade();
        action.connect_clicked(move |_| {
            if let Some(popover) = weak.upgrade() {
                popover.popdown();
            }
            if kill && let Some(owner) = owner.upgrade() {
                settings_command(
                    &owner,
                    format!("v1 window-action {workspace} {window} kill\n"),
                    |_| {},
                );
            }
        });
        buttons.append(&action);
    }
    content.append(&buttons);
    popover.set_child(Some(&content));
    popover.connect_closed(|popover| {
        let popover = popover.clone();
        glib::idle_add_local_once(move || popover.unparent());
    });
    popover.popup();
    if let Some(cancel) = buttons.first_child() {
        cancel.grab_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overview::tests::{descendants, settle};
    use std::io::{Read, Write};
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    };

    #[test]
    #[ignore = "requires isolated GTK display"]
    fn native_menu_dispatches_exact_window_and_confirms_kill() {
        gtk::init().unwrap();
        let commands = Arc::new(Mutex::new(Vec::<String>::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let socket = outpost_tokens::runtime_path(CONTROL_SOCKET_FILE);
        fs::create_dir_all(socket.parent().unwrap()).unwrap();
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        listener.set_nonblocking(true).unwrap();
        let recorded = commands.clone();
        let stopped = stop.clone();
        let server = std::thread::spawn(move || {
            while !stopped.load(Ordering::Relaxed) {
                if let Ok((mut stream, _)) = listener.accept() {
                    stream
                        .set_read_timeout(Some(Duration::from_secs(2)))
                        .unwrap();
                    let mut request = String::new();
                    stream.read_to_string(&mut request).unwrap();
                    recorded.lock().unwrap().push(request);
                    stream.write_all(b"ok\n").unwrap();
                } else {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
        });
        let window = gtk::Window::builder()
            .default_width(500)
            .default_height(300)
            .build();
        let button = Button::with_label("Editor");
        window.set_child(Some(&button));
        attach(&button, 2, 73);
        window.present();
        settle();
        for (label, action) in [
            ("Show window", "show"),
            ("Minimize", "minimize"),
            ("Maximize", "maximize"),
            ("Restore size", "restore"),
            ("Close window", "close"),
        ] {
            // Exercise the actual installed right-click handler, without a
            // primary click that would first activate or reorder the window.
            let controller = button
                .observe_controllers()
                .iter::<glib::Object>()
                .filter_map(Result::ok)
                .filter_map(|object| object.downcast::<GestureClick>().ok())
                .find(|gesture| gesture.button() == 3)
                .unwrap();
            let count = commands.lock().unwrap().len();
            controller.emit_by_name::<()>("pressed", &[&1_i32, &10_f64, &10_f64]);
            settle();
            assert_eq!(
                commands.lock().unwrap().len(),
                count,
                "right click must not activate"
            );
            let item = descendants(button.upcast_ref())
                .into_iter()
                .filter_map(|widget| widget.downcast::<Button>().ok())
                .find(|button| button.label().as_deref() == Some(label))
                .unwrap();
            item.emit_clicked();
            settle();
            assert_eq!(
                commands.lock().unwrap().last().unwrap(),
                &format!("v1 window-action 2 73 {action}\n")
            );
        }
        for response in [gtk::ResponseType::Cancel, gtk::ResponseType::Accept] {
            let before = commands.lock().unwrap().len();
            // The same menu works when the rail button contains only an icon.
            if response == gtk::ResponseType::Cancel {
                button.set_child(Some(&Image::from_icon_name(
                    "application-x-executable-symbolic",
                )));
            } else {
                button.set_label("Editor");
            }
            present(&button, 2, 73, 10.0, 10.0);
            settle();
            let kill = descendants(button.upcast_ref())
                .into_iter()
                .filter_map(|widget| widget.downcast::<Button>().ok())
                .find(|button| button.label().as_deref() == Some("Kill application…"))
                .unwrap();
            kill.emit_clicked();
            settle();
            assert_eq!(commands.lock().unwrap().len(), before);
            let title = if response == gtk::ResponseType::Accept {
                "Kill application"
            } else {
                "Cancel"
            };
            let confirm = descendants(button.upcast_ref())
                .into_iter()
                .filter_map(|widget| widget.downcast::<Button>().ok())
                .find(|button| button.label().as_deref() == Some(title))
                .unwrap();
            confirm.emit_clicked();
            settle();
            assert_eq!(
                commands.lock().unwrap().len(),
                before + usize::from(response == gtk::ResponseType::Accept)
            );
        }
        assert_eq!(
            commands.lock().unwrap().last().unwrap(),
            "v1 window-action 2 73 kill\n"
        );
        window.close();
        settle();
        stop.store(true, Ordering::Relaxed);
        server.join().unwrap();
    }
}
