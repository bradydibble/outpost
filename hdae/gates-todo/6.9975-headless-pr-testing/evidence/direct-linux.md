# Direct Linux validation

The driver runs within Linux with real OLM/PAM/logind and normal Workspace
launchers. Outpost's memory output uses the existing scene, Pixman rendering and
input handlers. The macOS VM supplies Linux only; no QMP or SSH is used inside
the test driver. Hosted Actions uses the same entry point directly.

## Passing evidence

- Real login rejection, login, Editor input/close and logout were demonstrated.
- The five focused volume/lifecycle/recovery cases passed in 345.95 seconds;
  [machine-readable results](direct-linux/focused-result.json).
- Logind observations show the authenticated user, `Type=wayland`, `Class=user`,
  and empty Seat/TTY. No fabricated active-session record.
- Complete release build and `install-local-session.sh` passed on owned Rocky
  VM2226. `/`, `/usr`, `/etc` remain 0755; launcher is 4755. SELinux stays Enforcing.
- Default-off OLM guard, feature guard and headless socket ownership/restart tests
  pass on Linux; compositor feature Clippy passes.
- Native runtime-path test passes with `XDG_RUNTIME_DIR=/run/user/424242`.
- Harness checks pass locally and in Actions, including preservation of existing
  directory permissions and rejection of reused PIDs or unrelated SSH sessions.

## Failures retained and corrected

The first combined local run passed 14 cases, then sent a Workspace shortcut
before the creation dialog closed. It now waits for creation completion and modal
dismissal. A failed run also left a logind scope abandoned: cleanup now verifies
OLM PID/start time and session user/service/type, then kills only that test scope.

Hosted run 52566004020 exposed a unit-test UID-1000 assumption and staging-root
permissions being copied onto `/`. Runtime paths now use the configured runtime
directory; installation copies files while preserving existing directory metadata.

Run 52570263428 successfully built and installed the runtime but failed before
scenario execution. Its journal shows the greeter user manager accessing
`/run/user/1001` and `/home/runner/.config`, and the compositor waiting on gsettings.
This matches [runner-images#14649](https://github.com/actions/runner-images/issues/14649).
Disposable Ubuntu setup removes global per-user environment entries, preserves
shared entries, and privately backs up the original. PAM/logind assign session
paths normally. No authentication or isolation controls were disabled.

The complete direct-Linux run passed all 18 cases in 1019.81 seconds against the
fully staged/installed runtime: [full report](direct-linux/full-result.json).
Cleanup also passed. This run used Rocky SELinux Enforcing on the owned VM.

Hosted run 52572243220 fixed the private-directory startup failure, but newer GTK
waited for desktop portals in the pre-authentication greeter and no GUI appeared.
The disposable Debian-family greeter PAM fixture now sets `GDK_DEBUG=no-portals`;
this applies only before authentication, with normal application portals unchanged.
This fixture difference explicitly does not qualify production Ubuntu greeters.

## Remaining qualification

The next hosted run remains pending at this checkpoint. A passing local run cannot establish hosted success. Ubuntu does not
qualify Rocky SELinux or hardware DRM/input. The gate remains partial/open for
its documented scale, repeatability and human acceptance boundaries.

An explicit driver interruption after real login returned nonzero, removed the
recorded compositor, and preserved the developer SSH connection. The verified
scope kill can remove the logind session before `terminate-session` arrives;
that redundant removal is now best-effort after the mandatory successful kill.
[Interruption evidence](direct-linux/abort-proof.json).

Hosted run 52574412830 passed the real login/application case. The document
roundtrip saved and reopened its file, but the returned Editor was unfocused and
the first close click only focused it. The scenario now waits for chooser
dismissal, focuses through pointer input, asserts focused Editor, then tests the
Close button. Focused local verification passed in 55.72s. The hosted native job
and final full hosted GUI rerun remain unverified at this checkpoint.
