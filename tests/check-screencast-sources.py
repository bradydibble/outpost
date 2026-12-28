"""Run the ScreenCast probe against a private D-Bus service."""

from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import subprocess
import sys

from gi.repository import Gio, GLib

PROBE = Path(__file__).with_name("screencast-sources-probe.py")
PROPERTIES = Gio.DBusNodeInfo.new_for_xml("""
<node><interface name="org.freedesktop.DBus.Properties">
  <method name="Get">
    <arg type="s" direction="in"/><arg type="s" direction="in"/>
    <arg type="v" direction="out"/>
  </method>
</interface></node>
""")


def exercise(loop, queries):
    def check(source, expected, message):
        queries.clear()
        try:
            result = subprocess.run([sys.executable, PROBE, *source.split()],
                                    capture_output=True, text=True, timeout=10)
        except subprocess.TimeoutExpired as error:
            raise AssertionError((source, "timeout", error.stdout, error.stderr)) from error
        if queries != [("org.freedesktop.portal.ScreenCast", "AvailableSourceTypes")]:
            raise AssertionError((source, queries, result))
        if result.returncode != expected or message not in result.stdout + result.stderr:
            raise AssertionError((source, expected, message, result))

    try:
        for mask in (0, 1, 2, 3, 4, 7):
            for source, supported in (("monitor", (1, 3, 7)), ("window", (2, 3, 7)),
                                      ("monitor window", (3, 7))):
                check(source, 0 if mask in supported else 1, f"AvailableSourceTypes = {mask:#x}")
        check("monitor", 2, "unsigned 32-bit")
        check("window", 2, "unsigned 32-bit")
        check("window", 2, "UnknownInterface")
    finally:
        GLib.idle_add(loop.quit)


def service():
    queries = []
    replies = iter([GLib.Variant("u", m) for m in (0, 1, 2, 3, 4, 7) for _ in range(3)]
                   + [GLib.Variant("s", "3"), GLib.Variant("i", 3)])

    def get(bus, sender, path, interface, method, params, call):
        queries.append(params.unpack())
        if params.unpack() != ("org.freedesktop.portal.ScreenCast", "AvailableSourceTypes"):
            call.return_dbus_error("org.example.WrongProperty", "Unexpected query")
            return
        value = next(replies, None)
        if value is None:
            call.return_dbus_error("org.freedesktop.DBus.Error.UnknownInterface", "Unavailable")
        else:
            call.return_value(GLib.Variant("(v)", (value,)))

    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    bus.register_object("/org/freedesktop/portal/desktop", PROPERTIES.interfaces[0], get)
    reply = bus.call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus",
                          "org.freedesktop.DBus", "RequestName",
                          GLib.Variant("(su)", ("org.freedesktop.portal.Desktop", 4)),
                          None, Gio.DBusCallFlags.NONE, 3000, None)
    if reply.unpack() != (1,):
        raise RuntimeError(f"Could not claim private test name: {reply.unpack()}")
    loop = GLib.MainLoop()
    with ThreadPoolExecutor(max_workers=1) as pool:
        result = pool.submit(exercise, loop, queries)
        loop.run()
        result.result()


if __name__ == "__main__":
    usage = subprocess.run([sys.executable, PROBE, "monitor", "--help"],
                           capture_output=True, text=True, timeout=10)
    if usage.returncode != 2:
        raise AssertionError(usage)
    missing = subprocess.run([sys.executable, "-I", "-S", PROBE, "monitor"],
                             capture_output=True, text=True, timeout=10)
    if missing.returncode != 2 or "Install PyGObject" not in missing.stderr:
        raise AssertionError(missing)
    subprocess.run(["dbus-run-session", "--", sys.executable, "-c",
                    "import runpy, sys; runpy.run_path(sys.argv[1])['service']()", __file__],
                   check=True)
