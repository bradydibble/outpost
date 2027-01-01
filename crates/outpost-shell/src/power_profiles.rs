//! Power-profile selection through net.hadess.PowerProfiles, which tuned-ppd
//! provides on Rocky Linux 10. The service decides who may change the profile.
use super::*;
use glib::Variant;
use std::{cell::RefCell, rc::Weak};

const SERVICE: &str = "net.hadess.PowerProfiles";
const PATH: &str = "/net/hadess/PowerProfiles";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const UNAVAILABLE: &str = "Power profiles are not available at the moment.";

struct PowerProfiles {
    active: String,
    profiles: Vec<String>,
    degraded: Option<String>,
}

fn parse_profiles(reply: &Variant) -> Option<PowerProfiles> {
    let (properties,): (HashMap<String, Variant>,) = reply.get()?;
    let active: String = properties.get("ActiveProfile")?.get()?;
    let listed: Vec<HashMap<String, Variant>> = properties.get("Profiles")?.get()?;
    let profiles = listed
        .iter()
        .map(|entry| entry.get("Profile")?.get())
        .collect::<Option<Vec<_>>>()
        .filter(|profiles| !profiles.is_empty())?;
    let degraded: Option<String> = properties
        .get("PerformanceDegraded")
        .and_then(|value| value.get::<String>())
        .filter(|reason| !reason.is_empty());
    Some(PowerProfiles {
        active,
        profiles,
        degraded,
    })
}

fn label_and_detail(profile: &str) -> (&str, &str) {
    match profile {
        "power-saver" => ("Power saver", "Slower, uses less power"),
        "balanced" => ("Balanced", "For everyday use"),
        "performance" => ("Performance", "Faster, uses more power"),
        other => (other, ""),
    }
}

async fn bus() -> Result<gio::DBusConnection, glib::Error> {
    #[cfg(test)]
    if let Some(connection) = tests::CONNECTION.with_borrow(|connection| connection.clone()) {
        return Ok(connection);
    }
    gio::bus_get_future(gio::BusType::System).await
}

async fn call(method: &str, parameters: Variant) -> Result<Variant, glib::Error> {
    bus()
        .await?
        .call_future(
            Some(SERVICE),
            PATH,
            PROPERTIES,
            method,
            Some(&parameters),
            None,
            gio::DBusCallFlags::NONE,
            5000,
        )
        .await
}

async fn read() -> Option<PowerProfiles> {
    let reply = call("GetAll", (SERVICE,).to_variant()).await.ok()?;
    parse_profiles(&reply)
}

async fn set_profile(profile: &str) -> Result<(), glib::Error> {
    let parameters = (SERVICE, "ActiveProfile", profile.to_variant()).to_variant();
    call("Set", parameters).await.map(|_| ())
}

/// Another program or the service itself can change the profile while the page is
/// open, and the service can stop and start. The subscriptions end with the panel.
async fn follow_changes(panel: Weak<Panel>) {
    let Ok(connection) = bus().await else {
        return;
    };
    let changed = panel.clone();
    let profile = connection.subscribe_to_signal(
        Some(SERVICE),
        Some(PROPERTIES),
        Some("PropertiesChanged"),
        Some(PATH),
        None,
        gio::DBusSignalFlags::NONE,
        move |_| {
            if let Some(panel) = changed.upgrade() {
                refresh(&panel);
            }
        },
    );
    let owner = panel.clone();
    let service = connection.subscribe_to_signal(
        Some("org.freedesktop.DBus"),
        Some("org.freedesktop.DBus"),
        Some("NameOwnerChanged"),
        Some("/org/freedesktop/DBus"),
        Some(SERVICE),
        gio::DBusSignalFlags::NONE,
        move |signal| {
            let Some(panel) = owner.upgrade() else {
                return;
            };
            let stopped = signal
                .parameters
                .get::<(String, String, String)>()
                .is_none_or(|(_, _, new)| new.is_empty());
            panel.stopped.set(stopped);
            panel.restarts.set(panel.restarts.get().wrapping_add(1));
            if stopped {
                hide_choices(&panel);
            } else {
                refresh(&panel);
            }
        },
    );
    if let Some(panel) = panel.upgrade() {
        panel.updates.replace(vec![profile, service]);
    }
}

