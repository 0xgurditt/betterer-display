#!/usr/bin/env bash
# Build BettererDisplay.app (release) and optionally install it.
#   scripts/bundle.sh            -> build/BettererDisplay.app
#   scripts/bundle.sh --install  -> also copy to ~/Applications and launch
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

unset SPARKLE_DIR
if [[ -n "${SPARKLE_PUBLIC_KEY:-}${SPARKLE_FEED_URL:-}" ]]; then
  : "${SPARKLE_PUBLIC_KEY:?Set the Sparkle public key}"
  : "${SPARKLE_FEED_URL:?Set the Sparkle appcast URL}"
  SPARKLE_DIR=$(bash scripts/fetch_sparkle.sh)
  export SPARKLE_DIR
fi

cargo build --release

APP="${BD_BUILD_DIR:-build}/BettererDisplay.app"
VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/bettererdisplay "$APP/Contents/MacOS/BettererDisplay"
sed "s/__VERSION__/$VERSION/g" resources/Info.plist > "$APP/Contents/Info.plist"
if [[ -f resources/AppIcon.icns ]]; then
  cp resources/AppIcon.icns "$APP/Contents/Resources/"
fi

if [[ -n "${SPARKLE_DIR:-}" ]]; then
  mkdir "$APP/Contents/Frameworks"
  ditto "$SPARKLE_DIR/Sparkle.framework" "$APP/Contents/Frameworks/Sparkle.framework"
  cp "$SPARKLE_DIR/LICENSE" "$APP/Contents/Resources/Sparkle-LICENSE.txt"
  plist="$APP/Contents/Info.plist"
  plutil -insert SUFeedURL -string "$SPARKLE_FEED_URL" "$plist"
  plutil -insert SUPublicEDKey -string "$SPARKLE_PUBLIC_KEY" "$plist"
  plutil -insert SUEnableAutomaticChecks -bool YES "$plist"
  plutil -insert SUAllowsAutomaticUpdates -bool NO "$plist"
  plutil -insert SURequireSignedFeed -bool YES "$plist"
  plutil -insert SURequireFeedBundleIdentifier -bool YES "$plist"
  plutil -insert SUVerifyUpdateBeforeExtraction -bool YES "$plist"
  plutil -insert SUAllowsKeyRotationBeforeExtraction -bool NO "$plist"
  plutil -insert SUAllowsPackageUpdates -bool NO "$plist"
fi

# Ad-hoc signature by default; set SIGN_IDENTITY to a certificate name to keep
# macOS privacy permissions across rebuilds.
codesign --force --sign "${SIGN_IDENTITY:--}" "$APP"
codesign --verify --deep --strict "$APP"
echo "Built $APP"

if [[ "${1:-}" == "--install" ]]; then
  pkill -x BettererDisplay 2>/dev/null || true
  mkdir -p "$HOME/Applications"
  rm -rf "$HOME/Applications/BettererDisplay.app"
  cp -R "$APP" "$HOME/Applications/"
  open "$HOME/Applications/BettererDisplay.app"
  echo "Installed to ~/Applications/BettererDisplay.app"
fi
