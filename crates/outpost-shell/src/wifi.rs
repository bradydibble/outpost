//! Native Wi-Fi controls. NetworkManager owns authorization, profiles and secrets.
use super::*;
use glib::{
    Variant,
    variant::{FromVariant, ObjectPath},
};
use std::cell::RefCell;

const NM: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const AP: &str = "org.freedesktop.NetworkManager.AccessPoint";
const PROFILE: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
type Properties = HashMap<String, Variant>;
type Settings = HashMap<String, Properties>;
type Objects = HashMap<ObjectPath, HashMap<String, Properties>>;
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Security {
    Open,
    Personal,
    Sae,
    Owe,
    Unsupported,
}
impl Security {
    fn from_flags(flags: u32, wpa: u32, rsn: u32) -> Self {
        let keys = wpa | rsn;
        if keys & 0x100 != 0 {
            Self::Personal
        } else if keys & 0x400 != 0 {
            Self::Sae
        } else if keys & 0x800 != 0 {
            Self::Owe
        } else if keys == 0 && flags & 1 == 0 {
            Self::Open
        } else {
            Self::Unsupported
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Open => "Open network",
            Self::Personal => "WPA personal",
            Self::Sae => "WPA3 personal",
            Self::Owe => "Enhanced open",
            Self::Unsupported => "Enterprise or unsupported security",
        }
    }
    fn password(self) -> bool {
        matches!(self, Self::Personal | Self::Sae)
    }
}
#[derive(Clone, Debug, PartialEq)]
struct Network {
    path: ObjectPath,
    device: ObjectPath,
    ssid: Vec<u8>,
    strength: u8,
    security: Security,
    connected: bool,
}
impl Network {
    fn name(&self) -> String {
        String::from_utf8_lossy(&self.ssid)
            .chars()
            .map(|c| if c.is_control() { '�' } else { c })
            .collect()
    }
}
#[derive(Clone, Debug, PartialEq)]
struct Saved {
    path: ObjectPath,
    name: String,
    ssid: Vec<u8>,
    security: Security,
}
#[derive(Clone, Default, PartialEq)]
struct Snapshot {
    enabled: bool,
    hardware: bool,
    devices: Vec<(ObjectPath, String)>,
    networks: Vec<Network>,
    saved: Vec<Saved>,
}
fn value<T: FromVariant>(props: &Properties, name: &str) -> Option<T> {
    props.get(name)?.get()
}
fn path(s: &str) -> ObjectPath {
    ObjectPath::try_from(s).expect("static D-Bus path")
}

