# Building Outpost RPMs

Run from a clean committed checkout:

```
make rpm       # native Linux build (Rocky Linux 10)
make srpm      # prepare a vendored source RPM only; no desktop compilation
make qemu-rpm  # isolated Rocky Linux 10 AArch64 guest, including on Apple Silicon
make qemu-rpm-test # rebuild, then install in a separate clean Rocky VM
```

`rpm` and `qemu-rpm` create `outpost-*.src.rpm` and `outpost-*.ARCH.rpm` in the project
root. The single binary package includes the desktop, OLM, isolation helpers,
wallpapers and bundled apps. RPMs and build directories are ignored by Git.
Do not force-add them. Sources come from the committed Git tree; untracked or
uncommitted work is not silently packaged. The release includes the commit ID.

Native prerequisites:

```
sudo dnf install rpm-build dnf-plugins-core
sudo dnf builddep packaging/outpost.spec
make rpm
```

Enable Rocky CRB and EPEL as needed for the existing desktop dependencies.
`libinput-devel` is in CRB; a missing package from `dnf builddep` can mean the
repository is unavailable, rather than a missing `BuildRequires` declaration.
Cargo and Rust must be at least 1.92 to support the locked GTK dependencies.
The RPM guest uses Rocky’s packaged Rust tools. Successful builds inspect source
contents, payload inventory, architecture and the privileged helper mode before
copying RPMs into the project root.
Source preparation downloads and vendors
all locked Cargo dependencies. The SRPM includes those sources and can be rebuilt
without Cargo network access using `rpmbuild --rebuild outpost-*.src.rpm` after
installing its build dependencies. Native builds do not run sudo themselves.

## Clean mock rebuild

Prepare the SRPM on Linux with packaged `cargo`, `rust`, `rpm-build`, `git`,
`tar`, `gzip`, and `cpio` available, then run:

```
make srpm
sudo mock -r rocky+epel-10-aarch64 --rebuild /absolute/path/to/outpost-VERSION-RELEASE.src.rpm
```

Use `rocky+epel-10-x86_64` on an x86_64 builder. The stock Rocky+EPEL 10 mock
configuration enables BaseOS, AppStream, CRB and EPEL. CRB supplies
`libinput-devel`; EPEL supplies `libseat-devel`. Mock resolves the spec's `BuildRequires`
inside its clean buildroot; no desktop development packages, Rustup installation,
or Cargo cache from the host are inputs. Keep build networking disabled (mock's
default). Cargo uses a fresh local home, the bundled vendor tree, and `--frozen`.
Network access is needed for source vendoring and mock's repository setup,
not during compilation. The generated spec retains its commit-based Release
without additional command-line macro definitions.

Keep mock's `build.log`, `root.log`, `installed_pkgs.log`, binary RPM and SRPM
as build evidence. Verify the two artifacts with
`sh tools/rpm/verify.sh /path/to/source.src.rpm /path/to/binary.aarch64.rpm`.
Runtime dependencies are declared separately in `Requires`; building an RPM
does not prove installation on a repository set lacking those packages.

`make qemu-rpm` uses the existing verified Rocky image/prepared-base cache and
an ephemeral headless overlay. It installs RPM build prerequisites only in the
guest, invokes the same `make rpm`, retrieves both RPMs, and discards the overlay.
It does not install Outpost or start a desktop. Host prerequisites and overrides
are described in `tools/qemu/README.md`. A running review VM is not reused;
choose another `OUTPOST_QEMU_SSH_PORT` if needed. The build log remains at
`.cache/outpost-rpm/qemu-build.log`. Native staging remains under
`.cache/outpost-rpm/build.*`; remove those directories manually when no build
is running. Nothing under the live system root is touched during staging.

The package installs executables into `/usr/bin` and `/usr/sbin`; systemd,
session launchers and SELinux contexts use those same paths. An RPM upgrade
removes the old package-owned `/usr/local` executables. Log out and reboot after
upgrading; active sessions are not restarted by the package transaction.
The systemd unit is installed
under `/usr/lib/systemd/system`. Administrator configuration is marked
`%config(noreplace)`. Installation creates the greeter account and applies the
existing SELinux policy, refreshes desktop associations and, on a fresh system or a GDM
installation, selects Outpost Login Manager and graphical boot. A different
selected display manager (for example, COSMIC) is preserved. To intentionally
switch on such a system, record the existing display-manager symlink first,
then run `sudo systemctl enable --force outpost-login-manager.service`.
Restore the earlier unit with `systemctl enable --force` before removal.
The volume feedback sound uses pw-play or the paplay compatibility client.
It does not stop an active GDM session or restart a running Outpost session;
the new selection takes effect at the next boot. Uninstallation does not
automatically re-enable GDM. RPMs are unsigned local development
artifacts, not a release or repository publication.

