use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::paths;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct AppState {
    pub auto_start: bool,
    pub hover_delay_ms: u32,
    pub animation_duration_ms: u32,
    pub glass_opacity: u32,
    pub folders: Vec<FolderData>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            auto_start: true,
            hover_delay_ms: 200,
            animation_duration_ms: 340,
            glass_opacity: 90,
            folders: Vec::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct FolderData {
    pub id: String,
    pub name: String,
    pub storage_path: String,
    pub storage_dir_name: String,
    pub custom_icon_file: Option<String>,
    pub x: i32,
    pub y: i32,
    pub accent_color: String,
    pub preview_grid: u32,
    pub item_order: Vec<String>,
}

impl Default for FolderData {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            storage_path: String::new(),
            storage_dir_name: String::new(),
            custom_icon_file: None,
            x: 0,
            y: 0,
            accent_color: "#a9f1fe".to_string(),
            preview_grid: 2,
            item_order: Vec::new(),
        }
    }
}

impl FolderData {
    /// Empty when the folder has no name — the tile then hides its label entirely,
    /// exactly like the C# build.
    pub fn display_name(&self) -> &str {
        self.name.trim()
    }

    pub fn storage_dir(&self) -> PathBuf {
        if !self.storage_path.trim().is_empty() {
            PathBuf::from(&self.storage_path)
        } else {
            paths::vault_root().join(&self.storage_dir_name)
        }
    }

    /// Fixed ice-blue accent (#a9f1fe) across all folders.
    pub fn accent_rgb(&self) -> (u8, u8, u8) {
        (169, 241, 254)
    }
}

pub fn parse_hex_color(s: &str) -> Option<(u8, u8, u8)> {
    let t = s.trim().trim_start_matches('#');
    if t.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&t[0..2], 16).ok()?;
    let g = u8::from_str_radix(&t[2..4], 16).ok()?;
    let b = u8::from_str_radix(&t[4..6], 16).ok()?;
    Some((r, g, b))
}

pub fn load() -> AppState {
    let path = paths::state_file();
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => AppState::default(),
    }
}

pub fn save(state: &AppState) {
    let path = paths::state_file();
    let tmp = path.with_extension("json.tmp");
    if let Ok(text) = serde_json::to_string_pretty(state) {
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}
