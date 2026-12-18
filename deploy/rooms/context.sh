#!/bin/sh
# Run from the repository root. Only send tracked build inputs, the pinned release and the card releases.
set -eu
dest=${1:?new directory for the remote build}
cards=${TCGGYM_CARD_RELEASES_DIR:?provide a folder of card releases: <version>/signed.json and <version>/cards.tar}
mkdir "$dest"
# tauri.conf.json holds the pinned update key the server uses to verify card releases.
git ls-files -z Cargo.toml Cargo.lock crates packs/gin-rummy apps/desktop/src-tauri/Cargo.toml apps/desktop/src-tauri/src/lib.rs apps/desktop/src-tauri/src/main.rs apps/desktop/src-tauri/tauri.conf.json | tar -cf - --null -T - | tar -xf - -C "$dest"
cp deploy/rooms/fly.toml deploy/rooms/Dockerfile "$dest/"
cp "${TCGGYM_ONEPIECE_ARCHIVE:?provide the pinned public archive}" "$dest/game.tar"
# Each card release must match the SHA-256 in its signed feed. The server checks the signature at start.
sha() { if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1; }
mkdir "$dest/card-releases"
found=0
for dir in "$cards"/*/; do
  version=$(basename "$dir")
  feed="$dir/signed.json"
  tar="$dir/cards.tar"
  [ -f "$feed" ] && [ -f "$tar" ] || { echo "Card release $version needs signed.json and cards.tar" >&2; exit 1; }
  # The payload is JSON text inside the envelope, so its quotes are escaped.
  signed_version=$(sed -n 's/.*\\"version\\":\\"\([^\\"]*\)\\".*/\1/p' "$feed")
  signed_sha=$(sed -n 's/.*\\"sha256\\":\\"\([0-9a-f]\{64\}\)\\".*/\1/p' "$feed")
  [ "$signed_version" = "$version" ] || { echo "Card release folder $version names version '$signed_version'" >&2; exit 1; }
  [ "$(sha "$tar")" = "$signed_sha" ] || { echo "Card release $version: cards.tar doesn't match its signed SHA-256" >&2; exit 1; }
  mkdir "$dest/card-releases/$version"
  cp "$feed" "$tar" "$dest/card-releases/$version/"
  found=$((found + 1))
done
[ "$found" -gt 0 ] || { echo "No card releases in $cards" >&2; exit 1; }
# The referee runs as UID 65534: every release must be world-readable.
chmod -R a+rX "$dest/card-releases"
echo "Copied $found card release(s)."
