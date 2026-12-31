#!/usr/bin/env bash
# Build build/BettererDisplay-<version>.dmg (drag-to-Applications installer).
set -euo pipefail
cd "$(dirname "$0")/.."

scripts/bundle.sh
VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
BUILD_DIR=${BD_BUILD_DIR:-build}
DMG="$BUILD_DIR/BettererDisplay-$VERSION.dmg"
STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT

cp -R "$BUILD_DIR/BettererDisplay.app" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
rm -f "$DMG"
hdiutil create -volname "BettererDisplay" -srcfolder "$STAGE" -ov -format UDZO -fs HFS+ "$DMG" >/dev/null
echo "Built $DMG ($(du -h "$DMG" | cut -f1))"
