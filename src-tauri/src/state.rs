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
    pub live_mode: bool,
    pub auto_show_stylus: bool,
    pub auto_hide_outside: bool,
    pub ghost_idle: bool,
    pub hide_from_capture: bool,
    pub bg_opacity: u8, // 0 (totalmente transparente) .. 100 (sólido)
    pub dock_mode: String, // "cursor" | "bottom"
    pub keep_open: bool,
    pub sentence_case: bool,
    pub expanded_mode: bool,
    pub font_size: u32,
    pub bar_size: [u32; 2],
    pub expanded_size: [u32; 2],
    pub last_pos: Option<[i32; 2]>,
    pub history: Vec<String>,
    pub snippets: Vec<String>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            lang: "es".to_string(),
            auto_append: true,
            auto_delay_ms: 1200,
            live_mode: true,
            auto_show_stylus: true,
            auto_hide_outside: true,
            ghost_idle: true,
            hide_from_capture: true,
            bg_opacity: 20,
            dock_mode: "cursor".to_string(),
            keep_open: true,
            sentence_case: true,
            expanded_mode: false,
            font_size: 16,
            bar_size: [680, 275],
            expanded_size: [760, 410],
            last_pos: None,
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
        if self.dock_mode != "cursor" && self.dock_mode != "bottom" {
            self.dock_mode = "cursor".to_string();
        }
        self.bg_opacity = self.bg_opacity.min(100);
        self.bar_size[0] = self.bar_size[0].clamp(500, 1800);
        self.bar_size[1] = self.bar_size[1].clamp(235, 520);
        self.expanded_size[0] = self.expanded_size[0].clamp(560, 2200);
        self.expanded_size[1] = self.expanded_size[1].clamp(370, 1000);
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
        fs::create_dir_all(parent)
            .map_err(|e| format!("No se pudo crear carpeta de estado: {e}"))?;
    }
    let json = serde_json::to_string_pretty(&state)
        .map_err(|e| format!("Error serializando estado: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("No se pudo guardar estado: {e}"))
}
