pub mod cache;
pub mod mft;
pub mod mmap;
pub mod usn;
pub mod walker;

use crate::config::AppConfig;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum FileKind {
    Folder = 0,
    Image = 1,
    Video = 2,
    Audio = 3,
    Document = 4,
    Code = 5,
    Archive = 6,
    Executable = 7,
    Other = 8,
}

impl FileKind {
    pub const COUNT: usize = 9;

    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Folder,
            1 => Self::Image,
            2 => Self::Video,
            3 => Self::Audio,
            4 => Self::Document,
            5 => Self::Code,
            6 => Self::Archive,
            7 => Self::Executable,
            _ => Self::Other,
        }
    }

    pub fn from_ext(ext: &str, is_dir: bool) -> Self {
        if is_dir {
            return Self::Folder;
        }
        if ext.is_empty() || ext.len() > 8 {
            return Self::Other;
        }
        let mut buf = [0u8; 8];
        for (i, b) in ext.bytes().enumerate() {
            buf[i] = b.to_ascii_lowercase();
        }
        let ext_lower = std::str::from_utf8(&buf[..ext.len()]).unwrap_or("");
        match ext_lower {
            "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico" | "svg" | "heic" | "heif"
            | "avif" | "tif" | "tiff" | "psd" | "ai" | "raw" | "cr2" | "nef" | "dng" | "jfif" => {
                Self::Image
            }
            "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "flv" | "m4v" | "m2ts" | "mts"
            | "mpeg" | "mpg" | "3gp" => Self::Video,
            "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "opus" | "wma" | "mid" | "midi" => {
                Self::Audio
            }
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "rtf"
            | "csv" | "epub" | "odt" | "ods" | "odp" | "log" => Self::Document,
            "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "cpp" | "cc" | "h" | "hpp" | "cs"
            | "java" | "go" | "rb" | "php" | "html" | "htm" | "css" | "scss" | "sass" | "json"
            | "toml" | "yaml" | "yml" | "xml" | "sql" | "sh" | "ps1" | "bat" | "cmd" | "lua"
            | "zig" | "swift" | "kt" | "dart" | "vue" | "svelte" | "ini" | "cfg" | "env" => {
                Self::Code
            }
            "zip" | "7z" | "rar" | "tar" | "gz" | "tgz" | "zst" | "xz" | "bz2" | "iso" | "cab" => {
                Self::Archive
            }
            "exe" | "msi" | "lnk" | "appx" | "msix" | "dll" | "com" => Self::Executable,
            _ => Self::Other,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Folder => "Folders",
            Self::Image => "Images",
            Self::Video => "Videos",
            Self::Audio => "Audio",
            Self::Document => "Docs",
            Self::Code => "Code",
            Self::Archive => "Archives",
            Self::Executable => "Apps",
            Self::Other => "Other",
        }
    }

    pub fn supports_visual_thumbnail(&self) -> bool {
        matches!(
            self,
            Self::Image | Self::Video | Self::Document | Self::Executable
        )
    }
}

/// Ultra-compact 32-byte Copy file record backed by contiguous flat string arenas (`name_arena` & `dir_arena`).
/// `#[repr(C)]` keeps field layout deterministic for zero-copy Win32 memory-mapped `index_v4.bin`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct FileEntry {
    pub name_off: u32,
    pub name_len: u16,
    pub ext_len: u8,
    pub flags: u8, // bit 0 = is_dir, bits 1..=4 = FileKind
    pub dir_idx: u32,
    pub size: u64,
    pub modified: i64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct DirSpan {
    pub off: u32,
    pub len: u32,
}

impl FileEntry {
    #[inline]
    pub fn is_dir(&self) -> bool {
        (self.flags & 1) != 0
    }

    #[inline]
    pub fn kind(&self) -> FileKind {
        FileKind::from_u8(self.flags >> 1)
    }

    #[inline]
    pub fn pack_flags(is_dir: bool, kind: FileKind) -> u8 {
        ((kind as u8) << 1) | (is_dir as u8)
    }
}

#[derive(Debug, Clone, Default)]
pub struct OwnedStoreData {
    pub entries: Vec<FileEntry>,
    pub name_arena: String,
    pub dir_arena: String,
    pub dir_spans: Vec<DirSpan>,
}

#[derive(Debug, Clone)]
pub enum StoreBacking {
    Owned(OwnedStoreData),
    Mmap(Arc<mmap::MmapStore>),
}

