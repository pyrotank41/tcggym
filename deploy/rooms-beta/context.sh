#!/bin/sh
# Run from the repository root. The main build context, plus the beta rules release unpacked.
set -eu
dest=${1:?new directory for the remote build}
rules=${TCGGYM_BETA_RULES_ARCHIVE:?provide the beta rules release tar (tcggym-onepiece-v<version>-beta.N.tar)}
expected=${TCGGYM_BETA_RULES_SHA256:?provide the SHA-256 published with that release}
sha() { if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1; }
[ "$(sha "$rules")" = "$expected" ] || { echo "The beta rules archive doesn't match TCGGYM_BETA_RULES_SHA256" >&2; exit 1; }
deploy/rooms/context.sh "$dest"
cp deploy/rooms-beta/fly.toml deploy/rooms-beta/Dockerfile "$dest/"
mkdir -p "$dest/rules/beta"
tar -xf "$rules" -C "$dest/rules/beta"
version=$(sed -n 's/.*"pack_version": *"\([^"]*\)".*/\1/p' "$dest/rules/beta/manifest.json")
case "$version" in
  *-beta.*) ;;
  *) echo "The archive holds rules '$version', not a beta release" >&2; exit 1 ;;
esac
# The referee runs as UID 65534.
chmod -R a+rX "$dest/rules"
echo "Beta rules $version added."
