#!/bin/bash
# The Mac disk image: the app next to an Applications shortcut, drag to install.
#
#   scripts/mac-dmg.sh build path/to/TCGgym.app out.dmg
#     Builds the image with dmgbuild (pinned in apps/desktop/dmg/requirements.txt), which writes
#     the Finder layout without Finder, then checks it. Needs Python 3.10 or later (set PYTHON).
#     Signing, notarizing and stapling the image are the caller's job.
#
#   scripts/mac-dmg.sh install image.dmg folder
#     Mounts the image read-only and out of sight, checks the layout, copies the app into
#     folder (a stand-in for Applications) and prints the copied app's path.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
here="$root/apps/desktop/dmg"
volume=TCGgym

fail() {
  if [[ -n ${GITHUB_ACTIONS:-} ]]; then echo "::error::$*" >&2; else echo "error: $*" >&2; fi
  exit 1
}

# hdiutil on build machines sometimes answers "Resource busy" for a moment.
retry() {
  local n
  for n in 1 2 3 4; do
    "$@" && return 0
    echo "Failed (attempt $n), retrying in $((n * 5)) s: $1" >&2
    sleep $((n * 5))
  done
  "$@"
}

detach() {
  local mount=$1 n
  for n in 1 2 3 4 5; do
    hdiutil detach "$mount" -quiet && return 0
    sleep 2
  done
  hdiutil detach "$mount" -force -quiet || echo "Could not detach $mount" >&2
}

build() {
  local app=${1%/} out=$2 python=${PYTHON:-python3} tools
  [[ -d "$app/Contents/MacOS" ]] || fail "Not an app bundle: $app"
  [[ ! -e "$out" ]] || fail "$out already exists"
  "$python" -c 'import sys; sys.exit(sys.version_info < (3, 10))' ||
    fail "dmgbuild needs Python 3.10 or later; set PYTHON"
  tools=$(mktemp -d "${TMPDIR:-/tmp}/tcggym-dmgbuild.XXXXXX")
  # shellcheck disable=SC2064
  trap "rm -rf '$tools'" EXIT
  "$python" -m venv "$tools/venv"
  retry "$tools/venv/bin/pip" install --quiet --disable-pip-version-check --only-binary :all: \
    --require-hashes -r "$here/requirements.txt"
  attempt() {
    rm -f "$out"
    "$tools/venv/bin/dmgbuild" -s "$here/settings.py" -D app="$app" -D here="$here" \
      --detach-retries 10 "$volume" "$out"
  }
  retry attempt
  hdiutil verify -quiet "$out" || fail "hdiutil cannot verify $out"
  "$BASH" "$0" install "$out" "$tools/check" >/dev/null
  echo "Built $out"
}

install() {
  local dmg=$1 dest=$2 mount app
  [[ -f "$dmg" ]] || fail "No disk image at $dmg"
  mount=$(mktemp -d "${TMPDIR:-/tmp}/tcggym-volume.XXXXXX")
  retry hdiutil attach -nobrowse -readonly -noautoopen -mountpoint "$mount" "$dmg" >/dev/null ||
    fail "hdiutil could not mount $dmg"
  # shellcheck disable=SC2064
  trap "detach '$mount'; rmdir '$mount' 2>/dev/null || true" EXIT
  python3 "$root/scripts/check_dmg_layout.py" "$mount" >&2
  app=$(cd "$mount" && ls -d -- *.app)
  mkdir -p "$dest"
  [[ ! -e "$dest/$app" ]] || fail "$dest/$app already exists"
  ditto "$mount/$app" "$dest/$app"
  echo "$dest/$app"
}

case ${1:-} in
  build) [[ $# == 3 ]] || fail "Usage: $0 build app out.dmg"; build "$2" "$3" ;;
  install) [[ $# == 3 ]] || fail "Usage: $0 install image.dmg folder"; install "$2" "$3" ;;
  *) fail "Usage: $0 build app out.dmg | install image.dmg folder" ;;
esac
