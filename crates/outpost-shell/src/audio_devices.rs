//! System-wide audio choices. Workspace and Overview popovers stay compact.
use super::*;
use std::cell::RefCell;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Device {
    id: u32,
    name: String,
    current: bool,
}

type Inventory = [Vec<Device>; 2];

fn inventory(text: &str) -> Option<Inventory> {
    let mut devices = Inventory::default();
    let mut section = None;
    let mut seen = [false; 2];
    let mut ids = std::collections::HashSet::new();
    for line in text
        .lines()
        .skip_while(|line| line.trim() != "Audio")
        .skip(1)
    {
        if !line.starts_with(char::is_whitespace) && !line.is_empty() {
            break;
        }
        let row = line
            .trim_start_matches([' ', '│', '├', '└', '─', '\t'])
            .trim_end();
        if row == "Filters:" || row == "Streams:" {
            break;
        }
        if row.ends_with(':') && !row.contains(". ") {
            section = match row {
                "Sinks:" if !seen[1] => Some(0),
                "Sources:" => Some(1),
                "Sinks:" => return None,
                _ => None,
            };
            if let Some(index) = section
                && std::mem::replace(&mut seen[index], true)
            {
                return None;
            }
            continue;
        }
        let Some(index) = section else { continue };
        let Some((id, label)) = row.trim_start_matches('*').trim_start().split_once(". ") else {
            continue;
        };
        let Ok(id) = id.parse::<u32>() else { continue };
        let name = label.split_once("[vol:").map_or(label, |p| p.0).trim();
        if id != 0 && !name.is_empty() {
            if !ids.insert(id)
                || ids.len() > 512
                || name.len() > 4096
                || (row.starts_with('*') && devices[index].iter().any(|d| d.current))
            {
                return None;
            }
            devices[index].push(Device {
                id,
                name: name.into(),
                current: row.starts_with('*'),
            });
        }
    }
    seen.contains(&true).then_some(devices)
}

fn read(done: impl FnOnce(Option<Inventory>) + 'static) {
    run_system_command(&["env", "LC_ALL=C", "wpctl", "status"], move |result| {
        done(result.ok().as_deref().and_then(inventory));
    });
}

struct Controls {
    choices: [gtk::DropDown; 2],
    status: Label,
    devices: RefCell<Option<Inventory>>,
    updating: Cell<bool>,
    reading: Cell<bool>,
    revision: Cell<u64>,
    switching: Cell<bool>,
    volume: GtkBox,
    refresh_volume: Rc<dyn Fn()>,
}

impl Controls {
    fn display(&self, devices: Option<Inventory>) {
        self.updating.set(true);
        for (i, choice) in self.choices.iter().enumerate() {
            let list = devices
                .as_ref()
                .map_or(&[][..], |items| items[i].as_slice());
            let mut counts = HashMap::new();
            for d in list {
                *counts.entry(&d.name).or_insert(0usize) += 1;
            }
            let mut labels: Vec<_> = list
                .iter()
                .map(|d| {
                    if counts[&d.name] > 1 {
                        format!("{} · {}", d.id, d.name)
                    } else {
                        d.name.clone()
                    }
                })
                .collect();
            // DropDown auto-selects row zero even for INVALID_LIST_POSITION.
            // Keep every actual device selectable when there is no default.
            let selected = list.iter().position(|d| d.current).unwrap_or_else(|| {
                labels.push(
                    if list.is_empty() {
                        "No device available"
                    } else {
                        "Choose a device"
                    }
                    .into(),
                );
                list.len()
            });
            choice.set_model(Some(&gtk::StringList::new(
                &labels.iter().map(String::as_str).collect::<Vec<_>>(),
            )));
            choice.set_selected(selected as u32);
            choice.set_sensitive(!list.is_empty());
        }
        self.devices.replace(devices);
        self.updating.set(false);
    }

