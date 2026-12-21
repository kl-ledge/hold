#!/bin/sh
# Refresh vendor/rustyfiles from gelenmedya/rustyfiles at a given commit (default: main).
# The copied files stay unchanged; see vendor/rustyfiles/PROVENANCE.md.
set -eu

REF="${1:-main}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DEST="$ROOT/vendor/rustyfiles"
CRATES="rf-core rf-win rf-shellguard rf-archive rf-convert rf-jxl rf-player rustdecoder rf-elevate rf-glass rf-dialog"
DESIGN="folder-tree preview-pane property-columns recycle-bin rustdecoder"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

git clone --quiet --filter=blob:none https://github.com/gelenmedya/rustyfiles "$TMP/rustyfiles"
git -C "$TMP/rustyfiles" checkout --quiet "$REF"
SHA="$(git -C "$TMP/rustyfiles" rev-parse HEAD)"

# Keep Hold's own notes; replace everything that came from upstream.
cp "$DEST/PROVENANCE.md" "$TMP/PROVENANCE.md"
rm -rf "$DEST"
mkdir -p "$DEST/crates" "$DEST/docs/design"
for c in $CRATES; do cp -R "$TMP/rustyfiles/crates/$c" "$DEST/crates/"; done
for d in $DESIGN; do cp "$TMP/rustyfiles/docs/design/$d.md" "$DEST/docs/design/"; done
cp "$TMP/rustyfiles/LICENSE" "$DEST/LICENSE"
cp "$TMP/rustyfiles/Cargo.toml" "$DEST/Cargo.upstream.toml"
cp "$TMP/rustyfiles/deny.toml" "$DEST/deny.upstream.toml"
sed "s/\`[0-9a-f]\{40\}\`/\`$SHA\`/" "$TMP/PROVENANCE.md" > "$DEST/PROVENANCE.md"

echo "vendor/rustyfiles is now at $SHA."
echo "Update the date and version in PROVENANCE.md and the commit in NOTICE, then review the diff."
