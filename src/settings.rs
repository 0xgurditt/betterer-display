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
            media_keys: false,
            volume_keys: false,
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
    pub fn media_keys_enabled(&self) -> bool {
        self.media_keys || self.volume_keys
    }

    pub fn load() -> Self {
        std::fs::read(path()).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_keys_require_opt_in_and_keep_saved_choices() {
        let fresh = Settings::default();
        assert!(!fresh.media_keys && !fresh.volume_keys);
        assert!(fresh.hotkeys);
        let saved: Settings = serde_json::from_str(r#"{"media_keys":true,"volume_keys":false}"#).unwrap();
        assert!(saved.media_keys && !saved.volume_keys);
    }

    #[test]
    fn upgrade_preserves_user_choices_and_defaults_missing_fields() {
        let old = r#"{"media_keys":false,"hotkeys":false,"software_brightness":{"desk":0.4}}"#;
        let settings: Settings = serde_json::from_str(old).unwrap();
        assert!(!settings.media_keys && !settings.hotkeys);
        assert_eq!(settings.software_brightness["desk"], 0.4);
        assert!(!settings.volume_keys);
        assert_eq!(settings.next_virtual_id, 1);
        assert!(!settings.show_presets);
    }

    #[test]
    fn preset_mode_and_virtual_display_survive_round_trip() {
        let json = r#"{
            "presets":[{"name":"Work","displays":[{"key":"desk","name":"LG","main":true,
                "brightness":0.0,"mode":{"width":1440,"height":900,"hidpi":true,"refresh":120}}]}],
            "virtual_screens":[{"id":7,"name":"Side","width":800,"height":600,
                "hidpi":false,"refresh":60.0,"enabled":true}],
            "next_virtual_id":8
        }"#;
        let before: Settings = serde_json::from_str(json).unwrap();
        let after: Settings = serde_json::from_slice(&serde_json::to_vec(&before).unwrap()).unwrap();
        assert_eq!(after.presets, before.presets);
        assert_eq!(after.virtual_screens, before.virtual_screens);
        assert_eq!(after.next_virtual_id, 8);
        assert_eq!(after.presets[0].displays[0].brightness, Some(0.0));
    }

    #[test]
    fn unknown_fields_do_not_reset_saved_preferences() {
        let settings: Settings =
            serde_json::from_str(r#"{"future":{"value":1},"volume_keys":false,"sync_builtin":true}"#).unwrap();
        assert!(!settings.volume_keys);
        assert!(settings.sync_builtin);
    }
}
