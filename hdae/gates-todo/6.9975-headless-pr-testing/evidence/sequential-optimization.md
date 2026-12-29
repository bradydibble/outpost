# Sequential harness optimization

All 18 cases passed sequentially on the owned Rocky Linux 10.3 ARM64 test
machine, using the direct memory-output adapter, real OLM/PAM/logind sessions,
and SELinux Enforcing. No QEMU or SSH is used by the test driver; the VM supplies
Linux to the macOS development host. Installed runtime hashes were verified.

| Complete suite | Seconds |
| --- | ---: |
| Original direct-Linux baseline | 1019.81 |
| Input and redundant-navigation optimization | 485.60 |
| Scoped observation and synchronous input | 368.45 |

The final result is 6m08s, about 64% shorter than baseline. Five minutes and
hosted end-to-end workflow duration are not established by this local result.
All scenarios, real input, fresh login sessions and failure assertions remain.
The dedicated login/lock scenarios retain incorrect-password rejection coverage.

Changes remove transport sleeps after synchronous key/button acknowledgement,
read runtime state directly through a shared read-only helper, and restrict
locator tree walks to the exact requested frame. Hidden widget branches are
pruned; missing, hidden, disabled and ambiguous controls still fail. Production
transition waits remain. No sharding or extra runners were introduced.

The profile records method names/counts/inclusive time only, never input arguments.
Inclusive timing categories overlap and must not be added. Click handling fell
from 53.68s to 1.43s; key handling from 25.90s to 0.95s; accessibility reads from
136.03s to 89.90s; runtime-state reads from 13.45s to 1.86s.

See [machine-readable results](sequential-profile.json), including every case
and hashes of the actual harness files. The full run used the candidate before
moving the runtime helper import into state-only mode; that final import cleanup
passed a separate real login and capability-denial run in 35.35 seconds. The exported Git
identity in the original VM report predates this candidate; actual harness hashes
are retained instead of presenting that export as the tested source identity.

Hosted run 52620396801 tests c06e50c, before the final scoped-observation changes.
Its cache is cold because adding the apt archive directory changed the Actions
cache version. Its native checks passed but the cache archive failed on root-only apt lock/partial
entries. Make the dedicated public-package cache readable after apt exits; the
next run must seed it successfully before warm-cache performance can be measured. DNS setup uses the runner's actual upstream
resolver when /etc/resolv.conf contains only systemd-resolved loopback; it never
substitutes a hardcoded public DNS server or relaxes network-denial assertions.

## Hosted result

[Run 52623880622](https://github.com/gmkurtzer/outpost/actions/runs/52623880622)
at commit 25819ed passed all jobs. All 18 GUI cases passed in 401.12s; the native
model/GTK lane also passed. Both cache logs confirm `Cache saved with key`, with
no tar permission failure. The remaining old root-switch locator was corrected
using the actual hosted AT-SPI evidence and retested locally in 32.74s.
This run was cold. Five-minute total workflow time is not established.
