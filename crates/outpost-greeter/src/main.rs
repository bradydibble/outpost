#![forbid(unsafe_code)]

use std::{
    cell::{Cell, RefCell},
    env,
    io::{BufRead, Read},
    os::unix::net::UnixStream,
    rc::Rc,
    sync::{Arc, Mutex},
    time::Duration,
};

use gtk::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, DropDown, Entry, Grid, Image,
    Label, Orientation, Overlay, PasswordEntry, Picture, Popover, Spinner, StringList, Switch, gdk,
    glib, prelude::*,
};
use outpost_login_manager::{
    AuthenticationResponse, LoginClockFormat, LoginPresentation, SystemAction,
    write_authenticate_request, write_authenticate_request_with_presentation,
    write_system_action_request,
};

mod power;
mod startup;

const APPLICATION_ID: &str = "org.resf.Outpost.Greeter";
const DEFAULT_SOCKET: &str = "/run/outpost/login-manager-v1.sock";
const WALLPAPER_PATH: &str = "/usr/share/outpost/backgrounds/aurora-fold.png";
const FORM_WIDTH: i32 = 394;
const IDENTITY_WIDTH: i32 = 330;
const BANNER_MARGIN: i32 = 24;
const BANNER_GAP: i32 = 16;
const CENTER_SPACING: i32 = 209;
const MARK_TILE_SIZE: i32 = 91;
const MARK_SPACING: i32 = 13;

fn login_actions() -> (GtkBox, Button, GtkBox, Spinner, Label) {
    let actions = GtkBox::new(Orientation::Vertical, 8);
    actions.set_margin_top(31);
    let spinner = Spinner::new();
    spinner.set_opacity(0.0);
    spinner.set_size_request(20, 20);
    spinner.set_valign(Align::Center);
    let status = Label::new(None);
    status.add_css_class("login-status");
    status.set_halign(Align::Start);
    status.set_wrap(true);
    status.set_hexpand(true);
    status.set_width_chars(1);
    status.set_lines(2);
    status.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let sign_in = Button::with_label("Sign In");
    sign_in.set_hexpand(true);
    sign_in.add_css_class("suggested-action");
    let progress = GtkBox::new(Orientation::Horizontal, 8);
    // Keep the feedback row allocated even while it is empty. Hiding it
    // changes the centered form height and moves the password/button.
    progress.set_height_request(48);
    progress.set_opacity(0.0);
    progress.append(&spinner);
    progress.append(&status);
    actions.append(&sign_in);
    actions.append(&progress);
    (actions, sign_in, progress, spinner, status)
}

fn main() -> glib::ExitCode {
    let application = Application::builder()
        .application_id(APPLICATION_ID)
        .build();
    application.connect_activate(build_ui);
    application.run()
}