    fn refresh(self: &Rc<Self>, opening: bool) {
        if self.switching.get() || self.reading.replace(true) {
            return;
        }
        let this = self.clone();
        let revision = self.revision.get();
        read(move |devices| {
            this.reading.set(false);
            if this.revision.get() != revision {
                return;
            }
            let changed = devices.is_none() || *this.devices.borrow() != devices;
            if changed {
                this.message(if devices.is_none() {
                    "Could not read audio devices."
                } else {
                    ""
                });
                this.display(devices);
            }
            if opening || changed {
                (this.refresh_volume)();
            }
        });
    }

    fn message(&self, text: &str) {
        self.status.set_text(text);
        self.status.set_visible(!text.is_empty());
    }

    fn select(self: &Rc<Self>, index: usize, selected: usize) {
        if self.updating.get() || self.switching.get() {
            return;
        }
        let Some(device) = self
            .devices
            .borrow()
            .as_ref()
            .and_then(|list| list[index].get(selected))
            .cloned()
        else {
            return;
        };
        if device.current {
            return;
        }
        if !self.choices[index].is_sensitive() {
            // A queued activation may arrive after the volume write started.
            // Never replace the model from inside its selection notification.
            if let Some(list) = self.devices.borrow().as_ref() {
                let current = list[index]
                    .iter()
                    .position(|d| d.current)
                    .unwrap_or(list[index].len());
                self.choices[index].set_selected(current as u32);
            }
            return;
        }
        self.revision.set(self.revision.get().wrapping_add(1));
        self.switching.set(true);
        self.volume.set_sensitive(false);
        for c in &self.choices {
            c.set_sensitive(false);
        }
        self.message("");
        let this = self.clone();
        // PipeWire can recycle node IDs after a device is unplugged.
        read(move |fresh| {
            if fresh.is_none() {
                this.finish(None, "Could not read audio devices.");
                return;
            }
            if !fresh.as_ref().is_some_and(|items| {
                items[index]
                    .iter()
                    .any(|d| d.id == device.id && d.name == device.name)
            }) {
                this.finish(fresh, "Device no longer available. Choose again.");
                return;
            }
            run_system_command(
                &["wpctl", "set-default", &device.id.to_string()],
                move |result| {
                    this.confirm(index, device, if result.is_ok() { 2 } else { 0 });
                },
            );
        });
    }

    // WirePlumber publishes its new default asynchronously. Retry only the read.
    fn confirm(self: Rc<Self>, index: usize, device: Device, retries: u8) {
        read(move |updated| {
            let target = updated.as_ref().and_then(|items| {
                items[index]
                    .iter()
                    .find(|d| d.id == device.id && d.name == device.name)
            });
            match target {
                Some(d) if d.current => self.finish(updated, ""),
                Some(_) if retries > 0 => {
                    glib::timeout_add_local_once(Duration::from_millis(100), move || {
                        self.confirm(index, device, retries - 1);
                    });
                }
                _ => self.finish(updated, "Could not confirm the new default audio device."),
            }
        });
    }

    fn finish(&self, devices: Option<Inventory>, error: &str) {
        self.display(devices);
        self.message(error);
        self.switching.set(false);
        self.volume.set_sensitive(true);
        (self.refresh_volume)();
    }
}

