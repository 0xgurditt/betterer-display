# Accessibility

Frame 00 shows fresh Settings with both media key switches off. The fixture clicks each switch on and off, then enables both. Expect one simulated permission request each time the first switch turns on. Turning on the second switch should reuse the first request.

Compare panel frames 01 (denied), 02 (granted) and 08 (revoked). The panel should contain no permission banner and the sliders should stay in place. Check Settings for Grant Access in 09 and its disappearance in 10. Inspect the labels and footer for clipping. The fixture simulates permissions and listener startup.

For live checks, compare fresh and local trust on both launches. With both switches off, expect Disabled and a null grant_access field. With either enabled, expect Active and null when trusted, or NeedsAccess and true when denied. False means the button is clipped or empty. Check panel screenshots separately. Record the tested bundle and report any gaps in physical key delivery or upgrade coverage.