fn build_ui(application: &Application) {
    let lock_mode = env::var_os("OUTPOST_LOGIN_LOCK").is_some();
    let power_actions = env::var_os("OUTPOST_LOGIN_POWER_ACTIONS_DISABLED").is_none();
    let wallpaper_path = env::var_os("OUTPOST_LOGIN_BACKGROUND")
        .filter(|path| std::path::Path::new(path).is_absolute())
        .unwrap_or_else(|| WALLPAPER_PATH.into());
    let provider = gtk::CssProvider::new();
    provider.load_from_data(&stylesheet_for(Some(background_tint(
        std::path::Path::new(&wallpaper_path),
    ))));
    let display = gdk::Display::default().expect("greeter display");
    gtk::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_USER + 2,
    );

    let window = ApplicationWindow::builder()
        .application(application)
        .title("Outpost Login")
        .decorated(false)
        .build();
    window.set_widget_name("outpost-greeter");
    window.fullscreen();

    let root = Overlay::new();
    root.add_css_class("greeter-horizon");
    let reduced_motion = Rc::new(Cell::new(
        env::var_os("OUTPOST_LOGIN_REDUCED_MOTION").is_some(),
    ));
    let high_contrast = Rc::new(Cell::new(
        env::var_os("OUTPOST_LOGIN_HIGH_CONTRAST").is_some(),
    ));
    let twelve_hour_clock = Rc::new(Cell::new(
        env::var("OUTPOST_LOGIN_CLOCK_FORMAT").as_deref() == Ok("12-hour"),
    ));
    if high_contrast.get() {
        root.add_css_class("high-contrast");
    }

    let wallpaper = Picture::for_filename(&wallpaper_path);
    wallpaper.set_can_shrink(true);
    wallpaper.set_hexpand(true);
    wallpaper.set_vexpand(true);
    wallpaper.set_content_fit(gtk::ContentFit::Fill);
    root.set_child(Some(&wallpaper));
    let content = Overlay::new();
    content.set_hexpand(true);
    content.set_vexpand(true);
    root.add_overlay(&content);
    let transition_overlay = Overlay::new();
    transition_overlay.set_child(Some(&root));
    let transition_cover = GtkBox::new(Orientation::Vertical, 0);
    transition_cover.add_css_class("session-cover");
    transition_cover.set_can_target(false);
    transition_cover.set_hexpand(true);
    transition_cover.set_vexpand(true);
    transition_overlay.add_overlay(&transition_cover);
    let center = GtkBox::new(Orientation::Horizontal, CENTER_SPACING);
    center.set_halign(Align::Center);
    center.set_valign(Align::Center);
    center.set_margin_bottom(15);

    let identity = GtkBox::new(Orientation::Vertical, 4);
    identity.set_width_request(IDENTITY_WIDTH);
    identity.set_halign(Align::Center);
    identity.set_valign(Align::Center);
    let mark: gtk::Widget = if lock_mode {
        four_square_mark().upcast()
    } else {
        startup::waiting_logo(Rc::clone(&reduced_motion), &root).upcast()
    };
    mark.set_halign(Align::Center);
    identity.append(&mark);
    let name = Label::new(Some("OUTPOST"));
    name.add_css_class("brand-name");
    name.set_halign(Align::Center);
    identity.append(&name);
    let line = Label::new(Some("Local workstation"));
    line.add_css_class("brand-line");
    line.set_halign(Align::Center);
    identity.append(&line);

    let card = GtkBox::new(Orientation::Vertical, 0);
    card.add_css_class("login-form");
    card.set_width_request(FORM_WIDTH);
    card.set_valign(Align::Center);
    card.set_margin_bottom(40);
    let title = Label::new(Some("Welcome back"));
    title.add_css_class("login-title");
    title.set_halign(Align::Start);
    title.set_margin_bottom(25);
    card.append(&title);

    let username_label = Label::new(Some("Username"));
    username_label.add_css_class("field-label");
    username_label.set_halign(Align::Start);
    card.append(&username_label);
    let username = Entry::new();
    username.add_css_class("line-entry");
    username.set_input_purpose(gtk::InputPurpose::FreeForm);
    username.set_hexpand(true);
    username.set_margin_bottom(19);
    card.append(&username);
    if lock_mode {
        username.set_text(&env::var("OUTPOST_LOGIN_LOCK_USER").unwrap_or_default());
        username.set_sensitive(false);
    }
    let smart_card_only = env::var_os("OUTPOST_LOGIN_SMART_CARD_ONLY").is_some();
    let password_label = Label::new(Some(if smart_card_only {
        "Smart card PIN"
    } else {
        "Password"
    }));
    password_label.add_css_class("field-label");
    password_label.set_halign(Align::Start);
    card.append(&password_label);
    let password = PasswordEntry::builder().show_peek_icon(true).build();
    password.add_css_class("line-entry");
    password.set_hexpand(true);
    password.set_margin_bottom(27);
    card.append(&password);

    let sessions = session_choices();
    let session_model = StringList::new(
        &sessions
            .iter()
            .map(|(_, name)| name.as_str())
            .collect::<Vec<_>>(),
    );
    let session = DropDown::new(Some(session_model), None::<gtk::Expression>);
    session.set_selected(default_session_index(&sessions) as u32);
    session.set_hexpand(true);
    session.set_tooltip_text(Some("Desktop session"));

    let (actions, sign_in, progress, spinner, status) = login_actions();
    card.append(&actions);

    let submitting = Rc::new(Cell::new(false));
    let selected_background = Rc::new(Cell::new(0_u32));
    let transition_root = transition_cover.clone();
    let transition_reduced_motion = Rc::clone(&reduced_motion);
    let submit = {
        let username = username.clone();
        let password = password.clone();
        let session = session.clone();
        let sessions = sessions.clone();
        let status = status.clone();
        let spinner = spinner.clone();
        let progress = progress.clone();
        let sign_in = sign_in.clone();
        let mark = mark.clone();
        let submitting = Rc::clone(&submitting);
        let application = application.clone();
        let departure_overlay = transition_overlay.clone();
        let departure_login = root.clone();
        let twelve_hour_clock = Rc::clone(&twelve_hour_clock);
        let high_contrast = Rc::clone(&high_contrast);
        let selected_background_for_submit = Rc::clone(&selected_background);
        move || {
            if submitting.replace(true) {
                return;
            }
            status.set_text("");
            progress.set_opacity(1.0);
            spinner.set_opacity(1.0);
            spinner.start();
            sign_in.set_sensitive(false);
            mark.add_css_class("authenticating");
            let username_value = username.text().to_string();
            let password_value = password.text().as_bytes().to_vec();
            let selected = usize::try_from(session.selected()).unwrap_or_default();
            let session_id = sessions
                .get(selected)
                .map(|(id, _)| id.clone())
                .unwrap_or_else(|| "outpost".to_owned());
            let presentation = (!lock_mode).then(|| LoginPresentation {
                background: login_background_selection(selected_background_for_submit.get()),
                clock_format: if twelve_hour_clock.get() {
                    LoginClockFormat::TwelveHour
                } else {
                    LoginClockFormat::TwentyFourHour
                },
                reduced_motion: transition_reduced_motion.get(),
                high_contrast: high_contrast.get(),
            });
            let status_clone = status.clone();
            let spinner_clone = spinner.clone();
            let progress_clone = progress.clone();
            let sign_in_clone = sign_in.clone();
            let password_clone = password.clone();
            let mark_clone = mark.clone();
            let root_clone = transition_root.clone();
            let reduced_motion_clone = Rc::clone(&transition_reduced_motion);
            let submitting_clone = Rc::clone(&submitting);
            let application_clone = application.clone();
            let departure_overlay = departure_overlay.clone();
            let departure_login = departure_login.clone();
            let departure_focus = username.clone();
            let pending = Arc::new(Mutex::new(None));
            let pending_worker = Arc::clone(&pending);
            std::thread::spawn(move || {
                let response = authenticate(
                    &username_value,
                    &password_value,
                    &session_id,
                    presentation.as_ref(),
                );
                if let Ok(mut slot) = pending_worker.lock() {
                    *slot = Some(response);
                }
            });
            glib::timeout_add_local(Duration::from_millis(40), move || {
                let response = pending.lock().ok().and_then(|mut slot| slot.take());
                let Some(response) = response else {
                    return glib::ControlFlow::Continue;
                };
                spinner_clone.stop();
                spinner_clone.set_opacity(0.0);
                mark_clone.remove_css_class("authenticating");
                // After the right password the form only leaves. Enter may still
                // be down and must not sign in again.
                let again = response != AuthenticationResponse::Accepted;
                sign_in_clone.set_sensitive(again);
                submitting_clone.set(!again);
                match response {
                    AuthenticationResponse::Accepted => {
                        status_clone.set_text("Opening your workspace…");
                        mark_clone.add_css_class("accepted");
                        let reduced_motion = reduced_motion_clone.get();
                        if !reduced_motion {
                            mark_clone.add_css_class("accepted-motion");
                        }
                        if !lock_mode {
                            startup::depart(
                                &departure_overlay,
                                &departure_login,
                                &departure_focus,
                                reduced_motion,
                            );
                        } else {
                            root_clone.add_css_class(if reduced_motion {
                                "session-transition-reduced"
                            } else {
                                "session-transition"
                            });
                        }
                        if lock_mode {
                            let application = application_clone.clone();
                            glib::timeout_add_local_once(Duration::from_millis(680), move || {
                                application.quit();
                            });
                        }
                    }
                    AuthenticationResponse::Denied | AuthenticationResponse::Failed => {
                        status_clone.set_text("That sign-in could not be completed.");
                        password_clone.set_text("");
                        password_clone.grab_focus();
                    }
                }
                if status_clone.text().is_empty() {
                    progress_clone.set_opacity(0.0);
                }
                glib::ControlFlow::Break
            });
        }
    };
    sign_in.connect_clicked({
        let submit = submit.clone();
        move |_| submit()
    });
    password.connect_activate({
        let submit = submit.clone();
        move |_| submit()
    });
    username.connect_activate({
        let password = password.clone();
        move |_| {
            password.grab_focus();
        }
    });
    window.set_default_widget(Some(&sign_in));

    let key_controller = gtk::EventControllerKey::new();
    key_controller.connect_key_pressed({
        let username = username.clone();
        let password = password.clone();
        let status = status.clone();
        let submitting = Rc::clone(&submitting);
        move |_, key, _, _| {
            if key == gdk::Key::Escape && !submitting.get() {
                password.set_text("");
                status.set_text("");
                progress.set_opacity(0.0);
                // The user name of a locked session cannot be typed again.
                if lock_mode {
                    password.grab_focus();
                } else {
                    username.set_text("");
                    username.grab_focus();
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        }
    });
    window.add_controller(key_controller);
    ignore_repeated_enter(&window);

    center.append(&identity);
    center.append(&card);
    content.add_overlay(&center);

    let clock = GtkBox::new(Orientation::Vertical, 1);
    clock.add_css_class("greeter-clock");
    clock.set_halign(Align::End);
    clock.set_valign(Align::Start);
    clock.set_margin_top(18);
    clock.set_margin_end(24);
    let time_label = Label::new(None);
    time_label.add_css_class("clock-time");
    time_label.set_halign(Align::End);
    let date_label = Label::new(None);
    date_label.add_css_class("clock-date");
    date_label.set_halign(Align::End);
    clock.append(&time_label);
    clock.append(&date_label);
    update_clock(&time_label, &date_label, twelve_hour_clock.get());
    glib::timeout_add_local(Duration::from_secs(15), {
        let time_label = time_label.clone();
        let date_label = date_label.clone();
        let twelve_hour_clock = Rc::clone(&twelve_hour_clock);
        move || {
            update_clock(&time_label, &date_label, twelve_hour_clock.get());
            glib::ControlFlow::Continue
        }
    });
    content.add_overlay(&clock);

    let authentication = Label::new(Some(if lock_mode {
        "Session locked"
    } else if smart_card_only {
        "Smart-card authentication required"
    } else {
        "Local authentication"
    }));
    authentication.add_css_class("authentication-label");
    authentication.set_halign(Align::Start);
    authentication.set_valign(Align::End);
    authentication.set_margin_start(28);
    authentication.set_margin_bottom(26);
    content.add_overlay(&authentication);

    if let Ok(banner_text) = env::var("OUTPOST_LOGIN_BANNER") {
        add_banner(&content, &banner_text, &center, &clock);
    }

    let footer = GtkBox::new(Orientation::Horizontal, 18);
    footer.add_css_class("greeter-footer");
    footer.set_halign(Align::End);
    footer.set_valign(Align::End);
    footer.set_margin_end(25);
    footer.set_margin_bottom(20);
    if !lock_mode {
        let settings = gtk::MenuButton::new();
        let settings_icon = Image::from_icon_name("emblem-system-symbolic");
        settings_icon.set_pixel_size(20);
        settings.set_child(Some(&settings_icon));
        settings.set_tooltip_text(Some("Login settings"));
        settings.add_css_class("footer-icon");
        let settings_popover = Popover::new();
        settings_popover.add_css_class("login-settings-popover");
        settings_popover.set_position(gtk::PositionType::Top);
        settings.set_popover(Some(&settings_popover));
        let settings_content = GtkBox::new(Orientation::Vertical, 10);
        settings_content.set_margin_top(14);
        settings_content.set_margin_bottom(14);
        settings_content.set_margin_start(16);
        settings_content.set_margin_end(16);
        let settings_title = Label::new(Some("Login settings"));
        settings_title.add_css_class("login-settings-title");
        settings_title.set_halign(Align::Start);
        settings_content.append(&settings_title);

        settings_content.append(&login_setting_row("Session", &session));

        let background_names = std::iter::once("Current background")
            .chain(
                outpost_tokens::BACKGROUNDS
                    .iter()
                    .map(|background| background.name),
            )
            .collect::<Vec<_>>();
        let background_model = StringList::new(&background_names);
        let background = DropDown::new(Some(background_model), None::<gtk::Expression>);
        background.set_selected(0);
        background.set_sensitive(env::var_os("OUTPOST_LOGIN_BACKGROUND_LOCKED").is_none());
        background.set_hexpand(true);
        let background_row = login_setting_row("Background", &background);
        settings_content.append(&background_row);
        background.connect_selected_notify({
            let selected_background = Rc::clone(&selected_background);
            let wallpaper = wallpaper.clone();
            let current_wallpaper = wallpaper_path.clone();
            let provider = provider.clone();
            move |background| {
                let selected = background.selected();
                selected_background.set(selected);
                let path = login_background_path(selected)
                    .unwrap_or_else(|| current_wallpaper.clone().into());
                provider.load_from_data(&stylesheet_for(Some(background_tint(&path))));
                wallpaper.set_filename(Some(path));
            }
        });

        let clock_model = StringList::new(&["12-hour", "24-hour"]);
        let clock_format = DropDown::new(Some(clock_model), None::<gtk::Expression>);
        clock_format.set_selected(if twelve_hour_clock.get() { 0 } else { 1 });
        clock_format.set_sensitive(env::var_os("OUTPOST_LOGIN_CLOCK_FORMAT_LOCKED").is_none());
        clock_format.set_hexpand(true);
        let clock_row = login_setting_row("Clock", &clock_format);
        settings_content.append(&clock_row);
        clock_format.connect_selected_notify({
            let twelve_hour_clock = Rc::clone(&twelve_hour_clock);
            let time_label = time_label.clone();
            let date_label = date_label.clone();
            move |clock| {
                twelve_hour_clock.set(clock.selected() == 0);
                update_clock(&time_label, &date_label, twelve_hour_clock.get());
            }
        });

        let reduced = Switch::new();
        reduced.set_active(reduced_motion.get());
        reduced.set_sensitive(env::var_os("OUTPOST_LOGIN_REDUCED_MOTION_LOCKED").is_none());
        settings_content.append(&login_setting_row("Reduced motion", &reduced));
        reduced.connect_active_notify({
            let reduced_motion = Rc::clone(&reduced_motion);
            move |reduced| reduced_motion.set(reduced.is_active())
        });

        let contrast = Switch::new();
        contrast.set_active(high_contrast.get());
        contrast.set_sensitive(env::var_os("OUTPOST_LOGIN_HIGH_CONTRAST_LOCKED").is_none());
        settings_content.append(&login_setting_row("High contrast", &contrast));
        contrast.connect_active_notify({
            let high_contrast = Rc::clone(&high_contrast);
            let root = root.clone();
            move |contrast| {
                high_contrast.set(contrast.is_active());
                if contrast.is_active() {
                    root.add_css_class("high-contrast");
                } else {
                    root.remove_css_class("high-contrast");
                }
            }
        });
        settings_popover.set_child(Some(&settings_content));

        footer.append(&settings);
    }
    content.add_overlay(&footer);
    if !lock_mode {
        // The login manager refuses both for the unlock form.
        if power_actions {
            power::install(&window, &content, &[&center, &footer], &footer);
        }
        startup::install(&transition_overlay, &root, &username, reduced_motion.get());
    }
    window.set_child(Some(&transition_overlay));
    window.present();
    username.grab_focus();
}

/// One press of Enter is one sign-in. Held down, it would send the next one as
/// soon as the first is denied, and could lock the account. The window watches
/// the keys, so that it sees the release wherever the focus is by then. The
/// other buttons are pressed once as well.
fn ignore_repeated_enter(window: &ApplicationWindow) {
    let enter = Rc::new(HeldEnter::default());
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    keys.connect_key_pressed({
        let enter = Rc::clone(&enter);
        move |_, key, code, _| {
            if enter.repeats(key, code) {
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        }
    });
    keys.connect_key_released({
        let enter = Rc::clone(&enter);
        move |_, _, code, _| enter.release(code)
    });
    window.add_controller(keys);
    // Without the keyboard the window gets no release. It gets no repeats of
    // that press either, also when the keyboard comes back.
    window.connect_is_active_notify(move |window| {
        if !window.is_active() {
            enter.0.borrow_mut().clear();
        }
    });
}

/// The key codes of the Enter keys that are down. A keyboard can have two.
#[derive(Default)]
struct HeldEnter(RefCell<Vec<u32>>);

impl HeldEnter {
    fn repeats(&self, key: gdk::Key, code: u32) -> bool {
        if !matches!(
            key,
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter
        ) {
            return false;
        }
        let mut held = self.0.borrow_mut();
        let repeats = held.contains(&code);
        if !repeats {
            held.push(code);
        }
        repeats
    }

    fn release(&self, code: u32) {
        self.0.borrow_mut().retain(|held| *held != code);
    }
}

/// Adds the administrator's text above the login form and beside the clock.
/// A long text scrolls in the free space and never grows over the form.
fn add_banner(content: &Overlay, text: &str, form: &GtkBox, clock: &GtkBox) -> gtk::ScrolledWindow {
    let label = Label::new(Some(text));
    label.set_max_width_chars(100);
    label.set_wrap(true);
    // A word longer than the free space breaks too.
    label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    let banner = gtk::ScrolledWindow::new();
    banner.add_css_class("administrator-banner");
    banner.set_hscrollbar_policy(gtk::PolicyType::Never);
    banner.set_propagate_natural_width(true);
    banner.set_propagate_natural_height(true);
    // The scroll bar stays visible, so a person sees that the text goes on.
    banner.set_overlay_scrolling(false);
    banner.set_child(Some(&label));
    // The arrow and Page keys scroll it after Tab. A short text needs no Tab stop.
    banner.set_focusable(false);
    let weak = banner.downgrade();
    banner.vadjustment().connect_changed(move |text| {
        if let Some(banner) = weak.upgrade() {
            banner.set_focusable(text.upper() > text.page_size());
        }
    });
    let keys = gtk::EventControllerKey::new();
    let position = banner.vadjustment();
    keys.connect_key_pressed(move |_, key, _, _| {
        let step = match key {
            gdk::Key::Up => -position.step_increment(),
            gdk::Key::Down => position.step_increment(),
            _ => return glib::Propagation::Proceed,
        };
        position.set_value(position.value() + step);
        glib::Propagation::Stop
    });
    banner.add_controller(keys);
    let (widget, form, clock) = (banner.clone(), form.clone(), clock.clone());
    content.connect_get_child_position(move |content, child| {
        if child != &widget {
            return None;
        }
        let natural = |widget: &gtk::Widget, orientation| widget.measure(orientation, -1).1;
        let beside_clock = content.width()
            - 2 * (natural(clock.upcast_ref(), Orientation::Horizontal) + 2 * BANNER_MARGIN);
        let above_form = (content.height() - natural(form.upcast_ref(), Orientation::Vertical)) / 2
            - BANNER_MARGIN
            - BANNER_GAP;
        let (least, most, _, _) = child.measure(Orientation::Horizontal, -1);
        let width = most.min(beside_clock).max(least);
        // Only whole lines, at least one, because the notice has to be seen. On a
        // screen below about 550 pixels that line covers part of the heading.
        let layout = label.layout();
        let (all_lines, text) = (layout.line_count().max(1), layout.pixel_size().1.max(1));
        let frame = natural(child, Orientation::Vertical)
            - natural(label.upcast_ref(), Orientation::Vertical);
        let lines = ((above_form - frame) * all_lines / text).max(1);
        let height = child
            .measure(Orientation::Vertical, width)
            .1
            .min(lines * text / all_lines + frame);
        Some(gdk::Rectangle::new(
            (content.width() - width) / 2,
            BANNER_MARGIN,
            width,
            height,
        ))
    });
    content.add_overlay(&banner);
    banner
}

fn login_setting_row<W: glib::prelude::IsA<gtk::Widget>>(name: &str, control: &W) -> GtkBox {
    let row = GtkBox::new(Orientation::Horizontal, 18);
    row.add_css_class("login-setting-row");
    let label = Label::new(Some(name));
    label.set_halign(Align::Start);
    label.set_hexpand(true);
    row.append(&label);
    row.append(control);
    row
}

fn login_background_selection(selected: u32) -> Option<String> {
    match selected {
        0 => None,
        selected => outpost_tokens::BACKGROUNDS
            .get(usize::try_from(selected - 1).ok()?)
            .map(|background| background.id.to_owned()),
    }
}

fn login_background_path(selected: u32) -> Option<std::path::PathBuf> {
    match login_background_selection(selected)?.as_str() {
        "default" => Some(WALLPAPER_PATH.into()),
        background => Some(format!("/usr/share/outpost/backgrounds/{background}.png").into()),
    }
}

fn authenticate(
    username: &str,
    password: &[u8],
    session: &str,
    presentation: Option<&LoginPresentation>,
) -> AuthenticationResponse {
    let socket = env::var("OUTPOST_LOGIN_SOCKET").unwrap_or_else(|_| DEFAULT_SOCKET.to_owned());
    let Ok(mut stream) = UnixStream::connect(socket) else {
        return AuthenticationResponse::Failed;
    };
    let request = match presentation {
        Some(presentation) => write_authenticate_request_with_presentation(
            &mut stream,
            username,
            password,
            session,
            presentation,
        ),
        None => write_authenticate_request(&mut stream, username, password, session),
    };
    if request.is_err() {
        return AuthenticationResponse::Failed;
    }
    let _ = stream.shutdown(std::net::Shutdown::Write);
    read_authentication_reply(stream)
}

fn read_authentication_reply(stream: impl Read) -> AuthenticationResponse {
    let mut response = String::new();
    if std::io::BufReader::new(stream.take(32))
        .read_line(&mut response)
        .is_err()
    {
        return AuthenticationResponse::Failed;
    }
    match response.trim() {
        "v1 accepted" => AuthenticationResponse::Accepted,
        "v1 denied" => AuthenticationResponse::Denied,
        _ => AuthenticationResponse::Failed,
    }
}

fn session_choices() -> Vec<(String, String)> {
    let value = env::var("OUTPOST_LOGIN_SESSIONS").unwrap_or_else(|_| "outpost:Outpost".to_owned());
    value
        .split(';')
        .filter_map(|entry| entry.split_once(':'))
        .map(|(id, name)| (id.to_owned(), name.to_owned()))
        .collect()
}

fn default_session_index(sessions: &[(String, String)]) -> usize {
    let default =
        env::var("OUTPOST_LOGIN_DEFAULT_SESSION").unwrap_or_else(|_| "outpost".to_owned());
    sessions
        .iter()
        .position(|(id, _)| id == &default)
        .unwrap_or(0)
}

fn update_clock(time: &Label, date: &Label, twelve_hour: bool) {
    let Ok(now) = glib::DateTime::now_local() else {
        time.set_text("--:--");
        date.set_text("Date unavailable");
        return;
    };
    let value = now
        .format(if twelve_hour { "%-I:%M" } else { "%H:%M" })
        .map_or_else(|_| "--:--".to_owned(), |value| value.to_string());
    time.set_text(&value);
    let value = now
        .format("%A, %B %-d")
        .map_or_else(|_| "Date unavailable".to_owned(), |value| value.to_string());
    date.set_text(&value);
}

fn four_square_mark() -> Grid {
    let grid = Grid::builder()
        .row_spacing(MARK_SPACING)
        .column_spacing(MARK_SPACING)
        .build();
    grid.add_css_class("outpost-mark");
    for row in 0..2 {
        for column in 0..2 {
            let tile = GtkBox::new(Orientation::Horizontal, 0);
            tile.add_css_class("mark-tile");
            tile.add_css_class(&format!("tile-{}", row * 2 + column + 1));
            if row == 0 && column == 1 {
                tile.add_css_class("emphasized");
            }
            tile.set_size_request(MARK_TILE_SIZE, MARK_TILE_SIZE);
            grid.attach(&tile, column, row, 1, 1);
        }
    }
    grid
}

fn system_action(action: SystemAction) {
    let socket = env::var("OUTPOST_LOGIN_SOCKET").unwrap_or_else(|_| DEFAULT_SOCKET.to_owned());
    if let Ok(mut stream) = UnixStream::connect(socket) {
        let _ = write_system_action_request(&mut stream, action);
    }
}

fn background_tint(path: &std::path::Path) -> outpost_tokens::WorkspaceTint {
    let fallback = outpost_tokens::WorkspaceTint(96, 96, 96);
    let Ok(image) = gtk::gdk_pixbuf::Pixbuf::from_file(path) else {
        return fallback;
    };
    let bytes = image.read_pixel_bytes();
    let stride = image.rowstride() as usize;
    let channels = image.n_channels() as usize;
    outpost_tokens::sample_background_tint(
        image.width() as usize,
        image.height() as usize,
        |x, y| {
            let offset = y
                .checked_mul(stride)?
                .checked_add(x.checked_mul(channels)?)?;
            let pixel = bytes.get(offset..offset.checked_add(channels)?)?;
            Some([
                pixel[0],
                pixel[1],
                pixel[2],
                if image.has_alpha() { pixel[3] } else { 255 },
            ])
        },
        fallback,
    )
}

#[cfg(test)]
fn stylesheet() -> String {
    stylesheet_for(None)
}

fn stylesheet_for(tint: Option<outpost_tokens::WorkspaceTint>) -> String {
    let palette = outpost_tokens::workspace_palette(
        outpost_tokens::Theme::default(),
        outpost_tokens::Accent::default(),
        outpost_tokens::Appearance::Dark,
        tint,
    );
    let widgets = outpost_tokens::gtk_theme_stylesheet_for_workspace(
        outpost_tokens::Appearance::Dark,
        outpost_tokens::Theme::default(),
        outpost_tokens::Accent::default(),
        tint,
    );

    format!(
        "{widgets}\n#outpost-greeter {{ background: {canvas}; color: {text}; font-family: sans-serif; }}\n\
         .greeter-horizon {{ background: {canvas}; }}\n\
         .brand-name {{ color: {text}; font-size: 34px; font-weight: 500; letter-spacing: 20px; margin-top: 23px; }}\n\
         .brand-line {{ color: rgba(244, 239, 229, 0.76); font-size: 16px; font-weight: 400; letter-spacing: 3px; }}\n\
         .outpost-mark .mark-tile {{ background: transparent; border: 2px solid {text}; border-radius: 13px; }}\n\
         .outpost-mark .emphasized {{ background: rgba(255, 174, 45, 0.22); border-color: #ffb12d; box-shadow: 0 0 24px rgba(255, 174, 45, 0.58); }}\n\
         .outpost-mark.authenticating .mark-tile {{ opacity: 0.48; }}\n\
         .outpost-mark.authenticating .tile-1, .outpost-mark.accepted .mark-tile {{ border-color: {focus}; opacity: 1; }}\n\
         .outpost-mark.accepted-motion .tile-1 {{ transform: translate(5px, 5px); }}\n\
         .outpost-mark.accepted-motion .tile-2 {{ transform: translate(-5px, 5px); }}\n\
         .outpost-mark.accepted-motion .tile-3 {{ transform: translate(5px, -5px); }}\n\
         .outpost-mark.accepted-motion .tile-4 {{ transform: translate(-5px, -5px); }}\n\
         .startup-cover {{ background: #000000; }}\n\
         .session-cover {{ background: {canvas}; opacity: 0; }}\n\
         .session-cover.session-transition {{ opacity: 1; transition: opacity 600ms cubic-bezier(0.4, 0.0, 0.2, 1); }}\n\
         .session-cover.session-transition-reduced {{ opacity: 1; transition: opacity 140ms linear; }}\n\
         .login-form {{ background: transparent; }}\n\
         .login-title {{ color: {text}; font-size: 38px; font-weight: 700; }}\n\
         .field-label {{ color: {text}; font-size: 17px; font-weight: 700; margin-bottom: 4px; }}\n\
         .line-entry, .line-dropdown {{ min-height: 32px; padding: 0 6px; background: transparent; color: {text}; border: none; border-bottom: 1px solid rgba(244, 239, 229, 0.56); border-radius: 0; box-shadow: none; outline: none; }}\n\
         .line-entry:focus-within {{ border: none; border-bottom: 2px solid {focus}; outline: none; box-shadow: none; }}\n\
         .line-entry text, .line-dropdown button, .line-dropdown button:hover, .line-dropdown button:active {{ background: transparent; color: {text}; border: none; border-radius: 0; box-shadow: none; }}\n\
         .line-entry image, .line-dropdown arrow {{ color: {text}; opacity: 1; }}\n\
         .line-dropdown {{ font-size: 17px; padding-left: 0; }}\n\
         .line-dropdown button {{ min-height: 32px; padding: 0 5px; }}\n\
         .login-status {{ color: {muted}; font-size: 13px; }}\n\
         button.suggested-action {{ min-height: 44px; padding: 0 24px; border: none; border-radius: 6px; background: {accent}; color: #17130e; font-size: 18px; font-weight: 750; box-shadow: 0 12px 28px rgba(0,0,0,0.28); }}\n\
         button.suggested-action:hover {{ background: shade({accent}, 1.08); }}\n\
         .greeter-clock {{ color: {text}; }}\n\
         .greeter-horizon.high-contrast .login-form, .greeter-horizon.high-contrast .greeter-clock, .greeter-horizon.high-contrast .authentication-label {{ background: rgba(0,0,0,0.74); }}\n\
         .greeter-horizon.high-contrast .login-form {{ padding: 18px; }}\n\
         .clock-time {{ font-size: 22px; font-weight: 800; }}\n\
         .clock-date {{ font-size: 14px; font-weight: 400; }}\n\
         .authentication-label {{ color: {text}; font-size: 13px; }}\n\
         .administrator-banner {{ color: {text}; font-size: 14px; font-weight: 650; background: {surface}; border: 1px solid rgba(244,239,229,0.34); border-radius: 6px; }}\n\
         .administrator-banner viewport {{ margin: 9px 0; }}\n\
         .administrator-banner label {{ padding: 0 18px; }}\n\
         .administrator-banner scrollbar {{ background: transparent; border: none; margin: 9px 4px 9px 0; }}\n\
         .administrator-banner scrollbar slider {{ min-width: 6px; border-radius: 3px; background-color: {muted}; }}\n\
         .administrator-banner:focus-visible {{ border-color: {focus}; box-shadow: 0 0 0 1px {focus}; }}\n\
         .greeter-footer {{ color: {text}; }}\n\
         .login-settings-popover contents {{ min-width: 310px; background: {surface}; color: {text}; border: 1px solid rgba(244,239,229,0.30); border-radius: 8px; }}\n\
         .login-settings-title {{ color: {text}; font-size: 18px; font-weight: 750; }}\n\
         .login-setting-row {{ min-height: 38px; color: {text}; }}\n\
         .footer-icon, .power-action {{ min-width: 34px; min-height: 34px; padding: 0; color: {text}; background: transparent; border: none; border-radius: 999px; box-shadow: none; }}\n\
         .footer-icon:hover, .power-action:hover {{ background: rgba(255,255,255,0.10); }}\n\
         .footer-icon:checked {{ background: {accent_soft}; color: {focus}; }}\n\
         .power-action {{ padding: 0 4px; font-size: 14px; }}\n\
         .power-scrim {{ background: rgba(0,0,0,0.55); }}\n\
         .power-question {{ padding: 24px; background: {surface}; color: {text}; border: 1px solid rgba(244,239,229,0.30); border-radius: 8px; }}\n\
         .power-question-title {{ font-size: 20px; font-weight: 700; }}\n\
         .power-question button {{ min-height: 38px; border-radius: 6px; }}\n\
         .power-question button:focus {{ border-color: {text}; outline: 2px solid {text}; outline-offset: -3px; }}\n\
         .greeter-horizon.high-contrast .power-question {{ background: #000; border: 2px solid {text}; }}\n\
         .greeter-horizon.high-contrast .power-question button {{ border-color: {text}; }}",
        text = palette.text.css(),
        muted = palette.text_muted.css(),
        accent = palette.accent.css(),
        focus = palette.focus.css(),
        canvas = palette.canvas.css(),
        surface = palette.surface.css(),
        accent_soft = palette.accent_soft.css(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_enter_signs_in_once() {
        use gtk::gdk::Key;
        let (enter, keypad, letter) = (36, 104, 38);
        let held = HeldEnter::default();
        assert!(!held.repeats(Key::Return, enter));
        assert!(held.repeats(Key::Return, enter));
        assert!(!held.repeats(Key::a, letter));
        held.release(letter);
        assert!(held.repeats(Key::Return, enter));
        held.release(enter);
        assert!(!held.repeats(Key::Return, enter));

        // Each of two Enter keys counts alone, whichever goes up first.
        assert!(!held.repeats(Key::KP_Enter, keypad));
        held.release(keypad);
        assert!(held.repeats(Key::Return, enter));
        assert!(!held.repeats(Key::KP_Enter, keypad));
        held.release(enter);
        assert!(held.repeats(Key::KP_Enter, keypad));
    }

    fn install_test_stylesheet() {
        gtk::init().unwrap();
        let provider = gtk::CssProvider::new();
        provider.load_from_data(&stylesheet());
        gtk::style_context_add_provider_for_display(
            &gdk::Display::default().unwrap(),
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_USER + 2,
        );
    }

    fn settle() {
        for _ in 0..20 {
            while glib::MainContext::default().iteration(false) {}
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    #[ignore = "requires an isolated GTK display"]
    fn login_feedback_keeps_the_button_and_form_geometry_stable() {
        install_test_stylesheet();
        let (actions, button, progress, spinner, status) = login_actions();
        let window = gtk::Window::new();
        window.set_default_size(600, 500);
        actions.set_width_request(FORM_WIDTH);
        actions.set_halign(Align::Center);
        actions.set_valign(Align::Center);
        window.set_child(Some(&actions));
        window.present();
        settle();
        let geometry = || (actions.allocation(), button.allocation());
        let baseline = geometry();
        assert_eq!(actions.first_child(), Some(button.clone().upcast()));
        for message in [
            "",
            "That sign-in could not be completed.",
            "Opening your workspace…",
        ] {
            progress.set_opacity(1.0);
            spinner.set_opacity(if message.is_empty() { 1.0 } else { 0.0 });
            status.set_text(message);
            settle();
            assert_eq!(geometry(), baseline, "feedback: {message}");
        }
        status.set_text("");
        progress.set_opacity(0.0);
        settle();
        assert_eq!(geometry(), baseline);
        window.close();
    }

    #[test]
    #[ignore = "requires an isolated GTK display"]
    fn banner_line_breaks_scroll_inside_a_bounded_overlay() {
        install_test_stylesheet();
        let lines = ["Authorized use only. Activity may be monitored by the owner of this system.";
            40]
            .join("\n");
        let word = "x".repeat(2048);
        for (width, height, text) in [
            (1280, 480, &lines),
            (1024, 600, &lines),
            (1024, 768, &lines),
            (1280, 800, &lines),
            (1024, 600, &word),
            (1280, 800, &word),
        ] {
            let (form, _sign_in, _progress, _spinner, _status) = login_actions();
            form.set_size_request(FORM_WIDTH, 420);
            form.set_halign(Align::Center);
            form.set_valign(Align::Center);
            let clock = GtkBox::new(Orientation::Vertical, 1);
            clock.append(&Label::new(Some("Wednesday, September 30")));
            clock.set_halign(Align::End);
            clock.set_valign(Align::Start);
            clock.set_margin_end(24);
            let content = Overlay::new();
            content.set_size_request(width, height);
            content.add_overlay(&form);
            content.add_overlay(&clock);
            let long = add_banner(&content, text, &form, &clock);
            let window = gtk::Window::new();
            window.set_child(Some(&content));
            window.present();
            settle();
            let clear = || {
                let banner = long.allocation();
                // One line of text is the least that stays visible.
                assert!(banner.height() > 30, "{width}x{height}: {banner:?}");
                assert!(banner.width() > 300, "{width}x{height}: {banner:?}");
                // The form and a line do not both fit on the lowest screen.
                assert!(height > 480 || banner.height() < 45, "{banner:?}");
                assert!(
                    height == 480 || banner.y() + banner.height() < form.allocation().y(),
                    "{width}x{height}: {banner:?} covers {:?}",
                    form.allocation()
                );
                assert!(
                    banner.x() + banner.width() < clock.allocation().x(),
                    "{width}x{height}: {banner:?} covers {:?}",
                    clock.allocation()
                );
            };
            clear();
            let viewport = long.child().and_downcast::<gtk::Viewport>().unwrap();
            let label = viewport.child().and_downcast::<Label>().unwrap();
            let layout = label.layout();
            let mut lines = layout.iter();
            let mut cut = true;
            while cut {
                let end = lines.line_yrange().1 / gtk::pango::SCALE;
                cut = (end - viewport.height()).abs() > 1;
                assert!(
                    !cut || lines.next_line(),
                    "a line is cut at {width}x{height}: {} of {:?}, {} lines",
                    viewport.height(),
                    layout.pixel_size(),
                    layout.line_count()
                );
            }
            assert!(long.grab_focus(), "a long banner takes the keyboard");
            // The form can change its height while the banner is there.
            form.set_size_request(FORM_WIDTH, 400);
            settle();
            clear();
            content.remove_overlay(&long);
            let short = add_banner(&content, "Authorized use only.", &form, &clock);
            settle();
            assert!(!short.is_focusable(), "a short banner is no Tab stop");
            window.close();
        }
    }

    #[test]
    fn login_palette_uses_actual_background_pixels_including_gray() {
        let assets =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../design/backgrounds");
        let gray = background_tint(&assets.join("graphite-current.png"));
        assert_eq!(gray.0, gray.1);
        assert_eq!(gray.1, gray.2);
        let aurora = background_tint(&assets.join("aurora-fold.png"));
        assert_ne!(aurora, gray);
        for tint in [gray, aurora] {
            let palette = outpost_tokens::workspace_palette(
                outpost_tokens::Theme::default(),
                outpost_tokens::Accent::default(),
                outpost_tokens::Appearance::Dark,
                Some(tint),
            );
            let css = stylesheet_for(Some(tint));
            assert!(css.contains(&format!(
                ".login-settings-popover contents {{ min-width: 310px; background: {};",
                palette.surface.css()
            )));
            assert!(css.contains(&format!(
                "border-bottom: 2px solid {};",
                palette.focus.css()
            )));
        }
    }

    #[test]
    #[ignore = "requires isolated native GTK display"]
    fn login_settings_use_native_menu_dropdowns_and_switches() {
        gtk::init().unwrap();
        let app = Application::builder()
            .application_id("org.resf.outpost.LoginSettingsTest")
            .build();
        app.register(None::<&gtk::gio::Cancellable>).unwrap();
        build_ui(&app);
        let window = app.windows().into_iter().next().unwrap();
        fn find_menu(widget: &gtk::Widget) -> Option<gtk::MenuButton> {
            if widget.tooltip_text().as_deref() == Some("Login settings") {
                return widget.clone().downcast().ok();
            }
            let mut child = widget.first_child();
            while let Some(current) = child {
                if let Some(found) = find_menu(&current) {
                    return Some(found);
                }
                child = current.next_sibling();
            }
            None
        }
        let menu = find_menu(window.upcast_ref()).expect("native MenuButton");
        let popover = menu.popover().unwrap();
        let content = popover.child().unwrap();
        let mut row = content.first_child();
        let (mut dropdowns, mut switches) = (0, 0);
        while let Some(current) = row {
            let mut control = current.first_child();
            while let Some(widget) = control {
                dropdowns += usize::from(widget.is::<DropDown>());
                switches += usize::from(widget.is::<Switch>());
                control = widget.next_sibling();
            }
            row = current.next_sibling();
        }
        assert_eq!((dropdowns, switches), (3, 2));
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_millis(3000) {
            while glib::MainContext::default().iteration(false) {}
            std::thread::sleep(Duration::from_millis(5));
        }
        menu.popup();
        assert!(popover.is_visible());
        menu.popdown();
        window.close();
    }

    #[test]
    fn horizon_uses_shared_identity_and_accessible_focus_tokens() {
        let css = stylesheet();
        assert!(css.contains(".outpost-mark"));
        assert!(css.contains(&outpost_tokens::ACCENT.css()));
        assert!(css.contains("background: transparent; border: 2px solid"));
        assert!(css.contains(".line-entry:focus-within"));
        assert!(css.contains(&format!(".line-entry:focus-within {{ border: none; border-bottom: 2px solid {}; outline: none; box-shadow: none; }}", outpost_tokens::FOCUS.css())));
        assert!(!css.contains("0 8px 18px rgba(255, 177, 45"));
        assert!(css.contains(
            ".session-cover.session-transition { opacity: 1; transition: opacity 600ms cubic-bezier(0.4, 0.0, 0.2, 1); }"
        ));
        assert!(css.contains(".greeter-clock"));
        assert!(css.contains(".greeter-footer"));
        assert!(!css.contains(".login-card"));
    }

    #[test]
    fn horizon_geometry_tracks_the_approved_reference() {
        assert_eq!(FORM_WIDTH, 394);
        assert_eq!(IDENTITY_WIDTH, 330);
        assert_eq!(CENTER_SPACING, 209);
        assert_eq!(MARK_TILE_SIZE, 91);
        assert_eq!(MARK_SPACING, 13);
        assert_eq!(
            WALLPAPER_PATH,
            "/usr/share/outpost/backgrounds/aurora-fold.png"
        );
    }

    #[test]
    fn sessions_are_bounded_to_the_manager_supplied_catalog() {
        let sessions = vec![("outpost".to_owned(), "Outpost".to_owned())];
        assert_eq!(default_session_index(&sessions), 0);
    }

    #[test]
    fn acceptance_is_delivered_before_the_manager_closes_the_connection() {
        use std::io::Write;
        let (reader, mut manager) = UnixStream::pair().unwrap();
        reader
            .set_read_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        manager.write_all(b"v1 accepted\n").unwrap();
        assert_eq!(
            read_authentication_reply(reader),
            AuthenticationResponse::Accepted
        );
        // The manager still owns this connection during its handoff delay.
        assert!(manager.peer_addr().is_ok());
    }

    #[test]
    fn login_background_choices_are_only_the_installed_catalog() {
        assert_eq!(login_background_selection(0), None);
        assert_eq!(
            login_background_selection(1).as_deref(),
            Some(outpost_tokens::BACKGROUNDS[0].id)
        );
        assert_eq!(
            login_background_selection(outpost_tokens::BACKGROUNDS.len() as u32).as_deref(),
            Some(outpost_tokens::BACKGROUNDS.last().unwrap().id)
        );
        assert_eq!(
            login_background_selection((outpost_tokens::BACKGROUNDS.len() + 1) as u32),
            None
        );
    }
}
