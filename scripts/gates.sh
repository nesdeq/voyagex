#!/usr/bin/env bash
# Runs the gates every change must pass, each to its end, and fails where any gate failed.
set -euo pipefail
cd "$(dirname "$0")/.."

device=armv7-unknown-linux-musleabihf
failed=()
gate() {
    echo "=== $*"
    "$@" || failed+=("$*")
}
gate cargo test --workspace
gate cargo clippy --workspace --all-targets -- -D warnings
gate cargo clippy -p voyagex-impshell --target "$device" -- -D warnings
gate cargo fmt --all -- --check
gate cargo build --release -p voyagex-impshell --target "$device"
if (( ${#failed[@]} )); then
    printf 'failed: %s\n' "${failed[@]}" >&2
    exit 1
fi
echo "every gate passed"
