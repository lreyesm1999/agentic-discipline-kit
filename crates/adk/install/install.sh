#!/bin/sh
set -eu

package_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
bin_dir="$HOME/.local/bin"
operation=install
while [ "$#" -gt 0 ]; do
    case "$1" in
        --uninstall) operation=uninstall; shift ;;
        --bin-dir)
            if [ "$#" -lt 2 ]; then
                echo '--bin-dir requires a directory' >&2
                exit 2
            fi
            bin_dir=$2
            shift 2 ;;
        *)
            echo 'Usage: sh install.sh [--bin-dir DIR] [--uninstall]' >&2
            exit 2 ;;
    esac
done

binary="$package_dir/adk"
expected=$(cat "$package_dir/adk.sha256")
if command -v sha256sum >/dev/null 2>&1; then
    calculated=$(sha256sum "$binary")
else
    calculated=$(shasum -a 256 "$binary")
fi
actual=${calculated%% *}
if [ "${#expected}" -ne 64 ] || [ "$actual" != "$expected" ]; then
    echo 'The packaged ADK executable did not match its SHA-256 checksum.' >&2
    exit 1
fi

"$binary" "$operation" --bin-dir "$bin_dir"
if [ "$operation" = install ]; then
    printf 'Open the demo: "%s/adk" ui --demo\n' "$bin_dir"
fi
