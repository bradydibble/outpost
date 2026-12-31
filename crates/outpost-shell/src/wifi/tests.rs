use super::*;
fn network(security: Security) -> Network {
    Network {
        path: path("/ap/1"),
        device: path("/device/1"),
        ssid: b"Office: \\ Wi-Fi".to_vec(),
        strength: 70,
        security,
        connected: false,
    }
}
#[test]
fn personal_settings_preserve_ssid_and_secrets_in_typed_dbus_payload() {
    let n = network(Security::Personal);
    let s = connection_settings(&n, "test password", false).unwrap();
    assert_eq!(s.to_variant().type_().as_str(), "a{sa{sv}}");
    assert_eq!(
        value::<Vec<u8>>(&s["802-11-wireless"], "ssid"),
        Some(n.ssid)
    );
    assert_eq!(
        value::<String>(&s["802-11-wireless-security"], "psk").as_deref(),
        Some("test password")
    );
    assert_eq!(
        value::<u32>(&s["802-11-wireless-security"], "psk-flags"),
        Some(0)
    );
    assert_eq!(value::<bool>(&s["connection"], "autoconnect"), Some(true));
}
#[test]
fn open_and_enhanced_open_do_not_include_secrets() {
    let open = connection_settings(&network(Security::Open), "", true).unwrap();
    assert!(!open.contains_key("802-11-wireless-security"));
    assert_eq!(
        value::<bool>(&open["802-11-wireless"], "hidden"),
        Some(true)
    );
    let owe = connection_settings(&network(Security::Owe), "", false).unwrap();
    assert!(!owe["802-11-wireless-security"].contains_key("psk"));
}
#[test]
fn rejects_invalid_credentials_and_ssids_without_echoing_secret() {
    for password in ["", "short", "nul\0secret"] {
        let error = connection_settings(&network(Security::Personal), password, false).unwrap_err();
        assert!(!error.contains("nul\0secret"));
    }
    assert!(connection_settings(&network(Security::Personal), &"a".repeat(64), false).is_ok());
    assert!(connection_settings(&network(Security::Personal), &"z".repeat(64), false).is_err());
    assert!(connection_settings(&network(Security::Sae), "x", false).is_ok());
    for ssid in [vec![], vec![b'a'; 33]] {
        let mut n = network(Security::Open);
        n.ssid = ssid;
        assert!(connection_settings(&n, "", true).is_err());
    }
    let mut n = network(Security::Open);
    n.ssid = vec![255, 128, 0];
    assert_eq!(
        value::<Vec<u8>>(
            &connection_settings(&n, "", false).unwrap()["802-11-wireless"],
            "ssid"
        ),
        Some(n.ssid)
    );
}
#[test]
fn security_flags_never_downgrade_enterprise_or_wep_to_open() {
    assert_eq!(Security::from_flags(0, 0, 0), Security::Open);
    assert_eq!(Security::from_flags(1, 0, 0), Security::Unsupported);
    assert_eq!(Security::from_flags(1, 0, 0x200), Security::Unsupported);
    assert_eq!(Security::from_flags(1, 0x100, 0x400), Security::Personal);
    assert_eq!(Security::from_flags(1, 0, 0x400), Security::Sae);
    assert_eq!(Security::from_flags(0, 0, 0x800), Security::Owe);
    assert!(connection_settings(&network(Security::Unsupported), "", false).is_err());
}
fn objects() -> Objects {
    let mut objects = Objects::new();
    objects.insert(
        path(ROOT),
        HashMap::from([(
            NM.into(),
            Properties::from([
                ("WirelessEnabled".into(), true.to_variant()),
                ("WirelessHardwareEnabled".into(), true.to_variant()),
            ]),
        )]),
    );
    objects.insert(
        path("/device/1"),
        HashMap::from([
            (
                DEVICE.into(),
                Properties::from([
                    ("Interface".into(), "wlan0".to_variant()),
                    ("State".into(), 100u32.to_variant()),
                ]),
            ),
            (
                WIRELESS.into(),
                Properties::from([
                    ("ActiveAccessPoint".into(), path("/ap/1").to_variant()),
                    (
                        "AccessPoints".into(),
                        vec![path("/ap/1"), path("/ap/2"), path("/ap/3")].to_variant(),
                    ),
                ]),
            ),
        ]),
    );
    for (id, signal, ssid) in [
        (1, 20, b"Office".to_vec()),
        (2, 90, b"Office".to_vec()),
        (3, 80, b"Guest".to_vec()),
    ] {
        objects.insert(
            path(&format!("/ap/{id}")),
            HashMap::from([(
                AP.into(),
                Properties::from([
                    ("Ssid".into(), ssid.to_variant()),
                    ("Strength".into(), (signal as u8).to_variant()),
                    ("Flags".into(), 1u32.to_variant()),
                    ("RsnFlags".into(), 0x100u32.to_variant()),
                ]),
            )]),
        );
    }
    objects
}
#[test]
fn inventory_prefers_connected_bssid_and_deduplicates_per_adapter() {
    let s = snapshot_objects(&objects()).unwrap();
    assert_eq!(s.networks.len(), 2);
    assert!(s.networks[0].connected);
    assert_eq!(s.networks[0].strength, 20);
    assert_eq!(s.devices[0].1, "wlan0");
}
#[test]
fn inventory_handles_missing_service_device_and_hardware_block() {
    assert!(snapshot_objects(&Objects::new()).is_err());
    let mut o = objects();
    o.remove(&path("/device/1"));
    assert!(snapshot_objects(&o).unwrap().devices.is_empty());
    o.get_mut(&path(ROOT))
        .unwrap()
        .get_mut(NM)
        .unwrap()
        .insert("WirelessHardwareEnabled".into(), false.to_variant());
    assert!(!snapshot_objects(&o).unwrap().hardware);
}
#[test]
fn saved_network_security_matches_without_reading_secrets() {
    for security in [
        Security::Open,
        Security::Personal,
        Security::Sae,
        Security::Owe,
    ] {
        let s = connection_settings(&network(security), "test password", false).unwrap();
        assert_eq!(saved_security(&s), security);
    }
}