struct Panel {
    root: GtkBox,
    choices: GtkBox,
    buttons: RefCell<Vec<(String, ToggleButton)>>,
    detail: Label,
    status: Label,
    active: RefCell<String>,
    /// The pressed choice that is not sent to the service yet.
    wanted: RefCell<Option<String>>,
    /// A change is sent and not answered yet.
    saving: Cell<bool>,
    stale: Cell<bool>,
    busy: Cell<bool>,
    stopped: Cell<bool>,
    /// Counts the starts and stops of the service, to know an answer from before.
    restarts: Cell<u32>,
    updates: RefCell<Vec<gio::SignalSubscription>>,
    policy: Option<gio::FileMonitor>,
}

fn refresh(panel: &Rc<Panel>) {
    panel.stale.set(true);
    update(panel);
}

/// Reads and changes go to the service one after the other, so an old answer
/// never replaces a newer one. The last choice pressed meanwhile is sent afterwards.
fn update(panel: &Rc<Panel>) {
    if panel.busy.replace(true) {
        return;
    }
    let panel = panel.clone();
    glib::MainContext::default().spawn_local(async move {
        loop {
            if panel.stale.replace(false) {
                // A question to a stopped service would start it again.
                let restarts = panel.restarts.get();
                let state = match panel.stopped.get() {
                    true => None,
                    false => read().await,
                };
                // The service stopped or started meanwhile, which already hid the
                // choices or asked for a new read. This answer is from before.
                if panel.restarts.get() != restarts {
                    continue;
                }
                match state {
                    Some(state) => render(&panel, &state),
                    None => hide_choices(&panel),
                }
                continue;
            }
            let Some(id) = panel.wanted.take() else {
                break;
            };
            if *panel.active.borrow() == id {
                // A click can switch off the button of an only choice.
                mark_active(&panel);
                continue;
            }
            let restarts = panel.restarts.get();
            panel.saving.set(true);
            // The policy can be newer than the buttons, the refresh then greys them.
            let failure = match change_allowed() {
                true => set_profile(&id).await.err(),
                false => None,
            };
            panel.saving.set(false);
            // An answer from before a stop or a start says nothing about the service now.
            if panel.restarts.get() == restarts {
                if let Some(error) = &failure {
                    panel.status.set_text(refusal(error));
                }
                panel.status.set_visible(failure.is_some());
            }
            panel.stale.set(true);
        }
        panel.busy.set(false);
    });
}

/// Without the service there is nothing to choose. Only a pressed choice or a
/// shown message needs an answer.
fn hide_choices(panel: &Panel) {
    if panel.wanted.take().is_some() || panel.saving.get() || panel.status.is_visible() {
        panel.status.set_text(UNAVAILABLE);
        panel.status.set_visible(true);
    }
    panel.choices.set_visible(false);
    panel.detail.set_visible(false);
    panel.root.set_visible(panel.status.is_visible());
}

/// A click marks its button at once, also when the change then fails.
fn mark_active(panel: &Panel) {
    let wanted = panel.wanted.borrow();
    let active = panel.active.borrow();
    let marked = wanted.as_ref().unwrap_or(&active);
    for (id, button) in panel.buttons.borrow().iter() {
        button.set_active(id == marked);
    }
}

fn render(panel: &Rc<Panel>, state: &PowerProfiles) {
    // The buttons stay while the service offers the same profiles, so the
    // keyboard focus stays on the one that was pressed.
    if !panel
        .buttons
        .borrow()
        .iter()
        .map(|(id, _)| id)
        .eq(&state.profiles)
    {
        remove_box_children(&panel.choices);
        *panel.buttons.borrow_mut() = state
            .profiles
            .iter()
            .map(|id| (id.clone(), choice(panel, id)))
            .collect();
        let buttons = panel.buttons.borrow();
        for (_, button) in buttons.iter() {
            panel.choices.append(button);
        }
        for (_, button) in buttons.iter().skip(1) {
            button.set_group(Some(&buttons[0].1));
        }
    }
    let changed = panel.active.replace(state.active.clone()) != state.active;
    mark_active(panel);
    let allowed = change_allowed();
    for (_, button) in panel.buttons.borrow().iter() {
        button.set_sensitive(allowed);
    }
    panel.detail.set_text(&detail_text(state, allowed));
    // A refusal is about the earlier state, so it leaves with a new profile.
    if changed || panel.status.text() == UNAVAILABLE {
        panel.status.set_visible(false);
    }
    panel.choices.set_visible(true);
    panel.detail.set_visible(true);
    panel.root.set_visible(true);
}

