#!/bin/sh
set -eux

cd /home/outpost/src
: "${OUTPOST_RPM_RELEASE:?harness must identify the source snapshot}"
package=/home/outpost/outpost-test.rpm
if [ ! -f "$package" ]; then
    sudo dnf -y install rpm-build dnf-plugins-core
    sudo dnf -y builddep packaging/outpost.spec
    # Use the same distribution toolchain and native build as make qemu-rpm.
    export PATH=/usr/bin:/bin
    OUTPOST_RPM_SOURCE_TAR=/home/outpost/source.tar make rpm
    built_rpm="$(pwd)/outpost-0.1.0-$OUTPOST_RPM_RELEASE.el10.$(rpm --eval "%{_arch}").rpm"
    test -f "$built_rpm"
    cp "$built_rpm" "$package"
fi
sudo install -d /etc/systemd/journald.conf.d
sudo install -m 0644 platform/login-manager/journald-outpost.conf \
    /etc/systemd/journald.conf.d/outpost.conf
exec sh tools/qemu/install-test-rpm.sh
