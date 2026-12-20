use crate::config::AppConfig;
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const MAX_CLIPBOARD_ITEMS: usize = 40;
const MAX_ITEM_CHARS: usize = 2000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipEntry {
    pub text: String,
    pub preview: String,
    pub timestamp: String,
}

pub struct ClipboardHistory {
    entries: Arc<Mutex<Vec<ClipEntry>>>,
    enabled: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl ClipboardHistory {
    pub fn start(enabled: bool) -> Self {
        let initial = load_persisted();
        let entries = Arc::new(Mutex::new(initial));
        let enabled_flag = Arc::new(AtomicBool::new(enabled));
        let stop = Arc::new(AtomicBool::new(false));

        let entries_bg = entries.clone();
        let enabled_bg = enabled_flag.clone();
        let stop_bg = stop.clone();

        thread::Builder::new()
            .name("blinkfind-clipboard".into())
            .spawn(move || {
                let mut last_seen = String::new();
                if let Ok(guard) = entries_bg.lock() {
                    if let Some(first) = guard.first() {
                        last_seen = first.text.clone();
                    }
                }

                let mut cb = arboard::Clipboard::new().ok();
                while !stop_bg.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(850));
                    if !enabled_bg.load(Ordering::Relaxed) {
                        continue;
                    }
                    if cb.is_none() {
                        cb = arboard::Clipboard::new().ok();
                    }
                    let Some(ref mut clip) = cb else {
                        continue;
                    };
                    if let Ok(text) = clip.get_text() {
                        let trimmed = text.trim();
                        if trimmed.is_empty() || trimmed == last_seen {
                            continue;
                        }
                        let clipped: String = if text.chars().count() > MAX_ITEM_CHARS {
                            text.chars().take(MAX_ITEM_CHARS).collect()
                        } else {
                            text.clone()
                        };
                        last_seen = trimmed.to_string();

                        let one_line = trimmed
                            .lines()
                            .map(str::trim)
                            .filter(|l| !l.is_empty())
                            .take(2)
                            .collect::<Vec<_>>()
                            .join(" ");
                        let preview: String = if one_line.chars().count() > 96 {
                            format!("{}…", one_line.chars().take(95).collect::<String>())
                        } else {
                            one_line
                        };
                        let ts = Local::now().format("%H:%M").to_string();

                        let snapshot = {
                            let Ok(mut list) = entries_bg.lock() else {
                                continue;
                            };
                            list.retain(|e| e.text != clipped);
                            list.insert(
                                0,
                                ClipEntry {
                                    text: clipped,
                                    preview,
                                    timestamp: ts,
                                },
                            );
                            if list.len() > MAX_CLIPBOARD_ITEMS {
                                list.truncate(MAX_CLIPBOARD_ITEMS);
                            }
                            list.clone()
                        };
                        save_persisted(&snapshot);
                    }
                }
            })
            .ok();

        Self {
            entries,
            enabled: enabled_flag,
            stop,
        }
    }

    pub fn new_static(initial: Vec<ClipEntry>) -> Self {
        Self {
            entries: Arc::new(Mutex::new(initial)),
            enabled: Arc::new(AtomicBool::new(false)),
            stop: Arc::new(AtomicBool::new(true)),
        }
    }

    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> Vec<ClipEntry> {
        self.entries
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn clear(&self) {
        if let Ok(mut g) = self.entries.lock() {
            g.clear();
            save_persisted(&g);
        }
    }
}

impl Drop for ClipboardHistory {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn history_path() -> PathBuf {
    AppConfig::config_dir().join("clipboard_history.json")
}

fn load_persisted() -> Vec<ClipEntry> {
    if let Ok(raw) = std::fs::read_to_string(history_path()) {
        if let Ok(list) = serde_json::from_str::<Vec<ClipEntry>>(&raw) {
            return list;
        }
    }
    Vec::new()
}

fn save_persisted(list: &[ClipEntry]) {
    if let Ok(json) = serde_json::to_string(list) {
        let _ = std::fs::write(history_path(), json);
    }
}
