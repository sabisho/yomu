#!/usr/bin/env bash
set -euo pipefail

# Packages a portable Linux release tarball from target/release/yomu.
# Usage: ./packaging/make-tarball.sh [--no-build]

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

DO_BUILD=1
if [ "${1:-}" = "--no-build" ]; then
  DO_BUILD=0
fi

if [ "$DO_BUILD" -eq 1 ]; then
  cargo build --release --bin yomu
fi

BIN_PATH="target/release/yomu"
if [ ! -x "$BIN_PATH" ]; then
  echo "Error: $BIN_PATH not found or not executable" >&2
  exit 1
fi

VERSION="$(awk -F'"' '/^version = / { print $2; exit }' Cargo.toml)"
ARCH="$(uname -m)"
PKG_NAME="yomu-${VERSION}-linux-${ARCH}"
STAGE_DIR="dist/${PKG_NAME}"

rm -rf "$STAGE_DIR"
mkdir -p "$STAGE_DIR/bin" \
         "$STAGE_DIR/share/applications" \
         "$STAGE_DIR/share/pixmaps" \
         "$STAGE_DIR/share/licenses/yomu"

install -m755 "$BIN_PATH" "$STAGE_DIR/bin/yomu"
install -m644 LICENSE "$STAGE_DIR/share/licenses/yomu/LICENSE"
install -m644 README.md "$STAGE_DIR/README.md"
install -m644 packaging/yomu.desktop "$STAGE_DIR/share/applications/yomu.desktop"
install -m644 assets/logo.png "$STAGE_DIR/share/pixmaps/yomu.png"

for sz in 16x16 24x24 32x32 48x48 64x64 128x128 256x256 512x512; do
  if [ -f "assets/icons/${sz}.png" ]; then
    install -Dm644 "assets/icons/${sz}.png" "$STAGE_DIR/share/icons/hicolor/${sz}/apps/yomu.png"
  fi
done

mkdir -p dist
TARBALL="dist/${PKG_NAME}.tar.gz"
tar -C dist -czf "$TARBALL" "$PKG_NAME"
(cd dist && sha256sum "${PKG_NAME}.tar.gz" > "${PKG_NAME}.tar.gz.sha256")
rm -rf "$STAGE_DIR"

echo "Created $TARBALL"
cat "dist/${PKG_NAME}.tar.gz.sha256"
