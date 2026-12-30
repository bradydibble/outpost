use super::*;

struct FakeLogind {
    pid: String,
    server: gio::DBusConnection,
    client: gio::DBusConnection,
}

impl Drop for FakeLogind {
    fn drop(&mut self) {
        let _ = self.client.close_sync(None::<&gio::Cancellable>);
        let _ = self.server.close_sync(None::<&gio::Cancellable>);
        let _ = std::process::Command::new("kill").arg(&self.pid).status();
    }
}

impl FakeLogind {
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
                Some(&(LOGIND, 0u32).to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                5000,
                None::<&gio::Cancellable>,
            )
            .unwrap();
        Self {
            pid,
            server,
            client,
        }
    }

    fn emit(&self, signal: &str, path: &str) {
        self.server
            .emit_signal(None, path, SESSION, signal, None)
            .unwrap();
    }
}

fn settle_until(context: &glib::MainContext, condition: impl Fn() -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(1);
    loop {
        while context.iteration(false) {}
        if condition() {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for logind"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn only_lock_on_the_own_session_calls_the_action() {
    let logind = FakeLogind::new();
    // A private main context keeps every dispatch on this thread, so the
    // subscription's Rc is only touched here.
    let context = glib::MainContext::new();
    context
        .with_thread_default(|| {
            let locks = Rc::new(Cell::new(0));
            let counted = locks.clone();
            let _subscription = subscribe(
                &logind.client,
                "/org/freedesktop/login1/session/1",
                move || counted.set(counted.get() + 1),
            );
            // Two round-trips cover the name-owner lookup and the match
            // rule of the subscription.
            for _ in 0..2 {
                let done = Rc::new(Cell::new(false));
                let finished = done.clone();
                logind.client.call(
                    Some("org.freedesktop.DBus"),
                    "/org/freedesktop/DBus",
                    "org.freedesktop.DBus",
                    "ListNames",
                    None,
                    None,
                    gio::DBusCallFlags::NONE,
                    5000,
                    None::<&gio::Cancellable>,
                    move |_| finished.set(true),
                );
                settle_until(&context, || done.get());
            }
            logind.emit("Unlock", "/org/freedesktop/login1/session/1");
            logind.emit("Lock", "/org/freedesktop/login1/session/2");
            logind.emit("Lock", "/org/freedesktop/login1/session/1");
            // D-Bus delivers in order, so the ignored signals were dispatched once the own Lock is.
            settle_until(&context, || locks.get() == 1);
            assert_eq!(locks.get(), 1);
        })
        .unwrap();
}
