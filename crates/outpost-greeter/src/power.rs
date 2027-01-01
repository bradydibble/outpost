//! Restart and Power on the login screen. Both ask before they act.
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

use gtk::{
    AccessibleRole, Align, ApplicationWindow, Box as GtkBox, Button, Image, Label, Orientation,
    Overlay, accessible, gdk, glib, prelude::*,
};
use outpost_login_manager::SystemAction;

const DIALOG_WIDTH: i32 = 360;

/// Add the two buttons to the footer and their question on top of the content.
pub fn install(
    window: &ApplicationWindow,
    content: &Overlay,
    behind: &[&GtkBox],
    footer: &GtkBox,
    act: impl Fn(SystemAction) + 'static,
) {
    let icon = |name| {
        let icon = Image::from_icon_name(name);
        icon.set_pixel_size(20);
        icon
    };
    let restart = Button::new();
    restart.set_child(Some(&icon("view-refresh-symbolic")));
    restart.set_tooltip_text(Some("Restart"));
    restart.add_css_class("footer-icon");
    let power = Button::new();
    let label = GtkBox::new(Orientation::Horizontal, 8);
    label.append(&icon("system-shutdown-symbolic"));
    label.append(&Label::new(Some("Power")));
    power.set_child(Some(&label));
    power.add_css_class("power-action");

    let question = Question::new(window, content, behind, act);
    for (button, action) in [
        (&restart, SystemAction::Restart),
        (&power, SystemAction::PowerOff),
    ] {
        let question = Rc::clone(&question);
        // After Cancel, a mouse user can go on typing in the form.
        button.set_focus_on_click(false);
        button.connect_clicked(move |_| question.ask(action));
        footer.append(button);
    }
}

/// The footer buttons own the question. It refers to the window and the footer
/// weakly, and so do its own widgets to it.
struct Question {
    window: glib::WeakRef<ApplicationWindow>,
    behind: Vec<glib::WeakRef<GtkBox>>,
    scrim: GtkBox,
    dialog: GtkBox,
    title: Label,
    buttons: GtkBox,
    /// Cancel and the action. Each question has its own two. A key press that
    /// GTK has not delivered when the question closes can then not answer the
    /// next one.
    answers: RefCell<Option<[Button; 2]>>,
    act: Box<dyn Fn(SystemAction)>,
    previous_focus: glib::WeakRef<gtk::Widget>,
    this: Weak<Self>,
}

