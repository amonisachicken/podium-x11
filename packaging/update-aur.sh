#!/bin/sh
# Refresh the source checksums and regenerate .SRCINFO after bumping pkgver.
#
#   ./update-aur.sh [path-to-aur-checkout]
set -eu

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
cd "$here"

command -v updpkgsums >/dev/null 2>&1 || {
    echo "update-aur.sh: updpkgsums not found (install pacman-contrib)" >&2
    exit 1
}

updpkgsums
makepkg --printsrcinfo > .SRCINFO
printf 'update-aur.sh: PKGBUILD and .SRCINFO are up to date\n'

if [ "$#" -ge 1 ]; then
    target=$1
    [ -d "$target" ] || { echo "update-aur.sh: $target is not a directory" >&2; exit 1; }
    cp PKGBUILD .SRCINFO "$target"/
    printf 'update-aur.sh: copied to %s\n' "$target"
    printf '  cd %s && git add PKGBUILD .SRCINFO && git commit -m "upgpkg: <pkg> <version>-1" && git push\n' "$target"
fi
