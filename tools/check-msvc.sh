#!/bin/bash
# Type-checks the whole workspace, the app included, for Windows (x86_64-pc-windows-msvc)
# from WSL, without Rust on the Windows side: `cargo clippy -D warnings` by default,
# `tools/check-msvc.sh check` for `cargo check` only.
#
# What it checks: that every crate compiles for Windows (the `#[cfg(windows)]` code, the
# Win32 calls of hold-win, the Tauri app) and passes clippy there, tests included.
#
# What it does NOT check: nothing is linked and nothing runs. No test is executed, no
# hold.exe is made, and a link error (a missing Win32 library) would not show. Two parts
# are stood in for, only for the check:
#   - the C build scripts of ring and zstd-sys need a Windows C compiler that WSL lacks:
#     they are skipped through their `links` keys (a check links nothing). The ring key
#     carries its version: after a ring update, its build script fails here again until
#     the key below is updated (`links` in ring's Cargo.toml);
#   - the Windows resource compiler (icon, manifest) is a stand-in that writes an empty
#     resource.
# The Windows lines of tools/check.sh (tools/win/hold-build) remain the real proof.
#
# Needs the target: rustup target add x86_64-pc-windows-msvc.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
mode="${1:-clippy}"
case "$mode" in
  check | clippy) ;;
  *) echo "usage: tools/check-msvc.sh [clippy|check]" >&2; exit 2 ;;
esac

stand_in="$(mktemp -d)"
trap 'rm -rf "$stand_in"' EXIT
cat > "$stand_in/windres" <<'EOF'
#!/bin/sh
# Stand-in resource compiler for tools/check-msvc.sh: says it is windres, writes an empty
# resource where it is asked to.
for a in "$@"; do [ "$a" = -V ] && { echo "GNU windres (stand-in for tools/check-msvc.sh)"; exit 0; }; done
out=""
while [ $# -gt 0 ]; do [ "$1" = --output ] && { out="$2"; shift; }; shift; done
[ -n "$out" ] && : > "$out"
exit 0
EOF
chmod +x "$stand_in/windres"

cd "$ROOT"
export RC_x86_64_pc_windows_msvc="$stand_in/windres"
# (its own target folder: the Linux builds are not rebuilt afterwards)
export CARGO_TARGET_DIR="$ROOT/target/msvc-check"
args=(--workspace --all-targets --target x86_64-pc-windows-msvc
  --config 'target.x86_64-pc-windows-msvc.ring_core_0_17_14_.rustc-link-lib=[]'
  --config 'target.x86_64-pc-windows-msvc.zstd.rustc-link-lib=[]')
if [ "$mode" = clippy ]; then
  cargo clippy "${args[@]}" -- -D warnings
else
  cargo check "${args[@]}"
fi
echo "check-msvc.sh: $mode passed for Windows (types and lints only: nothing linked, no test run)"