impl Default for StoreBacking {
    fn default() -> Self {
        Self::Owned(OwnedStoreData::default())
    }
}

#[derive(Debug, Clone, Default)]
pub struct IndexStore {
    pub backing: StoreBacking,
}

impl IndexStore {
    pub fn with_capacity(entries_cap: usize, dirs_cap: usize) -> Self {
        Self {
            backing: StoreBacking::Owned(OwnedStoreData {
                entries: Vec::with_capacity(entries_cap),
                name_arena: String::with_capacity(entries_cap * 22),
                dir_arena: String::with_capacity(dirs_cap * 48),
                dir_spans: Vec::with_capacity(dirs_cap),
            }),
        }
    }

    pub fn from_mmap(m: Arc<mmap::MmapStore>) -> Self {
        Self {
            backing: StoreBacking::Mmap(m),
        }
    }

    #[allow(dead_code)]
    pub fn from_owned(d: OwnedStoreData) -> Self {
        Self {
            backing: StoreBacking::Owned(d),
        }
    }

    #[allow(dead_code)]
    #[inline]
    pub fn is_mmap(&self) -> bool {
        matches!(self.backing, StoreBacking::Mmap(_))
    }

    pub fn mark_mmap_delete_on_drop(&self) {
        if let StoreBacking::Mmap(m) = &self.backing {
            m.mark_delete_on_drop();
        }
    }

    #[inline]
    pub fn entries(&self) -> &[FileEntry] {
        match &self.backing {
            StoreBacking::Owned(d) => &d.entries,
            StoreBacking::Mmap(m) => m.entries(),
        }
    }

    #[inline]
    pub fn dir_spans(&self) -> &[DirSpan] {
        match &self.backing {
            StoreBacking::Owned(d) => &d.dir_spans,
            StoreBacking::Mmap(m) => m.dir_spans(),
        }
    }

    #[inline]
    pub fn name_arena(&self) -> &str {
        match &self.backing {
            StoreBacking::Owned(d) => &d.name_arena,
            StoreBacking::Mmap(m) => m.name_arena(),
        }
    }

    #[inline]
    pub fn dir_arena(&self) -> &str {
        match &self.backing {
            StoreBacking::Owned(d) => &d.dir_arena,
            StoreBacking::Mmap(m) => m.dir_arena(),
        }
    }

    pub fn to_owned_data(&self) -> OwnedStoreData {
        match &self.backing {
            StoreBacking::Owned(d) => d.clone(),
            StoreBacking::Mmap(m) => OwnedStoreData {
                entries: m.entries().to_vec(),
                name_arena: m.name_arena().to_string(),
                dir_arena: m.dir_arena().to_string(),
                dir_spans: m.dir_spans().to_vec(),
            },
        }
    }

    pub fn owned_mut(&mut self) -> &mut OwnedStoreData {
        if matches!(self.backing, StoreBacking::Mmap(_)) {
            let owned = self.to_owned_data();
            self.backing = StoreBacking::Owned(owned);
        }
        match &mut self.backing {
            StoreBacking::Owned(d) => d,
            StoreBacking::Mmap(_) => unreachable!(),
        }
    }

