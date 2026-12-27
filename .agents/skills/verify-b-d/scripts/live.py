"""Check the local release twice through LaunchServices without changing trust."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

APP = Path("build/BettererDisplay.app").resolve()
EXE = APP / "Contents/MacOS/BettererDisplay"


def check(report, expected):
    if Path(report["executable"]).resolve() != EXE:
        raise ValueError("unexpected executable")
    trusted = report["local_trust"]
    if type(trusted) is not bool or report["fresh_trust"] is not trusted:
        raise ValueError("missing or inconsistent macOS trust readings")
    if not report["enabled"]:
        raise ValueError("media and volume keys disabled")
    button = None if trusted else True
    if report["allow"] is not button or report["grant_access"] is not button:
        raise SystemExit("FAIL: permission button missing, clipped or inconsistent with trust")
    if report["listener"] != ("Active" if trusted else "NeedsAccess"):
        raise SystemExit("FAIL: unexpected listener state")
    state = "granted" if trusted else "denied"
    if expected and expected != state:
        raise SystemExit(f"FAIL: expected {expected}, macOS reported {state}")
    return state


def run(expected):
    Path(".verify").mkdir(exist_ok=True)
    folder = Path(tempfile.mkdtemp(dir=".verify", prefix="live-")).resolve()
    print("Evidence:", folder, flush=True)
    with (folder / "build.log").open("w") as log:
        for command in (["git", "rev-parse", "HEAD"], ["git", "status", "--short"],
                        ["sw_vers"], ["scripts/bundle.sh"],
                        ["codesign", "--verify", "--deep", "--strict", APP],
                        ["codesign", "-dv", "--verbose=4", APP]):
            subprocess.run(command, check=True, stdout=log, stderr=subprocess.STDOUT)
    pids = set()
    for n in (1, 2):
        output = folder / f"{n}.json"
        errors = folder / f"{n}.stderr"
        output.touch()
        errors.touch()
        subprocess.run(["/usr/bin/open", "-n", "-g", "-W", "--stdout", output,
                        "--stderr", errors, APP, "--args", "--verify-live"],
                       check=True, timeout=22)
        report = json.loads(output.read_text())
        print(report)
        expected = check(report, expected)
        pids.add(report["pid"])
    if len(pids) != 2:
        raise ValueError("missing independent relaunch")
    print(f"PASS: {expected} on both launches. Opposite state and upgrade retention unverified.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("expected", nargs="?", choices=["granted", "denied"])
    try:
        run(parser.parse_args().expected)
    except (OSError, subprocess.SubprocessError, ValueError, KeyError, TypeError) as error:
        print("UNVERIFIED:", error)
        raise SystemExit(2)
