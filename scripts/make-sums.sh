#!/bin/sh
# Regenerates DIR/SHA256SUMS over every regular file in DIR (except
# SHA256SUMS itself), in the format the Android updater and the pub
# installers read:  <64 lowercase hex>  <filename>
#
#   scripts/make-sums.sh DIR
set -eu
DIR="${1:?usage: make-sums.sh DIR}"
cd "$DIR"

if command -v sha256sum >/dev/null 2>&1; then
  sum() { sha256sum "$1" | cut -d' ' -f1; }
elif command -v shasum >/dev/null 2>&1; then
  sum() { shasum -a 256 "$1" | cut -d' ' -f1; }
else
  sum() { openssl dgst -sha256 -r "$1" | cut -d' ' -f1; }
fi

TMP="SHA256SUMS.tmp.$$"
: > "$TMP"
# Sorted by name so the file is stable; dotfiles are skipped.
# shellcheck disable=SC2012
ls -1 | LC_ALL=C sort | while IFS= read -r f; do
  [ -f "$f" ] || continue
  case "$f" in SHA256SUMS|SHA256SUMS.tmp.*|.*) continue ;; esac
  printf '%s  %s\n' "$(sum "$f")" "$f" >> "$TMP"
done
mv "$TMP" SHA256SUMS
cat SHA256SUMS
