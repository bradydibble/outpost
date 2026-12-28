#!/bin/sh
set -eu

project_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd -P)
cd "$project_root"

fail() {
    printf 'qemu harness check failed: %s\n' "$1" >&2
    exit 1
}

for script in tools/qemu/qemu-test.sh tools/qemu/provision-base.sh \
    tools/qemu/run-gate2.sh tools/qemu/run-gate4.sh tools/qemu/install-test-rpm.sh \
    tools/qemu/run-gate4-verify.sh tests/workspace-network-probe.sh \
    tests/workspace-share-probe.sh; do
    test -x "$script" || fail "$script is not executable"
    sh -n "$script" || fail "$script has invalid shell syntax"
done

# Exercise preference seeding without SSH or writing a guest's config.
prepare_function=$(sed -n '/^prepare_verification_workspaces() {/,/^}/p' tools/qemu/qemu-test.sh)
for host in Darwin Linux; do
    seeded=$(
        uname() { printf '%s\n' "$host"; }
        ssh_desktop_guest() { printf '%s\n' "$1"; }
        eval "$prepare_function"
        prepare_verification_workspaces
    )
    case "$host" in Darwin) expected=disabled ;; Linux) expected=enabled ;; esac
    printf '%s\n' "$seeded" | grep -Fq "natural-scroll=$expected" ||
        fail "$host guest has incorrect natural scrolling default"
done

grep -Eq '^qemu-test:' Makefile || fail 'Makefile lacks qemu-test target'
grep -Fq './tools/qemu/qemu-test.sh test' Makefile ||
    fail 'qemu-test does not call the VM harness'
grep -Eq '^qemu-redeploy:' Makefile || fail 'Makefile lacks qemu-redeploy target'
grep -Fq './tools/qemu/qemu-test.sh redeploy' Makefile ||
    fail 'qemu-redeploy does not call the running VM deployment path'
grep -Eq '^qemu-verify:' Makefile || fail 'Makefile lacks qemu-verify target'
grep -Fq './tools/qemu/qemu-test.sh verify' Makefile ||
    fail 'qemu-verify does not call the verification harness'
grep -Fq 'display=none' tools/qemu/qemu-test.sh ||
    fail 'automated verification does not isolate performance from host display stalls'
grep -Fq 'Darwin) printf '\''%s\n'\'' coreaudio' tools/qemu/qemu-test.sh ||
    fail 'macOS review mode does not select CoreAudio'
grep -Fq 'if [ "$mode" = verify ]' tools/qemu/qemu-test.sh &&
    grep -Fq "printf '%s\\n' none" tools/qemu/qemu-test.sh ||
    fail 'automated verification does not select the silent audio backend'
grep -Fq -- '-device virtio-sound-pci,audiodev=audio0' tools/qemu/qemu-test.sh ||
    fail 'QEMU does not expose virtio-sound to Rocky Linux'
grep -Fq 'verify_guest_audio' tools/qemu/qemu-test.sh ||
    fail 'QEMU review does not verify the Rocky audio path'
grep -Fq 'grep -qi virtio /proc/asound/cards' tools/qemu/qemu-test.sh ||
    fail 'guest audio verification does not require the virtio ALSA device'
grep -Fq 'wpctl get-volume @DEFAULT_AUDIO_SINK@' tools/qemu/qemu-test.sh ||
    fail 'guest audio verification does not require a PipeWire default sink'
grep -Fq 'aplay -L | grep -qx default' tools/qemu/qemu-test.sh ||
    fail 'guest audio verification does not require a default ALSA path'
grep -Fq 'timeout 2 speaker-test -D default -t sine -f 523 -c 2' \
    tools/qemu/qemu-test.sh ||
    fail 'audible review does not exercise bounded stereo playback'
grep -Fq 'qemu_mode=verify' tools/qemu/qemu-test.sh ||
    fail 'automated verification does not select the headless QEMU path'
