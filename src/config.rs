use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AppTheme {
    #[default]
    PorcelainLight,
    GlacialDark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AppLang {
    #[default]
    Ar,
    En,
}

impl AppLang {
    #[allow(dead_code)]
    pub fn label(&self) -> &'static str {
        match self {
            Self::Ar => "العربية",
            Self::En => "English",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SmartCollection {
    pub name: String,
    pub query: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    /// Active UI language (Arabic or English).
    #[serde(default)]
    pub lang: AppLang,
    /// Active visual theme (Porcelain Frost light Mica or Glacial Ice Prism dark).
    #[serde(default)]
    pub theme: AppTheme,
    /// Custom folders/drives to index. Empty means auto-detect all fixed local drives.
    pub indexed_roots: Vec<String>,
    /// Case-insensitive path substrings to skip during standard walking.
    pub exclusions: Vec<String>,
    /// Default startup mode: true = Mini Glacial Ice Prism, false = Full Workspace.
    pub start_in_mini_mode: bool,
    /// Glass translucency (0.45 = ultra transparent, 0.95 = deep frosted).
    pub glass_opacity: f32,
    /// Show right-hand preview inspector in Full mode.
    pub show_preview_in_full: bool,
    /// Show crisp image/video/file thumbnails inline in list rows.
    pub show_thumbnails_in_list: bool,
    /// Start BlinkFind automatically when Windows starts.
    pub start_with_windows: bool,
    /// Include Windows Settings & Installed Apps in search results.
    pub search_system_and_settings: bool,
    /// Include inline math calculator in search bar.
    pub enable_calculator: bool,
    /// Global hotkey display label.
    pub hotkey_label: String,
    /// Maximum results kept sorted for UI display.
    pub max_results: usize,
    /// Pinned favorite file/folder paths shown for instant access.
    #[serde(default)]
    pub pinned_paths: Vec<String>,
    /// Recent search queries (up to 8).
    #[serde(default)]
    pub recent_queries: Vec<String>,
    /// Enable lightweight clipboard history monitoring.
    #[serde(default = "default_true")]
    pub enable_clipboard_history: bool,
    /// Enable lightweight offline local document description/content index (Documents, Desktop, Downloads).
    #[serde(default = "default_true")]
    pub enable_local_doc_index: bool,
    /// Hide BlinkFind automatically when clicking outside the window.
    #[serde(default)]
    pub auto_hide_on_blur: bool,
    /// Register "Search here with BlinkFind" in Windows Explorer folder context menu.
    #[serde(default)]
    pub explorer_context_menu: bool,
    /// Remembered floating window position `[x, y]`.
    #[serde(default)]
    pub window_pos: Option<[f32; 2]>,
    /// Remembered Mini window size `[w, h]`.
    #[serde(default)]
    pub mini_size: Option<[f32; 2]>,
    /// Remembered Full window size `[w, h]`.
    #[serde(default)]
    pub full_size: Option<[f32; 2]>,
    /// Check GitHub Releases automatically for app updates (disabled automatically on Microsoft Store builds).
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    /// User-saved smart search collections shown in Full Mode sidebar.
    #[serde(default = "default_smart_collections")]
    pub smart_collections: Vec<SmartCollection>,
}

fn default_true() -> bool {
    true
}

fn default_smart_collections() -> Vec<SmartCollection> {
    vec![
        SmartCollection {
            name: "فيديوهات كبيرة".into(),
            query: "type:video size:>100mb".into(),
        },
        SmartCollection {
            name: "ملفات اليوم".into(),
            query: "dm:today".into(),
        },
        SmartCollection {
            name: "PDF & Docs".into(),
            query: "ext:pdf,docx,xlsx".into(),
        },
    ]
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            lang: AppLang::Ar,
            theme: AppTheme::PorcelainLight,
            indexed_roots: Vec::new(),
            exclusions: Vec::new(),
            start_in_mini_mode: true,
            glass_opacity: 0.84,
            show_preview_in_full: true,
            show_thumbnails_in_list: true,
            start_with_windows: false,
            search_system_and_settings: true,
            enable_calculator: true,
            hotkey_label: "Alt+Space".into(),
            max_results: 3000,
            pinned_paths: Vec::new(),
            recent_queries: Vec::new(),
            enable_clipboard_history: true,
            enable_local_doc_index: true,
            auto_hide_on_blur: false,
            explorer_context_menu: false,
            auto_check_updates: true,
            window_pos: None,
            mini_size: None,
            full_size: None,
            smart_collections: default_smart_collections(),
        }
    }
}

impl AppConfig {
    pub fn config_dir() -> PathBuf {
        if let Some(proj) = ProjectDirs::from("dev", "BlinkFind", "BlinkFind") {
            let dir = proj.config_dir().to_path_buf();
            let _ = std::fs::create_dir_all(&dir);
            return dir;
        }
        PathBuf::from(".")
    }

    pub fn cache_dir() -> PathBuf {
        if let Some(proj) = ProjectDirs::from("dev", "BlinkFind", "BlinkFind") {
            let dir = proj.cache_dir().to_path_buf();
            let _ = std::fs::create_dir_all(&dir);
            return dir;
        }
        PathBuf::from(".")
    }

    pub fn config_path() -> PathBuf {
        Self::config_dir().join("config.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(cfg) = serde_json::from_str::<Self>(&raw) {
                return cfg;
            }
        }
        let cfg = Self::default();
        let _ = cfg.save();
        cfg
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        std::fs::write(path, json)
    }
}
