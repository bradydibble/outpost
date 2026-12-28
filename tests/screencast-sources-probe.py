#!/usr/bin/env python3
"""Check the source types advertised by the ScreenCast portal (NET-05).

Exit 0 for all requested bits, 1 for missing bits and 2 for usage or query errors.
"""

import argparse
import sys

try:
    from gi.repository import Gio, GLib
except (ImportError, ValueError) as error:
    print(f"Install PyGObject with Gio and GLib: {error}", file=sys.stderr)
    sys.exit(2)


def available_sources():
    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    # Query the public frontend. No CreateSession, capture or input request.
    reply = bus.call_sync(
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.DBus.Properties",
        "Get",
        GLib.Variant("(ss)", ("org.freedesktop.portal.ScreenCast", "AvailableSourceTypes")),
        GLib.VariantType.new("(v)"),
        Gio.DBusCallFlags.NONE,
        5000,
        None,
    )
    value = reply.get_child_value(0).get_variant()
    if value.get_type_string() != "u":
        raise ValueError("AvailableSourceTypes must be an unsigned 32-bit mask")
    return value.get_uint32()


def main():
    types = {"monitor": 1, "window": 2}
    parser = argparse.ArgumentParser(description=__doc__, add_help=False)
    parser.add_argument("source", choices=types, nargs="+")
    args = parser.parse_args()
    try:
        mask = available_sources()
    except (GLib.Error, ValueError) as error:
        print(f"ScreenCast query failed: {error}", file=sys.stderr)
        sys.exit(2)
    print(f"AvailableSourceTypes = {mask:#x}")
    missing = [name for name in args.source if not mask & types[name]]
    if missing:
        sys.exit("Not advertised: " + ", ".join(missing))


if __name__ == "__main__":
    main()
