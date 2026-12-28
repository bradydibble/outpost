#!/usr/bin/env python3
"""Compare X server atom namespaces between two test clients (HW-01)."""

import argparse
import ctypes
import os
import secrets
import sys
import zlib


def checked(value):
    # Input is 16 bytes encoded as 32 lowercase hex digits by both callers.
    # Detect copy errors. This is not authentication.
    return f"{value}-{zlib.crc32(value.encode()):08x}"


def main():
    parser = argparse.ArgumentParser(description=__doc__, add_help=False)
    parser.add_argument("mode", choices=["mark", "shared", "separate"])
    parser.add_argument("token", nargs="?")
    args = parser.parse_args()
    if args.mode == "mark":
        if args.token is not None:
            parser.error("mark generates its own token")
        token = checked(secrets.token_hex(16))
    else:
        token = args.token
        value = (token or "").split("-")[0]
        if (len(value) != 32 or any(c not in "0123456789abcdef" for c in value)
                or token != checked(value)):
            parser.error("copy the full token with checksum from mark")

    # A unique atom stays in this X server until reset. Never enumerate other clients.
    if not os.environ.get("DISPLAY"):
        parser.error("No X display in this Workspace")
    try:
        x = ctypes.CDLL("libX11.so.6")
    except OSError as error:
        parser.error(str(error))
    x.XOpenDisplay.argtypes = [ctypes.c_char_p]
    x.XOpenDisplay.restype = ctypes.c_void_p
    x.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
    x.XInternAtom.restype = ctypes.c_ulong
    x.XCloseDisplay.argtypes = [ctypes.c_void_p]
    x.XCloseDisplay.restype = ctypes.c_int
    display = x.XOpenDisplay(None)
    if not display:
        parser.error("Cannot open DISPLAY")
    try:
        name = ("_OUTPOST_TEST_" + token).encode("ascii")
        atom = x.XInternAtom(display, name, args.mode != "mark")
        if args.mode == "mark":
            if not atom:
                parser.error("Could not create the test atom")
            print(token, flush=True)
            try:
                print("Press Enter after both checks.", file=sys.stderr)
                input()
            except EOFError:
                parser.error("mark needs interactive input")
        elif bool(atom) != (args.mode == "shared"):
            print("Unexpected X atom visibility", file=sys.stderr)
            sys.exit(1)
    finally:
        x.XCloseDisplay(display)


if __name__ == "__main__":
    main()
