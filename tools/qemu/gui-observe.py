#!/usr/bin/env python3
"""Read native accessibility state; never invoke accessibility actions."""
import json
import pathlib
import pwd
import sys
import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi

Atspi.set_timeout(1000, 2000)
rows = []


def visit(node, path, depth=0, editor=False):
    if node is None or depth > 25 or len(rows) >= 1000:
        return
    try:
        role = node.get_role_name()
        name = node.get_name()
        editor = editor or (role == "frame" and name == "Outpost Editor")
        state = node.get_state_set()
        row = {"path": path, "role": role, "name": name,
               "showing": state.contains(Atspi.StateType.SHOWING),
               "enabled": state.contains(Atspi.StateType.SENSITIVE),
               "focused": state.contains(Atspi.StateType.FOCUSED),
               "checked": state.contains(Atspi.StateType.CHECKED),
               "pressed": state.contains(Atspi.StateType.PRESSED)}
        component = node.get_component_iface()
        if component is not None:
            bounds = component.get_extents(Atspi.CoordType.WINDOW)
            row["bounds"] = [bounds.x, bounds.y, bounds.width, bounds.height]
        if editor and sys.argv[1:] == ['editor-text'] and role == 'text':
            text = node.get_text_iface()
            if text is not None:
                row['text'] = Atspi.Text.get_text(text, 0, min(Atspi.Text.get_character_count(text), 4096))
        rows.append(row)
        # Hidden widget descendants cannot be actionable. Keep desktop and
        # application roots, which need not expose SHOWING themselves.
        if depth >= 2 and not row['showing']:
            return
        for index in range(min(node.get_child_count(), 250)):
            visit(node.get_child_at_index(index), path + [index], depth + 1, editor)
    except Exception as error:
        rows.append({"path": path, "error": str(error)})


def runtime_state():
    uid = pwd.getpwnam("outpost").pw_uid
    runtime = pathlib.Path(f"/run/user/{uid}")
    policies = {}
    for path in runtime.glob("outpost-workspace-policy-v1-*"):
        values = dict(line.split("=", 1) for line in path.read_text().splitlines() if "=" in line)
        policies[values["workspace"]] = values
    processes = {}
    for path in pathlib.Path("/proc").glob("[0-9]*"):
        try:
            status = dict(line.split(":", 1) for line in (path / "status").read_text().splitlines())
            if status["Uid"].split()[0] != str(uid):
                continue
            processes[path.name] = {
                "parent": status["PPid"].strip(), "name": status["Name"].strip(),
                "no_new_privs": status.get("NoNewPrivs", "").strip(),
                "cap_bounding": status.get("CapBnd", "0").strip(),
                "fuse_device": (path / "root/dev/fuse").exists(),
                "namespaces": {name: str((path / "ns" / name).readlink())
                               for name in ("mnt", "pid", "net")},
            }
        except (OSError, KeyError):
            continue  # Processes may exit while the read-only snapshot is taken.
    return {"policies": policies, "processes": processes,
            "windows": {p.name: p.read_text() for p in runtime.glob("outpost-windows-v2-*")},
            "metrics": (runtime / "outpost-gate4-metrics").read_text(),
            "creation_pending": (runtime / "outpost-workspace-create").exists()}


if len(sys.argv) == 2 and sys.argv[1] == "state":
    print(json.dumps(runtime_state()))
else:
    visit(Atspi.get_desktop(0), [])
    print(json.dumps(rows))
