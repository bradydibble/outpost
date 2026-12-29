"""Read-only accessibility discovery and conversion to physical input coordinates.

GTK/AT-SPI supplies window-relative logical rectangles. The compositor adapter
must supply verified client origins and output scale; this module never guesses
window placement and never invokes AT-SPI actions.
"""
from __future__ import annotations

from dataclasses import dataclass
import math
from typing import Protocol


class ControlError(AssertionError):
    """A GUI target cannot be identified or safely mapped to input coordinates."""


@dataclass(frozen=True)
class Rect:
    x: float
    y: float
    width: float
    height: float

    def valid(self):
        return (all(math.isfinite(v) for v in
                    (self.x, self.y, self.width, self.height))
                and self.width > 0 and self.height > 0)

    def contains(self, x, y):
        return self.x <= x < self.x + self.width and self.y <= y < self.y + self.height


@dataclass(frozen=True)
class Control:
    application_pid: int
    window_path: tuple[int, ...]
    window_name: str
    path: tuple[int, ...]
    role: str
    name: str
    showing: bool
    enabled: bool
    bounds: Rect | None


@dataclass(frozen=True)
class WindowGeometry:
    """Authoritative mapping for one visible client, in logical output units.

    origin is the location corresponding to AT-SPI WINDOW (0, 0), not the outer
    decoration origin. clip is the currently visible client rectangle. Backend
    adapters must verify this convention against real GTK and compositor output.
    """
    application_pid: int
    window_path: tuple[int, ...]
    origin: tuple[float, float]
    clip: Rect
    scale: float
    physical_size: tuple[int, int]

    def point(self, control):
        if (control.application_pid, control.window_path) != (
                self.application_pid, self.window_path):
            raise ControlError("Control and compositor window identities disagree")
        bounds = control.bounds
        if bounds is None or not bounds.valid():
            raise ControlError(f"Invalid or missing bounds for {control.name!r}")
        if (not self.clip.valid() or not math.isfinite(self.scale) or self.scale <= 0
                or not all(math.isfinite(v) for v in self.origin)
                or not all(isinstance(v, int) and v > 0 for v in self.physical_size)):
            raise ControlError("Invalid compositor geometry")
        x = self.origin[0] + bounds.x + bounds.width / 2
        y = self.origin[1] + bounds.y + bounds.height / 2
        if not self.clip.contains(x, y):
            raise ControlError(f"Control {control.name!r} is clipped; scroll it into view")
        point = (math.floor(x * self.scale), math.floor(y * self.scale))
        if not (0 <= point[0] < self.physical_size[0]
                and 0 <= point[1] < self.physical_size[1]):
            raise ControlError(f"Control {control.name!r} is outside the output")
        return point


def locate(controls, *, application_pid, window_name, role, name):
    """Require an unambiguous window and target; never select the first match."""
    scoped = [c for c in controls
              if c.application_pid == application_pid and c.window_name == window_name]
    windows = {c.window_path for c in scoped if c.showing}
    if len(windows) != 1:
        raise ControlError(f"Expected one visible window {window_name!r}; found {len(windows)}")
    matches = [c for c in scoped if c.window_path in windows
               and c.role == role and c.name == name and c.showing]
    if len(matches) != 1:
        raise ControlError(f"Expected one visible {role} {name!r}; found {len(matches)}")
    control = matches[0]
    if not control.enabled:
        raise ControlError(f"Control {name!r} is disabled")
    if control.bounds is None or not control.bounds.valid():
        raise ControlError(f"Invalid or missing bounds for {name!r}")
    return control


class GuiBackend(Protocol):
    """Transport contract: observations plus real input, never UI action RPCs."""
    def controls(self) -> list[Control]: ...
    def geometry(self, control: Control) -> WindowGeometry: ...
    def click(self, x: int, y: int) -> None: ...


@dataclass(frozen=True)
class Locator:
    backend: GuiBackend
    application_pid: int
    window_name: str
    role: str
    name: str

    def resolve(self):
        return locate(self.backend.controls(), application_pid=self.application_pid,
                      window_name=self.window_name, role=self.role, name=self.name)

    def click(self):
        # Never retain accessibility objects/positions from an earlier test step.
        control = self.resolve()
        geometry = self.backend.geometry(control)
        current = self.resolve()
        if current != control or self.backend.geometry(current) != geometry:
            raise ControlError(f"Control {self.name!r} moved or changed before input; retry discovery")
        self.backend.click(*geometry.point(current))
        # The caller must assert the resulting behavior. Metadata does not prove
        # that a different surface did not occlude the control during the click.