    pub fn shrink_to_fit(&mut self) {
        if let StoreBacking::Owned(d) = &mut self.backing {
            d.entries.shrink_to_fit();
            d.name_arena.shrink_to_fit();
            d.dir_arena.shrink_to_fit();
            d.dir_spans.shrink_to_fit();
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.entries().len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries().is_empty()
    }

    #[inline]
    pub fn name_of(&self, e: &FileEntry) -> &str {
        let start = e.name_off as usize;
        let end = start + e.name_len as usize;
        self.name_arena().get(start..end).unwrap_or("")
    }

    #[inline]
    pub fn ext_of(&self, e: &FileEntry) -> &str {
        if e.ext_len == 0 {
            return "";
        }
        let name = self.name_of(e);
        let el = e.ext_len as usize;
        if el < name.len() {
            name.get(name.len() - el..).unwrap_or("")
        } else {
            ""
        }
    }

    #[inline]
    pub fn dir_at(&self, dir_idx: usize) -> &str {
        if let Some(sp) = self.dir_spans().get(dir_idx) {
            let start = sp.off as usize;
            let end = start + sp.len as usize;
            self.dir_arena().get(start..end).unwrap_or("")
        } else {
            ""
        }
    }

    #[inline]
    pub fn dir_of(&self, e: &FileEntry) -> &str {
        self.dir_at(e.dir_idx as usize)
    }

    pub fn full_path(&self, e: &FileEntry) -> String {
        let dir = self.dir_of(e);
        let name = self.name_of(e);
        if dir.is_empty() {
            name.to_string()
        } else if dir.ends_with('\\') || dir.ends_with('/') {
            let mut s = String::with_capacity(dir.len() + name.len());
            s.push_str(dir);
            s.push_str(name);
            s
        } else {
            let mut s = String::with_capacity(dir.len() + 1 + name.len());
            s.push_str(dir);
            s.push('\\');
            s.push_str(name);
            s
        }
    }

    pub fn intern_dir(&mut self, dir: &str, lookup: &mut HashMap<String, u32>) -> u32 {
        if let Some(&id) = lookup.get(dir) {
            return id;
        }
        let d = self.owned_mut();
        let id = d.dir_spans.len() as u32;
        let off = d.dir_arena.len() as u32;
        let clipped = if dir.len() > u16::MAX as usize {
            &dir[..dir.floor_char_boundary(u16::MAX as usize)]
        } else {
            dir
        };
        d.dir_arena.push_str(clipped);
        d.dir_spans.push(DirSpan {
            off,
            len: clipped.len() as u32,
        });
        lookup.insert(clipped.to_string(), id);
        id
    }

    pub fn push_raw(
        &mut self,
        name: &str,
        dir_idx: u32,
        size: u64,
        modified: i64,
        is_dir: bool,
    ) {
        let d = self.owned_mut();
        if name.is_empty() || d.name_arena.len() + name.len() > (u32::MAX as usize - 1024) {
            return;
        }
        let clipped = if name.len() > u16::MAX as usize {
            &name[..name.floor_char_boundary(u16::MAX as usize)]
        } else {
            name
        };
        let name_off = d.name_arena.len() as u32;
        let name_len = clipped.len() as u16;
        d.name_arena.push_str(clipped);

        let ext_slice = if is_dir {
            ""
        } else {
            match clipped.rfind('.') {
                Some(dot) if dot > 0 && dot + 1 < clipped.len() => &clipped[dot + 1..],
                _ => "",
            }
        };
        let ext_len = if ext_slice.len() <= u8::MAX as usize {
            ext_slice.len() as u8
        } else {
            0
        };
        let kind = FileKind::from_ext(ext_slice, is_dir);
        d.entries.push(FileEntry {
            name_off,
            name_len,
            ext_len,
            flags: FileEntry::pack_flags(is_dir, kind),
            dir_idx,
            size,
            modified,
        });
    }

    pub fn push_path_meta(
        &mut self,
        path: &Path,
        size: u64,
        modified: i64,
        is_dir: bool,
        dir_lookup: &mut HashMap<String, u32>,
    ) {
        let Some(name_os) = path.file_name() else {
            return;
        };
        let name = name_os.to_string_lossy();
        if name.is_empty() {
            return;
        }
        let dir_str = path
            .parent()
            .map(|p| p.to_string_lossy())
            .unwrap_or_default();
        let dir_idx = self.intern_dir(&dir_str, dir_lookup);
        self.push_raw(&name, dir_idx, size, modified, is_dir);
    }

    pub fn build_dir_lookup(&self) -> HashMap<String, u32> {
        let len = self.dir_spans().len();
        let mut map = HashMap::with_capacity(len);
        for i in 0..len {
            map.insert(self.dir_at(i).to_string(), i as u32);
        }
        map
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexMode {
    Cached,
    NtfsMft,
    StandardParallel,
    Hybrid,
}

impl IndexMode {
    pub fn badge(&self) -> &'static str {
        match self {
            Self::Cached => "Cached",
            Self::NtfsMft => "NTFS MFT",
            Self::StandardParallel => "Fast Scan",
            Self::Hybrid => "MFT + Fast",
        }
    }
}

#[derive(Debug, Clone)]
pub struct IndexUpdate {
    pub store: Arc<IndexStore>,
    pub mode: IndexMode,
    pub drives: Vec<String>,
    pub indexing: bool,
    pub status_text: String,
    pub kind_counts: [usize; FileKind::COUNT],
}

pub fn compute_kind_counts(entries: &[FileEntry]) -> [usize; FileKind::COUNT] {
    let mut counts = [0usize; FileKind::COUNT];
    for e in entries {
        counts[e.kind() as usize] += 1;
    }
    counts
}

pub fn detect_fixed_drives() -> Vec<String> {
    #[cfg(windows)]
    {
        use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDriveStringsW};
        const DRIVE_FIXED: u32 = 3;
        const DRIVE_REMOVABLE: u32 = 2;

        let mut buf = vec![0u16; 512];
        let len = unsafe { GetLogicalDriveStringsW(Some(&mut buf)) } as usize;
        if len == 0 {
            return vec!["C:\\".into()];
        }
        let mut drives = Vec::new();
        for slice in buf[..len.min(buf.len())].split(|&c| c == 0) {
            if slice.is_empty() {
                continue;
            }
            let mut z = slice.to_vec();
            z.push(0);
            let dtype = unsafe { GetDriveTypeW(windows::core::PCWSTR(z.as_ptr())) };
            if dtype == DRIVE_FIXED || dtype == DRIVE_REMOVABLE {
                let s = String::from_utf16_lossy(slice);
                if Path::new(&s).exists() {
                    drives.push(s);
                }
            }
        }
        if drives.is_empty() {
            drives.push("C:\\".into());
        }
        drives
    }
    #[cfg(not(windows))]
    {
        vec!["/".into()]
    }
}

/// Minimum interval between disk compactions when user-facing folders change.
pub const USER_FLUSH_INTERVAL: Duration = Duration::from_secs(45);
/// Minimum interval between disk compactions when only noisy OS/AppData/build folders change.
pub const NOISY_FLUSH_INTERVAL: Duration = Duration::from_secs(600);
/// Initial retry backoff after a snapshot write failure (e.g. low disk space or previous snapshot still mapped).
pub const INITIAL_FLUSH_BACKOFF: Duration = Duration::from_secs(120);
/// Maximum retry backoff between failed snapshot writes.
pub const MAX_FLUSH_BACKOFF: Duration = Duration::from_secs(600);
/// Safety bound on in-memory coalesced delta entries.
pub const MAX_PENDING_DELTAS: usize = 10_000;

pub fn is_path_under_dir(path_lower: &str, dir_lower: &str) -> bool {
    let dir = dir_lower.trim_end_matches(['\\', '/']);
    if dir.is_empty() {
        return false;
    }
    if path_lower == dir {
        return true;
    }
    path_lower
        .strip_prefix(dir)
        .is_some_and(|rest| rest.starts_with('\\') || rest.starts_with('/'))
}

pub fn is_ignored_internal_or_system_path(
    path_lower: &str,
    own_cache_lower: &str,
    own_config_lower: &str,
) -> bool {
    is_path_under_dir(path_lower, own_cache_lower)
        || is_path_under_dir(path_lower, own_config_lower)
        || path_lower.contains("\\$recycle.bin\\")
        || path_lower.ends_with("\\$recycle.bin")
        || path_lower.contains("\\system volume information\\")
        || path_lower.ends_with("\\system volume information")
        || path_lower.ends_with("\\pagefile.sys")
        || path_lower.ends_with("\\hiberfil.sys")
        || path_lower.ends_with("\\swapfile.sys")
}

pub fn is_noisy_background_path(path_lower: &str) -> bool {
    let p = path_lower;
    p.contains("\\appdata\\")
        || p.ends_with("\\appdata")
        || p.contains("\\windows\\")
        || p.ends_with("\\windows")
        || p.contains("\\programdata\\")
        || p.ends_with("\\programdata")
        || p.contains("\\temp\\")
        || p.ends_with("\\temp")
        || p.contains("\\tmp\\")
        || p.ends_with("\\tmp")
        || p.contains("\\.git\\")
        || p.contains("\\node_modules\\")
        || p.contains("\\target\\")
        || p.contains("\\__pycache__\\")
        || p.contains("\\cache\\")
}

#[derive(Default)]
pub struct DeltaBatch {
    creates: HashMap<(String, String), (String, String, u64, i64, bool)>,
    removes: HashMap<(String, String), (String, String)>,
    has_user_priority: bool,
}

impl DeltaBatch {
    pub fn record_create(&mut self, dir: String, name: String, size: u64, modified: i64, is_dir: bool) {
        if name.is_empty() {
            return;
        }
        let dir_lower = dir.to_ascii_lowercase();
        let key = (dir_lower.clone(), name.to_ascii_lowercase());
        self.removes.remove(&key);
        if !is_noisy_background_path(&dir_lower) {
            self.has_user_priority = true;
        }
        if self.creates.len() < MAX_PENDING_DELTAS || self.creates.contains_key(&key) {
            self.creates.insert(key, (dir, name, size, modified, is_dir));
        }
    }

