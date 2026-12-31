#!/bin/sh
set -eux
: "${OUTPOST_RPM_RELEASE:?harness must identify the source snapshot}"
package=/home/outpost/outpost-test.rpm
test -f "$package"
expected=$(rpm -qp --qf '%{NAME}-%{VERSION}-%{RELEASE}.%{ARCH}' "$package")
test "$(rpm -qp --qf '%{NAME}' "$package")" = outpost
test "$(rpm -qp --qf '%{ARCH}' "$package")" = "$(uname -m)"
case "$(rpm -qp --qf '%{RELEASE}' "$package")" in
    "$OUTPOST_RPM_RELEASE".el10) ;;
    *) echo 'RPM does not match the requested source snapshot' >&2; exit 1 ;;
esac
sudo systemctl stop outpost-login-manager.service 2>/dev/null || true
sudo systemctl disable --now outpost-session.service outpost-network-broker.service 2>/dev/null || true
sudo rm -f /etc/systemd/system/outpost-session.service \
    /etc/systemd/system/outpost-network-broker.service \
    /etc/systemd/system/outpost-login-manager.service
sudo dnf -y install "$package"
# Commit hashes are not monotonically ordered RPM releases; branch redeploys
# must also be able to select an older version explicitly.
if [ "$(rpm -q --qf '%{NAME}-%{VERSION}-%{RELEASE}.%{ARCH}' outpost)" != "$expected" ]; then
    sudo dnf -y downgrade "$package"
fi
test "$(rpm -q --qf '%{NAME}-%{VERSION}-%{RELEASE}.%{ARCH}' outpost)" = "$expected"
sudo rpm -V --noconfig outpost
for file in /usr/bin/outpost-compositor /usr/bin/outpost-shell \
    /usr/bin/outpost-workspace-launcher /usr/sbin/outpost-login-manager \
    /usr/lib/systemd/system/outpost-login-manager.service; do
    test "$(rpm -qf --qf '%{NAME}' "$file")" = outpost
done
test -u /usr/bin/outpost-workspace-launcher

# Disposable VM policy only. Product files, PAM and SELinux policy are supplied
# exclusively by the RPM, including default display-manager selection.
sudo systemctl daemon-reload
systemctl is-enabled --quiet outpost-login-manager.service
test "$(systemctl get-default)" = graphical.target
test "$(readlink -f /etc/systemd/system/display-manager.service)" = /usr/lib/systemd/system/outpost-login-manager.service
if systemctl cat gdm.service >/dev/null 2>&1; then
    test "$(systemctl is-enabled gdm.service || true)" = disabled
fi
printf 'Installed and verified RPM: %s\n' "$expected"
