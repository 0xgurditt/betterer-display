# Accessibility

Open the panel or Settings with media controls enabled. The fixture starts denied. The harness simulates a grant, then revocation and another grant. Check that Allow disappears between 01 and 02 and returns in 08. In Settings, Grant Access should appear in 09 and disappear in 10. Settings opens directly.

The checks observe the layout of the permission rows. Inspect the actual button labels in the PNGs. This cannot establish whether a rebuilt app retains macOS trust. Never infer that from a simulated grant.

The Settings checks also validate that the five media and keyboard switches and the permission button fit the actual window dimensions. Check the command-line footer visually.

For live runs, compare local and fresh trust on both launches. With at least one media control enabled, expect Active and two null button fields when trusted, or NeedsAccess and two true fields when denied. False means a clipped or empty button. The diagnostic checks hidden window layout. It cannot prove visible pixels, physical key delivery, or trust across upgrades. Record which bundle was checked, since the installed app can have different trust.
