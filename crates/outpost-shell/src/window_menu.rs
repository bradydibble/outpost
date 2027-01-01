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
    // Restore/focus the selected window before mapping its confirmation. The
    // compositor centers rail-owned transient dialogs over that window.
    let weak = owner.downgrade();
    settings_command(
        owner,
        format!("v1 window-action {workspace} {window} show\n"),
        move |ok| {
            if !ok {
                return;
            }
            let Some(owner) = weak.upgrade() else { return };
            let Some(parent) = owner.root().and_downcast::<gtk::Window>() else {
                return;
            };
            let dialog = gtk::MessageDialog::builder()
                .transient_for(&parent)
                .modal(true)
                .destroy_with_parent(true)
                .resizable(false)
                .title("Kill application")
                .message_type(gtk::MessageType::Warning)
                .text("Kill this application?")
                .secondary_text("All its windows will close. Unsaved work will be lost.")
                .build();
            dialog.add_css_class("outpost-confirmation");
            dialog.add_button("Cancel", gtk::ResponseType::Cancel);
            let kill = dialog.add_button("Kill application", gtk::ResponseType::Accept);
            kill.add_css_class("destructive-action");
            dialog.set_default_response(gtk::ResponseType::Cancel);
            let weak = owner.downgrade();
            dialog.connect_response(move |dialog, response| {
                if response == gtk::ResponseType::Accept
                    && let Some(owner) = weak.upgrade()
                {
                    settings_command(
                        &owner,
                        format!("v1 window-action {workspace} {window} kill\n"),
                        |_| {},
                    );
                }
                dialog.close();
            });
            dialog.present();
            if let Some(cancel) = dialog.widget_for_response(gtk::ResponseType::Cancel) {
                cancel.grab_focus();
            }
        },
    );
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
        let settings = gtk::Settings::default().unwrap();
        settings.set_gtk_theme_name(Some(outpost_tokens::GTK_THEME_NAME));
        settings.set_gtk_application_prefer_dark_theme(true);
        let provider = gtk::CssProvider::new();
        provider.load_from_data(&outpost_tokens::shell_stylesheet());
        gtk::style_context_add_provider_for_display(
            &gdk::Display::default().unwrap(),
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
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
            assert_eq!(commands.lock().unwrap().len(), before + 1);
            assert_eq!(
                commands.lock().unwrap().last().unwrap(),
                "v1 window-action 2 73 show\n"
            );
            let dialog = gtk::Window::list_toplevels()
                .into_iter()
                .filter_map(|widget| widget.downcast::<gtk::MessageDialog>().ok())
                .find(|dialog| dialog.is_visible())
                .unwrap();
            assert!(dialog.is_modal());
            assert_eq!(dialog.transient_for().as_ref(), Some(&window));
            assert!(!dialog.is_resizable());
            let cancel = dialog
                .widget_for_response(gtk::ResponseType::Cancel)
                .unwrap();
            assert_eq!(gtk::prelude::GtkWindowExt::focus(&dialog), Some(cancel));
            assert!(
                dialog
                    .widget_for_response(gtk::ResponseType::Accept)
                    .unwrap()
                    .has_css_class("destructive-action")
            );
            crate::overview::tests::capture(dialog.upcast_ref(), "kill-confirmation");
            let confirm = dialog
                .widget_for_response(response)
                .unwrap()
                .downcast::<Button>()
                .unwrap();
            confirm.emit_clicked();
            settle();
            assert_eq!(
                commands.lock().unwrap().len(),
                before + 1 + usize::from(response == gtk::ResponseType::Accept)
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
        // Closing a Unix listener leaves its pathname behind. Other component
        // tests reuse this runtime directory and must be able to bind it.
        fs::remove_file(&socket).unwrap();
    }
}
