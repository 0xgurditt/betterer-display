#!/usr/bin/env bash
# Print the directory containing the pinned Sparkle framework and release tools.
set -euo pipefail
cd "$(dirname "$0")/.."

version=2.11.0
checksum=34940e60a4f8a0b1c3bcbb8a6ecc15a0708b55d0b667e9a3bfc732df354bb89e
destination="$PWD/build/Sparkle-$version"
if [[ ! -f "$destination/Sparkle.framework/Sparkle" || ! -x "$destination/bin/generate_appcast" ]]; then
  mkdir -p build
  staging=$(mktemp -d "$PWD/build/sparkle.XXXXXX")
  trap 'rm -rf "$staging"' EXIT
  archive="$staging/Sparkle.tar.xz"
  curl --fail --silent --show-error --location --retry 3 \
    "https://github.com/sparkle-project/Sparkle/releases/download/$version/Sparkle-$version.tar.xz" \
    --output "$archive"
  printf '%s  %s\n' "$checksum" "$archive" | shasum -a 256 --check --status
  mkdir "$staging/distribution"
  tar -xJf "$archive" -C "$staging/distribution" Sparkle.framework bin LICENSE
  mv "$staging/distribution" "$destination"
fi
printf '%s\n' "$destination"
