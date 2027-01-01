//! The default applications in Settings, saved through GIO for the account.

use super::*;
use std::cell::RefCell;

/// Title, detail, what the first content type is, and the content types of one row.
pub(super) type Kind = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

const KINDS: [Kind; 6] = [
    (
        "Web browser",
        "Links and web pages",
        "web links",
        &[
            "x-scheme-handler/https",
            "x-scheme-handler/http",
            "text/html",
        ],
    ),
    (
        "Mail",
        "Mail addresses and saved messages",
        "mail addresses",
        &["x-scheme-handler/mailto", "message/rfc822"],
    ),
    (
        "Calendar",
        "Calendar files",
        "calendar files",
        &["text/calendar"],
    ),
    (
        "Video player",
        "MP4 and WebM files",
        "MP4 files",
        &["video/mp4", "video/webm"],
    ),
    (
        "Music player",
        "MP3, FLAC and Ogg files",
        "MP3 files",
        &[
            "audio/mpeg",
            "audio/flac",
            "audio/ogg",
            "audio/x-vorbis+ogg",
        ],
    ),
    (
        "Photo viewer",
        "PNG and JPEG pictures",
        "PNG pictures",
        &["image/png", "image/jpeg"],
    ),
];

const DIFFERENT: &str = "Different applications";

/// The name, the id and whether it is the current choice.
type Choice = (String, String, bool);

/// What the rows show. Only one worker reads at a time, so an older answer never
/// replaces a newer one. A change during a read starts another read.
#[derive(Default)]
struct Shown {
    /// None for a row whose click is saved and not read again yet.
    choices: RefCell<Vec<Option<Vec<Choice>>>>,
    reading: Cell<bool>,
    changed: Cell<bool>,
}

pub(super) fn section() -> GtkBox {
    // A Sandboxed Workspace has its own home folder and does not see the choice.
    let section = settings_page(
        "Default applications",
        "Used in Workspaces with Host Access. Sandboxed Workspaces keep their own.",
    );
    section.append(&rows(&KINDS));
    section
}

/// The rows follow the defaults and the installed applications. GIO reports the
/// changes of other programs, and the page reads again after its own.
pub(super) fn rows(kinds: &'static [Kind]) -> GtkBox {
    let rows = GtkBox::new(Orientation::Vertical, 14);
    let shown = Rc::new(Shown::default());
    rows.connect_map({
        let shown = shown.clone();
        move |rows| refresh(rows, kinds, &shown)
    });
    let monitor = gio::AppInfoMonitor::get();
    let weak = rows.downgrade();
    let handler = monitor.connect_changed(move |_| {
        if let Some(rows) = weak.upgrade().filter(|rows| rows.is_mapped()) {
            refresh(&rows, kinds, &shown);
        }
    });
    let handler = Cell::new(Some(handler));
    rows.connect_destroy(move |_| {
        if let Some(handler) = handler.take() {
            monitor.disconnect(handler);
        }
    });
    rows
}

/// A worker reads all rows. Only a row with other choices is made again.
fn refresh(rows: &GtkBox, kinds: &'static [Kind], shown: &Rc<Shown>) {
    shown.changed.set(true);
    if shown.reading.replace(true) {
        return;
    }
    let (rows, shown) = (rows.downgrade(), shown.clone());
    glib::MainContext::default().spawn_local(async move {
        let mut all = Vec::new();
        while shown.changed.replace(false) {
            let read = gio::spawn_blocking(move || {
                kinds.iter().map(|kind| choices(kind.3)).collect::<Vec<_>>()
            });
            all = read.await.unwrap_or_default();
        }
        shown.reading.set(false);
        let Some(rows) = rows.upgrade() else {
            return;
        };
        let before = shown
            .choices
            .replace(all.iter().cloned().map(Some).collect());
        for (index, (kind, choices)) in kinds.iter().zip(&all).enumerate() {
            if before.get(index).and_then(Option::as_ref) == Some(choices) {
                continue;
            }
            let (weak, shown) = (rows.downgrade(), shown.clone());
            let again = move || {
                if let Some(rows) = weak.upgrade() {
                    // The row already shows the click, so only a new read tells what counts.
                    if let Some(known) = shown.choices.borrow_mut().get_mut(index) {
                        *known = None;
                    }
                    refresh(&rows, kinds, &shown);
                }
            };
            let new = row(kind, choices, again);
            let old = rows.observe_children().item(index as u32);
            let Some(old) = old.and_downcast::<gtk::Widget>() else {
                rows.append(&new);
                continue;
            };
            let focused = old.focus_child().is_some();
            rows.insert_child_after(&new, Some(&old));
            rows.remove(&old);
            if focused {
                new.child_focus(gtk::DirectionType::TabForward);
            }
        }
    });
}

