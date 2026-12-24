#!/bin/bash
# Full pre-commit gate; stops at the first failure.
# hold-core, hold-engine, hold-archive and hold-mcp are tested in WSL; the Windows crates and the app through tools/win/hold-build.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

cargo fmt --all -- --check
cargo clippy -p hold-core -p hold-engine -p hold-archive -p hold-mcp --all-targets -- -D warnings
cargo test -p hold-core -p hold-engine -p hold-archive -p hold-mcp
tools/win/hold-build cargo clippy --workspace --all-targets -- -D warnings
tools/win/hold-build cargo test --workspace
pnpm -r exec tsc --noEmit
pnpm exec eslint .
pnpm format:check
pnpm -r test
node --test "tools/version/*.test.mjs" "tools/release/*.test.mjs"
pnpm release-version --check
node tools/licences/notices.mjs --check