grep -Fq 'qemu-img create -q -f qcow2 -F qcow2 -b "$prepared_image"' \
    tools/qemu/qemu-test.sh || fail 'test disk is not a prepared-base overlay'
grep -Fq 'rsync -a --delete' tools/qemu/qemu-test.sh ||
    fail 'current checkout is not copied into the guest'
grep -Fq 'git rev-parse --show-toplevel' tools/qemu/qemu-test.sh &&
    grep -Fq 'git init -q' tools/qemu/qemu-test.sh ||
    fail 'linked worktree copies do not receive usable guest Git metadata'
grep -Fq 'redeploy_running_vm' tools/qemu/qemu-test.sh ||
    fail 'QEMU harness lacks the running VM deployment path'
grep -Fq 'restart outpost-login-manager.service' tools/qemu/qemu-test.sh ||
    fail 'running VM deployment does not restart OLM'
if grep -Fq -- '--exclude .git' tools/qemu/qemu-test.sh; then
    fail 'guest copy excludes Git metadata required by the foundation check'
fi
if grep -Fq './tests/check-' tools/qemu/run-gate4.sh; then
    fail 'qemu-test production build still replays regression suites'
fi
grep -Fq './tests/check-architecture.sh' tools/qemu/run-gate4-verify.sh ||
    fail 'qemu-verify does not run the accepted architecture checks'
grep -Fq './tests/check-runtime.sh' tools/qemu/run-gate4-verify.sh ||
    fail 'qemu-verify does not run the current runtime checks'
grep -Fq 'sudo dnf -y install "$package"' tools/qemu/install-test-rpm.sh ||
    fail 'guest does not install Outpost through DNF'
grep -Fq 'sudo rpm -V --noconfig outpost' tools/qemu/install-test-rpm.sh ||
    fail 'guest does not verify installed RPM payloads'
grep -Fq "rpm -qf --qf '%{NAME}'" tools/qemu/install-test-rpm.sh ||
    fail 'guest does not require RPM ownership of runtime files'
grep -Fq 'RPM does not match the requested source snapshot' tools/qemu/install-test-rpm.sh ||
    fail 'guest accepts stale RPM sources'
grep -Fq 'OUTPOST_RPM_SOURCE_TAR=/home/outpost/source.tar make rpm' tools/qemu/run-gate4.sh ||
    fail 'guest build does not use the shared RPM build path'
if grep -Eq 'sudo install.*(target/release|outpost-compositor)|cargo build' tools/qemu/run-gate4.sh; then
    fail 'guest still installs an unpackaged build'
fi
grep -Fq 'outpost-login-manager.service' tools/qemu/install-test-rpm.sh ||
    fail 'guest does not install the sole Outpost service'
grep -Fq 'RuntimeDirectoryPreserve=restart' \
    platform/login-manager/outpost-login-manager.service ||
    fail 'OLM runtime evidence is not preserved across crash restarts'
grep -Fq 'CAP_AUDIT_CONTROL' platform/login-manager/outpost-login-manager.service ||
    fail 'OLM cannot establish authenticated PAM login identities'
grep -Fq 'CAP_DAC_READ_SEARCH' platform/login-manager/outpost-login-manager.service ||
    fail 'OLM cannot use the standard confined password-check helper'
grep -Fq 'CAP_MKNOD' platform/login-manager/outpost-login-manager.service ||
    fail 'trusted private portal setup cannot create its temporary FUSE device'
grep -Fq 'CAP_SETPCAP' platform/login-manager/outpost-login-manager.service ||
    fail 'OLM cannot let the Workspace launcher close its capability boundary'
test "$(grep -n 'pam_selinux.so close' platform/login-manager/outpost.service | cut -d: -f1)" -lt \
    "$(grep -n 'pam_loginuid.so' platform/login-manager/outpost.service | cut -d: -f1)" ||
    fail 'PAM SELinux cleanup is not the first session action'
test "$(grep -n 'pam_selinux.so open env_params' platform/login-manager/outpost.service | cut -d: -f1)" -gt \
    "$(grep -n 'pam_systemd.so' platform/login-manager/outpost.service | cut -d: -f1)" ||
    fail 'PAM SELinux transition is not the final session action'
