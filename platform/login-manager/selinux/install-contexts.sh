#!/bin/sh
set -eu

if ! command -v selinuxenabled >/dev/null 2>&1 || ! selinuxenabled; then
    exit 0
fi

command -v semanage >/dev/null 2>&1 || {
    printf '%s\n' 'Outpost SELinux installation requires semanage.' >&2
    exit 1
}
command -v restorecon >/dev/null 2>&1 || {
    printf '%s\n' 'Outpost SELinux installation requires restorecon.' >&2
    exit 1
}
test -f /usr/share/selinux/devel/Makefile || {
    printf '%s\n' 'Outpost SELinux installation requires selinux-policy-devel.' >&2
    exit 1
}

source_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
module_build_dir=$(mktemp -d /tmp/outpost-selinux.XXXXXX) || exit 1
cleanup() {
    test -z "$module_build_dir" || rm -rf "$module_build_dir"
}
trap cleanup 0 HUP INT TERM

# Policy installation is an explicit administrator/package transaction. OLM
# never builds policy or reacts to AVCs at runtime.
install -m 0644 "$source_dir/outpost_login_manager.te" "$module_build_dir/"
install -m 0644 "$source_dir/outpost_login_manager.if" "$module_build_dir/"
make -s -C "$module_build_dir" -f /usr/share/selinux/devel/Makefile \
    outpost_login_manager.pp
semodule -i "$module_build_dir/outpost_login_manager.pp"
install -d -m 0755 /usr/share/outpost/selinux
if [ "$source_dir" != /usr/share/outpost/selinux ]; then
    install -m 0644 "$source_dir/outpost_login_manager.te" \
        "$source_dir/outpost_login_manager.if" /usr/share/outpost/selinux/
fi
install -m 0644 "$module_build_dir/outpost_login_manager.pp" /usr/share/outpost/selinux/

apply_context() {
    type=$1
    expression=$2
    if semanage fcontext -a -t "$type" "$expression" 2>/dev/null; then
        return
    fi
    semanage fcontext -m -t "$type" "$expression"
}

# Reuse the operating system's display-manager policy. Outpost does not install
# allow rules, allocate MLS/MCS labels, or alter administrator user mappings.
# Rocky's SELinux equivalency maps /usr/sbin to /usr/bin even when both
# are real directories. Register the canonical policy path; restorecon below
# applies it to the installed /usr/sbin executable through that equivalency.
apply_context xdm_exec_t /usr/bin/outpost-login-manager
apply_context outpost_network_broker_exec_t /usr/bin/outpost-network-broker
apply_context xdm_var_run_t '/run/outpost(/.*)?'
apply_context xdm_var_lib_t '/var/lib/outpost(/.*)?'
apply_context xdm_var_lib_t '/var/lib/outpost-greeter(/.*)?'

restorecon -RF /usr/sbin/outpost-login-manager \
    /usr/sbin/outpost-network-broker /var/lib/outpost /var/lib/outpost-greeter
if [ -e /run/outpost ]; then
    restorecon -RF /run/outpost
fi