    pub fn record_remove(&mut self, dir: String, name: String) {
        if name.is_empty() {
            return;
        }
        let dir_lower = dir.to_ascii_lowercase();
        let key = (dir_lower.clone(), name.to_ascii_lowercase());
        self.creates.remove(&key);
        if !is_noisy_background_path(&dir_lower) {
            self.has_user_priority = true;
        }
        if self.removes.len() < MAX_PENDING_DELTAS || self.removes.contains_key(&key) {
            self.removes.insert(key, (dir, name));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.creates.is_empty() && self.removes.is_empty()
    }

    pub fn ready_to_flush(&self, elapsed: Duration, backoff: Duration) -> bool {
        if self.is_empty() {
            return false;
        }
        let base_interval = if self.has_user_priority {
            USER_FLUSH_INTERVAL
        } else {
            NOISY_FLUSH_INTERVAL
        };
        elapsed >= base_interval.max(backoff)
    }

    pub fn snapshot_vecs(&self) -> (Vec<(String, String, u64, i64, bool)>, Vec<(String, String)>) {
        (
            self.creates.values().cloned().collect(),
            self.removes.values().cloned().collect(),
        )
    }

    pub fn clear(&mut self) {
        self.creates.clear();
        self.removes.clear();
        self.has_user_priority = false;
    }
}

fn next_backoff(current: Duration) -> Duration {
    if current.is_zero() {
        INITIAL_FLUSH_BACKOFF
    } else {
        current.saturating_mul(2).min(MAX_FLUSH_BACKOFF)
    }
}

pub fn flush_delta_to_mmap(
    current_store: &mut Arc<IndexStore>,
    batch: &mut DeltaBatch,
    mode: IndexMode,
    drives: &[String],
    status_text: String,
    tx: &IndexUpdateSender,
    flush_backoff: &mut Duration,
) {
    let (creates, removes) = batch.snapshot_vecs();
    if let StoreBacking::Mmap(ref base_mm) = current_store.backing {
        match mmap::apply_delta_streaming(base_mm, &creates, &removes) {
            Ok(Some(new_path)) => {
                if let Some(next_mm) = mmap::MmapStore::load(&new_path) {
                    base_mm.mark_delete_on_drop();
                    let next_store = IndexStore::from_mmap(Arc::new(next_mm));
                    let counts = compute_kind_counts(next_store.entries());
                    *current_store = Arc::new(next_store);
                    let _ = tx.send(IndexUpdate {
                        store: current_store.clone(),
                        mode,
                        drives: drives.to_vec(),
                        indexing: false,
                        status_text,
                        kind_counts: counts,
                    });
                    mmap::prune_stale_cache_files(Some(&new_path));
                    batch.clear();
                    *flush_backoff = Duration::ZERO;
                } else {
                    let _ = std::fs::remove_file(&new_path);
                    *flush_backoff = next_backoff(*flush_backoff);
                }
            }
            Ok(None) => {
                // No-op delta (e.g. transient temp files created & deleted before flush)
                batch.clear();
                *flush_backoff = Duration::ZERO;
            }
            Err(_) => {
                *flush_backoff = next_backoff(*flush_backoff);
            }
        }
    } else {
        batch.clear();
    }
}

/// Latest-only mailbox sender so unconsumed updates drop superseded `Arc<MmapStore>` immediately.
#[derive(Clone, Default)]
pub struct IndexUpdateSender {
    slot: Arc<Mutex<Option<IndexUpdate>>>,
}

impl IndexUpdateSender {
    pub fn send(&self, upd: IndexUpdate) -> Result<(), ()> {
        if let Ok(mut guard) = self.slot.lock() {
            *guard = Some(upd);
            Ok(())
        } else {
            Err(())
        }
    }
}

/// Latest-only mailbox receiver polled by the UI thread.
pub struct IndexUpdateReceiver {
    slot: Arc<Mutex<Option<IndexUpdate>>>,
}

impl IndexUpdateReceiver {
    pub fn try_recv(&self) -> Result<IndexUpdate, ()> {
        if let Ok(mut guard) = self.slot.lock() {
            guard.take().ok_or(())
        } else {
            Err(())
        }
    }
}

pub struct IndexController {
    cancel_flag: Arc<AtomicBool>,
    pub live_count: Arc<AtomicUsize>,
    pub rx: IndexUpdateReceiver,
    tx: IndexUpdateSender,
}

impl IndexController {
    pub fn new() -> Self {
        let slot = Arc::new(Mutex::new(None));
        Self {
            cancel_flag: Arc::new(AtomicBool::new(false)),
            live_count: Arc::new(AtomicUsize::new(0)),
            rx: IndexUpdateReceiver { slot: slot.clone() },
            tx: IndexUpdateSender { slot },
        }
    }

