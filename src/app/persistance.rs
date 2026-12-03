use std::fs;
use std::path::PathBuf;

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::services::traits::CityRecord;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SavedPrefs {
    pub favorites: Vec<CityRecord>,
    pub use_fahrenheit: bool,
    pub use_mph: bool,
    pub show_orrery_labels: bool,
    pub selected_city: Option<CityRecord>,
    pub custom_coords: Option<(f64, f64)>,
}

impl SavedPrefs {
    fn state_file_path() -> Option<PathBuf> {
        let proj = ProjectDirs::from("com", "helios", "Helios")?;
        Some(proj.data_dir().join("prefs.json"))
    }

    pub fn load() -> Self {
        let fallback = Self {
            show_orrery_labels: true,
            ..Self::default()
        };
        let Some(path) = Self::state_file_path() else {
            return fallback;
        };
        let Ok(raw) = fs::read_to_string(&path) else {
            return fallback;
        };
        serde_json::from_str::<Self>(&raw).unwrap_or(fallback)
    }

    pub fn save(&self) {
        let Some(path) = Self::state_file_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }
}