fn row(
    &(title, detail, first, content_types): &Kind,
    choices: &[Choice],
    again: impl Fn() + Clone + 'static,
) -> GtkBox {
    if choices.is_empty() {
        return information_row(title, &format!("No installed application opens {first}"));
    }
    let choices = choices
        .iter()
        .map(|(name, id, active)| (name.as_str(), id.clone(), *active))
        .collect();
    setting_dropdown_row_with(
        title,
        detail,
        choices,
        move |id| save(id, content_types),
        again,
    )
}

fn default_id(content_type: &str) -> Option<glib::GString> {
    gio::AppInfo::default_for_type(content_type, false).and_then(|application| application.id())
}

fn application(id: &str, content_type: &str) -> Option<gio::AppInfo> {
    gio::AppInfo::all_for_type(content_type)
        .into_iter()
        .find(|application| application.id().as_deref() == Some(id))
}

/// The application that is the default for every type of the row it opens.
/// A type it cannot open keeps its own default.
fn current(content_types: &[&str]) -> Option<glib::GString> {
    let id = default_id(content_types[0])?;
    content_types
        .iter()
        .all(|t| application(&id, t).is_none() || default_id(t).as_ref() == Some(&id))
        .then_some(id)
}

/// Every application that opens the first type of the row, by name.
/// Different defaults put one more entry on top, which cannot be chosen.
fn choices(content_types: &[&str]) -> Vec<Choice> {
    let current = current(content_types);
    let mut choices = Vec::<Choice>::new();
    let default = gio::AppInfo::default_for_type(content_types[0], false);
    for application in default
        .into_iter()
        .chain(gio::AppInfo::all_for_type(content_types[0]))
    {
        let Some(id) = application.id() else {
            continue;
        };
        if choices.iter().all(|(_, known, _)| *known != id) {
            let active = current.as_ref() == Some(&id);
            choices.push((application.display_name().into(), id.into(), active));
        }
    }
    tell_apart(&mut choices);
    if current.is_none() && !choices.is_empty() {
        choices.insert(0, (DIFFERENT.to_owned(), String::new(), true));
    }
    choices
}

/// Applications with the same name show their id. The result can be the name of
/// one more application, which then shows its id too.
fn tell_apart(choices: &mut [Choice]) {
    choices.sort();
    let names: Vec<_> = choices.iter().map(|(name, ..)| name.clone()).collect();
    let mut taken = vec![DIFFERENT.to_owned()];
    for (name, id, _) in choices.iter_mut() {
        let with_id = format!(" ({})", id.strip_suffix(".desktop").unwrap_or(id));
        if names.iter().filter(|other| *other == name).count() > 1 {
            name.push_str(&with_id);
        }
        while taken.contains(name) {
            name.push_str(&with_id);
        }
        taken.push(name.clone());
    }
    choices.sort();
}

fn save(id: &str, content_types: &[&str]) -> Result<(), String> {
    // GIO rewrites the whole file for each type, so the choices of two rows take turns.
    static SAVING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = SAVING.lock();
    let saved = content_types
        .iter()
        .filter_map(|t| Some(application(id, t)?.set_as_default_for_type(t)))
        .all(|result| result.is_ok());
    if saved && current(content_types).as_deref() == Some(id) {
        Ok(())
    } else {
        Err("The default application could not be saved for every file type.".to_owned())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_application_has_a_name_of_its_own() {
        let named = |entries: &[(&str, &str)]| {
            let mut choices: Vec<_> = entries
                .iter()
                .map(|(name, id)| (name.to_string(), format!("{id}.desktop"), false))
                .collect();
            super::tell_apart(&mut choices);
            choices
                .into_iter()
                .map(|(name, ..)| name)
                .collect::<Vec<_>>()
        };
        assert_eq!(named(&[("Web", "b"), ("Mail", "a")]), ["Mail", "Web"]);
        assert_eq!(
            named(&[("Web", "web"), ("Web", "web.desktop")]),
            ["Web (web)", "Web (web.desktop)"]
        );
        assert_eq!(
            named(&[("Web (a)", "c"), ("Web", "b"), ("Web", "a")]),
            ["Web (a)", "Web (a) (c)", "Web (b)"]
        );
        assert_eq!(
            named(&[(super::DIFFERENT, "a")]),
            ["Different applications (a)"]
        );
    }
}