Outpost's original code, documentation and assets are licensed under the
Apache License, Version 2.0. Third-party assets retain their existing terms.
The spec records the Apache-2.0 and CC-BY-4.0 content installed in the binary
RPM together with the MIT, ISC, Zlib, Unicode-3.0 and Apache-2.0 with LLVM
exception terms present in statically linked Rust dependencies. The source
archive retains every vendored dependency license, and the binary RPM installs
those license and notice files under `/usr/share/licenses/outpost/vendor/`.

Run `make rpm-check` for staging, source inventory, mode and ignore-rule checks.

`make qemu-rpm-test` accepts uncommitted edits, always rebuilds the source and
binary RPMs, and installs in a separate raw-cloud-image VM. It does not reuse the
build VM or the prepared desktop base for installation. See
[QEMU laboratory](../tools/qemu/README.md#clean-rpm-installation) for review and
headless startup verification.

## Unsigned development repository POC

`.github/workflows/rpm-repository.yml` builds every push to `main`, and supports
manual dispatch. Native GitHub x86_64 and ARM64 runners execute the existing
RPM build inside Rocky Linux 10.3 containers; QEMU is not involved in CI.
The workflow first validates repository generation with small RPM fixtures,
including real DNF HTTP installation and upgrades in disposable installroots.
These fixtures test distribution, not the desktop runtime.

Build releases use `0.BUILD_NUMBER.gitCOMMIT`, with the workflow run number and
12-character Git commit ID. Successive workflow runs sort after earlier builds;
rerunning the same workflow run retains the same release. Keep this workflow
identity stable so its run counter is not reset. A replacement workflow must
continue with build numbers higher than those already published.
Both architectures must have the same version before metadata is generated.
No packages are signed in this POC; the repository explicitly uses `gpgcheck=0`
and `repo_gpgcheck=0`, while retaining HTTPS certificate verification.

The `outpost-dnf-repository` Actions artifact contains:

```
outpost.repo
VERSION
COMMIT
rocky/10/aarch64/Packages/*.rpm
rocky/10/aarch64/repodata/*
rocky/10/x86_64/Packages/*.rpm
rocky/10/x86_64/repodata/*
```

The repository is assembled in full before publishing through GitHub Pages
Actions artifacts, not a Git branch. Repository files live under `/repo/`,
leaving the site root available for a future landing page. Enable Pages with **GitHub Actions** as the
source. The URL is `https://OWNER.github.io/REPOSITORY/repo/outpost.repo`; this POC
assumes the default Pages domain (no custom domain). Deployment requires the
`github-pages` environment to allow the publishing branch. Only `main` may
publish; manually dispatched builds on other branches cannot
replace the live repository. The workflow must be merged into `main` to enable
automatic builds there.

The site is capped at 900 MB before upload, leaving headroom below Pages' 1 GB
limit. Publishing is serialized, does not cancel an in-progress build, and skips
superseded commits. PRs only run the repository test and cannot publish.
Both architecture builds must succeed before the existing site is replaced.
Only the latest repository is served. Earlier builds remain downloadable as
Actions artifacts for seven days, not as a persistent DNF history. Clients with
cached old metadata should use `dnf --refresh` after a deployment. Use object
storage with retained packages if continuous access to older builds is needed.

Once hosted, download `outpost.repo` into `/etc/yum.repos.d/` and run
`sudo dnf install outpost` or `sudo dnf upgrade --refresh outpost`.
Rocky 10 clients also need CRB and EPEL enabled for Outpost's dependencies.
The normal RPM installation side effects described above still apply.

To validate repository tooling on a disposable Rocky machine:

```
sudo dnf install rpm-build createrepo_c python3
sudo python3 tests/test-rpm-repository.py
```

To assemble a repository from matching binaries manually:

```
python3 tools/rpm/repository.py ./packages ./repository https://YOUR-HOST/outpost
```

The output directory must not already exist. Source RPMs are retained in the
per-architecture build artifacts rather than in the binary DNF repository.
