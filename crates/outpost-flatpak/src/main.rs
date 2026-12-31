use libflatpak::{gio, glib, prelude::*};
use outpost_platform::flatpak::{Event, read_line, valid_name, valid_ref, valid_scope};
use std::{
    io::{self, Read, Write},
    sync::mpsc,
    time::Duration,
};
mod metadata;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn emit(event: Event) {
    let mut out = io::stdout().lock();
    let wire = event.encode();
    if wire.len() > outpost_platform::flatpak::MAX_LINE {
        let _ = out.write_all(
            Event::Error("Repository metadata exceeds the supported message size".into())
                .encode()
                .as_bytes(),
        );
        let _ = out.flush();
        std::process::exit(1);
    }
    let _ = out.write_all(wire.as_bytes());
    let _ = out.flush();
}
fn progress(message: impl Into<String>) {
    emit(Event::Progress {
        percent: 0,
        message: message.into(),
    });
}
fn installation(scope: &str, cancel: &gio::Cancellable) -> Result<libflatpak::Installation> {
    Ok(match scope {
        "user" => libflatpak::Installation::new_user(Some(cancel))?,
        "system" => libflatpak::Installation::new_system(Some(cancel))?,
        _ => return Err("Invalid installation scope".into()),
    })
}
fn consent(message: String, rx: &mpsc::Receiver<bool>, cancel: &gio::Cancellable) -> bool {
    emit(Event::Consent(message));
    loop {
        if cancel.is_cancelled() {
            return false;
        }
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(value) => return value,
            Err(mpsc::RecvTimeoutError::Disconnected) => return false,
            Err(_) => {}
        }
    }
}
fn main() {
    let cancel = gio::Cancellable::new();
    let (tx, rx) = mpsc::sync_channel(1);
    let c = cancel.clone();
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        while let Ok(Some(line)) = read_line(&mut input) {
            match line.trim() {
                "accept" => {
                    let _ = tx.try_send(true);
                }
                "reject" => {
                    let _ = tx.try_send(false);
                }
                "cancel" => c.cancel(),
                _ => {
                    c.cancel();
                    break;
                }
            }
        }
        c.cancel();
    });
    match run(&cancel, rx) {
        Ok(()) => emit(Event::Done),
        Err(e) => {
            emit(Event::Error(e.to_string().chars().take(4000).collect()));
            std::process::exit(1);
        }
    }
}
fn run(cancel: &gio::Cancellable, rx: mpsc::Receiver<bool>) -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [action, scope, rest @ ..] = args.as_slice() else {
        return Err("Missing operation and scope".into());
    };
    if !valid_scope(scope) {
        return Err("Invalid scope".into());
    }
    let install = installation(scope, cancel)?;
    if scope == "user" {
        let path = install
            .path()
            .and_then(|p| p.path())
            .ok_or("Account installation unavailable")?;
        let marker = path.join(".outpost-sources-initialized");
        if !marker.exists() {
            if install.list_remotes(Some(cancel))?.is_empty()
                && installation("system", cancel)?
                    .list_remotes(Some(cancel))?
                    .is_empty()
            {
                let remote = libflatpak::Remote::from_file(
                    "flathub",
                    &glib::Bytes::from_static(include_bytes!("../flathub.flatpakrepo")),
                )?;
                install.add_remote(&remote, true, Some(cancel))?;
            }
            std::fs::write(marker, b"1\n")?;
        }
    }
    match action.as_str() {
        "installed" | "updates" if rest.is_empty() => {
            let refs = if action == "updates" {
                install.list_installed_refs_for_update(Some(cancel))?
            } else {
                install.list_installed_refs_by_kind(libflatpak::RefKind::App, Some(cancel))?
            };
            for app in refs {
                if app.kind() != libflatpak::RefKind::App {
                    continue;
                }
                let reference = app.format_ref().unwrap_or_default().to_string();
                if !valid_ref(&reference) {
                    continue;
                }
                emit(Event::App {
                    scope: scope.clone(),
                    reference,
                    origin: app.origin().unwrap_or_default().to_string(),
                    name: app
                        .appdata_name()
                        .or_else(|| app.name())
                        .unwrap_or_default()
                        .to_string(),
                    summary: app.appdata_summary().unwrap_or_default().to_string(),
                    installed: true,
                    categories: String::new(),
                    icon: String::new(),
                    description: String::new(),
                    screenshots: String::new(),
                });
            }
        }
        "sources" if rest.is_empty() => {
            for remote in install.list_remotes(Some(cancel))? {
                emit(Event::Source {
                    scope: scope.clone(),
                    name: remote.name().unwrap_or_default().to_string(),
                    url: remote.url().unwrap_or_default().to_string(),
                });
            }
        }
        "enable-flathub" if rest.is_empty() && scope == "user" => {
            let remote = libflatpak::Remote::from_file(
                "flathub",
                &glib::Bytes::from_static(include_bytes!("../flathub.flatpakrepo")),
            )?;
            install.add_remote(&remote, true, Some(cancel))?;
        }
        "add-source" if rest.len() == 2 && valid_name(&rest[0]) => {
            let file = std::path::Path::new(&rest[1]);
            let mut bytes = Vec::new();
            std::fs::File::open(file)?
                .take(65537)
                .read_to_end(&mut bytes)?;
            if bytes.len() > 65536 {
                return Err("Repository descriptor is too large".into());
            }
            let remote = libflatpak::Remote::from_file(&rest[0], &glib::Bytes::from_owned(bytes))?;
            if !consent(
                format!(
                    "Add source {} to {scope}?\n{}",
                    rest[0],
                    remote.url().unwrap_or_default()
                ),
                &rx,
                cancel,
            ) {
                return Err("Source addition cancelled".into());
            }
            install.add_remote(&remote, false, Some(cancel))?;
        }
        "refresh" if rest.is_empty() => {
            for remote in install.list_remotes(Some(cancel))? {
                if remote.is_disabled() || remote.is_noenumerate() {
                    continue;
                }
                let name = remote.name().ok_or("Repository has no name")?;
                progress(format!("Refreshing {name}…"));
                install.update_appstream_sync(&name, None, Some(cancel))?;
            }
        }
        "discover" if rest.len() == 1 && rest[0].len() <= 256 => {
            let query = rest[0].to_lowercase();
            let installed = install
                .list_installed_refs_by_kind(libflatpak::RefKind::App, Some(cancel))?
                .iter()
                .filter_map(|r| r.format_ref().map(|s| s.to_string()))
                .collect::<std::collections::BTreeSet<_>>();

            for remote in install.list_remotes(Some(cancel))? {
                if remote.is_disabled() || remote.is_noenumerate() {
                    continue;
                }
                let origin = remote.name().ok_or("Repository has no name")?.to_string();
                let directory = remote
                    .appstream_dir(None)
                    .and_then(|f| f.path())
                    .ok_or("Repository catalog path unavailable")?;
                let path = directory.join("appstream.xml.gz");
                refresh_catalog(&install, scope, &origin, &path, cancel)?;
                for entry in metadata::read(&path, cancel)? {
                    if !valid_ref(&entry.reference)
                        || !outpost_platform::flatpak::matches_query(
                            &format!("{} {} {}", entry.name, entry.summary, entry.reference),
                            &query,
                        )
                    {
                        continue;
                    }
                    emit(Event::App {
                        scope: scope.clone(),
                        installed: installed.contains(&entry.reference),
                        description: entry.description,
                        screenshots: entry.screenshots.join("\n"),
                        categories: entry.categories.join(";"),
                        icon: metadata::icon_path(&directory, &entry.icon),
                        reference: entry.reference,
                        origin: origin.clone(),
                        name: entry.name,
                        summary: entry.summary,
                    });
                }
            }
        }
        "install" | "update" | "remove" | "update-all"
            if (action == "install" && rest.len() == 2)
                || (matches!(action.as_str(), "update" | "remove") && rest.len() == 1)
                || (action == "update-all" && rest.is_empty()) =>
        {
            let reference = rest.last().map(String::as_str).unwrap_or("");
            if action != "update-all" && !valid_ref(reference) {
                return Err("Invalid application reference".into());
            }
            let transaction = libflatpak::Transaction::for_installation(&install, Some(cancel))?;
            transaction.add_default_dependency_sources();
            match action.as_str() {
                "install" => {
                    if !valid_name(&rest[0]) {
                        return Err("Invalid source".into());
                    }
                    transaction.add_install(&rest[0], reference, &[])?;
                }
                "update" => transaction.add_update(reference, &[], None)?,
                "update-all" => {
                    for app in install.list_installed_refs_for_update(Some(cancel))? {
                        if let Some(reference) = app.format_ref() {
                            transaction.add_update(&reference, &[], None)?;
                        }
                    }
                }
                _ => transaction.add_uninstall(reference)?,
            }
            let rx = std::rc::Rc::new(rx);
            transaction.connect_add_new_remote({
                let rx = rx.clone();
                let c = cancel.clone();
                move |_, _, _, name, url| {
                    consent(format!("Add dependency source {name}?\n{url}"), &rx, &c)
                }
            });
            transaction.connect_ready({
                let rx = rx.clone();
                let c = cancel.clone();
                let action = action.clone();
                move |t| {
                    let operations = t.operations();
                    let bytes: u64 = operations.iter().map(|op| op.download_size()).sum();
                    let mut summary = if action == "remove" {
                        "The application will be removed. Your saved data will be kept.".to_owned()
                    } else {
                        format!(
                            "Download: {:.1} MB · {} components",
                            bytes as f64 / 1_000_000.0,
                            operations.len()
                        )
                    };
                    let mut details = String::new();
                    for op in operations {
                        details.push_str(&format!(
                            "\n{} — {} bytes download\n",
                            op.get_ref().unwrap_or_default(),
                            op.download_size()
                        ));
                        if let Some(meta) = op.metadata() {
                            for (key, label) in [
                                ("filesystems", "Files"),
                                ("sockets", "Connections"),
                                ("devices", "Devices"),
                                ("shared", "Shared resources"),
                            ] {
                                if let Ok(value) = meta.string("Context", key) {
                                    details.push_str(&format!("{label}: {value}\n"));
                                    if action != "remove"
                                        && op.get_ref().is_some_and(|r| r.starts_with("app/"))
                                    {
                                        summary.push_str(&format!(
                                            "\n{label}: {}",
                                            value.trim_end_matches(';').replace(';', ", ")
                                        ));
                                    }
                                }
                            }
                        }
                        if details.len() > 12000 {
                            details = details.chars().take(6000).collect();
                            break;
                        }
                    }
                    let details = format!("{summary}\n\nDetails\n{details}");
                    consent(details, &rx, &c)
                }
            });
            transaction.connect_new_operation(|_, _, p| {
                p.set_update_frequency(200);
                p.connect_changed(|p| {
                    emit(Event::Progress {
                        percent: p.progress().clamp(0, 100) as u8,
                        message: p.status().unwrap_or_default().to_string(),
                    })
                });
            });
            transaction.connect_operation_error(|_, _, e, _| {
                emit(Event::Error(e.to_string()));
                false
            });
            progress("Resolving application and dependencies…");
            transaction.run(Some(cancel))?;
        }
        _ => return Err("Unknown or invalid operation".into()),
    }
    Ok(())
}