grep -Fq 'sh /usr/share/outpost/selinux/install-contexts.sh' packaging/outpost.spec ||
    fail 'guest deployment does not install SELinux display-manager contexts'
grep -Fq 'xdm_exec_t' platform/login-manager/selinux/outpost-login-manager.fc ||
    fail 'OLM executable is not assigned the standard display-manager type'
grep -Fq 'xdm_var_run_t' platform/login-manager/selinux/outpost-login-manager.fc ||
    fail 'OLM runtime state is not assigned the display-manager runtime type'
grep -Fq 'xdm_var_lib_t' platform/login-manager/selinux/outpost-login-manager.fc ||
    fail 'greeter state is not assigned the display-manager state type'
grep -Fq 'outpost_network_broker_exec_t' \
    platform/login-manager/selinux/outpost-login-manager.fc ||
    fail 'network broker executable is not assigned its dedicated type'
grep -Fq 'type outpost_network_broker_t;' \
    platform/login-manager/selinux/outpost_login_manager.te ||
    fail 'network broker does not have a dedicated SELinux domain'
grep -Fq 'dev_rw_dri(sysadm_t)' \
    platform/login-manager/selinux/outpost_login_manager.te ||
    fail 'MLS graphical administrator sessions cannot use logind DRM descriptors'
grep -Fq 'allow xdm_t sysadm_t:process signull;' \
    platform/login-manager/selinux/outpost_login_manager.te ||
    fail 'MLS login manager cannot observe its administrator session process group'
! grep -Eq '^[[:space:]]*permissive[[:space:]]' \
    platform/login-manager/selinux/outpost_login_manager.te ||
    fail 'shipped Outpost SELinux policy contains a permissive domain'
grep -Fq 'semodule -i' platform/login-manager/selinux/install-contexts.sh ||
    fail 'administrator SELinux install does not load the broker module'
grep -Fq 'if [ -e /run/outpost ]' \
    platform/login-manager/selinux/install-contexts.sh ||
    fail 'SELinux installation requires the transient runtime directory to preexist'
grep -Fq 'session    required     pam_systemd.so' \
    platform/login-manager/outpost.service ||
    fail 'OLM authenticated sessions are not registered with logind'
grep -Fq 'rm -f /etc/systemd/system/outpost-session.service' tools/qemu/install-test-rpm.sh ||
    fail 'guest does not remove the obsolete direct-session service'
grep -Fq '/usr/local/bin/outpost-editor' tools/rpm/verify.sh ||
    fail 'RPM payload verification does not require the editor'
grep -Fq 'update-desktop-database /usr/share/applications' packaging/outpost.spec ||
    fail 'direct session does not refresh MIME application associations'
grep -Fq 'verify_shell_controls' tools/qemu/qemu-test.sh ||
    fail 'Gate 4 does not exercise trusted compositor input'
if grep -Fq "connect('/run/user/1000/outpost-shell-v1.sock')" \
    tools/qemu/qemu-test.sh; then
    fail 'QEMU verification bypasses Workspace ancestry on the shell socket'
fi
grep -Fq 'prepare_verification_workspaces' tools/qemu/qemu-test.sh ||
    fail 'Gate 4 verification does not create its required two-Workspace fixture'
grep -Fq '"workspace-count=2"' tools/qemu/qemu-test.sh ||
    fail 'Gate 4 verification fixture does not activate two Workspaces'
grep -Fq 'verify_final_empty_state' tools/qemu/qemu-test.sh ||
    fail 'Gate 4 does not verify the final empty Workspace lifecycle'
grep -Fq 'pgrep -x outpost-shell | wc -l' tools/qemu/qemu-test.sh ||
    fail 'QEMU readiness does not require a live GTK shell process'
