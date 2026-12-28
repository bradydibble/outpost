//! Gate B backend proof; explicit installation path, never implicitly system-wide.
use libflatpak::{gio, prelude::*};
use serde_json::json;
use std::{
    error::Error,
    io::{self, Write},
};
fn event(value: serde_json::Value) {
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{value}");
}
fn run() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        return Err("usage: probe INSTALLATION list|search QUERY|install REMOTE REF|update REF|remove REF|cancel-install REMOTE REF".into());
    }
    let installation = libflatpak::Installation::for_path(
        &gio::File::for_path(&args[0]),
        true,
        gio::Cancellable::NONE,
    )?;
    match args[1].as_str() {
        "list" if args.len() == 2 => {
            for r in installation.list_installed_refs(gio::Cancellable::NONE)? {
                event(
                    json!({"event":"installed", "ref":r.format_ref().as_deref(), "commit":r.commit().as_deref(), "origin":r.origin().as_deref()}),
                );
            }
        }
        "search" if args.len() == 3 => {
            let query = args[2].to_lowercase();
            for remote in installation.list_remotes(gio::Cancellable::NONE)? {
                let name = remote.name().ok_or("remote without name")?;
                for r in installation.list_remote_refs_sync(&name, gio::Cancellable::NONE)? {
                    if r.kind() == libflatpak::RefKind::App
                        && r.name().is_some_and(|n| n.to_lowercase().contains(&query))
                    {
                        event(
                            json!({"event":"match", "remote":name.as_str(), "ref":r.format_ref().as_deref()}),
                        );
                    }
                }
            }
        }
        command => {
            let transaction =
                libflatpak::Transaction::for_installation(&installation, gio::Cancellable::NONE)?;
            match command {
                "install" | "cancel-install" if args.len() == 4 => {
                    transaction.add_install(&args[2], &args[3], &[])?
                }
                "update" if args.len() == 3 => transaction.add_update(&args[2], &[], None)?,
                "remove" if args.len() == 3 => transaction.add_uninstall(&args[2])?,
                _ => return Err("invalid operation or argument count".into()),
            }
            transaction.connect_new_operation(|_, operation, progress| {
                let reference = operation.get_ref().map(|s| s.to_string());
                event(json!({"event":"operation", "ref":reference}));
                progress.connect_changed(move |p| event(json!({"event":"progress", "ref":reference,"percent":p.progress(),"status":p.status().as_deref()})));
            });
            transaction.connect_operation_error(|_, operation, error, _| {
                event(json!({"event":"operation-error","ref":operation.get_ref().as_deref(),"message":error.to_string()})); false
            });
            // Fixture uses a preconfigured trusted remote; never silently add another.
            transaction.connect_add_new_remote(|_, _, _, _, _| false);
            let cancel = gio::Cancellable::new();
            if command == "cancel-install" {
                cancel.cancel();
            }
            // libflatpak-rs 0.7's operation-done trampoline assumes a non-null
            // commit, but uninstall emits null. Reconcile through nullable getters
            // after run instead of subscribing to that unsafe upstream conversion.
            transaction.run(Some(&cancel))?;
            for operation in transaction.operations() {
                if !operation.is_skipped() {
                    event(
                        json!({"event":"operation-done", "ref":operation.get_ref().as_deref(), "commit":operation.commit().as_deref()}),
                    );
                }
            }
        }
    }
    event(json!({"event":"complete"}));
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        event(json!({"event":"error", "message":error.to_string()}));
        std::process::exit(1);
    }
}