// Catalog reads update stale metadata automatically; failures keep an existing offline catalog.
fn refresh_catalog(
    install: &libflatpak::Installation,
    scope: &str,
    origin: &str,
    path: &std::path::Path,
    cancel: &gio::Cancellable,
) -> Result<()> {
    use std::time::SystemTime;
    if !valid_name(origin) {
        return Err("Invalid repository name".into());
    }
    let age = std::fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|m| SystemTime::now().duration_since(m).ok());
    let attempts = glib::user_cache_dir()
        .join("outpost/catalog-checks")
        .join(scope);
    let stamp = attempts.join(origin);
    let retry_age = std::fs::metadata(&stamp)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|m| SystemTime::now().duration_since(m).ok());
    if catalog_refresh_due(age, retry_age) {
        std::fs::create_dir_all(&attempts)?;
        std::fs::write(&stamp, b"")?;
        progress(format!("Updating {origin} catalog…"));
        if let Err(error) = install.update_appstream_sync(origin, None, Some(cancel)) {
            if cancel.is_cancelled() || !path.exists() {
                return Err(error.into());
            }
            progress(format!(
                "Using saved {origin} catalog while the source is unavailable."
            ));
        }
    }
    if !path.exists() {
        return Err("Catalog unavailable. Reopening Software will retry automatically.".into());
    }
    Ok(())
}
fn catalog_refresh_due(age: Option<Duration>, retry_age: Option<Duration>) -> bool {
    age.is_none_or(|age| age >= Duration::from_secs(3600))
        && retry_age
            .is_none_or(|retry| retry >= Duration::from_secs(if age.is_some() { 3600 } else { 60 }))
}
#[test]
fn catalogs_update_when_stale_and_back_off_after_failures() {
    let seconds = |s| Some(Duration::from_secs(s));
    assert!(catalog_refresh_due(None, None));
    assert!(!catalog_refresh_due(seconds(3599), None));
    assert!(catalog_refresh_due(seconds(3600), seconds(3600)));
    assert!(!catalog_refresh_due(seconds(7200), seconds(60)));
    assert!(!catalog_refresh_due(None, seconds(59)));
    assert!(!catalog_refresh_due(seconds(7200), seconds(0)));
}