if sed -n '/^wait_for_outpost()/,/^}/p' tools/qemu/qemu-test.sh |
    grep -Eq 'shell_rails=|shell_empty_states=|pending_surfaces=|client_windows='; then
    fail 'QEMU readiness depends on mutable Workspace contents'
fi
grep -Fq 'report_outpost_readiness' tools/qemu/qemu-test.sh ||
    fail 'QEMU readiness failures do not report guest state'
grep -Fq 'QEMU is still running; the harness will stop it' \
    tools/qemu/qemu-test.sh ||
    fail 'QEMU readiness timeout does not explain harness cleanup'
grep -Fq 'rustup component add clippy' tools/qemu/provision-base.sh ||
    fail 'prepared base lacks Clippy required by the Gate checks'
grep -Fq 'rustup component add clippy rustfmt' tools/qemu/provision-base.sh ||
    fail 'prepared base lacks rustfmt required by the Gate checks'
grep -Fq 'qemu-img check -q "$base_build"' tools/qemu/qemu-test.sh ||
    fail 'prepared base is cached without structural validation'
grep -Fq 'libseat-devel' tools/qemu/provision-base.sh ||
    fail 'prepared base lacks the direct-session development dependencies'
grep -Fq 'desktop-file-utils' tools/qemu/provision-base.sh ||
    fail 'prepared base lacks the MIME application cache utility'
grep -Fq 'selinux-policy-devel' tools/qemu/provision-base.sh ||
    fail 'prepared base lacks the SELinux policy build dependency'
grep -Fq 'policycoreutils-python-utils' tools/qemu/provision-base.sh ||
    fail 'prepared base lacks the SELinux policy administration tools'
grep -Fq 'alsa-utils' tools/qemu/provision-base.sh ||
    fail 'prepared base lacks the ALSA diagnostics used by the audio probe'
grep -Fq 'kernel-modules-$(uname -r)' tools/qemu/provision-base.sh ||
    fail 'prepared base lacks the running kernel virtio-sound module package'
grep -Fq 'sound/virtio/virtio_snd.ko.xz' tools/qemu/provision-base.sh ||
    fail 'prepared base does not verify the virtio-sound kernel module'
grep -Fq "printf '%s:%s\\n' outpost outpost | chpasswd" \
    tools/qemu/provision-base.sh ||
    fail 'prepared test VM does not set the documented outpost/outpost login'
grep -Fq 'test_password=outpost' tools/qemu/qemu-test.sh ||
    fail 'OLM authentication probe does not use the documented test login'
for mode in security-targeted security-mls security-stig security-stig-gui; do
    grep -Fq "$mode)" tools/qemu/qemu-test.sh ||
        fail "QEMU harness lacks $mode"
done
grep -Fq 'ssh_key="$cache_dir/outpost-qemu-rsa"' tools/qemu/qemu-test.sh ||
    fail 'security matrix does not select its hardened-policy-compatible SSH key'
grep -Fq 'ssh-keygen -q -t rsa -b 3072' tools/qemu/qemu-test.sh ||
    fail 'security matrix RSA key is not generated deterministically'
grep -Fq 'ssh_user=outpost-qemu-harness' tools/qemu/qemu-test.sh ||
    fail 'STIG matrix does not isolate privileged automation from the desktop account'
grep -Fq 'sudo -u outpost /bin/sh' tools/qemu/qemu-test.sh ||
    fail 'STIG matrix does not isolate desktop-runtime probes from privileged automation'
grep -Fq 'outpost-qemu-harness ALL=(ALL) NOPASSWD: ALL' tools/qemu/qemu-test.sh ||
    fail 'STIG matrix lacks its explicit disposable automation exception'
grep -Fq 'fapolicyd-cli --file add' tools/qemu/qemu-test.sh ||
    fail 'STIG matrix does not trust its unpackaged disposable Outpost build'
grep -Fq 'fapolicyd-cli --update' tools/qemu/qemu-test.sh ||
    fail 'STIG matrix does not publish its disposable Outpost trust data'
grep -Fq 'selinux-policy-mls' tools/qemu/qemu-test.sh ||
    fail 'security matrix does not install the full MLS policy'
