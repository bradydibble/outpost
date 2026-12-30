#!/bin/sh
set -eu

socket=/run/outpost/login-manager-v1.sock
config=/etc/outpost/login-manager.conf
background=/usr/share/outpost/backgrounds/aurora-fold.png
managed=/var/lib/outpost/login-background.user.png

wait_for_owner() {
    expected=$1
    attempts=0
    while [ "$attempts" -lt 150 ]; do
        if [ -S "$socket" ] && [ "$(stat -c %U "$socket" 2>/dev/null || true)" = "$expected" ]; then
            return
        fi
        attempts=$((attempts + 1))
        sleep 0.1
    done
    printf '%s\n' "login socket did not become owned by $expected" >&2
    exit 1
}

wait_for_session_record() {
    attempts=0
    while [ "$attempts" -lt 150 ]; do
        if sudo test -f /run/outpost/active-session-v1; then
            return
        fi
        attempts=$((attempts + 1))
        sleep 0.1
    done
    printf '%s\n' 'authenticated session record did not appear' >&2
    exit 1
}

authenticate() {
    sudo python3 - "$socket" <<'PY'
import socket
import sys

username = b"outpost"
password = b"outpost"
session = b"outpost"
frame = f"v1 authenticate {len(username)} {len(password)} {len(session)}\n".encode()
client = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
client.connect(sys.argv[1])
client.sendall(frame + username + password + session)
# PAM can send messages first, for example about a password that expires soon.
stream = client.makefile("rb")
response = stream.readline()
while response.startswith((b"v1 info ", b"v1 error ")):
    stream.read(int(response.split()[2]))
    response = stream.readline()
assert response == b"v1 accepted\n", response
PY
}

set_background() {
    expected=$1
    python3 - "$socket" "$background" "$expected" <<'PY'
import socket
import sys

with open(sys.argv[2], "rb") as source:
    png = source.read()
frame = f"v1 set-login-background {len(png)}\n".encode()
client = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
client.connect(sys.argv[1])
client.sendall(frame + png)
response = client.recv(64).decode()
assert response == f"v1 {sys.argv[3]}\n", response
PY
}

restore_unlocked() {
    sudo sed -i 's/^BackgroundLocked=.*/BackgroundLocked=false/' "$config"
    sudo systemctl restart outpost-login-manager.service >/dev/null 2>&1 || true
}
trap restore_unlocked EXIT HUP INT TERM

wait_for_owner outpost-greeter
authenticate
wait_for_owner outpost
set_background accepted
sudo test -f "$managed"
sudo test "$(stat -c %U:%G:%a "$managed")" = root:root:644
sudo test "$(stat -c %C "$managed")" = system_u:object_r:xdm_var_lib_t:s0

sudo sed -i 's/^BackgroundLocked=.*/BackgroundLocked=true/' "$config"
sudo systemctl restart outpost-login-manager.service
wait_for_owner outpost-greeter
authenticate
wait_for_owner outpost
set_background denied

sudo sed -i 's/^BackgroundLocked=.*/BackgroundLocked=false/' "$config"
sudo systemctl restart outpost-login-manager.service
wait_for_owner outpost-greeter
authenticate
wait_for_owner outpost
wait_for_session_record
session_pid=$(sudo sed -n 's/^pid=//p' /run/outpost/active-session-v1)
sudo tr '\000' '\n' < "/proc/$session_pid/environ" |
    grep -Fx "OUTPOST_LOGIN_BACKGROUND=$managed"
sudo journalctl -u outpost-login-manager.service --no-pager |
    grep -F 'olm event=login-background-updated uid='
sudo journalctl -u outpost-login-manager.service --no-pager |
    grep -F 'olm event=login-background-rejected reason=administrator-lock'

trap - EXIT HUP INT TERM
restore_unlocked
printf '%s\n' 'appearance background policy checks passed'
