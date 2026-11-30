<div align="center">

<img src="docs/icon.png" width="128" alt="BettererDisplay icon">

# BettererDisplay

**A free, open-source menu bar app that gives you full control over every display connected to your Mac.**

Hardware brightness for external monitors · HiDPI on non-Retina screens · virtual displays · presets · a CLI

![macOS 14+](https://img.shields.io/badge/macOS-14%2B-black?logo=apple)
![Apple Silicon](https://img.shields.io/badge/Apple%20Silicon-M1%E2%80%93M4-blue)
![Rust](https://img.shields.io/badge/Rust-GPUI-orange?logo=rust)

</div>

---

macOS lets you change the brightness of the MacBook screen and almost nothing else. Your external monitor's brightness lives behind clunky on-screen buttons, 1440p monitors look blurry or tiny because macOS won't offer HiDPI modes, and there's no way to turn a display off without unplugging it.

BettererDisplay fixes that. It talks to your monitor directly over **DDC/CI** (the same channel the monitor's buttons use) and to the parts of macOS that System Settings doesn't expose.

## Features

### Brightness & picture
- **Real hardware brightness and contrast** for external monitors over DDC/CI. This is not a dimming overlay.
- **Volume and mute** for monitors with speakers.
- **Brightness and volume keys work on external monitors.** They adjust the display under your mouse pointer and show an on-screen indicator. Hold **⇧⌥** for fine steps.
- **Software dimming fallback** for monitors that don't support DDC (common with some docks and TVs).
- **Sync with the MacBook screen:** external monitors follow your built-in display's brightness, including auto-brightness.

### Resolution & layout
- **Every resolution and refresh rate**, including the hidden HiDPI modes macOS doesn't show.
- **HiDPI scaling on non-Retina monitors.** A 1440p monitor can look like 1920×1080, 2048×1152 or 2560×1440, rendered at 2× and razor sharp.
- **Mirroring, main display, rotation and HDR**, all from the menu bar.
- **Disconnect a display without unplugging it**, and reconnect it with one click.

### Virtual screens
- **Headless virtual displays** in any size (16:9, 16:10, 21:9, portrait), with or without HiDPI. They're useful for screen sharing at a fixed resolution, recording, or remote desktop.
- **Picture in Picture:** stream any display, including a virtual one, into a floating window.

### Monitor controls
- **Input switching** (DisplayPort, HDMI, USB-C) without touching the monitor's buttons.
- **Put the monitor to sleep** over DDC.
- **Display info:** model, serial, manufacture date and panel size, read from the monitor's EDID.

### Workflow
- **Presets:** save resolutions, brightness and the main display, then apply them with **⌃⌥⌘1–9**.
- **Command-line interface** for scripts, Shortcuts and automation.
- **Launch at login.** It lives in the menu bar with no Dock icon.

## Requirements

- A Mac with **Apple Silicon** (M1, M2, M3, M4 or later). Intel DDC isn't supported yet.
- **macOS 14 Sonoma** or later.
- For DDC control: a monitor connected over **USB-C, Thunderbolt or DisplayPort**. HDMI works on most Macs, but the built-in HDMI port on M1 models doesn't pass DDC. Some docks and adapters block it too.

## Installation

### Download

1. Grab the latest **`BettererDisplay-x.y.z.dmg`** from [Releases](https://github.com/0xgurditt/betterer-display/releases/latest).
2. Open it and drag **BettererDisplay** into **Applications**.
3. The app isn't notarized by Apple, so macOS blocks the first launch. Open **System Settings → Privacy & Security**, scroll down and click **Open Anyway**. Alternatively, run:
   ```sh
   xattr -dr com.apple.quarantine /Applications/BettererDisplay.app
   ```

### Build from source

Building it yourself takes about two minutes.

```sh
# 1. Install Rust (skip if you already have it)
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# 2. Clone and install
git clone https://github.com/0xgurditt/betterer-display.git
cd betterer-display
scripts/bundle.sh --install
```

This builds `BettererDisplay.app`, copies it to `~/Applications` and launches it. Look for the ☀︎ icon in your menu bar.

You don't need Xcode; the Xcode Command Line Tools are enough (`xcode-select --install`).

> **Coming from BetterDisplay or MonitorControl?** Quit them first. Two apps sending DDC commands to the same monitor will fight each other.

## Permissions

macOS asks for these only when you use the feature that needs them:

| Permission | Needed for | Where |
| --- | --- | --- |
| **Accessibility** | Brightness and volume keys on external monitors | System Settings → Privacy & Security → Accessibility |
| **Screen Recording** | Picture in Picture | System Settings → Privacy & Security → Screen & System Audio Recording |

Everything else, including DDC, resolutions, virtual screens and hotkeys, works without any permissions.

## Usage

Click the ☀︎ icon in the menu bar to open the panel. Each display gets a card:

- **Sliders** for brightness, contrast and volume (only the ones your monitor supports).
- **Pickers** for resolution, refresh rate and input source.
- **The `⋯` menu** for main display, mirroring, rotation, HDR, HiDPI scaling, Picture in Picture, sleep, disconnect, and display info.

Below the display cards you can create **virtual screens** (**+**) and save **presets** (**+**). Click a preset to apply it.

### HiDPI on a non-Retina monitor

Open the monitor's `⋯` menu and turn on **HiDPI Scaling**. BettererDisplay creates a hidden virtual display at twice your monitor's resolution, mirrors your monitor to it, and macOS then offers HiDPI modes for it. Choose a size from the resolution picker. This is the technique BetterDisplay popularised.

HiDPI mirroring only lasts for the current session, so logging out always gets you back to a normal setup.

### Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| Brightness keys | Brightness of the display under the pointer |
| ⇧⌥ + brightness keys | Fine brightness steps |
| Volume keys / mute | Monitor speakers (if supported, and enabled in Settings) |
| ⌃⌥⌘ ↑ / ↓ | Brightness of the display under the pointer (works without Accessibility) |
| ⌃⌥⌘ 1 – 9 | Apply preset 1–9 |

### Settings

Open Settings from the ⚙︎ button in the panel. It has switches for launch at login, brightness keys, volume keys, adjusting all displays at once, syncing with the built-in display, and the keyboard shortcuts.

## Command line

The app binary doubles as a CLI. Add an alias:

```sh
alias bd="$HOME/Applications/BettererDisplay.app/Contents/MacOS/BettererDisplay"
```

```console
$ bd list
[0] R27qe Gen2 (id 3) — 2560 × 1440 @ 144 Hz [main, ddc]
[1] Built-in Retina Display (id 1) — 1710 × 1112 HiDPI @ 60 Hz [built-in, native-brightness]

$ bd get external brightness
75 (max 100)

$ bd set external brightness 40
ok
```

| Command | What it does |
| --- | --- |
| `list` | List displays with their capabilities |
| `get <display> <brightness\|contrast\|volume\|input>` | Read a value |
| `set <display> <property> <value>` | Set brightness, contrast or volume (0–100), or input (`"HDMI 1"`, `"DisplayPort 1"`, or a hex code) |
| `modes <display>` | List every mode (`*` marks the current one) |
| `mode <display> <W>x<H>[@Hz] [hidpi]` | Switch mode, e.g. `mode external 2560x1440@200` |
| `main <display>` | Make a display the main display |
| `ddc <display> read <code>` / `write <code> <value>` | Raw DDC/CI access (hex VCP codes) |
| `edid <display>` | Show EDID information |
| `virtual <W>x<H> [hidpi] [seconds]` | Create a temporary virtual screen and list its modes |

`<display>` can be an index from `list`, a display id, `main`, `builtin`, `external`, or part of the display name.

## Troubleshooting

<details>
<summary><b>Brightness keys don't change my monitor</b></summary>

Grant Accessibility access (the panel shows an **Allow** button when it's missing). Because builds are ad-hoc signed, macOS treats every rebuild as a new app. After reinstalling, remove BettererDisplay from the Accessibility list and add it again. See [Development](#development) for a permanent fix.
</details>

<details>
<summary><b>No brightness slider for my external monitor / it says "software dimming"</b></summary>

The monitor didn't answer DDC. Check that DDC/CI is enabled in the monitor's own on-screen menu, try a direct USB-C or DisplayPort cable instead of a dock, and avoid the built-in HDMI port on M1 Macs. Running `bd ddc external read 10` shows whether the monitor answers at all.
</details>

<details>
<summary><b>My screen went black or the layout looks wrong after trying HiDPI</b></summary>

Turn HiDPI Scaling off in the `⋯` menu, or quit BettererDisplay; the helper display disappears with it. Logging out always restores your normal setup, because HiDPI mirroring is session-only.
</details>

<details>
<summary><b>I disconnected a display and quit the app</b></summary>

Unplug and replug the display, or reboot. Disconnecting only lasts for the current session.
</details>

## How it works

BettererDisplay is written in **Rust**. The UI uses **[GPUI](https://gpui.rs)** (Zed's GPU-accelerated UI framework) with **[gpui-component](https://github.com/longbridge/gpui-component)**. A small **Objective-C bridge** handles the macOS APIs that need it.

| Capability | macOS API |
| --- | --- |
| DDC/CI | `IOAVService` I²C (private, in IOKit) |
| Built-in brightness | `DisplayServices` (private) |
| Modes, mirroring, arrangement | CoreGraphics (public) |
| Virtual displays | `CGVirtualDisplay` (private, in CoreGraphics) |
| Enable / disable displays | `SkyLight` (private) |
| Rotation, HDR | `MonitorPanel` (private) |
| Media keys | `CGEventTap` |
| Hotkeys | Carbon `RegisterEventHotKey` |
| Picture in Picture | ScreenCaptureKit |
| Launch at login | `SMAppService` |

```
native/bridge.{h,m}   Objective-C bridge: private APIs, status item, media keys, OSD, PiP
src/cg.rs             CoreGraphics display bindings (modes, mirroring, arrangement)
src/ddc.rs            DDC/CI protocol and a per-display worker thread that coalesces writes
src/edid.rs           EDID parser
src/controller.rs     App state and every display action
src/events.rs         Native callbacks → GPUI event channel
src/ui/panel.rs       Menu bar panel
src/ui/settings.rs    Settings window
src/cli.rs            Command line interface
```

> Private APIs are undocumented and can change with any macOS update. If something breaks after an update, please open an issue.

## Development

```sh
cargo run                       # run the menu bar app from the terminal
BD_OPEN_PANEL=1 cargo run       # same, with the panel opened at launch
cargo run -- list               # use the CLI
scripts/bundle.sh               # build build/BettererDisplay.app (release)
scripts/bundle.sh --install     # build, install to ~/Applications and launch
swift scripts/make_icon.swift   # regenerate resources/AppIcon.icns
```

### Releases

Every push to `main` builds a DMG on GitHub Actions and publishes a GitHub release (`.github/workflows/release.yml`). The version bump comes from the last commit's [Conventional Commit](https://www.conventionalcommits.org) type:

| Commit | Bump | Example |
| --- | --- | --- |
| `feat!:`, `fix(x)!:`, `major:`, or `BREAKING CHANGE` in the body | major | 1.4.2 → 2.0.0 |
| `feat:`, `feature:`, `minor:` | minor | 1.4.2 → 1.5.0 |
| anything else (`fix:`, `chore:`, `docs:`, …) | patch | 1.4.2 → 1.4.3 |

Put `[skip ci]` in a commit message to push without releasing. Build the DMG locally with `scripts/make_dmg.sh`.

**Keep permissions across rebuilds:** create a self-signed code-signing certificate in **Keychain Access → Certificate Assistant → Create a Certificate** (type: *Code Signing*), then build with:

```sh
SIGN_IDENTITY="BettererDisplay Dev" scripts/bundle.sh --install
```

## Roadmap

- [ ] XDR / HDR brightness upscaling beyond 500 nits
- [ ] Intel Mac DDC support
- [ ] Custom resolution editor for virtual screens
- [ ] Display arrangement editor
- [ ] Per-app presets and automatic presets on display connect
- [ ] Prebuilt, notarized releases

## Acknowledgements

These projects showed the way:

- [BetterDisplay](https://github.com/waydabber/BetterDisplay), which pioneered virtual-display HiDPI, and [AppleSiliconDDC](https://github.com/waydabber/AppleSiliconDDC) / [m1ddc](https://github.com/waydabber/m1ddc)
- [MonitorControl](https://github.com/MonitorControl/MonitorControl) for its DDC and media-key handling
- [Lunar](https://lunar.fyi) for its write-ups on Apple Silicon DDC and EDID
- [Zed](https://zed.dev) for GPUI

BettererDisplay is an independent project and isn't affiliated with BetterDisplay or any of these projects.