pub(super) fn page() -> (GtkBox, Rc<dyn Fn()>) {
    let page = GtkBox::new(Orientation::Vertical, 10);
    let group = GtkBox::new(Orientation::Vertical, 0);
    let (volume, refresh_volume) = audio_panel_with_devices(Some(&group));
    group.add_css_class("outpost-audio-devices");
    let widths = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
    group.add_css_class("outpost-display-group");
    let choices = ["Output device", "Input device"].map(|title| {
        let row = GtkBox::new(Orientation::Horizontal, 12);
        row.add_css_class("outpost-display-row");
        let label = Label::new(Some(title));
        label.add_css_class("outpost-display-label");
        label.set_xalign(0.);
        label.set_hexpand(true);
        let choice = gtk::DropDown::from_strings(&["Checking…"]);
        choice.set_sensitive(false);
        choice.set_size_request(210, -1);
        widths.add_widget(&choice);
        let factory = SignalListItemFactory::new();
        factory.connect_setup(|_, item| {
            let label = Label::new(None);
            label.set_ellipsize(pango::EllipsizeMode::End);
            label.set_max_width_chars(34);
            label.set_xalign(0.);
            item.downcast_ref::<gtk::ListItem>()
                .unwrap()
                .set_child(Some(&label));
        });
        factory.connect_bind(|_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            let text = item
                .item()
                .and_downcast::<gtk::StringObject>()
                .unwrap()
                .string();
            let label = item.child().and_downcast::<Label>().unwrap();
            label.set_text(&text);
            label.set_tooltip_text(Some(&text));
        });
        choice.set_factory(Some(&factory));
        choice.set_valign(Align::Center);
        label.set_mnemonic_widget(Some(&choice));
        row.append(&label);
        row.append(&choice);
        group.append(&row);
        choice
    });
    let status = Label::new(None);
    status.add_css_class("error");
    status.set_wrap(true);
    status.set_visible(false);
    page.append(&volume);
    page.append(&group);
    page.append(&status);
    let controls = Rc::new(Controls {
        choices,
        status,
        devices: RefCell::new(None),
        updating: Cell::new(false),
        reading: Cell::new(false),
        revision: Cell::new(0),
        switching: Cell::new(false),
        volume,
        refresh_volume,
    });
    for (i, choice) in controls.choices.iter().enumerate() {
        let weak = Rc::downgrade(&controls);
        choice.connect_selected_notify(move |c| {
            if let Some(state) = weak.upgrade() {
                state.select(i, c.selected() as usize);
            }
        });
    }
    let weak = Rc::downgrade(&controls);
    glib::timeout_add_seconds_local(5, move || {
        let Some(state) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if state.volume.is_mapped() {
            state.refresh(false);
        }
        glib::ControlFlow::Continue
    });
    let refresh: Rc<dyn Fn()> = Rc::new(move || controls.refresh(true));
    let on_map = refresh.clone();
    page.connect_map(move |_| on_map());
    (page, refresh)
}

#[test]
fn parses_only_audio_nodes() {
    let sample = "Audio\n ├─ Devices:\n │  1. Card\n ├─ Sinks:\n │ *  46. USB Audio Analog Stereo [vol: 0.57]\n │ 85. HDMI [vol: 0.40 MUTED]\n ├─ Sources:\n │ * 32. Microphone [vol: 1.00]\n ├─ Streams:\n │ 99. Browser\nVideo\n ├─ Sources:\n │  88. Camera";
    let [outputs, inputs] = inventory(sample).unwrap();
    assert_eq!(outputs.len(), 2);
    assert_eq!(outputs[0].name, "USB Audio Analog Stereo");
    assert!(outputs[0].current);
    assert_eq!(outputs[1].id, 85);
    assert!(!outputs[1].current);
    assert_eq!(inputs.len(), 1);
    assert_eq!(inputs[0].id, 32);
    assert!(inventory("Video\n ├─ Sources:").is_none());
}

#[test]
fn reject_ambiguous_device_inventory() {
    let prefix = "Audio\n ├─ Sinks:\n │ * 1. Speakers\n";
    for invalid in [
        " │ * 2. HDMI",
        " ├─ Sinks:",
        " ├─ Sources:\n │ 1. Mic",
        " ├─ Sources:\n ├─ Sources:",
    ] {
        assert!(inventory(&format!("{prefix}{invalid}")).is_none());
    }
    let [outputs, inputs] =
        inventory(&format!("{prefix} ├─ Streams:\n ├─ Sources:\n │ 3. Stream")).unwrap();
    assert_eq!(outputs.len(), 1);
    assert!(inputs.is_empty());
}
