---
name: verify-b-d
description: Verify BettererDisplay's macOS GPUI panel and Settings through scripted input and rendered evidence. Use for /verify-b-d, UI regression checks, slider changes, display expansion and Accessibility prompt changes.
---

# Verify BettererDisplay

From the checkout root on macOS, use the repository's Rust harness. No desktop automation or system permission changes are needed.

```bash
V=.agents/skills/verify-b-d/scripts/verify.sh
"$V" doctor
"$V" all
```

- **Doctor** prints the SDK, Rust and locked GPUI versions. Check the checkout and any existing edits in the run log. The helper builds with Cargo and uses the executable Cargo reports, avoiding ambiguity with an installed app.
- **Launch and drive** in a single process. `all` runs release regression tests and the screenshot journey. Run `"$V" ci` to reproduce the PR regression job locally with Rust tests and the headless GPUI journey. Use `ui` for quicker UI iterations. `no-images` runs the release-profile journey without Metal rendering, as in CI. Report missing screenshot coverage when using that mode.
- **Isolation** uses GPUI's headless window, real panel, Settings, controller and application assets. The single display is a fixture without a DDC worker. Permission transitions are simulated. No menu bar process, settings load, live permission grant, global input hook, or monitor write is required. Never use a production app instance for these scripted checks.
- **Evidence** goes to the printed `.verify/run-*/` directory. Read `run.log` and inspect the relevant before/after PNGs under `frames/`. Check labels, values, visible controls and clipping against the [feature map](features/README.md). A successful assertion can miss an invisible control. Report failures with the step, expected and observed results and evidence paths. Distinguish simulated UI coverage from physical monitor behavior and macOS trust across signed upgrades.
- **Cleanup** happens on process exit. The helper bounds the UI process to 30 seconds and removes its temporary HOME, retaining the run directory. Never kill another BettererDisplay process.

For an uncovered feature, extend `src/verify.rs` and the relevant feature notes. Reuse measured bounds and dispatch GPUI input. Inject external conditions only at the boundary. Avoid calling controller setters to stand in for user actions. Keep native hardware calls out of the fixture, especially zero brightness, hotkeys, display configuration and the permission request button. If a prerequisite is unavailable, report the uncovered path.

## Live Accessibility check

Run `"$V" live` locally in a logged-in macOS session. Append `granted` or `denied` to require that state. For a reported regression on an authorized build, require `granted`. Keep this out of hosted CI.

By default the script rebuilds with ad-hoc signing. A changed executable may lose its grant even when the UI works correctly. For consistent signing across builds set `SIGN_IDENTITY` to the same available signing certificate name before building. Verify the signature in the log. Never change privacy settings to make a check pass.

To test the exact local bundle already authorized at `build/BettererDisplay.app`, run `"$V" live --existing granted` **before** rebuilding. This skips building and signing the app. Check the CDHash against the intended build. The current checkout may contain newer code. Neither mode tests the installed copy or proves an upgrade retained permission.

The default script builds and verifies the local release bundle, then launches it twice via LaunchServices. Each process reads real settings and trust, briefly tests the listener if trusted and enabled, and draws hidden GPUI views. It never requests permission or installs the app. Inspect `.verify/live-*/build.log` and both JSON reports. Exit 1 means a mismatch and 2 means verification was incomplete. See [Accessibility](features/accessibility.md) for scope.
