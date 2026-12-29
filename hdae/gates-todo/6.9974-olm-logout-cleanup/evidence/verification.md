# OLM cleanup verification

Correction `c42f36f`, based on main snapshot `5055983`, tested in the disposable
Rocky 10.3 AArch64 VM2226 with hidden QEMU display and SELinux Enforcing.
Only OLM replaced the installed baseline RPM binary; the exact candidate hash is
in login-binaries.txt. This is development-candidate verification, not a fresh RPM.

`cargo test --locked --manifest-path crates/outpost-login-manager/Cargo.toml`:
33 library + 5 binary tests passed. Strict all-target Clippy and formatting pass.
New tests cover record replacement, reused process identity, owned orphan group
cleanup and exact broker pidfd termination without signaling a mismatched process.

Real GUI harness result: all three session cases passed in 102.64 seconds.
Wrong-password rejection, valid login, Editor text entry and close, two normal
login/logout cycles, worker SIGKILL, broker/compositor/session cleanup and another
successful GUI login/logout are verified. See session-result.json.

The crash test first caught an orphan broker; a parent-death signal alone was
insufficient. Parent-owned pidfd cleanup replaced it. No PAM, Workspace or SELinux
policy checks were weakened. Harness source is on hdae/headless-pr-testing;
its later 1034c56 commit also includes module selection and failure reporting.

Raw logs and screenshots remain in the harness worktree's .cache/session-cleanup-final.
Review remains pending. No push, merge, publication or gate closure.
