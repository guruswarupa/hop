#!/usr/bin/env bash
# Cross-compile hop-pub and the hop CLI as static Linux binaries for
# Raspberry Pi (64-bit and 32-bit OS) and x86_64 servers, packaged with the
# installer. Needs: rustup, zig, cargo-zigbuild.
set -euo pipefail
cd "$(dirname "$0")/.."
VERSION="${VERSION:-$(grep -m1 '^version' crates/hop-pub/Cargo.toml | cut -d'"' -f2)}"
OUT="${OUT:-dist}"
mkdir -p "$OUT"
build() {
  local target="$1" name="$2"
  rustup target add "$target" >/dev/null
  cargo zigbuild --release --locked -p hop-pub -p hop-cli --target "$target"
  local dir
  dir="$(mktemp -d)/hop-pub-$VERSION-$name"
  mkdir -p "$dir"
  cp "target/$target/release/hop-pub" "target/$target/release/hop" "$dir/"
  cp deploy/install-pub.sh deploy/hop-pub.service docs/RASPBERRY_PI.md "$dir/"
  tar -C "$(dirname "$dir")" -czf "$OUT/hop-pub-$VERSION-$name.tar.gz" "$(basename "$dir")"
  echo "$OUT/hop-pub-$VERSION-$name.tar.gz"
}
build aarch64-unknown-linux-musl linux-arm64     # Pi 3/4/5 with 64-bit OS
build armv7-unknown-linux-musleabihf linux-armv7 # Pi 2/3/4 with 32-bit OS
build x86_64-unknown-linux-musl linux-x86_64     # ordinary servers