thread_local! {pub(super) static CONNECTION:RefCell<Option<gio::DBusConnection>>=const {RefCell::new(None)};}
thread_local! {pub(super) static ACTIVATION_TIMEOUT:Cell<Duration>=const {Cell::new(Duration::from_secs(45))};}
#[derive(Default)]
struct FakeState {
    saved: bool,
    enabled: bool,
    connected: bool,
    pending: bool,
    failed: bool,
    reject: bool,
    calls: Vec<String>,
    settings: Option<Settings>,
}
struct FakeBus {
    pid: String,
    server: gio::DBusConnection,
    client: gio::DBusConnection,
    state: Rc<RefCell<FakeState>>,
}
impl Drop for FakeBus {
    fn drop(&mut self) {
        CONNECTION.with(|c| c.borrow_mut().take());
        let _ = self.client.close_sync(None::<&gio::Cancellable>);
        let _ = self.server.close_sync(None::<&gio::Cancellable>);
        let _ = std::process::Command::new("kill").arg(&self.pid).status();
    }
}
impl FakeBus {
    fn new() -> Self {
        let output = std::process::Command::new("dbus-daemon")
            .args(["--session", "--fork", "--print-address=1", "--print-pid=1"])
            .output()
            .unwrap();
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout).unwrap();
        let mut lines = text.lines();
        let address = lines.next().unwrap();
        let pid = lines.next().unwrap().to_string();
        let connect = || {
            gio::DBusConnection::for_address_sync(
                address,
                gio::DBusConnectionFlags::AUTHENTICATION_CLIENT
                    | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION,
                None::<&gio::DBusAuthObserver>,
                None::<&gio::Cancellable>,
            )
            .unwrap()
        };
        let server = connect();
        let client = connect();
        server
            .call_sync(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "RequestName",
                Some(&(NM, 0u32).to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                5000,
                None::<&gio::Cancellable>,
            )
            .unwrap();
        let state = Rc::new(RefCell::new(FakeState {
            enabled: true,
            ..Default::default()
        }));
        let xml = r#"<node>
<interface name="org.freedesktop.DBus.ObjectManager"><method name="GetManagedObjects"><arg type="a{oa{sa{sv}}}" direction="out"/></method></interface>
<interface name="org.freedesktop.DBus.Properties"><method name="Get"><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="out"/></method><method name="Set"><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="in"/></method></interface>
<interface name="org.freedesktop.NetworkManager"><method name="AddAndActivateConnection"><arg type="a{sa{sv}}" direction="in"/><arg type="o" direction="in"/><arg type="o" direction="in"/><arg type="o" direction="out"/><arg type="o" direction="out"/></method><method name="ActivateConnection"><arg type="o" direction="in"/><arg type="o" direction="in"/><arg type="o" direction="in"/><arg type="o" direction="out"/></method><method name="DeactivateConnection"><arg type="o" direction="in"/></method></interface>
<interface name="org.freedesktop.NetworkManager.Device.Wireless"><method name="RequestScan"><arg type="a{sv}" direction="in"/></method></interface>
<interface name="org.freedesktop.NetworkManager.Device"><method name="Disconnect"/></interface>
<interface name="org.freedesktop.NetworkManager.Settings.Connection"><method name="GetSettings"><arg type="a{sa{sv}}" direction="out"/></method><method name="Delete"/></interface>
</node>"#;
        let info = gio::DBusNodeInfo::for_xml(xml).unwrap();
        for (object, interface) in [
            ("/org/freedesktop", "org.freedesktop.DBus.ObjectManager"),
            (ROOT, NM),
            (ROOT, "org.freedesktop.DBus.Properties"),
            ("/active/1", "org.freedesktop.DBus.Properties"),
            ("/device/1", DEVICE),
            ("/device/1", WIRELESS),
            ("/profile/1", PROFILE),
        ] {
            let state = state.clone();
            server
                .register_object(object, &info.lookup_interface(interface).unwrap())
                .method_call(move |_, _, _, _, method, parameters, invocation| {
                    let mut state = state.borrow_mut();
                    state.calls.push(method.into());
                    if state.reject && !matches!(method, "GetManagedObjects" | "GetSettings") {
                        invocation.return_dbus_error(
                            "org.freedesktop.NetworkManager.PermissionDenied",
                            "Not authorized (secret must not appear in UI)",
                        );
                        return;
                    }
                    let response = match method {
                        "GetManagedObjects" => {
                            let mut o = objects();
                            o.get_mut(&path(ROOT))
                                .unwrap()
                                .get_mut(NM)
                                .unwrap()
                                .insert("WirelessEnabled".into(), state.enabled.to_variant());
                            o.get_mut(&path("/device/1"))
                                .unwrap()
                                .get_mut(DEVICE)
                                .unwrap()
                                .insert(
                                    "State".into(),
                                    (if state.connected { 100u32 } else { 30 }).to_variant(),
                                );
                            if state.saved {
                                o.insert(
                                    path("/profile/1"),
                                    HashMap::from([(PROFILE.into(), Properties::new())]),
                                );
                            }
                            (o,).to_variant()
                        }
                        "GetSettings" => (state.settings.clone().unwrap_or_else(|| {
                            connection_settings(
                                &network(Security::Personal),
                                "test password",
                                false,
                            )
                            .unwrap()
                        }),)
                            .to_variant(),
                        "AddAndActivateConnection" => {
                            state.settings = parameters.child_value(0).get();
                            state.saved = true;
                            state.connected = !state.pending && !state.failed;
                            (path("/profile/1"), path("/active/1")).to_variant()
                        }
                        "ActivateConnection" => {
                            state.connected = !state.pending && !state.failed;
                            (path("/active/1"),).to_variant()
                        }
                        "Get" => ((if state.failed {
                            4u32
                        } else if state.pending {
                            1u32
                        } else {
                            2u32
                        })
                        .to_variant(),)
                            .to_variant(),
                        "Set" => {
                            state.enabled = parameters
                                .child_value(2)
                                .as_variant()
                                .unwrap()
                                .get()
                                .unwrap();
                            ().to_variant()
                        }
                        "Disconnect" | "DeactivateConnection" => {
                            state.connected = false;
                            ().to_variant()
                        }
                        "Delete" => {
                            state.saved = false;
                            state.connected = false;
                            ().to_variant()
                        }
                        "RequestScan" => ().to_variant(),
                        _ => panic!("unexpected method {method}"),
                    };
                    invocation.return_value(Some(&response));
                })
                .build()
                .unwrap();
        }
        CONNECTION.with(|c| *c.borrow_mut() = Some(client.clone()));
        Self {
            pid,
            server,
            client,
            state,
        }
    }
}
fn settle_until(mut condition: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(8);
    loop {
        while glib::MainContext::default().iteration(false) {}
        if condition() {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for UI"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}
fn widgets(root: &gtk::Widget) -> Vec<gtk::Widget> {
    let mut out = vec![root.clone()];
    let mut child = root.first_child();
    while let Some(w) = child {
        out.extend(widgets(&w));
        child = w.next_sibling();
    }
    out
}
fn click(root: &GtkBox, text: &str) {
    if matches!(text, "Reconnect" | "Forget") {
        for w in widgets(root.upcast_ref()) {
            if let Ok(expander) = w.downcast::<gtk::Expander>() {
                expander.set_expanded(true);
            }
        }
    }
    let button = widgets(root.upcast_ref())
        .into_iter()
        .filter_map(|w| w.downcast::<Button>().ok())
        .find(|b| b.label().as_deref() == Some(text))
        .unwrap_or_else(|| panic!("missing button {text}"));
    assert!(button.is_sensitive());
    button.emit_clicked();
}
fn has_text(root: &GtkBox, text: &str) -> bool {
    widgets(root.upcast_ref())
        .iter()
        .filter_map(|w| w.downcast_ref::<Label>())
        .any(|l| l.text().contains(text))
}

#[test]
#[ignore = "requires isolated GTK display and dbus-daemon; never uses the system network"]
fn native_wifi_journey() {
    gtk::init().unwrap();
    let provider = gtk::CssProvider::new();
    apply_shell_appearance(
        &gtk::Settings::default().unwrap(),
        &provider,
        Appearance::Dark,
        false,
        outpost_tokens::Theme::default(),
        outpost_tokens::Accent::default(),
        None,
    );
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().unwrap(),
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let bus = FakeBus::new();
    let (root, refresh) = panel();
    let window = gtk::Window::builder()
        .title("Wi-Fi review")
        .default_width(460)
        .default_height(560)
        .child(&root)
        .build();
    root.add_css_class("outpost-status-surface");
    window.present();
    settle_until(|| has_text(&root, "Select a network"));
    click(&root, "Connect");
    let password = widgets(root.upcast_ref())
        .into_iter()
        .find_map(|w| w.downcast::<gtk::PasswordEntry>().ok())
        .unwrap();
    password.set_text("short");
    click(&root, "Connect");
    assert!(has_text(&root, "8–63"));
    assert!(!bus.state.borrow().saved);
    password.set_text("test password");
    password.emit_activate();
    settle_until(|| has_text(&root, "Connected to Office"));
    assert!(bus.state.borrow().saved);
    assert!(password.text().is_empty());
    click(&root, "Disconnect");
    settle_until(|| !bus.state.borrow().connected && has_text(&root, "Select a network"));
    click(&root, "Reconnect");
    settle_until(|| has_text(&root, "Connected to Office"));
    click(&root, "Forget");
    click(&root, "Cancel");
    assert!(bus.state.borrow().saved);
    click(&root, "Forget");
    click(&root, "Forget network");
    settle_until(|| !bus.state.borrow().saved && has_text(&root, "Select a network"));
    click(&root, "Turn Wi-Fi off");
    settle_until(|| !bus.state.borrow().enabled && has_text(&root, "Turn on Wi-Fi"));
    click(&root, "Turn Wi-Fi on");
    settle_until(|| bus.state.borrow().enabled && has_text(&root, "WPA personal"));
    bus.state.borrow_mut().reject = true;
    click(&root, "Turn Wi-Fi off");
    settle_until(|| has_text(&root, "not permitted"));
    assert!(bus.state.borrow().enabled);
    assert!(!has_text(&root, "secret must not"));
    bus.state.borrow_mut().reject = false;
    click(&root, "Join hidden network…");
    let entry = widgets(root.upcast_ref())
        .into_iter()
        .find_map(|w| w.downcast::<Entry>().ok())
        .unwrap();
    entry.set_text("Hidden office");
    click(&root, "Continue");
    click(&root, "Cancel");
    assert!(!bus.state.borrow().saved);
    bus.state.borrow_mut().pending = true;
    click(&root, "Connect");
    let password = widgets(root.upcast_ref())
        .into_iter()
        .find_map(|w| w.downcast::<gtk::PasswordEntry>().ok())
        .unwrap();
    password.set_text("test password");
    click(&root, "Connect");
    settle_until(|| bus.state.borrow().saved);
    click(&root, "Cancel connection");
    settle_until(|| has_text(&root, "cancelled"));
    assert!(!bus.state.borrow().saved);
    assert!(!bus.state.borrow().connected);
    bus.state.borrow_mut().pending = false;
    bus.state.borrow_mut().failed = true;
    click(&root, "Connect");
    let password = widgets(root.upcast_ref())
        .into_iter()
        .find_map(|w| w.downcast::<gtk::PasswordEntry>().ok())
        .unwrap();
    password.set_text("wrong password");
    click(&root, "Connect");
    settle_until(|| has_text(&root, "Could not connect"));
    assert!(!bus.state.borrow().saved);
    bus.state.borrow_mut().failed = false;
    bus.state.borrow_mut().pending = true;
    ACTIVATION_TIMEOUT.with(|t| t.set(Duration::from_millis(50)));
    click(&root, "Connect");
    let password = widgets(root.upcast_ref())
        .into_iter()
        .find_map(|w| w.downcast::<gtk::PasswordEntry>().ok())
        .unwrap();
    password.set_text("test password");
    click(&root, "Connect");
    settle_until(|| has_text(&root, "timed out"));
    assert!(!bus.state.borrow().saved);
    ACTIVATION_TIMEOUT.with(|t| t.set(Duration::from_secs(45)));
    bus.state.borrow_mut().pending = false;
    refresh();
    settle_until(|| has_text(&root, "Select a network"));
    assert!(!widgets(root.upcast_ref()).iter().any(|w| {
        w.downcast_ref::<Button>()
            .is_some_and(|b| b.label().as_deref() == Some("Refresh"))
    }));
    // No click: the visible panel requests fresh scans on its four-second timer.
    settle_until(|| bus.state.borrow().calls.iter().any(|c| c == "RequestScan"));
    // Editing a password survives a complete polling interval.
    click(&root, "Connect");
    let password = widgets(root.upcast_ref())
        .into_iter()
        .find_map(|w| w.downcast::<gtk::PasswordEntry>().ok())
        .unwrap();
    password.set_text("unfinished password");
    let start = std::time::Instant::now();
    settle_until(|| start.elapsed() >= Duration::from_millis(4200));
    assert_eq!(password.text().as_str(), "unfinished password");
    assert!(password.is_mapped());
    click(&root, "Cancel");
    // Hidden panels stop polling entirely.
    window.set_visible(false);
    let calls = bus.state.borrow().calls.len();
    let start = std::time::Instant::now();
    settle_until(|| start.elapsed() >= Duration::from_millis(4200));
    assert_eq!(bus.state.borrow().calls.len(), calls);
    window.present();
    settle_until(|| has_text(&root, "Select a network"));
    if let Ok(directory) = env::var("OUTPOST_UI_REVIEW_DIR") {
        fs::create_dir_all(&directory).unwrap();
        let paintable = gtk::WidgetPaintable::new(Some(&window));
        let mut node = None;
        settle_until(|| {
            let snapshot = gtk::Snapshot::new();
            paintable.snapshot(
                &snapshot,
                f64::from(window.width()),
                f64::from(window.height()),
            );
            node = snapshot.to_node();
            node.is_some()
        });
        window
            .renderer()
            .unwrap()
            .render_texture(node.unwrap(), None)
            .save_to_png(Path::new(&directory).join("wifi.png"))
            .unwrap();
    }
    window.close();
}

#[test]
#[ignore = "read-only verification against the Linux system NetworkManager"]
fn real_networkmanager_inventory_read_only() {
    let context = glib::MainContext::new();
    context
        .with_thread_default(|| {
            context.block_on(async {
                let manager = Manager::connect().await.unwrap();
                let snapshot = manager.snapshot().await.unwrap();
                println!(
                    "NetworkManager inventory: {} wireless adapters, {} saved Wi-Fi profiles",
                    snapshot.devices.len(),
                    snapshot.saved.len()
                );
            })
        })
        .unwrap();
}