    pub fn start_initial_load(&mut self, config: AppConfig) {
        self.restart(config, true);
    }

    pub fn rebuild(&mut self, config: AppConfig) {
        self.restart(config, false);
    }

    fn restart(&mut self, config: AppConfig, use_cache_first: bool) {
        self.cancel_flag.store(true, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel_flag = cancel.clone();
        let live_count = self.live_count.clone();
        let tx = self.tx.clone();

        thread::Builder::new()
            .name("blinkfind-indexer".into())
            .spawn(move || {
                let drives = detect_fixed_drives();

                // 1. Instant compact disk cache load + fast startup sync of all user folders!
                let mut cached_seed: Option<IndexStore> = None;
                let mut missing_roots: Vec<String> = Vec::new();
                if use_cache_first {
                    if let Some(mut cached) = cache::load_cache() {
                        if !cached.is_empty() {
                            cached.shrink_to_fit();
                            let expected_roots = if config.indexed_roots.is_empty() {
                                drives.clone()
                            } else {
                                config.indexed_roots.clone()
                            };

                            // Detect any drive/root that has ZERO directories in the loaded cache
                            for root in &expected_roots {
                                let rt = root.trim();
                                let covered = if rt.len() <= 3 && rt.as_bytes().get(1) == Some(&b':') {
                                    let want = rt.as_bytes()[0].to_ascii_uppercase();
                                    (0..cached.dir_spans().len()).any(|di| {
                                        let b = cached.dir_at(di).as_bytes();
                                        b.len() >= 2 && b[1] == b':' && b[0].to_ascii_uppercase() == want
                                    })
                                } else {
                                    let rl = rt.to_lowercase();
                                    (0..cached.dir_spans().len()).any(|di| {
                                        cached.dir_at(di).to_lowercase().starts_with(&rl)
                                    })
                                };
                                if !covered {
                                    missing_roots.push(root.clone());
                                }
                            }

                            let counts = compute_kind_counts(cached.entries());
                            live_count.store(cached.len(), Ordering::Relaxed);
                            if missing_roots.is_empty() {
                                // Instant < 1 ms zero-copy mmap handoff (0 MB Private heap RAM!)
                                let cached_arc = Arc::new(cached);
                                let _ = tx.send(IndexUpdate {
                                    store: cached_arc.clone(),
                                    mode: IndexMode::Cached,
                                    drives: drives.clone(),
                                    indexing: false,
                                    status_text: "Ready • Synced".into(),
                                    kind_counts: counts,
                                });
                                let watch_roots = expected_roots;
                                if !usn::try_run_usn_watcher(
                                    &drives,
                                    &config.exclusions,
                                    cancel.clone(),
                                    cached_arc.clone(),
                                    IndexMode::Cached,
                                    tx.clone(),
                                ) {
                                    walker::run_live_watcher(
                                        &watch_roots,
                                        &config.exclusions,
                                        cancel,
                                        cached_arc,
                                        IndexMode::Cached,
                                        drives,
                                        tx,
                                    );
                                }
                                return;
                            }
                            let cached_arc = Arc::new(cached.clone());
                            let _ = tx.send(IndexUpdate {
                                store: cached_arc,
                                mode: IndexMode::Cached,
                                drives: drives.clone(),
                                indexing: true,
                                status_text: format!("Indexing missing drives: {}", missing_roots.join(", ")),
                                kind_counts: counts,
                            });
                            cached_seed = Some(cached);
                        }
                    }
                }

                if cancel.load(Ordering::Relaxed) {
                    return;
                }

                let target_roots = if !missing_roots.is_empty() {
                    missing_roots
                } else if config.indexed_roots.is_empty() {
                    drives.clone()
                } else {
                    config.indexed_roots.clone()
                };

                let (mut store, mut dir_lookup) = if let Some(existing) = cached_seed {
                    let lk = existing.build_dir_lookup();
                    (existing, lk)
                } else {
                    (
                        IndexStore::with_capacity(200_000, 25_000),
                        HashMap::with_capacity(25_000),
                    )
                };
                let mut used_mft = false;
                let mut used_walker = false;
                let mut fallback_roots: Vec<String> = Vec::new();

                // 2. Try NTFS MFT direct read for drive roots
                for root in &target_roots {
                    if cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let trimmed = root.trim();
                    let is_drive_root = trimmed.len() <= 3
                        && trimmed.chars().nth(1) == Some(':')
                        && trimmed
                            .chars()
                            .next()
                            .map(|c| c.is_ascii_alphabetic())
                            .unwrap_or(false);

                    if is_drive_root {
                        let letter = trimmed.chars().next().unwrap().to_ascii_uppercase();
                        match mft::scan_ntfs_mft(
                            letter,
                            &config.exclusions,
                            &cancel,
                            &mut store,
                            &mut dir_lookup,
                        ) {
                            Ok(()) => {
                                used_mft = true;
                                let counts = compute_kind_counts(store.entries());
                                let _ = tx.send(IndexUpdate {
                                    store: Arc::new(store.clone()),
                                    mode: IndexMode::NtfsMft,
                                    drives: drives.clone(),
                                    indexing: true,
                                    status_text: format!("NTFS MFT indexed {}:\\", letter),
                                    kind_counts: counts,
                                });
                            }
                            Err(_) => {
                                fallback_roots.push(root.clone());
                            }
                        }
                    } else {
                        fallback_roots.push(root.clone());
                    }
                }

                // 3. Fast isolated parallel walker (zero-clone live counter + sparse snapshots for low RAM!)
                if !fallback_roots.is_empty() && !cancel.load(Ordering::Relaxed) {
                    used_walker = true;
                    let mut last_snapshot = std::time::Instant::now();
                    let mut last_checkpoint = std::time::Instant::now();
                    let mut first_snap = store.len();
                    let live_c = live_count.clone();
                    walker::scan_roots_streaming(
                        &fallback_roots,
                        &config.exclusions,
                        &cancel,
                        &mut store,
                        &mut dir_lookup,
                        |store_snapshot, msg| {
                            live_c.store(store_snapshot.len(), Ordering::Relaxed);
                            let grew_enough = store_snapshot.len().saturating_sub(first_snap) >= 80_000;
                            if last_snapshot.elapsed() >= std::time::Duration::from_secs(6)
                                || grew_enough
                            {
                                first_snap = store_snapshot.len();
                                last_snapshot = std::time::Instant::now();
                                let mode = if used_mft {
                                    IndexMode::Hybrid
                                } else {
                                    IndexMode::StandardParallel
                                };
                                let counts = compute_kind_counts(store_snapshot.entries());
                                let _ = tx.send(IndexUpdate {
                                    store: Arc::new(store_snapshot.clone()),
                                    mode,
                                    drives: drives.clone(),
                                    indexing: true,
                                    status_text: msg.to_string(),
                                    kind_counts: counts,
                                });
                            }
                            if last_checkpoint.elapsed() >= std::time::Duration::from_secs(60)
                                && !store_snapshot.is_empty()
                            {
                                last_checkpoint = std::time::Instant::now();
                                let _ = cache::save_cache(store_snapshot);
                            }
                        },
                    );
                }

                if cancel.load(Ordering::Relaxed) {
                    return;
                }

                let final_mode = match (used_mft, used_walker) {
                    (true, true) => IndexMode::Hybrid,
                    (true, false) => IndexMode::NtfsMft,
                    _ => IndexMode::StandardParallel,
                };

                store.shrink_to_fit();
                live_count.store(store.len(), Ordering::Relaxed);
                let final_store = cache::save_and_reload_mmap(&store).unwrap_or_else(|| {
                    let _ = cache::save_cache(&store);
                    store
                });
                let counts = compute_kind_counts(final_store.entries());
                let final_arc = Arc::new(final_store);
                crate::platform::trim_working_set();
                let _ = tx.send(IndexUpdate {
                    store: final_arc.clone(),
                    mode: final_mode,
                    drives: drives.clone(),
                    indexing: false,
                    status_text: format!("Ready • {} mode", final_mode.badge()),
                    kind_counts: counts,
                });

                // 4. Real-time NTFS USN Journal watcher with automatic lightweight notify fallback
                if !usn::try_run_usn_watcher(
                    &drives,
                    &config.exclusions,
                    cancel.clone(),
                    final_arc.clone(),
                    final_mode,
                    tx.clone(),
                ) {
                    walker::run_live_watcher(
                        &drives,
                        &config.exclusions,
                        cancel,
                        final_arc,
                        final_mode,
                        drives.clone(),
                        tx,
                    );
                }
            })
            .ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_own_cache_and_config_dirs_to_prevent_self_loop() {
        let cache = r"c:\users\moham\appdata\local\blinkfind\blinkfind\cache";
        let config = r"c:\users\moham\appdata\roaming\blinkfind\blinkfind\config";

        assert!(is_ignored_internal_or_system_path(
            r"c:\users\moham\appdata\local\blinkfind\blinkfind\cache\index_v4_1798637849815.bin",
            cache,
            config
        ));
        assert!(is_ignored_internal_or_system_path(
            r"c:\users\moham\appdata\local\blinkfind\blinkfind\cache\index_v4_1798638001144.bin.tmp",
            cache,
            config
        ));
        assert!(is_ignored_internal_or_system_path(
            r"c:\users\moham\appdata\roaming\blinkfind\blinkfind\config\config.json",
            cache,
            config
        ));
        assert!(is_ignored_internal_or_system_path(
            r"c:\$recycle.bin\s-1-5-21\file.dat",
            cache,
            config
        ));
        assert!(!is_ignored_internal_or_system_path(
            r"c:\users\moham\downloads\report.pdf",
            cache,
            config
        ));
        // Sibling directory with matching prefix must NOT be falsely ignored
        assert!(!is_ignored_internal_or_system_path(
            r"c:\users\moham\appdata\local\blinkfind\blinkfind\cache_backup\notes.txt",
            cache,
            config
        ));
    }

    #[test]
    fn delta_batch_coalesces_and_throttles_noisy_vs_user_paths() {
        let mut batch = DeltaBatch::default();
        // Repeated creates for same noisy AppData path coalesce to 1 entry and use 10-minute interval
        for i in 0..50 {
            batch.record_create(
                r"C:\Users\moham\AppData\Local\Browser\Cache".into(),
                "data_0".into(),
                i,
                100,
                false,
            );
        }
        let (creates, removes) = batch.snapshot_vecs();
        assert_eq!(creates.len(), 1);
        assert!(removes.is_empty());
        assert!(!batch.ready_to_flush(USER_FLUSH_INTERVAL, Duration::ZERO));
        assert!(batch.ready_to_flush(NOISY_FLUSH_INTERVAL, Duration::ZERO));

        // Adding a user folder file escalates to USER_FLUSH_INTERVAL (45s), still respecting backoff
        batch.record_create(
            r"C:\Users\moham\Downloads".into(),
            "invoice.pdf".into(),
            1234,
            200,
            false,
        );
        assert!(!batch.ready_to_flush(Duration::from_secs(44), Duration::ZERO));
        assert!(batch.ready_to_flush(USER_FLUSH_INTERVAL, Duration::ZERO));
        assert!(!batch.ready_to_flush(USER_FLUSH_INTERVAL, INITIAL_FLUSH_BACKOFF));
        assert!(batch.ready_to_flush(INITIAL_FLUSH_BACKOFF, INITIAL_FLUSH_BACKOFF));
    }

    #[test]
    fn latest_only_mailbox_drops_superseded_update_immediately() {
        let ctrl = IndexController::new();
        let first_store = Arc::new(IndexStore::default());
        let weak_first = Arc::downgrade(&first_store);

        let _ = ctrl.tx.send(IndexUpdate {
            store: first_store,
            mode: IndexMode::Cached,
            drives: vec![],
            indexing: false,
            status_text: "first".into(),
            kind_counts: [0; FileKind::COUNT],
        });
        assert!(weak_first.upgrade().is_some());

        // Sending a second update before UI polls must drop the first store immediately
        let second_store = Arc::new(IndexStore::default());
        let _ = ctrl.tx.send(IndexUpdate {
            store: second_store,
            mode: IndexMode::Cached,
            drives: vec![],
            indexing: false,
            status_text: "second".into(),
            kind_counts: [0; FileKind::COUNT],
        });
        assert!(
            weak_first.upgrade().is_none(),
            "superseded unread IndexUpdate must drop its Arc<IndexStore> immediately"
        );
        let received = ctrl.rx.try_recv().expect("latest update should be present");
        assert_eq!(received.status_text, "second");
        assert!(ctrl.rx.try_recv().is_err());
    }
}
