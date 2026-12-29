#!/bin/sh
# Disposable VM only. Build a tiny real runtime/app and a signed local remote.
set -eu
root=${1:?absolute fixture directory required}
version=${2:-v1}
case "$root" in /*) ;; *) exit 2;; esac
case "$version" in v1|v2) ;; *) exit 2;; esac
script=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
arch=$(uname -m)
mkdir -p "$root/runtime/files" "$root/runtime/usr/lib" "$root/runtime/usr/bin" "$root/app/files/bin" "$root/keys"
chmod 700 "$root/keys"
export GNUPGHOME="$root/keys"
if [ ! -f "$root/public.gpg" ]; then
    gpg --batch --pinentry-mode loopback --passphrase '' --quick-generate-key 'Outpost disposable fixture' rsa2048 sign 0
    gpg --batch --export > "$root/public.gpg"
fi
key=$(gpg --batch --with-colons --list-secret-keys | awk -F: '$1=="fpr" { print $10; exit }')
gcc -O2 -Wl,-rpath,/usr/lib -Wall -Wextra -Werror -DVERSION=\"$version\" "$script/probe.c" -o "$root/app/files/bin/probe"
# Only the test executable's runtime closure, never a host filesystem bind.
ldd "$root/app/files/bin/probe" | awk '/=> \// {print $3} /^\s*\// {print $1}' | while read -r lib; do
    cp -L "$lib" "$root/runtime/usr/lib/"
done
# Flatpak runtime /usr/lib is the canonical loader/library location.
case "$arch" in
    aarch64) loader=/lib/ld-linux-aarch64.so.1 ;;
    x86_64) loader=/lib64/ld-linux-x86-64.so.2 ;;
    *) echo 'Unsupported fixture architecture' >&2; exit 2 ;;
esac
cp -L "$loader" "$root/runtime/usr/lib/"
cat > "$root/runtime/metadata" <<META
[Runtime]
name=org.outpost.Proof.Platform
runtime=org.outpost.Proof.Platform/$arch/1
sdk=org.outpost.Proof.Platform/$arch/1
META
cat > "$root/app/metadata" <<META
[Application]
name=org.outpost.Proof
runtime=org.outpost.Proof.Platform/$arch/1
sdk=org.outpost.Proof.Platform/$arch/1
command=probe
META
flatpak build-export --runtime --gpg-sign="$key" "$root/repo" "$root/runtime" 1
[ -d "$root/app/export" ] || flatpak build-finish "$root/app"
flatpak build-export --gpg-sign="$key" "$root/repo" "$root/app" stable
flatpak build-update-repo --gpg-sign="$key" "$root/repo"
