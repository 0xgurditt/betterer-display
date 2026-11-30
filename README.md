# BettererDisplay

A free menu bar app for controlling every display on your Mac: hardware brightness for external monitors, resolutions (including HiDPI on non-Retina monitors), virtual screens, mirroring, presets, and more. It's written in Rust with [GPUI](https://gpui.rs) and a small Objective-C bridge for the macOS display APIs.

## Features

| Feature | How |
| --- | --- |
| External monitor brightness, contrast, volume, mute | DDC/CI over the Apple Silicon `IOAVService` I²C transport |
| Input source switching | DDC VCP `0x60` |
| Built-in / Apple display brightness | `DisplayServices` |
| Software dimming fallback (monitors without DDC) | Gamma tables |
| Brightness/volume keys for external monitors + on-screen display | `CGEventTap` (needs Accessibility) |
| Sync external brightness with the MacBook screen | Polls built-in brightness |
| Resolution & refresh rate, including hidden HiDPI modes | CoreGraphics |
| HiDPI scaling for non-Retina monitors | Mirrors the monitor into a 2× `CGVirtualDisplay` |
| Virtual (headless) screens | `CGVirtualDisplay` |
| Mirroring, main display, rotation, HDR toggle | CoreGraphics + `MonitorPanel` |
| Disconnect / reconnect a display without unplugging it | `SkyLight` |
| Picture in Picture of any display | ScreenCaptureKit (needs Screen Recording) |
| Presets with ⌃⌥⌘1–9 hotkeys, ⌃⌥⌘↑/↓ brightness | Carbon hotkeys |
| EDID info, launch at login, CLI | — |

Requires an Apple Silicon Mac on macOS 14 or later. Intel DDC isn't implemented.

## Build & install

```sh
# one-time: Rust toolchain
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

scripts/bundle.sh --install     # builds build/BettererDisplay.app, copies to ~/Applications, launches it
```

Development run (no bundle): `cargo run`. Set `BD_OPEN_PANEL=1` to open the panel on launch.

The app uses ad-hoc code signing, so macOS treats every rebuild as a new app. After reinstalling, re-enable it in **System Settings → Privacy & Security → Accessibility** (and Screen Recording if you use Picture in Picture). To avoid that, create a self-signed code-signing certificate in Keychain Access and build with `SIGN_IDENTITY="Your Cert Name" scripts/bundle.sh --install`.

## Command line

The same binary is a CLI when given arguments:

```sh
alias bd="$HOME/Applications/BettererDisplay.app/Contents/MacOS/BettererDisplay"
bd list
bd get external brightness
bd set external brightness 60
bd set external input "HDMI 1"
bd modes external
bd mode external 2560x1440@144
bd edid external
bd ddc external read 10
```

## Layout

```
native/bridge.{h,m}   Objective-C: private APIs, status item, media keys, OSD, PiP
src/cg.rs             CoreGraphics display bindings
src/ddc.rs            DDC/CI protocol + per-display worker thread
src/controller.rs     App state and all display actions
src/ui/               GPUI panel and settings window
src/cli.rs            Command line interface
```

## Caveats

Private macOS APIs (DDC transport, virtual displays, display enable/disable, rotation) are undocumented and can change with macOS updates. HiDPI mirroring is applied per session, so logging out always restores a normal display setup.