fn change_allowed() -> bool {
    capability_allowed(outpost_platform::WorkspaceCapability::PowerActions)
}

fn detail_text(state: &PowerProfiles, allowed: bool) -> String {
    let limit = state
        .degraded
        .as_deref()
        .filter(|_| state.active == "performance");
    let detail = match limit {
        Some("lap-detected") => "Limited while the computer is on a lap",
        Some("high-operating-temperature") => "Limited while the computer is hot",
        Some(_) => "Limited at the moment",
        // tuned-adm can set a profile that the service does not offer.
        None if !state.profiles.contains(&state.active) => "Another profile is active",
        None => label_and_detail(&state.active).1,
    };
    if allowed {
        detail.to_owned()
    } else if detail.is_empty() {
        "Your administrator manages this setting.".to_owned()
    } else {
        format!("{detail}. Your administrator manages this setting.")
    }
}

fn refusal(error: &glib::Error) -> &'static str {
    // tuned-ppd refuses with a general Python exception, so only its text
    // tells the refusal from a failure.
    if error.matches(gio::DBusError::AccessDenied) || error.message().ends_with("Unauthorized") {
        "Your administrator does not allow this change."
    } else {
        "The power profile could not be changed. Try again."
    }
}

fn choice(panel: &Rc<Panel>, id: &str) -> ToggleButton {
    let button = ToggleButton::with_label(label_and_detail(id).0);
    let weak = Rc::downgrade(panel);
    let id = id.to_owned();
    button.connect_clicked(move |_| {
        let Some(panel) = weak.upgrade() else {
            return;
        };
        panel.wanted.replace(Some(id.clone()));
        update(&panel);
    });
    button
}

