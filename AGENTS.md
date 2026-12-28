# BettererDisplay verification

- Reproduce the reported behavior first when possible. Add a focused regression test that fails before the fix. Use Rust tests for logic and the real GPUI views for interaction bugs.
- Follow [.agents/skills/verify-b-d/SKILL.md](.agents/skills/verify-b-d/SKILL.md). From the repository root on macOS, set `V=.agents/skills/verify-b-d/scripts/verify.sh` and run `"$V" all`. Inspect the relevant screenshots. Run `"$V" ci` to reproduce the PR regression job locally without screenshots or packaging. For changed behavior, add a failing case to the Rust suite or `src/verify.rs`, then rerun it after the fix.
- For Accessibility, media key or signing changes, also run `"$V" live`. Before rebuilding an authorized local bundle, use `"$V" live --existing granted` to check that exact build. Use `"$V" live granted` for a rebuild expected to retain trust with the same signing identity. Ad-hoc signing can invalidate grants. Report the observed trust, listener, Settings button and panel layout. A denied-only run leaves the granted case open. Test actual upgrade retention separately with authorized builds.
- Leave installed apps, privacy settings and physical displays untouched unless explicitly authorized. Report evidence paths, failures and anything unverified.
- Only request a preview build with the `preview:mac` label when a packaged app is needed.
- Before committing Rust changes, run `cargo fmt --all -- --check` and `cargo clippy --workspace --locked --release --all-targets -- -D warnings`. CI reports failures without editing the branch.
