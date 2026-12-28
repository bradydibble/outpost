//! Personal CUPS settings. No printer configuration or job data crosses a Workspace boundary.
use super::*;

#[derive(Debug, PartialEq)]
struct Printer {
    name: String,
    state: String,
    jobs: usize,
    default: bool,
}
fn cups(program: &str, args: &[&str]) -> Result<String, String> {
    let output = std::process::Command::new("/usr/bin/timeout")
        .args(["--kill-after=1s", "5s", program])
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .map_err(|e| format!("Could not run the CUPS client ({e})."))?;
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    if output.status.success() {
        Ok(text)
    } else if matches!(output.status.code(), Some(124 | 137)) {
        Err("The print service did not respond in time.".into())
    } else {
        let error = String::from_utf8_lossy(&output.stderr);
        let detail = if error.trim().is_empty() {
            text.trim()
        } else {
            error.trim()
        };
        Err(if detail.is_empty() {
            format!("CUPS client failed ({})", output.status)
        } else {
            detail.to_owned()
        })
    }
}
fn queues(status: &str, default: &str, jobs: &str) -> Vec<Printer> {
    let default = default.trim().strip_prefix("system default destination: ");
    status
        .lines()
        .filter_map(|line| {
            let (name, detail) = line.strip_prefix("printer ")?.split_once(' ')?;
            if name.starts_with('-') || name.is_empty() {
                return None;
            }
            let state = if detail.starts_with("is idle") {
                "Idle"
            } else if detail.starts_with("now printing") {
                "Printing"
            } else if detail.starts_with("disabled") {
                "Paused"
            } else {
                "Ready"
            };
            let count = jobs
                .lines()
                .filter_map(|line| line.split_whitespace().next()?.rsplit_once('-'))
                .filter(|(queue, id)| *queue == name && id.parse::<u32>().is_ok())
                .count();
            Some(Printer {
                name: name.into(),
                state: state.into(),
                jobs: count,
                default: default == Some(name),
            })
        })
        .collect()
}
fn refresh(list: &GtkBox, select: Option<String>) {
    if !list.is_sensitive() {
        return;
    }
    let weak = list.downgrade();
    settings_work(
        list,
        move || {
            if let Some(name) = select {
                cups("/usr/bin/lpoptions", &["-d", &name])?;
            }
            inventory()
        },
        move |result| {
            let Some(list) = weak.upgrade() else { return };
            while let Some(child) = list.first_child() {
                list.remove(&child);
            }
            let printers = match result {
                Err(error) => {
                    list.append(&information_row("Could not read printers", &error));
                    return;
                }
                Ok(p) => p,
            };
            if printers.is_empty() {
                list.append(&information_row(
                    "No configured printers",
                    "Add a printer through the system CUPS service, then refresh.",
                ));
            } else if !printers.iter().any(|p| p.default) {
                list.append(&information_row(
                    "No default selected",
                    "Choose a printer below to set your personal default.",
                ));
            }
            for printer in printers {
                let row = device_row(
                    &printer.name,
                    &format!("{} · {} pending jobs", printer.state, printer.jobs),
                );
                let button = settings_action(if printer.default {
                    "Default"
                } else {
                    "Set default"
                });
                button.set_valign(Align::Center);
                button.set_sensitive(!printer.default);
                let weak = list.downgrade();
                button.connect_clicked(move |_| {
                    if let Some(list) = weak.upgrade() {
                        refresh(&list, Some(printer.name.clone()));
                    }
                });
                row.append(&button);
                list.append(&row);
            }
        },
    );
}
pub fn page() -> GtkBox {
    let page = settings_page(
        "Printers",
        "System print queues and your personal CUPS default. Isolated applications may have different access.",
    );
    let list = GtkBox::new(Orientation::Vertical, 8);
    page.append(&list);
    let button = settings_action("Refresh printers");
    list.bind_property("sensitive", &button, "sensitive")
        .sync_create()
        .build();
    button.set_halign(Align::Start);
    button.connect_clicked(move |_| refresh(&list, None));
    page.append(&button);
    page.connect_map(move |_| button.emit_clicked());
    page
}
#[test]
fn parses_hyphenated_queues_and_personal_default() {
    let p = queues(
        "printer HP-1 is idle.  enabled since ...\nprinter Label-Queue disabled since ...",
        "system default destination: Label-Queue\n",
        "HP-1-3 user 500\nHP-10-5 other 400\n",
    );
    assert_eq!(p.len(), 2);
    assert_eq!(p[0].jobs, 1);
    assert!(p[1].default);
    assert_eq!(p[1].state, "Paused");
}

fn inventory() -> Result<Vec<Printer>, String> {
    let status = cups("/usr/bin/lpstat", &["-p"]).or_else(|e| {
        if e.contains("No destinations added") {
            Ok(String::new())
        } else {
            Err(e)
        }
    })?;
    let default = cups("/usr/bin/lpstat", &["-d"]).or_else(no_default)?;
    let jobs = cups("/usr/bin/lpstat", &["-o"])?;
    Ok(queues(&status, &default, &jobs))
}
#[test]
#[ignore = "read-only host service check"]
fn real_printers_inventory() {
    let rows = inventory().unwrap();
    for item in rows {
        println!("{}", item.name);
    }
}

fn no_default(error: String) -> Result<String, String> {
    match error.trim() {
        "no system default destination" | "lpstat: No system default destination." => {
            Ok(String::new())
        }
        _ => Err(error),
    }
}
#[test]
fn default_lookup_preserves_service_errors() {
    assert_eq!(
        no_default("no system default destination".into()),
        Ok(String::new())
    );
    assert!(no_default("Scheduler is not running".into()).is_err());
}
