#!/usr/bin/env bash
# Generate a signed appcast for one release DMG.
set -euo pipefail

dmg=${1:?Pass the path to the release DMG}
download_prefix=${2:?Pass the download URL prefix for this release}
: "${SPARKLE_PRIVATE_KEY:?Set the Sparkle private key}"

sparkle=$(bash "$(dirname "$0")/fetch_sparkle.sh")
staging=$(mktemp -d)
trap 'rm -rf "$staging"' EXIT
cp "$dmg" "$staging/"

printf '%s' "$SPARKLE_PRIVATE_KEY" | "$sparkle/bin/generate_appcast" \
  --ed-key-file - --maximum-deltas 0 --download-url-prefix "$download_prefix" "$staging"
if [[ $(xmllint --xpath 'count(/rss/channel/item/enclosure[@*[local-name()="edSignature"]])' "$staging/appcast.xml") != 1 ]]; then
  echo "The release DMG has no Sparkle signature. Check that the public and private keys match." >&2
  exit 1
fi
printf '%s' "$SPARKLE_PRIVATE_KEY" | "$sparkle/bin/sign_update" \
  --ed-key-file - --verify "$staging/appcast.xml"
cp "$staging/appcast.xml" "$(dirname "$dmg")/appcast.xml"
