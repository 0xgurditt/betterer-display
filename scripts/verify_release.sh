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
python3 - "$app/Contents/MacOS/BettererDisplay" <<'PY'
import subprocess
import sys

result = subprocess.run([sys.argv[1], "--check-accessibility"], timeout=10)
if result.returncode not in (20, 21):
    sys.exit(f"Unexpected Accessibility probe exit code {result.returncode}")
PY