struct Manager(gio::DBusConnection);
impl Manager {
    async fn connect() -> Result<Self> {
        #[cfg(test)]
        if let Some(connection) = tests::CONNECTION.with(|c| c.borrow().clone()) {
            return Ok(Self(connection));
        }
        gio::bus_get_future(gio::BusType::System)
            .await
            .map(Self)
            .map_err(|_| "NetworkManager is unavailable. Check the system network service.".into())
    }
    async fn call(
        &self,
        object: &str,
        interface: &str,
        method: &str,
        parameters: Option<&Variant>,
    ) -> Result<Variant> {
        if matches!(
            method,
            "ActivateConnection"
                | "AddAndActivateConnection"
                | "Delete"
                | "Disconnect"
                | "Set"
                | "RequestScan"
        ) && !configuration_allowed()
        {
            return Err("Network configuration is restricted by your administrator.".into());
        }
        self.0.call_future(Some(NM), object, interface, method, parameters, None,
            gio::DBusCallFlags::NONE, 5000).await.map_err(|error| {
                // Do not display raw service errors: settings calls contain credentials.
                let message = error.to_string().to_lowercase();
                if message.contains("serviceunknown") || message.contains("namehasnoowner") {
                    "NetworkManager is unavailable. Check the system network service.".into()
                } else if message.contains("denied") || message.contains("authorized") || message.contains("permission") {
                    "Network changes are not permitted for this session. Check administrator permissions.".into()
                } else { "NetworkManager could not complete the request. Check the adapter and try again.".into() }
            })
    }
    async fn property<T: FromVariant>(
        &self,
        object: &str,
        interface: &str,
        key: &str,
    ) -> Result<T> {
        let reply = self
            .call(
                object,
                "org.freedesktop.DBus.Properties",
                "Get",
                Some(&(interface, key).to_variant()),
            )
            .await?;
        reply
            .child_value(0)
            .as_variant()
            .and_then(|v| v.get())
            .ok_or_else(|| "Unexpected network service response.".into())
    }
    async fn snapshot(&self) -> Result<Snapshot> {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let reply = self
            .call(
                "/org/freedesktop",
                "org.freedesktop.DBus.ObjectManager",
                "GetManagedObjects",
                None,
            )
            .await?;
        if reply.size() > 8 * 1024 * 1024 {
            return Err("Network inventory is too large to display.".into());
        }
        let (objects,): (Objects,) = reply.get().ok_or("Unreadable network inventory.")?;
        let mut state = snapshot_objects(&objects)?;
        for (object, interfaces) in &objects {
            if std::time::Instant::now() > deadline {
                return Err("Network list timed out. Reopen Network settings to try again.".into());
            }
            if !interfaces.contains_key(PROFILE) {
                continue;
            }
            // Other users' private profiles may be listed but unreadable.
            let Ok(reply) = self.call(object, PROFILE, "GetSettings", None).await else {
                continue;
            };
            let (settings,): (Settings,) = reply.get().ok_or("Unreadable saved network.")?;
            if let (Some(connection), Some(wifi)) =
                (settings.get("connection"), settings.get("802-11-wireless"))
                && let (Some(name), Some(ssid)) = (value(connection, "id"), value(wifi, "ssid"))
            {
                state.saved.push(Saved {
                    path: object.clone(),
                    name,
                    ssid,
                    security: saved_security(&settings),
                });
            }
        }
        state.saved.sort_by_key(|a| a.name.to_lowercase());
        Ok(state)
    }
    async fn activate(
        &self,
        network: Network,
        saved: Option<ObjectPath>,
        password: String,
        hidden: bool,
        cancel: Rc<Cell<bool>>,
    ) -> Result<()> {
        let mut created = None;
        let active = if let Some(saved) = saved {
            let reply = self
                .call(
                    ROOT,
                    NM,
                    "ActivateConnection",
                    Some(&(saved, network.device.clone(), network.path.clone()).to_variant()),
                )
                .await?;
            reply
                .get::<(ObjectPath,)>()
                .ok_or("Unreadable activation response.")?
                .0
        } else {
            let settings = connection_settings(&network, &password, hidden)?;
            let reply = self
                .call(
                    ROOT,
                    NM,
                    "AddAndActivateConnection",
                    Some(&(settings, network.device.clone(), network.path.clone()).to_variant()),
                )
                .await?;
            let (profile, active): (ObjectPath, ObjectPath) =
                reply.get().ok_or("Unreadable activation response.")?;
            created = Some(profile);
            active
        };
        drop(password);
        let mut result =
            Err("Connection timed out. Check the password and signal, then try again.".into());
        let deadline = std::time::Instant::now() + activation_timeout();
        while std::time::Instant::now() < deadline {
            if cancel.get() {
                result = Err("Connection cancelled.".into());
                break;
            }
            match self.property::<u32>(&active, ACTIVE, "State").await {
                Ok(2) if !cancel.get() => {
                    result = Ok(());
                    break;
                }
                Ok(3 | 4) | Err(_) => {
                    result = Err(
                        "Could not connect. Check the password and signal, then try again.".into(),
                    );
                    break;
                }
                _ => glib::timeout_future(Duration::from_secs(1)).await,
            }
        }
        if result.is_err() {
            if self
                .call(
                    ROOT,
                    NM,
                    "DeactivateConnection",
                    Some(&(active,).to_variant()),
                )
                .await
                .is_err()
            {
                result=Err("Connection cleanup could not be confirmed. Reopen Network settings to check its current state.".into());
            }
            if let Some(profile) = created
                && self.call(&profile, PROFILE, "Delete", None).await.is_err()
            {
                result=Err("The connection did not complete and its saved profile could not be removed. Reopen Network settings, then use Saved networks to forget it.".into());
            }
        }
        result
    }
}
fn snapshot_objects(objects: &Objects) -> Result<Snapshot> {
    let general = objects
        .get(&path(ROOT))
        .and_then(|i| i.get(NM))
        .ok_or("NetworkManager is unavailable.")?;
    let mut state = Snapshot {
        enabled: value(general, "WirelessEnabled").unwrap_or(false),
        hardware: value(general, "WirelessHardwareEnabled").unwrap_or(false),
        ..Snapshot::default()
    };
    for (device, interfaces) in objects {
        let Some(wifi) = interfaces.get(WIRELESS) else {
            continue;
        };
        let Some(props) = interfaces.get(DEVICE) else {
            continue;
        };
        let iface = value::<String>(props, "Interface").unwrap_or_else(|| "Wi-Fi".into());
        state.devices.push((device.clone(), iface));
        let active: Option<ObjectPath> = value(wifi, "ActiveAccessPoint");
        let connected =
            state.enabled && state.hardware && value::<u32>(props, "State") == Some(100);
        for ap in value::<Vec<ObjectPath>>(wifi, "AccessPoints").unwrap_or_default() {
            let Some(props) = objects.get(&ap).and_then(|i| i.get(AP)) else {
                continue;
            };
            let ssid: Vec<u8> = value(props, "Ssid").unwrap_or_default();
            if ssid.is_empty() {
                continue;
            }
            state.networks.push(Network {
                connected: connected && active.as_ref() == Some(&ap),
                path: ap,
                device: device.clone(),
                ssid,
                strength: value::<u8>(props, "Strength").unwrap_or(0).min(100),
                security: Security::from_flags(
                    value(props, "Flags").unwrap_or(0),
                    value(props, "WpaFlags").unwrap_or(0),
                    value(props, "RsnFlags").unwrap_or(0),
                ),
            });
        }
    }
    state.devices.sort_by(|a, b| a.1.cmp(&b.1));
    state.networks.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then(b.strength.cmp(&a.strength))
            .then(a.ssid.cmp(&b.ssid))
    });
    let mut seen = std::collections::HashSet::new();
    state
        .networks
        .retain(|n| seen.insert((n.device.clone(), n.ssid.clone(), n.security as u8)));
    Ok(state)
}
fn connection_settings(network: &Network, password: &str, hidden: bool) -> Result<Settings> {
    if network.ssid.is_empty() || network.ssid.len() > 32 {
        return Err("Network names must contain 1–32 bytes.".into());
    }
    if network.security == Security::Unsupported {
        return Err("Set up this network with your administrator’s network tools.".into());
    }
    if network.security.password()
        && (password.contains('\0')
            || password.is_empty()
            || (network.security == Security::Personal
                && !((8..=63).contains(&password.len())
                    || (password.len() == 64 && password.bytes().all(|b| b.is_ascii_hexdigit())))))
    {
        return Err("Enter an 8–63 byte Wi-Fi password or a 64-digit hexadecimal key.".into());
    }
    let mut settings = Settings::from([
        (
            "connection".into(),
            Properties::from([
                ("id".into(), network.name().to_variant()),
                ("type".into(), "802-11-wireless".to_variant()),
                ("autoconnect".into(), true.to_variant()),
            ]),
        ),
        (
            "802-11-wireless".into(),
            Properties::from([
                ("ssid".into(), network.ssid.to_variant()),
                ("mode".into(), "infrastructure".to_variant()),
                ("hidden".into(), hidden.to_variant()),
            ]),
        ),
        (
            "ipv4".into(),
            Properties::from([("method".into(), "auto".to_variant())]),
        ),
        (
            "ipv6".into(),
            Properties::from([("method".into(), "auto".to_variant())]),
        ),
    ]);
    if network.security != Security::Open {
        let key = match network.security {
            Security::Personal => "wpa-psk",
            Security::Sae => "sae",
            Security::Owe => "owe",
            _ => unreachable!(),
        };
        let mut security = Properties::from([("key-mgmt".into(), key.to_variant())]);
        if network.security.password() {
            security.insert("psk".into(), password.to_variant());
            security.insert("psk-flags".into(), 0u32.to_variant());
        }
        settings.insert("802-11-wireless-security".into(), security);
    }
    Ok(settings)
}

