"""Read-only system snapshot shared by local and remote GUI drivers."""
import pathlib
import pwd


def read_records(runtime, prefix):
    """Read published numeric Workspace records, not atomic-write temporaries."""
    records = {}
    for path in runtime.glob(prefix + '*'):
        if not path.name[len(prefix):].isdigit():
            continue
        try:
            records[path.name] = path.read_text()
        except FileNotFoundError:
            # A Workspace can close between enumeration and reading.
            continue
    return records


def runtime_state(uid=None):
    if uid is None:
        uid = pwd.getpwnam("outpost").pw_uid
    runtime = pathlib.Path(f"/run/user/{uid}")
    policies = {}
    for contents in read_records(runtime, "outpost-workspace-policy-v1-").values():
        values = dict(line.split("=", 1) for line in contents.splitlines() if "=" in line)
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
            "windows": read_records(runtime, "outpost-windows-v2-"),
            "metrics": (runtime / "outpost-gate4-metrics").read_text(),
            "creation_pending": (runtime / "outpost-workspace-create").exists()}

