#!/usr/bin/env bash
# Build and smoke-test the Linux executables. They are linked statically with musl, so they
# need no C library and run on any distribution of the same architecture.
#
#   bash packaging/linux/build-standalone.sh [archive]
#
# Needs Rust, `rustup target add <architecture>-unknown-linux-musl` and musl-gcc (the Debian
# and Ubuntu package musl-tools).
set -euo pipefail

target="$(uname -m)-unknown-linux-musl"
archive="${1:-agentic-discipline-Linux-X64.tar.gz}"

export CC="${CC:-musl-gcc}"
cargo build --release --locked --target "$target" --manifest-path crates/cli/Cargo.toml
built="${CARGO_TARGET_DIR:-crates/cli/target}/$target/release"

smoke="$(mktemp -d)"
trap 'rm -rf "$smoke"' EXIT
mkdir "$smoke/dist" "$smoke/control"
for command in agentic-discipline agentic; do
  cp "$built/$command" "$smoke/dist/$command"
  # A dynamic executable names its loader; a static one has none to miss.
  if readelf --program-headers "$smoke/dist/$command" | grep -q INTERP; then
    echo "$command is not linked statically" >&2
    exit 1
  fi
  "$smoke/dist/$command" --version
done
"$smoke/dist/agentic-discipline" init --target "$smoke/project"
echo "value = 1" > "$smoke/control/app.py"
"$smoke/dist/agentic" adopt "$smoke/control" --json
"$smoke/dist/agentic" --root "$smoke/control" knowledge query app.py --json

tar -czf "$archive" -C "$smoke/dist" agentic-discipline agentic
echo "Wrote $archive"
