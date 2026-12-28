#!/usr/bin/env bash
# Check the packaged build without opening the UI or prompting for permission.
set -euo pipefail
cd "$(dirname "$0")/.."

app=build/BettererDisplay.app
version=$(awk -F '"' '/^version = / { print $2; exit }' Cargo.toml)
codesign --verify --deep --strict --verbose "$app"
test "$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")" = "$version"
hdiutil verify "build/BettererDisplay-$version.dmg"

# The runner may have either permission state. A crash, hang, or accidental
# normal CLI exit must never be interpreted as a successful check.
cargo run --locked --release -q -p bd-verify -- probe "$app/Contents/MacOS/BettererDisplay"