pub(super) fn control() -> (GtkBox, Rc<dyn Fn()>) {
    let root = GtkBox::new(Orientation::Vertical, 10);
    root.set_visible(false);
    let title = Label::new(Some("Power profile"));
    title.add_css_class("outpost-status-title");
    title.set_halign(Align::Start);
    root.append(&title);
    let choices = GtkBox::new(Orientation::Horizontal, 0);
    choices.add_css_class("outpost-segmented");
    choices.set_homogeneous(true);
    choices.set_halign(Align::Fill);
    root.append(&choices);
    let line = |text: &str| {
        let label = Label::new(Some(text));
        label.set_wrap(true);
        label.set_halign(Align::Start);
        label.set_xalign(0.0);
        label.add_css_class("outpost-card-detail");
        root.append(&label);
        label
    };
    let detail = line("");
    let status = line("");
    status.remove_css_class("outpost-card-detail");
    status.add_css_class("outpost-workflow-status");
    status.set_visible(false);
    let panel = Rc::new(Panel {
        root: root.clone(),
        choices,
        buttons: RefCell::default(),
        detail,
        status,
        active: RefCell::default(),
        wanted: RefCell::default(),
        stale: Cell::new(false),
        busy: Cell::new(false),
        saving: Cell::default(),
        stopped: Cell::default(),
        restarts: Cell::default(),
        updates: RefCell::default(),
        policy: gio::File::for_path(MACHINE_POLICY_PATH)
            .monitor_file(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE)
            .ok(),
    });
    // IT can change the policy while the page is open.
    if let Some(policy) = &panel.policy {
        let weak = Rc::downgrade(&panel);
        policy.connect_changed(move |_, _, _, _| {
            if let Some(panel) = weak.upgrade() {
                refresh(&panel);
            }
        });
    }
    glib::MainContext::default().spawn_local(follow_changes(Rc::downgrade(&panel)));
    let show: Rc<dyn Fn()> = Rc::new(move || {
        panel.status.set_visible(false);
        refresh(&panel);
    });
    // Ask before the page is opened, so the choice does not push the page down.
    show();
    (root, show)
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        pub(super) static CONNECTION: RefCell<Option<gio::DBusConnection>> =
            const { RefCell::new(None) };
    }

    fn interface(entries: Vec<(&str, Variant)>) -> Variant {
        let properties: HashMap<String, Variant> = entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect();
        (properties,).to_variant()
    }

    fn profile(id: &str) -> HashMap<String, Variant> {
        HashMap::from([
            ("Profile".to_string(), id.to_variant()),
            ("Driver".to_string(), "tuned".to_variant()),
        ])
    }

    #[test]
    fn the_reply_gives_the_active_profile_the_list_and_the_limit() {
        let reply = interface(vec![
            ("ActiveProfile", "performance".to_variant()),
            (
                "Profiles",
                vec![
                    profile("power-saver"),
                    profile("balanced"),
                    profile("performance"),
                ]
                .to_variant(),
            ),
            (
                "PerformanceDegraded",
                "high-operating-temperature".to_variant(),
            ),
        ]);
        let parsed = parse_profiles(&reply).expect("valid reply");
        assert_eq!(parsed.active, "performance");
        assert_eq!(parsed.profiles, ["power-saver", "balanced", "performance"]);
        assert_eq!(
            parsed.degraded.as_deref(),
            Some("high-operating-temperature")
        );
    }

    #[test]
    fn parse_profiles_treats_empty_or_absent_degradation_as_healthy() {
        let reply = interface(vec![
            ("ActiveProfile", "balanced".to_variant()),
            ("Profiles", vec![profile("balanced")].to_variant()),
            ("PerformanceDegraded", "".to_variant()),
        ]);
        assert_eq!(parse_profiles(&reply).expect("valid reply").degraded, None);

        let reply = interface(vec![
            ("ActiveProfile", "balanced".to_variant()),
            ("Profiles", vec![profile("balanced")].to_variant()),
        ]);
        assert_eq!(parse_profiles(&reply).expect("valid reply").degraded, None);
    }

    #[test]
    fn parse_profiles_requires_the_profiles_list() {
        let reply = interface(vec![("ActiveProfile", "balanced".to_variant())]);
        assert!(parse_profiles(&reply).is_none());
        let none: Vec<HashMap<String, Variant>> = Vec::new();
        let reply = interface(vec![
            ("ActiveProfile", "balanced".to_variant()),
            ("Profiles", none.to_variant()),
        ]);
        assert!(parse_profiles(&reply).is_none());
    }

    #[test]
    fn a_denial_is_reported_as_a_refusal_and_other_errors_as_a_retry() {
        let denied = glib::Error::new(gio::DBusError::AccessDenied, "not allowed");
        assert_eq!(
            refusal(&denied),
            "Your administrator does not allow this change."
        );
        let tuned = glib::Error::new(
            gio::IOErrorEnum::DbusError,
            "GDBus.Error:org.freedesktop.DBus.Python.dbus.exceptions.DBusException: Unauthorized",
        );
        assert_eq!(
            refusal(&tuned),
            "Your administrator does not allow this change."
        );
        let other = glib::Error::new(gio::DBusError::TimedOut, "too slow");
        assert_eq!(
            refusal(&other),
            "The power profile could not be changed. Try again."
        );
    }

    #[test]
    fn the_detail_line_names_the_limit_the_policy_and_an_unlisted_profile() {
        let mut state = PowerProfiles {
            active: "performance".to_owned(),
            profiles: vec!["performance".to_owned()],
            degraded: Some("high-operating-temperature".to_owned()),
        };
        assert_eq!(
            detail_text(&state, false),
            "Limited while the computer is hot. Your administrator manages this setting."
        );
        assert_eq!(
            detail_text(&state, true),
            "Limited while the computer is hot"
        );
        state.degraded = Some("lap-detected".to_owned());
        assert_eq!(
            detail_text(&state, true),
            "Limited while the computer is on a lap"
        );
        state.active = "unknown".to_owned();
        assert_eq!(detail_text(&state, true), "Another profile is active");
    }

    /// A private bus with a service that answers GetAll only while `held` is None.
    struct Service {
        bus: gio::TestDBus,
        connection: gio::DBusConnection,
        active: Rc<RefCell<String>>,
        sent: Rc<RefCell<Vec<String>>>,
        refuses: Rc<Cell<bool>>,
        held: Rc<RefCell<Option<Vec<gio::DBusMethodInvocation>>>>,
    }

    impl Drop for Service {
        fn drop(&mut self) {
            CONNECTION.take();
            self.bus.stop();
        }
    }

    impl Service {
        fn start() -> Self {
            let bus = gio::TestDBus::new(gio::TestDBusFlags::NONE);
            bus.up();
            let connect = || {
                gio::DBusConnection::for_address_sync(
                    &bus.bus_address().unwrap(),
                    gio::DBusConnectionFlags::AUTHENTICATION_CLIENT
                        | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION,
                    None::<&gio::DBusAuthObserver>,
                    None::<&gio::Cancellable>,
                )
                .unwrap()
            };
            let connection = connect();
            CONNECTION.set(Some(connect()));
            let active = Rc::new(RefCell::new("balanced".to_owned()));
            let sent = Rc::new(RefCell::new(Vec::new()));
            let held = Rc::new(RefCell::new(None::<Vec<gio::DBusMethodInvocation>>));
            let refuses = Rc::new(Cell::new(false));
            let xml = r#"<node><interface name="org.freedesktop.DBus.Properties">
<method name="GetAll"><arg type="s" direction="in"/><arg type="a{sv}" direction="out"/></method>
<method name="Set"><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="in"/></method>
</interface></node>"#;
            let info = gio::DBusNodeInfo::for_xml(xml).unwrap();
            let (current, waiting, refuse) = (active.clone(), held.clone(), refuses.clone());
            let log = sent.clone();
            connection
                .register_object(PATH, &info.lookup_interface(PROPERTIES).unwrap())
                .method_call(move |_, _, _, _, method, parameters, invocation| {
                    let answers = waiting.borrow().is_none();
                    if method == "Set" && refuse.get() && !answers {
                        waiting.borrow_mut().as_mut().unwrap().push(invocation);
                    } else if method == "Set" && refuse.get() {
                        invocation.return_dbus_error(
                            "org.freedesktop.DBus.Error.AccessDenied",
                            "Unauthorized",
                        );
                    } else if method == "Set" {
                        let value = parameters.child_value(2).as_variant().unwrap();
                        let value: String = value.get().unwrap();
                        log.borrow_mut().push(value.clone());
                        current.replace(value);
                        invocation.return_value(None);
                    } else if let Some(waiting) = waiting.borrow_mut().as_mut() {
                        waiting.push(invocation);
                    } else {
                        invocation.return_value(Some(&answer(&current.borrow())));
                    }
                })
                .build()
                .unwrap();
            let service = Self {
                bus,
                connection,
                active,
                sent,
                refuses,
                held,
            };
            service.name("RequestName", (SERVICE, 0u32).to_variant());
            service
        }

        fn name(&self, method: &str, parameters: Variant) {
            self.connection
                .call_sync(
                    Some("org.freedesktop.DBus"),
                    "/org/freedesktop/DBus",
                    "org.freedesktop.DBus",
                    method,
                    Some(&parameters),
                    None,
                    gio::DBusCallFlags::NONE,
                    5000,
                    None::<&gio::Cancellable>,
                )
                .unwrap();
        }

        /// Another program sets the profile.
        fn change(&self, active: &str) {
            self.active.replace(active.to_owned());
            let changed = HashMap::from([("ActiveProfile", active.to_variant())]);
            let parameters = (SERVICE, changed, Vec::<String>::new()).to_variant();
            self.connection
                .emit_signal(
                    None,
                    PATH,
                    PROPERTIES,
                    "PropertiesChanged",
                    Some(&parameters),
                )
                .unwrap();
        }

        fn release(&self) {
            for invocation in self.held.take().unwrap() {
                invocation.return_value(Some(&answer(&self.active.borrow())));
            }
        }
    }

    fn answer(active: &str) -> Variant {
        interface(vec![
            ("ActiveProfile", active.to_variant()),
            (
                "Profiles",
                ["balanced", "performance", "power-saver"]
                    .map(profile)
                    .to_vec()
                    .to_variant(),
            ),
        ])
    }

    fn settle_until(what: &str, condition: impl Fn() -> bool) {
        let limit = std::time::Instant::now() + Duration::from_secs(5);
        while !condition() {
            assert!(std::time::Instant::now() < limit, "{what}");
            glib::MainContext::default().iteration(false);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    #[ignore = "requires isolated GTK display and dbus-daemon; never uses the system bus"]
    fn choices_follow_the_service_and_keep_a_press_during_a_read() {
        gtk::init().unwrap();
        let service = Service::start();
        let (root, show) = control();
        let window = gtk::Window::builder().child(&root).build();
        window.present();
        let choices = root
            .first_child()
            .and_then(|title| title.next_sibling())
            .unwrap();
        let button = |position: usize| {
            choices
                .observe_children()
                .item(position as u32)
                .and_downcast::<ToggleButton>()
                .unwrap()
        };
        settle_until("the choices appear", || choices.is_mapped());
        assert!(button(0).is_active());

        service.held.replace(Some(Vec::new()));
        show();
        settle_until("the page reads the state again", || {
            service.held.borrow().as_ref().unwrap().len() == 1
        });
        button(2).emit_activate();
        settle_until("the first press marks its choice", || button(2).is_active());
        assert!(button(1).grab_focus());
        button(1).emit_activate();
        settle_until("the press marks its choice", || button(1).is_active());
        assert_eq!(*service.active.borrow(), "balanced");
        service.release();
        settle_until("the press during the read reaches the service", || {
            *service.active.borrow() == "performance"
        });
        assert_eq!(
            *service.sent.borrow(),
            ["performance"],
            "only the last press"
        );
        settle_until("the line explains the new profile", || {
            let detail = choices.next_sibling().and_downcast::<Label>().unwrap();
            detail.text() == "Faster, uses more power"
        });
        assert!(button(1).is_active());

        let status = root.last_child().and_downcast::<Label>().unwrap();
        service.refuses.set(true);
        button(0).emit_activate();
        settle_until("the refusal is shown", || status.is_visible());
        settle_until("the old choice is marked again", || button(1).is_active());
        assert_eq!(
            status.text(),
            "Your administrator does not allow this change."
        );
        service.change("balanced");
        settle_until("the refusal leaves with the new profile", || {
            button(0).is_active() && !status.is_visible()
        });

        // The service starts again while it still works on a change that then fails.
        service.held.replace(Some(Vec::new()));
        button(1).emit_activate();
        settle_until("the change waits for its answer", || {
            service.held.borrow().as_ref().unwrap().len() == 1
        });
        service.name("ReleaseName", (SERVICE,).to_variant());
        settle_until("the choices leave with the service", || {
            !choices.is_visible()
        });
        assert!(status.is_mapped(), "the stopped change is reported");
        assert_eq!(status.text(), UNAVAILABLE);
        service.name("RequestName", (SERVICE, 0u32).to_variant());
        for late in service.held.take().unwrap() {
            late.return_dbus_error("org.freedesktop.DBus.Error.Failed", "stopped");
        }
        settle_until("the state of the new service is shown", || {
            choices.is_mapped() && button(0).is_active()
        });
        assert!(!status.is_visible(), "the late failure is not shown");
        service.refuses.set(false);

        service.held.replace(Some(Vec::new()));
        show();
        settle_until("the page reads the state once more", || {
            service.held.borrow().as_ref().unwrap().len() == 1
        });
        service.name("ReleaseName", (SERVICE,).to_variant());
        settle_until("the choices leave with the service", || !root.is_visible());
        service.active.replace("performance".to_owned());
        service.name("RequestName", (SERVICE, 0u32).to_variant());
        // The answer from before the stop arrives after the new start.
        for late in service.held.replace(Some(Vec::new())).unwrap() {
            late.return_value(Some(&answer("power-saver")));
        }
        settle_until("the page asks the new service", || {
            service.held.borrow().as_ref().unwrap().len() == 1
        });
        assert!(!root.is_visible(), "the late answer is not shown");
        service.release();
        settle_until("the choices return with the service", || {
            choices.is_mapped() && button(1).is_active()
        });
        window.close();
    }
}
