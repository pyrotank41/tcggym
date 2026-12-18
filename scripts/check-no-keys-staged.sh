#!/bin/sh
# Fails if a signing key, key password or private-pack file is tracked or staged in this repository.
cd "$(dirname "$0")/.." || exit 1
bad=$( { git ls-files; git diff --cached --name-only; } | sort -u | grep -E '(^|/)(updater\.key|updater\.password|.*\.key|.*\.pem|.*\.p12|.*\.p8|.*\.pfx)$|private-packs/|op-st[0-9]|local-coverage/|update-feed/|\.tar\.gz$|\.sig$|\.tcg(cards|art)$|(^|/)(storage-[^/]*|signed|cards|COVERAGE)\.json$' )
if [ -n "$bad" ]; then
  echo "KEY/PRIVATE FILE GUARD FAILED: these must not be in the repository:" >&2
  echo "$bad" >&2
  exit 1
fi
if { git diff --cached -U0 -- . ':!scripts/check-no-keys-staged.sh'; git diff -U0 -- . ':!scripts/check-no-keys-staged.sh'; } | grep -q -e 'untrusted comment: minisign encrypted secret key' -e 'BEGIN PRIVATE KEY'; then
  echo "KEY GUARD FAILED: private key text found in staged or changed files" >&2
  exit 1
fi
echo "key guard: ok (no signing key, password, private pack or feed file is tracked or staged)"
