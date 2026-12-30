#!/usr/bin/env python3
"""Real GUI Workspace journeys against a disposable QEMU desktop.

Only QEMU keyboard/tablet events perform desktop actions. SSH reads outcomes and
prepares test fixtures; it never submits a Workspace control command.
"""
import argparse
import json
import pathlib
import socket
import signal
import shlex
import subprocess
import struct
import zlib
import time


class Desktop:
    user_uid = 1000
    expected_selinux = "Enforcing"
    def __init__(self, monitor, key, port, artifacts):
        self.monitor = str(monitor)
        self.artifacts = pathlib.Path(artifacts).resolve()
        self.artifacts.mkdir(parents=True, exist_ok=True)
        self.ssh = ["ssh", "-i", str(key), "-p", str(port), "-o", "BatchMode=yes",
                    "-o", "ConnectTimeout=5", "-o", "StrictHostKeyChecking=no",
                    "-o", "UserKnownHostsFile=/dev/null", "-o", "LogLevel=ERROR",
                    "outpost@127.0.0.1"]
        self.events = []
        self.width, self.height = 1280, 800

    def guest(self, command, timeout=15):
        result = subprocess.run(self.ssh + [command], capture_output=True, text=True,
                                timeout=timeout, check=True)
        return result.stdout

    @staticmethod
    def response(stream):
        for _ in range(100):
            line = stream.readline(65537)
            if not line:
                raise RuntimeError("QEMU monitor disconnected")
            if len(line) > 65536:
                raise RuntimeError("QEMU monitor response exceeded limit")
            data = json.loads(line)
            if "error" in data:
                raise RuntimeError("QEMU: " + str(data["error"]))
            if "return" in data:
                return data["return"]
        raise RuntimeError("QEMU monitor did not acknowledge command")

    def qmp(self, command, arguments=None):
        with socket.socket(socket.AF_UNIX) as channel:
            channel.settimeout(5)
            channel.connect(self.monitor)
            with channel.makefile("rb") as stream:
                greeting = json.loads(stream.readline(65537))
                if "QMP" not in greeting:
                    raise RuntimeError("Not a QEMU machine-protocol socket")
                channel.sendall(b'{"execute":"qmp_capabilities"}\n')
                self.response(stream)
                request = {"execute": command, "arguments": arguments or {}}
                channel.sendall(json.dumps(request).encode() + b"\n")
                result = self.response(stream)
        self.events.append({"time": time.time(), "input": request})
        return result

    def key(self, key):
        self.qmp("send-key", {"keys": [{"type": "qcode", "data": k} for k in key.split("-")],
                              "hold-time": 80})
        time.sleep(.18)  # Release modifiers before the next physical event.

    def click(self, x, y):
        self.qmp("input-send-event", {"events": [
            {"type": "abs", "data": {"axis": "x", "value": round(x * 32767 / self.width)}},
            {"type": "abs", "data": {"axis": "y", "value": round(y * 32767 / self.height)}},
        ]})
        time.sleep(.12)
        for down in (True, False):
            self.qmp("input-send-event", {"events": [
                {"type": "btn", "data": {"button": "left", "down": down}}]})
            time.sleep(.12)
        time.sleep(.2)

    def type(self, value):
        for char in value:
            if char.isascii() and char.isalnum():
                self.key(("shift-" if char.isupper() else "") + char.lower())
            elif char in " -/._":
                self.key({" ": "spc", "-": "minus", "/": "slash",
                          ".": "dot", "_": "shift-minus"}[char])
            else:
                raise ValueError(f"unsupported test input character: {char!r}")

    def capture(self, name):
        path = self.artifacts / (name + ".ppm")
        self.qmp("screendump", {"filename": str(path)})
        self.wait(lambda: path.exists() and path.stat().st_size > 32,
                  "screenshot " + name, timeout=5)
        with path.open("rb") as stream:
            if stream.readline().strip() != b"P6":
                raise RuntimeError("unexpected QEMU screenshot format")
            self.width, self.height = map(int, stream.readline().split())
            if stream.readline().strip() != b"255":
                raise RuntimeError("unexpected QEMU screenshot depth")
            pixels = stream.read()
        if len(pixels) != self.width * self.height * 3:
            raise RuntimeError("incomplete QEMU screenshot")
        # Lossless encoding of the actual scanout; no reconstruction or scaling.
        def chunk(kind, data):
            return (struct.pack("!I", len(data)) + kind + data
                    + struct.pack("!I", zlib.crc32(kind + data)))
        stride = self.width * 3
        scanlines = b"".join(b"\0" + pixels[i:i + stride] for i in range(0, len(pixels), stride))
        png = (b"\x89PNG\r\n\x1a\n"
               + chunk(b"IHDR", struct.pack("!2I5B", self.width, self.height, 8, 2, 0, 0, 0))
               + chunk(b"IDAT", zlib.compress(scanlines)) + chunk(b"IEND", b""))
        path.with_suffix(".png").write_bytes(png)
        path.unlink()
        return path.with_suffix(".png")

    @staticmethod
    def wait(predicate, label, timeout=20):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            result = predicate()
            if result:
                return result
            time.sleep(.2)
        raise AssertionError("Timed out: " + label)

    def state(self):
        return json.loads(self.guest("sudo python3 /home/outpost/src/tools/qemu/gui-observe.py state"))

    def accessible(self, frame=None):
        selector = '' if frame is None else ' frame ' + shlex.quote(frame)
        data = json.loads(self.guest(
            f"XDG_RUNTIME_DIR=/run/user/{self.user_uid} "
            f"DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/{self.user_uid}/bus "
            "python3 /home/outpost/src/tools/qemu/gui-observe.py" + selector))
        (self.artifacts / "accessibility.json").write_text(json.dumps(data, indent=2))
        return data

    @staticmethod
    def running(state):
        return {key: policy for key, policy in state["policies"].items()
                if policy["state"] == "running"}

    @staticmethod
    def descendants(state, root):
        found = {str(root)}
        while True:
            children = {pid for pid, process in state["processes"].items()
                        if process["parent"] in found}
            if children <= found:
                return found
            found.update(children)

    def application_domain(self, state, workspace):
        policy = self.running(state)[workspace]
        descendants = self.descendants(state, policy["supervisor-pid"])
        editors = [pid for pid in descendants
                   if state["processes"].get(pid, {}).get("name") == "outpost-editor"]
        if not editors:
            return False
        windows = state["windows"].get("outpost-windows-v2-" + workspace, "")
        if "outpost-editor" not in windows:
            return False
        compositors = [process for process in state["processes"].values()
                       if process["name"] == "outpost-composi"]
        assert len(compositors) == 1, "expected one authenticated compositor"
        for pid in editors:
            app = state["processes"][pid]
            if policy["root"] == "blocked":
                assert app["no_new_privs"] == "1", "root-blocked app lost NO_NEW_PRIVS"
            if policy["profile"] in ("sandboxed", "ephemeral"):
                assert not app["fuse_device"], "temporary FUSE device leaked to applications"
                for capability in (12, 21, 27):  # NET_ADMIN, SYS_ADMIN, MKNOD
                    assert not int(app["cap_bounding"], 16) & (1 << capability), (
                        "private app retained privileged setup capability")
                namespaces = ["mnt", "pid"]
                if policy["profile"] == "sandboxed" or policy["network"] == "disabled":
                    namespaces.append("net")
                for namespace in namespaces:
                    assert app["namespaces"][namespace] != compositors[0]["namespaces"][namespace], (
                        "private app retained host " + namespace + " namespace")
        return descendants

    def control(self, frame, name, role=None):
        rows = self.accessible(frame)
        frames = [row for row in rows if row.get("role") == "frame"
                  and row.get("name") == frame and row.get("showing")]
        if len(frames) != 1:
            return None
        root = frames[0]
        matches = [row for row in rows if row.get("name") == name
                   and row.get("showing") and row.get("enabled")
                   and row["path"][:len(root["path"])] == root["path"]
                   and (role is None or row.get("role") in
                        (role if isinstance(role, tuple) else (role,)))]
        return (root, matches[0]) if len(matches) == 1 else None

    def press(self, frame, name, role="button"):
        # GTK lists the controls of a new window before the window has a size, and
        # a page moves its controls while it opens. Both make a click miss.
        last = None
        def placed():
            nonlocal last
            found = self.control(frame, name, role)
            bounds = found and [row["bounds"] for row in found]
            settled = bounds and bounds == last and all(size > 0 for box in bounds for size in box[2:])
            last = bounds
            return found if settled else None
        root, item = self.wait(placed, frame + ": " + name)
        _, _, width, height = root["bounds"]
        if frame == "Outpost Overview":
            origin = ((self.width - width) / 2, self.height - height - 20)
        elif frame == "New Workspace":
            origin = ((self.width - width) / 2, (self.height - height) / 2)
        else:
            raise ValueError("Uncalibrated native surface: " + frame)
        x, y, width, height = item["bounds"]
        self.click(origin[0] + x + width / 2, origin[1] + y + height / 2)

    def new_workspace(self, profile):
        self.press("Outpost Overview", "New Workspace")
        self.press("New Workspace", profile, "label")

    def overview(self):
        if "view=overview" not in self.state()["metrics"]:
            self.key("ctrl-shift-spc")
        self.wait(lambda: "view=overview" in self.state()["metrics"], "Overview")
        time.sleep(.7)  # Complete the production Overview transition before clicking.

    def launch_editor(self, workspace):
        # The launcher can publish its policy before GTK removes the modal.
        # Shortcuts sent under that modal correctly go to the dialog instead.
        self.wait(lambda: not self.state()['creation_pending'], 'Workspace creation completed')
        self.wait(lambda: not any(row.get('role') == 'frame' and row.get('name') == 'New Workspace'
                                 and row.get('showing') for row in self.accessible()),
                  'Workspace creation dialog dismissed')
        self.key("ctrl-" + workspace)
        self.wait(lambda: "view=work" in self.state()["metrics"], "Workspace view")
        time.sleep(.7)
        self.click(74, 766)  # Applications, fixed 1280x800 laboratory fixture.
        self.wait(lambda: self.control("Outpost Shell Workspace " + workspace,
                                       "Editor", "button"), "Editor tile")
        time.sleep(.5)
        self.click(306, 330)
        descendants = self.wait(lambda: self.application_domain(self.state(), workspace),
                                "Editor window and application domain")
        self.capture("workspace-" + workspace + "-editor")
        return descendants

    def close_workspace(self, workspace, descendants, baseline):
        assert workspace == "2", "close fixture only owns the second Workspace"
        self.overview()
        self.capture("before-close")
        self.click(1186, 230)
        time.sleep(.5)
        self.capture("close-confirmation")
        self.click(712, 467)
        self.wait(lambda: set(self.running(self.state())) == {"1"}, "Workspace removed")
        self.wait(lambda: not descendants.intersection(self.state()["processes"]),
                  "Workspace descendant cleanup")
        assert self.running(self.state())["1"]["supervisor-pid"] == baseline, (
            "closing the test Workspace disturbed the initial Workspace")

    def verify_installation(self):
        self.guest("rpm -V --noconfig outpost")

    def journeys(self, report):
        assert (self.width, self.height) == (1280, 800), "expected 1280x800 GUI fixture"
        self.verify_installation()
        initial = self.running(self.state())
        assert set(initial) == {"1"}, "fresh GUI run must start with exactly one Workspace"
        assert self.guest("getenforce").strip() == self.expected_selinux, "SELinux mode changed"
        baseline = initial["1"]["supervisor-pid"]
        self.overview()
        self.new_workspace("Sandboxed")
        self.press("New Workspace", "Cancel")
        self.wait(lambda: not self.state()["creation_pending"], "creation cancelled")
        assert self.running(self.state()) == initial, "cancel created a Workspace"
        report["checks"].append("cancel leaves initial Workspace unchanged")
        self.capture("cancelled")
        for profile, label in (("host-access", "Host Access"),
                               ("sandboxed", "Sandboxed"), ("ephemeral", "Ephemeral")):
            self.overview()
            self.new_workspace(label)
            self.press("New Workspace", "Create Workspace")
            policy = self.wait(lambda: self.running(self.state()).get("2"),
                               label + " creation")
            assert policy["profile"] == profile, "created wrong isolation profile"
            assert policy["network"] == "enabled", "default network was silently disabled"
            assert policy["selinux-enforcing"] == str(self.expected_selinux == "Enforcing").lower(), "Workspace SELinux mode differs from host"
            self.capture(profile + "-created")
            descendants = self.launch_editor("2")
            self.capture(profile + "-editor")
            self.close_workspace("2", descendants, baseline)
            report["checks"].append(label + ": create, Editor domain, Overview, close, cleanup")
            self.capture(profile + "-closed")
        self.retry_invalid_share(report, baseline)

    def retry_invalid_share(self, report, baseline):
        self.overview()
        self.new_workspace("Sandboxed")
        self.press("New Workspace", "Isolation and folder shares")
        self.press("New Workspace", "Add folder share")
        # Adding a share focuses its host-path entry in the native dialog.
        self.type("/tmp/outpost-gui-missing-folder")
        self.press("New Workspace", "Create Workspace")
        self.wait(lambda: self.control("New Workspace", "Enter an existing absolute host folder",
                                       "label"), "visible invalid-folder error")
        assert set(self.running(self.state())) == {"1"}, "invalid share created a Workspace"
        assert self.state()["creation_pending"], "failed creation dismissed its recovery UI"
        self.capture("invalid-share")
        self.press("New Workspace", "Remove share")
        self.press("New Workspace", "Back")
        self.press("New Workspace", "Capabilities")
        root_label = "Permits authenticated sudo within this Workspace's isolation boundary."
        self.wait(lambda: self.control("New Workspace", root_label, ("switch", "check box")), "root switch")
        self.click(984, 248)  # GTK reports content bounds without this row's CSS padding.
        self.wait(lambda: not self.control("New Workspace", root_label, ("switch", "check box"))[1]["checked"],
                  "root switch disabled")
        self.press("New Workspace", "Create Workspace")
        policy = self.wait(lambda: self.running(self.state()).get("2"), "corrected creation retry")
        assert policy["root"] == "blocked", "root restriction was not sealed"
        descendants = self.launch_editor("2")
        self.capture("root-blocked-retry")
        self.close_workspace("2", descendants, baseline)
        report["checks"].append("invalid share: visible failure, correction, root-blocked retry and cleanup")

    def installation_identity_command(self):
        return "rpm -q outpost; uname -a; sha256sum /usr/local/bin/outpost-compositor /usr/local/bin/outpost-workspace-launcher /usr/local/sbin/outpost-network-broker; rpm -V --noconfig outpost"

    def evidence(self):
        commands = {
            "identity.txt": self.installation_identity_command(),
            "journal.txt": "sudo journalctl -b --no-pager -n 1000",
            "selinux.txt": "getenforce; sudo tail -n 400 /var/log/audit/audit.log",
            "processes.txt": "ps -eo pid,ppid,stat,args",
            "policy.txt": f"cat /run/user/{self.user_uid}/outpost-workspace-policy-v1-* 2>/dev/null || true",
            "windows.txt": f"cat /run/user/{self.user_uid}/outpost-windows-v2-* 2>/dev/null || true",
            "metrics.txt": f"cat /run/user/{self.user_uid}/outpost-gate4-metrics 2>/dev/null || true",
        }
        for name, command in commands.items():
            try:
                output = self.guest(command)
            except subprocess.CalledProcessError as error:
                output = (error.stdout or "") + (error.stderr or "") + str(error)
            except Exception as error:
                output = str(error)
            (self.artifacts / name).write_text(output)
        (self.artifacts / "input.json").write_text(json.dumps(self.events, indent=2))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--monitor", required=True)
    parser.add_argument("--key", required=True)
    parser.add_argument("--port", required=True, type=int)
    parser.add_argument("--owner", required=True)
    parser.add_argument("--artifacts", required=True)
    args = parser.parse_args()
    desktop = Desktop(args.monitor, args.key, args.port, args.artifacts)
    report = {"status": "failed", "checks": [], "started": time.time()}
    owned = False
    try:
        marker = desktop.guest("cat /run/outpost-gui-test-owner").strip()
        if not args.owner or marker != args.owner:
            raise RuntimeError("Refusing a VM not owned by this disposable test run")
        owned = True
        desktop.capture("initial")
        def expired(_signal, _frame):
            raise TimeoutError("GUI suite exceeded ten-minute deadline")
        signal.signal(signal.SIGALRM, expired)
        signal.alarm(600)
        desktop.journeys(report)
        report["status"] = "passed"
    except Exception as error:
        report["error"] = str(error)
        if owned:
            try:
                desktop.capture("failure")
            except Exception as capture_error:
                report["capture_error"] = str(capture_error)
    finally:
        signal.alarm(0)
        if owned:
            desktop.evidence()
        report["finished"] = time.time()
        (desktop.artifacts / "result.json").write_text(json.dumps(report, indent=2) + "\n")
        print(json.dumps(report, indent=2), flush=True)
    return 0 if report["status"] == "passed" else 1


if __name__ == "__main__":
    raise SystemExit(main())
