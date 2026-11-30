#!/usr/bin/env bash
# Build BettererDisplay.app (release) and optionally install it.
#   scripts/bundle.sh            -> build/BettererDisplay.app
#   scripts/bundle.sh --install  -> also copy to ~/Applications and launch
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

cargo build --release

APP=build/BettererDisplay.app
VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/bettererdisplay "$APP/Contents/MacOS/BettererDisplay"
sed "s/__VERSION__/$VERSION/g" resources/Info.plist > "$APP/Contents/Info.plist"
if [[ -f resources/AppIcon.icns ]]; then
  cp resources/AppIcon.icns "$APP/Contents/Resources/"
fi

# Ad-hoc signature by default; set SIGN_IDENTITY to a certificate name to keep
# macOS privacy permissions across rebuilds.
codesign --force --deep --options runtime --sign "${SIGN_IDENTITY:--}" "$APP"
echo "Built $APP"

if [[ "${1:-}" == "--install" ]]; then
  pkill -x BettererDisplay 2>/dev/null || true
  mkdir -p "$HOME/Applications"
  rm -rf "$HOME/Applications/BettererDisplay.app"
  cp -R "$APP" "$HOME/Applications/"
  open "$HOME/Applications/BettererDisplay.app"
  echo "Installed to ~/Applications/BettererDisplay.app"
fi