fn activation_timeout() -> Duration {
    #[cfg(test)]
    {
        tests::ACTIVATION_TIMEOUT.with(Cell::get)
    }
    #[cfg(not(test))]
    {
        Duration::from_secs(45)
    }
}
pub(super) fn configuration_allowed() -> bool {
    match outpost_platform::load_machine_policy(Path::new("/etc/outpost/policy.conf"), 0) {
        Ok(policy) => {
            policy.capability_allowed(outpost_platform::WorkspaceCapability::NetworkConfiguration)
        }
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

enum Action {
    Refresh,
    Radio(bool),
    Connect(Network, Option<ObjectPath>, String, bool),
    Disconnect(ObjectPath),
    Forget(ObjectPath),
}
struct Panel {
    status: Label,
    controls: GtkBox,
    list: GtkBox,
    form: GtkBox,
    busy: Cell<bool>,
    polling: Cell<bool>,
    generation: Cell<u64>,
    last_scan: Cell<Option<std::time::Instant>>,
    cancel: Rc<Cell<bool>>,
    snapshot: RefCell<Snapshot>,
}

pub(super) fn panel() -> (GtkBox, Rc<dyn Fn()>) {
    let root = ui::small_panel("Wi-Fi", "Choose a network to connect");
    root.set_size_request(330, -1);
    let status = Label::new(Some("Checking networks…"));
    status.set_wrap(true);
    status.set_halign(Align::Start);
    status.add_css_class("outpost-card-detail");
    root.append(&status);
    let controls = GtkBox::new(Orientation::Horizontal, 8);
    root.append(&controls);
    let form = GtkBox::new(Orientation::Vertical, 10);
    root.append(&form);
    let list = GtkBox::new(Orientation::Vertical, 10);
    let scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .max_content_height(440)
        .propagate_natural_height(true)
        .child(&list)
        .build();
    root.append(&scroll);
    let panel = Rc::new(Panel {
        status,
        controls,
        list,
        form,
        busy: Cell::new(false),
        polling: Cell::new(false),
        generation: Cell::new(0),
        last_scan: Cell::new(None),
        cancel: Rc::new(Cell::new(false)),
        snapshot: RefCell::new(Snapshot::default()),
    });
    let timer = Rc::new(RefCell::new(None::<glib::SourceId>));
    root.connect_map({
        let panel = panel.clone();
        let timer = timer.clone();
        move |_| {
            panel.start(Action::Refresh);
            let weak = Rc::downgrade(&panel);
            *timer.borrow_mut() =
                Some(glib::timeout_add_local(Duration::from_secs(4), move || {
                    let Some(panel) = weak.upgrade() else {
                        return glib::ControlFlow::Break;
                    };
                    panel.poll();
                    glib::ControlFlow::Continue
                }));
        }
    });
    let weak = Rc::downgrade(&panel);
    root.connect_unmap(move |_| {
        if let Some(timer) = timer.borrow_mut().take() {
            timer.remove();
        }
        if let Some(panel) = weak.upgrade() {
            panel.generation.set(panel.generation.get().wrapping_add(1));
            panel.cancel.set(true);
            clear(&panel.form);
            panel.list.set_visible(true);
        }
    });
    let refresh: Rc<dyn Fn()> = Rc::new(move || {
        if panel.form.first_child().is_none() {
            panel.start(Action::Refresh);
        }
    });
    (root, refresh)
}
fn clear(container: &GtkBox) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}
fn label(text: &str) -> Label {
    let l = Label::new(Some(text));
    l.set_wrap(true);
    l.set_halign(Align::Start);
    l
}
impl Panel {
    fn button(
        self: &Rc<Self>,
        text: &str,
        target: &GtkBox,
        action: impl Fn(&Rc<Self>) + 'static,
    ) -> Button {
        let button = Button::with_label(text);
        button.add_css_class("outpost-setting-action");
        let weak = Rc::downgrade(self);
        button.connect_clicked(move |_| {
            if let Some(panel) = weak.upgrade()
                && !panel.busy.get()
            {
                action(&panel);
            }
        });
        target.append(&button);
        button
    }
    fn render(self: &Rc<Self>) {
        clear(&self.controls);
        clear(&self.list);
        let state = self.snapshot.borrow();
        let enabled = state.enabled;
        self.button(
            if enabled {
                "Turn Wi-Fi off"
            } else {
                "Turn Wi-Fi on"
            },
            &self.controls,
            move |p| p.start(Action::Radio(!enabled)),
        )
        .set_sensitive(state.hardware && !state.devices.is_empty() && configuration_allowed());
        if state.devices.is_empty() {
            self.list.append(&label("No wireless adapter found."));
        } else if !state.hardware {
            self.list.append(&label(
                "Wi-Fi is blocked by a hardware switch or airplane mode.",
            ));
        } else if !enabled {
            self.list
                .append(&label("Turn on Wi-Fi to see nearby networks."));
        } else {
            if state.networks.is_empty() {
                self.list.append(&label(
                    "Looking for networks automatically. You can also join a hidden network.",
                ));
            }
            for network in &state.networks {
                let row = GtkBox::new(Orientation::Horizontal, 10);
                let detail = GtkBox::new(Orientation::Vertical, 2);
                detail.set_hexpand(true);
                let name = label(&network.name());
                name.add_css_class("outpost-setting-title");
                detail.append(&name);
                let subtitle = format!(
                    "{}{} · {}% signal",
                    if network.connected {
                        "Connected · "
                    } else {
                        ""
                    },
                    network.security.label(),
                    network.strength
                );
                let subtitle = label(&subtitle);
                subtitle.add_css_class("outpost-card-detail");
                detail.append(&subtitle);
                row.append(&detail);
                let n = network.clone();
                if n.connected {
                    self.button("Disconnect", &row, move |p| {
                        p.start(Action::Disconnect(n.device.clone()))
                    });
                } else {
                    self.button("Connect", &row, move |p| p.join(n.clone(), false));
                }
                self.list.append(&row);
            }
            self.button("Join hidden network…", &self.list, |p| p.hidden());
        }
        if !state.saved.is_empty() {
            let expander = gtk::Expander::new(Some("Saved networks"));
            let saved_box = GtkBox::new(Orientation::Vertical, 8);
            for saved in &state.saved {
                let row = GtkBox::new(Orientation::Horizontal, 8);
                let name = label(&saved.name);
                name.set_hexpand(true);
                row.append(&name);
                let visible = state
                    .networks
                    .iter()
                    .find(|n| n.ssid == saved.ssid && n.security == saved.security);
                let candidate = visible.cloned().or_else(|| {
                    state.devices.first().map(|(device, _)| Network {
                        path: path("/"),
                        device: device.clone(),
                        ssid: saved.ssid.clone(),
                        strength: 0,
                        security: saved.security,
                        connected: false,
                    })
                });
                if let Some(n) =
                    candidate.filter(|n| !n.connected && state.enabled && state.hardware)
                {
                    let s = saved.path.clone();
                    self.button("Reconnect", &row, move |p| {
                        p.start(Action::Connect(
                            n.clone(),
                            Some(s.clone()),
                            String::new(),
                            false,
                        ))
                    });
                }
                let saved = saved.clone();
                self.button("Forget", &row, move |p| p.confirm_forget(saved.clone()));
                saved_box.append(&row);
            }
            expander.set_child(Some(&saved_box));
            self.list.append(&expander);
        }
        if !configuration_allowed() {
            self.status
                .set_text("Network configuration is restricted by your administrator.");
            self.list.set_sensitive(false);
        }
    }
    fn join(self: &Rc<Self>, network: Network, hidden: bool) {
        let saved = self
            .snapshot
            .borrow()
            .saved
            .iter()
            .find(|s| s.ssid == network.ssid && s.security == network.security)
            .map(|s| s.path.clone());
        if saved.is_some() || !network.security.password() {
            if network.security == Security::Unsupported && saved.is_none() {
                self.status.set_text("This network needs enterprise or legacy configuration. Use your administrator’s network tools.");
                return;
            }
            self.start(Action::Connect(network, saved, String::new(), hidden));
            return;
        }
        clear(&self.form);
        self.list.set_visible(false);
        self.form
            .append(&label(&format!("Connect to {}", network.name())));
        let password = gtk::PasswordEntry::builder()
            .show_peek_icon(true)
            .hexpand(true)
            .build();
        password.set_tooltip_text(Some("Wi-Fi password"));
        self.form.append(&password);
        let actions = GtkBox::new(Orientation::Horizontal, 8);
        self.form.append(&actions);
        let pass = password.clone();
        let connect = self.button("Connect", &actions, move |p| {
            let secret = pass.text().to_string();
            if let Err(error) = connection_settings(&network, &secret, hidden) {
                p.status.set_text(&error);
                return;
            }
            pass.set_text("");
            p.start(Action::Connect(network.clone(), None, secret, hidden));
        });
        password.connect_activate(move |_| connect.emit_clicked());
        self.button("Cancel", &actions, |p| {
            clear(&p.form);
            p.list.set_visible(true);
        });
        password.grab_focus();
    }
    fn hidden(self: &Rc<Self>) {
        clear(&self.form);
        self.list.set_visible(false);
        self.form.append(&label("Join a hidden network"));
        let ssid = Entry::builder()
            .placeholder_text("Network name (SSID)")
            .build();
        self.form.append(&ssid);
        let security =
            gtk::DropDown::from_strings(&["WPA personal", "WPA3 personal", "Open network"]);
        self.form.append(&security);
        let devices = self.snapshot.borrow().devices.clone();
        let names = devices.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>();
        let adapter = gtk::DropDown::from_strings(&names);
        self.form.append(&adapter);
        let actions = GtkBox::new(Orientation::Horizontal, 8);
        self.form.append(&actions);
        let name_entry = ssid.clone();
        self.button("Continue", &actions, move |p| {
            let Some((device, _)) = devices.get(adapter.selected() as usize) else {
                return;
            };
            let ssid = name_entry.text().as_bytes().to_vec();
            if ssid.is_empty() || ssid.len() > 32 {
                p.status.set_text("Network names must contain 1–32 bytes.");
                return;
            }
            let security = match security.selected() {
                1 => Security::Sae,
                2 => Security::Open,
                _ => Security::Personal,
            };
            p.join(
                Network {
                    path: path("/"),
                    device: device.clone(),
                    ssid,
                    strength: 0,
                    security,
                    connected: false,
                },
                true,
            );
        });
        self.button("Cancel", &actions, |p| {
            clear(&p.form);
            p.list.set_visible(true);
        });
        ssid.grab_focus();
    }
    fn confirm_forget(self: &Rc<Self>, saved: Saved) {
        clear(&self.form);
        self.list.set_visible(false);
        self.form.append(&label(&format!("Forget {}? Its saved password will be removed. An active connection may be disconnected.",saved.name)));
        let actions = GtkBox::new(Orientation::Horizontal, 8);
        self.form.append(&actions);
        self.button("Forget network", &actions, move |p| {
            p.start(Action::Forget(saved.path.clone()))
        });
        self.button("Cancel", &actions, |p| {
            clear(&p.form);
            p.list.set_visible(true);
        });
    }
    // Read live state without disabling controls or replacing an open connection form.
    fn poll(self: &Rc<Self>) {
        if !self.status.is_mapped()
            || self.busy.get()
            || self.form.first_child().is_some()
            || self.polling.replace(true)
        {
            return;
        }
        let generation = self.generation.get();
        let panel = self.clone();
        glib::MainContext::default().spawn_local(async move {
            let result = async {
                let manager = Manager::connect().await?;
                let devices = {
                    let state = panel.snapshot.borrow();
                    if state.enabled
                        && state.hardware
                        && configuration_allowed()
                        && panel
                            .last_scan
                            .get()
                            .is_none_or(|last| last.elapsed() >= Duration::from_secs(30))
                    {
                        state.devices.clone()
                    } else {
                        Vec::new()
                    }
                };
                if !devices.is_empty() {
                    panel.last_scan.set(Some(std::time::Instant::now()));
                }
                for (device, _) in devices {
                    // NetworkManager rate-limits active scans; cached state is still useful.
                    let _ = manager
                        .call(
                            &device,
                            WIRELESS,
                            "RequestScan",
                            Some(&(Properties::new(),).to_variant()),
                        )
                        .await;
                }
                manager.snapshot().await
            }
            .await;
            panel.polling.set(false);
            if generation != panel.generation.get()
                || panel.busy.get()
                || !panel.status.is_mapped()
                || panel.form.first_child().is_some()
            {
                return;
            }
            match result {
                Ok(snapshot) => {
                    let changed = snapshot != *panel.snapshot.borrow();
                    let connected = snapshot
                        .networks
                        .iter()
                        .find(|n| n.connected)
                        .map(Network::name);
                    panel.status.set_text(&connected.map_or_else(
                        || "Select a network below.".into(),
                        |n| format!("Connected to {n}"),
                    ));
                    if changed {
                        *panel.snapshot.borrow_mut() = snapshot;
                        panel.render();
                    }
                }
                Err(error) => {
                    panel.status.set_text(&error);
                }
            }
        });
    }
    fn start(self: &Rc<Self>, action: Action) {
        if self.busy.replace(true) {
            return;
        }
        self.generation.set(self.generation.get().wrapping_add(1));
        self.cancel.set(false);
        self.controls.set_sensitive(false);
        self.list.set_sensitive(false);
        clear(&self.form);
        self.list.set_visible(true);
        self.status.set_text(match action {
            Action::Refresh => "Checking networks…",
            Action::Connect(..) => "Connecting…",
            _ => "Updating network settings…",
        });
        if matches!(action, Action::Connect(..)) {
            let button = Button::with_label("Cancel connection");
            let cancel = self.cancel.clone();
            let status = self.status.clone();
            button.connect_clicked(move |b| {
                cancel.set(true);
                b.set_sensitive(false);
                status.set_text("Cancelling connection…");
            });
            self.form.append(&button);
        }
        let panel = self.clone();
        glib::MainContext::default().spawn_local(async move {
            let result = async {
                let manager = Manager::connect().await?;
                if !matches!(action, Action::Refresh) && !configuration_allowed() {
                    return Err("Network configuration is restricted by your administrator.".into());
                }
                match action {
                    Action::Refresh => {}
                    Action::Radio(enabled) => {
                        manager
                            .call(
                                ROOT,
                                "org.freedesktop.DBus.Properties",
                                "Set",
                                Some(&(NM, "WirelessEnabled", enabled.to_variant()).to_variant()),
                            )
                            .await?;
                    }
                    Action::Connect(network, saved, password, hidden) => {
                        manager
                            .activate(network, saved, password, hidden, panel.cancel.clone())
                            .await?;
                    }
                    Action::Disconnect(device) => {
                        manager.call(&device, DEVICE, "Disconnect", None).await?;
                    }
                    Action::Forget(profile) => {
                        manager.call(&profile, PROFILE, "Delete", None).await?;
                    }
                }
                manager.snapshot().await
            }
            .await;
            if result.is_err()
                && let Ok(manager) = Manager::connect().await
                && let Ok(snapshot) = manager.snapshot().await
            {
                *panel.snapshot.borrow_mut() = snapshot;
            }
            panel.busy.set(false);
            panel.controls.set_sensitive(true);
            panel.list.set_sensitive(true);
            clear(&panel.form);
            match result {
                Ok(snapshot) => {
                    let connected = snapshot
                        .networks
                        .iter()
                        .find(|n| n.connected)
                        .map(Network::name);
                    panel.status.set_text(&connected.map_or_else(
                        || "Select a network below.".into(),
                        |n| format!("Connected to {n}"),
                    ));
                    *panel.snapshot.borrow_mut() = snapshot;
                }
                Err(error) => panel.status.set_text(&error),
            }
            panel.render();
        });
    }
}

fn saved_security(settings: &Settings) -> Security {
    match settings.get("802-11-wireless-security") {
        None => Security::Open,
        Some(security) => match value::<String>(security, "key-mgmt").as_deref() {
            Some("wpa-psk") => Security::Personal,
            Some("sae") => Security::Sae,
            Some("owe") => Security::Owe,
            _ => Security::Unsupported,
        },
    }
}

#[cfg(test)]
mod tests;
