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
  live)
    shift
    existing=false
    if [[ ${1:-} == --existing ]]; then existing=true; shift; fi
    if [[ $# -gt 1 || ( $# -eq 1 && $1 != granted && $1 != denied ) ]]; then
      echo "Usage: $0 live [--existing] [granted|denied]" >&2
      exit 2
    fi
    mkdir -p .verify
    run=$(mktemp -d "$PWD/.verify/live-XXXXXXXX")
    echo "Evidence: $run"
    app=build/BettererDisplay.app
    if ! $existing && [[ ${SIGN_IDENTITY:--} == - ]]; then
      echo "Ad-hoc rebuilds may lose trust. Use live --existing for an already authorized local bundle." >&2
    fi
    # Preserve errexit for every preparation command. The runner owns exit codes after exec.
    trap 'echo "UNVERIFIED: live setup failed. See $run/build.log" >&2; exit 2' EXIT
    (
      git rev-parse HEAD
      git status --short
      sw_vers
      if $existing; then
        echo "Reusing local bundle. Checkout revision does not establish bundle provenance."
      else
        scripts/bundle.sh
      fi
      codesign --verify --deep --strict "$app"
      codesign -dv --verbose=4 "$app"
    ) > "$run/build.log" 2>&1
    exec cargo run --locked --release -q -p bd-verify -- live "$run" "$@" ;;
  ui|no-images|ci|all) ;;
  *) echo "Usage: $0 [doctor|ui|no-images|ci|all|live [--existing] [granted|denied]]" >&2; exit 2 ;;
esac
mode=${1:-ui}
mkdir -p .verify
run=$(mktemp -d "$PWD/.verify/run-XXXXXXXX")
echo "Evidence: $run"
verify() {
  echo "mode=$mode revision=$(git rev-parse HEAD)"
  git status --short
  if [[ $mode == all || $mode == ci ]]; then
    cargo test --workspace --release --locked
  fi
  # Resolve the binary from Cargo, including when a custom target dir is set.
  profile=dev
  unset BD_VERIFY_NO_IMAGES
  if [[ $mode == no-images || $mode == ci ]]; then
    export BD_VERIFY_NO_IMAGES=1
    profile=release
  fi
  cargo run --locked --release -q -p bd-verify -- ui "$run" "$profile"
  if [[ $profile == dev ]]; then
    for n in 00 01 02 03 04 05 06 07 08 09 10; do
      test -s "$run/frames/$n-"*.png
    done
  fi
  echo "PASS: BettererDisplay GPUI journey ($mode)"
}
verify > >(tee "$run/run.log") 2>&1
