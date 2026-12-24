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

case "$bin_dir" in
    /*) ;;
    *) bin_dir="$PWD/$bin_dir" ;;
esac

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

destination="$bin_dir/adk"
if [ -e "$destination" ] || [ -L "$destination" ]; then
    # Only the exact executable of this package is ever kept or removed.
    if [ -L "$destination" ] || [ ! -f "$destination" ] || ! cmp -s -- "$binary" "$destination"; then
        echo 'The destination belongs to another installation; choose a different directory or use its original package.' >&2
        exit 1
    fi
    if [ "$operation" = uninstall ]; then
        rm -- "$destination"
        printf 'Removed %s\n' "$destination"
    else
        printf 'Already installed at %s\n' "$destination"
    fi
elif [ "$operation" = uninstall ]; then
    printf 'No installation at %s\n' "$destination"
else
    mkdir -p -- "$bin_dir"
    staged=$(mktemp "$bin_dir/.adk-XXXXXX")
    trap 'rm -f -- "$staged"' EXIT
    trap 'exit 1' HUP INT TERM
    cp -- "$binary" "$staged"
    chmod 755 "$staged"
    cmp -s -- "$binary" "$staged"
    # A link never leaves half a file, and fails if something took the name meanwhile.
    ln -- "$staged" "$destination"
    printf 'Installed %s\n' "$destination"
fi
if [ "$operation" = install ]; then
    printf 'Open the demo: "%s/adk" ui --demo\n' "$bin_dir"
fi
