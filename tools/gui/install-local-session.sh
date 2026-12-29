#!/bin/sh
# Provision ONLY a disposable Linux machine, after build-local-session.sh.
set -eu
[ "$(uname -s)" = Linux ] && [ "$(id -u)" = 0 ] || exit 2
[ "${OUTPOST_TEST_DISPOSABLE:-}" = yes ] || { echo 'Disposable machine acknowledgement required' >&2; exit 2; }
[ ! -e /run/outpost/active-session-v1 ] || { echo 'Authenticated session exists' >&2; exit 2; }
root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-"$root/target/headless"}
stage=$(mktemp -d /tmp/outpost-headless-install.XXXXXX)
trap 'rm -rf "$stage"' EXIT HUP INT TERM
cd "$root"
python3 tools/gui/prepare_runner_resolver.py
DESTDIR="$stage" sh tools/rpm/install.sh
# Debian-family PAM uses its native common-* stack, including pam_systemd.
# Authentication/account validation remain real; only physical seat setup differs.
if [ -e /etc/pam.d/common-auth ]; then
    cat > "$stage/etc/pam.d/outpost" <<'PAM'
#%PAM-1.0
@include common-auth
@include common-account
session required pam_loginuid.so
session optional pam_keyinit.so force revoke
@include common-session
PAM
    # This pre-authentication fixture has no desktop portals. Newer GTK tries
    # them by default and waits for a backend that intentionally is not started.
    # Apply only to the greeter PAM service, never authenticated applications.
    install -d "$stage/etc/outpost"
    printf '%s\n' 'GDK_DEBUG=no-portals' > "$stage/etc/outpost/headless-greeter.env"
    printf '%s\n' 'session optional pam_env.so envfile=/etc/outpost/headless-greeter.env readenv=1' >> "$stage/etc/pam.d/outpost-greeter"

fi
getent group outpost-greeter >/dev/null || groupadd -r outpost-greeter
getent passwd outpost-greeter >/dev/null || useradd -r -g outpost-greeter -d /var/lib/outpost-greeter -s /usr/sbin/nologin outpost-greeter
getent passwd outpost >/dev/null || useradd -m -s /bin/bash outpost
printf 'outpost:outpost\n' | chpasswd
install -m0440 /dev/stdin /etc/sudoers.d/outpost-headless-test <<'SUDO'
outpost ALL=(ALL) NOPASSWD: ALL
SUDO
visudo -cf /etc/sudoers.d/outpost-headless-test
# Preserve existing directory permissions, especially /. The mktemp staging
# directory is private and must never supply metadata for the runner root.
python3 tools/gui/install_staged.py "$stage" /
chown outpost-greeter:outpost-greeter /var/lib/outpost-greeter
chmod 0750 /var/lib/outpost-greeter
# Guest helpers are normal readable scripts; the GUI still launches each app.
if [ "$root" != /home/outpost/src ]; then
    install -d -o outpost -g outpost /home/outpost/src
    rsync -a --exclude .git --exclude .cache --exclude target "$root/" /home/outpost/src/
    chown -R outpost:outpost /home/outpost/src
fi
update-desktop-database /usr/share/applications
sh /usr/share/outpost/selinux/install-contexts.sh
# Record every staged file, after applying the distribution's PAM configuration.
python3 - "$stage" <<'PY'
import hashlib, json, pathlib, shutil, subprocess, sys
stage = pathlib.Path(sys.argv[1])
if shutil.which('restorecon'):
    subprocess.run(['restorecon', '-F'] + [str(pathlib.Path('/') / p.relative_to(stage))
        for p in stage.rglob('*')], check=True)
entries = {str(pathlib.Path('/') / p.relative_to(stage)): hashlib.sha256(p.read_bytes()).hexdigest()
           for p in stage.rglob('*') if p.is_file()}
path = pathlib.Path('/run/outpost-headless-install.json')
path.write_text(json.dumps(entries, indent=2))
path.chmod(0o644)
PY
systemctl daemon-reload