grep -Fq 'semodule -N -s mls -i' tools/qemu/qemu-test.sh ||
    fail 'security matrix does not install Outpost policy into the named MLS store'
grep -Fq 'SELINUXTYPE=mls' tools/qemu/qemu-test.sh ||
    fail 'security matrix does not select the full MLS policy'
grep -Fq 'xccdf_org.ssgproject.content_profile_' tools/qemu/qemu-test.sh ||
    fail 'security matrix does not select exact SCAP profile identifiers'
grep -Fq 'ssg-rl10-ds.xml' tools/qemu/qemu-test.sh ||
    fail 'security matrix does not use the Rocky-applicable RHEL 10 profile datastream'
grep -Fq 'post-remediation.arf.xml' tools/qemu/qemu-test.sh ||
    fail 'security matrix does not retain a post-remediation ARF'
grep -Fq 'install -d -o outpost -g outpost -m 0700 /var/tmp/outpost-security' \
    tools/qemu/qemu-test.sh ||
    fail 'SCAP evidence directory is not writable by the bounded SSH harness user'
for probe in verify_stig_pam_controls verify_stig_system_controls verify_stig_audit_lifecycle; do
    grep -Fq "$probe" tools/qemu/qemu-test.sh ||
        fail "security matrix lacks $probe"
done
grep -Fq 'sudo chage -d 0 outpost-expired' tools/qemu/qemu-test.sh ||
    fail 'STIG matrix does not probe password expiry'
grep -Fq 'usermod -p \"\$(openssl passwd -6 outpost)\" outpost' \
    tools/qemu/qemu-test.sh ||
    fail 'STIG matrix does not restore the documented disposable password'
grep -Fq 'chage -E -1 -I -1 -M 60 -m 1 -W 7' tools/qemu/qemu-test.sh ||
    fail 'STIG matrix does not restore the disposable account after remediation'
grep -Fq 'sudo faillock --user outpost' tools/qemu/qemu-test.sh ||
    fail 'STIG matrix does not probe account lockout'
grep -Fq 'attempts=3' tools/qemu/qemu-test.sh ||
    fail 'STIG matrix does not exercise the selected three-attempt threshold'
grep -Fq 'systemd-analyze security outpost-login-manager.service' tools/qemu/qemu-test.sh ||
    fail 'STIG matrix does not retain service-hardening evidence'
grep -Fq 'sudo kill -KILL' tools/qemu/qemu-test.sh ||
    fail 'STIG matrix does not inject an authenticated child failure'
grep -Fq 'security-evidence' tools/qemu/qemu-test.sh ||
    fail 'security matrix does not retain host evidence'
grep -Fq 'for kind in AVC USER_AVC USER_LOGIN USER_START USER_END; do' \
    tools/qemu/qemu-test.sh ||
    fail 'security matrix does not retain SELinux and login audit evidence separately'
for audit_kind in AVC USER_AVC; do
    grep -Fq "ausearch --input-logs -m $audit_kind -ts today" \
        tools/qemu/qemu-test.sh ||
        fail "security matrix does not independently reject $audit_kind denials"
done
grep -Fq 'systemctl set-default multi-user.target' \
    tools/qemu/provision-base.sh ||
    fail 'prepared base would enter the desktop before the Linux build'
grep -Fq 'systemctl set-default graphical.target' packaging/outpost.spec ||
    fail 'installed Outpost does not boot into OLM'
grep -Fq 'systemctl start graphical.target' tools/qemu/qemu-test.sh ||
    fail 'test does not start Outpost after the Linux build'
grep -Fq "ssh_guest 'sudo systemctl set-default graphical.target'" \
    tools/qemu/qemu-test.sh ||
    fail 'STIG matrix does not restore the Outpost graphical boot contract'
grep -Fq 'wait_for_outpost' tools/qemu/qemu-test.sh ||
    fail 'test does not verify the direct Outpost session'
