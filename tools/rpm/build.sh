#!/bin/sh
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd -P)
fail() { printf 'outpost-rpm: %s\n' "$*" >&2; exit 1; }
mode=${1:---binary}
case "$mode" in --binary|--srpm) ;; *) fail 'usage: build.sh [--binary|--srpm]' ;; esac
[ "$(uname -s)" = Linux ] || fail 'make rpm requires Linux; use make qemu-rpm on macOS'
for cmd in cargo rustc rpmbuild rpm rpm2cpio cpio tar gzip; do
    command -v "$cmd" >/dev/null || fail "missing $cmd (see packaging/README.md)"
done
version=0.1.0
if [ -z "${OUTPOST_RPM_SOURCE_TAR:-}" ]; then
    cd "$root"
    git diff --quiet && git diff --cached --quiet || fail 'commit tracked changes before building RPM sources'
    release=${OUTPOST_RPM_RELEASE:-"0.1.git$(git rev-parse --short=12 HEAD)"}
else
    release=${OUTPOST_RPM_RELEASE:?source archive requires OUTPOST_RPM_RELEASE}
fi
case "$release" in *[!a-zA-Z0-9._]*|'') fail 'invalid RPM release' ;; esac
mkdir -p "$root/.cache/outpost-rpm"
work=$(mktemp -d "$root/.cache/outpost-rpm/build.XXXXXX")
mkdir -p "$work/SOURCES" "$work/SPECS" "$work/stage"
if [ -n "${OUTPOST_RPM_SOURCE_TAR:-}" ]; then
    tar -xf "$OUTPOST_RPM_SOURCE_TAR" -C "$work/stage"
else
    git archive --format=tar --prefix="outpost-$version/" HEAD > "$work/source.tar"
    tar -xf "$work/source.tar" -C "$work/stage"
fi
cd "$work/stage/outpost-$version"
# Vendor all independently locked products into one source RPM. No dependency
# resolution or network is needed when rebuilding that SRPM.
set --
while IFS= read -r manifest; do
    set -- "$@" --sync "$manifest"
done < tools/rpm/manifests
mkdir -p .cargo
cargo vendor --locked --versioned-dirs --manifest-path crates/outpost-compositor/Cargo.toml "$@" vendor > .cargo/config.toml
# Preserve provenance when mock rebuilds the SRPM without our command-line macros.
sed "s/^Release:.*/Release:        $release%{?dist}/" packaging/outpost.spec > packaging/outpost.spec.tmp
mv packaging/outpost.spec.tmp packaging/outpost.spec
cp packaging/outpost.spec "$work/SPECS/"
tar -C "$work/stage" -czf "$work/SOURCES/outpost-$version.tar.gz" "outpost-$version"
cd "$root"
if [ "$mode" = --srpm ]; then
    rpmbuild -bs --define "_topdir $work" "$work/SPECS/outpost.spec"
    find "$work/SRPMS" -type f -name '*.src.rpm' -exec cp -f {} "$root/" \;
    printf 'outpost-rpm: vendored source RPM copied to %s\n' "$root"
    exit 0
fi
rpmbuild -ba --define "_topdir $work" "$work/SPECS/outpost.spec"
source_rpm=$(find "$work/SRPMS" -type f -name '*.src.rpm')
binary_rpm=$(find "$work/RPMS" -type f -name 'outpost-*.rpm')
test -f "$source_rpm" && test -f "$binary_rpm" || fail 'expected one source and one binary RPM'
sh tools/rpm/verify.sh "$source_rpm" "$binary_rpm"
# Copy only this successful invocation's artifacts, never stale RPMs.
find "$work/RPMS" "$work/SRPMS" -type f -name '*.rpm' -exec cp -f {} "$root/" \;
printf 'outpost-rpm: source and binary RPMs copied to %s\n' "$root"
printf 'outpost-rpm: retained build directory %s\n' "$work"
