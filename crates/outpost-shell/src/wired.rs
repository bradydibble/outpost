//! Global Settings controls for physical wired adapters.
use super::*;
fn nm(args: &[&str]) -> Result<String, String> {
    let result = std::process::Command::new("/usr/bin/nmcli")
        .env("LC_ALL", "C")
        .args(["--wait", "15", "--terse", "--escape", "no"])
        .args(args)
        .output()
        .map_err(|e| format!("NetworkManager client unavailable ({e})"))?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).trim().into());
    }
    Ok(String::from_utf8_lossy(&result.stdout).into())
}
#[derive(Debug)]
struct Port {
    name: String,
    detail: String,
    active: bool,
    available: bool,
}
fn ports(text: &str) -> Vec<Port> {
    format!("\n{text}")
        .split("\nGENERAL.DEVICE:")
        .skip(1)
        .filter_map(|chunk| {
            let name = chunk.lines().next()?;
            if name.is_empty() || name.starts_with('-') || name.contains('/') {
                return None;
            }
            let mut fields = Vec::new();
            let mut ethernet = false;
            let mut state = 0;
            let mut carrier = false;
            for (key, value) in chunk
                .lines()
                .skip(1)
                .filter_map(|line| line.split_once(':'))
            {
                if value.is_empty() || value == "--" {
                    continue;
                }
                match key.split('[').next()? {
                    "GENERAL.TYPE" => ethernet = value == "ethernet",
                    "GENERAL.STATE" => {
                        state = value.split_whitespace().next()?.parse::<u32>().ok()?
                    }
                    "GENERAL.CONNECTION" => fields.push(value.into()),
                    "WIRED-PROPERTIES.CARRIER" => carrier = value == "on",
                    "IP4.ADDRESS" | "IP6.ADDRESS" => fields.push(value.into()),
                    "IP4.GATEWAY" => fields.push(format!("Gateway {value}")),
                    "IP4.DNS" => fields.push(format!("DNS {value}")),
                    _ => {}
                }
            }
            if !ethernet || state <= 10 {
                return None;
            }
            fields.insert(
                0,
                match state {
                    100 => "Connected",
                    30 => "Disconnected",
                    20 if !carrier => "Cable unplugged",
                    20 => "Unavailable",
                    120 => "Connection failed",
                    _ => "Changing connection",
                }
                .into(),
            );
            Some(Port {
                name: name.into(),
                detail: fields.join(" · "),
                active: state == 100,
                available: carrier && matches!(state, 30 | 100 | 120),
            })
        })
        .collect()
}
fn refresh(list: &GtkBox, action: Option<(String, bool)>) {
    if !list.is_sensitive() {
        return;
    }
    let weak = list.downgrade();
    settings_work(
        list,
        move || {
            if let Some((name, connect)) = action {
                if !wifi::configuration_allowed() {
                    return Err("Network changes are disabled by policy.".into());
                }
                nm(&[
                    "device",
                    if connect { "connect" } else { "disconnect" },
                    &name,
                ])?;
            }
            inventory()
        },
        move |result| {
            let Some(list) = weak.upgrade() else { return };
            while let Some(child) = list.first_child() {
                list.remove(&child);
            }
            let ports = match result {
                Err(e) => {
                    list.append(&information_row("Ethernet unavailable", &e));
                    return;
                }
                Ok(p) => p,
            };
            if ports.is_empty() {
                list.append(&information_row(
                    "Ethernet",
                    "No managed wired adapters found.",
                ));
            }
            for port in ports {
                let row = device_row(&port.name, &port.detail);
                if port.available && wifi::configuration_allowed() {
                    let button = settings_action(if port.active {
                        "Disconnect…"
                    } else {
                        "Connect"
                    });
                    button.set_valign(Align::Center);
                    let weak = list.downgrade();
                    let confirm = Cell::new(false);
                    button.connect_clicked(move |b| {
                        if port.active && !confirm.replace(true) {
                            b.set_label("Confirm disconnect");
                            return;
                        }
                        if let Some(list) = weak.upgrade() {
                            refresh(&list, Some((port.name.clone(), !port.active)));
                        }
                    });
                    row.append(&button);
                }
                list.append(&row);
            }
        },
    );
}
pub fn page() -> (GtkBox, Rc<dyn Fn()>) {
    let page = settings_page(
        "Network",
        "Manage wired and wireless connections with NetworkManager.",
    );
    let (wifi, update) = wifi_panel();
    let list = GtkBox::new(Orientation::Vertical, 6);
    let button = settings_action("Refresh Ethernet");
    list.bind_property("sensitive", &button, "sensitive")
        .sync_create()
        .build();
    button.set_halign(Align::Start);
    let weak = list.downgrade();
    button.connect_clicked(move |_| {
        if let Some(list) = weak.upgrade() {
            refresh(&list, None);
        }
    });
    page.append(&list);
    page.append(&button);
    page.append(&wifi);
    (
        page,
        Rc::new(move || {
            refresh(&list, None);
            update();
        }),
    )
}
#[test]
fn filters_unmanaged_and_wireless_adapters() {
    let rows = ports(
        "GENERAL.DEVICE:eno1\nGENERAL.TYPE:ethernet\nGENERAL.STATE:100 (connected)\nGENERAL.CONNECTION:GENERAL.DEVICE:lab\nWIRED-PROPERTIES.CARRIER:on\nIP6.ADDRESS[1]:fe80::1/64\nGENERAL.DEVICE:wlan0\nGENERAL.TYPE:wifi\nGENERAL.STATE:30\nGENERAL.DEVICE:veth0\nGENERAL.TYPE:ethernet\nGENERAL.STATE:10\n",
    );
    assert_eq!(rows.len(), 1);
    assert!(rows[0].detail.contains("GENERAL.DEVICE:lab"));
    assert!(rows[0].active && rows[0].available && rows[0].detail.contains("fe80::1"));
}

fn inventory() -> Result<Vec<Port>, String> {
    let mut result = ports(&nm(&[
        "-f",
        "GENERAL.DEVICE,GENERAL.TYPE,GENERAL.STATE,GENERAL.CONNECTION,WIRED-PROPERTIES.CARRIER,IP4.ADDRESS,IP4.GATEWAY,IP4.DNS,IP6.ADDRESS",
        "device",
        "show",
    ])?);
    result.retain(|p| {
        Path::new("/sys/class/net")
            .join(&p.name)
            .join("device")
            .exists()
    });
    Ok(result)
}
#[test]
#[ignore = "read-only host service check"]
fn real_wired_inventory() {
    let rows = inventory().unwrap();
    for item in rows {
        println!("{}", item.name);
    }
}
