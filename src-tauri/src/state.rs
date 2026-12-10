use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

pub const AUTO_DELAY_PRESETS: [u64; 3] = [800, 1200, 1800];
pub const FONT_SIZE_PRESETS: [u32; 5] = [14, 16, 19, 22, 26];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppState {
    pub lang: String,
    pub auto_append: bool,
    pub auto_delay_ms: u64,
    pub keep_open: bool,
    pub sentence_case: bool,
    pub compact_mode: bool,
    pub font_size: u32,
    pub normal_size: [u32; 2],
    pub compact_size: [u32; 2],
    pub history: Vec<String>,
    pub snippets: Vec<String>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            lang: "es".to_string(),
            auto_append: true,
            auto_delay_ms: 1200,
            keep_open: true,
            sentence_case: true,
            compact_mode: false,
            font_size: 16,
            normal_size: [860, 480],
            compact_size: [680, 325],
            history: Vec::new(),
            snippets: Vec::new(),
        }
    }
}

impl AppState {
    pub fn sanitize(&mut self) {
        if self.lang != "es" && self.lang != "en" {
            self.lang = "es".to_string();
        }
        if !AUTO_DELAY_PRESETS.contains(&self.auto_delay_ms) {
            self.auto_delay_ms = 1200;
        }
        if !FONT_SIZE_PRESETS.contains(&self.font_size) {
            self.font_size = 16;
        }
        self.normal_size[0] = self.normal_size[0].clamp(520, 2400);
        self.normal_size[1] = self.normal_size[1].clamp(300, 1400);
        self.compact_size[0] = self.compact_size[0].clamp(480, 1800);
        self.compact_size[1] = self.compact_size[1].clamp(260, 900);
        self.history.truncate(10);
        self.snippets.truncate(20);
    }
}

pub fn state_file_path() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("LapizTexto").join("state.json")
}

pub fn load_state() -> AppState {
    let path = state_file_path();
    let mut state = fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str::<AppState>(&raw).ok())
        .unwrap_or_default();
    state.sanitize();
    state
}

pub fn save_state(mut state: AppState) -> Result<(), String> {
    state.sanitize();
    let path = state_file_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("No se pudo crear carpeta de estado: {e}"))?;
    }
    let json = serde_json::to_string_pretty(&state)
        .map_err(|e| format!("Error serializando estado: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("No se pudo guardar estado: {e}"))
}
