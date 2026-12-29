#!/bin/sh
# Dependencies for the native Linux Actions lane. No VM/display server needed
# for full sessions; Weston is only used by isolated GTK component tests.
set -eu
[ "${OUTPOST_TEST_DISPOSABLE:-}" = yes ] && [ "$(id -u)" = 0 ] || exit 2
export DEBIAN_FRONTEND=noninteractive
root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
python3 "$root/tools/gui/prepare_runner_environment.py"
apt-get update
# Retain downloaded packages alongside the compiler cache. apt still refreshes
# signed repository metadata and resolves the requested versions on every run.
mkdir -p "$root/.cache/apt/partial"
apt-get -o Dir::Cache::archives="$root/.cache/apt" \
 -o APT::Keep-Downloaded-Packages=true install -y --no-install-recommends build-essential pkg-config libgtk-4-dev \
 libdrm-dev libpam0g-dev libinput-dev libseat-dev libxkbcommon-dev libpixman-1-dev \
 libsystemd-dev libwayland-dev libgbm-dev libselinux1-dev libflatpak-dev \
 python3-gi gir1.2-atspi-2.0 at-spi2-core dbus dbus-user-session libpam-systemd \
 ptyxis nautilus network-manager nftables iproute2 flatpak fuse3 xdg-dbus-proxy \
 xdg-desktop-portal xdg-desktop-portal-gtk wireplumber pipewire-pulse \
 gsettings-desktop-schemas sound-theme-freedesktop libgtk-3-bin desktop-file-utils \
 libegl1 libgles2 libgl1-mesa-dri fonts-dejavu-core selinux-utils sudo rsync \
 weston gnupg curl
# apt creates root-only lock/partial entries. The unprivileged Actions cache
# archiver must be able to read this dedicated directory after apt has exited.
# It contains public package downloads only, never credentials or user data.
chmod -R a+rX "$root/.cache/apt"
modprobe fuse
