# Agent guidelines

## Branch names

Name branches semantically: `<type>/<short-kebab-case-description>`, where the type matches the change.

| Type | Use for | Example |
| --- | --- | --- |
| `feat/` | New features | `feat/virtual-display-presets` |
| `fix/` | Bug fixes | `fix/ddc-brightness-on-hdmi` |
| `docs/` | Documentation only | `docs/trim-readme` |
| `refactor/` | Code changes that don't change behavior | `refactor/split-controller` |
| `chore/` | Build, CI, dependencies, tooling | `chore/bump-gpui` |

Don't use random or auto-generated names (for example `claude/quirky-mayer-d3brh2`).

## Commit messages

Use [Conventional Commits](https://www.conventionalcommits.org) (`feat:`, `fix:`, `docs:`, `chore:`, …). Every push to `main` publishes a release, and the version bump is taken from the last commit's type (`feat!:` → major, `feat:` → minor, anything else → patch). Put `[skip ci]` in the message to push to `main` without releasing.
