#!/usr/bin/env sh
# Package a release executable of the Observer with its checksum and installer.
#
#   sh crates/adk/install/package.sh BINARY linux-x64 OUTPUT_FOLDER
#
# Writes adk-TARGET.tar.gz and its .sha256. Windows packages are made by package.ps1.
set -eu

[ $# -eq 3 ] || { echo "usage: package.sh BINARY TARGET OUTPUT_FOLDER" >&2; exit 2; }
case "$2" in
  linux-x64 | linux-arm64 | macos-x64 | macos-arm64) ;;
  *) echo "package.sh: unknown target '$2'" >&2; exit 2 ;;
esac
here=$(cd "$(dirname "$0")" && pwd)
repository=$(cd "$here/../../.." && pwd)
mkdir -p "$3"
archive="$(cd "$3" && pwd)/adk-$2.tar.gz"
[ ! -e "$archive" ] || { echo "package.sh: $archive exists already" >&2; exit 1; }

sum() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -c1-64
}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp "$1" "$work/adk"
chmod 755 "$work/adk"
cp "$here/install.sh" "$here/../README.md" "$repository/LICENSE" "$work"
# The executable contains the skills these notices belong to.
cp "$repository/registry/NOTICE" "$work"
sum "$work/adk" >"$work/adk.sha256"
tar -czf "$archive" -C "$work" adk install.sh LICENSE NOTICE README.md adk.sha256
sum "$archive" >"$archive.sha256"
echo "$archive"
