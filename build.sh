#!/usr/bin/env bash
set -e

cd "$(dirname "$0")"

case "$(uname -m)" in
    x86_64) interpreter=/lib64/ld-linux-x86-64.so.2 ;;
    aarch64) interpreter=/lib/ld-linux-aarch64.so.1 ;;
    *) echo "Unsupported Linux architecture" >&2; exit 1 ;;
esac

cargo clean
cargo build --locked --workspace

for binary in meshtastic-softnode softnode-client; do
    patchelf --set-interpreter "$interpreter" "${CARGO_TARGET_DIR:-target}/debug/$binary"
done
