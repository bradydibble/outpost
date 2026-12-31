#!/bin/sh
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd -P)
cd "$root"
work=$(mktemp -d)
trap 'rm -rf "$work"' 0 HUP INT TERM
awk '/^%post$/{copy=1;next} /^%preun$/{copy=0} copy' packaging/outpost.spec > "$work/post"
mkdir "$work/bin"
cat > "$work/bin/systemctl" <<'MOCK'
#!/bin/sh
printf '%s\n' "systemctl $*" >> "$CALLS"
if [ "$1" = cat ]; then test "$GDM_PRESENT" = yes; fi
MOCK
cat > "$work/bin/sh" <<'MOCK'
#!/bin/sh
printf '%s\n' "sh $*" >> "$CALLS"
test "${POLICY_FAIL:-no}" != yes
MOCK
cat > "$work/bin/update-desktop-database" <<'MOCK'
#!/bin/sh
printf '%s\n' "update-desktop-database $*" >> "$CALLS"
MOCK
cat > "$work/bin/readlink" <<'MOCK'
#!/bin/sh
test "$1" = /etc/systemd/system/display-manager.service || exit 1
printf '%s\n' "${SELECTED-}"
MOCK
chmod +x "$work/bin/"*
export SELECTED=/usr/lib/systemd/system/gdm.service
export CALLS="$work/calls" GDM_PRESENT=yes
PATH="$work/bin:$PATH"
export PATH
for transaction in 1 2; do
    : > "$CALLS"
    /bin/sh "$work/post" "$transaction"
    grep -Fxq 'sh /usr/share/outpost/selinux/install-contexts.sh' "$CALLS"
    grep -Fxq 'systemctl disable gdm.service' "$CALLS"
    grep -Fxq 'systemctl enable --force outpost-login-manager.service' "$CALLS"
    grep -Fxq 'systemctl set-default graphical.target' "$CALLS"
    if grep -Eq 'systemctl .*--now|systemctl (stop|restart|start)' "$CALLS"; then
        echo 'package transaction interrupts an active desktop' >&2; exit 1
    fi
done
for SELECTED in /usr/lib/systemd/system/cosmic-greeter.service ../sddm.service /dev/null; do
    : > "$CALLS"
    /bin/sh "$work/post" 2
    if grep -Eq 'systemctl (disable|enable|set-default)' "$CALLS"; then
        echo 'replaced an administrator-selected display manager' >&2; exit 1
    fi
done
SELECTED=
GDM_PRESENT=no
export GDM_PRESENT
: > "$CALLS"
/bin/sh "$work/post" 1
! grep -Fxq 'systemctl disable gdm.service' "$CALLS"
grep -Fxq 'systemctl enable --force outpost-login-manager.service' "$CALLS"
: > "$CALLS"
if POLICY_FAIL=yes /bin/sh "$work/post" 1; then
    echo 'failed SELinux setup did not fail the scriptlet' >&2; exit 1
fi
! grep -q 'systemctl enable' "$CALLS"
grep -Fxq 'ExecStop=/usr/local/sbin/outpost-login-manager --stop-session' platform/login-manager/outpost-login-manager.service
grep -Fxq 'ExecStopPost=/usr/local/sbin/outpost-login-manager --stop-session' platform/login-manager/outpost-login-manager.service
grep -Fxq 'Alias=display-manager.service' platform/login-manager/outpost-login-manager.service
for dependency in /usr/bin/gtk-launch /usr/bin/gio /usr/bin/gsettings \
    /usr/bin/xdg-dbus-proxy /usr/sbin/ip /usr/bin/nmcli /usr/bin/wpctl \
    '(/usr/bin/pw-play or /usr/bin/paplay)' systemd-pam sssd-client gsettings-desktop-schemas pipewire-alsa mesa-libEGL; do
    grep '^Requires:' packaging/outpost.spec | grep -Fq "$dependency"
done
printf '%s\n' 'RPM display-manager scriptlets and runtime dependency checks passed'
