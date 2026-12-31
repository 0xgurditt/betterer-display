# Feature map

Run the helper once. These checks share the same panel session.

- [Accessibility](accessibility.md) — frames 01, 02 and 08–10
- [Brightness and volume](sliders.md) — frames 02–05
- [Expansion and contrast](expansion.md) — frames 05–08
- Settings scrolling — frame 11 verifies that Grant Access and the command-line instructions are reachable in a short window.
- Updater — frames 12–13 show availability and a failed check. The journey checks the installed version, status messages, actions, and retries with simulated updater results.

Numbers refer to PNG prefixes and log checkpoints. Native menu installation, settings navigation, live hardware and OS dialogs are outside this journey.

Run `bash scripts/verify_updater.sh` to verify the packaged DMG and appcast with a temporary signing key.
