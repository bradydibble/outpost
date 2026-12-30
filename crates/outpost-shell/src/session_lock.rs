//! Lock the session when logind asks for it.
use super::*;
use glib::variant::ObjectPath;

const LOGIND: &str = "org.freedesktop.login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
const SESSION: &str = "org.freedesktop.login1.Session";

pub(super) fn start(action: impl Fn() + 'static) {
    glib::MainContext::default().spawn_local(async move {
        match gio::bus_get_future(gio::BusType::System).await {
            Ok(connection) => watch(connection, action),
            Err(error) => eprintln!("Outpost session lock is unavailable: {error}"),
        }
    });
}

fn watch(connection: gio::DBusConnection, action: impl Fn() + 'static) {
    connection.clone().call(
        Some(LOGIND),
        "/org/freedesktop/login1",
        MANAGER,
        "GetSessionByPID",
        Some(&(std::process::id(),).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        5000,
        None::<&gio::Cancellable>,
        move |reply| {
            let Some((session,)) = reply.ok().and_then(|r| r.get::<(ObjectPath,)>()) else {
                eprintln!("Outpost session lock is unavailable: logind reported no session.");
                return;
            };
            let subscription = subscribe(&connection, session.as_str(), action);
            // The subscription lives as long as the process.
            std::mem::forget((connection, subscription));
        },
    );
}

/// Subscribe to the Lock signal of one logind session; the returned
/// subscription stops receiving when dropped.
fn subscribe(
    connection: &gio::DBusConnection,
    session: &str,
    action: impl Fn() + 'static,
) -> gio::SignalSubscription {
    connection.subscribe_to_signal(
        Some(LOGIND),
        Some(SESSION),
        Some("Lock"),
        Some(session),
        None,
        gio::DBusSignalFlags::NONE,
        move |_| action(),
    )
}

#[cfg(test)]
mod tests;
