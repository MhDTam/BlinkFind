use crate::catalog::{build_catalog, AppCommandId, CatalogAction, CatalogItem, CatalogKind};
use crate::cleaner::{
    build_duplicates_ai_report, compute_drive_summaries, compute_folder_sizes_for_drive,
    export_duplicates_ai_report, find_largest_files, DriveSizeEntry, DuplicateCategory,
    DuplicateScanResult, DuplicateScanner, FolderSizeEntry, LargeFileItem,
};
use crate::clipboard::ClipboardHistory;
use crate::config::{AppConfig, AppLang, AppTheme, SmartCollection};
use crate::content_search::extract_matching_snippet;
use crate::i18n::{contains_arabic, kind_label, scope_label, shape_rtl, sort_label, t};
use crate::index::{cache, FileKind, IndexController, IndexMode, IndexStore};
use crate::platform::{
    apply_windows_frameless_clean, compress_files_to_zip, copy_to_clipboard, format_size,
    format_timestamp, install_desktop_and_start_shortcuts, launch_exe, load_frosted_wallpaper_rgba,
    move_to_recycle_bin, open_in_terminal, open_target, parse_hotkey_string, pick_folder_dialog,
    reveal_in_explorer, set_explorer_context_menu, set_start_with_windows, show_file_properties,
    start_native_file_drag, take_pending_open_path, trim_working_set,
};
use crate::query::{SearchHit, SearchScope, SearchWorker, SortField};
use crate::semantic::SemanticController;
use crate::thumbnails::{read_media_metadata, read_text_preview, MediaMetadata, ThumbnailCache};
use crate::updater::{is_msix_packaged, UpdateStatus, UpdaterController, CURRENT_VERSION};
use crate::ui::theme::{
    apply_glacial_style, bold_font, ease_out_cubic, glass_slider_dir, install_system_fonts,
    lerp_color, medium_font, paint_cyan_pill_glow, paint_file_badge, paint_glacial_prism_frame,
    paint_icon_appearance, paint_icon_catalog, paint_icon_close, paint_icon_database,
    paint_icon_expand, paint_icon_gear, paint_icon_grid, paint_icon_list, paint_icon_search_nav,
    paint_icon_sliders, paint_icon_star, paint_icon_system, paint_keycap, paint_radar_pupil_logo,
    paint_search_magnifier, paint_win_control, smooth_damp, soft_toggle_switch_dir,
    GlacialPalette, SpringState, SHADOW_MARGIN,
};
use crate::{APP_ICON_ICO_BYTES, APP_ICON_PNG_BYTES};
use eframe::egui;
use egui::{
    pos2, vec2, Align, Color32, CornerRadius, FontId, Id, Key, Layout, Margin, Modifiers, Rect,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, ViewportCommand,
};
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

const MINI_WIDTH_LIGHT: f32 = 620.0;
const MINI_WIDTH_DARK: f32 = 620.0;
const MINI_MAX_RESULTS: usize = 8;
const MINI_COMPACT_H: f32 = 196.0;
const FULL_SIZE: [f32; 2] = [1180.0, 748.0];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    List,
    MediaGrid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveOverlay {
    None,
    Settings,
    Cleaner,
    Clipboard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CleanerTab {
    Largest,
    Folders,
    Duplicates,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    All,
    Appearance,
    Search,
    System,
    Index,
}

struct TrayBundle {
    _tray: TrayIcon,
    id_show_mini: String,
    id_show_full: String,
    id_rebuild: String,
    id_quit: String,
}

pub struct BlinkFindApp {
    config: AppConfig,
    is_full_mode: bool,
    is_maximized: bool,
    view_mode: ViewMode,
    active_overlay: ActiveOverlay,
    quick_look_open: bool,
    cleaner_tab: CleanerTab,
    cleaner_tab_anim_t: f32,
    cleaner_view_started_at: f64,
    cleaner_largest_cat: u8,
    cleaner_largest_drive: Option<String>,
    largest_files: Vec<LargeFileItem>,
    cleaner_folder_cache: HashMap<String, Vec<FolderSizeEntry>>,
    folder_sizes: Vec<FolderSizeEntry>,
    cleaner_drive_summaries: Vec<DriveSizeEntry>,
    cleaner_selected_drive: Option<String>,
    cleaner_confirm_trash: Option<(String, bool)>, // (path, is_dir)
    dup_min_size_bytes: u64,
    dup_drive_filter: Option<String>,
    dup_skip_system: bool,
    dup_category_filter: u8, // 0=All, 1=UserSafe, 2=DevCache, 3=SystemGame
    dup_sort_mode: u8,       // 0=Wasted, 1=Size, 2=Copies, 3=Name
    dup_expanded_hashes: HashSet<String>,
    dup_full_hashes: HashSet<String>,
    dup_confirm_bulk: Option<(Vec<String>, u64, String)>, // (paths, wasted_bytes, desc)
    dup_scanner: DuplicateScanner,
    dup_result: Option<DuplicateScanResult>,
    clipboard_history: ClipboardHistory,
    demo_mode: bool,
    clipboard_filter: String,
    settings_search: String,
    settings_tab: SettingsTab,
    settings_index_dirty: bool,
    new_root_input: String,
    new_excl_input: String,

    // Multi-select & Bulk Rename state
    selected_rows: HashSet<usize>,
    last_clicked_row: Option<usize>,
    bulk_rename_open: bool,
    bulk_find: String,
    bulk_replace: String,
    bulk_prefix: String,
    bulk_suffix: String,
    bulk_add_numbering: bool,
    last_rename_undo: Vec<(String, String)>,

    // Smart Collections save dialog
    save_col_open: bool,
    save_col_name: String,

    // Custom hotkey input
    hotkey_input: String,

    // Soft spring & ease-out animation states
    anim_sort_x_sp: SpringState,
    anim_sort_w_sp: SpringState,
    anim_sort_init: bool,
    anim_win_h_sp: SpringState,
    last_sent_win_h: f32,
    anim_settings_open: f32,
    anim_results_fade: f32,
    is_animating: bool,

    // Search & Index state
    query: String,
    scope: SearchScope,
    drive_filter: Option<String>,
    sort_field: SortField,
    sort_desc: bool,
    regex_mode: bool,

    store: Arc<IndexStore>,
    catalog: Arc<Vec<CatalogItem>>,
    drives: Vec<String>,
    kind_counts: [usize; FileKind::COUNT],
    index_mode: IndexMode,
    indexing: bool,
    status_text: String,

    hits: Vec<SearchHit>,
    doc_snippets: HashMap<usize, String>,
    total_matches: usize,
    last_elapsed_ms: f64,
    selected_row: usize,
    needs_search: bool,
    focus_search_box: bool,
    toast_message: Option<(String, std::time::Instant)>,

    // Preview text / media metadata / content snippet cache
    preview_text_path: String,
    preview_text_content: Option<String>,
    media_meta_path: String,
    media_meta: MediaMetadata,
    snippet_cache_key: String,
    snippet_cache_val: Option<String>,

    // Background services
    indexer: IndexController,
    searcher: SearchWorker,
    semantic: SemanticController,
    thumbs: ThumbnailCache,

    // Native Windows hooks & Mica blurred wallpaper texture (~129 KB)
    wallpaper_tex: Option<egui::TextureHandle>,
    glass_applied: bool,
    window_visible: bool,
    had_focus: bool,
    last_saved_pos: Option<[f32; 2]>,
    last_saved_size: Option<[f32; 2]>,
    last_window_save: std::time::Instant,
    managed_by_daemon: bool,
    updater: UpdaterController,
    hotkey_manager: Option<GlobalHotKeyManager>,
    active_hotkey: Option<HotKey>,
    hotkey_id: Option<u32>,
    tray: Option<TrayBundle>,
}

impl BlinkFindApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        initial_path: Option<String>,
        managed_by_daemon: bool,
        force_full: Option<bool>,
        start_rebuild: bool,
        demo_mode: bool,
    ) -> Self {
        install_system_fonts(&cc.egui_ctx);
        let mut config = AppConfig::load();
        apply_glacial_style(&cc.egui_ctx, config.theme, config.glass_opacity);

        let demo = if demo_mode {
            Some(crate::demo::build_demo_dataset())
        } else {
            None
        };

        let catalog = Arc::new(build_catalog());
        let mut indexer = IndexController::new();
        if !demo_mode {
            if start_rebuild {
                indexer.rebuild(config.clone());
            } else {
                indexer.start_initial_load(config.clone());
            }
        }

        let searcher = SearchWorker::new();
        let mut semantic = SemanticController::new();
        if !demo_mode && config.enable_local_doc_index {
            semantic.start_sync(config.clone());
        }
        let thumbs = ThumbnailCache::new(96);
        let clipboard_history = if let Some(ref d) = demo {
            ClipboardHistory::new_static(d.clipboard.clone())
        } else {
            ClipboardHistory::start(config.enable_clipboard_history)
        };
        let dup_scanner = DuplicateScanner::new();
        let updater = UpdaterController::new();
        if !demo_mode && config.auto_check_updates && !is_msix_packaged() {
            // Delay check 4s so cold startup stays instant (~97 ms)
            updater.check_in_background(4);
        }
        if let Some(ref d) = demo {
            config.recent_queries = d.recent_queries.clone();
        }

        // When running under the lightweight resident daemon, the daemon owns the tray icon & global hotkey!
        let (hotkey_manager, active_hotkey, hotkey_id, tray) = if managed_by_daemon {
            (None, None, None, None)
        } else {
            let desired_hk = parse_hotkey_string(&config.hotkey_label)
                .or_else(|| parse_hotkey_string("Alt+Space"));
            let (hm, ahk, hid) = match GlobalHotKeyManager::new() {
                Ok(mgr) => {
                    if let Some(hk) = desired_hk {
                        if mgr.register(hk).is_ok() {
                            (Some(mgr), Some(hk), Some(hk.id()))
                        } else {
                            (Some(mgr), None, None)
                        }
                    } else {
                        (Some(mgr), None, None)
                    }
                }
                Err(_) => (None, None, None),
            };
            (hm, ahk, hid, create_system_tray())
        };
        let is_full_mode = match force_full {
            Some(f) => f,
            None => !config.start_in_mini_mode || initial_path.is_some(),
        };

        let wallpaper_tex = load_frosted_wallpaper_rgba().map(|(w, h, rgba)| {
            let ci = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
            cc.egui_ctx.load_texture(
                "blinkfind_mica_wallpaper",
                ci,
                egui::TextureOptions::LINEAR,
            )
        });

        let initial_query = initial_path
            .map(|p| format!("path:{} ", p.trim_end_matches('\\')))
            .unwrap_or_default();
        let needs_search = !initial_query.is_empty();
        let hotkey_input = config.hotkey_label.clone();

        let mut app = Self {
            config,
            is_full_mode,
            is_maximized: false,
            view_mode: ViewMode::List,
            active_overlay: ActiveOverlay::None,
            quick_look_open: false,
            cleaner_tab: CleanerTab::Largest,
            cleaner_tab_anim_t: 0.0,
            cleaner_view_started_at: -10.0,
            cleaner_largest_cat: 0,
            cleaner_largest_drive: None,
            largest_files: demo.as_ref().map(|d| d.largest_files.clone()).unwrap_or_default(),
            cleaner_folder_cache: demo.as_ref().map(|d| d.folder_cache.clone()).unwrap_or_default(),
            folder_sizes: Vec::new(),
            cleaner_drive_summaries: demo.as_ref().map(|d| d.drive_summaries.clone()).unwrap_or_default(),
            cleaner_selected_drive: None,
            cleaner_confirm_trash: None,
            dup_min_size_bytes: if demo_mode { 100 * 1024 * 1024 } else { 1024 * 1024 },
            dup_drive_filter: None,
            dup_skip_system: true,
            dup_category_filter: 0,
            dup_sort_mode: 0,
            dup_expanded_hashes: demo.as_ref().map(|d| d.dup_expanded.clone()).unwrap_or_default(),
            dup_full_hashes: HashSet::new(),
            dup_confirm_bulk: None,
            dup_scanner,
            dup_result: demo.as_ref().map(|d| d.dup_result.clone()),
            clipboard_history,
            demo_mode,
            clipboard_filter: String::new(),
            settings_search: String::new(),
            settings_tab: SettingsTab::All,
            settings_index_dirty: false,
            new_root_input: String::new(),
            new_excl_input: String::new(),
            selected_rows: HashSet::new(),
            last_clicked_row: None,
            bulk_rename_open: false,
            bulk_find: String::new(),
            bulk_replace: String::new(),
            bulk_prefix: String::new(),
            bulk_suffix: String::new(),
            bulk_add_numbering: false,
            last_rename_undo: Vec::new(),
            save_col_open: false,
            save_col_name: String::new(),
            hotkey_input,
            anim_sort_x_sp: SpringState::new(0.0),
            anim_sort_w_sp: SpringState::new(64.0),
            anim_sort_init: false,
            anim_win_h_sp: SpringState::new(MINI_COMPACT_H),
            last_sent_win_h: MINI_COMPACT_H,
            anim_settings_open: 0.0,
            anim_results_fade: 1.0,
            is_animating: false,
            query: initial_query,
            scope: SearchScope::All,
            drive_filter: None,
            sort_field: SortField::Relevance,
            sort_desc: true,
            regex_mode: false,
            store: Arc::new(IndexStore::default()),
            catalog,
            drives: Vec::new(),
            kind_counts: [0; FileKind::COUNT],
            index_mode: IndexMode::Cached,
            indexing: true,
            status_text: "Loading index...".into(),
            hits: Vec::new(),
            doc_snippets: HashMap::new(),
            total_matches: 0,
            last_elapsed_ms: 0.0,
            selected_row: 0,
            needs_search,
            focus_search_box: true,
            toast_message: None,
            preview_text_path: String::new(),
            preview_text_content: None,
            media_meta_path: String::new(),
            media_meta: MediaMetadata::default(),
            snippet_cache_key: String::new(),
            snippet_cache_val: None,
            indexer,
            searcher,
            semantic,
            thumbs,
            wallpaper_tex,
            glass_applied: false,
            window_visible: true,
            had_focus: false,
            last_saved_pos: None,
            last_saved_size: None,
            last_window_save: std::time::Instant::now(),
            managed_by_daemon,
            updater,
            hotkey_manager,
            active_hotkey,
            hotkey_id,
            tray,
        };
        if let Some(d) = demo {
            app.store = d.store;
            app.drives = d.drives;
            app.kind_counts = d.kind_counts;
            app.indexing = false;
            app.status_text = "Ready".into();
        }
        app
    }

    fn apply_new_hotkey(&mut self, spec: &str) {
        let trimmed = spec.trim();
        let Some(hk) = parse_hotkey_string(trimmed) else {
            self.toast(if self.config.lang == AppLang::Ar {
                "صيغة الاختصار غير صحيحة (مثال: Alt+Space أو Ctrl+Shift+F)"
            } else {
                "Invalid hotkey (e.g. Alt+Space or Ctrl+Shift+F)"
            });
            return;
        };
        if self.managed_by_daemon {
            self.config.hotkey_label = trimmed.to_string();
            self.hotkey_input = self.config.hotkey_label.clone();
            let _ = self.config.save();
            crate::daemon::notify_daemon_reload_hotkey();
            self.toast(if self.config.lang == AppLang::Ar {
                format!("تم تحديث الاختصار: {}", self.config.hotkey_label)
            } else {
                format!("Hotkey updated: {}", self.config.hotkey_label)
            });
            return;
        }
        if let Some(ref mgr) = self.hotkey_manager {
            // Keep the previous hotkey so we can roll back if the new registration fails!
            let prev_hk = self.active_hotkey.take();
            let prev_id = self.hotkey_id.take();
            if let Some(old) = prev_hk {
                let _ = mgr.unregister(old);
            }
            if mgr.register(hk).is_ok() {
                self.active_hotkey = Some(hk);
                self.hotkey_id = Some(hk.id());
                self.config.hotkey_label = trimmed.to_string();
                self.hotkey_input = self.config.hotkey_label.clone();
                let _ = self.config.save();
                self.toast(if self.config.lang == AppLang::Ar {
                    format!("تم تحديث الاختصار: {}", self.config.hotkey_label)
                } else {
                    format!("Hotkey updated: {}", self.config.hotkey_label)
                });
            } else {
                // Restore previous hotkey so user is never left without a global shortcut
                if let Some(old) = prev_hk {
                    if mgr.register(old).is_ok() {
                        self.active_hotkey = Some(old);
                        self.hotkey_id = prev_id;
                    }
                }
                self.toast(if self.config.lang == AppLang::Ar {
                    "الاختصار مستخدم من برنامج آخر — تم الإبقاء على السابق"
                } else {
                    "Hotkey already in use — kept previous shortcut"
                });
            }
        }
    }

    fn active_content_needle(&self) -> Option<String> {
        for tok in self.query.split_whitespace() {
            if let Some(r) = tok.to_lowercase().strip_prefix("content:") {
                if !r.is_empty() {
                    return Some(r.to_string());
                }
            }
        }
        None
    }

    fn selected_file_paths(&self) -> Vec<String> {
        let mut rows: Vec<usize> = if self.selected_rows.is_empty() {
            vec![self.selected_row]
        } else {
            self.selected_rows.iter().copied().collect()
        };
        rows.sort_unstable();
        let mut out = Vec::new();
        for ri in rows {
            if let Some(SearchHit::File { idx }) = self.hits.get(ri) {
                if let Some(e) = self.store.entries().get(*idx) {
                    out.push(self.store.full_path(e));
                }
            }
        }
        out
    }

    fn toast(&mut self, msg: impl Into<String>) {
        self.toast_message = Some((msg.into(), std::time::Instant::now()));
    }

    fn mini_width(&self) -> f32 {
        match self.config.theme {
            AppTheme::PorcelainLight => MINI_WIDTH_LIGHT,
            AppTheme::GlacialDark => MINI_WIDTH_DARK,
        }
    }

    fn mini_row_h(&self, _pal: &GlacialPalette) -> f32 {
        44.0
    }

    fn is_blank_query(&self) -> bool {
        self.query.trim().is_empty()
            && self.scope == SearchScope::All
            && self.drive_filter.is_none()
    }

    /// Computes the exact Spotlight-style target height for Mini Mode (compact search bar when empty,
    /// grows smoothly row-by-row up to 8 results + optional Show all strip).
    fn compute_mini_target_height(&self, pal: &GlacialPalette) -> f32 {
        if self.active_overlay == ActiveOverlay::Settings {
            return 608.0;
        }
        if self.active_overlay != ActiveOverlay::None {
            return 560.0;
        }
        if self.quick_look_open || self.bulk_rename_open {
            return 560.0;
        }
        if self.save_col_open {
            return 280.0;
        }
        if self.is_blank_query() {
            let has_shortcuts =
                !self.config.pinned_paths.is_empty() || !self.config.recent_queries.is_empty();
            return if has_shortcuts { 310.0 } else { MINI_COMPACT_H };
        }
        if self.hits.is_empty() {
            return MINI_COMPACT_H + 54.0;
        }
        let vis = self.hits.len().min(MINI_MAX_RESULTS);
        let sort_h = 44.0;
        let extra_group_h = if self.sort_field == SortField::Type && vis > 0 {
            let mut groups = 0usize;
            let mut prev_k: Option<u8> = None;
            for h in self.hits.iter().take(vis) {
                let gk = match h {
                    SearchHit::Calculator { .. } => 20u8,
                    SearchHit::Catalog { .. } => 21u8,
                    SearchHit::File { idx } => self
                        .store
                        .entries()
                        .get(*idx)
                        .map(|e| e.kind() as u8)
                        .unwrap_or(22u8),
                };
                if prev_k != Some(gk) {
                    groups += 1;
                    prev_k = Some(gk);
                }
            }
            (groups as f32) * 24.0
        } else {
            0.0
        };
        let rows_h = (vis as f32) * self.mini_row_h(pal) + extra_group_h + 4.0;
        let show_all_h = if self.total_matches > MINI_MAX_RESULTS {
            40.0
        } else {
            0.0
        };
        (MINI_COMPACT_H + sort_h + rows_h + show_all_h + 12.0).min(700.0)
    }

    fn mini_size(&self) -> [f32; 2] {
        let pal = GlacialPalette::for_theme(self.config.theme, self.config.glass_opacity);
        [self.mini_width(), self.compute_mini_target_height(&pal)]
    }

    fn set_mode(&mut self, ctx: &egui::Context, full: bool) {
        if self.is_full_mode == full && !self.is_maximized {
            return;
        }
        self.is_full_mode = full;
        self.is_maximized = false;
        self.anim_sort_init = false;
        let size = if full {
            FULL_SIZE
        } else {
            let ms = self.mini_size();
            self.anim_win_h_sp.snap(ms[1]);
            self.last_sent_win_h = ms[1];
            ms
        };
        ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(size[0], size[1])));
        self.focus_search_box = true;
    }

    fn toggle_maximize_or_expand(&mut self, ctx: &egui::Context) {
        if !self.is_full_mode {
            self.set_mode(ctx, true);
        } else {
            self.is_maximized = !self.is_maximized;
            self.anim_sort_init = false;
            ctx.send_viewport_cmd(ViewportCommand::Maximized(self.is_maximized));
        }
    }

    fn trigger_search(&mut self) {
        self.needs_search = false;

        if self.query.trim().is_empty()
            && self.scope == SearchScope::All
            && self.drive_filter.is_none()
        {
            self.hits.clear();
            self.total_matches = 0;
            self.last_elapsed_ms = 0.0;
            self.selected_row = 0;
            return;
        }

        self.searcher.submit(
            self.query.clone(),
            self.scope,
            self.drive_filter.clone(),
            self.sort_field,
            self.sort_desc,
            self.regex_mode,
            self.config.search_system_and_settings,
            self.config.enable_calculator,
            self.config.max_results,
            self.store.clone(),
            self.catalog.clone(),
            self.semantic.index.clone(),
        );
    }

    fn poll_background(&mut self, ctx: &egui::Context) {
        let mut got_index = false;
        while let Ok(upd) = self.indexer.rx.try_recv() {
            if self.demo_mode {
                continue;
            }
            if let (
                crate::index::StoreBacking::Mmap(old_mm),
                crate::index::StoreBacking::Mmap(new_mm),
            ) = (&self.store.backing, &upd.store.backing)
            {
                if old_mm.path() != new_mm.path() {
                    old_mm.mark_delete_on_drop();
                }
            }
            self.store = upd.store;
            self.largest_files.clear();
            self.cleaner_drive_summaries.clear();
            self.cleaner_folder_cache.clear();
            self.index_mode = upd.mode;
            self.drives = upd.drives;
            self.indexing = upd.indexing;
            self.status_text = upd.status_text;
            self.kind_counts = upd.kind_counts;
            got_index = true;
        }
        if got_index
            && (!self.query.trim().is_empty()
                || self.scope != SearchScope::All
                || self.drive_filter.is_some())
        {
            self.needs_search = true;
        }

        while let Ok(resp) = self.searcher.rx.try_recv() {
            let prev_key = self.hits.first().map(|h| match h {
                SearchHit::Calculator { result, .. } => (0u8, 0usize, result.clone()),
                SearchHit::Catalog { item } => (1u8, 0usize, item.title.clone()),
                SearchHit::File { idx } => (2u8, *idx, String::new()),
            });
            let was_empty = self.hits.is_empty();
            self.hits = resp.hits;
            self.doc_snippets = resp.doc_snippets;
            self.total_matches = resp.total_matches;
            self.last_elapsed_ms = resp.elapsed_ms;
            if self.selected_row >= self.hits.len() {
                self.selected_row = 0;
            }
            let next_key = self.hits.first().map(|h| match h {
                SearchHit::Calculator { result, .. } => (0u8, 0usize, result.clone()),
                SearchHit::Catalog { item } => (1u8, 0usize, item.title.clone()),
                SearchHit::File { idx } => (2u8, *idx, String::new()),
            });
            if !self.hits.is_empty() && (was_empty || next_key != prev_key) {
                self.anim_results_fade = 0.0;
            }
            ctx.request_repaint();
        }

        if self.semantic.poll()
            && (!self.query.trim().is_empty() || self.scope != SearchScope::All)
        {
            self.needs_search = true;
        }
        if self.updater.poll() {
            ctx.request_repaint();
            if matches!(self.updater.status, UpdateStatus::Installing) {
                // Exit cleanly so the detached PowerShell swap script replaces & relaunches immediately
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
        if self.thumbs.poll(ctx) {
            ctx.request_repaint();
        }

        while let Ok(dr) = self.dup_scanner.rx.try_recv() {
            if dr.done && self.dup_expanded_hashes.is_empty() {
                if let Some(first) = dr.groups.first() {
                    self.dup_expanded_hashes.insert(first.hash_short.clone());
                }
            }
            self.dup_result = Some(dr);
            ctx.request_repaint();
        }

        // Handle Explorer "Search here with BlinkFind" IPC handoff when already running
        if let Some(dir) = take_pending_open_path() {
            self.window_visible = true;
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            self.query = format!("path:{} ", dir.trim_end_matches('\\'));
            self.active_overlay = ActiveOverlay::None;
            self.needs_search = true;
            self.focus_search_box = true;
        }

        // Persist window position & size smoothly (debounced every 1.2s)
        if !self.is_maximized && self.window_visible {
            let (outer, inner) = ctx.input(|i| (i.viewport().outer_rect, i.viewport().inner_rect));
            let focused = ctx.input(|i| i.viewport().focused).unwrap_or(true);
            if focused {
                self.had_focus = true;
            } else if self.had_focus
                && self.config.auto_hide_on_blur
                && self.active_overlay == ActiveOverlay::None
                && !self.quick_look_open
                && !self.bulk_rename_open
            {
                self.had_focus = false;
                self.window_visible = false;
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            }
            if self.last_window_save.elapsed() >= std::time::Duration::from_millis(1200) {
                let mut dirty_win = false;
                if let Some(or) = outer {
                    let p = [or.min.x, or.min.y];
                    if p[0] >= -50.0 && p[1] >= -50.0 && self.last_saved_pos != Some(p) {
                        self.last_saved_pos = Some(p);
                        self.config.window_pos = Some(p);
                        dirty_win = true;
                    }
                }
                if let Some(ir) = inner {
                    let sz = [ir.width(), ir.height()];
                    if self.is_full_mode
                        && sz[0] >= 800.0
                        && sz[1] >= 500.0
                        && self.last_saved_size != Some(sz)
                    {
                        self.last_saved_size = Some(sz);
                        self.config.full_size = Some(sz);
                        dirty_win = true;
                    }
                }
                if dirty_win {
                    self.last_window_save = std::time::Instant::now();
                    let _ = self.config.save();
                }
            }
        }

        if let Some(hk_id) = self.hotkey_id {
            while let Ok(ev) = GlobalHotKeyEvent::receiver().try_recv() {
                if ev.id == hk_id && ev.state == global_hotkey::HotKeyState::Pressed {
                    self.window_visible = !self.window_visible;
                    ctx.send_viewport_cmd(ViewportCommand::Visible(self.window_visible));
                    if self.window_visible {
                        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                        ctx.send_viewport_cmd(ViewportCommand::Focus);
                        self.focus_search_box = true;
                    }
                }
            }
        }

        let mut tray_action: Option<u8> = None;
        if let Some(ref tray) = self.tray {
            while let Ok(ev) = MenuEvent::receiver().try_recv() {
                let id = ev.id.0.as_str();
                if id == tray.id_show_mini {
                    tray_action = Some(1);
                } else if id == tray.id_show_full {
                    tray_action = Some(2);
                } else if id == tray.id_rebuild {
                    tray_action = Some(3);
                } else if id == tray.id_quit {
                    tray_action = Some(4);
                }
            }
        }
        match tray_action {
            Some(1) => {
                self.window_visible = true;
                ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(ViewportCommand::Focus);
                self.set_mode(ctx, false);
            }
            Some(2) => {
                self.window_visible = true;
                ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(ViewportCommand::Focus);
                self.set_mode(ctx, true);
            }
            Some(3) => {
                self.indexer.rebuild(self.config.clone());
                self.toast("Rebuilding file index...");
            }
            Some(4) => {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            _ => {}
        }

        if let Some((_, ts)) = &self.toast_message {
            if ts.elapsed().as_secs_f32() > 2.8 {
                self.toast_message = None;
            }
        }

        if self.needs_search {
            self.trigger_search();
        }
    }

    fn record_recent_query(&mut self) {
        let q = self.query.trim().to_string();
        if q.len() < 2 || q.starts_with('=') {
            return;
        }
        self.config.recent_queries.retain(|x| !x.eq_ignore_ascii_case(&q));
        self.config.recent_queries.insert(0, q);
        if self.config.recent_queries.len() > 6 {
            self.config.recent_queries.truncate(6);
        }
        let _ = self.config.save();
    }

    fn toggle_pin_path(&mut self, path: &str) {
        if let Some(pos) = self
            .config
            .pinned_paths
            .iter()
            .position(|p| p.eq_ignore_ascii_case(path))
        {
            self.config.pinned_paths.remove(pos);
            self.toast(if self.config.lang == AppLang::Ar {
                "تم إلغاء التثبيت"
            } else {
                "Removed from Pinned"
            });
        } else {
            self.config.pinned_paths.insert(0, path.to_string());
            if self.config.pinned_paths.len() > 12 {
                self.config.pinned_paths.truncate(12);
            }
            self.toast(if self.config.lang == AppLang::Ar {
                "تم التثبيت في المفضلة"
            } else {
                "Pinned to Favorites"
            });
        }
        let _ = self.config.save();
    }

    fn load_folders_cached(&mut self, drive: &str) {
        if let Some(cached) = self.cleaner_folder_cache.get(drive) {
            self.folder_sizes = cached.clone();
        } else {
            let computed = compute_folder_sizes_for_drive(&self.store, Some(drive), 100);
            self.cleaner_folder_cache.insert(drive.to_string(), computed.clone());
            self.folder_sizes = computed;
        }
    }

    fn open_cleaner(&mut self, tab: CleanerTab) {
        self.active_overlay = ActiveOverlay::Cleaner;
        self.cleaner_tab = tab;
        self.cleaner_confirm_trash = None;
        if self.demo_mode {
            if tab == CleanerTab::Folders {
                if let Some(d) = self.cleaner_selected_drive.clone() {
                    self.folder_sizes = self.cleaner_folder_cache.get(&d).cloned().unwrap_or_default();
                }
            }
            return;
        }
        if self.largest_files.is_empty() {
            self.largest_files = find_largest_files(&self.store, 250);
        }
        if self.cleaner_drive_summaries.is_empty() {
            self.cleaner_drive_summaries = compute_drive_summaries(&self.store);
        }
        if tab == CleanerTab::Folders {
            if let Some(d) = self.cleaner_selected_drive.clone() {
                self.load_folders_cached(&d);
            }
        }
        if tab == CleanerTab::Duplicates && self.dup_result.is_none() {
            self.dup_scanner.start_scan(self.store.clone(), self.dup_min_size_bytes, self.dup_drive_filter.clone(), self.dup_skip_system);
        }
    }

    fn execute_hit(&mut self, ctx: &egui::Context, idx: usize, reveal: bool) {
        let Some(hit) = self.hits.get(idx).cloned() else {
            return;
        };
        match hit {
            SearchHit::Calculator { result, .. } => {
                if copy_to_clipboard(&result) {
                    self.toast(format!("Copied {}", result));
                }
            }
            SearchHit::Catalog { item } => match item.action {
                CatalogAction::OpenUri(uri) => {
                    self.record_recent_query();
                    open_target(&uri);
                    self.toast(format!("Opened {}", item.title));
                }
                CatalogAction::LaunchExe { program, args } => {
                    self.record_recent_query();
                    launch_exe(&program, &args);
                    self.toast(format!("Launched {}", item.title));
                }
                CatalogAction::OpenPath(path) => {
                    self.record_recent_query();
                    if reveal {
                        reveal_in_explorer(&path);
                    } else {
                        open_target(&path);
                    }
                }
                CatalogAction::AppCommand(cmd) => self.run_app_command(ctx, cmd),
            },
            SearchHit::File { idx: file_idx } => {
                if let Some(entry) = self.store.entries().get(file_idx) {
                    let full = self.store.full_path(entry);
                    self.record_recent_query();
                    if reveal {
                        reveal_in_explorer(&full);
                    } else {
                        open_target(&full);
                    }
                }
            }
        }
    }

    fn run_app_command(&mut self, ctx: &egui::Context, cmd: AppCommandId) {
        match cmd {
            AppCommandId::SwitchMiniMode => {
                self.active_overlay = ActiveOverlay::None;
                self.set_mode(ctx, false);
            }
            AppCommandId::SwitchFullMode => {
                self.active_overlay = ActiveOverlay::None;
                self.set_mode(ctx, true);
            }
            AppCommandId::ToggleViewGrid => {
                self.view_mode = match self.view_mode {
                    ViewMode::List => ViewMode::MediaGrid,
                    ViewMode::MediaGrid => ViewMode::List,
                };
                if !self.is_full_mode && self.view_mode == ViewMode::MediaGrid {
                    self.set_mode(ctx, true);
                }
            }
            AppCommandId::TogglePreviewPane => {
                self.config.show_preview_in_full = !self.config.show_preview_in_full;
                let _ = self.config.save();
            }
            AppCommandId::OpenBlinkSettings => {
                self.active_overlay = ActiveOverlay::Settings;
            }
            AppCommandId::OpenStorageCleaner => {
                self.open_cleaner(CleanerTab::Largest);
            }
            AppCommandId::OpenClipboardHistory => {
                self.active_overlay = ActiveOverlay::Clipboard;
            }
            AppCommandId::InstallShortcuts => {
                match install_desktop_and_start_shortcuts(APP_ICON_ICO_BYTES) {
                    Ok(msg) => self.toast(msg),
                    Err(e) => self.toast(e),
                }
            }
            AppCommandId::RebuildIndex => {
                self.indexer.rebuild(self.config.clone());
                self.toast("Rebuilding index across drives...");
            }
            AppCommandId::ClearCache => {
                self.store.mark_mmap_delete_on_drop();
                self.store = Arc::new(IndexStore::default());
                let _ = cache::clear_cache();
                self.indexer.rebuild(self.config.clone());
                self.toast("Cache cleared — rescanning...");
            }
            AppCommandId::ToggleStartup => {
                let next = !self.config.start_with_windows;
                match set_start_with_windows(next) {
                    Ok(()) => {
                        self.config.start_with_windows = next;
                        let _ = self.config.save();
                        self.toast(if next {
                            "Enabled Start with Windows"
                        } else {
                            "Disabled Start with Windows"
                        });
                    }
                    Err(e) => self.toast(format!("Startup error: {}", e)),
                }
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.active_overlay != ActiveOverlay::None {
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.active_overlay = ActiveOverlay::None;
                self.focus_search_box = true;
            }
            return;
        }

        let (down, up, enter, ctrl_enter, ctrl_c, ctrl_a, ctrl_e, ctrl_space, ctrl_shift_v, tab, esc, plain_space) =
            ctx.input(|i| {
                (
                    i.key_pressed(Key::ArrowDown),
                    i.key_pressed(Key::ArrowUp),
                    i.key_pressed(Key::Enter) && !i.modifiers.ctrl,
                    i.key_pressed(Key::Enter) && i.modifiers.ctrl,
                    i.key_pressed(Key::C) && i.modifiers.ctrl && !i.modifiers.shift,
                    i.key_pressed(Key::A) && i.modifiers.ctrl && !i.modifiers.shift,
                    i.key_pressed(Key::E) && i.modifiers.ctrl,
                    i.key_pressed(Key::Space) && i.modifiers.ctrl,
                    i.key_pressed(Key::V) && i.modifiers.ctrl && i.modifiers.shift,
                    i.key_pressed(Key::Tab) && i.modifiers == Modifiers::NONE,
                    i.key_pressed(Key::Escape),
                    i.key_pressed(Key::Space) && i.modifiers == Modifiers::NONE,
                )
            });

        if self.bulk_rename_open || self.save_col_open {
            if esc {
                self.bulk_rename_open = false;
                self.save_col_open = false;
            }
            return;
        }

        if ctrl_a && !self.hits.is_empty() && !ctx.wants_keyboard_input() {
            self.selected_rows = (0..self.hits.len()).collect();
            return;
        }

        if ctrl_shift_v {
            self.active_overlay = ActiveOverlay::Clipboard;
            return;
        }

        if self.quick_look_open {
            if esc || plain_space || ctrl_space {
                self.quick_look_open = false;
                self.focus_search_box = true;
                return;
            }
            if down && !self.hits.is_empty() {
                self.selected_row = (self.selected_row + 1).min(self.hits.len().saturating_sub(1));
            }
            if up && self.selected_row > 0 {
                self.selected_row -= 1;
            }
            if enter && !self.hits.is_empty() {
                self.quick_look_open = false;
                self.execute_hit(ctx, self.selected_row, false);
            }
            return;
        }

        if (ctrl_space || (plain_space && !ctx.wants_keyboard_input())) && !self.hits.is_empty() {
            if matches!(self.hits.get(self.selected_row), Some(SearchHit::File { .. })) {
                self.quick_look_open = true;
                return;
            }
        }

        if down && !self.hits.is_empty() {
            self.selected_row = (self.selected_row + 1).min(self.hits.len().saturating_sub(1));
        }
        if up && self.selected_row > 0 {
            self.selected_row -= 1;
        }
        if enter && !self.hits.is_empty() {
            self.execute_hit(ctx, self.selected_row, false);
        }
        if ctrl_enter && !self.hits.is_empty() {
            self.execute_hit(ctx, self.selected_row, true);
        }
        if ctrl_e {
            self.set_mode(ctx, !self.is_full_mode);
        }
        if tab && self.is_full_mode {
            self.config.show_preview_in_full = !self.config.show_preview_in_full;
            let _ = self.config.save();
        }
        if ctrl_c && !self.hits.is_empty() {
            if let Some(SearchHit::File { idx }) = self.hits.get(self.selected_row) {
                if let Some(e) = self.store.entries().get(*idx) {
                    if copy_to_clipboard(&self.store.full_path(e)) {
                        self.toast("Copied full path");
                    }
                }
            }
        }
        if esc {
            if !self.selected_rows.is_empty() {
                self.selected_rows.clear();
            } else if !self.query.is_empty()
                || self.scope != SearchScope::All
                || self.drive_filter.is_some()
            {
                self.query.clear();
                self.scope = SearchScope::All;
                self.drive_filter = None;
                self.needs_search = true;
                self.focus_search_box = true;
            } else if self.is_full_mode {
                self.set_mode(ctx, false);
            } else {
                if self.managed_by_daemon {
                    let _ = self.config.save();
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                } else {
                    self.window_visible = false;
                    ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                }
            }
        }
    }

    fn ui_header(&mut self, ui: &mut Ui, ctx: &egui::Context, pal: &GlacialPalette) {
        let lang = self.config.lang;
        let rtl = lang == AppLang::Ar;
        let header_height = 44.0;
        let (rect, resp) = ui.allocate_exact_size(
            vec2(ui.available_width(), header_height),
            Sense::click_and_drag(),
        );
        if resp.drag_started() && !self.is_maximized {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if resp.double_clicked() {
            self.toggle_maximize_or_expand(ctx);
        }

        // Keep native Windows window controls (— □ ×) ALWAYS on the RIGHT, with smooth hover highlight!
        // In Arabic RTL: BlinkFind logo sits on the LEFT; window controls (× farthest right) + nav tabs sit on the RIGHT.
        if rtl {
            let logo_center = pos2(rect.min.x + 17.0, rect.center().y);
            paint_radar_pupil_logo(ui.painter(), logo_center, 31.0, pal.is_light);
            ui.painter().text(
                pos2(rect.min.x + 42.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                "BlinkFind",
                bold_font(16.5),
                pal.text_strong,
            );
        } else {
            let logo_center = pos2(rect.min.x + 17.0, rect.center().y);
            paint_radar_pupil_logo(ui.painter(), logo_center, 31.0, pal.is_light);
            ui.painter().text(
                pos2(rect.min.x + 42.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                "BlinkFind",
                bold_font(16.5),
                pal.text_strong,
            );
        }

        let controls_w = if self.is_full_mode { 460.0 } else { 116.0 };
        let controls_rect = Rect::from_min_max(pos2(rect.max.x - controls_w, rect.min.y), rect.max);
        let mut child_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(controls_rect)
                .layout(Layout::right_to_left(Align::Center)),
        );

        let neutral_hov_fill = |t: f32| -> Color32 {
            let a = (t * if pal.is_light { 16.0 } else { 24.0 }) as u8;
            if pal.is_light {
                Color32::from_rgba_unmultiplied(15, 23, 42, a)
            } else {
                Color32::from_rgba_unmultiplied(241, 245, 249, a)
            }
        };

        let (close_r, close_resp) = child_ui.allocate_exact_size(vec2(32.0, 28.0), Sense::click());
        let close_hov = ctx.animate_bool_with_time(Id::new("hdr_close"), close_resp.hovered(), 0.12);
        if close_hov > 0.01 {
            child_ui.painter().rect_filled(
                close_r,
                CornerRadius::same(7),
                Color32::from_rgba_unmultiplied(232, 17, 35, (230.0 * close_hov) as u8),
            );
        }
        paint_win_control(
            child_ui.painter(),
            close_r.center(),
            3,
            lerp_color(pal.text_muted, Color32::WHITE, close_hov),
        );
        if close_resp
            .on_hover_text(t(lang, "إخفاء إلى شريط المهام (Esc)", "Hide to Tray (Esc)").as_ref())
            .clicked()
        {
            if self.managed_by_daemon {
                let _ = self.config.save();
                ctx.send_viewport_cmd(ViewportCommand::Close);
            } else {
                self.window_visible = false;
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            }
        }

        let (max_r, max_resp) = child_ui.allocate_exact_size(vec2(32.0, 28.0), Sense::click());
        let max_hov = ctx.animate_bool_with_time(Id::new("hdr_max"), max_resp.hovered(), 0.12);
        if max_hov > 0.01 {
            child_ui.painter().rect_filled(
                max_r,
                CornerRadius::same(7),
                neutral_hov_fill(max_hov),
            );
        }
        paint_win_control(
            child_ui.painter(),
            max_r.center(),
            if self.is_maximized { 2 } else { 1 },
            lerp_color(pal.text_muted, pal.text_strong, max_hov),
        );
        let max_tip = if !self.is_full_mode {
            t(lang, "توسيع للوضع الكامل (Ctrl+E)", "Expand to Full Mode (Ctrl+E)")
        } else if self.is_maximized {
            t(lang, "استعادة حجم النافذة", "Restore Window")
        } else {
            t(lang, "تكبير النافذة", "Maximize")
        };
        if max_resp.on_hover_text(max_tip.as_ref()).clicked() {
            self.toggle_maximize_or_expand(ctx);
        }

        let (min_r, min_resp) = child_ui.allocate_exact_size(vec2(32.0, 28.0), Sense::click());
        let min_hov = ctx.animate_bool_with_time(Id::new("hdr_min"), min_resp.hovered(), 0.12);
        if min_hov > 0.01 {
            child_ui.painter().rect_filled(
                min_r,
                CornerRadius::same(7),
                neutral_hov_fill(min_hov),
            );
        }
        paint_win_control(
            child_ui.painter(),
            min_r.center(),
            0,
            lerp_color(pal.text_muted, pal.text_strong, min_hov),
        );
        if min_resp
            .on_hover_text(t(lang, "تصغير النافذة", "Minimize").as_ref())
            .clicked()
        {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }

        if self.is_full_mode {
            child_ui.add_space(10.0);
            let is_set = self.active_overlay == ActiveOverlay::Settings;
            let set_lbl = if is_set {
                t(lang, "رجوع", "Back").into_owned()
            } else {
                t(lang, "الإعدادات", "Settings").into_owned()
            };
            let set_btn = child_ui.add(
                egui::Button::new(
                    RichText::new(set_lbl)
                        .font(medium_font(12.0))
                        .color(if is_set {
                            pal.text_strong
                        } else {
                            pal.text_secondary
                        }),
                )
                .fill(if is_set {
                    pal.glass_row_selected
                } else {
                    Color32::TRANSPARENT
                })
                .stroke(Stroke::new(
                    0.9_f32,
                    if is_set {
                        pal.border_bright
                    } else {
                        Color32::TRANSPARENT
                    },
                ))
                .corner_radius(CornerRadius::same(8))
                .min_size(vec2(68.0, 28.0)),
            );
            if set_btn.clicked() {
                self.active_overlay = if is_set {
                    ActiveOverlay::None
                } else {
                    ActiveOverlay::Settings
                };
            }

            let is_clip = self.active_overlay == ActiveOverlay::Clipboard;
            if child_ui
                .add(
                    egui::Button::new(
                        RichText::new(t(lang, "الحافظة", "Clipboard").as_ref())
                            .font(medium_font(12.0))
                            .color(if is_clip {
                                pal.text_strong
                            } else {
                                pal.text_secondary
                            }),
                    )
                    .fill(if is_clip {
                        pal.glass_row_selected
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(Stroke::new(
                        0.9_f32,
                        if is_clip {
                            pal.border_bright
                        } else {
                            Color32::TRANSPARENT
                        },
                    ))
                    .corner_radius(CornerRadius::same(8))
                    .min_size(vec2(68.0, 28.0)),
                )
                .on_hover_text(t(lang, "سجل الحافظة (Ctrl+Shift+V)", "Clipboard history (Ctrl+Shift+V)").as_ref())
                .clicked()
            {
                self.active_overlay = if is_clip {
                    ActiveOverlay::None
                } else {
                    ActiveOverlay::Clipboard
                };
            }

            let is_clean = self.active_overlay == ActiveOverlay::Cleaner;
            if child_ui
                .add(
                    egui::Button::new(
                        RichText::new(t(lang, "المساحة", "Cleaner").as_ref())
                            .font(medium_font(12.0))
                            .color(if is_clean {
                                pal.text_strong
                            } else {
                                pal.text_secondary
                            }),
                    )
                    .fill(if is_clean {
                        pal.glass_row_selected
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(Stroke::new(
                        0.9_f32,
                        if is_clean {
                            pal.border_bright
                        } else {
                            Color32::TRANSPARENT
                        },
                    ))
                    .corner_radius(CornerRadius::same(8))
                    .min_size(vec2(64.0, 28.0)),
                )
                .on_hover_text(
                    t(
                        lang,
                        "أكبر الملفات والمجلدات والملفات المكررة",
                        "Largest files, folder sizes, and BLAKE3 duplicates",
                    )
                    .as_ref(),
                )
                .clicked()
            {
                if is_clean {
                    self.active_overlay = ActiveOverlay::None;
                } else {
                    self.open_cleaner(CleanerTab::Largest);
                }
            }

            if child_ui
                .add(
                    egui::Button::new(
                        RichText::new(t(lang, "مصغّر", "Mini").as_ref())
                            .font(medium_font(12.0))
                            .color(pal.text_muted),
                    )
                    .fill(Color32::TRANSPARENT)
                    .corner_radius(CornerRadius::same(8))
                    .min_size(vec2(48.0, 28.0)),
                )
                .on_hover_text(t(lang, "العودة للوضع المصغّر (Ctrl+E)", "Return to Mini Mode (Ctrl+E)").as_ref())
                .clicked()
            {
                self.active_overlay = ActiveOverlay::None;
                self.set_mode(ctx, false);
            }
        }
    }

    fn ui_search_bar(&mut self, ui: &mut Ui, pal: &GlacialPalette) {
        let lang = self.config.lang;
        let rtl = lang == AppLang::Ar;
        let bar_rad = 12;
        let focused_id = Id::new("blinkfind_search_input");
        let is_focused = ui.memory(|m| m.has_focus(focused_id));
        let focus_t = ui.ctx().animate_bool_with_time(Id::new("search_focus_ring"), is_focused, 0.16);
        let focus_col = lerp_color(
            pal.search_border,
            Color32::from_rgba_unmultiplied(pal.ice_accent.r(), pal.ice_accent.g(), pal.ice_accent.b(), 120),
            focus_t,
        );
        let frame = egui::Frame::NONE
            .fill(pal.glass_search)
            .stroke(Stroke::new(1.0_f32 + 0.25_f32 * focus_t, focus_col))
            .corner_radius(CornerRadius::same(bar_rad))
            .inner_margin(Margin::symmetric(14, 10))
            .shadow(egui::epaint::Shadow {
                offset: [0, 2],
                blur: 8,
                spread: 0,
                color: Color32::from_black_alpha(
                    (if pal.is_light { 12.0 + 6.0 * focus_t } else { 42.0 + 18.0 * focus_t }) as u8,
                ),
            });

        frame.show(ui, |ui| {
            let bar_w = ui.available_width();
            let bar_h = 26.0;
            let (bar_rect, _) = ui.allocate_exact_size(vec2(bar_w, bar_h), Sense::hover());

            let controls_w = if self.is_full_mode {
                if !self.query.is_empty() { 152.0 } else { 98.0 }
            } else if !self.query.is_empty() {
                118.0
            } else {
                64.0
            };
            let mag_w = 24.0;

            let (mag_rect, input_rect, ctrl_rect) = if rtl {
                (
                    Rect::from_min_max(pos2(bar_rect.max.x - mag_w, bar_rect.min.y), bar_rect.max),
                    Rect::from_min_max(pos2(bar_rect.min.x + controls_w + 8.0, bar_rect.min.y), pos2(bar_rect.max.x - mag_w - 6.0, bar_rect.max.y)),
                    Rect::from_min_max(bar_rect.min, pos2(bar_rect.min.x + controls_w, bar_rect.max.y)),
                )
            } else {
                (
                    Rect::from_min_max(bar_rect.min, pos2(bar_rect.min.x + mag_w, bar_rect.max.y)),
                    Rect::from_min_max(pos2(bar_rect.min.x + mag_w + 6.0, bar_rect.min.y), pos2(bar_rect.max.x - controls_w - 8.0, bar_rect.max.y)),
                    Rect::from_min_max(pos2(bar_rect.max.x - controls_w, bar_rect.min.y), bar_rect.max),
                )
            };

            paint_search_magnifier(
                ui.painter(),
                mag_rect.center(),
                lerp_color(pal.text_muted, pal.ice_accent, focus_t * 0.6),
            );

            // Search input zone
            let hint = if self.is_full_mode {
                t(lang, "ابحث في الملفات أو التطبيقات أو الإعدادات", "Search files, apps, or settings")
            } else {
                t(lang, "ابحث في الملفات أو الإعدادات", "Search files or settings")
            };
            let mut in_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(input_rect)
                    .layout(if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) }),
            );
            let has_ar = contains_arabic(&self.query);
            let te_font = FontId::proportional(15.5);
            let te = if has_ar {
                let resp = in_ui
                    .scope(|ui| {
                        let vis = ui.visuals_mut();
                        vis.text_cursor.stroke = Stroke::NONE;
                        vis.selection.bg_fill = Color32::TRANSPARENT;
                        vis.selection.stroke = Stroke::NONE;
                        ui.add_sized(
                            input_rect.size(),
                            TextEdit::singleline(&mut self.query)
                                .id(focused_id)
                                .frame(false)
                                .horizontal_align(if rtl { Align::Max } else { Align::Min })
                                .font(te_font.clone())
                                .text_color(Color32::TRANSPARENT)
                                .hint_text(RichText::new(hint.as_ref()).color(pal.text_muted)),
                        )
                    })
                    .inner;
                let shaped = shape_rtl(&self.query).into_owned();
                let galley = ui.painter().layout_no_wrap(shaped, te_font, pal.text_strong);
                let clip = ui.painter().with_clip_rect(resp.rect);
                let text_y = resp.rect.center().y - galley.size().y * 0.5;
                let text_x = if rtl {
                    (resp.rect.max.x - 4.0 - galley.size().x).max(resp.rect.min.x)
                } else {
                    resp.rect.min.x + 2.0
                };
                if let Some(state) = egui::TextEdit::load_state(ui.ctx(), focused_id) {
                    if let Some(cr) = state.cursor.char_range() {
                        if cr.primary.index != cr.secondary.index {
                            let sel_rect = Rect::from_min_size(
                                pos2(text_x - 2.0, text_y - 1.0),
                                vec2(galley.size().x + 4.0, galley.size().y + 2.0),
                            );
                            clip.rect_filled(
                                sel_rect,
                                CornerRadius::same(4),
                                Color32::from_rgba_unmultiplied(pal.ice_accent.r(), pal.ice_accent.g(), pal.ice_accent.b(), 48),
                            );
                        }
                    }
                }
                clip.galley(pos2(text_x, text_y), galley.clone(), pal.text_strong);
                if resp.has_focus() {
                    let t_now = ui.input(|i| i.time);
                    if (t_now * 2.0) as u64 % 2 == 0 {
                        let cx = (text_x - 1.5).max(resp.rect.min.x + 1.0);
                        clip.line_segment(
                            [pos2(cx, resp.rect.center().y - 9.0), pos2(cx, resp.rect.center().y + 9.0)],
                            Stroke::new(1.5_f32, pal.ice_accent),
                        );
                    }
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(450));
                }
                resp
            } else {
                in_ui.add_sized(
                    input_rect.size(),
                    TextEdit::singleline(&mut self.query)
                        .id(focused_id)
                        .frame(false)
                        .horizontal_align(if rtl { Align::Max } else { Align::Min })
                        .font(te_font)
                        .text_color(pal.text_strong)
                        .hint_text(RichText::new(hint.as_ref()).color(pal.text_muted)),
                )
            };
            if self.focus_search_box {
                te.request_focus();
                self.focus_search_box = false;
            }
            if te.changed() {
                let ql = self.query.trim().to_ascii_lowercase();
                if ql == "cb:" || ql == "clip:" {
                    self.query.clear();
                    self.active_overlay = ActiveOverlay::Clipboard;
                } else {
                    self.needs_search = true;
                    self.selected_row = 0;
                }
            }

            // End controls zone (LEFT in Arabic RTL, RIGHT in English LTR)
            let mut c_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(ctrl_rect)
                    .layout(if rtl { Layout::left_to_right(Align::Center) } else { Layout::right_to_left(Align::Center) }),
            );

            let speed_str = format!("{:.1} ms", self.last_elapsed_ms);
            let (pill_rect, _) = c_ui.allocate_exact_size(vec2(56.0, 22.0), Sense::hover());
            paint_cyan_pill_glow(c_ui.painter(), pill_rect, pal.is_light);
            c_ui.painter().rect(pill_rect, CornerRadius::same(6), pal.latency_pill_bg, Stroke::new(0.8_f32, pal.border_soft), StrokeKind::Inside);
            c_ui.painter().text(pill_rect.center(), egui::Align2::CENTER_CENTER, speed_str, FontId::monospace(10.5), pal.latency_pill_text);

            if self.is_full_mode {
                let regex_btn = c_ui.add(
                    egui::Button::new(
                        RichText::new(".*")
                            .font(FontId::monospace(11.0))
                            .color(if self.regex_mode { pal.ice_pill_text } else { pal.text_muted }),
                    )
                    .fill(if self.regex_mode { pal.ice_pill_bg } else { Color32::TRANSPARENT })
                    .stroke(Stroke::new(0.8_f32, if self.regex_mode { Color32::TRANSPARENT } else { pal.border_soft }))
                    .corner_radius(CornerRadius::same(6))
                    .min_size(vec2(26.0, 22.0)),
                );
                if regex_btn.on_hover_text(t(lang, "وضع التعبير النمطي", "Regex mode").as_ref()).clicked() {
                    self.regex_mode = !self.regex_mode;
                    self.needs_search = true;
                }
            }

            if !self.query.is_empty() {
                let (xr, xresp) = c_ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                paint_icon_close(c_ui.painter(), xr.center(), 4.2, if xresp.hovered() { pal.text_strong } else { pal.text_muted });
                if xresp.on_hover_text(t(lang, "مسح البحث", "Clear search").as_ref()).clicked() {
                    self.query.clear();
                    self.needs_search = true;
                    self.focus_search_box = true;
                }

                let (sr, sresp) = c_ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                paint_icon_star(c_ui.painter(), sr.center(), 5.8, if sresp.hovered() { pal.ice_accent } else { pal.text_muted });
                if sresp.on_hover_text(t(lang, "حفظ كمجموعة ذكية", "Save collection").as_ref()).clicked() {
                    self.save_col_name = self.query.trim().chars().take(22).collect();
                    self.save_col_open = true;
                }
            }
        });
    }

    /// Unified zero-jump segmented sort bar (equal fixed slot widths + smooth spring indicator)
    /// paired with a compact opaque Drive selector pill in Mini Mode and view controls in Full Mode.
    fn ui_sort_and_scope_strip(&mut self, ui: &mut Ui, ctx: &egui::Context, pal: &GlacialPalette) {
        let dt = ctx.input(|i| i.stable_dt);
        let lang = self.config.lang;
        let mut target_tab_rect: Option<Rect> = None;

        let rtl = lang == AppLang::Ar;
        let strip_resp = ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 32.0),
            if rtl {
                Layout::right_to_left(Align::Center)
            } else {
                Layout::left_to_right(Align::Center)
            },
            |ui| {
            let sort_fields: &[SortField] = &[
                SortField::Relevance,
                SortField::Recent,
                SortField::Size,
                SortField::Name,
                SortField::Type,
            ];
            let slot_w = if self.is_full_mode { 78.0 } else { 66.0 };
            let track_h = 30.0;
            let pad = 3.0;
            let track_w = (sort_fields.len() as f32) * slot_w + pad * 2.0;

            // Single shared segmented track — mirrors seamlessly in Arabic RTL!
            let (track_rect, _) = ui.allocate_exact_size(vec2(track_w, track_h), Sense::hover());
            ui.painter().rect(
                track_rect,
                CornerRadius::same(9),
                pal.glass_chip,
                Stroke::new(0.8_f32, pal.border_soft),
                StrokeKind::Inside,
            );

            let active_idx = sort_fields
                .iter()
                .position(|&f| f == self.sort_field)
                .unwrap_or(0);
            let active_visual = if rtl { sort_fields.len() - 1 - active_idx } else { active_idx };
            let slot_top = track_rect.min.y + pad;
            let slot_h = track_h - pad * 2.0;
            let exact_target = Rect::from_min_size(
                pos2(track_rect.min.x + pad + (active_visual as f32) * slot_w, slot_top),
                vec2(slot_w, slot_h),
            );
            target_tab_rect = Some(exact_target);

            // Draw the gliding active pill strictly inside the track (identical shape in Light & Dark!).
            let glide_x = if self.anim_sort_init {
                self.anim_sort_x_sp.pos
            } else {
                exact_target.min.x
            };
            let glide_rect = Rect::from_min_size(pos2(glide_x, slot_top), vec2(slot_w, slot_h));
            let shadow = egui::epaint::Shadow {
                offset: [0, 1],
                blur: 4,
                spread: 0,
                color: Color32::from_black_alpha(if pal.is_light { 18 } else { 52 }),
            };
            ui.painter().add(shadow.as_shape(glide_rect, CornerRadius::same(7)));
            ui.painter().rect(
                glide_rect,
                CornerRadius::same(7),
                pal.glass_row_selected,
                Stroke::new(0.9_f32, pal.border_bright),
                StrokeKind::Inside,
            );

            // Render fixed-width interactive slots on top (zero horizontal shifting ever!)
            for (i, &field) in sort_fields.iter().enumerate() {
                let visual_i = if rtl { sort_fields.len() - 1 - i } else { i };
                let sr = Rect::from_min_size(
                    pos2(track_rect.min.x + pad + (visual_i as f32) * slot_w, slot_top),
                    vec2(slot_w, slot_h),
                );
                let resp = ui.interact(sr, Id::new(("sort_seg", field)), Sense::click());
                let active = self.sort_field == field;
                let act_t = ctx.animate_bool_with_time(Id::new(("sort_act_t", field)), active, 0.14);
                let hov_t = ctx.animate_bool_with_time(
                    Id::new(("sort_hov_t", field)),
                    resp.hovered() && !active,
                    0.12,
                );
                if hov_t > 0.02 {
                    ui.painter().rect_filled(
                        sr,
                        CornerRadius::same(6),
                        if pal.is_light {
                            Color32::from_black_alpha((9.0 * hov_t) as u8)
                        } else {
                            Color32::from_white_alpha((10.0 * hov_t) as u8)
                        },
                    );
                }

                let text_col = lerp_color(
                    lerp_color(pal.text_secondary, pal.text_primary, hov_t),
                    pal.text_strong,
                    act_t,
                );
                let base_name = sort_label(lang, field, true);
                let label = shape_rtl(base_name.as_ref()).into_owned();
                let x_shift = if active { if rtl { 4.5 } else { -4.5 } } else { 0.0 };
                ui.painter().text(
                    pos2(sr.center().x + x_shift, sr.center().y),
                    egui::Align2::CENTER_CENTER,
                    label,
                    if active {
                        medium_font(12.0)
                    } else {
                        FontId::proportional(12.0)
                    },
                    text_col,
                );
                if active {
                    let arrow = if self.sort_desc { "↓" } else { "↑" };
                    let ax = if rtl { sr.min.x + 9.0 } else { sr.max.x - 9.0 };
                    ui.painter().text(
                        pos2(ax, sr.center().y),
                        egui::Align2::CENTER_CENTER,
                        arrow,
                        FontId::proportional(10.5),
                        pal.ice_accent,
                    );
                }

                if resp.clicked() {
                    if self.sort_field == field {
                        self.sort_desc = !self.sort_desc;
                    } else {
                        self.sort_field = field;
                        self.sort_desc = !matches!(field, SortField::Name);
                        if field == SortField::Type {
                            self.sort_desc = true; // Apps -> Folders -> Images -> Videos -> Docs...
                        }
                    }
                    self.needs_search = true;
                }
            }

            // End-side controls (LEFT in Arabic RTL, RIGHT in English LTR)
            ui.with_layout(if rtl { Layout::left_to_right(Align::Center) } else { Layout::right_to_left(Align::Center) }, |ui| {
                if !self.is_full_mode {
                    let cur_drv_lbl = match self.drive_filter {
                        Some(ref d) => d.clone(),
                        None => t(lang, "كل الأقراص", "All drives").into_owned(),
                    };
                    let drv_active = self.drive_filter.is_some();
                    let btn_id = Id::new("mini_drive_picker_btn");
                    let btn_w = 92.0;
                    let (drv_r, drv_btn) =
                        ui.allocate_exact_size(vec2(btn_w, 28.0), Sense::click());
                    let drv_hov = ctx.animate_bool_with_time(
                        Id::new("mini_drive_hov"),
                        drv_btn.hovered(),
                        0.12,
                    );
                    ui.painter().rect(
                        drv_r,
                        CornerRadius::same(8),
                        if drv_active {
                            pal.glass_row_selected
                        } else {
                            lerp_color(pal.glass_chip, pal.glass_row_selected, drv_hov * 0.6)
                        },
                        Stroke::new(
                            0.85_f32,
                            if drv_active {
                                pal.ice_accent
                            } else {
                                lerp_color(pal.border_soft, pal.border_bright, drv_hov)
                            },
                        ),
                        StrokeKind::Inside,
                    );
                    ui.painter().text(
                        pos2(if rtl { drv_r.max.x - 11.0 } else { drv_r.min.x + 11.0 }, drv_r.center().y),
                        if rtl { egui::Align2::RIGHT_CENTER } else { egui::Align2::LEFT_CENTER },
                        &cur_drv_lbl,
                        medium_font(11.5),
                        if drv_active {
                            pal.ice_accent
                        } else {
                            pal.text_secondary
                        },
                    );
                    // Crisp pure-vector downward chevron (never missing-glyph `?`!)
                    let cx = if rtl { drv_r.min.x + 12.0 } else { drv_r.max.x - 12.0 };
                    let cy = drv_r.center().y + 0.5;
                    let ch_col = if drv_active {
                        pal.ice_accent
                    } else {
                        pal.text_muted
                    };
                    let ch_s = Stroke::new(1.4_f32, ch_col);
                    ui.painter()
                        .line_segment([pos2(cx - 3.6, cy - 1.8), pos2(cx, cy + 1.8)], ch_s);
                    ui.painter()
                        .line_segment([pos2(cx, cy + 1.8), pos2(cx + 3.6, cy - 1.8)], ch_s);
                    if drv_btn.clicked() {
                        ui.memory_mut(|m| m.toggle_popup(btn_id));
                    }
                    let drives_snapshot = self.drives.clone();
                    egui::popup::popup_below_widget(
                        ui,
                        btn_id,
                        &drv_btn,
                        egui::PopupCloseBehavior::CloseOnClick,
                        |ui| {
                            ui.set_min_width(120.0);
                            if ui
                                .selectable_label(
                                    self.drive_filter.is_none(),
                                    t(lang, "كل الأقراص", "All drives").as_ref(),
                                )
                                .clicked()
                            {
                                self.drive_filter = None;
                                self.needs_search = true;
                            }
                            for drv in drives_snapshot {
                                let is_sel = self.drive_filter.as_deref() == Some(drv.as_str());
                                if ui.selectable_label(is_sel, &drv).clicked() {
                                    self.drive_filter = Some(drv);
                                    self.needs_search = true;
                                }
                            }
                        },
                    );

                    ui.add_space(4.0);

                    // Compact File-Type Filter Picker (search directly by Images, Videos, Docs, Audio, Code, etc.!)
                    let type_active = self.scope != SearchScope::All;
                    let cur_type_lbl = if type_active {
                        scope_label(lang, self.scope).into_owned()
                    } else {
                        t(lang, "كل الأنواع", "All types").into_owned()
                    };
                    let type_btn_id = Id::new("mini_type_picker_btn");
                    let (type_r, type_btn) =
                        ui.allocate_exact_size(vec2(92.0, 28.0), Sense::click());
                    let type_hov = ctx.animate_bool_with_time(
                        Id::new("mini_type_hov"),
                        type_btn.hovered(),
                        0.12,
                    );
                    ui.painter().rect(
                        type_r,
                        CornerRadius::same(8),
                        if type_active {
                            pal.glass_row_selected
                        } else {
                            lerp_color(pal.glass_chip, pal.glass_row_selected, type_hov * 0.6)
                        },
                        Stroke::new(
                            0.85_f32,
                            if type_active {
                                pal.ice_accent
                            } else {
                                lerp_color(pal.border_soft, pal.border_bright, type_hov)
                            },
                        ),
                        StrokeKind::Inside,
                    );
                    ui.painter().text(
                        pos2(if rtl { type_r.max.x - 11.0 } else { type_r.min.x + 11.0 }, type_r.center().y),
                        if rtl { egui::Align2::RIGHT_CENTER } else { egui::Align2::LEFT_CENTER },
                        cur_type_lbl,
                        medium_font(11.5),
                        if type_active {
                            pal.ice_accent
                        } else {
                            pal.text_secondary
                        },
                    );
                    let tcx = if rtl { type_r.min.x + 12.0 } else { type_r.max.x - 12.0 };
                    let tcy = type_r.center().y + 0.5;
                    let tch_s = Stroke::new(
                        1.4_f32,
                        if type_active {
                            pal.ice_accent
                        } else {
                            pal.text_muted
                        },
                    );
                    ui.painter()
                        .line_segment([pos2(tcx - 3.6, tcy - 1.8), pos2(tcx, tcy + 1.8)], tch_s);
                    ui.painter()
                        .line_segment([pos2(tcx, tcy + 1.8), pos2(tcx + 3.6, tcy - 1.8)], tch_s);
                    if type_btn.clicked() {
                        ui.memory_mut(|m| m.toggle_popup(type_btn_id));
                    }
                    egui::popup::popup_below_widget(
                        ui,
                        type_btn_id,
                        &type_btn,
                        egui::PopupCloseBehavior::CloseOnClick,
                        |ui| {
                            ui.set_min_width(136.0);
                            for sc in SearchScope::ALL_SCOPES {
                                let is_sel = self.scope == sc;
                                if ui
                                    .selectable_label(is_sel, scope_label(lang, sc).as_ref())
                                    .clicked()
                                {
                                    self.scope = sc;
                                    self.needs_search = true;
                                }
                            }
                        },
                    );
                } else {
                    let prev_on = self.config.show_preview_in_full;
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(t(lang, "معاينة", "Preview").as_ref())
                                    .font(medium_font(12.0))
                                    .color(if prev_on {
                                        pal.text_strong
                                    } else {
                                        pal.text_muted
                                    }),
                            )
                            .fill(if prev_on {
                                pal.glass_row_selected
                            } else {
                                Color32::TRANSPARENT
                            })
                            .stroke(Stroke::new(
                                0.8_f32,
                                if prev_on {
                                    pal.border_bright
                                } else {
                                    pal.border_soft
                                },
                            ))
                            .corner_radius(CornerRadius::same(8))
                            .min_size(vec2(72.0, 28.0)),
                        )
                        .on_hover_text("Toggle preview inspector (Tab)")
                        .clicked()
                    {
                        self.config.show_preview_in_full = !self.config.show_preview_in_full;
                        let _ = self.config.save();
                    }

                    ui.add_space(4.0);
                    let grid_active = self.view_mode == ViewMode::MediaGrid;

                    // Quiet segmented List / Grid control with unified 1.5px vector icons.
                    let (seg_rect, _) =
                        ui.allocate_exact_size(vec2(64.0, 28.0), Sense::hover());
                    ui.painter().rect(
                        seg_rect,
                        CornerRadius::same(8),
                        pal.glass_chip,
                        Stroke::new(0.8_f32, pal.border_soft),
                        StrokeKind::Inside,
                    );
                    let list_r = Rect::from_min_size(
                        pos2(seg_rect.min.x + 2.0, seg_rect.min.y + 2.0),
                        vec2(29.0, 24.0),
                    );
                    let grid_r = Rect::from_min_size(
                        pos2(seg_rect.min.x + 33.0, seg_rect.min.y + 2.0),
                        vec2(29.0, 24.0),
                    );
                    if !grid_active {
                        ui.painter().rect(
                            list_r,
                            CornerRadius::same(6),
                            pal.glass_row_selected,
                            Stroke::new(0.8_f32, pal.border_soft),
                            StrokeKind::Inside,
                        );
                    } else {
                        ui.painter().rect(
                            grid_r,
                            CornerRadius::same(6),
                            pal.glass_row_selected,
                            Stroke::new(0.8_f32, pal.border_soft),
                            StrokeKind::Inside,
                        );
                    }
                    paint_icon_list(
                        ui.painter(),
                        list_r.center(),
                        5.2,
                        if !grid_active {
                            pal.text_strong
                        } else {
                            pal.text_muted
                        },
                    );
                    paint_icon_grid(
                        ui.painter(),
                        grid_r.center(),
                        5.2,
                        if grid_active {
                            pal.text_strong
                        } else {
                            pal.text_muted
                        },
                    );
                    if ui
                        .interact(list_r, Id::new("seg_list"), Sense::click())
                        .on_hover_text(t(lang, "عرض قائمة", "List view").as_ref())
                        .clicked()
                    {
                        self.view_mode = ViewMode::List;
                    }
                    if ui
                        .interact(grid_r, Id::new("seg_grid"), Sense::click())
                        .on_hover_text(t(lang, "عرض شبكة", "Grid view").as_ref())
                        .clicked()
                    {
                        self.view_mode = ViewMode::MediaGrid;
                    }
                }
            });
        });

        if let Some(tr) = target_tab_rect {
            if !self.anim_sort_init {
                self.anim_sort_x_sp.snap(tr.min.x);
                self.anim_sort_w_sp.snap(tr.width());
                self.anim_sort_init = true;
            } else {
                let m1 = self.anim_sort_x_sp.step(tr.min.x, 500.0, 44.0, dt);
                let m2 = self.anim_sort_w_sp.step(tr.width(), 500.0, 44.0, dt);
                if m1 || m2 {
                    self.is_animating = true;
                }
            }
        }

        if !pal.is_light {
            let full_w = ui.available_rect_before_wrap();
            let line_y = strip_resp.response.rect.max.y;
            ui.painter().line_segment(
                [pos2(full_w.min.x, line_y), pos2(full_w.max.x, line_y)],
                Stroke::new(1.0_f32, pal.divider),
            );
        }
        ui.add_space(if pal.is_light { 8.0 } else { 4.0 });
    }

    fn ui_full_sidebar(&mut self, ui: &mut Ui, ctx: &egui::Context, pal: &GlacialPalette) {
        let sidebar_w = 220.0;
        let sidebar_h = ui.available_height();
        ui.allocate_ui_with_layout(
            vec2(sidebar_w, sidebar_h),
            Layout::top_down(Align::Min),
            |ui| {
                egui::Frame::NONE
                    .fill(pal.glass_panel)
                    .stroke(Stroke::new(0.8_f32, pal.divider))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_min_size(vec2(sidebar_w - 24.0, (sidebar_h - 20.0).max(120.0)));
                        ui.set_max_width(sidebar_w - 24.0);
                        ui.spacing_mut().item_spacing.y = 1.5;
                        ScrollArea::vertical().id_salt("sidebar_scroll").show(ui, |ui| {
                            let rtl = self.config.lang == AppLang::Ar;
                            ui.with_layout(Layout::top_down(if rtl { Align::Max } else { Align::Min }), |ui| {
                                ui.label(
                                    RichText::new(t(self.config.lang, "النطاقات", "Scopes").as_ref())
                                        .font(medium_font(11.5))
                                        .color(pal.text_muted),
                                );
                                ui.add_space(2.0);

                                for sc in SearchScope::ALL_SCOPES {
                                    let active = self.scope == sc;
                                    let count: Option<usize> = match sc {
                                        SearchScope::All => Some(self.store.len()),
                                        SearchScope::Images => {
                                            Some(self.kind_counts[FileKind::Image as usize])
                                        }
                                        SearchScope::Videos => {
                                            Some(self.kind_counts[FileKind::Video as usize])
                                        }
                                        SearchScope::Audio => {
                                            Some(self.kind_counts[FileKind::Audio as usize])
                                        }
                                        SearchScope::Docs => {
                                            Some(self.kind_counts[FileKind::Document as usize])
                                        }
                                        SearchScope::Code => {
                                            Some(self.kind_counts[FileKind::Code as usize])
                                        }
                                        SearchScope::Archives => {
                                            Some(self.kind_counts[FileKind::Archive as usize])
                                        }
                                        SearchScope::Folders => {
                                            Some(self.kind_counts[FileKind::Folder as usize])
                                        }
                                        SearchScope::Settings => Some(
                                            self.catalog
                                                .iter()
                                                .filter(|c| c.kind != CatalogKind::InstalledApp)
                                                .count(),
                                        ),
                                        SearchScope::Apps => Some(
                                            self.catalog
                                                .iter()
                                                .filter(|c| c.kind == CatalogKind::InstalledApp)
                                                .count(),
                                        ),
                                        SearchScope::Files => None,
                                    };

                                    let (rect, resp) = ui.allocate_exact_size(
                                        vec2(sidebar_w - 28.0, 21.0),
                                        Sense::click(),
                                    );
                                    let hov_t = ctx.animate_bool_with_time(
                                        Id::new(("scope_hov", sc)),
                                        resp.hovered() || active,
                                        0.14,
                                    );
                                    if hov_t > 0.01 {
                                        let bg = if active {
                                            pal.glass_chip
                                        } else if pal.is_light {
                                            Color32::from_black_alpha((10.0 * hov_t) as u8)
                                        } else {
                                            Color32::from_white_alpha((12.0 * hov_t) as u8)
                                        };
                                        ui.painter().rect_filled(rect, CornerRadius::same(7), bg);
                                    }
                                    if active {
                                        let bx = if rtl { rect.max.x - 4.5 } else { rect.min.x + 2.0 };
                                        let bar = Rect::from_min_size(
                                            pos2(bx, rect.min.y + 6.0),
                                            vec2(2.5, rect.height() - 12.0),
                                        );
                                        ui.painter().rect_filled(bar, CornerRadius::same(2), pal.ice_accent);
                                    }

                                    let (lx, lalign) = if rtl {
                                        (rect.max.x - 12.0, egui::Align2::RIGHT_CENTER)
                                    } else {
                                        (rect.min.x + 12.0, egui::Align2::LEFT_CENTER)
                                    };
                                    ui.painter().text(
                                        pos2(lx, rect.center().y),
                                        lalign,
                                        scope_label(self.config.lang, sc).as_ref(),
                                        if active { medium_font(12.5) } else { FontId::proportional(12.5) },
                                        if active { pal.text_strong } else { pal.text_secondary },
                                    );
                                    if let Some(c) = count {
                                        let (cx, calign) = if rtl {
                                            (rect.min.x + 8.0, egui::Align2::LEFT_CENTER)
                                        } else {
                                            (rect.max.x - 8.0, egui::Align2::RIGHT_CENTER)
                                        };
                                        ui.painter().text(
                                            pos2(cx, rect.center().y),
                                            calign,
                                            compact_count(c),
                                            FontId::monospace(10.5),
                                            if active { pal.text_primary } else { pal.text_muted },
                                        );
                                    }
                                    if resp.clicked() {
                                        self.scope = sc;
                                        if matches!(sc, SearchScope::Images | SearchScope::Videos) {
                                            self.view_mode = ViewMode::MediaGrid;
                                        }
                                        self.needs_search = true;
                                    }
                                }

                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new(t(self.config.lang, "الأقراص", "Drives").as_ref())
                                        .font(medium_font(11.5))
                                        .color(pal.text_muted),
                                );
                                ui.add_space(3.0);

                                ui.with_layout(if rtl { Layout::right_to_left(Align::Min).with_main_wrap(true) } else { Layout::left_to_right(Align::Min).with_main_wrap(true) }, |ui| {
                                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                                    let all_active = self.drive_filter.is_none();
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(t(self.config.lang, "الكل", "All").as_ref()).size(11.0).color(
                                                    if all_active {
                                                        pal.text_strong
                                                    } else {
                                                        pal.text_secondary
                                                    },
                                                ),
                                            )
                                            .fill(if all_active {
                                                pal.glass_row_selected
                                            } else {
                                                pal.glass_chip
                                            })
                                            .stroke(Stroke::new(
                                                0.8_f32,
                                                if all_active {
                                                    pal.border_bright
                                                } else {
                                                    Color32::TRANSPARENT
                                                },
                                            ))
                                            .corner_radius(CornerRadius::same(6)),
                                        )
                                        .clicked()
                                    {
                                        self.drive_filter = None;
                                        self.needs_search = true;
                                    }
                                    let drives_clone = self.drives.clone();
                                    for drv in drives_clone {
                                        let active =
                                            self.drive_filter.as_deref() == Some(drv.as_str());
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(&drv).size(11.0).color(
                                                        if active {
                                                            pal.text_strong
                                                        } else {
                                                            pal.text_secondary
                                                        },
                                                    ),
                                                )
                                                .fill(if active {
                                                    pal.glass_row_selected
                                                } else {
                                                    pal.glass_chip
                                                })
                                                .stroke(Stroke::new(
                                                    0.8_f32,
                                                    if active {
                                                        pal.border_bright
                                                    } else {
                                                        Color32::TRANSPARENT
                                                    },
                                                ))
                                                .corner_radius(CornerRadius::same(6)),
                                            )
                                            .clicked()
                                        {
                                            self.drive_filter =
                                                if active { None } else { Some(drv) };
                                            self.needs_search = true;
                                        }
                                    }
                                });

                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new(
                                        t(self.config.lang, "فلاتر سريعة", "Quick filters").as_ref(),
                                    )
                                    .font(medium_font(11.5))
                                    .color(pal.text_muted),
                                );
                                ui.add_space(3.0);
                                ui.with_layout(if rtl { Layout::right_to_left(Align::Min).with_main_wrap(true) } else { Layout::left_to_right(Align::Min).with_main_wrap(true) }, |ui| {
                                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                                    let lang = self.config.lang;
                                    for (ar, en, snippet) in [
                                        ("> 50 MB", "> 50 MB", "size:>50mb "),
                                        ("اليوم", "Today", "dm:today "),
                                        ("فيديو", "Videos", "type:video "),
                                        ("PDF", "PDFs", "ext:pdf "),
                                    ] {
                                        let lbl = t(lang, ar, en);
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(lbl.as_ref())
                                                        .size(11.0)
                                                        .color(pal.text_secondary),
                                                )
                                                .fill(pal.glass_chip)
                                                .stroke(Stroke::new(0.8_f32, pal.border_soft))
                                                .corner_radius(CornerRadius::same(6)),
                                            )
                                            .clicked()
                                        {
                                            self.query = format!("{}{}", snippet, self.query);
                                            self.needs_search = true;
                                            self.focus_search_box = true;
                                        }
                                    }
                                });

                                if !self.config.smart_collections.is_empty() {
                                    ui.add_space(8.0);
                                    ui.label(
                                        RichText::new(
                                            t(
                                                self.config.lang,
                                                "المجموعات",
                                                "Collections",
                                            )
                                            .as_ref(),
                                        )
                                        .font(medium_font(11.5))
                                        .color(pal.text_muted),
                                    );
                                    ui.add_space(3.0);
                                    let cols = self.config.smart_collections.clone();
                                    let mut del_col: Option<usize> = None;
                                    for (ci, col) in cols.iter().enumerate() {
                                        let (row_r, row_resp) = ui.allocate_exact_size(
                                            vec2(sidebar_w - 28.0, 21.0),
                                            Sense::click(),
                                        );
                                        if row_resp.hovered() {
                                            ui.painter().rect_filled(
                                                row_r,
                                                CornerRadius::same(6),
                                                pal.glass_chip,
                                            );
                                        }
                                        let x_rect = Rect::from_center_size(
                                            pos2(if rtl { row_r.min.x + 11.0 } else { row_r.max.x - 11.0 }, row_r.center().y),
                                            vec2(18.0, 18.0),
                                        );
                                        let x_resp = ui.interact(
                                            x_rect,
                                            Id::new(("del_col", ci)),
                                            Sense::click(),
                                        );
                                        ui.painter().text(
                                            pos2(if rtl { row_r.max.x - 8.0 } else { row_r.min.x + 8.0 }, row_r.center().y),
                                            if rtl { egui::Align2::RIGHT_CENTER } else { egui::Align2::LEFT_CENTER },
                                            shape_rtl(&col.name).as_ref(),
                                            FontId::proportional(11.5),
                                            if row_resp.hovered() {
                                                pal.text_strong
                                            } else {
                                                pal.text_secondary
                                            },
                                        );
                                        if row_resp.hovered() || x_resp.hovered() {
                                            paint_icon_close(
                                                ui.painter(),
                                                x_rect.center(),
                                                3.4,
                                                if x_resp.hovered() {
                                                    pal.text_strong
                                                } else {
                                                    pal.text_muted
                                                },
                                            );
                                        }
                                        if x_resp.clicked() {
                                            del_col = Some(ci);
                                        } else if row_resp.on_hover_text(&col.query).clicked() {
                                            self.query = col.query.clone();
                                            self.scope = SearchScope::All;
                                            self.needs_search = true;
                                            self.focus_search_box = true;
                                        }
                                    }
                                    if let Some(ci) = del_col {
                                        self.config.smart_collections.remove(ci);
                                        let _ = self.config.save();
                                    }
                                }
                            });
                        });
                    });
            },
        );
    }

    fn ui_results_list(&mut self, ui: &mut Ui, ctx: &egui::Context, pal: &GlacialPalette) {
        let is_full = self.is_full_mode;

        // Clean sortable column header bar in Full Mode (sentence case, quiet weight).
        if is_full {
            let lang = self.config.lang;
            let (hdr_rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
            if lang == AppLang::Ar {
                ui.painter().text(pos2(hdr_rect.max.x - 52.0, hdr_rect.center().y), egui::Align2::RIGHT_CENTER, t(lang, "الاسم والمجلد", "Name & folder").as_ref(), medium_font(11.0), pal.text_muted);
                ui.painter().text(pos2(hdr_rect.min.x + 104.0, hdr_rect.center().y), egui::Align2::LEFT_CENTER, t(lang, "آخر تعديل", "Modified").as_ref(), medium_font(11.0), pal.text_muted);
                ui.painter().text(pos2(hdr_rect.min.x + 12.0, hdr_rect.center().y), egui::Align2::LEFT_CENTER, t(lang, "الحجم", "Size").as_ref(), medium_font(11.0), pal.text_muted);
            } else {
                ui.painter().text(pos2(hdr_rect.min.x + 52.0, hdr_rect.center().y), egui::Align2::LEFT_CENTER, t(lang, "الاسم والمجلد", "Name & folder").as_ref(), medium_font(11.0), pal.text_muted);
                ui.painter().text(pos2(hdr_rect.max.x - 104.0, hdr_rect.center().y), egui::Align2::RIGHT_CENTER, t(lang, "آخر تعديل", "Modified").as_ref(), medium_font(11.0), pal.text_muted);
                ui.painter().text(pos2(hdr_rect.max.x - 12.0, hdr_rect.center().y), egui::Align2::RIGHT_CENTER, t(lang, "الحجم", "Size").as_ref(), medium_font(11.0), pal.text_muted);
            }
            ui.painter().line_segment(
                [
                    pos2(hdr_rect.min.x, hdr_rect.max.y),
                    pos2(hdr_rect.max.x, hdr_rect.max.y),
                ],
                Stroke::new(0.8_f32, pal.divider),
            );
            ui.add_space(2.0);
        }

        // Feature #6: Sleek Batch Action Bar when 2+ items are multi-selected!
        if self.selected_rows.len() >= 2 {
            let lang = self.config.lang;
            egui::Frame::NONE
                .fill(pal.glass_card)
                .stroke(Stroke::new(1.0_f32, pal.ice_accent))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let cnt_lbl = if lang == AppLang::Ar {
                            shape_rtl(&format!("{} محدد", self.selected_rows.len())).into_owned()
                        } else {
                            format!("{} selected", self.selected_rows.len())
                        };
                        ui.label(RichText::new(cnt_lbl).font(bold_font(11.5)).color(pal.ice_accent));

                        if ui
                            .button(t(lang, "نسخ المسارات", "Copy Paths").as_ref())
                            .clicked()
                        {
                            let paths = self.selected_file_paths();
                            if copy_to_clipboard(&paths.join("\n")) {
                                self.toast(format!("Copied {} paths", paths.len()));
                            }
                        }
                        if ui
                            .button(t(lang, "إعادة تسمية جماعية", "Bulk Rename").as_ref())
                            .clicked()
                        {
                            self.bulk_rename_open = true;
                        }
                        if ui
                            .button(t(lang, "نقل إلى مجلد", "Move").as_ref())
                            .clicked()
                        {
                            if let Some(dest) = pick_folder_dialog("Move selected files to folder") {
                                let dest_p = std::path::Path::new(&dest);
                                let mut moved = 0usize;
                                for src in self.selected_file_paths() {
                                    if let Some(nm) = std::path::Path::new(&src).file_name() {
                                        if std::fs::rename(&src, dest_p.join(nm)).is_ok() {
                                            moved += 1;
                                        }
                                    }
                                }
                                self.toast(format!("Moved {} items", moved));
                                self.selected_rows.clear();
                                self.indexer.rebuild(self.config.clone());
                            }
                        }
                        if ui
                            .button(t(lang, "ضغط ZIP", "Zip").as_ref())
                            .clicked()
                        {
                            let paths = self.selected_file_paths();
                            if let Some(first) = paths.first() {
                                let parent = std::path::Path::new(first)
                                    .parent()
                                    .unwrap_or_else(|| std::path::Path::new("."));
                                let dest = parent.join("BlinkFind_Archive.zip");
                                match compress_files_to_zip(&paths, &dest) {
                                    Ok(n) => self.toast(format!("Zipped {} files -> {}", n, dest.display())),
                                    Err(e) => self.toast(format!("ZIP error: {}", e)),
                                }
                            }
                        }
                        if ui
                            .button(
                                RichText::new(t(lang, "حذف", "Trash").as_ref())
                                    .color(Color32::from_rgb(235, 68, 76)),
                            )
                            .clicked()
                        {
                            let mut del = 0usize;
                            for p in self.selected_file_paths() {
                                if move_to_recycle_bin(&p).is_ok() {
                                    del += 1;
                                }
                            }
                            self.toast(format!("Moved {} items to Recycle Bin", del));
                            self.selected_rows.clear();
                            self.indexer.rebuild(self.config.clone());
                        }
                        if ui
                            .button(t(lang, "إلغاء", "Clear").as_ref())
                            .clicked()
                        {
                            self.selected_rows.clear();
                        }
                    });
                });
            ui.add_space(4.0);
        }

        let row_h = if is_full {
            54.0
        } else {
            self.mini_row_h(pal)
        };
        let has_more_in_mini = !is_full && self.total_matches > MINI_MAX_RESULTS;
        let total_rows = if is_full {
            self.hits.len()
        } else {
            self.hits.len().min(MINI_MAX_RESULTS)
        };
        let show_thumbs = self.config.show_thumbnails_in_list;
        let fade = ease_out_cubic(self.anim_results_fade);
        let rise_offset = (1.0 - fade) * 6.0;

        let mut click_open: Option<(usize, bool)> = None;
        let mut ctx_action: Option<(String, bool, u8)> = None;
        let mut open_show_all = false;

        let list_h = if has_more_in_mini {
            (ui.available_height() - 40.0).max(row_h)
        } else {
            ui.available_height()
        };

        let grouped_by_type = self.sort_field == SortField::Type;
        let hit_group_key = |h: &SearchHit| -> u8 {
            match h {
                SearchHit::Calculator { .. } => 9,
                SearchHit::Catalog { .. } => 10,
                SearchHit::File { idx } => self
                    .store
                    .entries()
                    .get(*idx)
                    .map(|e| e.kind() as u8)
                    .unwrap_or(8),
            }
        };
        let mut group_counts = [0usize; 12];
        if grouped_by_type {
            for h in &self.hits {
                let k = (hit_group_key(h) as usize).min(11);
                group_counts[k] += 1;
            }
        }
        let lang_for_grp = self.config.lang;

        let scroll_area = ScrollArea::vertical()
            .id_salt("results_list_scroll")
            .max_height(list_h)
            .auto_shrink([false, !is_full]);

        // Inside `SortField::Type`, use mixed-height `show` with crisp category headers (capped at 220 for 60fps).
        // Otherwise use O(1) virtualized `show_rows` for thousands of results.
        let mut render_rows = |ui: &mut Ui, range: std::ops::Range<usize>, draw_headers: bool| {
            // Keep exact stride matching `row_h` (never overflow the 8th row!).
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut prev_group: Option<u8> = None;
            for row_idx in range {
                let Some(hit) = self.hits.get(row_idx).cloned() else {
                    continue;
                };
                if draw_headers {
                    let gk = hit_group_key(&hit);
                    if prev_group != Some(gk) {
                        prev_group = Some(gk);
                        let g_lbl = match gk {
                            9 => t(lang_for_grp, "الحاسبة", "Calculator"),
                            10 => t(lang_for_grp, "التطبيقات والإعدادات", "Apps & Settings"),
                            k => kind_label(lang_for_grp, FileKind::from_u8(k)),
                        };
                        let g_cnt = group_counts[(gk as usize).min(11)];
                        let (hr, _) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 24.0),
                            Sense::hover(),
                        );
                        let g_rtl = lang_for_grp == AppLang::Ar;
                        let cnt_s = format!("{}", g_cnt);
                        let cnt_w = 24.0 + (cnt_s.len() as f32) * 5.0;
                        let lbl_w = ui.painter().layout_no_wrap(
                            g_lbl.as_ref().to_owned(),
                            medium_font(11.5),
                            pal.text_muted,
                        ).size().x;
                        if g_rtl {
                            ui.painter().text(
                                pos2(hr.max.x - 8.0, hr.center().y + 1.0),
                                egui::Align2::RIGHT_CENTER,
                                g_lbl.as_ref(),
                                medium_font(11.5),
                                pal.text_muted,
                            );
                            let pw = cnt_w - 8.0;
                            let pill_r = Rect::from_min_size(
                                pos2(hr.max.x - 14.0 - lbl_w - pw, hr.center().y - 7.5),
                                vec2(pw, 15.0),
                            );
                            ui.painter().rect_filled(pill_r, CornerRadius::same(7), pal.glass_chip);
                            ui.painter().text(
                                pill_r.center(),
                                egui::Align2::CENTER_CENTER,
                                cnt_s,
                                FontId::monospace(9.5),
                                pal.text_muted,
                            );
                            ui.painter().line_segment(
                                [
                                    pos2(hr.min.x + 8.0, hr.center().y + 1.0),
                                    pos2(pill_r.min.x - 8.0, hr.center().y + 1.0),
                                ],
                                Stroke::new(0.7_f32, pal.divider),
                            );
                        } else {
                            ui.painter().text(
                                pos2(hr.min.x + 8.0, hr.center().y + 1.0),
                                egui::Align2::LEFT_CENTER,
                                g_lbl.as_ref(),
                                medium_font(11.5),
                                pal.text_muted,
                            );
                            let pill_r = Rect::from_min_size(
                                pos2(hr.min.x + 14.0 + lbl_w, hr.center().y - 7.5),
                                vec2(cnt_w - 8.0, 15.0),
                            );
                            ui.painter().rect_filled(pill_r, CornerRadius::same(7), pal.glass_chip);
                            ui.painter().text(
                                pill_r.center(),
                                egui::Align2::CENTER_CENTER,
                                cnt_s,
                                FontId::monospace(9.5),
                                pal.text_muted,
                            );
                            ui.painter().line_segment(
                                [
                                    pos2(pill_r.max.x + 8.0, hr.center().y + 1.0),
                                    pos2(hr.max.x - 8.0, hr.center().y + 1.0),
                                ],
                                Stroke::new(0.7_f32, pal.divider),
                            );
                        }
                    }
                }
                let selected = row_idx == self.selected_row || self.selected_rows.contains(&row_idx);
                let (slot_rect, resp) = ui.allocate_exact_size(
                    vec2(ui.available_width(), row_h),
                    Sense::click_and_drag(),
                );
                if draw_headers && !ui.is_rect_visible(slot_rect) {
                    continue;
                }

                // Smooth hover zoom & soft animated selection card ("وضع المؤشر على ملف معين يكبره").
                let sel_t = ctx.animate_bool_with_time(
                    Id::new(("row_sel", row_idx)),
                    selected,
                    0.13,
                );
                let hov_t = ctx.animate_bool_with_time(
                    Id::new(("row_hov", row_idx)),
                    resp.hovered(),
                    0.14,
                );
                let zoom_x = hov_t * 3.5;
                let zoom_y = hov_t * 1.8;
                let rect = slot_rect
                    .shrink2(vec2(2.0, 2.0))
                    .expand2(vec2(zoom_x, zoom_y))
                    .translate(vec2(0.0, rise_offset));
                    // Unified elevated rounded row card with smooth hover zoom in BOTH Light & Dark!
                    let lift_t = sel_t.max(hov_t * 0.92);
                    if lift_t > 0.03 {
                        let card_fill = if pal.is_light {
                            Color32::from_rgba_unmultiplied(
                                255,
                                255,
                                255,
                                (254.0 * lift_t * fade) as u8,
                            )
                        } else {
                            Color32::from_rgba_unmultiplied(
                                36,
                                42,
                                51,
                                (242.0 * lift_t * fade) as u8,
                            )
                        };
                        let shadow = egui::epaint::Shadow {
                            offset: [0, (2.0 + hov_t * 2.5) as i8],
                            blur: (7.0 + hov_t * 7.0) as u8,
                            spread: 0,
                            color: Color32::from_black_alpha(
                                (if pal.is_light {
                                    15.0 + hov_t * 11.0
                                } else {
                                    44.0 + hov_t * 22.0
                                } * lift_t
                                    * fade) as u8,
                            ),
                        };
                        ui.painter().add(shadow.as_shape(rect, CornerRadius::same(10)));
                        ui.painter().rect(
                            rect,
                            CornerRadius::same(10),
                            card_fill,
                            Stroke::new(
                                1.0_f32,
                                lerp_color(
                                    if pal.is_light {
                                        Color32::from_rgba_unmultiplied(
                                            15,
                                            23,
                                            42,
                                            (28.0 * lift_t * fade) as u8,
                                        )
                                    } else {
                                        Color32::from_rgba_unmultiplied(
                                            241,
                                            245,
                                            249,
                                            (34.0 * lift_t * fade) as u8,
                                        )
                                    },
                                    pal.ice_accent,
                                    hov_t * 0.35,
                                ),
                            ),
                            StrokeKind::Inside,
                        );
                    }

                    let row_rtl = self.config.lang == AppLang::Ar;
                    match hit {
                        SearchHit::Calculator { expr, result } => {
                            let badge_r = Rect::from_min_size(
                                pos2(
                                    if row_rtl { rect.max.x - 42.0 } else { rect.min.x + 12.0 },
                                    rect.center().y - 12.0,
                                ),
                                vec2(30.0, 24.0),
                            );
                            ui.painter().rect_filled(
                                badge_r,
                                CornerRadius::same(7),
                                pal.ice_pill_bg,
                            );
                            ui.painter().text(
                                badge_r.center(),
                                egui::Align2::CENTER_CENTER,
                                "=",
                                FontId::monospace(14.0),
                                pal.ice_pill_text,
                            );
                            ui.painter().text(
                                pos2(
                                    if row_rtl { rect.max.x - 52.0 } else { rect.min.x + 52.0 },
                                    rect.center().y,
                                ),
                                if row_rtl { egui::Align2::RIGHT_CENTER } else { egui::Align2::LEFT_CENTER },
                                format!("{}  =  {}", expr, result),
                                FontId::monospace(15.0),
                                pal.text_strong,
                            );
                            ui.painter().text(
                                pos2(
                                    if row_rtl { rect.min.x + 12.0 } else { rect.max.x - 12.0 },
                                    rect.center().y,
                                ),
                                if row_rtl { egui::Align2::LEFT_CENTER } else { egui::Align2::RIGHT_CENTER },
                                t(self.config.lang, "Enter للنسخ", "Enter to copy").as_ref(),
                                FontId::proportional(11.0),
                                pal.ice_accent,
                            );
                        }
                        SearchHit::Catalog { item } => {
                            let icon_size = if is_full { 30.0 } else { 24.0 };
                            let icon_rect = Rect::from_min_size(
                                pos2(
                                    if row_rtl { rect.max.x - 12.0 - icon_size } else { rect.min.x + 12.0 },
                                    rect.center().y - icon_size * 0.5,
                                ),
                                vec2(icon_size, icon_size),
                            );

                            let mut drew_tex = false;
                            if let Some(ref ip) = item.icon_path {
                                if let Some(tex) = self.thumbs.get_or_request(ip, 64) {
                                    ui.painter().image(
                                        tex.id(),
                                        icon_rect,
                                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                        Color32::WHITE,
                                    );
                                    drew_tex = true;
                                }
                            }
                            if !drew_tex {
                                ui.painter().rect(
                                    icon_rect,
                                    CornerRadius::same(7),
                                    pal.glass_chip,
                                    Stroke::new(0.8_f32, pal.border_soft),
                                    StrokeKind::Inside,
                                );
                                let kind_idx = match item.kind {
                                    CatalogKind::WindowsSetting => 0,
                                    CatalogKind::SystemTool => 1,
                                    CatalogKind::InstalledApp => 2,
                                    CatalogKind::BlinkCommand => 3,
                                };
                                paint_icon_catalog(
                                    ui.painter(),
                                    icon_rect.center(),
                                    6.2,
                                    kind_idx,
                                    if selected {
                                        pal.ice_accent
                                    } else {
                                        pal.text_secondary
                                    },
                                );
                            }

                            let text_x = if row_rtl { icon_rect.min.x - 10.0 } else { icon_rect.max.x + 10.0 };
                            let t_align = if row_rtl { egui::Align2::RIGHT_CENTER } else { egui::Align2::LEFT_CENTER };
                            ui.painter().text(
                                pos2(text_x, rect.center().y - 8.0),
                                t_align,
                                shape_rtl(&item.title).as_ref(),
                                medium_font(14.0),
                                pal.text_strong,
                            );
                            ui.painter().text(
                                pos2(text_x, rect.center().y + 8.5),
                                t_align,
                                shape_rtl(&item.subtitle).as_ref(),
                                FontId::proportional(11.5),
                                pal.text_muted,
                            );
                            let badge_lbl = if row_rtl {
                                match item.kind {
                                    CatalogKind::WindowsSetting => t(self.config.lang, "إعدادات", "Setting").into_owned(),
                                    CatalogKind::SystemTool => t(self.config.lang, "أداة", "Tool").into_owned(),
                                    CatalogKind::InstalledApp => t(self.config.lang, "تطبيق", "App").into_owned(),
                                    CatalogKind::BlinkCommand => t(self.config.lang, "أمر", "Command").into_owned(),
                                }
                            } else {
                                item.kind.badge().to_string()
                            };
                            ui.painter().text(
                                pos2(
                                    if row_rtl { rect.min.x + 14.0 } else { rect.max.x - 14.0 },
                                    rect.center().y,
                                ),
                                if row_rtl { egui::Align2::LEFT_CENTER } else { egui::Align2::RIGHT_CENTER },
                                badge_lbl,
                                medium_font(11.0),
                                pal.ice_accent,
                            );
                        }
                        SearchHit::File { idx: file_idx } => {
                            if let Some(&entry) = self.store.entries().get(file_idx) {
                                let kind = entry.kind();
                                let is_dir = entry.is_dir();
                                let entry_name = self.store.name_of(&entry).to_string();
                                let entry_ext = self.store.ext_of(&entry).to_string();
                                let is_visual_media =
                                    matches!(kind, FileKind::Image | FileKind::Video);
                                let base_icon_size = if is_full {
                                    30.0
                                } else {
                                    24.0
                                };
                                let icon_size = base_icon_size + hov_t * 4.5;
                                let icon_rect = Rect::from_center_size(
                                    pos2(
                                        if row_rtl {
                                            rect.max.x - 14.0 - base_icon_size * 0.5
                                        } else {
                                            rect.min.x + 14.0 + base_icon_size * 0.5
                                        },
                                        rect.center().y,
                                    ),
                                    vec2(icon_size, icon_size),
                                );

                                let full_path = self.store.full_path(&entry);
                                let dir_str = self.store.dir_of(&entry).to_string();
                                let mut drew_thumb = false;
                                if show_thumbs
                                    && (is_visual_media
                                        || (is_full && kind.supports_visual_thumbnail()))
                                {
                                    if let Some(tex) = self.thumbs.get_or_request(&full_path, 96) {
                                        paint_aspect_fit_image(ui.painter(), icon_rect, &tex);
                                        drew_thumb = true;
                                    }
                                }
                                if !drew_thumb {
                                    paint_file_badge(
                                        ui.painter(),
                                        icon_rect,
                                        kind,
                                        &entry_ext,
                                    );
                                }

                                let end_reserve = if is_full { 200.0 } else { 88.0 };
                                let (text_anchor_x, clip_min_x, clip_max_x, t_align) = if row_rtl {
                                    let right_x = icon_rect.min.x - 11.0;
                                    let min_x = (rect.min.x + end_reserve).min(right_x - 60.0);
                                    (right_x, min_x, right_x, egui::Align2::RIGHT_CENTER)
                                } else {
                                    let left_x = icon_rect.max.x + 11.0;
                                    let max_w = (rect.max.x - end_reserve - left_x).max(60.0);
                                    (left_x, left_x, left_x + max_w, egui::Align2::LEFT_CENTER)
                                };
                                let clip_text = ui.painter().with_clip_rect(Rect::from_min_max(
                                    pos2(clip_min_x, rect.min.y),
                                    pos2(clip_max_x, rect.max.y),
                                ));

                                // Identical 2-line row layout in BOTH Light and Dark themes, mirrored in Arabic RTL!
                                {
                                    let pretty_dir = compact_home_path(&dir_str);
                                    let shaped_name = shape_rtl(&entry_name);
                                    let shaped_dir = shape_rtl(&pretty_dir);
                                    clip_text.text(
                                        pos2(text_anchor_x, rect.center().y - 8.5),
                                        t_align,
                                        shaped_name.as_ref(),
                                        medium_font(14.0 + hov_t * 0.9),
                                        pal.text_strong,
                                    );
                                    clip_text.text(
                                        pos2(text_anchor_x, rect.center().y + 8.5),
                                        t_align,
                                        shaped_dir.as_ref(),
                                        FontId::proportional(11.5),
                                        pal.text_muted,
                                    );
                                    if is_full {
                                        ui.painter().text(
                                            pos2(
                                                if row_rtl { rect.min.x + 104.0 } else { rect.max.x - 104.0 },
                                                rect.center().y,
                                            ),
                                            if row_rtl { egui::Align2::LEFT_CENTER } else { egui::Align2::RIGHT_CENTER },
                                            format_timestamp(entry.modified),
                                            FontId::proportional(11.5),
                                            pal.text_muted,
                                        );
                                    }
                                }

                                let size_display = if is_dir && self.config.lang == AppLang::Ar {
                                    shape_rtl("مجلد").into_owned()
                                } else {
                                    format_size(entry.size, is_dir)
                                };
                                ui.painter().text(
                                    pos2(
                                        if row_rtl { rect.min.x + 14.0 } else { rect.max.x - 14.0 },
                                        rect.center().y,
                                    ),
                                    if row_rtl { egui::Align2::LEFT_CENTER } else { egui::Align2::RIGHT_CENTER },
                                    size_display,
                                    medium_font(12.5),
                                    pal.text_secondary,
                                );

                                let lang = self.config.lang;
                                if resp.drag_started() {
                                    start_native_file_drag(&full_path);
                                }
                                let is_pinned = self
                                    .config
                                    .pinned_paths
                                    .iter()
                                    .any(|p| p.eq_ignore_ascii_case(&full_path));
                                resp.context_menu(|ui| {
                                    if ui.button(t(lang, "فتح", "Open").as_ref()).clicked() {
                                        ctx_action = Some((full_path.clone(), is_dir, 1));
                                        ui.close_menu();
                                    }
                                    if ui
                                        .button(
                                            t(lang, "معاينة سريعة (Ctrl+Space)", "Quick Look (Ctrl+Space)")
                                                .as_ref(),
                                        )
                                        .clicked()
                                    {
                                        ctx_action = Some((row_idx.to_string(), is_dir, 8));
                                        ui.close_menu();
                                    }
                                    if ui
                                        .button(if is_pinned {
                                            t(lang, "إلغاء التثبيت", "Unpin from Favorites").into_owned()
                                        } else {
                                            t(lang, "تثبيت في المفضلة", "Pin to Favorites").into_owned()
                                        })
                                        .clicked()
                                    {
                                        ctx_action = Some((full_path.clone(), is_dir, 7));
                                        ui.close_menu();
                                    }
                                    if ui
                                        .button(
                                            t(lang, "إظهار في مستكشف الملفات", "Reveal in File Explorer")
                                                .as_ref(),
                                        )
                                        .clicked()
                                    {
                                        ctx_action = Some((full_path.clone(), is_dir, 2));
                                        ui.close_menu();
                                    }
                                    if ui
                                        .button(
                                            t(lang, "فتح في الطرفية", "Open in Terminal").as_ref(),
                                        )
                                        .clicked()
                                    {
                                        ctx_action = Some((full_path.clone(), is_dir, 3));
                                        ui.close_menu();
                                    }
                                    ui.separator();
                                    if ui
                                        .button(t(lang, "نسخ المسار الكامل", "Copy Full Path").as_ref())
                                        .clicked()
                                    {
                                        ctx_action = Some((full_path.clone(), is_dir, 4));
                                        ui.close_menu();
                                    }
                                    if ui
                                        .button(t(lang, "نسخ اسم الملف", "Copy Filename").as_ref())
                                        .clicked()
                                    {
                                        ctx_action = Some((entry_name.clone(), is_dir, 4));
                                        ui.close_menu();
                                    }
                                    if ui
                                        .button(t(lang, "الخصائص", "Properties").as_ref())
                                        .clicked()
                                    {
                                        ctx_action = Some((full_path.clone(), is_dir, 5));
                                        ui.close_menu();
                                    }
                                    ui.separator();
                                    if ui
                                        .button(
                                            RichText::new(
                                                t(lang, "نقل إلى سلة المحذوفات", "Move to Recycle Bin")
                                                    .as_ref(),
                                            )
                                            .color(Color32::from_rgb(235, 68, 76)),
                                        )
                                        .clicked()
                                    {
                                        ctx_action = Some((full_path.clone(), is_dir, 6));
                                        ui.close_menu();
                                    }
                                });
                            }
                        }
                    }

                    if resp.clicked() {
                        let (ctrl, shift) =
                            ctx.input(|i| (i.modifiers.ctrl, i.modifiers.shift));
                        if ctrl {
                            if !self.selected_rows.insert(row_idx) {
                                self.selected_rows.remove(&row_idx);
                            }
                            self.selected_row = row_idx;
                            self.last_clicked_row = Some(row_idx);
                        } else if shift {
                            let start = self.last_clicked_row.unwrap_or(self.selected_row);
                            let (a, b) = if start <= row_idx {
                                (start, row_idx)
                            } else {
                                (row_idx, start)
                            };
                            self.selected_rows.clear();
                            for k in a..=b {
                                self.selected_rows.insert(k);
                            }
                            self.selected_row = row_idx;
                        } else {
                            self.selected_rows.clear();
                            self.selected_row = row_idx;
                            self.last_clicked_row = Some(row_idx);
                        }
                    }
                    if resp.double_clicked() {
                        click_open = Some((row_idx, false));
                    }
                }
            };

        if grouped_by_type {
            let cap = if is_full {
                total_rows.min(240)
            } else {
                total_rows
            };
            scroll_area.show(ui, |ui| render_rows(ui, 0..cap, true));
        } else {
            scroll_area.show_rows(ui, row_h, total_rows, |ui, range| {
                render_rows(ui, range, false)
            });
        }

        if has_more_in_mini {
            ui.add_space(4.0);
            let lang = self.config.lang;
            let lbl_raw = match lang {
                AppLang::Ar => format!("عرض الكل ({} نتيجة)", self.total_matches),
                AppLang::En => format!("Show all ({} results)", self.total_matches),
            };
            let lbl = shape_rtl(&lbl_raw).into_owned();
            let (btn_r, btn_resp) =
                ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
            let hov_t = ctx.animate_bool_with_time(Id::new("show_all_hov"), btn_resp.hovered(), 0.14);
            ui.painter().rect(
                btn_r,
                CornerRadius::same(8),
                lerp_color(pal.glass_chip, pal.glass_row_selected, hov_t),
                Stroke::new(0.8_f32, lerp_color(pal.border_soft, pal.border_bright, hov_t)),
                StrokeKind::Inside,
            );
            let g = ui.painter().layout_no_wrap(
                lbl,
                medium_font(12.0),
                lerp_color(pal.text_secondary, pal.text_strong, hov_t),
            );
            let cx = btn_r.center().x;
            ui.painter().galley(
                pos2(cx - g.size().x * 0.5 - 7.0, btn_r.center().y - g.size().y * 0.5),
                g.clone(),
                lerp_color(pal.text_secondary, pal.text_strong, hov_t),
            );
            paint_icon_expand(
                ui.painter(),
                pos2(cx + g.size().x * 0.5 + 3.0, btn_r.center().y),
                4.2,
                lerp_color(pal.text_muted, pal.ice_accent, hov_t),
            );
            if btn_resp.clicked() {
                open_show_all = true;
            }
        }

        if open_show_all {
            self.set_mode(ctx, true);
        }

        if let Some((idx, reveal)) = click_open {
            self.execute_hit(ctx, idx, reveal);
        }
        if let Some((target, is_dir, act)) = ctx_action {
            match act {
                1 => open_target(&target),
                2 => reveal_in_explorer(&target),
                3 => open_in_terminal(&target, is_dir),
                4 => {
                    if copy_to_clipboard(&target) {
                        self.toast("Copied to clipboard");
                    }
                }
                5 => show_file_properties(&target),
                6 => match move_to_recycle_bin(&target) {
                    Ok(()) => {
                        self.toast("Moved to Recycle Bin");
                        self.indexer.rebuild(self.config.clone());
                    }
                    Err(e) => self.toast(format!("Trash failed: {}", e)),
                },
                7 => self.toggle_pin_path(&target),
                8 => {
                    if let Ok(ridx) = target.parse::<usize>() {
                        self.selected_row = ridx;
                        self.quick_look_open = true;
                    }
                }
                _ => {}
            }
        }
    }

    fn ui_results_media_grid(&mut self, ui: &mut Ui, ctx: &egui::Context, pal: &GlacialPalette) {
        let avail_w = ui.available_width();
        let card_w = if self.is_full_mode { 172.0 } else { 148.0 };
        let card_h = if self.is_full_mode { 160.0 } else { 136.0 };
        let gap = 10.0;
        let cols = ((avail_w + gap) / (card_w + gap)).floor().max(2.0) as usize;
        let num_rows = (self.hits.len() + cols - 1) / cols;

        let mut click_open: Option<usize> = None;

        ScrollArea::vertical()
            .id_salt("media_grid_scroll")
            .auto_shrink([false, false])
            .show_rows(ui, card_h + gap, num_rows, |ui, row_range| {
                for r in row_range {
                    ui.horizontal(|ui| {
                        for c in 0..cols {
                            let idx = r * cols + c;
                            if idx >= self.hits.len() {
                                break;
                            }
                            let selected = idx == self.selected_row;
                            let (rect, resp) =
                                ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());

                            let hov_t = ctx.animate_bool_with_time(
                                Id::new(("grid_hov", idx)),
                                resp.hovered() || selected,
                                0.14,
                            );

                            let card_rect = rect.expand(hov_t * 3.5);
                            let card_bg = lerp_color(
                                pal.glass_card,
                                pal.glass_row_selected,
                                if selected { 1.0 } else { hov_t * 0.7 },
                            );
                            let card_border = lerp_color(
                                pal.border_soft,
                                pal.ice_accent,
                                if selected { 1.0 } else { hov_t * 0.45 },
                            );
                            if hov_t > 0.05 || selected {
                                let sh = egui::epaint::Shadow {
                                    offset: [0, 3],
                                    blur: (8.0 + hov_t * 6.0) as u8,
                                    spread: 0,
                                    color: Color32::from_black_alpha(
                                        if pal.is_light { (22.0 * hov_t.max(0.5)) as u8 } else { 70 },
                                    ),
                                };
                                ui.painter().add(sh.as_shape(card_rect, CornerRadius::same(12)));
                            }
                            ui.painter().rect(
                                card_rect,
                                CornerRadius::same(12),
                                card_bg,
                                Stroke::new(if selected { 1.25_f32 } else { 0.85_f32 }, card_border),
                                StrokeKind::Inside,
                            );

                            let thumb_rect = Rect::from_min_max(
                                pos2(card_rect.min.x + 6.0, card_rect.min.y + 6.0),
                                pos2(card_rect.max.x - 6.0, card_rect.max.y - 42.0),
                            );
                            ui.painter().rect_filled(
                                thumb_rect,
                                CornerRadius::same(8),
                                pal.meta_box_bg,
                            );

                            if let Some(hit) = self.hits.get(idx).cloned() {
                                match hit {
                                    SearchHit::File { idx: fi } => {
                                        if let Some(e) = self.store.entries().get(fi).cloned() {
                                            let fp = self.store.full_path(&e);
                                            if let Some(tex) = self.thumbs.get_or_request(&fp, 256)
                                            {
                                                paint_aspect_fit_image(
                                                    ui.painter(),
                                                    thumb_rect.shrink((2.0 - hov_t * 2.0).max(0.0)),
                                                    &tex,
                                                );
                                            } else {
                                                paint_file_badge(
                                                    ui.painter(),
                                                    thumb_rect.shrink(22.0),
                                                    e.kind(),
                                                    self.store.ext_of(&e),
                                                );
                                            }

                                            let e_ext = self.store.ext_of(&e);
                                            if !e_ext.is_empty() {
                                                let pill = Rect::from_min_size(
                                                    pos2(
                                                        thumb_rect.max.x - 42.0,
                                                        thumb_rect.min.y + 5.0,
                                                    ),
                                                    vec2(37.0, 16.0),
                                                );
                                                ui.painter().rect_filled(
                                                    pill,
                                                    CornerRadius::same(4),
                                                    pal.glass_card,
                                                );
                                                ui.painter().text(
                                                    pill.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    e_ext.to_ascii_uppercase(),
                                                    FontId::monospace(9.5),
                                                    pal.text_secondary,
                                                );
                                            }

                                            let clip = ui.painter().with_clip_rect(
                                                Rect::from_min_max(
                                                    pos2(rect.min.x + 9.0, rect.max.y - 38.0),
                                                    pos2(rect.max.x - 9.0, rect.max.y - 4.0),
                                                ),
                                            );
                                            clip.text(
                                                pos2(rect.min.x + 9.0, rect.max.y - 28.0),
                                                egui::Align2::LEFT_CENTER,
                                                self.store.name_of(&e),
                                                FontId::proportional(11.5),
                                                pal.text_strong,
                                            );
                                            clip.text(
                                                pos2(rect.min.x + 9.0, rect.max.y - 12.0),
                                                egui::Align2::LEFT_CENTER,
                                                format_size(e.size, e.is_dir()),
                                                FontId::monospace(10.5),
                                                pal.text_muted,
                                            );
                                        }
                                    }
                                    SearchHit::Catalog { item } => {
                                        ui.painter().text(
                                            thumb_rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            item.kind.badge(),
                                            FontId::monospace(12.0),
                                            pal.ice_accent,
                                        );
                                        ui.painter().text(
                                            pos2(rect.min.x + 9.0, rect.max.y - 22.0),
                                            egui::Align2::LEFT_CENTER,
                                            &item.title,
                                            FontId::proportional(11.5),
                                            Color32::WHITE,
                                        );
                                    }
                                    SearchHit::Calculator { result, .. } => {
                                        ui.painter().text(
                                            thumb_rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            &result,
                                            FontId::monospace(16.0),
                                            pal.ice_accent,
                                        );
                                    }
                                }
                            }

                            if resp.clicked() {
                                self.selected_row = idx;
                            }
                            if resp.double_clicked() {
                                click_open = Some(idx);
                            }
                        }
                    });
                    ui.add_space(gap - 6.0);
                }
            });

        if let Some(idx) = click_open {
            self.execute_hit(ctx, idx, false);
        }
    }

    fn ui_preview_inspector(&mut self, ui: &mut Ui, ctx: &egui::Context, pal: &GlacialPalette) {
        let panel_w = 296.0;
        let panel_h = ui.available_height();
        ui.allocate_ui_with_layout(
            vec2(panel_w, panel_h),
            Layout::top_down(Align::Min),
            |ui| {
                egui::Frame::NONE
                    .fill(pal.glass_panel)
                    .stroke(Stroke::new(0.8_f32, pal.divider))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::same(13))
                    .show(ui, |ui| {
                        ui.set_min_size(vec2(panel_w - 26.0, (panel_h - 26.0).max(120.0)));
                        ui.set_max_width(panel_w - 26.0);

                        let Some(hit) = self.hits.get(self.selected_row).cloned() else {
                            ui.centered_and_justified(|ui| {
                                ui.label(
                                    RichText::new(
                                        t(self.config.lang, "اختر أي ملف أو صورة أو فيديو أو إعداد للمعاينة", "Select any file, photo, video or setting to preview").as_ref(),
                                    )
                                    .size(12.5)
                                    .color(pal.text_muted),
                                );
                            });
                            return;
                        };

                        ScrollArea::vertical().id_salt("preview_scroll").show(ui, |ui| {
                            ui.vertical(|ui| match hit {
                                SearchHit::Calculator { expr, result } => {
                                    ui.label(
                                        RichText::new("CALCULATOR")
                                            .font(bold_font(10.5))
                                            .color(pal.ice_accent),
                                    );
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(&expr)
                                            .monospace()
                                            .size(13.0)
                                            .color(pal.text_secondary),
                                    );
                                    ui.label(
                                        RichText::new(format!("= {}", result))
                                            .monospace()
                                            .size(24.0)
                                            .strong()
                                            .color(Color32::WHITE),
                                    );
                                    ui.add_space(12.0);
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Copy Result")
                                                    .font(bold_font(12.0))
                                                    .color(pal.ice_pill_text),
                                            )
                                            .fill(pal.ice_pill_bg)
                                            .corner_radius(CornerRadius::same(9))
                                            .min_size(vec2(ui.available_width(), 30.0)),
                                        )
                                        .clicked()
                                        && copy_to_clipboard(&result)
                                    {
                                        self.toast("Copied result");
                                    }
                                }
                                SearchHit::Catalog { item } => {
                                    ui.label(
                                        RichText::new(item.kind.badge())
                                            .font(bold_font(10.5))
                                            .color(pal.ice_accent),
                                    );
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(&item.title)
                                            .font(bold_font(16.0))
                                            .color(pal.text_strong),
                                    );
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(&item.subtitle)
                                            .size(12.5)
                                            .color(pal.text_secondary),
                                    );
                                    ui.add_space(16.0);
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Open Now ↵")
                                                    .font(bold_font(12.5))
                                                    .color(pal.ice_pill_text),
                                            )
                                            .fill(pal.ice_pill_bg)
                                            .corner_radius(CornerRadius::same(9))
                                            .min_size(vec2(ui.available_width(), 32.0)),
                                        )
                                        .clicked()
                                    {
                                        self.execute_hit(ctx, self.selected_row, false);
                                    }
                                }
                                SearchHit::File { idx } => {
                                    let Some(entry) = self.store.entries().get(idx).cloned() else {
                                        return;
                                    };
                                    let full = self.store.full_path(&entry);
                                    let dir_str = self.store.dir_of(&entry).to_string();

                                    let preview_rect = ui
                                        .allocate_exact_size(
                                            vec2(panel_w - 30.0, 200.0),
                                            Sense::hover(),
                                        )
                                        .0;
                                    ui.painter().rect(
                                        preview_rect,
                                        CornerRadius::same(11),
                                        pal.meta_box_bg,
                                        Stroke::new(0.8_f32, pal.border_soft),
                                        StrokeKind::Inside,
                                    );

                                    let entry_kind = entry.kind();
                                    let entry_is_dir = entry.is_dir();
                                    let entry_name = self.store.name_of(&entry).to_string();
                                    let entry_ext = self.store.ext_of(&entry).to_string();
                                    if let Some(tex) = self.thumbs.get_or_request(&full, 512) {
                                        paint_aspect_fit_image(
                                            ui.painter(),
                                            preview_rect.shrink(6.0),
                                            &tex,
                                        );
                                    } else {
                                        paint_file_badge(
                                            ui.painter(),
                                            preview_rect.shrink(54.0),
                                            entry_kind,
                                            &entry_ext,
                                        );
                                    }

                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new(shape_rtl(&entry_name).as_ref())
                                            .font(bold_font(14.5))
                                            .color(pal.text_strong),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "{}  •  {}",
                                            kind_label(self.config.lang, entry_kind),
                                            format_size(entry.size, entry_is_dir)
                                        ))
                                        .size(12.0)
                                        .color(pal.ice_accent),
                                    );

                                    // Feature #8: Rich Image & Video Metadata badges
                                    if self.media_meta_path != full {
                                        self.media_meta_path = full.clone();
                                        self.media_meta = read_media_metadata(&full);
                                    }
                                    let badges = self.media_meta.format_badges();
                                    if !badges.is_empty() {
                                        ui.add_space(6.0);
                                        ui.horizontal_wrapped(|ui| {
                                            for b in badges {
                                                egui::Frame::NONE
                                                    .fill(pal.glass_chip)
                                                    .corner_radius(CornerRadius::same(6))
                                                    .inner_margin(Margin::symmetric(7, 2))
                                                    .show(ui, |ui| {
                                                        ui.label(
                                                            RichText::new(b)
                                                                .font(medium_font(10.5))
                                                                .color(pal.text_primary),
                                                        );
                                                    });
                                            }
                                        });
                                    }

                                    // Highlight matching line snippet for `content:` queries OR local offline doc description matches!
                                    if let Some(needle) = self.active_content_needle() {
                                        let skey = format!("{}|{}", full, needle);
                                        if self.snippet_cache_key != skey {
                                            self.snippet_cache_key = skey;
                                            self.snippet_cache_val =
                                                extract_matching_snippet(&full, &needle);
                                        }
                                        if let Some(ref snip) = self.snippet_cache_val {
                                            ui.add_space(6.0);
                                            egui::Frame::NONE
                                                .fill(Color32::from_rgba_unmultiplied(
                                                    pal.ice_accent.r(),
                                                    pal.ice_accent.g(),
                                                    pal.ice_accent.b(),
                                                    24,
                                                ))
                                                .stroke(Stroke::new(0.8_f32, pal.ice_accent))
                                                .corner_radius(CornerRadius::same(8))
                                                .inner_margin(Margin::same(7))
                                                .show(ui, |ui| {
                                                    ui.label(
                                                        RichText::new(shape_rtl(snip).as_ref())
                                                            .size(11.0)
                                                            .color(pal.text_strong),
                                                    );
                                                });
                                        }
                                    } else if let Some(SearchHit::File { idx: fidx }) =
                                        self.hits.get(self.selected_row)
                                    {
                                        if let Some(snip) = self.doc_snippets.get(fidx) {
                                            ui.add_space(6.0);
                                            egui::Frame::NONE
                                                .fill(Color32::from_rgba_unmultiplied(
                                                    pal.ice_accent.r(),
                                                    pal.ice_accent.g(),
                                                    pal.ice_accent.b(),
                                                    22,
                                                ))
                                                .stroke(Stroke::new(0.8_f32, pal.ice_accent))
                                                .corner_radius(CornerRadius::same(8))
                                                .inner_margin(Margin::same(7))
                                                .show(ui, |ui| {
                                                    ui.label(
                                                        RichText::new(
                                                            t(
                                                                self.config.lang,
                                                                "تطابق من وصف/محتوى الملف",
                                                                "Matched inside document content",
                                                            )
                                                            .as_ref(),
                                                        )
                                                        .font(bold_font(10.0))
                                                        .color(pal.ice_accent),
                                                    );
                                                    ui.label(
                                                        RichText::new(shape_rtl(snip).as_ref())
                                                            .size(10.5)
                                                            .color(pal.text_strong),
                                                    );
                                                });
                                        }
                                    }

                                    ui.add_space(10.0);
                                    let p_rtl = self.config.lang == AppLang::Ar;
                                    ui.with_layout(
                                        if p_rtl {
                                            Layout::right_to_left(Align::Min).with_main_wrap(true)
                                        } else {
                                            Layout::left_to_right(Align::Min).with_main_wrap(true)
                                        },
                                        |ui| {
                                            let lang = self.config.lang;
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(t(lang, "فتح ↵", "Open ↵").as_ref())
                                                            .font(bold_font(11.5))
                                                            .color(pal.ice_pill_text),
                                                    )
                                                    .fill(pal.ice_pill_bg)
                                                    .corner_radius(CornerRadius::same(8)),
                                                )
                                                .clicked()
                                            {
                                                open_target(&full);
                                            }
                                            for (ar_lbl, en_lbl, act) in [
                                                ("المستكشف", "Explorer", 1u8),
                                                ("الطرفية", "Terminal", 2),
                                                ("نسخ", "Copy", 3),
                                                ("خصائص", "Props", 4),
                                            ] {
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new(t(lang, ar_lbl, en_lbl).as_ref())
                                                                .size(11.5)
                                                                .color(pal.text_primary),
                                                        )
                                                        .fill(pal.glass_chip)
                                                        .corner_radius(CornerRadius::same(8)),
                                                    )
                                                    .clicked()
                                                {
                                                    match act {
                                                        1 => reveal_in_explorer(&full),
                                                        2 => open_in_terminal(&full, entry_is_dir),
                                                        3 => {
                                                            if copy_to_clipboard(&full) {
                                                                self.toast("Copied full path");
                                                            }
                                                        }
                                                        4 => show_file_properties(&full),
                                                        _ => {}
                                                    }
                                                }
                                            }
                                        },
                                    );

                                    ui.add_space(10.0);
                                    egui::Frame::NONE
                                        .fill(pal.meta_box_bg)
                                        .corner_radius(CornerRadius::same(10))
                                        .inner_margin(Margin::same(10))
                                        .show(ui, |ui| {
                                            let lang = self.config.lang;
                                            meta_row_dir(
                                                ui,
                                                t(lang, "آخر تعديل", "Modified").as_ref(),
                                                &format_timestamp(entry.modified),
                                                pal,
                                                p_rtl,
                                            );
                                            meta_row_dir(
                                                ui,
                                                t(lang, "الامتداد", "Extension").as_ref(),
                                                if entry_ext.is_empty() {
                                                    "—"
                                                } else {
                                                    &entry_ext
                                                },
                                                pal,
                                                p_rtl,
                                            );
                                            meta_row_dir(
                                                ui,
                                                t(lang, "المجلد", "Folder").as_ref(),
                                                &dir_str,
                                                pal,
                                                p_rtl,
                                            );
                                        });

                                    let ext_l = entry_ext.to_ascii_lowercase();
                                    if matches!(entry_kind, FileKind::Code | FileKind::Document)
                                        && ext_l != "pdf"
                                        && ext_l != "docx"
                                        && ext_l != "xlsx"
                                        && ext_l != "pptx"
                                        && !entry_is_dir
                                    {
                                        if self.preview_text_path != full {
                                            self.preview_text_path = full.clone();
                                            self.preview_text_content =
                                                read_text_preview(&full, 12 * 1024);
                                        }
                                        if let Some(ref txt) = self.preview_text_content {
                                            ui.add_space(10.0);
                                            ui.label(
                                                RichText::new(
                                                    t(
                                                        self.config.lang,
                                                        "معاينة المحتوى",
                                                        "Content preview",
                                                    )
                                                    .as_ref(),
                                                )
                                                .font(medium_font(11.5))
                                                .color(pal.text_muted),
                                            );
                                            ui.add_space(4.0);
                                            egui::Frame::NONE
                                                .fill(pal.meta_box_bg)
                                                .stroke(Stroke::new(0.8_f32, pal.divider))
                                                .corner_radius(CornerRadius::same(8))
                                                .inner_margin(Margin::same(10))
                                                .show(ui, |ui| {
                                                    let preview_slice: String =
                                                        txt.chars().take(1200).collect();
                                                    ui.label(
                                                        RichText::new(preview_slice)
                                                            .monospace()
                                                            .size(10.5)
                                                            .color(pal.text_secondary),
                                                    );
                                                });
                                        }
                                    }
                                }
                            });
                        });
                    });
            },
        );
    }

    /// Calm, drafting-glass two-column Settings workspace with full Arabic RTL mirroring.
    fn ui_integrated_settings(&mut self, ui: &mut Ui, ctx: &egui::Context, pal: &GlacialPalette) {
        let lang = self.config.lang;
        let rtl = lang == AppLang::Ar;
        let q = self.settings_search.trim().to_lowercase();
        let filtering = !q.is_empty();
        let matches = |keys: &str| !filtering || keys.to_lowercase().contains(&q);

        let full_rect = ui.available_rect_before_wrap();
        let two_col = full_rect.width() >= 700.0;
        let sidebar_w = if two_col { 216.0_f32 } else { 0.0_f32 };
        let gap_w = if two_col { 1.0_f32 } else { 0.0_f32 };

        let (sidebar_rect, content_rect) = if two_col {
            if rtl {
                let s_rect = Rect::from_min_max(
                    pos2(full_rect.max.x - sidebar_w, full_rect.min.y + 4.0),
                    pos2(full_rect.max.x, full_rect.max.y),
                );
                let c_rect = Rect::from_min_max(
                    pos2(full_rect.min.x, full_rect.min.y + 4.0),
                    pos2(s_rect.min.x - gap_w - 16.0, full_rect.max.y),
                );
                ui.painter().line_segment(
                    [pos2(s_rect.min.x - 8.0, full_rect.min.y + 8.0), pos2(s_rect.min.x - 8.0, full_rect.max.y - 4.0)],
                    Stroke::new(0.8_f32, pal.divider),
                );
                (Some(s_rect), c_rect)
            } else {
                let s_rect = Rect::from_min_max(
                    pos2(full_rect.min.x, full_rect.min.y + 4.0),
                    pos2(full_rect.min.x + sidebar_w, full_rect.max.y),
                );
                let c_rect = Rect::from_min_max(
                    pos2(s_rect.max.x + gap_w + 16.0, full_rect.min.y + 4.0),
                    pos2(full_rect.max.x, full_rect.max.y),
                );
                ui.painter().line_segment(
                    [pos2(s_rect.max.x + 8.0, full_rect.min.y + 8.0), pos2(s_rect.max.x + 8.0, full_rect.max.y - 4.0)],
                    Stroke::new(0.8_f32, pal.divider),
                );
                (Some(s_rect), c_rect)
            }
        } else {
            (None, full_rect)
        };

        // Reserve space in parent ui
        ui.allocate_exact_size(full_rect.size(), Sense::hover());

        let tabs: [(SettingsTab, &str, &str); 5] = [
            (SettingsTab::All, "كل الإعدادات", "All settings"),
            (SettingsTab::Appearance, "المظهر", "Appearance"),
            (SettingsTab::Search, "البحث", "Search"),
            (SettingsTab::System, "النظام", "System"),
            (SettingsTab::Index, "الفهرس والتحديثات", "Index & updates"),
        ];

        // --- Sidebar (mirrors to RIGHT in Arabic RTL) ---
        if let Some(s_rect) = sidebar_rect {
            let mut s_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(s_rect)
                    .layout(Layout::top_down(Align::Min)),
            );
            s_ui.add_space(4.0);
            // Quiet sidebar search input
            let s_inner = if rtl {
                Rect::from_min_max(pos2(s_rect.min.x + 4.0, s_rect.min.y + 6.0), pos2(s_rect.max.x - 10.0, s_rect.min.y + 38.0))
            } else {
                Rect::from_min_max(pos2(s_rect.min.x + 2.0, s_rect.min.y + 6.0), pos2(s_rect.max.x - 12.0, s_rect.min.y + 38.0))
            };
            s_ui.painter().rect(
                s_inner,
                CornerRadius::same(8),
                pal.glass_search,
                Stroke::new(0.8_f32, pal.border_soft),
                StrokeKind::Inside,
            );
            let icon_cx = if rtl { s_inner.max.x - 15.0 } else { s_inner.min.x + 15.0 };
            paint_icon_search_nav(s_ui.painter(), pos2(icon_cx, s_inner.center().y), 5.4, pal.text_muted);

            let input_rect = if rtl {
                Rect::from_min_max(
                    pos2(s_inner.min.x + if filtering { 24.0 } else { 8.0 }, s_inner.min.y + 5.0),
                    pos2(s_inner.max.x - 28.0, s_inner.max.y - 5.0),
                )
            } else {
                Rect::from_min_max(
                    pos2(s_inner.min.x + 28.0, s_inner.min.y + 5.0),
                    pos2(s_inner.max.x - if filtering { 24.0 } else { 8.0 }, s_inner.max.y - 5.0),
                )
            };
            let mut input_ui = s_ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(input_rect)
                    .layout(if rtl {
                        Layout::right_to_left(Align::Center)
                    } else {
                        Layout::left_to_right(Align::Center)
                    }),
            );
            let hint_txt = t(lang, "بحث الإعدادات", "Filter settings");
            input_ui.add_sized(
                input_rect.size(),
                TextEdit::singleline(&mut self.settings_search)
                    .frame(false)
                    .horizontal_align(if rtl { Align::Max } else { Align::Min })
                    .font(FontId::proportional(12.5))
                    .text_color(pal.text_strong)
                    .hint_text(RichText::new(hint_txt.as_ref()).color(pal.text_muted)),
            );
            if filtering {
                let cx = if rtl { s_inner.min.x + 12.0 } else { s_inner.max.x - 12.0 };
                let clr_r = Rect::from_center_size(pos2(cx, s_inner.center().y), vec2(18.0, 18.0));
                let clr_resp = s_ui.interact(clr_r, s_ui.id().with("set_clr"), Sense::click());
                paint_icon_close(
                    s_ui.painter(),
                    clr_r.center(),
                    3.6,
                    if clr_resp.hovered() { pal.text_strong } else { pal.text_muted },
                );
                if clr_resp.clicked() {
                    self.settings_search.clear();
                }
            }

            // Navigation items (4px rhythm, fixed 18px icon column, calm active surface + 2px accent bar)
            let nav_top = s_inner.max.y + 16.0;
            let row_h = 34.0_f32;
            let row_gap = 4.0_f32;
            let pad_l = if rtl { 4.0 } else { 2.0 };
            let pad_r = if rtl { 10.0 } else { 12.0 };
            for (idx, (tab, ar, en)) in tabs.iter().enumerate() {
                let y = nav_top + (idx as f32) * (row_h + row_gap);
                let rr = Rect::from_min_max(
                    pos2(s_rect.min.x + pad_l, y),
                    pos2(s_rect.max.x - pad_r, y + row_h),
                );
                let active = !filtering && self.settings_tab == *tab;
                let resp = s_ui.interact(rr, s_ui.id().with(("set_nav", idx)), Sense::click());
                if active {
                    s_ui.painter().rect(
                        rr,
                        CornerRadius::same(8),
                        pal.glass_row_selected,
                        Stroke::new(0.8_f32, pal.border_soft),
                        StrokeKind::Inside,
                    );
                    let bar_x = if rtl { rr.max.x - 1.5 } else { rr.min.x + 1.5 };
                    s_ui.painter().rect_filled(
                        Rect::from_center_size(pos2(bar_x, rr.center().y), vec2(2.5, 16.0)),
                        CornerRadius::same(2),
                        pal.ice_accent,
                    );
                } else if resp.hovered() {
                    let hov = Color32::from_rgba_unmultiplied(
                        if pal.is_light { 15 } else { 255 },
                        if pal.is_light { 23 } else { 255 },
                        if pal.is_light { 42 } else { 255 },
                        if pal.is_light { 9 } else { 12 },
                    );
                    s_ui.painter().rect_filled(rr, CornerRadius::same(8), hov);
                }

                let icon_col = if active { pal.ice_accent } else { pal.text_muted };
                let icx = if rtl { rr.max.x - 18.0 } else { rr.min.x + 18.0 };
                let icy = rr.center().y;
                match tab {
                    SettingsTab::All => paint_icon_sliders(s_ui.painter(), pos2(icx, icy), 6.2, icon_col),
                    SettingsTab::Appearance => paint_icon_appearance(s_ui.painter(), pos2(icx, icy), 6.2, icon_col),
                    SettingsTab::Search => paint_icon_search_nav(s_ui.painter(), pos2(icx, icy), 6.2, icon_col),
                    SettingsTab::System => paint_icon_system(s_ui.painter(), pos2(icx, icy), 6.2, icon_col),
                    SettingsTab::Index => paint_icon_database(s_ui.painter(), pos2(icx, icy), 6.2, icon_col),
                }

                let lbl = t(lang, ar, en);
                let text_col = if active { pal.text_strong } else { pal.text_secondary };
                let font = if active { medium_font(13.0) } else { FontId::proportional(13.0) };
                if rtl {
                    s_ui.painter().text(pos2(rr.max.x - 34.0, icy), egui::Align2::RIGHT_CENTER, lbl.as_ref(), font, text_col);
                } else {
                    s_ui.painter().text(pos2(rr.min.x + 34.0, icy), egui::Align2::LEFT_CENTER, lbl.as_ref(), font, text_col);
                }

                if resp.clicked() {
                    self.settings_tab = *tab;
                    self.settings_search.clear();
                }
            }

            // Quiet version stamp at bottom of sidebar
            let ver_y = s_rect.max.y - 22.0;
            let ver_lbl = format!("BlinkFind v{}", CURRENT_VERSION);
            let mode_lbl = if is_msix_packaged() {
                t(lang, "متجر مايكروسوفت", "Microsoft Store")
            } else {
                t(lang, "إصدار محمول", "Portable build")
            };
            if rtl {
                s_ui.painter().text(pos2(s_rect.max.x - 14.0, ver_y - 14.0), egui::Align2::RIGHT_CENTER, ver_lbl, FontId::monospace(10.5), pal.text_muted);
                s_ui.painter().text(pos2(s_rect.max.x - 14.0, ver_y + 1.0), egui::Align2::RIGHT_CENTER, mode_lbl.as_ref(), FontId::proportional(10.5), pal.text_muted);
            } else {
                s_ui.painter().text(pos2(s_rect.min.x + 12.0, ver_y - 14.0), egui::Align2::LEFT_CENTER, ver_lbl, FontId::monospace(10.5), pal.text_muted);
                s_ui.painter().text(pos2(s_rect.min.x + 12.0, ver_y + 1.0), egui::Align2::LEFT_CENTER, mode_lbl.as_ref(), FontId::proportional(10.5), pal.text_muted);
            }
        }

        // --- Content Pane ---
        let mut c_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(content_rect)
                .layout(Layout::top_down(Align::Min)),
        );

        let cur_tab = self.settings_tab;
        let heading = if filtering {
            t(lang, "نتائج البحث في الإعدادات", "Search results")
        } else {
            match cur_tab {
                SettingsTab::All => t(lang, "كل الإعدادات", "All settings"),
                SettingsTab::Appearance => t(lang, "المظهر", "Appearance"),
                SettingsTab::Search => t(lang, "البحث", "Search"),
                SettingsTab::System => t(lang, "النظام", "System"),
                SettingsTab::Index => t(lang, "الفهرس والتحديثات", "Index & updates"),
            }
        };
        let subheading = if filtering {
            None
        } else {
            Some(match cur_tab {
                SettingsTab::All => t(lang, "تحكم بالمظهر والبحث والنظام والفهرس من مكان واحد", "Language, theme, search, system shortcuts, and indexing"),
                SettingsTab::Appearance => t(lang, "اللغة والسمة وعتامة النافذة وطريقة العرض", "Language, theme, window opacity, and display options"),
                SettingsTab::Search => t(lang, "مصادر البحث والحاسبة والحافظة وفهرسة المستندات محلياً", "Search scope, calculator, clipboard, and offline document index"),
                SettingsTab::System => t(lang, "التشغيل التلقائي واختصار الظهور وتكامل المستكشف", "Startup, global hotkey, Explorer menu, and shortcuts"),
                SettingsTab::Index => t(lang, "المسارات المفهرسة والاستثناءات وإصدار التطبيق", "Indexed folders, exclusions, cache, and updates"),
            })
        };

        // Top section header (start = RIGHT in Arabic, end = LEFT in Arabic)
        let hdr_h = if subheading.is_some() { 44.0 } else { 32.0 };
        let (h_rect, _) = c_ui.allocate_exact_size(vec2(content_rect.width(), hdr_h), Sense::hover());
        let done_w = 68.0_f32;
        let card_span = (content_rect.width() - 14.0).clamp(260.0, 860.0);
        let done_rect = if rtl {
            Rect::from_min_size(pos2(h_rect.max.x - card_span - 14.0, h_rect.min.y + 4.0), vec2(done_w, 28.0))
        } else {
            Rect::from_min_size(pos2(h_rect.min.x + card_span - done_w, h_rect.min.y + 4.0), vec2(done_w, 28.0))
        };
        let done_resp = c_ui.interact(done_rect, c_ui.id().with("set_done_btn"), Sense::click());
        let done_fill = if done_resp.hovered() {
            pal.glass_row_selected
        } else {
            pal.glass_chip
        };
        c_ui.painter().rect(
            done_rect,
            CornerRadius::same(8),
            done_fill,
            Stroke::new(0.8_f32, if done_resp.hovered() { pal.border_bright } else { pal.border_soft }),
            StrokeKind::Inside,
        );
        c_ui.painter().text(
            done_rect.center(),
            egui::Align2::CENTER_CENTER,
            t(lang, "تم", "Done").as_ref(),
            medium_font(12.0),
            pal.text_strong,
        );
        if done_resp.clicked() {
            self.active_overlay = ActiveOverlay::None;
            self.focus_search_box = true;
        }

        if rtl {
            c_ui.painter().text(
                pos2(h_rect.max.x - 14.0, h_rect.min.y + 13.0),
                egui::Align2::RIGHT_CENTER,
                heading.as_ref(),
                medium_font(17.0),
                pal.text_strong,
            );
            if let Some(sub) = &subheading {
                c_ui.painter().text(
                    pos2(h_rect.max.x - 14.0, h_rect.min.y + 33.0),
                    egui::Align2::RIGHT_CENTER,
                    sub.as_ref(),
                    FontId::proportional(11.5),
                    pal.text_muted,
                );
            }
        } else {
            c_ui.painter().text(
                pos2(h_rect.min.x, h_rect.min.y + 13.0),
                egui::Align2::LEFT_CENTER,
                heading.as_ref(),
                medium_font(17.0),
                pal.text_strong,
            );
            if let Some(sub) = &subheading {
                c_ui.painter().text(
                    pos2(h_rect.min.x, h_rect.min.y + 33.0),
                    egui::Align2::LEFT_CENTER,
                    sub.as_ref(),
                    FontId::proportional(11.5),
                    pal.text_muted,
                );
            }
        }

        c_ui.add_space(10.0);

        let show_tab = |tab: SettingsTab| filtering || cur_tab == SettingsTab::All || cur_tab == tab;
        let mut changed = false;
        let mut rendered_any_card = false;

        // Compact mobile/narrow fallback tabs when window < 700px
        if !two_col && !filtering {
            let track_w = c_ui.available_width();
            let slot_w = (track_w - 6.0) / (tabs.len() as f32);
            let (track_rect, _) = c_ui.allocate_exact_size(vec2(track_w, 32.0), Sense::hover());
            c_ui.painter().rect_filled(track_rect, CornerRadius::same(9), pal.glass_chip);
            for (i, (tab, ar, en)) in tabs.iter().enumerate() {
                let visual_idx = if rtl { tabs.len() - 1 - i } else { i };
                let r = Rect::from_min_size(
                    pos2(track_rect.min.x + 3.0 + (visual_idx as f32) * slot_w, track_rect.min.y + 3.0),
                    vec2(slot_w, 26.0),
                );
                let active = self.settings_tab == *tab;
                let resp = c_ui.interact(r, c_ui.id().with(("set_tab_sm", i)), Sense::click());
                if active {
                    c_ui.painter().rect(r, CornerRadius::same(7), pal.glass_row_selected, Stroke::new(0.8_f32, pal.border_soft), StrokeKind::Inside);
                }
                c_ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, t(lang, ar, en).as_ref(), if active { medium_font(11.5) } else { FontId::proportional(11.5) }, if active { pal.text_strong } else { pal.text_secondary });
                if resp.clicked() {
                    self.settings_tab = *tab;
                }
            }
            c_ui.add_space(12.0);
        }

        ScrollArea::vertical()
            .id_salt("settings_integrated_scroll")
            .auto_shrink([false, false])
            .show(&mut c_ui, |ui| {
                let inner_w = (ui.available_width() - 14.0).clamp(260.0, 860.0);
                let offset_x = if rtl { (ui.available_width() - 14.0 - inner_w).max(0.0) } else { 0.0 };
                ui.horizontal(|ui| {
                    if offset_x > 1.0 {
                        ui.add_space(offset_x);
                    }
                    ui.allocate_ui_with_layout(vec2(inner_w, ui.available_height()), Layout::top_down(Align::Min), |ui| {
                        ui.set_min_width(inner_w);
                        ui.set_max_width(inner_w);

                        // --- Section 1: Appearance & Window ---
                        let k_lang = "language arabic english لغة عربي واجهة";
                        let k_theme = "theme light dark porcelain glacial style design ثيم مظهر سمة فاتح داكن";
                        let k_mini = "mini mode default startup window full وضع مصغر كامل نافذة";
                        let k_opacity = "glass opacity transparency blur شفافية زجاج وضوح";
                        let k_thumbs = "thumbnails images videos list مصغرات صور فيديو";
                        let k_preview = "preview inspector live full معاينة لوحة";
                        let k_reset_win = "reset window position center إعادة ضبط موضع النافذة";
                        let any_c1 = show_tab(SettingsTab::Appearance)
                            && (matches(k_lang) || matches(k_theme) || matches(k_mini) || matches(k_opacity) || matches(k_thumbs) || matches(k_preview) || matches(k_reset_win));

                        if any_c1 {
                            rendered_any_card = true;
                            settings_section_card(ui, t(lang, "المظهر والنافذة", "Appearance & window").as_ref(), rtl, pal, |ui| {
                                let mut first = true;
                                if matches(k_lang) {
                                    first = false;
                                    let active_idx = if self.config.lang == AppLang::En { 0 } else { 1 };
                                    if let Some(pick) = settings_segmented_row(
                                        ui,
                                        "set_lang_seg",
                                        t(lang, "لغة الواجهة", "Interface language").as_ref(),
                                        t(lang, "تنعكس اتجاهات الواجهة تلقائياً بين العربية والإنجليزية", "Automatically mirrors layout direction for Arabic").as_ref(),
                                        &[("English", false), ("العربية", true)],
                                        active_idx,
                                        rtl,
                                        pal,
                                    ) {
                                        let next_lang = if pick == 0 { AppLang::En } else { AppLang::Ar };
                                        if self.config.lang != next_lang {
                                            self.config.lang = next_lang;
                                            self.anim_sort_init = false;
                                            changed = true;
                                        }
                                    }
                                }
                                if matches(k_theme) {
                                    if !first { settings_divider(ui, pal); }
                                    first = false;
                                    let active_idx = if self.config.theme == AppTheme::PorcelainLight { 0 } else { 1 };
                                    let lbl_l = if rtl { "فاتح" } else { "Light" };
                                    let lbl_d = if rtl { "داكن" } else { "Dark" };
                                    if let Some(pick) = settings_segmented_row(
                                        ui,
                                        "set_theme_seg",
                                        t(lang, "سمة التصميم", "Theme").as_ref(),
                                        t(lang, "تطابق تام في التخطيط بين الوضع الفاتح والداكن", "Identical layout geometry across light and dark modes").as_ref(),
                                        &[(lbl_l, rtl), (lbl_d, rtl)],
                                        active_idx,
                                        rtl,
                                        pal,
                                    ) {
                                        let next_th = if pick == 0 { AppTheme::PorcelainLight } else { AppTheme::GlacialDark };
                                        if self.config.theme != next_th {
                                            self.config.theme = next_th;
                                            self.anim_sort_init = false;
                                            apply_glacial_style(ctx, self.config.theme, self.config.glass_opacity);
                                            changed = true;
                                        }
                                    }
                                }
                                if matches(k_opacity) {
                                    if !first { settings_divider(ui, pal); }
                                    first = false;
                                    let pct = format!("{:.0}%", self.config.glass_opacity * 100.0);
                                    let op_changed = settings_row_with_control(
                                        ui,
                                        rtl,
                                        t(lang, "عتامة النافذة", "Window opacity").as_ref(),
                                        t(lang, "ارفع القيمة إلى 100% لإخفاء الخلفية تماماً", "Set to 100% for a completely solid surface").as_ref(),
                                        pal,
                                        200.0,
                                        |ui| {
                                            if rtl {
                                                ui.label(RichText::new(&pct).monospace().size(12.0).color(pal.text_secondary));
                                                ui.add_space(8.0);
                                                glass_slider_dir(ui, &mut self.config.glass_opacity, 0.55..=1.00, 140.0, true, pal).changed()
                                            } else {
                                                let c = glass_slider_dir(ui, &mut self.config.glass_opacity, 0.55..=1.00, 140.0, false, pal).changed();
                                                ui.add_space(8.0);
                                                ui.label(RichText::new(&pct).monospace().size(12.0).color(pal.text_secondary));
                                                c
                                            }
                                        },
                                    );
                                    if op_changed {
                                        apply_glacial_style(ctx, self.config.theme, self.config.glass_opacity);
                                        changed = true;
                                    }
                                }
                                if matches(k_mini) {
                                    if !first { settings_divider(ui, pal); }
                                    first = false;
                                    changed |= toggle_row_dir(
                                        ui,
                                        rtl,
                                        t(lang, "البدء بالوضع المصغّر", "Start in mini mode").as_ref(),
                                        t(lang, "فتح نافذة بحث سريعة ومضغوطة عند التشغيل مع إمكانية التوسيع عبر Ctrl+E", "Launch compact floating finder; expand with Ctrl+E").as_ref(),
                                        &mut self.config.start_in_mini_mode,
                                        pal,
                                    );
                                }
                                if matches(k_thumbs) {
                                    if !first { settings_divider(ui, pal); }
                                    first = false;
                                    changed |= toggle_row_dir(
                                        ui,
                                        rtl,
                                        t(lang, "مصغّرات الصور والفيديو", "Inline thumbnails").as_ref(),
                                        t(lang, "عرض معاينة مصغّرة بجانب ملفات الوسائط في القائمة", "Show preview thumbnails next to media rows").as_ref(),
                                        &mut self.config.show_thumbnails_in_list,
                                        pal,
                                    );
                                }
                                if matches(k_preview) {
                                    if !first { settings_divider(ui, pal); }
                                    first = false;
                                    changed |= toggle_row_dir(
                                        ui,
                                        rtl,
                                        t(lang, "لوحة المعاينة الجانبية", "Live preview panel").as_ref(),
                                        t(lang, "إظهار تفاصيل الصور والمستندات والملفات النصية في الوضع الكامل", "Show media, document, and text inspector in full mode").as_ref(),
                                        &mut self.config.show_preview_in_full,
                                        pal,
                                    );
                                }
                                if matches(k_reset_win) {
                                    if !first { settings_divider(ui, pal); }
                                    settings_row_with_control(
                                        ui,
                                        rtl,
                                        t(lang, "موضع وحجم النافذة", "Window position & size").as_ref(),
                                        t(lang, "إعادة الأبعاد والموقع إلى الوضع الافتراضي", "Restore default centered dimensions").as_ref(),
                                        pal,
                                        110.0,
                                        |ui| {
                                            if settings_action_btn(ui, t(lang, "إعادة ضبط", "Reset layout").as_ref(), false, pal).clicked() {
                                                self.config.window_pos = None;
                                                self.config.mini_size = None;
                                                self.config.full_size = None;
                                                changed = true;
                                                ctx.send_viewport_cmd(ViewportCommand::InnerSize(
                                                    if self.is_full_mode {
                                                        vec2(FULL_SIZE[0], FULL_SIZE[1])
                                                    } else {
                                                        let sz = self.mini_size();
                                                        vec2(sz[0], sz[1])
                                                    },
                                                ));
                                                self.toast(if rtl { "تمت إعادة ضبط أبعاد النافذة" } else { "Window layout reset to default" });
                                            }
                                            false
                                        },
                                    );
                                }
                            });
                            ui.add_space(16.0);
                        }

                        // --- Section 2: Search & Productivity ---
                        let k_sys_search = "windows settings apps system search تطبيقات إعدادات ويندوز";
                        let k_calc = "calculator math expressions unit convert حاسبة تحويل وحدات";
                        let k_clip = "clipboard history snippets حافظة نسخ";
                        let k_doc_idx = "document semantic description content local offline وصف محتوى مستندات معنى محلي";
                        let k_max = "max results limit performance عدد النتائج حد أداء";
                        let k_history = "recent search history clear سجل البحث مسح";
                        let any_c2 = show_tab(SettingsTab::Search)
                            && (matches(k_sys_search) || matches(k_calc) || matches(k_clip) || matches(k_doc_idx) || matches(k_max) || matches(k_history));

                        if any_c2 {
                            rendered_any_card = true;
                            settings_section_card(ui, t(lang, "البحث والإنتاجية", "Search & productivity").as_ref(), rtl, pal, |ui| {
                                let mut first = true;
                                if matches(k_sys_search) {
                                    first = false;
                                    changed |= toggle_row_dir(
                                        ui,
                                        rtl,
                                        t(lang, "تطبيقات وإعدادات Windows", "Windows settings & apps").as_ref(),
                                        t(lang, "إدراج أدوات النظام وتطبيقات قائمة ابدأ ضمن نتائج البحث", "Include Windows settings, Start Menu apps, and tools").as_ref(),
                                        &mut self.config.search_system_and_settings,
                                        pal,
                                    );
                                }
                                if matches(k_calc) {
                                    if !first { settings_divider(ui, pal); }
                                    first = false;
                                    changed |= toggle_row_dir(
                                        ui,
                                        rtl,
                                        t(lang, "الحاسبة ومحوّل الوحدات", "Calculator & unit converter").as_ref(),
                                        t(lang, "احسب مباشرة في شريط البحث مثل =1920*1080 أو =500mb to gb", "Evaluate =1920*1080 or =500mb to gb inline").as_ref(),
                                        &mut self.config.enable_calculator,
                                        pal,
                                    );
                                }
                                if matches(k_clip) {
                                    if !first { settings_divider(ui, pal); }
                                    first = false;
                                    if toggle_row_dir(
                                        ui,
                                        rtl,
                                        t(lang, "سجل الحافظة", "Clipboard history").as_ref(),
                                        t(lang, "الاحتفاظ بآخر 40 نصاً منسوخاً للوصول السريع عبر Ctrl+Shift+V", "Keep last 40 copied snippets (Ctrl+Shift+V)").as_ref(),
                                        &mut self.config.enable_clipboard_history,
                                        pal,
                                    ) {
                                        self.clipboard_history.set_enabled(self.config.enable_clipboard_history);
                                        changed = true;
                                    }
                                }
                                if matches(k_doc_idx) {
                                    if !first { settings_divider(ui, pal); }
                                    first = false;
                                    let mut doc_on = self.config.enable_local_doc_index;
                                    if toggle_row_dir(
                                        ui,
                                        rtl,
                                        t(lang, "فهرسة محتوى المستندات محلياً", "Local document indexing").as_ref(),
                                        t(lang, "بحث محلي دون إنترنت بالوصف والمحتوى في المستندات والتنزيلات وسطح المكتب", "Offline AR+EN content index for Documents, Desktop, and Downloads").as_ref(),
                                        &mut doc_on,
                                        pal,
                                    ) {
                                        self.config.enable_local_doc_index = doc_on;
                                        changed = true;
                                        if doc_on {
                                            self.semantic.start_sync(self.config.clone());
                                        }
                                    }
                                    let is_sync = self.semantic.indexing.load(std::sync::atomic::Ordering::Relaxed);
                                    let cnt = self.semantic.indexed_count.load(std::sync::atomic::Ordering::Relaxed);
                                    let st_lbl = if is_sync {
                                        if rtl { shape_rtl(&format!("جاري الفهرسة المحلية ({} مستند)", cnt)).into_owned() } else { format!("Indexing locally ({} docs)", cnt) }
                                    } else if rtl {
                                        shape_rtl(&format!("{} مستند مفهرس محلياً", cnt)).into_owned()
                                    } else {
                                        format!("{} documents indexed locally", cnt)
                                    };
                                    ui.add_space(4.0);
                                    settings_row_with_control(
                                        ui,
                                        rtl,
                                        "",
                                        &st_lbl,
                                        pal,
                                        110.0,
                                        |ui| {
                                            let btn = ui.add_enabled(
                                                !is_sync && self.config.enable_local_doc_index,
                                                egui::Button::new(
                                                    RichText::new(t(lang, "تحديث الفهرس", "Sync now").as_ref())
                                                        .font(medium_font(11.5))
                                                        .color(if !is_sync && self.config.enable_local_doc_index { pal.text_primary } else { pal.text_muted }),
                                                )
                                                .fill(pal.glass_chip)
                                                .stroke(Stroke::new(0.7_f32, pal.border_soft))
                                                .corner_radius(CornerRadius::same(7))
                                                .min_size(vec2(88.0, 26.0)),
                                            );
                                            if btn.clicked() {
                                                self.semantic.start_sync(self.config.clone());
                                            }
                                            false
                                        },
                                    );
                                }
                                if matches(k_max) {
                                    if !first { settings_divider(ui, pal); }
                                    first = false;
                                    let max_str = format!("{}", self.config.max_results);
                                    let m_changed = settings_row_with_control(
                                        ui,
                                        rtl,
                                        t(lang, "الحد الأقصى للنتائج", "Max sorted results").as_ref(),
                                        t(lang, "قيمة أقل تعني عرضاً أسرع للاستعلامات الواسعة", "Lower keeps broad searches snappier").as_ref(),
                                        pal,
                                        200.0,
                                        |ui| {
                                            let mut fval = self.config.max_results as f32;
                                            let c = if rtl {
                                                ui.label(RichText::new(&max_str).monospace().size(12.0).color(pal.text_secondary));
                                                ui.add_space(8.0);
                                                glass_slider_dir(ui, &mut fval, 300.0..=5000.0, 140.0, true, pal).changed()
                                            } else {
                                                let r = glass_slider_dir(ui, &mut fval, 300.0..=5000.0, 140.0, false, pal).changed();
                                                ui.add_space(8.0);
                                                ui.label(RichText::new(&max_str).monospace().size(12.0).color(pal.text_secondary));
                                                r
                                            };
                                            if c {
                                                self.config.max_results = (fval / 100.0).round() as usize * 100;
                                                self.config.max_results = self.config.max_results.clamp(300, 5000);
                                            }
                                            c
                                        },
                                    );
                                    if m_changed { changed = true; }
                                }
                                if matches(k_history) {
                                    if !first { settings_divider(ui, pal); }
                                    let count = self.config.recent_queries.len();
                                    let sub_lbl = if rtl {
                                        shape_rtl(&format!("{} عملية بحث محفوظة", count)).into_owned()
                                    } else {
                                        format!("{} saved queries", count)
                                    };
                                    settings_row_with_control(
                                        ui,
                                        rtl,
                                        t(lang, "سجل البحث السابق", "Recent search history").as_ref(),
                                        &sub_lbl,
                                        pal,
                                        110.0,
                                        |ui| {
                                            if ui
                                                .add_enabled(
                                                    count > 0,
                                                    egui::Button::new(
                                                        RichText::new(t(lang, "مسح السجل", "Clear history").as_ref())
                                                            .font(medium_font(11.5))
                                                            .color(if count > 0 { pal.text_primary } else { pal.text_muted }),
                                                    )
                                                    .fill(pal.glass_chip)
                                                    .stroke(Stroke::new(0.7_f32, pal.border_soft))
                                                    .corner_radius(CornerRadius::same(7))
                                                    .min_size(vec2(88.0, 26.0)),
                                                )
                                                .clicked()
                                            {
                                                self.config.recent_queries.clear();
                                                changed = true;
                                                self.toast(if rtl { "تم مسح سجل البحث" } else { "Search history cleared" });
                                            }
                                            false
                                        },
                                    );
                                }
                            });
                            ui.add_space(16.0);
                        }

                        // --- Section 3: System & Shortcuts ---
                        let k_startup = "startup autostart windows boot تشغيل تلقائي بدء";
                        let k_blur = "auto hide blur focus إخفاء تلقائي فقدان التركيز";
                        let k_ctx_menu = "explorer menu context right click مستكشف قائمة كليك يمين";
                        let k_hotkey = "hotkey shortcut key اختصار تشغيل عام";
                        let k_shortcuts = "desktop start menu shortcuts install اختصارات سطح المكتب قائمة ابدأ";
                        let any_c3 = show_tab(SettingsTab::System)
                            && (matches(k_startup) || matches(k_blur) || matches(k_ctx_menu) || matches(k_hotkey) || matches(k_shortcuts));

                        if any_c3 {
                            rendered_any_card = true;
                            settings_section_card(ui, t(lang, "النظام والاختصارات", "System & shortcuts").as_ref(), rtl, pal, |ui| {
                                let mut first = true;
                                if matches(k_startup) {
                                    first = false;
                                    let mut sw = self.config.start_with_windows;
                                    if toggle_row_dir(
                                        ui,
                                        rtl,
                                        t(lang, "التشغيل مع Windows", "Start with Windows").as_ref(),
                                        t(lang, "تشغيل الخدمة الخفيفة تلقائياً في الخلفية عند تسجيل الدخول", "Launch the lightweight tray daemon on sign-in").as_ref(),
                                        &mut sw,
                                        pal,
                                    ) {
                                        match set_start_with_windows(sw) {
                                            Ok(()) => {
                                                self.config.start_with_windows = sw;
                                                changed = true;
                                                self.toast(if rtl {
                                                    if sw { "تم تفعيل التشغيل التلقائي" } else { "تم إيقاف التشغيل التلقائي" }
                                                } else if sw { "Startup enabled" } else { "Startup disabled" });
                                            }
                                            Err(e) => self.toast(format!("Startup error: {}", e)),
                                        }
                                    }
                                }
                                if matches(k_blur) {
                                    if !first { settings_divider(ui, pal); }
                                    first = false;
                                    changed |= toggle_row_dir(
                                        ui,
                                        rtl,
                                        t(lang, "الإخفاء عند فقدان التركيز", "Auto-hide on blur").as_ref(),
                                        t(lang, "إخفاء النافذة تلقائياً عند النقر خارجها", "Hide automatically when clicking another window").as_ref(),
                                        &mut self.config.auto_hide_on_blur,
                                        pal,
                                    );
                                }
                                if matches(k_ctx_menu) {
                                    if !first { settings_divider(ui, pal); }
                                    first = false;
                                    let mut cm = self.config.explorer_context_menu;
                                    if toggle_row_dir(
                                        ui,
                                        rtl,
                                        t(lang, "قائمة زر الفأرة الأيمن للمستكشف", "Explorer context menu").as_ref(),
                                        t(lang, "إضافة خيار البحث داخل المجلد مباشرة من مستكشف Windows", "Add \"Search here with BlinkFind\" to folder menus").as_ref(),
                                        &mut cm,
                                        pal,
                                    ) {
                                        match set_explorer_context_menu(cm, APP_ICON_ICO_BYTES) {
                                            Ok(()) => {
                                                self.config.explorer_context_menu = cm;
                                                changed = true;
                                                self.toast(if rtl {
                                                    if cm { "تمت الإضافة لقائمة مستكشف الملفات" } else { "تمت الإزالة من قائمة مستكشف الملفات" }
                                                } else if cm { "Added to Explorer context menu" } else { "Removed from Explorer context menu" });
                                            }
                                            Err(e) => self.toast(format!("Context menu error: {}", e)),
                                        }
                                    }
                                }
                                if matches(k_hotkey) {
                                    if !first { settings_divider(ui, pal); }
                                    first = false;
                                    settings_row_with_control(
                                        ui,
                                        rtl,
                                        t(lang, "اختصار التشغيل العام", "Global hotkey").as_ref(),
                                        t(lang, "يستدعي نافذة البحث من أي تطبيق", "Summon BlinkFind from anywhere").as_ref(),
                                        pal,
                                        210.0,
                                        |ui| {
                                            if rtl {
                                                if settings_action_btn(ui, t(lang, "تطبيق", "Apply").as_ref(), true, pal).clicked() {
                                                    let spec = self.hotkey_input.clone();
                                                    self.apply_new_hotkey(&spec);
                                                }
                                                ui.add_space(6.0);
                                                ui.add_sized(
                                                    vec2(116.0, 26.0),
                                                    TextEdit::singleline(&mut self.hotkey_input)
                                                        .margin(Margin::symmetric(8, 5))
                                                        .font(FontId::monospace(11.5))
                                                        .hint_text("Alt+Space"),
                                                );
                                            } else {
                                                ui.add_sized(
                                                    vec2(116.0, 26.0),
                                                    TextEdit::singleline(&mut self.hotkey_input)
                                                        .font(FontId::monospace(11.5))
                                                        .hint_text("Alt+Space"),
                                                );
                                                ui.add_space(6.0);
                                                if settings_action_btn(ui, t(lang, "تطبيق", "Apply").as_ref(), true, pal).clicked() {
                                                    let spec = self.hotkey_input.clone();
                                                    self.apply_new_hotkey(&spec);
                                                }
                                            }
                                            false
                                        },
                                    );
                                    ui.add_space(8.0);
                                    ui.with_layout(if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) }, |ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        for preset in ["Alt+Space", "Ctrl+Space", "Ctrl+Shift+F", "F9"] {
                                            let active = self.config.hotkey_label.eq_ignore_ascii_case(preset);
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(preset)
                                                            .monospace()
                                                            .size(11.0)
                                                            .color(if active { pal.ice_accent } else { pal.text_secondary }),
                                                    )
                                                    .fill(if active { pal.glass_row_selected } else { pal.glass_chip })
                                                    .stroke(Stroke::new(0.8_f32, if active { pal.ice_accent } else { pal.border_soft }))
                                                    .corner_radius(CornerRadius::same(6)),
                                                )
                                                .clicked()
                                            {
                                                self.apply_new_hotkey(preset);
                                            }
                                        }
                                    });
                                }
                                if matches(k_shortcuts) {
                                    if !first { settings_divider(ui, pal); }
                                    settings_row_with_control(
                                        ui,
                                        rtl,
                                        t(lang, "اختصارات النظام", "Desktop & start shortcuts").as_ref(),
                                        t(lang, "تحديث أيقونة التطبيق على سطح المكتب وقائمة ابدأ", "Install or refresh Start Menu and Desktop links").as_ref(),
                                        pal,
                                        130.0,
                                        |ui| {
                                            if settings_action_btn(ui, t(lang, "إنشاء أو تحديث", "Install / update").as_ref(), false, pal).clicked() {
                                                match install_desktop_and_start_shortcuts(APP_ICON_ICO_BYTES) {
                                                    Ok(msg) => self.toast(msg),
                                                    Err(e) => self.toast(e),
                                                }
                                            }
                                            false
                                        },
                                    );
                                    ui.add_space(10.0);
                                    let shortcuts: &[(&str, &str, &str)] = &[
                                        (self.config.hotkey_label.as_str(), "إظهار أو إخفاء", "Show / hide"),
                                        ("Ctrl+Space", "معاينة سريعة", "Quick look"),
                                        ("Ctrl+Shift+V", "سجل الحافظة", "Clipboard"),
                                        ("Ctrl+E", "مصغّر أو كامل", "Mini / full"),
                                        ("Tab", "المعاينة الجانبية", "Preview"),
                                        ("Ctrl+↵", "فتح في المستكشف", "Explorer"),
                                    ];
                                    for chunk in shortcuts.chunks(3) {
                                        ui.with_layout(if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) }, |ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            for (key, ar, en) in chunk {
                                                egui::Frame::NONE
                                                    .fill(pal.glass_chip)
                                                    .stroke(Stroke::new(0.7_f32, pal.border_soft))
                                                    .corner_radius(CornerRadius::same(6))
                                                    .inner_margin(Margin::symmetric(8, 4))
                                                    .show(ui, |ui| {
                                                        ui.horizontal(|ui| {
                                                            ui.spacing_mut().item_spacing.x = 6.0;
                                                            if rtl {
                                                                ui.label(RichText::new(t(lang, ar, en).as_ref()).size(11.0).color(pal.text_secondary));
                                                                ui.label(RichText::new(*key).monospace().size(10.5).color(pal.text_strong));
                                                            } else {
                                                                ui.label(RichText::new(*key).monospace().size(10.5).color(pal.text_strong));
                                                                ui.label(RichText::new(t(lang, ar, en).as_ref()).size(11.0).color(pal.text_secondary));
                                                            }
                                                        });
                                                    });
                                            }
                                        });
                                        ui.add_space(6.0);
                                    }
                                }
                            });
                            ui.add_space(16.0);
                        }

                        // --- Section 4: Index & Storage ---
                        let k_status = "index rebuild cache clear storage فهرس فهرسة كاش مسح إعادة";
                        let k_roots = "indexed folders drives browse مسارات مجلدات أقراص استعراض";
                        let k_excl = "exclusions exclude ignore patterns استثناء استثناءات تجاهل";
                        let any_c4 = show_tab(SettingsTab::Index)
                            && (matches(k_status) || matches(k_roots) || matches(k_excl));

                        if any_c4 {
                            rendered_any_card = true;
                            settings_section_card(ui, t(lang, "الفهرس والتخزين", "Index & storage").as_ref(), rtl, pal, |ui| {
                                let mut first = true;
                                if matches(k_status) {
                                    first = false;
                                    let idx_sub = if rtl {
                                        shape_rtl(&format!("{} ملف • {} مجلد • {}", compact_count(self.store.len()), compact_count(self.store.dir_spans().len()), self.index_mode.badge())).into_owned()
                                    } else {
                                        format!("{} files • {} folders • {}", compact_count(self.store.len()), compact_count(self.store.dir_spans().len()), self.index_mode.badge())
                                    };
                                    settings_row_with_control(
                                        ui,
                                        rtl,
                                        t(lang, "حالة الفهرس", "Index status").as_ref(),
                                        &idx_sub,
                                        pal,
                                        210.0,
                                        |ui| {
                                            if rtl {
                                                if settings_action_btn(ui, t(lang, "إعادة الفهرسة", "Rebuild").as_ref(), true, pal).clicked() {
                                                    self.settings_index_dirty = false;
                                                    self.indexer.rebuild(self.config.clone());
                                                    self.toast("جاري إعادة فهرسة الملفات");
                                                }
                                                ui.add_space(6.0);
                                                if settings_action_btn(ui, t(lang, "مسح الكاش", "Clear cache").as_ref(), false, pal).clicked() {
                                                    self.store.mark_mmap_delete_on_drop();
                                                    self.store = Arc::new(IndexStore::default());
                                                    let _ = cache::clear_cache();
                                                    self.settings_index_dirty = false;
                                                    self.indexer.rebuild(self.config.clone());
                                                    self.toast("تم مسح الكاش وإعادة الفهرسة");
                                                }
                                            } else {
                                                if settings_action_btn(ui, t(lang, "مسح الكاش", "Clear cache").as_ref(), false, pal).clicked() {
                                                    self.store.mark_mmap_delete_on_drop();
                                                    self.store = Arc::new(IndexStore::default());
                                                    let _ = cache::clear_cache();
                                                    self.settings_index_dirty = false;
                                                    self.indexer.rebuild(self.config.clone());
                                                    self.toast("Cache cleared — rebuilding");
                                                }
                                                ui.add_space(6.0);
                                                if settings_action_btn(ui, t(lang, "إعادة الفهرسة", "Rebuild").as_ref(), true, pal).clicked() {
                                                    self.settings_index_dirty = false;
                                                    self.indexer.rebuild(self.config.clone());
                                                    self.toast("Rebuilding index");
                                                }
                                            }
                                            false
                                        },
                                    );
                                    if self.settings_index_dirty {
                                        ui.add_space(4.0);
                                        ui.with_layout(if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) }, |ui| {
                                            ui.label(
                                                RichText::new(
                                                    t(
                                                        lang,
                                                        "تم تعديل المسارات أو الاستثناءات، اضغط «إعادة الفهرسة» لتطبيق التغييرات",
                                                        "Folders or exclusions changed — click Rebuild to apply",
                                                    )
                                                    .as_ref(),
                                                )
                                                .size(11.0)
                                                .color(pal.ice_accent),
                                            );
                                        });
                                    }
                                }
                                if matches(k_roots) {
                                    if !first { settings_divider(ui, pal); }
                                    first = false;
                                    ui.with_layout(if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) }, |ui| {
                                        ui.label(RichText::new(t(lang, "المجلدات المفهرسة (فارغ يعني كل الأقراص المحلية)", "Indexed folders (empty indexes all local drives)").as_ref()).size(12.5).color(pal.text_primary));
                                    });
                                    ui.add_space(6.0);
                                    let mut rem_root = None;
                                    for (i, r) in self.config.indexed_roots.iter().enumerate() {
                                        ui.with_layout(if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) }, |ui| {
                                            ui.label(RichText::new(r).monospace().size(11.5).color(pal.text_secondary));
                                            if ui.add(egui::Button::new(RichText::new("×").size(12.0).color(pal.text_muted)).frame(false)).clicked() {
                                                rem_root = Some(i);
                                            }
                                        });
                                    }
                                    if let Some(i) = rem_root {
                                        self.config.indexed_roots.remove(i);
                                        self.settings_index_dirty = true;
                                        changed = true;
                                    }
                                    ui.with_layout(if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) }, |ui| {
                                        let field_w = (ui.available_width() - 168.0).max(120.0);
                                        ui.add_sized(vec2(field_w, 26.0), TextEdit::singleline(&mut self.new_root_input).hint_text(r"D:\Projects"));
                                        if settings_action_btn(ui, t(lang, "إضافة", "Add").as_ref(), false, pal).clicked() {
                                            let v = self.new_root_input.trim().to_string();
                                            if !v.is_empty() && !self.config.indexed_roots.iter().any(|x| x.eq_ignore_ascii_case(&v)) {
                                                self.config.indexed_roots.push(v);
                                                self.new_root_input.clear();
                                                self.settings_index_dirty = true;
                                                changed = true;
                                            }
                                        }
                                        if settings_action_btn(ui, t(lang, "استعراض", "Browse").as_ref(), false, pal).clicked() {
                                            if let Some(dir) = pick_folder_dialog("Select folder to index in BlinkFind") {
                                                if !self.config.indexed_roots.iter().any(|x| x.eq_ignore_ascii_case(&dir)) {
                                                    self.config.indexed_roots.push(dir);
                                                    self.settings_index_dirty = true;
                                                    changed = true;
                                                }
                                            }
                                        }
                                    });
                                }
                                if matches(k_excl) {
                                    if !first { settings_divider(ui, pal); }
                                    ui.with_layout(if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) }, |ui| {
                                        ui.label(RichText::new(t(lang, "أنماط المسارات المستثناة (فارغ يعني بدون استثناء)", "Excluded path patterns (empty indexes everything)").as_ref()).size(12.5).color(pal.text_primary));
                                    });
                                    ui.add_space(6.0);
                                    let mut rem_ex = None;
                                    ui.with_layout(if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) }, |ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        for (i, ex) in self.config.exclusions.iter().enumerate() {
                                            egui::Frame::NONE
                                                .fill(pal.glass_chip)
                                                .stroke(Stroke::new(0.7_f32, pal.border_soft))
                                                .corner_radius(CornerRadius::same(6))
                                                .inner_margin(Margin::symmetric(8, 3))
                                                .show(ui, |ui| {
                                                    ui.horizontal(|ui| {
                                                        ui.label(RichText::new(ex).monospace().size(11.0).color(pal.text_secondary));
                                                        if ui.add(egui::Button::new(RichText::new("×").size(11.0).color(pal.text_muted)).frame(false)).clicked() {
                                                            rem_ex = Some(i);
                                                        }
                                                    });
                                                });
                                        }
                                    });
                                    if let Some(i) = rem_ex {
                                        self.config.exclusions.remove(i);
                                        self.settings_index_dirty = true;
                                        changed = true;
                                    }
                                    ui.add_space(4.0);
                                    ui.with_layout(if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) }, |ui| {
                                        let field_w = (ui.available_width() - 88.0).max(120.0);
                                        ui.add_sized(vec2(field_w, 26.0), TextEdit::singleline(&mut self.new_excl_input).hint_text(r"\build\"));
                                        if settings_action_btn(ui, t(lang, "إضافة", "Add").as_ref(), false, pal).clicked() {
                                            let v = self.new_excl_input.trim().to_string();
                                            if !v.is_empty() && !self.config.exclusions.iter().any(|x| x.eq_ignore_ascii_case(&v)) {
                                                self.config.exclusions.push(v);
                                                self.new_excl_input.clear();
                                                self.settings_index_dirty = true;
                                                changed = true;
                                            }
                                        }
                                    });
                                }
                            });
                            ui.add_space(16.0);
                        }

                        // --- Section 5: Updates & About ---
                        let k_upd = "update updates version about github check تحديث تحديثات اصدار حول";
                        if show_tab(SettingsTab::Index) && matches(k_upd) {
                            rendered_any_card = true;
                            settings_section_card(ui, t(lang, "التحديثات وحول التطبيق", "Updates & about").as_ref(), rtl, pal, |ui| {
                                let sub = if is_msix_packaged() {
                                    t(lang, "تُدار التحديثات تلقائياً عبر متجر مايكروسوفت", "Updates are managed automatically by Microsoft Store").into_owned()
                                } else {
                                    match &self.updater.status {
                                        UpdateStatus::Idle => t(lang, "التحديث المباشر من GitHub جاهز", "Direct GitHub updates ready").into_owned(),
                                        UpdateStatus::Checking => t(lang, "جاري التحقق من التحديثات", "Checking for updates").into_owned(),
                                        UpdateStatus::UpToDate => t(lang, "تستخدم أحدث إصدار متوفر", "You are on the latest version").into_owned(),
                                        UpdateStatus::Available(v) => if rtl { shape_rtl(&format!("يتوفر إصدار جديد: v{}", v)).into_owned() } else { format!("New version available: v{}", v) },
                                        UpdateStatus::Downloading(f) => if rtl { shape_rtl(&format!("جاري التحميل {:.0}%", f * 100.0)).into_owned() } else { format!("Downloading update {:.0}%", f * 100.0) },
                                        UpdateStatus::Installing => t(lang, "جاري التثبيت وإعادة التشغيل", "Installing and restarting").into_owned(),
                                        UpdateStatus::Error(e) => e.message(lang).into_owned(),
                                    }
                                };
                                let title_v = format!("BlinkFind v{}", CURRENT_VERSION);
                                settings_row_with_control(
                                    ui,
                                    rtl,
                                    &title_v,
                                    &sub,
                                    pal,
                                    210.0,
                                    |ui| {
                                        if !is_msix_packaged() {
                                            if let Some(info) = self.updater.available.clone() {
                                                if !matches!(self.updater.status, UpdateStatus::Downloading(_) | UpdateStatus::Installing)
                                                    && settings_action_btn(ui, t(lang, "تحديث الآن", "Update now").as_ref(), true, pal).clicked()
                                                {
                                                    self.updater.install_update(info);
                                                }
                                                ui.add_space(6.0);
                                            }
                                            if settings_action_btn(ui, t(lang, "فحص التحديثات", "Check now").as_ref(), false, pal).clicked() {
                                                self.updater.check_in_background(0);
                                            }
                                        }
                                        false
                                    },
                                );
                                if !is_msix_packaged() {
                                    settings_divider(ui, pal);
                                    if toggle_row_dir(
                                        ui,
                                        rtl,
                                        t(lang, "التحقق التلقائي عند التشغيل", "Auto-check on startup").as_ref(),
                                        t(lang, "تنبيه هادئ داخل التطبيق عند صدور نسخة جديدة على GitHub", "Show a quiet banner when a new GitHub release is available").as_ref(),
                                        &mut self.config.auto_check_updates,
                                        pal,
                                    ) {
                                        changed = true;
                                    }
                                }
                            });
                            ui.add_space(12.0);
                        }

                        if !rendered_any_card {
                            ui.add_space(48.0);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new(t(lang, "لا توجد إعدادات مطابقة لبحثك", "No settings match your search").as_ref()).size(13.0).color(pal.text_muted));
                            });
                        }
                    });
                });
            });

        if changed {
            let _ = self.config.save();
        }
    }

    fn ui_footer(&mut self, ui: &mut Ui, ctx: &egui::Context, pal: &GlacialPalette) {
        let lang = self.config.lang;
        let rtl = lang == AppLang::Ar;
        ui.add_space(6.0);
        let (frect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());

        let live_n = self
            .indexer
            .live_count
            .load(std::sync::atomic::Ordering::Relaxed)
            .max(self.store.len());
        let shown_total = if self.demo_mode {
            self.kind_counts.iter().sum::<usize>()
        } else {
            self.store.len()
        };
        let raw_status = if let Some((ref msg, _)) = self.toast_message {
            msg.clone()
        } else if self.indexing {
            if rtl { format!("جاري الفهرسة • {} ملف", compact_count(live_n)) } else { format!("Indexing • {} files", compact_count(live_n)) }
        } else if self.query.trim().is_empty() && self.scope == SearchScope::All && self.drive_filter.is_none() {
            if rtl { format!("{} ملف مفهرس", compact_count(shown_total)) } else { format!("{} files indexed", compact_count(shown_total)) }
        } else if self.is_full_mode {
            if rtl { format!("{} نتيجة • {}", self.total_matches, self.index_mode.badge()) } else { format!("{} results  •  {}", self.total_matches, self.index_mode.badge()) }
        } else if rtl {
            format!("{} نتيجة", self.total_matches)
        } else {
            format!("{} results", self.total_matches)
        };
        let status_text = shape_rtl(&raw_status);

        if rtl {
            ui.painter().text(
                pos2(frect.max.x, frect.center().y),
                egui::Align2::RIGHT_CENTER,
                status_text.as_ref(),
                FontId::proportional(11.5),
                pal.text_muted,
            );
        } else {
            ui.painter().text(
                pos2(frect.min.x, frect.center().y),
                egui::Align2::LEFT_CENTER,
                status_text.as_ref(),
                FontId::proportional(11.5),
                pal.text_muted,
            );
        }

        let mut side_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(frect)
                .layout(if rtl {
                    Layout::left_to_right(Align::Center)
                } else {
                    Layout::right_to_left(Align::Center)
                }),
        );

        let next_lang_lbl = match lang {
            AppLang::Ar => "EN",
            AppLang::En => "AR",
        };
        if side_ui
            .add(
                egui::Button::new(
                    RichText::new(next_lang_lbl)
                        .font(medium_font(11.0))
                        .color(pal.text_muted),
                )
                .frame(false),
            )
            .on_hover_text(t(lang, "تغيير اللغة", "Switch language").as_ref())
            .clicked()
        {
            self.config.lang = match self.config.lang {
                AppLang::Ar => AppLang::En,
                AppLang::En => AppLang::Ar,
            };
            self.anim_sort_init = false;
            let _ = self.config.save();
        }

        let next_theme_lbl = match (lang, pal.is_light) {
            (AppLang::Ar, true) => shape_rtl("داكن").into_owned(),
            (AppLang::Ar, false) => shape_rtl("فاتح").into_owned(),
            (AppLang::En, true) => "Dark".into(),
            (AppLang::En, false) => "Light".into(),
        };
        if side_ui
            .add(
                egui::Button::new(
                    RichText::new(next_theme_lbl)
                        .size(11.0)
                        .color(pal.text_muted),
                )
                .frame(false),
            )
            .on_hover_text(t(lang, "تبديل السمة", "Switch theme").as_ref())
            .clicked()
        {
            self.config.theme = match self.config.theme {
                AppTheme::PorcelainLight => AppTheme::GlacialDark,
                AppTheme::GlacialDark => AppTheme::PorcelainLight,
            };
            self.anim_sort_init = false;
            apply_glacial_style(ctx, self.config.theme, self.config.glass_opacity);
            if !self.is_full_mode && !self.is_maximized {
                let sz = self.mini_size();
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(sz[0], sz[1])));
            }
            let _ = self.config.save();
        }

        if !self.is_full_mode {
            let (gr, gresp) = side_ui.allocate_exact_size(vec2(22.0, 20.0), Sense::click());
            paint_icon_gear(
                side_ui.painter(),
                gr.center(),
                5.6,
                if gresp.hovered() { pal.text_strong } else { pal.text_muted },
            );
            if gresp.on_hover_text(t(lang, "الإعدادات", "Settings").as_ref()).clicked() {
                self.active_overlay = if self.active_overlay == ActiveOverlay::Settings {
                    ActiveOverlay::None
                } else {
                    ActiveOverlay::Settings
                };
            }

            let (er, eresp) = side_ui.allocate_exact_size(vec2(22.0, 20.0), Sense::click());
            paint_icon_expand(
                side_ui.painter(),
                er.center(),
                5.0,
                if eresp.hovered() { pal.text_strong } else { pal.text_muted },
            );
            if eresp.on_hover_text(t(lang, "الوضع الكامل (Ctrl+E)", "Full workspace (Ctrl+E)").as_ref()).clicked() {
                self.active_overlay = ActiveOverlay::None;
                self.set_mode(ctx, true);
            }
        } else {
            let pairs: &[(&str, &str)] = match lang {
                AppLang::Ar => &[
                    ("↵", "فتح"),
                    ("Ctrl+↵", "المستكشف"),
                    ("Tab", "معاينة"),
                    ("Ctrl+E", "مصغّر"),
                ],
                AppLang::En => &[
                    ("Ctrl+E", "Mini"),
                    ("Tab", "Preview"),
                    ("Ctrl+↵", "Explorer"),
                    ("↵", "Open"),
                ],
            };
            side_ui.add_space(12.0);
            for (k, lbl) in pairs {
                let lbl_s = shape_rtl(lbl);
                let g = side_ui.painter().layout_no_wrap(lbl_s.into_owned(), FontId::proportional(11.0), pal.text_muted);
                let kw = {
                    let kg = side_ui.painter().layout_no_wrap((*k).to_owned(), FontId::monospace(10.0), pal.text_secondary);
                    (kg.size().x + 10.0).max(18.0)
                };
                let total_w = kw + 5.0 + g.size().x + 10.0;
                let (kr, _) = side_ui.allocate_exact_size(vec2(total_w, 20.0), Sense::hover());
                if rtl {
                    side_ui.painter().galley(pos2(kr.min.x + kw + 5.0, kr.center().y - g.size().y * 0.5), g, pal.text_muted);
                    paint_keycap(side_ui.painter(), pos2(kr.min.x, kr.center().y), k, pal);
                } else {
                    let used = paint_keycap(side_ui.painter(), pos2(kr.min.x, kr.center().y), k, pal);
                    side_ui.painter().galley(pos2(kr.min.x + used + 5.0, kr.center().y - g.size().y * 0.5), g, pal.text_muted);
                }
            }
        }
    }

    fn ui_empty_with_pins_and_recent(
        &mut self,
        ui: &mut Ui,
        center_w: f32,
        body_h: f32,
        pal: &GlacialPalette,
    ) {
        let lang = self.config.lang;
        let is_blank_query = self.query.trim().is_empty()
            && self.scope == SearchScope::All
            && self.drive_filter.is_none();

        let has_shortcuts = is_blank_query
            && (!self.config.pinned_paths.is_empty() || !self.config.recent_queries.is_empty());

        if !has_shortcuts {
            ui.allocate_ui_with_layout(
                vec2(center_w, body_h),
                Layout::centered_and_justified(egui::Direction::TopDown),
                |ui| {
                    let msg = if is_blank_query {
                        t(lang, "اكتب للبحث", "Type to search").into_owned()
                    } else if self.indexing && self.store.is_empty() {
                        self.status_text.clone()
                    } else {
                        t(lang, "لا توجد نتائج", "No results found").into_owned()
                    };
                    ui.label(RichText::new(msg).size(13.5).color(pal.text_muted));
                },
            );
            return;
        }

        ScrollArea::vertical()
            .id_salt("pins_recent_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(4.0);
                let rtl = lang == AppLang::Ar;
                if !self.config.recent_queries.is_empty() {
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 22.0),
                        if rtl {
                            Layout::right_to_left(Align::Center)
                        } else {
                            Layout::left_to_right(Align::Center)
                        },
                        |ui| {
                            ui.label(
                                RichText::new(t(lang, "عمليات البحث الأخيرة", "Recent Searches").as_ref())
                                    .font(bold_font(11.0))
                                    .color(pal.text_muted),
                            );
                            ui.with_layout(
                                if rtl {
                                    Layout::left_to_right(Align::Center)
                                } else {
                                    Layout::right_to_left(Align::Center)
                                },
                                |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(t(lang, "مسح", "Clear").as_ref())
                                                    .size(10.5)
                                                    .color(pal.text_muted),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                    {
                                        self.config.recent_queries.clear();
                                        let _ = self.config.save();
                                    }
                                },
                            );
                        },
                    );
                    ui.add_space(4.0);
                    let recents = self.config.recent_queries.clone();
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 34.0),
                        if rtl {
                            Layout::right_to_left(Align::Center).with_main_wrap(true)
                        } else {
                            Layout::left_to_right(Align::Center).with_main_wrap(true)
                        },
                        |ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                            for rq in recents {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(shape_rtl(&rq).as_ref())
                                                .font(medium_font(12.0))
                                                .color(pal.text_secondary),
                                        )
                                        .fill(pal.glass_chip)
                                        .stroke(Stroke::new(0.9_f32, pal.border_soft))
                                        .corner_radius(CornerRadius::same(12)),
                                    )
                                    .clicked()
                                {
                                    self.query = rq;
                                    self.needs_search = true;
                                    self.focus_search_box = true;
                                }
                            }
                        },
                    );
                    ui.add_space(10.0);
                }

                if !self.config.pinned_paths.is_empty() {
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 20.0),
                        if rtl {
                            Layout::right_to_left(Align::Center)
                        } else {
                            Layout::left_to_right(Align::Center)
                        },
                        |ui| {
                            ui.label(
                                RichText::new(t(lang, "المفضلة المثبّتة", "Pinned Favorites").as_ref())
                                    .font(bold_font(11.0))
                                    .color(pal.text_muted),
                            );
                        },
                    );
                    ui.add_space(4.0);
                    let pinned = self.config.pinned_paths.clone();
                    let mut remove_path: Option<String> = None;
                    for p in pinned {
                        let name = std::path::Path::new(&p)
                            .file_name()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| p.clone());
                        let dir = std::path::Path::new(&p)
                            .parent()
                            .map(|d| compact_home_path(&d.to_string_lossy()))
                            .unwrap_or_default();
                        let (r, resp) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 44.0),
                            Sense::click_and_drag(),
                        );
                        if resp.hovered() {
                            ui.painter().rect(
                                r,
                                CornerRadius::same(10),
                                pal.glass_card,
                                Stroke::new(0.9_f32, pal.border_soft),
                                StrokeKind::Inside,
                            );
                        }
                        ui.painter().circle_filled(
                            pos2(if rtl { r.max.x - 16.0 } else { r.min.x + 16.0 }, r.center().y),
                            4.5,
                            pal.ice_accent,
                        );
                        let p_tx = if rtl { r.max.x - 30.0 } else { r.min.x + 30.0 };
                        let p_al = if rtl { egui::Align2::RIGHT_CENTER } else { egui::Align2::LEFT_CENTER };
                        ui.painter().text(
                            pos2(p_tx, r.center().y - 7.5),
                            p_al,
                            shape_rtl(&name).as_ref(),
                            medium_font(13.5),
                            pal.text_strong,
                        );
                        ui.painter().text(
                            pos2(p_tx, r.center().y + 8.0),
                            p_al,
                            shape_rtl(&dir).as_ref(),
                            FontId::proportional(11.0),
                            pal.text_muted,
                        );
                        if resp.clicked() {
                            open_target(&p);
                        }
                        if resp.drag_started() {
                            start_native_file_drag(&p);
                        }
                        resp.context_menu(|ui| {
                            if ui.button(t(lang, "فتح", "Open").as_ref()).clicked() {
                                open_target(&p);
                                ui.close_menu();
                            }
                            if ui
                                .button(t(lang, "إظهار في المستكشف", "Reveal in Explorer").as_ref())
                                .clicked()
                            {
                                reveal_in_explorer(&p);
                                ui.close_menu();
                            }
                            if ui
                                .button(t(lang, "إلغاء التثبيت", "Unpin").as_ref())
                                .clicked()
                            {
                                remove_path = Some(p.clone());
                                ui.close_menu();
                            }
                        });
                    }
                    if let Some(rp) = remove_path {
                        self.toggle_pin_path(&rp);
                    }
                }
            });
    }

    /// Feature #2: macOS-style Space / Ctrl+Space Quick Look preview modal (works in Mini & Full!).
    fn ui_quick_look_overlay(
        &mut self,
        ctx: &egui::Context,
        card_rect: Rect,
        pal: &GlacialPalette,
    ) {
        let Some(SearchHit::File { idx }) = self.hits.get(self.selected_row).cloned() else {
            self.quick_look_open = false;
            return;
        };
        let Some(&entry) = self.store.entries().get(idx) else {
            self.quick_look_open = false;
            return;
        };
        let lang = self.config.lang;
        let full = self.store.full_path(&entry);
        let dir_str = compact_home_path(self.store.dir_of(&entry));
        let entry_name = self.store.name_of(&entry).to_string();
        let entry_ext = self.store.ext_of(&entry).to_string();
        let kind = entry.kind();
        let is_dir = entry.is_dir();

        let modal_w = (card_rect.width() - 48.0).clamp(360.0, 560.0);
        let modal_h = (card_rect.height() - 56.0).clamp(320.0, 460.0);

        egui::Area::new(Id::new("blinkfind_quick_look_modal"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(
                card_rect.center().x - modal_w * 0.5,
                card_rect.center().y - modal_h * 0.5,
            ))
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(if pal.is_light {
                        Color32::from_rgb(248, 250, 253)
                    } else {
                        Color32::from_rgb(22, 52, 66)
                    })
                    .stroke(Stroke::new(1.2_f32, pal.border_soft))
                    .corner_radius(CornerRadius::same(16))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 10],
                        blur: 24,
                        spread: 0,
                        color: Color32::from_black_alpha(if pal.is_light { 70 } else { 150 }),
                    })
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_min_size(vec2(modal_w - 28.0, modal_h - 28.0));
                        ui.set_max_size(vec2(modal_w - 28.0, modal_h - 28.0));

                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(shape_rtl(&entry_name).as_ref())
                                    .font(bold_font(14.0))
                                    .color(pal.text_strong),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("×").size(16.0).color(pal.text_secondary),
                                        )
                                        .frame(false),
                                    )
                                    .clicked()
                                {
                                    self.quick_look_open = false;
                                }
                            });
                        });
                        ui.label(
                            RichText::new(format!(
                                "{}  •  {}  •  {}",
                                kind_label(lang, kind),
                                format_size(entry.size, is_dir),
                                format_timestamp(entry.modified)
                            ))
                            .size(11.5)
                            .color(pal.text_muted),
                        );
                        // Feature #8: Quick Look media dimensions / duration / bitrate badges
                        if self.media_meta_path != full {
                            self.media_meta_path = full.clone();
                            self.media_meta = read_media_metadata(&full);
                        }
                        let ql_badges = self.media_meta.format_badges();
                        if !ql_badges.is_empty() {
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                for b in ql_badges {
                                    egui::Frame::NONE
                                        .fill(pal.glass_chip)
                                        .corner_radius(CornerRadius::same(6))
                                        .inner_margin(Margin::symmetric(7, 2))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(b)
                                                    .font(medium_font(10.5))
                                                    .color(pal.ice_accent),
                                            );
                                        });
                                }
                            });
                        }
                        ui.add_space(8.0);

                        let ext_l = entry_ext.to_ascii_lowercase();
                        let is_text = matches!(kind, FileKind::Code | FileKind::Document)
                            && !matches!(ext_l.as_str(), "pdf" | "docx" | "xlsx" | "pptx")
                            && !is_dir;

                        let preview_h = (modal_h - 155.0).max(150.0);
                        if is_text {
                            if self.preview_text_path != full {
                                self.preview_text_path = full.clone();
                                self.preview_text_content = read_text_preview(&full, 12 * 1024);
                            }
                            egui::Frame::NONE
                                .fill(pal.meta_box_bg)
                                .stroke(Stroke::new(0.8_f32, pal.border_soft))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    ScrollArea::vertical()
                                        .id_salt("ql_text_scroll")
                                        .max_height(preview_h)
                                        .show(ui, |ui| {
                                            let txt = self
                                                .preview_text_content
                                                .as_deref()
                                                .unwrap_or("(Binary or unreadable file)");
                                            ui.label(
                                                RichText::new(txt)
                                                    .font(FontId::monospace(11.5))
                                                    .color(pal.text_primary),
                                            );
                                        });
                                });
                        } else {
                            let (pr, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), preview_h),
                                Sense::hover(),
                            );
                            ui.painter().rect(
                                pr,
                                CornerRadius::same(11),
                                pal.meta_box_bg,
                                Stroke::new(0.8_f32, pal.border_soft),
                                StrokeKind::Inside,
                            );
                            if let Some(tex) = self.thumbs.get_or_request(&full, 512) {
                                paint_aspect_fit_image(ui.painter(), pr.shrink(8.0), &tex);
                            } else {
                                paint_file_badge(ui.painter(), pr.shrink(48.0), kind, &entry_ext);
                            }
                        }

                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(shape_rtl(&dir_str).as_ref())
                                .size(11.0)
                                .color(pal.text_muted),
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(t(lang, "فتح ↵", "Open ↵").as_ref())
                                            .font(bold_font(11.5))
                                            .color(pal.ice_pill_text),
                                    )
                                    .fill(pal.ice_pill_bg)
                                    .corner_radius(CornerRadius::same(8)),
                                )
                                .clicked()
                            {
                                open_target(&full);
                                self.quick_look_open = false;
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(t(lang, "المستكشف", "Explorer").as_ref())
                                            .size(11.5)
                                            .color(pal.text_primary),
                                    )
                                    .fill(pal.glass_chip)
                                    .corner_radius(CornerRadius::same(8)),
                                )
                                .clicked()
                            {
                                reveal_in_explorer(&full);
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(t(lang, "تثبيت", "Pin").as_ref())
                                            .size(11.5)
                                            .color(pal.text_primary),
                                    )
                                    .fill(pal.glass_chip)
                                    .corner_radius(CornerRadius::same(8)),
                                )
                                .clicked()
                            {
                                self.toggle_pin_path(&full);
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new("↑↓  •  Esc")
                                        .size(11.0)
                                        .color(pal.text_muted),
                                );
                            });
                        });
                    });
            });
    }

    /// Storage Cleaner: Largest Files, Disk-First Folder Size Analyzer with full delete/manage actions,
    /// and 3-stage parallel BLAKE3 Duplicate Finder with live progress bar & cancel.
    fn ui_storage_cleaner(&mut self, ui: &mut Ui, ctx: &egui::Context, pal: &GlacialPalette) {
        let now = ctx.input(|i| i.time);
        let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.05);
        let last_seen_id = ui.id().with("cl_last_frame_time");
        let last_seen = ctx.data_mut(|d| d.get_temp::<f64>(last_seen_id).unwrap_or(-100.0));
        if now - last_seen > 0.35 {
            self.cleaner_view_started_at = now;
            self.cleaner_tab_anim_t = match self.cleaner_tab {
                CleanerTab::Largest => 0.0,
                CleanerTab::Folders => 1.0,
                CleanerTab::Duplicates => 2.0,
            };
        }
        ctx.data_mut(|d| d.insert_temp(last_seen_id, now));
        let enter_t = ((now - self.cleaner_view_started_at) as f32 / 0.22).clamp(0.0, 1.0);
        let enter_ease = 1.0 - (1.0 - enter_t).powi(3);
        if enter_t < 1.0 {
            ctx.request_repaint();
        }
        let target_tab_t = match self.cleaner_tab {
            CleanerTab::Largest => 0.0_f32,
            CleanerTab::Folders => 1.0_f32,
            CleanerTab::Duplicates => 2.0_f32,
        };
        let damp = 1.0 - (-26.0 * dt).exp();
        self.cleaner_tab_anim_t += (target_tab_t - self.cleaner_tab_anim_t) * damp;
        if (target_tab_t - self.cleaner_tab_anim_t).abs() > 0.002 {
            ctx.request_repaint();
        } else {
            self.cleaner_tab_anim_t = target_tab_t;
        }
        let lang = self.config.lang;
        let rtl = lang == AppLang::Ar;
        // Quiet header: title on leading edge (RIGHT in Arabic RTL), Rescan/Cancel + Done on trailing edge
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 32.0),
            if rtl {
                Layout::right_to_left(Align::Center)
            } else {
                Layout::left_to_right(Align::Center)
            },
            |ui| {
                ui.label(
                    RichText::new(t(lang, "منظّف المساحة", "Storage Cleaner").as_ref())
                        .font(bold_font(16.5))
                        .color(pal.text_strong),
                );
                ui.with_layout(
                    if rtl {
                        Layout::left_to_right(Align::Center)
                    } else {
                        Layout::right_to_left(Align::Center)
                    },
                    |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(t(lang, "تم", "Done").as_ref())
                                        .font(medium_font(12.0))
                                        .color(pal.ice_pill_text),
                                )
                                .fill(pal.ice_pill_bg)
                                .corner_radius(CornerRadius::same(8))
                                .min_size(vec2(60.0, 28.0)),
                            )
                            .clicked()
                        {
                            self.cleaner_confirm_trash = None;
                            self.active_overlay = ActiveOverlay::None;
                            self.focus_search_box = true;
                        }
                        if self.cleaner_tab == CleanerTab::Duplicates {
                            let scanning = self.dup_result.as_ref().is_some_and(|r| !r.done);
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(t(lang, "إعادة الفحص", "Rescan").as_ref())
                                            .font(medium_font(11.5))
                                            .color(pal.text_primary),
                                    )
                                    .fill(pal.glass_chip)
                                    .corner_radius(CornerRadius::same(8))
                                    .min_size(vec2(68.0, 28.0)),
                                )
                                .clicked()
                            {
                                self.dup_expanded_hashes.clear();
                                self.dup_full_hashes.clear();
                                self.dup_scanner.start_scan(
                                    self.store.clone(),
                                    self.dup_min_size_bytes,
                                    self.dup_drive_filter.clone(),
                                    self.dup_skip_system,
                                );
                            }
                            if scanning
                                && ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(t(lang, "إلغاء", "Cancel").as_ref())
                                                .font(medium_font(11.5))
                                                .color(Color32::from_rgb(208, 68, 74)),
                                        )
                                        .fill(pal.glass_chip)
                                        .corner_radius(CornerRadius::same(8))
                                        .min_size(vec2(60.0, 28.0)),
                                    )
                                    .clicked()
                            {
                                self.dup_scanner.cancel();
                                self.dup_result = Some(DuplicateScanResult {
                                    groups: Vec::new(),
                                    total_wasted_bytes: 0,
                                    scanned_candidates: 0,
                                    progress_done: 0,
                                    progress_total: 0,
                                    stage: 3,
                                    done: true,
                                    status: "Cancelled".into(),
                                });
                            }
                        }
                    },
                );
            },
        );
        ui.add_space(10.0);

        // Single calm segmented tab track with smooth sliding active indicator (mirrors cleanly in Arabic RTL!)
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 32.0),
            if rtl {
                Layout::right_to_left(Align::Center)
            } else {
                Layout::left_to_right(Align::Center)
            },
            |ui| {
                let tabs: [(CleanerTab, &str, &str); 3] = [
                    (CleanerTab::Largest, "أكبر الملفات", "Largest Files"),
                    (CleanerTab::Folders, "أحجام المجلدات", "Folder Sizes"),
                    (CleanerTab::Duplicates, "الملفات المكررة", "Duplicates"),
                ];
                let track_w = 372.0_f32.min(ui.available_width());
                let slot_w = (track_w - 6.0) / 3.0;
                let (track_r, _) = ui.allocate_exact_size(vec2(track_w, 32.0), Sense::hover());
                ui.painter()
                    .rect_filled(track_r, CornerRadius::same(10), pal.glass_chip);

                // Sliding active pill (soft animated position, mirrored in Arabic RTL!)
                let anim_visual = if rtl { 2.0 - self.cleaner_tab_anim_t } else { self.cleaner_tab_anim_t };
                let pill_x = track_r.min.x + 3.0 + anim_visual * slot_w;
                let pill_r = Rect::from_min_size(pos2(pill_x, track_r.min.y + 3.0), vec2(slot_w, 26.0));
                ui.painter()
                    .rect_filled(pill_r, CornerRadius::same(8), pal.glass_row_selected);
                ui.painter().rect_stroke(
                    pill_r,
                    CornerRadius::same(8),
                    Stroke::new(0.8_f32, pal.border_soft),
                    StrokeKind::Inside,
                );

                for (idx, (tab, ar, en)) in tabs.iter().enumerate() {
                    let vis_idx = if rtl { 2 - idx } else { idx };
                    let r = Rect::from_min_size(
                        pos2(
                            track_r.min.x + 3.0 + (vis_idx as f32) * slot_w,
                            track_r.min.y + 3.0,
                        ),
                        vec2(slot_w, 26.0),
                    );
                    let active = self.cleaner_tab == *tab;
                    let resp = ui.interact(r, ui.id().with(("cl_tab", idx)), Sense::click());
                    let hov_t = ctx.animate_bool_with_time(resp.id.with("hov"), resp.hovered() && !active, 0.14);
                    if hov_t > 0.01 {
                        let a = (hov_t * if pal.is_light { 12.0 } else { 16.0 }) as u8;
                        ui.painter().rect_filled(
                            r,
                            CornerRadius::same(8),
                            Color32::from_rgba_unmultiplied(
                                if pal.is_light { 15 } else { 255 },
                                if pal.is_light { 23 } else { 255 },
                                if pal.is_light { 42 } else { 255 },
                                a,
                            ),
                        );
                    }
                    ui.painter().text(
                        r.center(),
                        egui::Align2::CENTER_CENTER,
                        t(lang, ar, en).as_ref(),
                        if active { bold_font(12.0) } else { medium_font(12.0) },
                        if active { pal.text_strong } else { pal.text_secondary },
                    );
                    if resp.clicked() && self.cleaner_tab != *tab {
                        self.cleaner_tab = *tab;
                        self.cleaner_confirm_trash = None;
                        self.cleaner_view_started_at = now;
                        match *tab {
                            CleanerTab::Largest => {
                                if self.largest_files.is_empty() {
                                    self.largest_files = find_largest_files(&self.store, 250);
                                }
                            }
                            CleanerTab::Folders => {
                                if self.cleaner_drive_summaries.is_empty() {
                                    self.cleaner_drive_summaries = compute_drive_summaries(&self.store);
                                }
                                if let Some(d) = self.cleaner_selected_drive.clone() {
                                    self.load_folders_cached(&d);
                                }
                            }
                            CleanerTab::Duplicates => {
                                if self.dup_result.is_none() {
                                    self.dup_scanner.start_scan(
                                        self.store.clone(),
                                        self.dup_min_size_bytes,
                                        self.dup_drive_filter.clone(),
                                        self.dup_skip_system,
                                    );
                                }
                            }
                        }
                    }
                }
            },
        );
        // Subtle vertical settle on tab/view change (soft entrance)
        ui.add_space(10.0 + (1.0 - enter_ease) * 6.0);

        let mut trash_path: Option<(String, bool)> = None;
        let mut search_folder: Option<String> = None;
        let mut pending_confirm: Option<(String, bool)> = None;
        let mut pending_toast: Option<&'static str> = None;

        // Safe inline confirmation banner before trashing a folder or large file!
        if let Some((confirm_p, is_dir)) = self.cleaner_confirm_trash.clone() {
            egui::Frame::NONE
                .fill(Color32::from_rgba_unmultiplied(235, 68, 76, if pal.is_light { 24 } else { 36 }))
                .stroke(Stroke::new(0.9_f32, Color32::from_rgb(235, 68, 76)))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let msg = if is_dir {
                            t(lang, "تأكيد نقل هذا المجلد بالكامل إلى سلة المحذوفات؟", "Move this entire folder to Recycle Bin?")
                        } else {
                            t(lang, "تأكيد نقل هذا الملف إلى سلة المحذوفات؟", "Move this file to Recycle Bin?")
                        };
                        ui.vertical(|ui| {
                            ui.set_max_width((ui.available_width() - 180.0).max(160.0));
                            ui.label(
                                RichText::new(msg.as_ref())
                                    .font(bold_font(12.0))
                                    .color(Color32::from_rgb(220, 56, 66)),
                            );
                            ui.label(
                                RichText::new(shape_rtl(&compact_home_path(&confirm_p)).as_ref())
                                    .size(11.0)
                                    .color(pal.text_secondary),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(t(lang, "نعم، حذف", "Move to Trash").as_ref())
                                            .font(bold_font(11.5))
                                            .color(Color32::WHITE),
                                    )
                                    .fill(Color32::from_rgb(220, 56, 66))
                                    .corner_radius(CornerRadius::same(8)),
                                )
                                .clicked()
                            {
                                trash_path = Some((confirm_p.clone(), is_dir));
                                self.cleaner_confirm_trash = None;
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(t(lang, "إلغاء", "Cancel").as_ref())
                                            .size(11.5)
                                            .color(pal.text_primary),
                                    )
                                    .fill(pal.glass_chip)
                                    .corner_radius(CornerRadius::same(8)),
                                )
                                .clicked()
                            {
                                self.cleaner_confirm_trash = None;
                            }
                        });
                    });
                });
            ui.add_space(6.0);
        }

        let draw_chev = |painter: &egui::Painter, cx: f32, cy: f32, col: Color32| {
            painter.line_segment(
                [pos2(cx - 3.2, cy - 1.4), pos2(cx, cy + 1.8)],
                Stroke::new(1.3_f32, col),
            );
            painter.line_segment(
                [pos2(cx, cy + 1.8), pos2(cx + 3.2, cy - 1.4)],
                Stroke::new(1.3_f32, col),
            );
        };
        let draw_chev_right = |painter: &egui::Painter, cx: f32, cy: f32, col: Color32| {
            painter.line_segment(
                [pos2(cx - 1.4, cy - 3.2), pos2(cx + 1.8, cy)],
                Stroke::new(1.3_f32, col),
            );
            painter.line_segment(
                [pos2(cx + 1.8, cy), pos2(cx - 1.4, cy + 3.2)],
                Stroke::new(1.3_f32, col),
            );
        };
        let draw_chev_left = |painter: &egui::Painter, cx: f32, cy: f32, col: Color32| {
            painter.line_segment(
                [pos2(cx + 1.4, cy - 3.2), pos2(cx - 1.8, cy)],
                Stroke::new(1.3_f32, col),
            );
            painter.line_segment(
                [pos2(cx - 1.8, cy), pos2(cx + 1.4, cy + 3.2)],
                Stroke::new(1.3_f32, col),
            );
        };
        let popup_bg_shared = if pal.is_light {
            Color32::from_rgb(252, 253, 255)
        } else {
            Color32::from_rgb(30, 34, 42)
        };
        let col_danger_shared = if pal.is_light {
            Color32::from_rgb(186, 56, 64)
        } else {
            Color32::from_rgb(228, 108, 112)
        };

        match self.cleaner_tab {
            CleanerTab::Largest => {
                if self.cleaner_drive_summaries.is_empty() {
                    self.cleaner_drive_summaries = compute_drive_summaries(&self.store);
                }
                if self.largest_files.is_empty() {
                    self.largest_files = find_largest_files(&self.store, 250);
                }

                // Muted drafting-glass semantic dot colors matching Duplicates
                let col_media = if pal.is_light {
                    Color32::from_rgb(48, 118, 198)
                } else {
                    Color32::from_rgb(96, 168, 240)
                };
                let col_archive = if pal.is_light {
                    Color32::from_rgb(176, 118, 22)
                } else {
                    Color32::from_rgb(220, 168, 72)
                };
                let col_app = if pal.is_light {
                    Color32::from_rgb(26, 134, 92)
                } else {
                    Color32::from_rgb(66, 186, 136)
                };
                let col_other = pal.text_muted;

                let cat_of = |k: FileKind| -> u8 {
                    match k {
                        FileKind::Video | FileKind::Image | FileKind::Audio => 1,
                        FileKind::Archive => 2,
                        FileKind::Executable => 3,
                        _ => 4,
                    }
                };
                let cat_col = |c: u8| -> Color32 {
                    match c {
                        1 => col_media,
                        2 => col_archive,
                        3 => col_app,
                        _ => col_other,
                    }
                };

                // Totals across the current drive filter for the stacked category bar
                let mut b_media = 0u64;
                let mut b_arch = 0u64;
                let mut b_app = 0u64;
                let mut b_other = 0u64;
                let mut c_all = 0usize;
                let mut c_media = 0usize;
                let mut c_arch = 0usize;
                let mut c_app = 0usize;
                let mut c_other = 0usize;
                let mut filtered_indices: Vec<usize> = Vec::new();
                let mut filtered_total = 0u64;

                let drv_flt = self.cleaner_largest_drive.as_deref();
                for (idx, it) in self.largest_files.iter().enumerate() {
                    if let Some(drv) = drv_flt {
                        if it.path.len() < drv.len()
                            || !it.path.as_bytes()[..drv.len()].eq_ignore_ascii_case(drv.as_bytes())
                        {
                            continue;
                        }
                    }
                    c_all += 1;
                    let c = cat_of(it.kind);
                    match c {
                        1 => { c_media += 1; b_media += it.size; }
                        2 => { c_arch += 1; b_arch += it.size; }
                        3 => { c_app += 1; b_app += it.size; }
                        _ => { c_other += 1; b_other += it.size; }
                    }
                    if self.cleaner_largest_cat == 0 || self.cleaner_largest_cat == c {
                        filtered_indices.push(idx);
                        filtered_total += it.size;
                    }
                }
                let sum_w = (ui.available_width() - 4.0).max(260.0);

                // ── Unified Summary Card (big tabular figure + animated stacked category bar) ──
                egui::Frame::NONE
                    .fill(pal.glass_card)
                    .stroke(Stroke::new(0.8_f32, pal.divider))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(18, 14))
                    .show(ui, |ui| {
                        let bw = (sum_w - 38.0).max(200.0);
                        ui.set_min_width(bw);
                        ui.set_max_width(bw);
                        ui.allocate_ui_with_layout(
                            vec2(bw, 48.0),
                            if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) },
                            |ui| {
                                ui.with_layout(Layout::top_down(if rtl { Align::Max } else { Align::Min }), |ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.allocate_ui_with_layout(
                                        vec2(bw, 28.0),
                                        if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) },
                                        |ui| {
                                            ui.label(
                                                RichText::new(format_size(filtered_total, false))
                                                    .font(bold_font(22.0))
                                                    .color(pal.text_strong),
                                            );
                                            ui.add_space(4.0);
                                            ui.label(
                                                RichText::new(
                                                    t(lang, "في أكبر الملفات المعروضة", "across largest files")
                                                        .as_ref(),
                                                )
                                                .size(12.5)
                                                .color(pal.text_muted),
                                            );
                                        },
                                    );
                                    let meta = if lang == AppLang::Ar {
                                        shape_rtl(&format!(
                                            "{} ملف · {}",
                                            filtered_indices.len(),
                                            self.cleaner_largest_drive
                                                .as_deref()
                                                .unwrap_or("كل الأقراص")
                                        ))
                                        .into_owned()
                                    } else {
                                        format!(
                                            "{} files  ·  {}",
                                            filtered_indices.len(),
                                            self.cleaner_largest_drive
                                                .as_deref()
                                                .unwrap_or("All drives")
                                        )
                                    };
                                    ui.label(
                                        RichText::new(meta)
                                            .monospace()
                                            .size(11.0)
                                            .color(pal.text_secondary),
                                    );
                                });
                            },
                        );

                        let drv_total = (b_media + b_arch + b_app + b_other).max(1);
                        if b_media + b_arch + b_app + b_other > 0 {
                            ui.add_space(12.0);
                            let (sbar, _) = ui.allocate_exact_size(vec2(bw, 6.0), Sense::hover());
                            ui.painter()
                                .rect_filled(sbar, CornerRadius::same(3), pal.glass_chip);
                            let mut sx = if rtl { sbar.max.x } else { sbar.min.x };
                            for (seg_b, seg_c) in [
                                (b_media, col_media),
                                (b_arch, col_archive),
                                (b_app, col_app),
                                (b_other, col_other),
                            ] {
                                if seg_b == 0 {
                                    continue;
                                }
                                let rem = if rtl { sx - sbar.min.x } else { sbar.max.x - sx };
                                let sw = ((seg_b as f32 / drv_total as f32) * bw * enter_ease).min(rem);
                                if sw > 1.5 {
                                    let w_draw = (sw - 1.5).max(1.5);
                                    let rx = if rtl { sx - w_draw } else { sx };
                                    ui.painter().rect_filled(
                                        Rect::from_min_size(pos2(rx, sbar.min.y), vec2(w_draw, 6.0)),
                                        CornerRadius::same(3),
                                        seg_c,
                                    );
                                    if rtl { sx -= sw; } else { sx += sw; }
                                }
                            }
                            ui.add_space(8.0);
                            ui.allocate_ui_with_layout(
                                vec2(bw, 18.0),
                                if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) },
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 16.0;
                                    for (dot_c, ar, en, b_val) in [
                                        (col_media, "وسائط", "Media", b_media),
                                        (col_archive, "أرشيف", "Archives", b_arch),
                                        (col_app, "تطبيقات", "Apps", b_app),
                                        (col_other, "أخرى", "Other", b_other),
                                    ] {
                                        if b_val == 0 {
                                            continue;
                                        }
                                        let (dr, _) =
                                            ui.allocate_exact_size(vec2(7.0, 12.0), Sense::hover());
                                        ui.painter().circle_filled(dr.center(), 3.2, dot_c);
                                        ui.label(
                                            RichText::new(format!(
                                                "{}  {}",
                                                t(lang, ar, en).as_ref(),
                                                format_size(b_val, false)
                                            ))
                                            .size(11.0)
                                            .color(pal.text_secondary),
                                        );
                                    }
                                },
                            );
                        }
                    });
                ui.add_space(10.0);

                // ── Single Calm Control Bar (Segmented Category Track + Opaque Drive Dropdown) ──
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 30.0),
                    if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) },
                    |ui| {
                    let cats: [(u8, &str, &str, usize); 5] = [
                        (0, "الكل", "All", c_all),
                        (1, "وسائط", "Media", c_media),
                        (2, "أرشيف", "Archives", c_arch),
                        (3, "تطبيقات", "Apps", c_app),
                        (4, "أخرى", "Other", c_other),
                    ];
                    let track_w = 438.0_f32.min(sum_w * 0.65);
                    let slot_w = (track_w - 4.0) / 5.0;
                    let (tr, _) = ui.allocate_exact_size(vec2(track_w, 30.0), Sense::hover());
                    ui.painter()
                        .rect_filled(tr, CornerRadius::same(8), pal.glass_chip);
                    for (idx, (cid, ar, en, cnt)) in cats.iter().enumerate() {
                        let vis_idx = if rtl { 4 - idx } else { idx };
                        let r = Rect::from_min_size(
                            pos2(tr.min.x + 2.0 + (vis_idx as f32) * slot_w, tr.min.y + 2.0),
                            vec2(slot_w, 26.0),
                        );
                        let active = self.cleaner_largest_cat == *cid;
                        let resp = ui.interact(r, ui.id().with(("lg_cat", idx)), Sense::click());
                        if active {
                            ui.painter().rect_filled(
                                r,
                                CornerRadius::same(6),
                                pal.glass_row_selected,
                            );
                            ui.painter().rect_stroke(
                                r,
                                CornerRadius::same(6),
                                Stroke::new(0.7_f32, pal.border_soft),
                                StrokeKind::Inside,
                            );
                        }
                        let txt = format!("{} {}", t(lang, ar, en).as_ref(), cnt);
                        ui.painter().text(
                            r.center(),
                            egui::Align2::CENTER_CENTER,
                            txt,
                            if active { bold_font(11.0) } else { medium_font(11.0) },
                            if active { pal.text_strong } else { pal.text_secondary },
                        );
                        if resp.clicked() && self.cleaner_largest_cat != *cid {
                            self.cleaner_largest_cat = *cid;
                            self.cleaner_view_started_at = now;
                        }
                    }

                    ui.with_layout(if rtl { Layout::left_to_right(Align::Center) } else { Layout::right_to_left(Align::Center) }, |ui| {
                        let drv_disp = match &self.cleaner_largest_drive {
                            Some(d) => d.clone(),
                            None => t(lang, "كل الأقراص", "All drives").into_owned(),
                        };
                        let (dr, dresp) = ui.allocate_exact_size(vec2(102.0, 28.0), Sense::click());
                        ui.painter()
                            .rect_filled(dr, CornerRadius::same(8), pal.glass_chip);
                        ui.painter().rect_stroke(
                            dr,
                            CornerRadius::same(8),
                            Stroke::new(
                                0.7_f32,
                                if dresp.hovered() { pal.border_bright } else { pal.border_soft },
                            ),
                            StrokeKind::Inside,
                        );
                        ui.painter().text(
                            pos2(if rtl { dr.max.x - 10.0 } else { dr.min.x + 10.0 }, dr.center().y),
                            if rtl { egui::Align2::RIGHT_CENTER } else { egui::Align2::LEFT_CENTER },
                            &drv_disp,
                            medium_font(11.0),
                            pal.text_primary,
                        );
                        draw_chev(ui.painter(), if rtl { dr.min.x + 12.0 } else { dr.max.x - 12.0 }, dr.center().y, pal.text_muted);
                        let pop_id = ui.id().with("lg_drv_pop");
                        if dresp.clicked() {
                            ui.memory_mut(|m| m.toggle_popup(pop_id));
                        }
                        egui::popup_below_widget(
                            ui,
                            pop_id,
                            &dresp,
                            egui::PopupCloseBehavior::CloseOnClick,
                            |ui| {
                                egui::Frame::NONE
                                    .fill(popup_bg_shared)
                                    .stroke(Stroke::new(0.8_f32, pal.border_bright))
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::same(6))
                                    .show(ui, |ui| {
                                        ui.set_min_width(116.0);
                                        let all_on = self.cleaner_largest_drive.is_none();
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(t(lang, "كل الأقراص", "All drives").as_ref())
                                                        .font(if all_on { bold_font(11.5) } else { medium_font(11.5) })
                                                        .color(if all_on { pal.ice_accent } else { pal.text_primary }),
                                                )
                                                .fill(if all_on { pal.glass_chip } else { Color32::TRANSPARENT })
                                                .corner_radius(CornerRadius::same(6))
                                                .min_size(vec2(108.0, 24.0)),
                                            )
                                            .clicked()
                                        {
                                            self.cleaner_largest_drive = None;
                                            self.cleaner_view_started_at = now;
                                        }
                                        for ds in &self.cleaner_drive_summaries {
                                            let active = self.cleaner_largest_drive.as_deref()
                                                == Some(ds.drive.as_str());
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(&ds.drive)
                                                            .font(if active { bold_font(11.5) } else { medium_font(11.5) })
                                                            .color(if active { pal.ice_accent } else { pal.text_primary }),
                                                    )
                                                    .fill(if active { pal.glass_chip } else { Color32::TRANSPARENT })
                                                    .corner_radius(CornerRadius::same(6))
                                                    .min_size(vec2(108.0, 24.0)),
                                                )
                                                .clicked()
                                            {
                                                self.cleaner_largest_drive = Some(ds.drive.clone());
                                                self.cleaner_view_started_at = now;
                                            }
                                        }
                                    });
                            },
                        );
                    });
                });
                ui.add_space(10.0);

                // ── Single Clean Drafting-Glass Card List ──
                let max_sz = filtered_indices
                    .first()
                    .map(|&i| self.largest_files[i].size)
                    .unwrap_or(1)
                    .max(1);

                ScrollArea::vertical()
                    .id_salt("cleaner_largest_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let inner_w = (ui.available_width() - 8.0).max(260.0);
                        ui.set_max_width(inner_w);
                        if filtered_indices.is_empty() {
                            ui.add_space(28.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new(
                                        t(lang, "لا توجد ملفات ضمن هذا الفلتر", "No files match this filter")
                                            .as_ref(),
                                    )
                                    .size(13.0)
                                    .color(pal.text_muted),
                                );
                            });
                            return;
                        }
                        egui::Frame::NONE
                            .fill(pal.glass_card)
                            .stroke(Stroke::new(0.8_f32, pal.divider))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(14, 6))
                            .show(ui, |ui| {
                                let body_w = (inner_w - 30.0).max(200.0);
                                ui.set_min_width(body_w);
                                ui.set_max_width(body_w);
                                let actions_w = 136.0;
                                let right_stat_w = 96.0;
                                let path_max_chars = ((body_w - right_stat_w - actions_w - 42.0) / 6.3)
                                    .max(22.0) as usize;

                                for (pos, &idx) in filtered_indices.iter().enumerate() {
                                    let item = &self.largest_files[idx];
                                    if pos > 0 {
                                        let (sep_r, _) =
                                            ui.allocate_exact_size(vec2(body_w, 1.0), Sense::hover());
                                        ui.painter().line_segment(
                                            [
                                                pos2(sep_r.min.x + 18.0, sep_r.center().y),
                                                pos2(sep_r.max.x, sep_r.center().y),
                                            ],
                                            Stroke::new(0.6_f32, pal.divider),
                                        );
                                    }

                                    let (r, resp) =
                                        ui.allocate_exact_size(vec2(body_w, 46.0), Sense::click());
                                    let hov_t = ctx.animate_bool_with_time(
                                        ui.id().with(("lg_row_hov", idx)),
                                        resp.hovered(),
                                        0.14,
                                    );
                                    if hov_t > 0.01 {
                                        let a = (hov_t * if pal.is_light { 9.0 } else { 12.0 }) as u8;
                                        ui.painter().rect_filled(
                                            r.shrink2(vec2(0.0, 2.0)),
                                            CornerRadius::same(8),
                                            Color32::from_rgba_unmultiplied(
                                                if pal.is_light { 15 } else { 255 },
                                                if pal.is_light { 23 } else { 255 },
                                                if pal.is_light { 42 } else { 255 },
                                                a,
                                            ),
                                        );
                                    }

                                    let dot_c = cat_col(cat_of(item.kind));
                                    let pretty_dir = compact_home_path(&item.dir);
                                    let trunc_dir = middle_truncate_path(&pretty_dir, path_max_chars);
                                    let frac = (item.size as f32 / max_sz as f32).clamp(0.02, 1.0);
                                    let act_zone = if rtl {
                                        ui.painter().circle_filled(
                                            pos2(r.max.x - 8.0, r.center().y - 7.5),
                                            3.2,
                                            dot_c,
                                        );
                                        let text_zone = Rect::from_min_max(
                                            pos2(r.min.x + right_stat_w + actions_w + 8.0, r.min.y),
                                            pos2(r.max.x - 20.0, r.max.y),
                                        );
                                        let text_clip = ui.painter().with_clip_rect(text_zone);
                                        text_clip.text(
                                            pos2(text_zone.max.x, r.center().y - 7.5),
                                            egui::Align2::RIGHT_CENTER,
                                            shape_rtl(&item.name).as_ref(),
                                            bold_font(12.8),
                                            pal.text_strong,
                                        );
                                        text_clip.text(
                                            pos2(text_zone.max.x, r.center().y + 9.0),
                                            egui::Align2::RIGHT_CENTER,
                                            shape_rtl(&trunc_dir).as_ref(),
                                            FontId::proportional(10.8),
                                            pal.text_muted,
                                        );
                                        let stat_x = r.min.x + actions_w + 10.0;
                                        ui.painter().text(
                                            pos2(stat_x, r.center().y - 6.0),
                                            egui::Align2::LEFT_CENTER,
                                            format_size(item.size, false),
                                            bold_font(12.8),
                                            pal.text_strong,
                                        );
                                        let bar_r = Rect::from_min_size(
                                            pos2(stat_x, r.center().y + 7.5),
                                            vec2(82.0, 3.0),
                                        );
                                        ui.painter().rect_filled(bar_r, CornerRadius::same(2), pal.glass_chip);
                                        let fill_w = (bar_r.width() * frac * enter_ease).max(2.0);
                                        ui.painter().rect_filled(
                                            Rect::from_min_size(pos2(bar_r.max.x - fill_w, bar_r.min.y), vec2(fill_w, 3.0)),
                                            CornerRadius::same(2),
                                            dot_c,
                                        );
                                        Rect::from_min_max(r.min, pos2(r.min.x + actions_w, r.max.y))
                                    } else {
                                        ui.painter().circle_filled(
                                            pos2(r.min.x + 8.0, r.center().y - 7.5),
                                            3.2,
                                            dot_c,
                                        );
                                        let text_zone = Rect::from_min_max(
                                            pos2(r.min.x + 20.0, r.min.y),
                                            pos2(r.max.x - right_stat_w - actions_w - 8.0, r.max.y),
                                        );
                                        let text_clip = ui.painter().with_clip_rect(text_zone);
                                        text_clip.text(
                                            pos2(text_zone.min.x, r.center().y - 7.5),
                                            egui::Align2::LEFT_CENTER,
                                            shape_rtl(&item.name).as_ref(),
                                            bold_font(12.8),
                                            pal.text_strong,
                                        );
                                        text_clip.text(
                                            pos2(text_zone.min.x, r.center().y + 9.0),
                                            egui::Align2::LEFT_CENTER,
                                            shape_rtl(&trunc_dir).as_ref(),
                                            FontId::proportional(10.8),
                                            pal.text_muted,
                                        );
                                        // Right tabular size + animated thin 3px share bar
                                        let stat_x = r.max.x - actions_w - 10.0;
                                        ui.painter().text(
                                            pos2(stat_x, r.center().y - 6.0),
                                            egui::Align2::RIGHT_CENTER,
                                            format_size(item.size, false),
                                            bold_font(12.8),
                                            pal.text_strong,
                                        );
                                        let bar_r = Rect::from_min_size(
                                            pos2(stat_x - 82.0, r.center().y + 7.5),
                                            vec2(82.0, 3.0),
                                        );
                                        ui.painter().rect_filled(bar_r, CornerRadius::same(2), pal.glass_chip);
                                        ui.painter().rect_filled(
                                            Rect::from_min_size(
                                                bar_r.min,
                                                vec2((bar_r.width() * frac * enter_ease).max(2.0), 3.0),
                                            ),
                                            CornerRadius::same(2),
                                            dot_c,
                                        );
                                        Rect::from_min_max(pos2(r.max.x - actions_w, r.min.y), r.max)
                                    };
                                    let mut aui = ui.new_child(
                                        egui::UiBuilder::new()
                                            .max_rect(act_zone)
                                            .layout(if rtl { Layout::left_to_right(Align::Center) } else { Layout::right_to_left(Align::Center) }),
                                    );
                                    let alpha = (0.45 + 0.55 * hov_t).clamp(0.0, 1.0);
                                    let with_a = |c: Color32| {
                                        Color32::from_rgba_unmultiplied(
                                            c.r(),
                                            c.g(),
                                            c.b(),
                                            (c.a() as f32 * alpha) as u8,
                                        )
                                    };
                                    let mut action_hit = false;
                                    if aui
                                        .add_sized(
                                            vec2(38.0, 24.0),
                                            egui::Button::new(
                                                RichText::new(t(lang, "حذف", "Trash").as_ref())
                                                    .size(11.0)
                                                    .color(with_a(if resp.hovered() {
                                                        col_danger_shared
                                                    } else {
                                                        pal.text_muted
                                                    })),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                    {
                                        pending_confirm = Some((item.path.clone(), false));
                                        action_hit = true;
                                    }
                                    if aui
                                        .add_sized(
                                            vec2(40.0, 24.0),
                                            egui::Button::new(
                                                RichText::new(t(lang, "عرض", "Show").as_ref())
                                                    .size(11.0)
                                                    .color(with_a(if resp.hovered() {
                                                        pal.ice_accent
                                                    } else {
                                                        pal.text_secondary
                                                    })),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                    {
                                        reveal_in_explorer(&item.path);
                                        action_hit = true;
                                    }
                                    if aui
                                        .add_sized(
                                            vec2(38.0, 24.0),
                                            egui::Button::new(
                                                RichText::new(t(lang, "فتح", "Open").as_ref())
                                                    .size(11.0)
                                                    .color(with_a(pal.text_secondary)),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                    {
                                        open_target(&item.path);
                                        action_hit = true;
                                    }

                                    let resp = resp.on_hover_text(&item.path);
                                    if !action_hit && resp.clicked() {
                                        reveal_in_explorer(&item.path);
                                    }
                                    resp.context_menu(|ui| {
                                        if ui.button(t(lang, "فتح", "Open").as_ref()).clicked() {
                                            open_target(&item.path);
                                            ui.close_menu();
                                        }
                                        if ui
                                            .button(t(lang, "إظهار في المستكشف", "Reveal in Explorer").as_ref())
                                            .clicked()
                                        {
                                            reveal_in_explorer(&item.path);
                                            ui.close_menu();
                                        }
                                        if ui.button(t(lang, "نسخ المسار", "Copy Path").as_ref()).clicked() {
                                            if copy_to_clipboard(&item.path) {
                                                pending_toast = Some(if lang == AppLang::Ar { "تم نسخ المسار" } else { "Path copied" });
                                            }
                                            ui.close_menu();
                                        }
                                        ui.separator();
                                        if ui
                                            .button(
                                                RichText::new(
                                                    t(lang, "نقل إلى سلة المحذوفات", "Move to Recycle Bin")
                                                        .as_ref(),
                                                )
                                                .color(col_danger_shared),
                                            )
                                            .clicked()
                                        {
                                            pending_confirm = Some((item.path.clone(), false));
                                            ui.close_menu();
                                        }
                                    });
                                }
                            });
                        ui.add_space(10.0);
                    });
            }
            CleanerTab::Folders => {
                if self.cleaner_drive_summaries.is_empty() {
                    self.cleaner_drive_summaries = compute_drive_summaries(&self.store);
                }
                // Calm muted coastal-slate drive ramp (no screaming neon royal blue slabs!)
                let drv_palette = if pal.is_light {
                    [
                        Color32::from_rgb(38, 108, 198),
                        Color32::from_rgb(46, 134, 158),
                        Color32::from_rgb(176, 122, 34),
                        Color32::from_rgb(104, 118, 140),
                        Color32::from_rgb(138, 150, 168),
                        Color32::from_rgb(162, 172, 188),
                    ]
                } else {
                    [
                        Color32::from_rgb(82, 156, 232),
                        Color32::from_rgb(76, 172, 188),
                        Color32::from_rgb(216, 164, 68),
                        Color32::from_rgb(138, 152, 174),
                        Color32::from_rgb(112, 124, 142),
                        Color32::from_rgb(92, 104, 120),
                    ]
                };

                let total_all: u64 = self
                    .cleaner_drive_summaries
                    .iter()
                    .map(|d| d.total_bytes)
                    .sum::<u64>()
                    .max(1);
                let total_files_all: usize = self
                    .cleaner_drive_summaries
                    .iter()
                    .map(|d| d.file_count)
                    .sum();
                let sum_w = (ui.available_width() - 4.0).max(260.0);

                if self.cleaner_selected_drive.is_none() {
                    // ── LEVEL 1: Calm Drives Overview (ONE Summary Card + ONE Clean Drive List Card) ──
                    let max_drv = self
                        .cleaner_drive_summaries
                        .first()
                        .map(|d| d.total_bytes)
                        .unwrap_or(1)
                        .max(1);
                    let mut drill_drive: Option<String> = None;

                    egui::Frame::NONE
                        .fill(pal.glass_card)
                        .stroke(Stroke::new(0.8_f32, pal.divider))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::symmetric(18, 16))
                        .show(ui, |ui| {
                            let bw = (sum_w - 38.0).max(200.0);
                            ui.set_min_width(bw);
                            ui.set_max_width(bw);
                            ui.allocate_ui_with_layout(
                                vec2(bw, 48.0),
                                if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) },
                                |ui| {
                                    ui.with_layout(Layout::top_down(if rtl { Align::Max } else { Align::Min }), |ui| {
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        ui.allocate_ui_with_layout(
                                            vec2(bw, 28.0),
                                            if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) },
                                            |ui| {
                                                ui.label(
                                                    RichText::new(format_size(total_all, false))
                                                        .font(bold_font(22.0))
                                                        .color(pal.text_strong),
                                                );
                                                ui.add_space(4.0);
                                                ui.label(
                                                    RichText::new(
                                                        t(lang, "إجمالي المساحة المفهرسة", "indexed across drives")
                                                            .as_ref(),
                                                    )
                                                    .size(12.5)
                                                    .color(pal.text_muted),
                                                );
                                            },
                                        );
                                        let meta = if lang == AppLang::Ar {
                                            shape_rtl(&format!(
                                                "{} أقراص · {} ملف · اضغط على أي قرص لاستعراض مجلداته",
                                                self.cleaner_drive_summaries.len(),
                                                compact_count(total_files_all)
                                            ))
                                            .into_owned()
                                        } else {
                                            format!(
                                                "{} drives  ·  {} files  ·  Click any drive to inspect folders",
                                                self.cleaner_drive_summaries.len(),
                                                compact_count(total_files_all)
                                            )
                                        };
                                        ui.label(
                                            RichText::new(meta)
                                                .monospace()
                                                .size(11.0)
                                                .color(pal.text_secondary),
                                        );
                                    });
                                },
                            );

                            // Single interactive 10px animated stacked drive bar (zero text clipping!)
                            ui.add_space(14.0);
                            let (sbar, _) = ui.allocate_exact_size(vec2(bw, 10.0), Sense::hover());
                            ui.painter()
                                .rect_filled(sbar, CornerRadius::same(5), pal.glass_chip);
                            let mut sx = if rtl { sbar.max.x } else { sbar.min.x };
                            for (idx, ds) in self.cleaner_drive_summaries.iter().enumerate() {
                                let raw_w = (ds.total_bytes as f32 / total_all as f32) * bw * enter_ease;
                                let rem = if rtl { sx - sbar.min.x } else { sbar.max.x - sx };
                                let sw = raw_w.max(if ds.total_bytes > 0 { 6.0 } else { 0.0 }).min(rem);
                                if sw <= 1.0 {
                                    break;
                                }
                                let seg_w = (sw - 2.0).max(2.0);
                                let rx = if rtl { sx - seg_w } else { sx };
                                let seg_r = Rect::from_min_size(pos2(rx, sbar.min.y), vec2(seg_w, 10.0));
                                let sresp = ui.interact(
                                    seg_r,
                                    ui.id().with(("drv_seg", idx)),
                                    Sense::click(),
                                );
                                let col = drv_palette[idx % drv_palette.len()];
                                ui.painter().rect_filled(
                                    if sresp.hovered() { seg_r.expand2(vec2(0.0, 2.0)) } else { seg_r },
                                    CornerRadius::same(4),
                                    col,
                                );
                                let pct = (ds.total_bytes as f32 / total_all as f32) * 100.0;
                                if sresp
                                    .on_hover_text(format!(
                                        "{}  —  {} ({:.1}% · {} files)",
                                        ds.drive,
                                        format_size(ds.total_bytes, false),
                                        pct,
                                        compact_count(ds.file_count)
                                    ))
                                    .clicked()
                                {
                                    drill_drive = Some(ds.drive.clone());
                                }
                                if rtl { sx -= sw; } else { sx += sw; }
                            }
                            ui.add_space(10.0);
                            ui.allocate_ui_with_layout(
                                vec2(bw, 20.0),
                                if rtl { Layout::right_to_left(Align::Center).with_main_wrap(true) } else { Layout::left_to_right(Align::Center).with_main_wrap(true) },
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 16.0;
                                    for (idx, ds) in self.cleaner_drive_summaries.iter().enumerate() {
                                        let (dr, _) =
                                            ui.allocate_exact_size(vec2(7.0, 12.0), Sense::hover());
                                        ui.painter().circle_filled(
                                            dr.center(),
                                            3.2,
                                            drv_palette[idx % drv_palette.len()],
                                        );
                                        ui.label(
                                            RichText::new(format!(
                                                "{}  {}",
                                                ds.drive,
                                                format_size(ds.total_bytes, false)
                                            ))
                                            .size(11.0)
                                            .color(pal.text_secondary),
                                        );
                                    }
                                },
                            );
                        });

                    ui.add_space(12.0);

                    ScrollArea::vertical()
                        .id_salt("cleaner_drives_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let inner_w = (ui.available_width() - 8.0).max(260.0);
                            ui.set_max_width(inner_w);
                            egui::Frame::NONE
                                .fill(pal.glass_card)
                                .stroke(Stroke::new(0.8_f32, pal.divider))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::symmetric(16, 6))
                                .show(ui, |ui| {
                                    let body_w = (inner_w - 34.0).max(200.0);
                                    ui.set_min_width(body_w);
                                    ui.set_max_width(body_w);

                                    for (idx, ds) in self.cleaner_drive_summaries.iter().enumerate() {
                                        if idx > 0 {
                                            let (sep_r, _) =
                                                ui.allocate_exact_size(vec2(body_w, 1.0), Sense::hover());
                                            ui.painter().line_segment(
                                                [
                                                    pos2(sep_r.min.x + 20.0, sep_r.center().y),
                                                    pos2(sep_r.max.x, sep_r.center().y),
                                                ],
                                                Stroke::new(0.6_f32, pal.divider),
                                            );
                                        }
                                        let (r, resp) =
                                            ui.allocate_exact_size(vec2(body_w, 56.0), Sense::click());
                                        let hov_t = ctx.animate_bool_with_time(
                                            ui.id().with(("drv_row_hov", idx)),
                                            resp.hovered(),
                                            0.14,
                                        );
                                        if hov_t > 0.01 {
                                            let a = (hov_t * if pal.is_light { 9.0 } else { 12.0 }) as u8;
                                            ui.painter().rect_filled(
                                                r.shrink2(vec2(0.0, 3.0)),
                                                CornerRadius::same(8),
                                                Color32::from_rgba_unmultiplied(
                                                    if pal.is_light { 15 } else { 255 },
                                                    if pal.is_light { 23 } else { 255 },
                                                    if pal.is_light { 42 } else { 255 },
                                                    a,
                                                ),
                                            );
                                        }
                                        let col = drv_palette[idx % drv_palette.len()];
                                        let pct = (ds.total_bytes as f32 / total_all as f32) * 100.0;
                                        let sub = if lang == AppLang::Ar {
                                            shape_rtl(&format!(
                                                "{} ملف · {:.1}% من المساحة",
                                                compact_count(ds.file_count),
                                                pct
                                            ))
                                            .into_owned()
                                        } else {
                                            format!(
                                                "{} files  ·  {:.1}% of indexed space",
                                                compact_count(ds.file_count),
                                                pct
                                            )
                                        };
                                        let frac = (ds.total_bytes as f32 / max_drv as f32).clamp(0.02, 1.0);
                                        let bar_w = 180.0_f32.min(body_w * 0.28);
                                        let shift_x = hov_t * 3.0;
                                        if rtl {
                                            ui.painter().circle_filled(pos2(r.max.x - 8.0, r.center().y), 4.0, col);
                                            ui.painter().text(
                                                pos2(r.max.x - 22.0, r.center().y - 9.0),
                                                egui::Align2::RIGHT_CENTER,
                                                &ds.drive,
                                                bold_font(14.5),
                                                pal.text_strong,
                                            );
                                            ui.painter().text(
                                                pos2(r.max.x - 22.0, r.center().y + 10.0),
                                                egui::Align2::RIGHT_CENTER,
                                                sub,
                                                FontId::proportional(11.0),
                                                pal.text_muted,
                                            );
                                            let bar_left = r.min.x + 32.0;
                                            ui.painter().text(
                                                pos2(bar_left, r.center().y - 8.0),
                                                egui::Align2::LEFT_CENTER,
                                                format_size(ds.total_bytes, false),
                                                bold_font(13.5),
                                                pal.text_strong,
                                            );
                                            let bar_r = Rect::from_min_size(pos2(bar_left, r.center().y + 8.0), vec2(bar_w, 4.0));
                                            ui.painter().rect_filled(bar_r, CornerRadius::same(2), pal.glass_chip);
                                            let fill_w = (bar_r.width() * frac * enter_ease).max(3.0);
                                            ui.painter().rect_filled(
                                                Rect::from_min_size(pos2(bar_r.max.x - fill_w, bar_r.min.y), vec2(fill_w, 4.0)),
                                                CornerRadius::same(2),
                                                col,
                                            );
                                            draw_chev_left(
                                                ui.painter(),
                                                r.min.x + 12.0 - shift_x,
                                                r.center().y,
                                                if resp.hovered() { pal.text_strong } else { pal.text_muted },
                                            );
                                        } else {
                                            ui.painter().circle_filled(pos2(r.min.x + 8.0, r.center().y), 4.0, col);
                                            ui.painter().text(
                                                pos2(r.min.x + 22.0, r.center().y - 9.0),
                                                egui::Align2::LEFT_CENTER,
                                                &ds.drive,
                                                bold_font(14.5),
                                                pal.text_strong,
                                            );
                                            ui.painter().text(
                                                pos2(r.min.x + 22.0, r.center().y + 10.0),
                                                egui::Align2::LEFT_CENTER,
                                                sub,
                                                FontId::proportional(11.0),
                                                pal.text_muted,
                                            );
                                            // Right aligned crisp tabular size + animated 4px share bar + chevron
                                            let bar_right = r.max.x - 32.0;
                                            ui.painter().text(
                                                pos2(bar_right, r.center().y - 8.0),
                                                egui::Align2::RIGHT_CENTER,
                                                format_size(ds.total_bytes, false),
                                                bold_font(13.5),
                                                pal.text_strong,
                                            );
                                            let bar_r = Rect::from_min_size(
                                                pos2(bar_right - bar_w, r.center().y + 8.0),
                                                vec2(bar_w, 4.0),
                                            );
                                            ui.painter().rect_filled(bar_r, CornerRadius::same(2), pal.glass_chip);
                                            ui.painter().rect_filled(
                                                Rect::from_min_size(
                                                    bar_r.min,
                                                    vec2((bar_r.width() * frac * enter_ease).max(3.0), 4.0),
                                                ),
                                                CornerRadius::same(2),
                                                col,
                                            );
                                            draw_chev_right(
                                                ui.painter(),
                                                r.max.x - 12.0 + shift_x,
                                                r.center().y,
                                                if resp.hovered() { pal.text_strong } else { pal.text_muted },
                                            );
                                        }

                                        if resp.clicked() {
                                            drill_drive = Some(ds.drive.clone());
                                        }
                                    }
                                });
                        });

                    if let Some(d) = drill_drive {
                        self.cleaner_selected_drive = Some(d.clone());
                        self.cleaner_confirm_trash = None;
                        self.cleaner_view_started_at = now;
                        self.load_folders_cached(&d);
                    }
                } else {
                    // ── LEVEL 2: Calm Folders Breakdown Inside Selected Drive ──
                    let cur_drive = self.cleaner_selected_drive.clone().unwrap_or_default();
                    let cur_drive_bytes = self
                        .cleaner_drive_summaries
                        .iter()
                        .find(|d| d.drive == cur_drive)
                        .map(|d| d.total_bytes)
                        .unwrap_or(1)
                        .max(1);
                    let max_bytes = self
                        .folder_sizes
                        .first()
                        .map(|f| f.total_bytes)
                        .unwrap_or(1)
                        .max(1);

                    // Top calm breadcrumb + opaque quick-switch drive dropdown
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 30.0),
                        if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) },
                        |ui| {
                        let (br, bresp) = ui.allocate_exact_size(vec2(96.0, 28.0), Sense::click());
                        ui.painter()
                            .rect_filled(br, CornerRadius::same(8), pal.glass_chip);
                        ui.painter().rect_stroke(
                            br,
                            CornerRadius::same(8),
                            Stroke::new(
                                0.7_f32,
                                if bresp.hovered() { pal.border_bright } else { pal.border_soft },
                            ),
                            StrokeKind::Inside,
                        );
                        if rtl {
                            draw_chev_right(ui.painter(), br.max.x - 12.0, br.center().y, pal.text_secondary);
                            ui.painter().text(
                                pos2(br.max.x - 22.0, br.center().y),
                                egui::Align2::RIGHT_CENTER,
                                t(lang, "الأقراص", "All drives").as_ref(),
                                medium_font(11.5),
                                pal.text_primary,
                            );
                        } else {
                            draw_chev_left(ui.painter(), br.min.x + 12.0, br.center().y, pal.text_secondary);
                            ui.painter().text(
                                pos2(br.min.x + 22.0, br.center().y),
                                egui::Align2::LEFT_CENTER,
                                t(lang, "الأقراص", "All drives").as_ref(),
                                medium_font(11.5),
                                pal.text_primary,
                            );
                        }
                        if bresp.clicked() {
                            self.cleaner_selected_drive = None;
                            self.cleaner_confirm_trash = None;
                            self.cleaner_view_started_at = now;
                        }

                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(&cur_drive)
                                .font(bold_font(15.0))
                                .color(pal.text_strong),
                        );
                        ui.label(
                            RichText::new(format_size(cur_drive_bytes, false))
                                .monospace()
                                .size(12.0)
                                .color(pal.text_secondary),
                        );

                        ui.with_layout(if rtl { Layout::left_to_right(Align::Center) } else { Layout::right_to_left(Align::Center) }, |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(t(lang, "استكشاف", "Explore").as_ref())
                                            .font(medium_font(11.0))
                                            .color(pal.text_primary),
                                    )
                                    .fill(pal.glass_chip)
                                    .corner_radius(CornerRadius::same(8))
                                    .min_size(vec2(64.0, 28.0)),
                                )
                                .clicked()
                            {
                                open_target(&cur_drive);
                            }

                            let (dr, dresp) =
                                ui.allocate_exact_size(vec2(72.0, 28.0), Sense::click());
                            ui.painter()
                                .rect_filled(dr, CornerRadius::same(8), pal.glass_chip);
                            ui.painter().rect_stroke(
                                dr,
                                CornerRadius::same(8),
                                Stroke::new(
                                    0.7_f32,
                                    if dresp.hovered() { pal.border_bright } else { pal.border_soft },
                                ),
                                StrokeKind::Inside,
                            );
                            ui.painter().text(
                                pos2(dr.min.x + 10.0, dr.center().y),
                                egui::Align2::LEFT_CENTER,
                                &cur_drive,
                                medium_font(11.0),
                                pal.text_primary,
                            );
                            draw_chev(ui.painter(), dr.max.x - 12.0, dr.center().y, pal.text_muted);
                            let dpop = ui.id().with("cl_drv_sw");
                            if dresp.clicked() {
                                ui.memory_mut(|m| m.toggle_popup(dpop));
                            }
                            egui::popup_below_widget(
                                ui,
                                dpop,
                                &dresp,
                                egui::PopupCloseBehavior::CloseOnClick,
                                |ui| {
                                    egui::Frame::NONE
                                        .fill(popup_bg_shared)
                                        .stroke(Stroke::new(0.8_f32, pal.border_bright))
                                        .corner_radius(CornerRadius::same(10))
                                        .inner_margin(Margin::same(6))
                                        .show(ui, |ui| {
                                            ui.set_min_width(116.0);
                                            let mut switch_drv: Option<String> = None;
                                            for ds in &self.cleaner_drive_summaries {
                                                let active = ds.drive == cur_drive;
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new(format!(
                                                                "{}  {}",
                                                                ds.drive,
                                                                format_size(ds.total_bytes, false)
                                                            ))
                                                            .font(if active { bold_font(11.5) } else { medium_font(11.5) })
                                                            .color(if active { pal.ice_accent } else { pal.text_primary }),
                                                        )
                                                        .fill(if active { pal.glass_chip } else { Color32::TRANSPARENT })
                                                        .corner_radius(CornerRadius::same(6))
                                                        .min_size(vec2(108.0, 24.0)),
                                                    )
                                                    .clicked()
                                                {
                                                    switch_drv = Some(ds.drive.clone());
                                                }
                                            }
                                            if let Some(d) = switch_drv {
                                                self.cleaner_selected_drive = Some(d.clone());
                                                self.cleaner_confirm_trash = None;
                                                self.cleaner_view_started_at = now;
                                                self.load_folders_cached(&d);
                                            }
                                        });
                                },
                            );
                        });
                    });
                    ui.add_space(10.0);

                    // Compact 10px animated top-folders share bar card
                    let top_n = self.folder_sizes.len().min(8);
                    if top_n > 0 {
                        let top_sum: u64 = self.folder_sizes[..top_n]
                            .iter()
                            .map(|f| f.total_bytes)
                            .sum::<u64>()
                            .max(1);
                        egui::Frame::NONE
                            .fill(pal.glass_card)
                            .stroke(Stroke::new(0.8_f32, pal.divider))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(16, 12))
                            .show(ui, |ui| {
                                let bw = (sum_w - 34.0).max(200.0);
                                ui.set_min_width(bw);
                                ui.set_max_width(bw);
                                let (sbar, _) = ui.allocate_exact_size(vec2(bw, 10.0), Sense::hover());
                                ui.painter()
                                    .rect_filled(sbar, CornerRadius::same(5), pal.glass_chip);
                                let mut sx = sbar.min.x;
                                for (idx, fs) in self.folder_sizes[..top_n].iter().enumerate() {
                                    let sw = ((fs.total_bytes as f32 / top_sum as f32) * bw * enter_ease)
                                        .max(if fs.total_bytes > 0 { 4.0 } else { 0.0 })
                                        .min(sbar.max.x - sx);
                                    if sw <= 1.0 {
                                        break;
                                    }
                                    let sr = Rect::from_min_size(
                                        pos2(sx, sbar.min.y),
                                        vec2((sw - 2.0).max(2.0), 10.0),
                                    );
                                    let sresp = ui.interact(
                                        sr,
                                        ui.id().with(("fld_seg", idx)),
                                        Sense::click(),
                                    );
                                    ui.painter().rect_filled(
                                        if sresp.hovered() { sr.expand2(vec2(0.0, 2.0)) } else { sr },
                                        CornerRadius::same(4),
                                        drv_palette[idx % drv_palette.len()],
                                    );
                                    let pct = (fs.total_bytes as f32 / cur_drive_bytes as f32) * 100.0;
                                    if sresp
                                        .on_hover_text(format!(
                                            "{}  —  {} ({:.1}% · {} files)",
                                            fs.name,
                                            format_size(fs.total_bytes, false),
                                            pct,
                                            compact_count(fs.file_count)
                                        ))
                                        .clicked()
                                    {
                                        open_target(&fs.path);
                                    }
                                    sx += sw;
                                }
                            });
                        ui.add_space(10.0);
                    }

                    ScrollArea::vertical()
                        .id_salt("cleaner_folders_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let inner_w = (ui.available_width() - 8.0).max(260.0);
                            ui.set_max_width(inner_w);
                            egui::Frame::NONE
                                .fill(pal.glass_card)
                                .stroke(Stroke::new(0.8_f32, pal.divider))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::symmetric(14, 6))
                                .show(ui, |ui| {
                                    let body_w = (inner_w - 30.0).max(200.0);
                                    ui.set_min_width(body_w);
                                    ui.set_max_width(body_w);
                                    let actions_w = 148.0;
                                    let right_stat_w = 104.0;
                                    let path_max_chars = ((body_w - right_stat_w - actions_w - 40.0) / 6.3)
                                        .max(22.0) as usize;

                                    for (idx, fs) in self.folder_sizes.iter().enumerate() {
                                        if idx > 0 {
                                            let (sep_r, _) =
                                                ui.allocate_exact_size(vec2(body_w, 1.0), Sense::hover());
                                            ui.painter().line_segment(
                                                [
                                                    pos2(sep_r.min.x + 18.0, sep_r.center().y),
                                                    pos2(sep_r.max.x, sep_r.center().y),
                                                ],
                                                Stroke::new(0.6_f32, pal.divider),
                                            );
                                        }
                                        let (r, resp) =
                                            ui.allocate_exact_size(vec2(body_w, 46.0), Sense::click());
                                        let hov_t = ctx.animate_bool_with_time(
                                            ui.id().with(("fld_row_hov", idx)),
                                            resp.hovered(),
                                            0.14,
                                        );
                                        if hov_t > 0.01 {
                                            let a = (hov_t * if pal.is_light { 9.0 } else { 12.0 }) as u8;
                                            ui.painter().rect_filled(
                                                r.shrink2(vec2(0.0, 2.0)),
                                                CornerRadius::same(8),
                                                Color32::from_rgba_unmultiplied(
                                                    if pal.is_light { 15 } else { 255 },
                                                    if pal.is_light { 23 } else { 255 },
                                                    if pal.is_light { 42 } else { 255 },
                                                    a,
                                                ),
                                            );
                                        }

                                        let col = drv_palette[idx % drv_palette.len()];
                                        let pct = (fs.total_bytes as f32 / cur_drive_bytes as f32) * 100.0;
                                        let trunc_p = middle_truncate_path(
                                            &compact_home_path(&fs.path),
                                            path_max_chars.saturating_sub(14).max(16),
                                        );
                                        let frac = (fs.total_bytes as f32 / max_bytes as f32).clamp(0.02, 1.0);
                                        let act_zone = if rtl {
                                            ui.painter().circle_filled(pos2(r.max.x - 8.0, r.center().y - 7.5), 3.2, col);
                                            let text_zone = Rect::from_min_max(
                                                pos2(r.min.x + right_stat_w + actions_w + 8.0, r.min.y),
                                                pos2(r.max.x - 20.0, r.max.y),
                                            );
                                            let text_clip = ui.painter().with_clip_rect(text_zone);
                                            text_clip.text(
                                                pos2(text_zone.max.x, r.center().y - 7.5),
                                                egui::Align2::RIGHT_CENTER,
                                                shape_rtl(&fs.name).as_ref(),
                                                bold_font(12.8),
                                                pal.text_strong,
                                            );
                                            text_clip.text(
                                                pos2(text_zone.max.x, r.center().y + 9.0),
                                                egui::Align2::RIGHT_CENTER,
                                                shape_rtl(&format!("{} · {} ملف · {:.1}%", trunc_p, compact_count(fs.file_count), pct)).as_ref(),
                                                FontId::proportional(10.6),
                                                pal.text_muted,
                                            );
                                            let stat_x = r.min.x + actions_w + 10.0;
                                            ui.painter().text(
                                                pos2(stat_x, r.center().y - 6.0),
                                                egui::Align2::LEFT_CENTER,
                                                format_size(fs.total_bytes, false),
                                                bold_font(12.8),
                                                pal.text_strong,
                                            );
                                            let bar_r = Rect::from_min_size(pos2(stat_x, r.center().y + 7.5), vec2(86.0, 3.0));
                                            ui.painter().rect_filled(bar_r, CornerRadius::same(2), pal.glass_chip);
                                            let fill_w = (bar_r.width() * frac * enter_ease).max(2.0);
                                            ui.painter().rect_filled(
                                                Rect::from_min_size(pos2(bar_r.max.x - fill_w, bar_r.min.y), vec2(fill_w, 3.0)),
                                                CornerRadius::same(2),
                                                col,
                                            );
                                            Rect::from_min_max(r.min, pos2(r.min.x + actions_w, r.max.y))
                                        } else {
                                            ui.painter().circle_filled(pos2(r.min.x + 8.0, r.center().y - 7.5), 3.2, col);
                                            let text_zone = Rect::from_min_max(
                                                pos2(r.min.x + 20.0, r.min.y),
                                                pos2(r.max.x - right_stat_w - actions_w - 8.0, r.max.y),
                                            );
                                            let text_clip = ui.painter().with_clip_rect(text_zone);
                                            text_clip.text(
                                                pos2(text_zone.min.x, r.center().y - 7.5),
                                                egui::Align2::LEFT_CENTER,
                                                shape_rtl(&fs.name).as_ref(),
                                                bold_font(12.8),
                                                pal.text_strong,
                                            );
                                            text_clip.text(
                                                pos2(text_zone.min.x, r.center().y + 9.0),
                                                egui::Align2::LEFT_CENTER,
                                                format!("{}  ·  {} files  ·  {:.1}%", shape_rtl(&trunc_p).as_ref(), compact_count(fs.file_count), pct),
                                                FontId::proportional(10.6),
                                                pal.text_muted,
                                            );
                                            let stat_x = r.max.x - actions_w - 10.0;
                                            ui.painter().text(
                                                pos2(stat_x, r.center().y - 6.0),
                                                egui::Align2::RIGHT_CENTER,
                                                format_size(fs.total_bytes, false),
                                                bold_font(12.8),
                                                pal.text_strong,
                                            );
                                            let bar_r = Rect::from_min_size(pos2(stat_x - 86.0, r.center().y + 7.5), vec2(86.0, 3.0));
                                            ui.painter().rect_filled(bar_r, CornerRadius::same(2), pal.glass_chip);
                                            ui.painter().rect_filled(
                                                Rect::from_min_size(bar_r.min, vec2((bar_r.width() * frac * enter_ease).max(2.0), 3.0)),
                                                CornerRadius::same(2),
                                                col,
                                            );
                                            Rect::from_min_max(pos2(r.max.x - actions_w, r.min.y), r.max)
                                        };
                                        let mut aui = ui.new_child(
                                            egui::UiBuilder::new()
                                                .max_rect(act_zone)
                                                .layout(if rtl { Layout::left_to_right(Align::Center) } else { Layout::right_to_left(Align::Center) }),
                                        );
                                        let alpha = (0.45 + 0.55 * hov_t).clamp(0.0, 1.0);
                                        let with_a = |c: Color32| {
                                            Color32::from_rgba_unmultiplied(
                                                c.r(),
                                                c.g(),
                                                c.b(),
                                                (c.a() as f32 * alpha) as u8,
                                            )
                                        };
                                        let mut action_hit = false;
                                        if aui
                                            .add_sized(
                                                vec2(40.0, 24.0),
                                                egui::Button::new(
                                                    RichText::new(t(lang, "حذف", "Trash").as_ref())
                                                        .size(11.0)
                                                        .color(with_a(if resp.hovered() {
                                                            col_danger_shared
                                                        } else {
                                                            pal.text_muted
                                                        })),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            pending_confirm = Some((fs.path.clone(), true));
                                            action_hit = true;
                                        }
                                        if aui
                                            .add_sized(
                                                vec2(40.0, 24.0),
                                                egui::Button::new(
                                                    RichText::new(t(lang, "بحث", "Find").as_ref())
                                                        .size(11.0)
                                                        .color(with_a(if resp.hovered() {
                                                            pal.ice_accent
                                                        } else {
                                                            pal.text_secondary
                                                        })),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            search_folder = Some(fs.path.clone());
                                            action_hit = true;
                                        }
                                        if aui
                                            .add_sized(
                                                vec2(40.0, 24.0),
                                                egui::Button::new(
                                                    RichText::new(t(lang, "فتح", "Open").as_ref())
                                                        .size(11.0)
                                                        .color(with_a(pal.text_secondary)),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            open_target(&fs.path);
                                            action_hit = true;
                                        }
                                        let resp = resp.on_hover_text(&fs.path);
                                        if !action_hit && resp.clicked() {
                                            open_target(&fs.path);
                                        }
                                        resp.context_menu(|ui| {
                                            if ui.button(t(lang, "فتح المجلد", "Open Folder").as_ref()).clicked() {
                                                open_target(&fs.path);
                                                ui.close_menu();
                                            }
                                            if ui
                                                .button(t(lang, "إظهار في المستكشف", "Reveal in Explorer").as_ref())
                                                .clicked()
                                            {
                                                reveal_in_explorer(&fs.path);
                                                ui.close_menu();
                                            }
                                            if ui
                                                .button(t(lang, "ابحث داخل المجلد", "Search Inside BlinkFind").as_ref())
                                                .clicked()
                                            {
                                                search_folder = Some(fs.path.clone());
                                                ui.close_menu();
                                            }
                                            if ui.button(t(lang, "نسخ المسار", "Copy Path").as_ref()).clicked() {
                                                if copy_to_clipboard(&fs.path) {
                                                    pending_toast = Some(if lang == AppLang::Ar { "تم نسخ المسار" } else { "Path copied" });
                                                }
                                                ui.close_menu();
                                            }
                                            ui.separator();
                                            if ui
                                                .button(
                                                    RichText::new(
                                                        t(lang, "نقل المجلد إلى سلة المحذوفات", "Move Folder to Recycle Bin")
                                                            .as_ref(),
                                                    )
                                                    .color(col_danger_shared),
                                                )
                                                .clicked()
                                            {
                                                pending_confirm = Some((fs.path.clone(), true));
                                                ui.close_menu();
                                            }
                                        });
                                    }
                                });
                            ui.add_space(10.0);
                        });
                }
            }
            CleanerTab::Duplicates => {
                // Opaque popup dropdown helper matching the calm drafting-glass palette
                let popup_bg = if pal.is_light {
                    Color32::from_rgb(252, 253, 255)
                } else {
                    Color32::from_rgb(30, 34, 42)
                };
                let draw_chevron = |painter: &egui::Painter, cx: f32, cy: f32, col: Color32| {
                    painter.line_segment(
                        [pos2(cx - 3.2, cy - 1.4), pos2(cx, cy + 1.8)],
                        Stroke::new(1.3_f32, col),
                    );
                    painter.line_segment(
                        [pos2(cx, cy + 1.8), pos2(cx + 3.2, cy - 1.4)],
                        Stroke::new(1.3_f32, col),
                    );
                };
                let draw_chevron_right = |painter: &egui::Painter, cx: f32, cy: f32, col: Color32| {
                    painter.line_segment(
                        [pos2(cx - 1.4, cy - 3.2), pos2(cx + 1.8, cy)],
                        Stroke::new(1.3_f32, col),
                    );
                    painter.line_segment(
                        [pos2(cx + 1.8, cy), pos2(cx - 1.4, cy + 3.2)],
                        Stroke::new(1.3_f32, col),
                    );
                };

                let mut rescan_now = false;
                let mut pending_report_export = false;
                let mut pending_report_copy = false;
                let mut group_bulk_req: Option<(Vec<String>, u64, String)> = None;
                let mut toggle_expand_hash: Option<String> = None;
                let mut toggle_full_hash: Option<String> = None;

                if self.cleaner_drive_summaries.is_empty() {
                    self.cleaner_drive_summaries = compute_drive_summaries(&self.store);
                }

                // Mandatory inline confirmation banner for bulk Delete / Trash Extras
                if let Some((bulk_paths, bulk_bytes, bulk_desc)) = self.dup_confirm_bulk.clone() {
                    let confirm_w = (ui.available_width() - 4.0).max(260.0);
                    egui::Frame::NONE
                        .fill(if pal.is_light {
                            Color32::from_rgb(254, 244, 244)
                        } else {
                            Color32::from_rgb(44, 28, 30)
                        })
                        .stroke(Stroke::new(
                            0.9_f32,
                            Color32::from_rgba_unmultiplied(196, 68, 74, 150),
                        ))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::symmetric(16, 12))
                        .show(ui, |ui| {
                            ui.set_min_width((confirm_w - 34.0).max(200.0));
                            ui.set_max_width((confirm_w - 34.0).max(200.0));
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.set_max_width((ui.available_width() - 188.0).max(160.0));
                                    ui.label(
                                        RichText::new(shape_rtl(&bulk_desc).as_ref())
                                            .font(bold_font(12.5))
                                            .color(Color32::from_rgb(196, 60, 68)),
                                    );
                                    let detail = if lang == AppLang::Ar {
                                        shape_rtl(&format!(
                                            "سيتم نقل {} ملف إلى سلة المحذوفات وتوفير {} (يبقى الأصل لكل مجموعة)",
                                            bulk_paths.len(),
                                            format_size(bulk_bytes, false)
                                        ))
                                        .into_owned()
                                    } else {
                                        format!(
                                            "Moves {} duplicate copies to Recycle Bin, freeing {} (1 original kept per group)",
                                            bulk_paths.len(),
                                            format_size(bulk_bytes, false)
                                        )
                                    };
                                    ui.label(
                                        RichText::new(detail).size(11.5).color(pal.text_secondary),
                                    );
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(
                                                    t(lang, "تأكيد الحذف", "Confirm").as_ref(),
                                                )
                                                .font(medium_font(11.5))
                                                .color(Color32::WHITE),
                                            )
                                            .fill(Color32::from_rgb(196, 60, 68))
                                            .corner_radius(CornerRadius::same(8))
                                            .min_size(vec2(76.0, 28.0)),
                                        )
                                        .clicked()
                                    {
                                        let mut trashed_count = 0usize;
                                        let mut failed_count = 0usize;
                                        let mut trashed_set = std::collections::HashSet::new();
                                        for p in &bulk_paths {
                                            if move_to_recycle_bin(p).is_ok() {
                                                trashed_count += 1;
                                                trashed_set.insert(p.clone());
                                            } else {
                                                failed_count += 1;
                                            }
                                        }
                                        if let Some(ref mut dr) = self.dup_result {
                                            for g in &mut dr.groups {
                                                g.paths.retain(|p| !trashed_set.contains(p));
                                            }
                                            dr.groups.retain(|g| g.paths.len() >= 2);
                                            dr.total_wasted_bytes =
                                                dr.groups.iter().map(|g| g.wasted_bytes()).sum();
                                        }
                                        self.dup_confirm_bulk = None;
                                        pending_toast = Some(if lang == AppLang::Ar {
                                            if failed_count == 0 {
                                                "تم نقل الملفات المكررة إلى سلة المحذوفات"
                                            } else {
                                                "تم نقل بعض الملفات وتعذّر نقل أخرى"
                                            }
                                        } else if failed_count == 0 {
                                            "Moved duplicates to Recycle Bin"
                                        } else {
                                            "Some files could not be moved to Recycle Bin"
                                        });
                                        let _ = trashed_count;
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(t(lang, "إلغاء", "Cancel").as_ref())
                                                    .font(medium_font(11.5))
                                                    .color(pal.text_secondary),
                                            )
                                            .fill(pal.glass_chip)
                                            .corner_radius(CornerRadius::same(8))
                                            .min_size(vec2(64.0, 28.0)),
                                        )
                                        .clicked()
                                    {
                                        self.dup_confirm_bulk = None;
                                    }
                                });
                            });
                        });
                    ui.add_space(10.0);
                }

                let scanning_now = self.dup_result.as_ref().is_some_and(|r| !r.done);
                let is_done = self.dup_result.as_ref().is_some_and(|r| r.done && r.status != "Cancelled");

                // Precompute category stats for the single unified summary card & segmented filter strip
                let (cnt_all, cnt_user, cnt_cache, cnt_sys, bytes_user, bytes_cache, bytes_sys) =
                    if is_done {
                        if let Some(ref res) = self.dup_result {
                            let mut cu = 0usize;
                            let mut cc = 0usize;
                            let mut cs = 0usize;
                            let mut bu = 0u64;
                            let mut bc = 0u64;
                            let mut bs = 0u64;
                            for g in &res.groups {
                                match g.category {
                                    DuplicateCategory::UserSafe => {
                                        cu += 1;
                                        bu += g.wasted_bytes();
                                    }
                                    DuplicateCategory::DevCache => {
                                        cc += 1;
                                        bc += g.wasted_bytes();
                                    }
                                    DuplicateCategory::SystemGame => {
                                        cs += 1;
                                        bs += g.wasted_bytes();
                                    }
                                }
                            }
                            (res.groups.len(), cu, cc, cs, bu, bc, bs)
                        } else {
                            (0, 0, 0, 0, 0, 0, 0)
                        }
                    } else {
                        (0, 0, 0, 0, 0, 0, 0)
                    };

                // Helper color palette (one restrained drafting-glass ramp — muted semantic dots only)
                let col_user = if pal.is_light {
                    Color32::from_rgb(26, 134, 92)
                } else {
                    Color32::from_rgb(66, 186, 136)
                };
                let col_cache = if pal.is_light {
                    Color32::from_rgb(176, 118, 22)
                } else {
                    Color32::from_rgb(220, 168, 72)
                };
                let col_sys = pal.text_muted;
                let col_danger = if pal.is_light {
                    Color32::from_rgb(186, 56, 64)
                } else {
                    Color32::from_rgb(228, 108, 112)
                };

                // ── ROW A: Single Unified Summary Card (the screen's ONE quiet hero moment) ──
                if is_done {
                    if let Some(ref res) = self.dup_result {
                        let visible_groups: Vec<usize> = res
                            .groups
                            .iter()
                            .enumerate()
                            .filter(|(_, g)| match self.dup_category_filter {
                                1 => g.category == DuplicateCategory::UserSafe,
                                2 => g.category == DuplicateCategory::DevCache,
                                3 => g.category == DuplicateCategory::SystemGame,
                                _ => true,
                            })
                            .map(|(i, _)| i)
                            .collect();
                        let vis_wasted: u64 = visible_groups
                            .iter()
                            .map(|&i| res.groups[i].wasted_bytes())
                            .sum();
                        let vis_extra: usize = visible_groups
                            .iter()
                            .map(|&i| res.groups[i].paths.len().saturating_sub(1))
                            .sum();

                        let sum_w = (ui.available_width() - 4.0).max(260.0);
                        egui::Frame::NONE
                            .fill(pal.glass_card)
                            .stroke(Stroke::new(0.8_f32, pal.divider))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(18, 14))
                            .show(ui, |ui| {
                                let bw = (sum_w - 38.0).max(200.0);
                                ui.set_min_width(bw);
                                ui.set_max_width(bw);

                                ui.allocate_ui_with_layout(
                                    vec2(bw, 48.0),
                                    if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) },
                                    |ui| {
                                    // Leading: Big crisp tabular reclaimable figure + quiet meta
                                    ui.with_layout(Layout::top_down(if rtl { Align::Max } else { Align::Min }), |ui| {
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        ui.allocate_ui_with_layout(
                                            vec2((bw - 270.0).max(160.0), 28.0),
                                            if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) },
                                            |ui| {
                                                ui.label(
                                                    RichText::new(format_size(vis_wasted, false))
                                                        .font(bold_font(22.0))
                                                        .color(pal.text_strong),
                                                );
                                                ui.add_space(4.0);
                                                ui.label(
                                                    RichText::new(
                                                        t(lang, "مساحة قابلة للاسترجاع", "reclaimable")
                                                            .as_ref(),
                                                    )
                                                    .size(12.5)
                                                    .color(pal.text_muted),
                                                );
                                            },
                                        );
                                        let meta = if lang == AppLang::Ar {
                                            shape_rtl(&format!(
                                                "{} مجموعة · {} نسخة مكررة",
                                                visible_groups.len(),
                                                vis_extra
                                            ))
                                            .into_owned()
                                        } else {
                                            format!(
                                                "{} groups  ·  {} extra copies",
                                                visible_groups.len(),
                                                vis_extra
                                            )
                                        };
                                        ui.label(
                                            RichText::new(meta)
                                                .monospace()
                                                .size(11.0)
                                                .color(pal.text_secondary),
                                        );
                                    });

                                    // Trailing: Quiet secondary actions + restrained destructive action
                                    ui.with_layout(if rtl { Layout::left_to_right(Align::Center) } else { Layout::right_to_left(Align::Center) }, |ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        if vis_extra > 0
                                            && ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(
                                                            t(lang, "حذف المكررات", "Remove extras")
                                                                .as_ref(),
                                                        )
                                                        .font(medium_font(11.5))
                                                        .color(col_danger),
                                                    )
                                                    .fill(Color32::from_rgba_unmultiplied(
                                                        196,
                                                        68,
                                                        74,
                                                        if pal.is_light { 16 } else { 26 },
                                                    ))
                                                    .stroke(Stroke::new(
                                                        0.8_f32,
                                                        Color32::from_rgba_unmultiplied(
                                                            196, 68, 74, 72,
                                                        ),
                                                    ))
                                                    .corner_radius(CornerRadius::same(8))
                                                    .min_size(vec2(104.0, 30.0)),
                                                )
                                                .clicked()
                                        {
                                            let all_extras: Vec<String> = visible_groups
                                                .iter()
                                                .flat_map(|&i| {
                                                    res.groups[i].paths.iter().skip(1).cloned()
                                                })
                                                .collect();
                                            group_bulk_req = Some((
                                                all_extras,
                                                vis_wasted,
                                                if lang == AppLang::Ar {
                                                    "تأكيد حذف المكررات المعروضة".into()
                                                } else {
                                                    "Confirm removing shown duplicates".into()
                                                },
                                            ));
                                        }
                                        if !res.groups.is_empty()
                                            && ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(
                                                            t(lang, "تصدير تقرير", "Export report")
                                                                .as_ref(),
                                                        )
                                                        .font(medium_font(11.5))
                                                        .color(pal.text_primary),
                                                    )
                                                    .fill(pal.glass_chip)
                                                    .corner_radius(CornerRadius::same(8))
                                                    .min_size(vec2(92.0, 30.0)),
                                                )
                                                .on_hover_text(
                                                    "Save structured Markdown report to Desktop for review",
                                                )
                                                .clicked()
                                        {
                                            pending_report_export = true;
                                        }
                                        if !res.groups.is_empty()
                                            && ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(
                                                            t(lang, "نسخ", "Copy").as_ref(),
                                                        )
                                                        .font(medium_font(11.5))
                                                        .color(pal.text_secondary),
                                                    )
                                                    .fill(pal.glass_chip)
                                                    .corner_radius(CornerRadius::same(8))
                                                    .min_size(vec2(52.0, 30.0)),
                                                )
                                                .on_hover_text("Copy Markdown report to clipboard")
                                                .clicked()
                                        {
                                            pending_report_copy = true;
                                        }
                                    });
                                });

                                // Calm single 6px proportional stacked share bar (User / Cache / System)
                                let total_b = (bytes_user + bytes_cache + bytes_sys).max(1);
                                if bytes_user + bytes_cache + bytes_sys > 0 {
                                    ui.add_space(12.0);
                                    let (sbar, _) =
                                        ui.allocate_exact_size(vec2(bw, 6.0), Sense::hover());
                                    ui.painter().rect_filled(
                                        sbar,
                                        CornerRadius::same(3),
                                        pal.glass_chip,
                                    );
                                    let mut sx = if rtl { sbar.max.x } else { sbar.min.x };
                                    for (seg_b, seg_c) in [
                                        (bytes_user, col_user),
                                        (bytes_cache, col_cache),
                                        (bytes_sys, col_sys),
                                    ] {
                                        if seg_b == 0 {
                                            continue;
                                        }
                                        let rem = if rtl { sx - sbar.min.x } else { sbar.max.x - sx };
                                        let sw = ((seg_b as f32 / total_b as f32) * bw)
                                            .max(4.0)
                                            .min(rem);
                                        if sw > 1.0 {
                                            let w_draw = (sw - 1.5).max(1.5);
                                            let rx = if rtl { sx - w_draw } else { sx };
                                            ui.painter().rect_filled(
                                                Rect::from_min_size(pos2(rx, sbar.min.y), vec2(w_draw, 6.0)),
                                                CornerRadius::same(3),
                                                seg_c,
                                            );
                                            if rtl { sx -= sw; } else { sx += sw; }
                                        }
                                    }
                                    ui.add_space(8.0);
                                    ui.allocate_ui_with_layout(
                                        vec2(bw, 18.0),
                                        if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) },
                                        |ui| {
                                        ui.spacing_mut().item_spacing.x = 16.0;
                                        for (dot_c, ar, en, b_val) in [
                                            (col_user, "شخصي", "User", bytes_user),
                                            (col_cache, "كاش", "Cache", bytes_cache),
                                            (col_sys, "نظام", "System", bytes_sys),
                                        ] {
                                            if b_val == 0 {
                                                continue;
                                            }
                                            let (dr, _) = ui.allocate_exact_size(
                                                vec2(7.0, 12.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().circle_filled(dr.center(), 3.2, dot_c);
                                            ui.label(
                                                RichText::new(format!(
                                                    "{}  {}",
                                                    t(lang, ar, en).as_ref(),
                                                    format_size(b_val, false)
                                                ))
                                                .size(11.0)
                                                .color(pal.text_secondary),
                                            );
                                        }
                                    });
                                }
                            });
                        ui.add_space(10.0);
                    }
                }

                // ── ROW B: Single Calm Control Bar (Segmented Category Track + Compact Opaque Dropdowns) ──
                {
                    let row_w = (ui.available_width() - 4.0).max(260.0);
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 30.0),
                        if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) },
                        |ui| {
                        // Leading: Quiet segmented category track (when results exist)
                        if is_done {
                            let cats: [(u8, &str, &str, usize); 4] = [
                                (0, "الكل", "All", cnt_all),
                                (1, "شخصي", "User", cnt_user),
                                (2, "كاش", "Cache", cnt_cache),
                                (3, "نظام", "System", cnt_sys),
                            ];
                            let track_w = 340.0_f32.min(row_w * 0.46);
                            let slot_w = (track_w - 4.0) / 4.0;
                            let (tr, _) =
                                ui.allocate_exact_size(vec2(track_w, 30.0), Sense::hover());
                            ui.painter()
                                .rect_filled(tr, CornerRadius::same(8), pal.glass_chip);
                            for (idx, (cid, ar, en, cnt)) in cats.iter().enumerate() {
                                let vis_idx = if rtl { 3 - idx } else { idx };
                                let r = Rect::from_min_size(
                                    pos2(tr.min.x + 2.0 + (vis_idx as f32) * slot_w, tr.min.y + 2.0),
                                    vec2(slot_w, 26.0),
                                );
                                let active = self.dup_category_filter == *cid;
                                let resp =
                                    ui.interact(r, ui.id().with(("dup_cat", idx)), Sense::click());
                                if active {
                                    ui.painter().rect_filled(
                                        r,
                                        CornerRadius::same(6),
                                        pal.glass_row_selected,
                                    );
                                    ui.painter().rect_stroke(
                                        r,
                                        CornerRadius::same(6),
                                        Stroke::new(0.7_f32, pal.border_soft),
                                        StrokeKind::Inside,
                                    );
                                }
                                let txt = format!("{} {}", t(lang, ar, en).as_ref(), cnt);
                                ui.painter().text(
                                    r.center(),
                                    egui::Align2::CENTER_CENTER,
                                    txt,
                                    if active { bold_font(11.0) } else { medium_font(11.0) },
                                    if active { pal.text_strong } else { pal.text_secondary },
                                );
                                if resp.clicked() {
                                    self.dup_category_filter = *cid;
                                }
                            }
                        }

                        // Trailing: Compact opaque dropdowns for Sort, Drive, Min Size + quiet Exclude System toggle
                        ui.with_layout(if rtl { Layout::left_to_right(Align::Center) } else { Layout::right_to_left(Align::Center) }, |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;

                            // Exclude system & games quiet chip toggle (neutral — accent hairline when on)
                            let skip_on = self.dup_skip_system;
                            let (sr, sresp) =
                                ui.allocate_exact_size(vec2(108.0, 28.0), Sense::click());
                            ui.painter().rect_filled(
                                sr,
                                CornerRadius::same(8),
                                if skip_on {
                                    pal.glass_row_selected
                                } else {
                                    pal.glass_chip
                                },
                            );
                            ui.painter().rect_stroke(
                                sr,
                                CornerRadius::same(8),
                                Stroke::new(
                                    0.8_f32,
                                    if skip_on || sresp.hovered() { pal.border_bright } else { pal.border_soft },
                                ),
                                StrokeKind::Inside,
                            );
                            ui.painter().circle_filled(
                                pos2(if rtl { sr.max.x - 11.0 } else { sr.min.x + 11.0 }, sr.center().y),
                                3.0,
                                if skip_on { col_user } else { pal.text_muted },
                            );
                            ui.painter().text(
                                pos2(if rtl { sr.max.x - 20.0 } else { sr.min.x + 20.0 }, sr.center().y),
                                if rtl { egui::Align2::RIGHT_CENTER } else { egui::Align2::LEFT_CENTER },
                                t(lang, "تخطي النظام", "Skip system").as_ref(),
                                medium_font(11.0),
                                if skip_on { pal.text_strong } else { pal.text_secondary },
                            );
                            if sresp
                                .on_hover_text("Skip Windows, Program Files, Steam & game folders for much faster scans")
                                .clicked()
                            {
                                self.dup_skip_system = !self.dup_skip_system;
                                rescan_now = true;
                            }

                            // Min size opaque dropdown
                            let sz_lbl = match self.dup_min_size_bytes {
                                x if x >= 100 * 1024 * 1024 => "≥ 100 MB",
                                x if x >= 10 * 1024 * 1024 => "≥ 10 MB",
                                x if x >= 1024 * 1024 => "≥ 1 MB",
                                _ => "≥ 64 KB",
                            };
                            let (szr, szresp) =
                                ui.allocate_exact_size(vec2(88.0, 28.0), Sense::click());
                            ui.painter()
                                .rect_filled(szr, CornerRadius::same(8), pal.glass_chip);
                            ui.painter().rect_stroke(
                                szr,
                                CornerRadius::same(8),
                                Stroke::new(
                                    0.7_f32,
                                    if szresp.hovered() { pal.border_bright } else { pal.border_soft },
                                ),
                                StrokeKind::Inside,
                            );
                            ui.painter().text(
                                pos2(szr.min.x + 10.0, szr.center().y),
                                egui::Align2::LEFT_CENTER,
                                sz_lbl,
                                medium_font(11.0),
                                pal.text_primary,
                            );
                            draw_chevron(ui.painter(), szr.max.x - 12.0, szr.center().y, pal.text_muted);
                            let sz_pop = ui.id().with("dup_sz_pop");
                            if szresp.clicked() {
                                ui.memory_mut(|m| m.toggle_popup(sz_pop));
                            }
                            egui::popup_below_widget(
                                ui,
                                sz_pop,
                                &szresp,
                                egui::PopupCloseBehavior::CloseOnClick,
                                |ui| {
                                    egui::Frame::NONE
                                        .fill(popup_bg)
                                        .stroke(Stroke::new(0.8_f32, pal.border_bright))
                                        .corner_radius(CornerRadius::same(10))
                                        .inner_margin(Margin::same(6))
                                        .show(ui, |ui| {
                                            ui.set_min_width(104.0);
                                            for (sz, lbl) in [
                                                (64 * 1024u64, "≥ 64 KB"),
                                                (1024 * 1024, "≥ 1 MB"),
                                                (10 * 1024 * 1024, "≥ 10 MB"),
                                                (100 * 1024 * 1024, "≥ 100 MB"),
                                            ] {
                                                let active = self.dup_min_size_bytes == sz;
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new(lbl)
                                                                .font(if active { bold_font(11.5) } else { medium_font(11.5) })
                                                                .color(if active { pal.ice_accent } else { pal.text_primary }),
                                                        )
                                                        .fill(if active { pal.glass_chip } else { Color32::TRANSPARENT })
                                                        .corner_radius(CornerRadius::same(6))
                                                        .min_size(vec2(96.0, 24.0)),
                                                    )
                                                    .clicked()
                                                {
                                                    self.dup_min_size_bytes = sz;
                                                    rescan_now = true;
                                                }
                                            }
                                        });
                                },
                            );

                            // Drive opaque dropdown
                            let drv_disp = match &self.dup_drive_filter {
                                Some(d) => d.clone(),
                                None => t(lang, "كل الأقراص", "All drives").into_owned(),
                            };
                            let (dr, dresp) =
                                ui.allocate_exact_size(vec2(96.0, 28.0), Sense::click());
                            ui.painter()
                                .rect_filled(dr, CornerRadius::same(8), pal.glass_chip);
                            ui.painter().rect_stroke(
                                dr,
                                CornerRadius::same(8),
                                Stroke::new(
                                    0.7_f32,
                                    if dresp.hovered() { pal.border_bright } else { pal.border_soft },
                                ),
                                StrokeKind::Inside,
                            );
                            ui.painter().text(
                                pos2(if rtl { dr.max.x - 10.0 } else { dr.min.x + 10.0 }, dr.center().y),
                                if rtl { egui::Align2::RIGHT_CENTER } else { egui::Align2::LEFT_CENTER },
                                &drv_disp,
                                medium_font(11.0),
                                pal.text_primary,
                            );
                            draw_chevron(ui.painter(), if rtl { dr.min.x + 12.0 } else { dr.max.x - 12.0 }, dr.center().y, pal.text_muted);
                            let drv_pop = ui.id().with("dup_drv_pop");
                            if dresp.clicked() {
                                ui.memory_mut(|m| m.toggle_popup(drv_pop));
                            }
                            egui::popup_below_widget(
                                ui,
                                drv_pop,
                                &dresp,
                                egui::PopupCloseBehavior::CloseOnClick,
                                |ui| {
                                    egui::Frame::NONE
                                        .fill(popup_bg)
                                        .stroke(Stroke::new(0.8_f32, pal.border_bright))
                                        .corner_radius(CornerRadius::same(10))
                                        .inner_margin(Margin::same(6))
                                        .show(ui, |ui| {
                                            ui.set_min_width(116.0);
                                            let all_on = self.dup_drive_filter.is_none();
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(t(lang, "كل الأقراص", "All drives").as_ref())
                                                            .font(if all_on { bold_font(11.5) } else { medium_font(11.5) })
                                                            .color(if all_on { pal.ice_accent } else { pal.text_primary }),
                                                    )
                                                    .fill(if all_on { pal.glass_chip } else { Color32::TRANSPARENT })
                                                    .corner_radius(CornerRadius::same(6))
                                                    .min_size(vec2(108.0, 24.0)),
                                                )
                                                .clicked()
                                            {
                                                self.dup_drive_filter = None;
                                                rescan_now = true;
                                            }
                                            for ds in &self.cleaner_drive_summaries {
                                                let active = self.dup_drive_filter.as_deref()
                                                    == Some(ds.drive.as_str());
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new(&ds.drive)
                                                                .font(if active { bold_font(11.5) } else { medium_font(11.5) })
                                                                .color(if active { pal.ice_accent } else { pal.text_primary }),
                                                        )
                                                        .fill(if active { pal.glass_chip } else { Color32::TRANSPARENT })
                                                        .corner_radius(CornerRadius::same(6))
                                                        .min_size(vec2(108.0, 24.0)),
                                                    )
                                                    .clicked()
                                                {
                                                    self.dup_drive_filter = Some(ds.drive.clone());
                                                    rescan_now = true;
                                                }
                                            }
                                        });
                                },
                            );

                            // Sort opaque dropdown
                            if is_done {
                                let sort_lbl = match self.dup_sort_mode {
                                    1 => t(lang, "الحجم", "Size"),
                                    2 => t(lang, "النسخ", "Copies"),
                                    3 => t(lang, "الاسم", "Name"),
                                    _ => t(lang, "الهدر", "Wasted"),
                                };
                                let (sor, soresp) =
                                    ui.allocate_exact_size(vec2(78.0, 28.0), Sense::click());
                                ui.painter()
                                    .rect_filled(sor, CornerRadius::same(8), pal.glass_chip);
                                ui.painter().rect_stroke(
                                    sor,
                                    CornerRadius::same(8),
                                    Stroke::new(
                                        0.7_f32,
                                        if soresp.hovered() { pal.border_bright } else { pal.border_soft },
                                    ),
                                    StrokeKind::Inside,
                                );
                                ui.painter().text(
                                    pos2(if rtl { sor.max.x - 10.0 } else { sor.min.x + 10.0 }, sor.center().y),
                                    if rtl { egui::Align2::RIGHT_CENTER } else { egui::Align2::LEFT_CENTER },
                                    sort_lbl.as_ref(),
                                    medium_font(11.0),
                                    pal.text_primary,
                                );
                                draw_chevron(ui.painter(), if rtl { sor.min.x + 12.0 } else { sor.max.x - 12.0 }, sor.center().y, pal.text_muted);
                                let so_pop = ui.id().with("dup_sort_pop");
                                if soresp.clicked() {
                                    ui.memory_mut(|m| m.toggle_popup(so_pop));
                                }
                                egui::popup_below_widget(
                                    ui,
                                    so_pop,
                                    &soresp,
                                    egui::PopupCloseBehavior::CloseOnClick,
                                    |ui| {
                                        egui::Frame::NONE
                                            .fill(popup_bg)
                                            .stroke(Stroke::new(0.8_f32, pal.border_bright))
                                            .corner_radius(CornerRadius::same(10))
                                            .inner_margin(Margin::same(6))
                                            .show(ui, |ui| {
                                                ui.set_min_width(116.0);
                                                for (sid, ar, en) in [
                                                    (0u8, "أكبر هدر", "Most wasted"),
                                                    (1u8, "حجم النسخة", "Largest file"),
                                                    (2u8, "الأكثر نسخاً", "Most copies"),
                                                    (3u8, "الاسم", "Name"),
                                                ] {
                                                    let active = self.dup_sort_mode == sid;
                                                    if ui
                                                        .add(
                                                            egui::Button::new(
                                                                RichText::new(t(lang, ar, en).as_ref())
                                                                    .font(if active { bold_font(11.5) } else { medium_font(11.5) })
                                                                    .color(if active { pal.ice_accent } else { pal.text_primary }),
                                                            )
                                                            .fill(if active { pal.glass_chip } else { Color32::TRANSPARENT })
                                                            .corner_radius(CornerRadius::same(6))
                                                            .min_size(vec2(108.0, 24.0)),
                                                        )
                                                        .clicked()
                                                    {
                                                        self.dup_sort_mode = sid;
                                                    }
                                                }
                                            });
                                    },
                                );
                            }
                        });
                    });
                }

                if rescan_now {
                    self.dup_confirm_bulk = None;
                    self.dup_expanded_hashes.clear();
                    self.dup_full_hashes.clear();
                    self.dup_scanner.start_scan(
                        self.store.clone(),
                        self.dup_min_size_bytes,
                        self.dup_drive_filter.clone(),
                        self.dup_skip_system,
                    );
                }

                ui.add_space(10.0);

                // ── Main Content: Progress OR Calm Collapsible Group Cards ──
                if let Some(ref res) = self.dup_result {
                    if scanning_now {
                        let frac = if res.progress_total > 0 {
                            (res.progress_done as f32 / res.progress_total as f32).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let pct = frac * 100.0;
                        let st_lbl = if lang == AppLang::Ar {
                            match res.stage {
                                0 => shape_rtl("تجميع الملفات حسب الحجم...").into_owned(),
                                1 => shape_rtl(&format!(
                                    "المرحلة 1/2: بصمة سريعة ({} / {} · {:.0}%)",
                                    res.progress_done, res.progress_total, pct
                                ))
                                .into_owned(),
                                _ => shape_rtl(&format!(
                                    "المرحلة 2/2: تحقق كامل ({} / {} · {:.0}%)",
                                    res.progress_done, res.progress_total, pct
                                ))
                                .into_owned(),
                            }
                        } else {
                            format!("{}  ({:.0}%)", res.status, pct)
                        };
                        egui::Frame::NONE
                            .fill(pal.glass_card)
                            .stroke(Stroke::new(0.8_f32, pal.divider))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::same(20))
                            .show(ui, |ui| {
                                ui.set_min_width((ui.available_width() - 42.0).max(200.0));
                                ui.label(
                                    RichText::new(st_lbl)
                                        .font(medium_font(13.0))
                                        .color(pal.text_strong),
                                );
                                ui.add_space(10.0);
                                ui.add(
                                    egui::ProgressBar::new(frac)
                                        .desired_width(ui.available_width())
                                        .desired_height(6.0)
                                        .fill(pal.ice_pill_bg)
                                        .corner_radius(CornerRadius::same(3))
                                        .animate(true),
                                );
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new(
                                        t(
                                            lang,
                                            "اختر حجماً أكبر أو قرصاً محدداً من القائمة أعلاه لفحص أسرع",
                                            "Pick a larger min size or a single drive above for faster scans",
                                        )
                                        .as_ref(),
                                    )
                                    .size(11.5)
                                    .color(pal.text_muted),
                                );
                            });
                        let rem = ui.available_height().max(0.0);
                        if rem > 0.5 {
                            ui.add_space(rem);
                        }
                    } else if res.status == "Cancelled" {
                        ui.label(
                            RichText::new(
                                t(
                                    lang,
                                    "تم إلغاء الفحص",
                                    "Scan cancelled",
                                )
                                .as_ref(),
                            )
                            .size(13.0)
                            .color(pal.text_muted),
                        );
                        let rem = ui.available_height().max(0.0);
                        if rem > 0.5 {
                            ui.add_space(rem);
                        }
                    } else {
                        let mut view_indices: Vec<usize> = res
                            .groups
                            .iter()
                            .enumerate()
                            .filter(|(_, g)| match self.dup_category_filter {
                                1 => g.category == DuplicateCategory::UserSafe,
                                2 => g.category == DuplicateCategory::DevCache,
                                3 => g.category == DuplicateCategory::SystemGame,
                                _ => true,
                            })
                            .map(|(i, _)| i)
                            .collect();

                        match self.dup_sort_mode {
                            1 => view_indices.sort_unstable_by(|&a, &b| {
                                res.groups[b].file_size.cmp(&res.groups[a].file_size)
                            }),
                            2 => view_indices.sort_unstable_by(|&a, &b| {
                                res.groups[b].paths.len().cmp(&res.groups[a].paths.len())
                            }),
                            3 => view_indices.sort_unstable_by(|&a, &b| {
                                res.groups[a]
                                    .display_name()
                                    .to_lowercase()
                                    .cmp(&res.groups[b].display_name().to_lowercase())
                            }),
                            _ => view_indices.sort_unstable_by(|&a, &b| {
                                res.groups[b]
                                    .wasted_bytes()
                                    .cmp(&res.groups[a].wasted_bytes())
                            }),
                        }

                        if view_indices.is_empty() {
                            ui.add_space(24.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new(
                                        t(
                                            lang,
                                            "لا توجد ملفات مكررة ضمن هذا التصنيف",
                                            "No duplicate files match this filter",
                                        )
                                        .as_ref(),
                                    )
                                    .size(13.0)
                                    .color(pal.text_muted),
                                );
                            });
                            let rem = ui.available_height().max(0.0);
                            if rem > 0.5 {
                                ui.add_space(rem);
                            }
                        } else {
                            let max_wasted = view_indices
                                .iter()
                                .map(|&i| res.groups[i].wasted_bytes())
                                .max()
                                .unwrap_or(1)
                                .max(1);

                            ScrollArea::vertical()
                                .id_salt("cleaner_dupes_scroll")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    let inner_w = (ui.available_width() - 8.0).max(260.0);
                                    ui.set_max_width(inner_w);
                                    let body_w = (inner_w - 30.0).max(200.0);

                                    for &gi in &view_indices {
                                        let g = &res.groups[gi];
                                        let wasted = g.wasted_bytes();
                                        let w_frac =
                                            (wasted as f32 / max_wasted as f32).clamp(0.02, 1.0);
                                        let is_expanded =
                                            self.dup_expanded_hashes.contains(&g.hash_short);
                                        let show_all_rows =
                                            self.dup_full_hashes.contains(&g.hash_short);
                                        let dot_col = match g.category {
                                            DuplicateCategory::UserSafe => col_user,
                                            DuplicateCategory::DevCache => col_cache,
                                            DuplicateCategory::SystemGame => col_sys,
                                        };

                                        egui::Frame::NONE
                                            .fill(pal.glass_card)
                                            .stroke(Stroke::new(0.8_f32, pal.divider))
                                            .corner_radius(CornerRadius::same(12))
                                            .inner_margin(Margin::symmetric(14, 12))
                                            .show(ui, |ui| {
                                                ui.set_min_width(body_w);
                                                ui.set_max_width(body_w);

                                                // Calm Collapsible Header Row
                                                let (hdr_r, hdr_resp) = ui.allocate_exact_size(
                                                    vec2(body_w, 36.0),
                                                    Sense::click(),
                                                );
                                                let hovered = hdr_resp.hovered();
                                let row_bg = if hovered && !is_expanded {
                                    Color32::from_rgba_unmultiplied(
                                        if pal.is_light { 15 } else { 255 },
                                        if pal.is_light { 23 } else { 255 },
                                        if pal.is_light { 42 } else { 255 },
                                        if pal.is_light { 7 } else { 8 },
                                    )
                                } else {
                                    Color32::TRANSPARENT
                                };
                                if row_bg != Color32::TRANSPARENT {
                                    ui.painter().rect_filled(
                                        hdr_r.expand2(vec2(6.0, 4.0)),
                                        CornerRadius::same(8),
                                        row_bg,
                                    );
                                }
                                if is_expanded {
                                    draw_chevron(
                                        ui.painter(),
                                        if rtl { hdr_r.max.x - 8.0 } else { hdr_r.min.x + 8.0 },
                                        hdr_r.center().y - 1.0,
                                        pal.text_muted,
                                    );
                                } else if rtl {
                                    draw_chev_left(
                                        ui.painter(),
                                        hdr_r.max.x - 8.0,
                                        hdr_r.center().y - 1.0,
                                        pal.text_muted,
                                    );
                                } else {
                                    draw_chevron_right(
                                        ui.painter(),
                                        hdr_r.min.x + 8.0,
                                        hdr_r.center().y - 1.0,
                                        pal.text_muted,
                                    );
                                }
                                let sub_meta = if lang == AppLang::Ar {
                                    let cat_raw = match g.category {
                                        DuplicateCategory::UserSafe => "شخصي",
                                        DuplicateCategory::DevCache => "كاش",
                                        DuplicateCategory::SystemGame => "نظام",
                                    };
                                    shape_rtl(&format!(
                                        "{} · {} نسخ × {} · #{}",
                                        cat_raw,
                                        g.paths.len(),
                                        format_size(g.file_size, false),
                                        g.hash_short
                                    ))
                                    .into_owned()
                                } else {
                                    let cat_raw = match g.category {
                                        DuplicateCategory::UserSafe => "User",
                                        DuplicateCategory::DevCache => "Cache",
                                        DuplicateCategory::SystemGame => "System",
                                    };
                                    format!(
                                        "{}  ·  {} copies × {} each  ·  #{}",
                                        cat_raw,
                                        g.paths.len(),
                                        format_size(g.file_size, false),
                                        g.hash_short
                                    )
                                };
                                let act_zone = if rtl {
                                    ui.painter().circle_filled(pos2(hdr_r.max.x - 24.0, hdr_r.center().y - 7.0), 3.3, dot_col);
                                    let name_clip = ui.painter().with_clip_rect(Rect::from_min_max(
                                        pos2(hdr_r.min.x + 210.0, hdr_r.min.y),
                                        pos2(hdr_r.max.x - 36.0, hdr_r.max.y),
                                    ));
                                    name_clip.text(
                                        pos2(hdr_r.max.x - 36.0, hdr_r.center().y - 7.5),
                                        egui::Align2::RIGHT_CENTER,
                                        shape_rtl(g.display_name()).as_ref(),
                                        bold_font(13.0),
                                        pal.text_strong,
                                    );
                                    name_clip.text(
                                        pos2(hdr_r.max.x - 36.0, hdr_r.center().y + 9.0),
                                        egui::Align2::RIGHT_CENTER,
                                        sub_meta,
                                        FontId::monospace(10.5),
                                        pal.text_muted,
                                    );
                                    ui.painter().text(
                                        pos2(hdr_r.min.x + 104.0, hdr_r.center().y - 5.0),
                                        egui::Align2::LEFT_CENTER,
                                        format_size(wasted, false),
                                        bold_font(13.0),
                                        pal.text_strong,
                                    );
                                    let bar_r = Rect::from_min_size(pos2(hdr_r.min.x + 104.0, hdr_r.center().y + 7.0), vec2(78.0, 3.0));
                                    ui.painter().rect_filled(bar_r, CornerRadius::same(2), pal.glass_chip);
                                    let fw = (bar_r.width() * w_frac).max(2.0);
                                    ui.painter().rect_filled(
                                        Rect::from_min_size(pos2(bar_r.max.x - fw, bar_r.min.y), vec2(fw, 3.0)),
                                        CornerRadius::same(2),
                                        dot_col,
                                    );
                                    Rect::from_min_max(hdr_r.min, pos2(hdr_r.min.x + 94.0, hdr_r.max.y))
                                } else {
                                    ui.painter().circle_filled(pos2(hdr_r.min.x + 24.0, hdr_r.center().y - 7.0), 3.3, dot_col);
                                    let name_clip = ui.painter().with_clip_rect(Rect::from_min_max(
                                        pos2(hdr_r.min.x + 36.0, hdr_r.min.y),
                                        pos2(hdr_r.max.x - 210.0, hdr_r.max.y),
                                    ));
                                    name_clip.text(
                                        pos2(hdr_r.min.x + 36.0, hdr_r.center().y - 7.5),
                                        egui::Align2::LEFT_CENTER,
                                        shape_rtl(g.display_name()).as_ref(),
                                        bold_font(13.0),
                                        pal.text_strong,
                                    );
                                    name_clip.text(
                                        pos2(hdr_r.min.x + 36.0, hdr_r.center().y + 9.0),
                                        egui::Align2::LEFT_CENTER,
                                        sub_meta,
                                        FontId::monospace(10.5),
                                        pal.text_muted,
                                    );
                                    ui.painter().text(
                                        pos2(hdr_r.max.x - 104.0, hdr_r.center().y - 5.0),
                                        egui::Align2::RIGHT_CENTER,
                                        format_size(wasted, false),
                                        bold_font(13.0),
                                        pal.text_strong,
                                    );
                                    let bar_r = Rect::from_min_size(pos2(hdr_r.max.x - 182.0, hdr_r.center().y + 7.0), vec2(78.0, 3.0));
                                    ui.painter().rect_filled(bar_r, CornerRadius::same(2), pal.glass_chip);
                                    ui.painter().rect_filled(
                                        Rect::from_min_size(bar_r.min, vec2(bar_r.width() * w_frac, 3.0)),
                                        CornerRadius::same(2),
                                        dot_col,
                                    );
                                    Rect::from_min_max(pos2(hdr_r.max.x - 94.0, hdr_r.min.y), hdr_r.max)
                                };
                                let mut bui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(act_zone)
                                        .layout(if rtl { Layout::left_to_right(Align::Center) } else { Layout::right_to_left(Align::Center) }),
                                );
                                                let trash_clicked = bui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new(
                                                                t(lang, "حذف الزائد", "Trash extras")
                                                                    .as_ref(),
                                                            )
                                                            .font(medium_font(11.0))
                                                            .color(col_danger),
                                                        )
                                                        .fill(pal.glass_chip)
                                                        .corner_radius(CornerRadius::same(7))
                                                        .min_size(vec2(86.0, 26.0)),
                                                    )
                                                    .clicked();
                                                if trash_clicked {
                                                    group_bulk_req = Some((
                                                        g.paths[1..].to_vec(),
                                                        wasted,
                                                        if lang == AppLang::Ar {
                                                            format!(
                                                                "تأكيد حذف مكررات {}",
                                                                g.display_name()
                                                            )
                                                        } else {
                                                            format!(
                                                                "Confirm removing extras of {}",
                                                                g.display_name()
                                                            )
                                                        },
                                                    ));
                                                } else if hdr_resp.clicked() {
                                                    toggle_expand_hash = Some(g.hash_short.clone());
                                                }

                                                // Collapsible detail rows (max 8 by default so 37-copy groups stay tidy!)
                                                if is_expanded {
                                                    ui.add_space(6.0);
                                                    let max_rows = if show_all_rows {
                                                        g.paths.len()
                                                    } else {
                                                        8.min(g.paths.len())
                                                    };
                                                    let actions_w = 112.0;
                                                    let tag_w = 56.0;
                                                    let path_max_chars =
                                                        ((body_w - tag_w - actions_w - 28.0) / 6.3)
                                                            .max(24.0)
                                                            as usize;

                                                    for (pi, path) in
                                                        g.paths[..max_rows].iter().enumerate()
                                                    {
                                                        let (sep_r, _) = ui.allocate_exact_size(
                                                            vec2(body_w, 1.0),
                                                            Sense::hover(),
                                                        );
                                                        ui.painter().line_segment(
                                                            [
                                                                pos2(
                                                                    sep_r.min.x + 12.0,
                                                                    sep_r.center().y,
                                                                ),
                                                                pos2(
                                                                    sep_r.max.x,
                                                                    sep_r.center().y,
                                                                ),
                                                            ],
                                                            Stroke::new(0.6_f32, pal.divider),
                                                        );

                                                        let is_keep = pi == 0;
                                                        let (rr, rresp) = ui.allocate_exact_size(
                                                            vec2(body_w, 28.0),
                                                            Sense::hover(),
                                                        );
                                                        let row_hov = rresp.hovered();
                                                        if row_hov {
                                                            ui.painter().rect_filled(
                                                                rr,
                                                                CornerRadius::same(6),
                                                                Color32::from_rgba_unmultiplied(
                                                                    if pal.is_light { 15 } else { 255 },
                                                                    if pal.is_light { 23 } else { 255 },
                                                                    if pal.is_light { 42 } else { 255 },
                                                                    if pal.is_light { 8 } else { 10 },
                                                                ),
                                                            );
                                                        }

                                                        let pretty = compact_home_path(path);
                                                        let shown = middle_truncate_path(
                                                            &pretty,
                                                            path_max_chars,
                                                        );
                                                        let tag_txt = t(
                                                            lang,
                                                            if is_keep { "الأصل" } else { "مكرر" },
                                                            if is_keep { "Original" } else { "Copy" },
                                                        );
                                                        let tag_col = if is_keep { col_user } else { pal.text_muted };
                                                        let a_zone = if rtl {
                                                            ui.painter().circle_filled(pos2(rr.max.x - 16.0, rr.center().y), 2.6, tag_col);
                                                            ui.painter().text(
                                                                pos2(rr.max.x - 26.0, rr.center().y),
                                                                egui::Align2::RIGHT_CENTER,
                                                                tag_txt.as_ref(),
                                                                if is_keep { medium_font(10.5) } else { FontId::proportional(10.5) },
                                                                tag_col,
                                                            );
                                                            let text_zone = Rect::from_min_max(
                                                                pos2(rr.min.x + actions_w + 6.0, rr.min.y),
                                                                pos2(rr.max.x - 26.0 - tag_w, rr.max.y),
                                                            );
                                                            ui.painter().with_clip_rect(text_zone).text(
                                                                pos2(text_zone.max.x, rr.center().y),
                                                                egui::Align2::RIGHT_CENTER,
                                                                shape_rtl(&shown).as_ref(),
                                                                FontId::proportional(11.2),
                                                                pal.text_primary,
                                                            );
                                                            Rect::from_min_max(rr.min, pos2(rr.min.x + actions_w, rr.max.y))
                                                        } else {
                                                            ui.painter().circle_filled(pos2(rr.min.x + 16.0, rr.center().y), 2.6, tag_col);
                                                            ui.painter().text(
                                                                pos2(rr.min.x + 26.0, rr.center().y),
                                                                egui::Align2::LEFT_CENTER,
                                                                tag_txt.as_ref(),
                                                                if is_keep { medium_font(10.5) } else { FontId::proportional(10.5) },
                                                                tag_col,
                                                            );
                                                            let text_zone = Rect::from_min_max(
                                                                pos2(rr.min.x + 26.0 + tag_w, rr.min.y),
                                                                pos2(rr.max.x - actions_w - 6.0, rr.max.y),
                                                            );
                                                            ui.painter().with_clip_rect(text_zone).text(
                                                                pos2(text_zone.min.x, rr.center().y),
                                                                egui::Align2::LEFT_CENTER,
                                                                shape_rtl(&shown).as_ref(),
                                                                FontId::proportional(11.2),
                                                                pal.text_primary,
                                                            );
                                                            Rect::from_min_max(pos2(rr.max.x - actions_w, rr.min.y), rr.max)
                                                        };
                                                        let _ = rresp.on_hover_text(path);
                                                        let mut aui = ui.new_child(
                                                            egui::UiBuilder::new()
                                                                .max_rect(a_zone)
                                                                .layout(if rtl { Layout::left_to_right(Align::Center) } else { Layout::right_to_left(Align::Center) }),
                                                        );
                                                        if !is_keep {
                                                            if aui
                                                                .add_sized(
                                                                    vec2(38.0, 22.0),
                                                                    egui::Button::new(
                                                                        RichText::new(
                                                                            t(lang, "حذف", "Trash")
                                                                                .as_ref(),
                                                                        )
                                                                        .size(11.0)
                                                                        .color(if row_hov {
                                                                            col_danger
                                                                        } else {
                                                                            pal.text_muted
                                                                        }),
                                                                    )
                                                                    .frame(false),
                                                                )
                                                                .clicked()
                                                            {
                                                                trash_path =
                                                                    Some((path.clone(), false));
                                                            }
                                                        } else {
                                                            aui.add_space(38.0);
                                                        }
                                                        if aui
                                                            .add(
                                                                egui::Button::new(
                                                                    RichText::new(
                                                                        t(lang, "عرض", "Show")
                                                                            .as_ref(),
                                                                    )
                                                                    .size(11.0)
                                                                    .color(if row_hov {
                                                                        pal.ice_accent
                                                                    } else {
                                                                        pal.text_secondary
                                                                    }),
                                                                )
                                                                .frame(false),
                                                            )
                                                            .clicked()
                                                        {
                                                            reveal_in_explorer(path);
                                                        }
                                                    }

                                                    if g.paths.len() > 8 {
                                                        ui.add_space(4.0);
                                                        let more_lbl = if show_all_rows {
                                                            t(lang, "إخفاء النسخ الزائدة", "Show fewer")
                                                                .into_owned()
                                                        } else if lang == AppLang::Ar {
                                                            shape_rtl(&format!(
                                                                "عرض كل النسخ ({})",
                                                                g.paths.len()
                                                            ))
                                                            .into_owned()
                                                        } else {
                                                            format!(
                                                                "Show all {} copies",
                                                                g.paths.len()
                                                            )
                                                        };
                                                        if ui
                                                            .add(
                                                                egui::Button::new(
                                                                    RichText::new(more_lbl)
                                                                        .font(medium_font(11.0))
                                                                        .color(pal.ice_accent),
                                                                )
                                                                .frame(false),
                                                            )
                                                            .clicked()
                                                        {
                                                            toggle_full_hash =
                                                                Some(g.hash_short.clone());
                                                        }
                                                    }
                                                }
                                            });
                                        ui.add_space(8.0);
                                    }
                                });
                        }
                    }
                } else {
                    let rem = ui.available_height().max(0.0);
                    if rem > 0.5 {
                        ui.add_space(rem);
                    }
                }

                if let Some(h) = toggle_expand_hash {
                    if !self.dup_expanded_hashes.remove(&h) {
                        self.dup_expanded_hashes.insert(h);
                    }
                }
                if let Some(h) = toggle_full_hash {
                    if !self.dup_full_hashes.remove(&h) {
                        self.dup_full_hashes.insert(h);
                    }
                }
                if let Some(req) = group_bulk_req {
                    self.dup_confirm_bulk = Some(req);
                }
                if pending_report_export || pending_report_copy {
                    if let Some(ref res) = self.dup_result {
                        let scope_str = match &self.dup_drive_filter {
                            Some(d) => format!(
                                "{} (≥ {})",
                                d,
                                format_size(self.dup_min_size_bytes, false)
                            ),
                            None => format!(
                                "All Drives (≥ {})",
                                format_size(self.dup_min_size_bytes, false)
                            ),
                        };
                        if pending_report_copy {
                            let md = build_duplicates_ai_report(res, &scope_str);
                            if copy_to_clipboard(&md) {
                                pending_toast = Some(if lang == AppLang::Ar {
                                    "تم نسخ التقرير إلى الحافظة"
                                } else {
                                    "Report copied to clipboard"
                                });
                            }
                        }
                        if pending_report_export {
                            match export_duplicates_ai_report(res, &scope_str) {
                                Ok(path) => {
                                    reveal_in_explorer(&path);
                                    pending_toast = Some(if lang == AppLang::Ar {
                                        "تم حفظ التقرير على سطح المكتب"
                                    } else {
                                        "Report saved to Desktop"
                                    });
                                }
                                Err(_) => {
                                    pending_toast = Some("Failed to export report");
                                }
                            }
                        }
                    }
                }
            }
        }

        if let Some(m) = pending_toast {
            self.toast(m);
        }
        if let Some(c) = pending_confirm {
            self.cleaner_confirm_trash = Some(c);
        }
        if let Some(dir) = search_folder {
            self.active_overlay = ActiveOverlay::None;
            self.query = format!("path:{} ", dir.trim_end_matches('\\'));
            self.needs_search = true;
            self.focus_search_box = true;
        }

        if let Some((tp, is_dir)) = trash_path {
            match move_to_recycle_bin(&tp) {
                Ok(()) => {
                    self.toast(if lang == AppLang::Ar {
                        "تم النقل إلى سلة المحذوفات"
                    } else {
                        "Moved to Recycle Bin"
                    });
                    if is_dir {
                        self.folder_sizes.retain(|f| !f.path.eq_ignore_ascii_case(&tp));
                        for v in self.cleaner_folder_cache.values_mut() {
                            v.retain(|f| !f.path.eq_ignore_ascii_case(&tp));
                        }
                    } else {
                        self.largest_files.retain(|f| f.path != tp);
                    }
                    if let Some(ref mut dr) = self.dup_result {
                        for g in &mut dr.groups {
                            g.paths.retain(|p| p != &tp);
                        }
                        dr.groups.retain(|g| g.paths.len() >= 2);
                        dr.total_wasted_bytes = dr.groups.iter().map(|g| g.wasted_bytes()).sum();
                    }
                }
                Err(e) => self.toast(format!("Trash error: {}", e)),
            }
        }
    }

    /// Feature #4: Smart Clipboard History overlay (searchable, persistent, 1-click copy).
    fn ui_clipboard_history(&mut self, ui: &mut Ui, _ctx: &egui::Context, pal: &GlacialPalette) {
        let lang = self.config.lang;
        let rtl = lang == AppLang::Ar;
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 30.0),
            if rtl {
                Layout::right_to_left(Align::Center)
            } else {
                Layout::left_to_right(Align::Center)
            },
            |ui| {
                ui.label(
                    RichText::new(t(lang, "سجل الحافظة الذكي", "Clipboard History").as_ref())
                        .font(bold_font(16.0))
                        .color(pal.text_strong),
                );
                ui.with_layout(
                    if rtl {
                        Layout::left_to_right(Align::Center)
                    } else {
                        Layout::right_to_left(Align::Center)
                    },
                    |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(t(lang, "تم", "Done").as_ref())
                                        .font(bold_font(12.0))
                                        .color(pal.ice_pill_text),
                                )
                                .fill(pal.ice_pill_bg)
                                .corner_radius(CornerRadius::same(9))
                                .min_size(vec2(60.0, 26.0)),
                            )
                            .clicked()
                        {
                            self.active_overlay = ActiveOverlay::None;
                            self.focus_search_box = true;
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(t(lang, "مسح الكل", "Clear All").as_ref())
                                        .size(11.5)
                                        .color(pal.text_secondary),
                                )
                                .fill(pal.glass_chip)
                                .corner_radius(CornerRadius::same(8)),
                            )
                            .clicked()
                        {
                            self.clipboard_history.clear();
                        }
                    },
                );
            },
        );
        ui.add_space(8.0);

        egui::Frame::NONE
            .fill(pal.glass_search)
            .stroke(Stroke::new(1.0_f32, pal.border_soft))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.add_sized(
                    vec2(ui.available_width(), 20.0),
                    TextEdit::singleline(&mut self.clipboard_filter)
                        .frame(false)
                        .horizontal_align(if rtl { Align::Max } else { Align::Min })
                        .font(FontId::proportional(13.5))
                        .text_color(pal.text_strong)
                        .hint_text(
                            RichText::new(
                                t(lang, "ابحث في النصوص المنسوخة...", "Filter clipboard snippets...")
                                    .as_ref(),
                            )
                            .color(pal.text_muted),
                        ),
                );
            });
        ui.add_space(8.0);

        let fl = self.clipboard_filter.to_lowercase();
        let items = self.clipboard_history.snapshot();
        let filtered: Vec<_> = items
            .into_iter()
            .filter(|e| fl.is_empty() || e.text.to_lowercase().contains(&fl))
            .collect();

        if filtered.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label(
                    RichText::new(
                        t(
                            lang,
                            "لا توجد نصوص محفوظة بعد — انسخ أي نص ليظهر هنا تلقائياً",
                            "No clipboard snippets yet — copy any text to see it here",
                        )
                        .as_ref(),
                    )
                    .size(13.0)
                    .color(pal.text_muted),
                );
            });
            return;
        }

        ScrollArea::vertical()
            .id_salt("clipboard_history_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for entry in filtered {
                    let (r, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
                    ui.painter().rect(
                        r,
                        CornerRadius::same(10),
                        if resp.hovered() {
                            pal.glass_row_selected
                        } else {
                            pal.glass_card
                        },
                        Stroke::new(0.8_f32, pal.border_soft),
                        StrokeKind::Inside,
                    );
                    if rtl {
                        let clip = ui.painter().with_clip_rect(Rect::from_min_max(
                            pos2(r.min.x + 56.0, r.min.y),
                            pos2(r.max.x - 12.0, r.max.y),
                        ));
                        clip.text(
                            pos2(r.max.x - 12.0, r.center().y),
                            egui::Align2::RIGHT_CENTER,
                            shape_rtl(&entry.preview).as_ref(),
                            FontId::proportional(12.5),
                            pal.text_primary,
                        );
                        ui.painter().text(
                            pos2(r.min.x + 12.0, r.center().y),
                            egui::Align2::LEFT_CENTER,
                            &entry.timestamp,
                            FontId::proportional(10.5),
                            pal.text_muted,
                        );
                    } else {
                        let clip = ui.painter().with_clip_rect(Rect::from_min_max(
                            pos2(r.min.x + 12.0, r.min.y),
                            pos2(r.max.x - 56.0, r.max.y),
                        ));
                        clip.text(
                            pos2(r.min.x + 12.0, r.center().y),
                            egui::Align2::LEFT_CENTER,
                            shape_rtl(&entry.preview).as_ref(),
                            FontId::proportional(12.5),
                            pal.text_primary,
                        );
                        ui.painter().text(
                            pos2(r.max.x - 10.0, r.center().y),
                            egui::Align2::RIGHT_CENTER,
                            &entry.timestamp,
                            FontId::proportional(10.5),
                            pal.text_muted,
                        );
                    }
                    if resp.clicked() {
                        if copy_to_clipboard(&entry.text) {
                            self.toast(if lang == AppLang::Ar {
                                "تم النسخ إلى الحافظة"
                            } else {
                                "Copied snippet to clipboard"
                            });
                            self.active_overlay = ActiveOverlay::None;
                        }
                    }
                    ui.add_space(4.0);
                }
            });
    }
    /// Feature #6: Bulk Rename modal with live Before -> After preview and safe Undo.
    fn ui_bulk_rename_modal(
        &mut self,
        ctx: &egui::Context,
        card_rect: Rect,
        pal: &GlacialPalette,
    ) {
        let lang = self.config.lang;
        let targets = self.selected_file_paths();
        let modal_w = (card_rect.width() - 48.0).clamp(380.0, 560.0);
        let modal_h = (card_rect.height() - 60.0).clamp(340.0, 480.0);

        let compute_new_name = |orig_name: &str, idx: usize, find: &str, repl: &str, prefix: &str, suffix: &str, num: bool| -> String {
            let p = std::path::Path::new(orig_name);
            let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| orig_name.to_string());
            let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
            let mut s = if !find.is_empty() {
                stem.replace(find, repl)
            } else {
                stem
            };
            if !prefix.is_empty() {
                s = format!("{}{}", prefix, s);
            }
            if !suffix.is_empty() {
                s = format!("{}{}", s, suffix);
            }
            if num {
                s = format!("{}_{:03}", s, idx + 1);
            }
            format!("{}{}", s, ext)
        };

        egui::Area::new(Id::new("blinkfind_bulk_rename_modal"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(
                card_rect.center().x - modal_w * 0.5,
                card_rect.center().y - modal_h * 0.5,
            ))
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(if pal.is_light {
                        Color32::from_rgb(248, 250, 253)
                    } else {
                        Color32::from_rgb(22, 52, 66)
                    })
                    .stroke(Stroke::new(1.2_f32, pal.border_soft))
                    .corner_radius(CornerRadius::same(16))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 10],
                        blur: 24,
                        spread: 0,
                        color: Color32::from_black_alpha(120),
                    })
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_min_size(vec2(modal_w - 28.0, modal_h - 28.0));
                        ui.set_max_size(vec2(modal_w - 28.0, modal_h - 28.0));

                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(t(lang, "إعادة التسمية الجماعية", "Bulk Rename").as_ref())
                                    .font(bold_font(15.0))
                                    .color(pal.text_strong),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("×").clicked() {
                                    self.bulk_rename_open = false;
                                }
                            });
                        });
                        ui.add_space(6.0);

                        ui.horizontal(|ui| {
                            ui.label(t(lang, "بحث:", "Find:").as_ref());
                            ui.add_sized(vec2(140.0, 22.0), TextEdit::singleline(&mut self.bulk_find));
                            ui.label(t(lang, "استبدال:", "Replace:").as_ref());
                            ui.add_sized(vec2(140.0, 22.0), TextEdit::singleline(&mut self.bulk_replace));
                        });
                        ui.horizontal(|ui| {
                            ui.label(t(lang, "بادئة:", "Prefix:").as_ref());
                            ui.add_sized(vec2(120.0, 22.0), TextEdit::singleline(&mut self.bulk_prefix));
                            ui.label(t(lang, "لاحقة:", "Suffix:").as_ref());
                            ui.add_sized(vec2(120.0, 22.0), TextEdit::singleline(&mut self.bulk_suffix));
                        });
                        ui.checkbox(
                            &mut self.bulk_add_numbering,
                            t(lang, "إضافة ترقيم تلقائي (_001, _002...)", "Add sequential numbering (_001, _002...)").as_ref(),
                        );
                        ui.add_space(6.0);

                        ScrollArea::vertical()
                            .id_salt("bulk_rename_preview")
                            .max_height((modal_h - 190.0).max(100.0))
                            .show(ui, |ui| {
                                for (i, p) in targets.iter().enumerate() {
                                    let orig = std::path::Path::new(p)
                                        .file_name()
                                        .map(|s| s.to_string_lossy().into_owned())
                                        .unwrap_or_default();
                                    let new_n = compute_new_name(
                                        &orig,
                                        i,
                                        &self.bulk_find,
                                        &self.bulk_replace,
                                        &self.bulk_prefix,
                                        &self.bulk_suffix,
                                        self.bulk_add_numbering,
                                    );
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(shape_rtl(&orig).as_ref())
                                                .size(11.5)
                                                .color(pal.text_muted),
                                        );
                                        ui.label(RichText::new("→").color(pal.ice_accent));
                                        ui.label(
                                            RichText::new(shape_rtl(&new_n).as_ref())
                                                .font(medium_font(11.5))
                                                .color(pal.text_strong),
                                        );
                                    });
                                }
                            });

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(t(lang, "تنفيذ إعادة التسمية", "Apply Rename").as_ref())
                                            .font(bold_font(12.0))
                                            .color(pal.ice_pill_text),
                                    )
                                    .fill(pal.ice_pill_bg)
                                    .corner_radius(CornerRadius::same(8)),
                                )
                                .clicked()
                            {
                                let mut undo_log = Vec::new();
                                let mut ok_count = 0usize;
                                for (i, p) in targets.iter().enumerate() {
                                    let src = std::path::Path::new(p);
                                    let Some(parent) = src.parent() else { continue };
                                    let Some(orig_os) = src.file_name() else { continue };
                                    let orig = orig_os.to_string_lossy().into_owned();
                                    let new_n = compute_new_name(
                                        &orig,
                                        i,
                                        &self.bulk_find,
                                        &self.bulk_replace,
                                        &self.bulk_prefix,
                                        &self.bulk_suffix,
                                        self.bulk_add_numbering,
                                    );
                                    if new_n == orig || new_n.is_empty() {
                                        continue;
                                    }
                                    let dst = parent.join(&new_n);
                                    if !dst.exists() && std::fs::rename(src, &dst).is_ok() {
                                        undo_log.push((dst.to_string_lossy().into_owned(), p.clone()));
                                        ok_count += 1;
                                    }
                                }
                                if !undo_log.is_empty() {
                                    self.last_rename_undo = undo_log;
                                }
                                self.bulk_rename_open = false;
                                self.selected_rows.clear();
                                self.toast(format!("Renamed {} files", ok_count));
                                self.indexer.rebuild(self.config.clone());
                            }
                            if !self.last_rename_undo.is_empty()
                                && ui
                                    .button(t(lang, "تراجع عن آخر عملية", "Undo Last Rename").as_ref())
                                    .clicked()
                            {
                                let pairs = std::mem::take(&mut self.last_rename_undo);
                                let mut undone = 0usize;
                                for (cur, orig) in pairs {
                                    if std::fs::rename(&cur, &orig).is_ok() {
                                        undone += 1;
                                    }
                                }
                                self.toast(format!("Reverted {} filenames", undone));
                                self.indexer.rebuild(self.config.clone());
                            }
                        });
                    });
            });
    }

    /// Feature #10: Save current search filter as a named Smart Collection.
    fn ui_save_collection_modal(
        &mut self,
        ctx: &egui::Context,
        card_rect: Rect,
        pal: &GlacialPalette,
    ) {
        let lang = self.config.lang;
        let modal_w = 340.0;
        let modal_h = 150.0;
        egui::Area::new(Id::new("blinkfind_save_col_modal"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(
                card_rect.center().x - modal_w * 0.5,
                card_rect.center().y - modal_h * 0.5,
            ))
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(if pal.is_light {
                        Color32::from_rgb(248, 250, 253)
                    } else {
                        Color32::from_rgb(22, 52, 66)
                    })
                    .stroke(Stroke::new(1.2_f32, pal.border_soft))
                    .corner_radius(CornerRadius::same(14))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 8],
                        blur: 18,
                        spread: 0,
                        color: Color32::from_black_alpha(110),
                    })
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_min_size(vec2(modal_w - 28.0, modal_h - 28.0));
                        ui.label(
                            RichText::new(t(lang, "حفظ مجموعة بحث ذكية", "Save Smart Collection").as_ref())
                                .font(bold_font(14.0))
                                .color(pal.text_strong),
                        );
                        ui.add_space(6.0);
                        ui.add_sized(
                            vec2(modal_w - 36.0, 24.0),
                            TextEdit::singleline(&mut self.save_col_name),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(&self.query)
                                .font(FontId::monospace(11.0))
                                .color(pal.text_muted),
                        );
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(t(lang, "حفظ", "Save").as_ref())
                                            .font(bold_font(11.5))
                                            .color(pal.ice_pill_text),
                                    )
                                    .fill(pal.ice_pill_bg)
                                    .corner_radius(CornerRadius::same(8)),
                                )
                                .clicked()
                                && !self.save_col_name.trim().is_empty()
                            {
                                self.config.smart_collections.push(SmartCollection {
                                    name: self.save_col_name.trim().to_string(),
                                    query: self.query.trim().to_string(),
                                });
                                let _ = self.config.save();
                                self.save_col_open = false;
                                self.toast("Saved Smart Collection");
                            }
                            if ui.button(t(lang, "إلغاء", "Cancel").as_ref()).clicked() {
                                self.save_col_open = false;
                            }
                        });
                    });
            });
    }
}

impl eframe::App for BlinkFindApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if !self.glass_applied {
            #[cfg(windows)]
            {
                use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                if let Ok(wh) = frame.window_handle() {
                    if let RawWindowHandle::Win32(h) = wh.as_raw() {
                        apply_windows_frameless_clean(h.hwnd.get());
                        trim_working_set();
                        self.glass_applied = true;
                    }
                }
            }
            #[cfg(not(windows))]
            {
                let _ = frame;
                self.glass_applied = true;
            }
        }

        self.is_animating = false;
        let dt = ctx.input(|i| i.stable_dt);

        // Soft ease-out fade & rise for new results + overlay transitions
        let (nf, af1) = smooth_damp(self.anim_results_fade, 1.0, 12.0, dt);
        self.anim_results_fade = nf;
        let target_set = if self.active_overlay != ActiveOverlay::None { 1.0 } else { 0.0 };
        let (ns, af2) = smooth_damp(self.anim_settings_open, target_set, 16.0, dt);
        self.anim_settings_open = ns;
        if af1 || af2 {
            self.is_animating = true;
        }

        self.poll_background(ctx);
        self.handle_shortcuts(ctx);

        let pal = GlacialPalette::for_theme(self.config.theme, self.config.glass_opacity);

        // Smooth critically-damped dynamic window height for Mini Mode (grows per result up to 8).
        if !self.is_full_mode && !self.is_maximized {
            let target_h = self.compute_mini_target_height(&pal);
            let moving = self.anim_win_h_sp.step(target_h, 380.0, 38.0, dt);
            let rounded_h = self.anim_win_h_sp.pos.round();
            if (rounded_h - self.last_sent_win_h).abs() >= 1.0 {
                self.last_sent_win_h = rounded_h;
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(
                    self.mini_width(),
                    rounded_h,
                )));
            }
            if moving {
                self.is_animating = true;
            }
        }

        let margin = if self.is_maximized {
            0.0
        } else {
            SHADOW_MARGIN
        };
        let pad_x = (margin + 20.0) as i8;
        let pad_y = if self.is_full_mode {
            (margin + 12.0) as i8
        } else {
            (margin + 11.0) as i8
        };

        // Compute desktop-aligned Mica UV rect so the blurred wallpaper glides smoothly as the window moves
        let wallpaper_uv = self.wallpaper_tex.as_ref().map(|tex| {
            let uv = ctx.input(|i| {
                let mon = i.viewport().monitor_size.unwrap_or(vec2(1920.0, 1080.0));
                if let Some(or) = i.viewport().outer_rect {
                    let u0 = ((or.min.x + margin) / mon.x.max(1.0)).clamp(0.0, 0.95);
                    let v0 = ((or.min.y + margin) / mon.y.max(1.0)).clamp(0.0, 0.95);
                    let u1 = ((or.max.x - margin) / mon.x.max(1.0)).clamp(u0 + 0.05, 1.0);
                    let v1 = ((or.max.y - margin) / mon.y.max(1.0)).clamp(v0 + 0.05, 1.0);
                    Rect::from_min_max(pos2(u0, v0), pos2(u1, v1))
                } else {
                    Rect::from_min_max(pos2(0.2, 0.2), pos2(0.8, 0.8))
                }
            });
            (tex.id(), uv)
        });

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.inner_margin(Margin::symmetric(pad_x, pad_y)))
            .show(ctx, |ui| {
                let card_rect = ctx.screen_rect().shrink(margin);
                paint_glacial_prism_frame(
                    ui.painter(),
                    card_rect,
                    &pal,
                    self.is_maximized,
                    wallpaper_uv,
                );

                self.ui_header(ui, ctx, &pal);
                // Calm non-intrusive GitHub update notification banner (never shown on Microsoft Store builds)
                if !is_msix_packaged() && !self.updater.dismissed {
                    if let Some(info) = self.updater.available.clone() {
                        let lang = self.config.lang;
                        ui.add_space(4.0);
                        egui::Frame::NONE
                            .fill(pal.glass_card)
                            .stroke(Stroke::new(0.8_f32, pal.ice_accent))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(12, 7))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let msg = match &self.updater.status {
                                        UpdateStatus::Downloading(f) => {
                                            if lang == AppLang::Ar {
                                                shape_rtl(&format!(
                                                    "جاري تحميل التحديث v{}... {:.0}%",
                                                    info.version,
                                                    f * 100.0
                                                ))
                                                .into_owned()
                                            } else {
                                                format!(
                                                    "Downloading BlinkFind v{}... {:.0}%",
                                                    info.version,
                                                    f * 100.0
                                                )
                                            }
                                        }
                                        UpdateStatus::Installing => t(
                                            lang,
                                            "جاري تثبيت التحديث وإعادة التشغيل...",
                                            "Installing update & restarting...",
                                        )
                                        .into_owned(),
                                        UpdateStatus::Error(e) => e.message(lang).into_owned(),
                                        _ => {
                                            if lang == AppLang::Ar {
                                                shape_rtl(&format!(
                                                    "يتوفر تحديث جديد: v{} — اضغط للتحديث المباشر",
                                                    info.version
                                                ))
                                                .into_owned()
                                            } else {
                                                format!(
                                                    "BlinkFind v{} is available",
                                                    info.version
                                                )
                                            }
                                        }
                                    };
                                    ui.label(
                                        RichText::new(msg)
                                            .font(medium_font(11.5))
                                            .color(pal.text_strong),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if !matches!(
                                            self.updater.status,
                                            UpdateStatus::Downloading(_) | UpdateStatus::Installing
                                        ) {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(
                                                            t(lang, "لاحقاً", "Later").as_ref(),
                                                        )
                                                        .size(11.0)
                                                        .color(pal.text_muted),
                                                    )
                                                    .frame(false),
                                                )
                                                .clicked()
                                            {
                                                self.updater.dismissed = true;
                                            }
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(
                                                            t(lang, "تحديث الآن", "Update Now")
                                                                .as_ref(),
                                                        )
                                                        .font(medium_font(11.0))
                                                        .color(pal.ice_pill_text),
                                                    )
                                                    .fill(pal.ice_pill_bg)
                                                    .corner_radius(CornerRadius::same(7))
                                                    .min_size(vec2(80.0, 24.0)),
                                                )
                                                .clicked()
                                            {
                                                self.updater.install_update(info);
                                            }
                                        }
                                    });
                                });
                            });
                    }
                }
                ui.add_space(6.0);

                if self.active_overlay != ActiveOverlay::None {
                    let footer_h = 26.0;
                    let body_h = (ui.available_height() - footer_h).max(160.0);
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), body_h),
                        Layout::top_down(Align::Min),
                        |ui| match self.active_overlay {
                            ActiveOverlay::Settings => self.ui_integrated_settings(ui, ctx, &pal),
                            ActiveOverlay::Cleaner => self.ui_storage_cleaner(ui, ctx, &pal),
                            ActiveOverlay::Clipboard => self.ui_clipboard_history(ui, ctx, &pal),
                            ActiveOverlay::None => {}
                        },
                    );
                    self.ui_footer(ui, ctx, &pal);
                    return;
                }

                self.ui_search_bar(ui, &pal);

                let blank_mini = !self.is_full_mode && self.is_blank_query();
                let has_shortcuts = !self.config.pinned_paths.is_empty()
                    || !self.config.recent_queries.is_empty();

                if blank_mini && !has_shortcuts {
                    // Compact Spotlight-style Mini Mode: sit snugly on the search bar!
                    let rem = (ui.available_height() - 28.0).max(0.0);
                    if rem > 0.5 {
                        ui.add_space(rem);
                    }
                    self.ui_footer(ui, ctx, &pal);
                    if self.quick_look_open {
                        self.ui_quick_look_overlay(ctx, card_rect, &pal);
                    }
                    if self.bulk_rename_open {
                        self.ui_bulk_rename_modal(ctx, card_rect, &pal);
                    }
                    if self.save_col_open {
                        self.ui_save_collection_modal(ctx, card_rect, &pal);
                    }
                    return;
                }

                ui.add_space(8.0);
                if self.is_full_mode || !self.hits.is_empty() {
                    self.ui_sort_and_scope_strip(ui, ctx, &pal);
                }

                let footer_h = 28.0;
                let body_h = (ui.available_height() - footer_h).max(32.0);

                let rtl_body = self.config.lang == AppLang::Ar;
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), body_h),
                    if rtl_body { Layout::right_to_left(Align::Min) } else { Layout::left_to_right(Align::Min) },
                    |ui| {
                        if self.is_full_mode {
                            self.ui_full_sidebar(ui, ctx, &pal);
                            ui.add_space(10.0);
                        }

                        let preview_w = if self.is_full_mode && self.config.show_preview_in_full {
                            306.0
                        } else {
                            0.0
                        };
                        let center_w = (ui.available_width() - preview_w).max(240.0);

                        ui.allocate_ui_with_layout(
                            vec2(center_w, body_h),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_min_width(center_w);
                                ui.set_max_width(center_w);
                                if self.hits.is_empty() {
                                    self.ui_empty_with_pins_and_recent(ui, center_w, body_h, &pal);
                                } else {
                                    match self.view_mode {
                                        ViewMode::List => self.ui_results_list(ui, ctx, &pal),
                                        ViewMode::MediaGrid => {
                                            self.ui_results_media_grid(ui, ctx, &pal)
                                        }
                                    }
                                }
                            },
                        );

                        if self.is_full_mode && self.config.show_preview_in_full {
                            ui.add_space(10.0);
                            self.ui_preview_inspector(ui, ctx, &pal);
                        }
                    },
                );

                self.ui_footer(ui, ctx, &pal);

                if self.quick_look_open {
                    self.ui_quick_look_overlay(ctx, card_rect, &pal);
                }
                if self.bulk_rename_open {
                    self.ui_bulk_rename_modal(ctx, card_rect, &pal);
                }
                if self.save_col_open {
                    self.ui_save_collection_modal(ctx, card_rect, &pal);
                }
            });

        // True ~0% idle CPU repaint scheduling: full FPS while animating, calm poll while scanning/indexing,
        // and NO busy redraw loop while idle!
        if self.is_animating {
            ctx.request_repaint();
        } else if self.indexing || self.dup_result.as_ref().is_some_and(|r| !r.done) {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(3000));
        }
    }
}

fn settings_section_card(
    ui: &mut Ui,
    title: &str,
    rtl: bool,
    pal: &GlacialPalette,
    content: impl FnOnce(&mut Ui),
) {
    // Quiet muted section label OUTSIDE the card (unslop hierarchy: size + color, not shouting blue bold)
    ui.with_layout(
        if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) },
        |ui| {
            ui.add_space(4.0);
            ui.label(RichText::new(title).font(medium_font(12.0)).color(pal.text_muted));
        },
    );
    ui.add_space(6.0);
    let card_w = ui.available_width();
    egui::Frame::NONE
        .fill(pal.glass_card)
        .stroke(Stroke::new(0.8_f32, pal.divider))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            let body_w = (card_w - 34.0).max(220.0);
            ui.set_min_width(body_w);
            ui.set_max_width(body_w);
            content(ui);
        });
}

fn settings_divider(ui: &mut Ui, pal: &GlacialPalette) {
    ui.add_space(8.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [pos2(r.min.x, r.center().y), pos2(r.max.x, r.center().y)],
        Stroke::new(0.7_f32, pal.divider),
    );
    ui.add_space(8.0);
}

fn settings_action_btn(ui: &mut Ui, label: &str, primary: bool, pal: &GlacialPalette) -> egui::Response {
    ui.add(
        egui::Button::new(
            RichText::new(label)
                .font(medium_font(11.5))
                .color(if primary { pal.ice_pill_text } else { pal.text_primary }),
        )
        .fill(if primary { pal.ice_pill_bg } else { pal.glass_chip })
        .stroke(Stroke::new(0.7_f32, if primary { pal.ice_pill_bg } else { pal.border_soft }))
        .corner_radius(CornerRadius::same(7))
        .min_size(vec2(72.0, 26.0)),
    )
}

fn settings_row_with_control(
    ui: &mut Ui,
    rtl: bool,
    title: &str,
    subtitle: &str,
    pal: &GlacialPalette,
    control_w: f32,
    control: impl FnOnce(&mut Ui) -> bool,
) -> bool {
    let mut changed = false;
    let total_w = ui.available_width().max(240.0);
    let text_max_w = (total_w - control_w - 20.0).max(120.0);

    // Pre-layout text height so multi-line descriptions never clip
    let title_h = if title.is_empty() { 0.0 } else { 18.0 };
    let sub_h = if subtitle.is_empty() {
        0.0
    } else {
        let g = ui.painter().layout(
            subtitle.to_owned(),
            FontId::proportional(11.5),
            pal.text_muted,
            text_max_w,
        );
        g.size().y + 2.0
    };
    let row_h = (title_h + sub_h + 4.0).max(32.0);
    let (row_r, _) = ui.allocate_exact_size(vec2(total_w, row_h), Sense::hover());

    let (text_rect, ctrl_rect) = if rtl {
        (
            Rect::from_min_max(pos2(row_r.min.x + control_w + 20.0, row_r.min.y), row_r.max),
            Rect::from_min_max(row_r.min, pos2(row_r.min.x + control_w, row_r.max.y)),
        )
    } else {
        (
            Rect::from_min_max(row_r.min, pos2(row_r.max.x - control_w - 20.0, row_r.max.y)),
            Rect::from_min_max(pos2(row_r.max.x - control_w, row_r.min.y), row_r.max),
        )
    };

    // Draw title + subtitle pinned EXACTLY to the outer edge (max.x in RTL, min.x in LTR)
    let mut cur_y = text_rect.center().y - (title_h + sub_h) * 0.5;
    if !title.is_empty() {
        let anchor = if rtl { pos2(text_rect.max.x, cur_y + 9.0) } else { pos2(text_rect.min.x, cur_y + 9.0) };
        let align = if rtl { egui::Align2::RIGHT_CENTER } else { egui::Align2::LEFT_CENTER };
        ui.painter().text(anchor, align, title, medium_font(13.0), pal.text_primary);
        cur_y += title_h;
    }
    if !subtitle.is_empty() {
        let g = ui.painter().layout(
            subtitle.to_owned(),
            FontId::proportional(11.5),
            pal.text_muted,
            text_max_w,
        );
        let draw_pos = if rtl {
            pos2(text_rect.max.x - g.size().x, cur_y + 1.0)
        } else {
            pos2(text_rect.min.x, cur_y + 1.0)
        };
        ui.painter().galley(draw_pos, g, pal.text_muted);
    }

    // Draw control pinned EXACTLY to the opposite outer edge (min.x in RTL, max.x in LTR)
    let mut c_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(ctrl_rect)
            .layout(if rtl {
                Layout::left_to_right(Align::Center)
            } else {
                Layout::right_to_left(Align::Center)
            }),
    );
    changed |= control(&mut c_ui);
    changed
}

fn toggle_row_dir(
    ui: &mut Ui,
    rtl: bool,
    title: &str,
    subtitle: &str,
    value: &mut bool,
    pal: &GlacialPalette,
) -> bool {
    settings_row_with_control(ui, rtl, title, subtitle, pal, 48.0, |ui| {
        soft_toggle_switch_dir(ui, value, pal, rtl).changed()
    })
}

fn settings_segmented_row(
    ui: &mut Ui,
    id_salt: &str,
    title: &str,
    subtitle: &str,
    options: &[(&str, bool)],
    active_idx: usize,
    rtl: bool,
    pal: &GlacialPalette,
) -> Option<usize> {
    let mut picked = None;
    let opt_w = 78.0_f32;
    let track_w = opt_w * (options.len() as f32) + 6.0;
    settings_row_with_control(ui, rtl, title, subtitle, pal, track_w + 4.0, |ui| {
        let (track_rect, _) = ui.allocate_exact_size(vec2(track_w, 30.0), Sense::hover());
        ui.painter().rect_filled(track_rect, CornerRadius::same(8), pal.glass_chip);
        let target_visual = if rtl { options.len() - 1 - active_idx } else { active_idx };
        let anim_pos = ui.ctx().animate_value_with_time(ui.id().with(id_salt), target_visual as f32, 0.16);
        let pill_rect = Rect::from_min_size(
            pos2(track_rect.min.x + 3.0 + anim_pos * opt_w, track_rect.min.y + 3.0),
            vec2(opt_w, 24.0),
        );
        ui.painter().rect(
            pill_rect,
            CornerRadius::same(6),
            pal.glass_row_selected,
            Stroke::new(0.8_f32, pal.border_soft),
            StrokeKind::Inside,
        );
        for (idx, (lbl, is_ar_lbl)) in options.iter().enumerate() {
            let v_idx = if rtl { options.len() - 1 - idx } else { idx };
            let r = Rect::from_min_size(
                pos2(track_rect.min.x + 3.0 + (v_idx as f32) * opt_w, track_rect.min.y + 3.0),
                vec2(opt_w, 24.0),
            );
            let resp = ui.interact(r, ui.id().with((id_salt, idx)), Sense::click());
            let active = idx == active_idx;
            let txt = if *is_ar_lbl { shape_rtl(lbl).into_owned() } else { (*lbl).to_string() };
            ui.painter().text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                txt,
                if active { medium_font(12.0) } else { FontId::proportional(12.0) },
                if active { pal.text_strong } else { pal.text_secondary },
            );
            if resp.clicked() {
                picked = Some(idx);
            }
        }
        false
    });
    picked
}

fn paint_aspect_fit_image(painter: &egui::Painter, bounds: Rect, tex: &egui::TextureHandle) {
    let sz = tex.size_vec2();
    if sz.x <= 0.0 || sz.y <= 0.0 {
        return;
    }
    let scale = (bounds.width() / sz.x).min(bounds.height() / sz.y);
    let draw_sz = sz * scale;
    let draw_rect = Rect::from_center_size(bounds.center(), draw_sz);
    painter.add(egui::Shape::image(
        tex.id(),
        draw_rect,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    ));
}

fn meta_row_dir(ui: &mut Ui, label: &str, value: &str, pal: &GlacialPalette, rtl: bool) {
    let lbl_text = if rtl {
        format!(":{}", label)
    } else {
        format!("{}:", label)
    };
    ui.with_layout(
        if rtl {
            Layout::right_to_left(Align::Min).with_main_wrap(true)
        } else {
            Layout::left_to_right(Align::Min).with_main_wrap(true)
        },
        |ui| {
            ui.label(RichText::new(lbl_text).size(11.0).color(pal.text_muted));
            ui.label(RichText::new(value).size(11.0).color(pal.text_secondary));
        },
    );
}

/// Middle-truncates a long file path so BOTH the drive/prefix AND the exact filename stay visible
/// (Unicode char-safe — never panics on Arabic paths!).
fn middle_truncate_path(path: &str, max_chars: usize) -> String {
    let chars: Vec<char> = path.chars().collect();
    if chars.len() <= max_chars || max_chars < 16 {
        return path.to_string();
    }
    let tail_keep = (max_chars * 55 / 100).max(12);
    let head_keep = max_chars.saturating_sub(tail_keep + 1).max(4);
    if head_keep + tail_keep + 1 >= chars.len() {
        return path.to_string();
    }
    let head: String = chars[..head_keep].iter().collect();
    let tail: String = chars[chars.len() - tail_keep..].iter().collect();
    format!("{}…{}", head, tail)
}

fn compact_home_path(dir: &str) -> String {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let n = profile.len();
        if !profile.is_empty() && dir.len() >= n && dir.is_char_boundary(n) {
            let prefix = &dir[..n];
            if prefix.eq_ignore_ascii_case(&profile) {
                let rest = dir[n..].replace('\\', "/");
                return if rest.is_empty() {
                    "~".into()
                } else {
                    format!("~{}", rest)
                };
            }
        }
    }
    dir.to_string()
}

fn compact_count(n: usize) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

fn create_system_tray() -> Option<TrayBundle> {
    let menu = Menu::new();
    let item_mini = MenuItem::new("Show Mini (Alt+Space)", true, None);
    let item_full = MenuItem::new("Open Full Mode", true, None);
    let item_rebuild = MenuItem::new("Rebuild Index", true, None);
    let item_quit = MenuItem::new("Quit BlinkFind", true, None);

    let _ = menu.append(&item_mini);
    let _ = menu.append(&item_full);
    let _ = menu.append(&item_rebuild);
    let _ = menu.append(&item_quit);

    let icon = if let Ok(img) = image::load_from_memory(APP_ICON_PNG_BYTES) {
        let resized = img
            .resize_exact(32, 32, image::imageops::FilterType::Lanczos3)
            .to_rgba8();
        Icon::from_rgba(resized.into_raw(), 32, 32).ok()?
    } else {
        return None;
    };
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("BlinkFind (Alt+Space)")
        .with_icon(icon)
        .build()
        .ok()?;

    Some(TrayBundle {
        _tray: tray,
        id_show_mini: item_mini.id().0.clone(),
        id_show_full: item_full.id().0.clone(),
        id_rebuild: item_rebuild.id().0.clone(),
        id_quit: item_quit.id().0.clone(),
    })
}
