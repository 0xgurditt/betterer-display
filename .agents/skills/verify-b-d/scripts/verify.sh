#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../../.."
case "${1:-ui}" in
  doctor)
    test "$(uname -s)" = Darwin
    xcrun --show-sdk-version
    rustc --version
    cargo tree --locked --depth 1 --features verify-ui | grep gpui-pre
    exit 0 ;;
  live) shift; exec python3 .agents/skills/verify-b-d/scripts/live.py "$@" ;;
  ui|no-images|ci|all) ;;
  *) echo "Usage: $0 [doctor|ui|no-images|ci|all|live [granted|denied]]" >&2; exit 2 ;;
esac
mode=${1:-ui}
mkdir -p .verify
run=$(mktemp -d "$PWD/.verify/run-XXXXXXXX")
echo "Evidence: $run"
verify() {
  echo "mode=$mode revision=$(git rev-parse HEAD)"
  git status --short
  if [[ $mode == all || $mode == ci ]]; then
    cargo test --release --locked
  fi
  # Resolve the binary from Cargo, including when a custom target dir is set.
  profile=dev
  unset BD_VERIFY_NO_IMAGES
  if [[ $mode == no-images || $mode == ci ]]; then
    export BD_VERIFY_NO_IMAGES=1
    profile=release
  fi
  cargo build --locked --features verify-ui --profile "$profile" --message-format=json-render-diagnostics |
    python3 -c '
import json, sys
for event in map(json.loads, sys.stdin):
    if event.get("executable") and event["target"]["name"] == "bettererdisplay":
        print(event["executable"])
' > "$run/binary.txt"
  binary=$(cat "$run/binary.txt")
  test -x "$binary"
  echo "Driving $binary"
  mkdir "$run/frames"
  python3 - "$binary" "$run/frames" <<'PY'
import os, subprocess, sys, tempfile
with tempfile.TemporaryDirectory(prefix="bd-home-") as home:
    subprocess.run([sys.argv[1], "--verify-ui", sys.argv[2]],
                   env=dict(os.environ, HOME=home), timeout=30, check=True)
PY
  if [[ $profile == dev ]]; then
    for n in 01 02 03 04 05 06 07 08 09 10; do
      test -s "$run/frames/$n-"*.png
    done
  fi
  echo "PASS: BettererDisplay GPUI journey ($mode)"
}
verify > >(tee "$run/run.log") 2>&1
