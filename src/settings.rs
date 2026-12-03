//! Persistent settings stored as JSON in Application Support.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct VirtualConfig {
    pub id: u32,
    pub name: String,
    /// "Looks like" size in points.
    pub width: u32,
    pub height: u32,
    pub hidpi: bool,
    pub refresh: f64,
    pub enabled: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ModeSpec {
    pub width: u32,
    pub height: u32,
    pub hidpi: bool,
    pub refresh: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PresetDisplay {
    pub key: String,
    pub name: String,
    pub mode: Option<ModeSpec>,
    pub brightness: Option<f32>,
    pub contrast: Option<f32>,
    pub main: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Preset {
    pub name: String,
    pub displays: Vec<PresetDisplay>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DisabledDisplay {
    pub id: u32,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    /// Brightness keys control external displays.
    pub media_keys: bool,
    /// Volume keys control monitor speakers (when the monitor supports it).
    pub volume_keys: bool,
    /// Keys adjust every display instead of the one under the cursor.
    pub keys_all_displays: bool,
    /// External displays follow the built-in display's brightness.
    pub sync_builtin: bool,
    /// ⌃⌥⌘ ↑/↓ brightness and ⌃⌥⌘1–9 preset hotkeys.
    pub hotkeys: bool,
    /// Show the Virtual Screens section in the panel.
    pub show_virtual_screens: bool,
    /// Show the Presets section in the panel.
    pub show_presets: bool,
    pub virtual_screens: Vec<VirtualConfig>,
    pub next_virtual_id: u32,
    pub presets: Vec<Preset>,
    pub disabled: Vec<DisabledDisplay>,
    /// Software (gamma) brightness per display key.
    pub software_brightness: HashMap<String, f32>,
    /// Display keys that get a HiDPI virtual mirror.
    pub hidpi_displays: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            media_keys: true,
            volume_keys: true,
            keys_all_displays: false,
            sync_builtin: false,
            hotkeys: true,
            show_virtual_screens: false,
            show_presets: false,
            virtual_screens: Vec::new(),
            next_virtual_id: 1,
            presets: Vec::new(),
            disabled: Vec::new(),
            software_brightness: HashMap::new(),
            hidpi_displays: Vec::new(),
        }
    }
}

fn path() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    home.join("Library/Application Support/BettererDisplay/settings.json")
}

impl Settings {
    pub fn load() -> Self {
        std::fs::read(path())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let path = path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match serde_json::to_vec_pretty(self) {
            Ok(bytes) => {
                let tmp = path.with_extension("json.tmp");
                if std::fs::write(&tmp, bytes).is_ok() {
                    let _ = std::fs::rename(tmp, path);
                }
            }
            Err(err) => eprintln!("failed to serialize settings: {err}"),
        }
    }
}
