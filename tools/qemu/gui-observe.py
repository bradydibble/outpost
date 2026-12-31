#!/usr/bin/env python3
"""Read native accessibility state; never invoke accessibility actions."""
import json
import pathlib
import sys
import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib

Atspi.set_timeout(1000, 2000)
rows = []
frame_filter = sys.argv[2] if len(sys.argv) == 3 and sys.argv[1] == 'frame' else None


def visit(node, path, depth=0, editor=False):
    if node is None or depth > 25 or len(rows) >= 1000:
        return
    try:
        node.clear_cache()  # Reuse the connection, never stale widget state.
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
        if editor and editor_text and role == 'text':
            text = node.get_text_iface()
            if text is not None:
                row['text'] = Atspi.Text.get_text(text, 0, min(Atspi.Text.get_character_count(text), 4096))
                row['selection'] = []
                for index in range(min(Atspi.Text.get_n_selections(text), 8)):
                    selection = Atspi.Text.get_selection(text, index)
                    row['selection'].append(Atspi.Text.get_text(
                        text, selection.start_offset, min(selection.end_offset, selection.start_offset + 4096)))
        rows.append(row)
        # Hidden widget descendants cannot be actionable. Keep desktop and
        # application roots, which need not expose SHOWING themselves.
        if depth >= 2 and not row['showing']:
            return
        for index in range(min(node.get_child_count(), 250)):
            visit(node.get_child_at_index(index), path + [index], depth + 1, editor)
    except Exception as error:
        rows.append({"path": path, "error": str(error)})


def observe(arguments):
    global rows, frame_filter, editor_text
    if arguments == ['state']:
        sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / 'gui'))
        from runtime_state import runtime_state
        return runtime_state()
    if arguments not in ([], ['editor-text']) and not (
            len(arguments) == 2 and arguments[0] == 'frame' and isinstance(arguments[1], str)):
        raise ValueError('Invalid read-only observation request')
    rows = []
    frame_filter = arguments[1] if arguments[:1] == ['frame'] else None
    editor_text = arguments == ['editor-text']
    context = GLib.MainContext.default()
    # Drain bounded pending bus notifications before walking fresh properties.
    for _ in range(1000):
        if not context.pending():
            break
        context.iteration(False)
    visit(Atspi.get_desktop(0), [])
    return rows


if sys.argv[1:] == ['--serve']:
    for line in sys.stdin:
        try:
            if len(line) > 4096:
                raise ValueError('Oversized observation request')
            result = {'rows': observe(json.loads(line))}
        except Exception as error:
            result = {'error': str(error)}
        print(json.dumps(result), flush=True)
else:
    print(json.dumps(observe(sys.argv[1:])))
