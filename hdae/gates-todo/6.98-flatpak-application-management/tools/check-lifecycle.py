#!/usr/bin/env python3
"""Real libflatpak lifecycle assertions; disposable VM and fresh scratch directory."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

probe = str(Path(sys.argv[1]).resolve())
root = Path(tempfile.mkdtemp(prefix="outpost-flatpak-lifecycle-"))
tools = Path(__file__).resolve().parent
store = root / "installation"
env = dict(os.environ, FLATPAK_USER_DIR=str(store), HOME=str(root / "home"))
Path(env["HOME"]).mkdir()
ref = "app/org.outpost.Proof/aarch64/stable"

def command(args, success=True):
    p = subprocess.run([str(a) for a in args], env=env, text=True, capture_output=True, timeout=120)
    if (p.returncode == 0) != success:
        raise AssertionError(f"{args}: {p.returncode}\n{p.stdout}\n{p.stderr}")
    return p.stdout

def backend(*args, success=True):
    output = command([probe, store, *args], success)
    events = [json.loads(line) for line in output.splitlines()]
    assert events[-1]["event"] == ("complete" if success else "error"), events
    return events

def installed():
    return {x["ref"]: x["commit"] for x in backend("list") if x["event"] == "installed"}

def build(version):
    command(["sh", tools / "build-fixture.sh", root / "fixture", version])

build("v1")
command(["flatpak", "remote-add", "--user", f"--gpg-import={root}/fixture/public.gpg", "fixture", root / "fixture/repo"])
assert any(e.get("ref") == ref for e in backend("search", "pRoOf"))
assert not any(e["event"] == "match" for e in backend("search", "not-a-match"))
backend("cancel-install", "fixture", ref, success=False)
assert ref not in installed()
backend("install", "fixture", ref)
first = installed()[ref]
assert "version=v1 marker=v1" in command(["flatpak", "run", "--user", "org.outpost.Proof", "write"])
print("PASS signed discovery, cancellation, install and v1 launch", flush=True)
build("v2")
backend("update", ref)
assert installed()[ref] != first
assert "version=v2 marker=v1" in command(["flatpak", "run", "--user", "org.outpost.Proof"])
print("PASS update changes deployment and preserves data", flush=True)
backend("remove", ref)
assert ref not in installed()
marker = Path(env["HOME"]) / ".var/app/org.outpost.Proof/data/proof.txt"
assert marker.read_text().strip() == "v1"
backend("install", "fixture", ref)
assert "version=v2 marker=v1" in command(["flatpak", "run", "--user", "org.outpost.Proof"])
backend("install", "missing-remote", "app/org.outpost.Missing/aarch64/stable", success=False)
assert ref in installed()
backend("remove", ref)
assert ref not in installed()
print("PASS remove/reinstall retains data; unavailable remote returns failure without corrupting inventory", flush=True)
print(f"Evidence scratch: {root}")
