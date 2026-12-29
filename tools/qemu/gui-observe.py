#!/usr/bin/env python3
"""Read native accessibility state; never invoke accessibility actions."""
import json
import pathlib
import sys
import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi

Atspi.set_timeout(1000, 2000)
rows = []
frame_filter = sys.argv[2] if len(sys.argv) == 3 and sys.argv[1] == 'frame' else None


def visit(node, path, depth=0, editor=False):
    if node is None or depth > 25 or len(rows) >= 1000:
        return
    try:
        role = node.get_role_name()
        name = node.get_name()
        if role == 'frame' and frame_filter is not None and name != frame_filter:
            return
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


if len(sys.argv) == 2 and sys.argv[1] == "state":
    sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / 'gui'))
    from runtime_state import runtime_state
    print(json.dumps(runtime_state()))
else:
    visit(Atspi.get_desktop(0), [])
    print(json.dumps(rows))