grep -Fq 'verify_live_metrics' tools/qemu/qemu-test.sh ||
    fail 'test does not verify changing Workspace frame and callback metrics'
grep -Fq 'verify_view_switching' tools/qemu/qemu-test.sh ||
    fail 'test does not verify native keyboard view switching'
grep -Fq 'attempts=50' tools/qemu/qemu-test.sh ||
    fail 'view verification does not allow the rate-limited metrics file to update'
grep -Fq "monitor_command 'sendkey ctrl-shift-spc'" tools/qemu/qemu-test.sh ||
    fail 'test does not verify the accepted Overview shortcut'
grep -Fq "monitor_command 'sendkey ctrl-1'" tools/qemu/qemu-test.sh ||
    fail 'test does not verify the accepted Workspace 1 shortcut'
grep -Fq "monitor_command 'sendkey ctrl-2'" tools/qemu/qemu-test.sh ||
    fail 'test does not verify the accepted Workspace 2 shortcut'
grep -Fq 'following shortcut inherit a modifier' tools/qemu/qemu-test.sh ||
    fail 'QEMU shortcuts do not wait for synthetic modifier release'
grep -Fq 'soak_seconds=${OUTPOST_QEMU_SOAK_SECONDS:-300}' \
    tools/qemu/qemu-test.sh || fail 'Gate 4 soak does not default to five minutes'
grep -Fq 'verify_performance_soaks' tools/qemu/qemu-test.sh ||
    fail 'test does not enforce active and idle performance budgets'
grep -Fq 'active_deadline=' tools/qemu/qemu-test.sh ||
    fail 'active performance soak does not drive accepted Workspace navigation'
if grep -Fq 'outpost-workload-pids' tools/qemu/qemu-test.sh; then
    fail 'performance verification still depends on removed demo applications'
fi
grep -Fq 'active_slow_frames * 1000' tools/qemu/qemu-test.sh ||
    fail 'verification does not enforce the 99.9% QEMU frame-time criterion'
grep -Fq 'render_absolute_us_budget=100000' tools/qemu/qemu-test.sh ||
    fail 'verification lacks the QEMU absolute render-time ceiling'
grep -Fq 'write_performance_report active-captured' tools/qemu/qemu-test.sh ||
    fail 'active soak failure evidence is not retained before budget checks'
grep -Fq 'retained failure evidence:' tools/qemu/qemu-test.sh ||
    fail 'QEMU failures do not identify their retained diagnostic report'
grep -Fq 'verify_restart_recovery' tools/qemu/qemu-test.sh ||
    fail 'test does not verify direct-session failure recovery'
grep -Fq "ssh_guest 'sudo poweroff'" tools/qemu/qemu-test.sh ||
    fail 'headless verification does not shut down its guest'
if grep -Fq 'systemctl enable gdm.service' tools/qemu/provision-base.sh; then
    fail 'prepared base still enables GNOME display management'
fi
if grep -Fq "group install 'Server with GUI'" tools/qemu/provision-base.sh; then
    fail 'prepared base still installs the GNOME desktop environment'
fi
grep -Fq '.cache/outpost-qemu/' .gitignore ||
    fail 'generated QEMU data is not ignored'

printf '%s\n' 'Outpost QEMU harness contract passed'

grep -Fq './tools/qemu/qemu-test.sh rpm-test' Makefile || fail 'missing clean RPM test target'
clean_path=$(sed -n '/^run_clean_rpm_test()/,/^}/p' tools/qemu/qemu-test.sh)
printf '%s\n' "$clean_path" | grep -Fq '(run_rpm "$snapshot" "$snapshot_release")' || fail 'clean RPM test does not force a fresh build'
printf '%s\n' "$clean_path" | grep -Fq -- '-b "$cloud_image"' || fail 'RPM install VM does not use the raw cloud image'
if printf '%s\n' "$clean_path" | grep -Eq 'prepare_base|copy_and_install_rpm|builddep'; then
    fail 'RPM install VM inherits development dependencies or builds from source'
fi