impl Question {
    fn new(
        window: &ApplicationWindow,
        content: &Overlay,
        behind: &[&GtkBox],
        act: impl Fn(SystemAction) + 'static,
    ) -> Rc<Self> {
        let title = Label::new(None);
        title.add_css_class("power-question-title");
        title.set_halign(Align::Start);
        let dialog = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(24)
            .accessible_role(AccessibleRole::AlertDialog)
            .width_request(DIALOG_WIDTH)
            .halign(Align::Center)
            .valign(Align::Center)
            .hexpand(true)
            .vexpand(true)
            .css_classes(["power-question"])
            .build();
        dialog.append(&title);
        let buttons = GtkBox::new(Orientation::Horizontal, 10);
        buttons.set_homogeneous(true);
        dialog.append(&buttons);
        // It covers the login form and takes the clicks meant for it.
        let scrim = GtkBox::new(Orientation::Vertical, 0);
        scrim.add_css_class("power-scrim");
        scrim.set_visible(false);
        scrim.append(&dialog);
        content.add_overlay(&scrim);

        let question = Rc::new_cyclic(|this| Self {
            window: window.downgrade(),
            behind: behind.iter().map(|widget| widget.downgrade()).collect(),
            scrim,
            dialog,
            title,
            buttons,
            answers: RefCell::new(None),
            act: Box::new(act),
            previous_focus: glib::WeakRef::new(),
            this: this.clone(),
        });
        // Before the login form, where Escape clears the fields.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(&question);
        keys.connect_key_pressed(move |_, key, _, _| match weak.upgrade() {
            Some(question) if question.scrim.is_visible() && key == gdk::Key::Escape => {
                question.close();
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        });
        window.add_controller(keys);
        question
    }

    fn ask(&self, action: SystemAction) {
        // The open question stays as it is until it has its answer.
        if self.scrim.is_visible() {
            return;
        }
        let (question, label) = match action {
            SystemAction::Restart => ("Restart this computer?", "Restart"),
            SystemAction::PowerOff => ("Power off this computer?", "Power Off"),
        };
        self.title.set_text(question);
        self.dialog.update_property(&[
            accessible::Property::Label(question),
            accessible::Property::Modal(true),
        ]);
        let cancel = self.answer("Cancel", None);
        let confirm = self.answer(label, Some(action));
        self.answers.replace(Some([cancel.clone(), confirm]));
        let window = self.window.upgrade();
        let focus = window.and_then(|window| GtkWindowExt::focus(&window));
        self.previous_focus.set(focus.as_ref());
        self.set_open(true);
        cancel.grab_focus();
    }

    fn answer(&self, label: &str, action: Option<SystemAction>) -> Button {
        let button = Button::with_label(label);
        button.set_hexpand(true);
        let this = self.this.clone();
        button.connect_clicked(move |button| {
            // The first answer closes the question.
            if let Some(question) = this.upgrade()
                && question.waits_for(button)
            {
                question.close();
                if let Some(action) = action {
                    (question.act)(action);
                }
            }
        });
        self.buttons.append(&button);
        button
    }

    fn waits_for(&self, button: &Button) -> bool {
        self.answers.borrow().iter().flatten().any(|b| b == button)
    }

    fn close(&self) {
        self.set_open(false);
        for button in self.answers.take().into_iter().flatten() {
            self.buttons.remove(&button);
        }
        match self
            .previous_focus
            .upgrade()
            .map(|w| w.downcast::<gtk::Text>())
        {
            // Plain focus selects the text of a field. The next key would then
            // replace a password that is typed halfway.
            Some(Ok(text)) => {
                text.grab_focus_without_selecting();
            }
            Some(Err(widget)) => {
                widget.grab_focus();
            }
            None => {}
        }
    }

    fn set_open(&self, open: bool) {
        self.scrim.set_visible(open);
        for widget in self.behind.iter().filter_map(glib::WeakRef::upgrade) {
            // Neither the keyboard nor a screen reader can use what is behind.
            widget.set_sensitive(!open);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    thread_local!(static DONE: RefCell<Vec<SystemAction>> = const { RefCell::new(Vec::new()) });

    #[test]
    #[ignore = "requires an isolated GTK display"]
    fn only_the_confirmed_action_runs_and_the_password_stays() {
        gtk::init().unwrap();
        let window = ApplicationWindow::builder().build();
        let form = GtkBox::new(Orientation::Vertical, 0);
        let entry = gtk::PasswordEntry::new();
        form.append(&entry);
        let content = Overlay::new();
        content.set_child(Some(&form));
        window.set_child(Some(&content));
        let question = Question::new(&window, &content, &[&form], |action| {
            DONE.with_borrow_mut(|done| done.push(action));
        });
        let answers = || question.answers.borrow().clone().unwrap();
        let (cancel, confirm) = (|| answers()[0].clone(), || answers()[1].clone());
        window.present();
        entry.set_text("half");
        entry.grab_focus();
        entry.select_region(2, 2);
        let before = GtkWindowExt::focus(&window);

        question.ask(SystemAction::PowerOff);
        let focus = GtkWindowExt::focus(&window);
        assert_eq!(focus, Some(cancel().upcast()));
        assert!(!entry.is_sensitive() && !entry.grab_focus());
        question.ask(SystemAction::Restart);
        assert_eq!(confirm().label().as_deref(), Some("Power Off"));
        cancel().emit_clicked();
        assert!(entry.is_sensitive());
        assert_eq!(GtkWindowExt::focus(&window), before);
        assert_eq!(entry.text(), "half");
        assert_eq!((entry.selection_bounds(), entry.position()), (None, 2));
        DONE.with_borrow(|done| assert!(done.is_empty()));

        // GTK delivers Enter on a button a moment later. By then the question is
        // closed and the other one is open.
        for pending in [&cancel, &confirm] as [&dyn Fn() -> Button; 2] {
            question.ask(SystemAction::Restart);
            let pending = pending();
            pending.emit_activate();
            question.close();
            question.ask(SystemAction::PowerOff);
            let until = std::time::Instant::now() + std::time::Duration::from_secs(1);
            while std::time::Instant::now() < until {
                glib::MainContext::default().iteration(false);
            }
            pending.emit_clicked();
            assert!(question.scrim.is_visible());
            question.close();
        }
        DONE.with_borrow(|done| assert!(done.is_empty()));

        // Each question acts once.
        question.ask(SystemAction::PowerOff);
        let power = confirm();
        power.emit_clicked();
        power.emit_clicked();
        question.ask(SystemAction::Restart);
        confirm().emit_clicked();
        DONE.with_borrow(|done| {
            assert_eq!(*done, [SystemAction::PowerOff, SystemAction::Restart]);
        });

        let weak = Rc::downgrade(&question);
        drop(question);
        assert!(weak.upgrade().is_none());
        window.close();
    }
}
