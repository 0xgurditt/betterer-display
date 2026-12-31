<div align="center">

<img src="docs/icon.png" width="128" alt="BettererDisplay icon">

# BettererDisplay

**A free, open-source menu bar app that gives you full control over every display connected to your Mac.**

![macOS 14+](https://img.shields.io/badge/macOS-14%2B-black?logo=apple)
![Apple Silicon](https://img.shields.io/badge/Apple%20Silicon-M1%E2%80%93M4-blue)
![Rust](https://img.shields.io/badge/Rust-GPUI-orange?logo=rust)

</div>

BettererDisplay lives in your menu bar and lets you control your monitors the way macOS doesn't:

- **Hardware brightness, contrast and volume** for external monitors over DDC/CI, with your keyboard's brightness and volume keys.
- **HiDPI on non-Retina monitors**, plus every resolution and refresh rate, mirroring, rotation and HDR.
- **Virtual displays** and **Picture in Picture**.
- **Input switching**, monitor sleep, and disconnecting a display without unplugging it.
- **Presets** with keyboard shortcuts, and a **command-line interface**.

## Installation

Requires an Apple Silicon Mac (M1 or later) on macOS 14 Sonoma or later.

### Download

1. Grab the latest **`BettererDisplay-x.y.z.dmg`** from [Releases](https://github.com/0xgurditt/betterer-display/releases/latest).
2. Open it and drag **BettererDisplay** into **Applications**.
3. The app isn't notarized by Apple, so macOS blocks the first launch. Open **System Settings → Privacy & Security**, scroll down and click **Open Anyway**. Alternatively, run:
   ```sh
   xattr -dr com.apple.quarantine /Applications/BettererDisplay.app
   ```

### Build from source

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

### Updates

Install the first version with in-app updates from GitHub Releases. After that, open the menu bar panel and choose **Update & Restart** when an update is available. The footer shows your installed version and offers **Check for Updates** when no update is known.

The release workflow publishes a signed `appcast.xml` alongside each DMG. It uses the `SPARKLE_PUBLIC_KEY` repository variable and the `SPARKLE_PRIVATE_KEY` Actions secret. To set up a new release repository, use the Sparkle `generate_keys` tool from `bash scripts/fetch_sparkle.sh` to create a key in your login Keychain. Use that tool's `-p` option to get the public key and `-x` to export the private key for the Actions secret. Keep a secure backup of the signing key so installed copies can verify future releases.

> **Coming from BetterDisplay or MonitorControl?** Quit them first. Two apps sending DDC commands to the same monitor will fight each other.

BettererDisplay is an independent project, inspired by [BetterDisplay](https://github.com/waydabber/BetterDisplay), [MonitorControl](https://github.com/MonitorControl/MonitorControl) and [Lunar](https://lunar.fyi), and isn't affiliated with any of them.
