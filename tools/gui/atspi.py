"""Bounded, read-only AT-SPI snapshot. Requires Linux python3-gobject/AT-SPI."""
from controls import Control, ControlError, Rect


def snapshot(max_nodes=2000, max_depth=30):
    import gi
    gi.require_version("Atspi", "2.0")
    from gi.repository import Atspi

    Atspi.set_timeout(1000, 2000)
    import time
    deadline = time.monotonic() + 5
    controls = []
    visited = 0

    def visit(node, path, pid, window, depth):
        nonlocal visited
        if node is None:
            return
        if time.monotonic() > deadline:
            raise ControlError("Accessibility snapshot deadline exceeded")
        visited += 1
        if visited > max_nodes or depth > max_depth:
            raise ControlError("Accessibility tree limit exceeded; snapshot is incomplete")
        role = node.get_role_name()
        name = node.get_name()
        if role == "application":
            pid = node.get_process_id()
        if role in ("frame", "dialog", "window"):
            window = (path, name)
        states = node.get_state_set()
        if window is not None:
            component = node.get_component_iface()
            bounds = None
            if component is not None:
                rect = component.get_extents(Atspi.CoordType.WINDOW)
                bounds = Rect(rect.x, rect.y, rect.width, rect.height)
            controls.append(Control(
                pid, window[0], window[1], path, role, name,
                states.contains(Atspi.StateType.SHOWING),
                states.contains(Atspi.StateType.SENSITIVE), bounds))
        count = node.get_child_count()
        if count < 0 or count > max_nodes - visited:
            raise ControlError("Accessibility child count exceeds snapshot limit")
        for index in range(count):
            visit(node.get_child_at_index(index), path + (index,), pid, window, depth + 1)

    try:
        visit(Atspi.get_desktop(0), (), 0, None, 0)
    except ControlError:
        raise
    except Exception as error:
        raise ControlError(f"Accessibility snapshot failed: {error}") from error
    return controls


if __name__ == "__main__":
    import json
    from dataclasses import asdict
    print(json.dumps([asdict(c) for c in snapshot()], indent=2))
