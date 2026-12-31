#!/usr/bin/env bash
# Smoke-test the release DMG and appcast with a fresh test signing key.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 077

scratch=$(mktemp -d)
mountpoint="$scratch/mounted"
mounted=false
cleanup() {
  rm -f "$scratch/key"
  if "$mounted"; then
    hdiutil detach "$mountpoint" >/dev/null || return
  fi
  rm -rf "$scratch"
}
trap cleanup EXIT

public_key=$(swift - "$scratch/key" <<'SWIFT'
import CryptoKit
import Foundation

let key = Curve25519.Signing.PrivateKey()
try key.rawRepresentation.base64EncodedString().write(
    toFile: CommandLine.arguments[1], atomically: true, encoding: .utf8)
print(key.publicKey.rawRepresentation.base64EncodedString())
SWIFT
)
version=$(awk -F '"' '/^version = / { print $2; exit }' Cargo.toml)
feed_url=https://updates.example.test/releases/latest/download/appcast.xml
release_url="https://updates.example.test/releases/download/v$version/"
BD_BUILD_DIR="$scratch" SPARKLE_PUBLIC_KEY="$public_key" SPARKLE_FEED_URL="$feed_url" scripts/make_dmg.sh

dmg="$scratch/BettererDisplay-$version.dmg"
mkdir "$mountpoint"
hdiutil attach -readonly -nobrowse -mountpoint "$mountpoint" "$dmg" >/dev/null
mounted=true
app="$mountpoint/BettererDisplay.app"
binary="$app/Contents/MacOS/BettererDisplay"
plist="$app/Contents/Info.plist"

expect_plist() {
  if [[ $(plutil -extract "$1" raw "$plist") != "$2" ]]; then
    echo "Unexpected or missing $1 in the packaged updater." >&2
    exit 1
  fi
}
expect_plist CFBundleVersion "$version"
expect_plist SUFeedURL "$feed_url"
expect_plist SUPublicEDKey "$public_key"
expect_plist SUEnableAutomaticChecks true
expect_plist SUAllowsAutomaticUpdates false
expect_plist SURequireSignedFeed true
expect_plist SURequireFeedBundleIdentifier true
expect_plist SUVerifyUpdateBeforeExtraction true
expect_plist SUAllowsPackageUpdates false

codesign --verify --deep --strict "$app"
otool -L "$binary" | grep -F '@rpath/Sparkle.framework/' >/dev/null
"$binary" help >/dev/null
hdiutil detach "$mountpoint" >/dev/null
mounted=false

SPARKLE_PRIVATE_KEY=$(cat "$scratch/key") bash scripts/make_appcast.sh "$dmg" "$release_url"
enclosure='/rss/channel/item/enclosure'
appcast="$scratch/appcast.xml"
[[ $(xmllint --xpath "string($enclosure/@url)" "$appcast") == "$release_url${dmg##*/}" ]]
[[ $(xmllint --xpath 'string(/rss/channel/item/*[local-name()="version"])' "$appcast") == "$version" ]]
signature=$(xmllint --xpath "string($enclosure/@*[local-name()='edSignature'])" "$appcast")
sparkle=$(bash scripts/fetch_sparkle.sh)
"$sparkle/bin/sign_update" --ed-key-file "$scratch/key" --verify "$dmg" "$signature"
echo "PASS: packaged Sparkle framework, updater settings, signed feed, and signed DMG"
