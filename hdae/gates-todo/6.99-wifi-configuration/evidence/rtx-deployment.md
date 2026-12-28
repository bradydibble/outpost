# RTX Wi-Fi deployment

Owner requested deployment of `hdae/wifi-configuration`, then supplied the new
SSH address `gmk@10.10.1.201`. Its host key matched the previously trusted laptop
at `192.168.0.151` using strict checking and HostKeyAlias.

- Source: `f1e63db15f679cb3f0c801247adeba5eb50dfb2a`, clean worktree.
- Package: `outpost-0.1.0-0.1.gitf1e63db15f67.el10.aarch64`.
- Vendored SRPM rebuilt in `rocky+epel-10-aarch64` mock with four jobs;
  completed in 7 minutes 7 seconds. RPM checks passed.
- `tools/rpm/verify.sh` passed; DNF installation and `rpm -V --noconfig` passed.
- Settings backed up on host in `outpost-enablement/outpost-settings-before-f1e63db.tar.gz`.
- OLM restarted after notifying owner; active, zero restarts, no warning-level
  startup journal entries. Live OLM/compositor/greeter hashes match installed files.
- SELinux Enforcing. Existing Wi-Fi device `wlP9s9` stays connected.
- Kernel unchanged: `6.18.67-1.11.spark10.el10_clk.aarch64+clk6.18`.
- No reboot or Wi-Fi configuration change. Physical UI and association acceptance
  remain pending; deployment checks do not establish those outcomes.

Artifacts and build logs retained locally in `.cache/outpost-rpm/rtx-f1e63db/`
and remotely in `/home/gmk/outpost-enablement/outpost-mock-epel-f1e63db/`.
Previous main RPM remains in host `outpost-mock-epel-240169d/` for rollback.

SHA-256 (local copies match remote):

- Binary RPM: `802d244bd2b3c8c20a0d30a9d957345dccc4eb23d421d629ffa6d66024f7fd56`
- Source RPM: `43d9ea9bbbe0b20cd3d191aa706e88e23cc69cbe29b825b44c61782629309b8e`

No Git push, merge, PR or gate closure performed.
