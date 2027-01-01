//! Keep credential entry keyboard-first without stealing focus from open controls.
use super::*;

pub fn restore(username: &Entry, password: &PasswordEntry) {
    if username.is_sensitive() && username.text().trim().is_empty() {
        username.grab_focus();
    } else {
        password.grab_focus();
    }
}

pub fn install(
    window: &ApplicationWindow,
    form: &Overlay,
    username: &Entry,
    password: &PasswordEntry,
) {
    username.connect_activate({
        let password = password.clone();
        move |username| restore(username, &password)
    });
    form.connect_sensitive_notify({
        let username = username.clone();
        let password = password.clone();
        move |form| {
            if form.is_sensitive() {
                restore(&username, &password);
            }
        }
    });
    window.connect_map({
        let username = username.clone();
        let password = password.clone();
        move |_| restore(&username, &password)
    });
    window.connect_is_active_notify({
        let username = username.clone();
        let password = password.clone();
        let form = form.downgrade();
        move |window| {
            // Preserve keyboard navigation in settings, banners, and dialogs.
            if window.is_active()
                && form.upgrade().is_some_and(|form| form.is_sensitive())
                && gtk::prelude::GtkWindowExt::focus(window)
                    .is_none_or(|widget| !widget.is_sensitive())
            {
                restore(&username, &password);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires isolated GTK display"]
    fn credential_focus_handles_login_unlock_and_form_return() {
        gtk::init().unwrap();
        let app = Application::builder()
            .application_id("org.resf.outpost.FocusTest")
            .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gtk::gio::Cancellable>).unwrap();
        let window = ApplicationWindow::builder().application(&app).build();
        let form = Overlay::new();
        let fields = GtkBox::new(Orientation::Vertical, 8);
        let username = Entry::new();
        let password = PasswordEntry::new();
        let button = Button::with_label("Settings");
        fields.append(&username);
        fields.append(&password);
        fields.append(&button);
        form.set_child(Some(&fields));
        window.set_child(Some(&form));
        install(&window, &form, &username, &password);
        window.present();
        let focused = |target: &gtk::Widget| {
            let focus = gtk::prelude::GtkWindowExt::focus(&window).unwrap();
            assert!(focus == *target || focus.is_ancestor(target));
        };
        focused(username.upcast_ref());
        username.emit_activate();
        focused(username.upcast_ref());
        username.set_text("outpost");
        username.emit_activate();
        focused(password.upcast_ref());
        // Failed sign-in returns to the password, preserving the username.
        button.grab_focus();
        password.set_text("");
        restore(&username, &password);
        focused(password.upcast_ref());
        // A locked session has a fixed, disabled username.
        username.set_sensitive(false);
        button.grab_focus();
        restore(&username, &password);
        focused(password.upcast_ref());
        // The startup cover disables the form; releasing it restores entry.
        username.set_sensitive(true);
        username.set_text("");
        form.set_sensitive(false);
        form.set_sensitive(true);
        focused(username.upcast_ref());
        window.close();
    }
}
