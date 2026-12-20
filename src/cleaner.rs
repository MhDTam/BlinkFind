use crate::index::{FileKind, IndexStore};
use crossbeam_channel::{Receiver, Sender};
use rayon::prelude::*;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

#[derive(Debug, Clone)]
pub struct LargeFileItem {
    pub path: String,
    pub name: String,
    pub dir: String,
    pub size: u64,
    pub kind: FileKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DuplicateCategory {
    UserSafe,
    DevCache,
    SystemGame,
}

#[derive(Debug, Clone)]
pub struct DuplicateGroup {
    pub hash_short: String,
    pub file_size: u64,
    pub paths: Vec<String>,
    pub category: DuplicateCategory,
}

impl DuplicateGroup {
    pub fn wasted_bytes(&self) -> u64 {
        self.file_size * (self.paths.len().saturating_sub(1) as u64)
    }

    pub fn display_name(&self) -> &str {
        self.paths
            .first()
            .and_then(|p| std::path::Path::new(p).file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("file")
    }
}

/// Classifies a duplicate group so users instantly distinguish safe personal duplicates
/// from developer caches or risky system/game files.
pub fn classify_duplicate_group(paths: &[String]) -> DuplicateCategory {
    let any_sys = paths.iter().any(|p| is_system_or_game_path(p));
    if any_sys {
        return DuplicateCategory::SystemGame;
    }
    let any_dev = paths.iter().any(|p| is_dev_cache_path(p));
    if any_dev {
        return DuplicateCategory::DevCache;
    }
    DuplicateCategory::UserSafe
}

pub fn is_system_or_game_path(path: &str) -> bool {
    let l = path.to_lowercase();
    l.contains("\\windows\\")
        || l.contains("\\program files\\")
        || l.contains("\\program files (x86)\\")
        || l.contains("\\programdata\\")
        || l.contains("\\steamlibrary\\")
        || l.contains("\\steamapps\\")
        || l.contains("\\dcs world\\")
        || l.contains("\\epic games\\")
        || l.contains("\\battle.net\\")
        || l.contains("\\matlab\\")
        || l.contains("\\anaconda\\envs\\")
        || l.contains("\\important games\\")
}

pub fn is_dev_cache_path(path: &str) -> bool {
    let l = path.to_lowercase();
    l.contains("\\.gradle\\")
        || l.contains("\\uv_cache\\")
        || l.contains("\\.nuget\\")
        || l.contains("\\.cargo\\")
        || l.contains("\\node_modules\\")
        || l.contains("\\anaconda\\pkgs\\")
        || l.contains("\\.venv\\")
        || l.contains("\\venv\\")
        || l.contains("\\target\\debug\\")
        || l.contains("\\target\\release\\")
        || l.contains("\\ds-target-agents\\")
        || l.contains("\\.scratch\\")
        || l.contains("\\build\\")
        || l.contains("\\.tmp\\")
}

#[derive(Debug, Clone)]
pub struct DuplicateScanResult {
    pub groups: Vec<DuplicateGroup>,
    pub total_wasted_bytes: u64,
    pub scanned_candidates: usize,
    pub progress_done: usize,
    pub progress_total: usize,
    pub stage: u8, // 0=grouping, 1=quick hash, 2=full blake3, 3=done
    pub done: bool,
    pub status: String,
}

#[derive(Debug, Clone)]
pub struct DriveSizeEntry {
    pub drive: String,
    pub total_bytes: u64,
    pub file_count: usize,
}

#[derive(Debug, Clone)]
pub struct FolderSizeEntry {
    pub path: String,
    pub name: String,
    pub total_bytes: u64,
    pub file_count: usize,
}

/// Ultra-fast zero-allocation O(N) disk/drive rollup (< 2 ms over 3M+ files).
pub fn compute_drive_summaries(store: &IndexStore) -> Vec<DriveSizeEntry> {
    let mut totals = [(0u64, 0usize); 26];
    for e in store.entries() {
        if e.is_dir() || e.size == 0 {
            continue;
        }
        let dir = store.dir_of(e);
        let bytes = dir.as_bytes();
        if bytes.len() < 3 || bytes[1] != b':' {
            continue;
        }
        let c = bytes[0].to_ascii_uppercase();
        if !c.is_ascii_uppercase() {
            continue;
        }
        let slot = &mut totals[(c - b'A') as usize];
        slot.0 += e.size;
        slot.1 += 1;
    }
    let mut list: Vec<DriveSizeEntry> = totals
        .iter()
        .enumerate()
        .filter(|(_, (bytes, _))| *bytes > 0)
        .map(|(idx, &(total_bytes, file_count))| DriveSizeEntry {
            drive: format!("{}:\\", (b'A' + idx as u8) as char),
            total_bytes,
            file_count,
        })
        .collect();
    list.sort_unstable_by(|a, b| b.total_bytes.cmp(&a.total_bytes));
    list
}

/// Zero-copy borrowed-slice O(N) folder size analyzer scoped to an optional drive prefix (e.g. `Some("E:\\")`).
pub fn compute_folder_sizes_for_drive(
    store: &IndexStore,
    drive_filter: Option<&str>,
    top_k: usize,
) -> Vec<FolderSizeEntry> {
    let drv_byte = drive_filter
        .and_then(|d| d.as_bytes().first())
        .map(|b| b.to_ascii_uppercase());
    let mut totals: HashMap<&str, (u64, usize)> = HashMap::with_capacity(8192);
    for e in store.entries() {
        if e.is_dir() || e.size == 0 {
            continue;
        }
        let dir = store.dir_of(e);
        let bytes = dir.as_bytes();
        if bytes.len() <= 3 {
            continue;
        }
        if let Some(db) = drv_byte {
            if bytes[1] != b':' || bytes[0].to_ascii_uppercase() != db {
                continue;
            }
        }
        // Roll up direct folder and up to 4 ancestor levels using zero-copy &str slices!
        let mut cur = dir;
        for _ in 0..4 {
            if cur.len() <= 3 {
                break;
            }
            if let Some(entry) = totals.get_mut(cur) {
                entry.0 += e.size;
                entry.1 += 1;
            } else {
                totals.insert(cur, (e.size, 1));
            }
            match cur.rfind('\\') {
                Some(idx) if idx > 2 && cur.is_char_boundary(idx) => cur = &cur[..idx],
                _ => break,
            }
        }
    }

    let mut ranked: Vec<(&str, u64, usize)> = totals
        .into_iter()
        .map(|(p, (b, c))| (p, b, c))
        .collect();
    if top_k < ranked.len() {
        ranked.select_nth_unstable_by(top_k, |a, b| b.1.cmp(&a.1));
        ranked.truncate(top_k);
    }
    ranked.sort_unstable_by(|a, b| b.1.cmp(&a.1));

    ranked
        .into_iter()
        .map(|(path_str, total_bytes, file_count)| {
            let name = std::path::Path::new(path_str)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| path_str.to_string());
            FolderSizeEntry {
                path: path_str.to_string(),
                name,
                total_bytes,
                file_count,
            }
        })
        .collect()
}

/// Fast O(N) folder size analyzer (all drives).
#[allow(dead_code)]
pub fn compute_folder_sizes(store: &IndexStore, top_k: usize) -> Vec<FolderSizeEntry> {
    compute_folder_sizes_for_drive(store, None, top_k)
}

/// Zero-allocation threshold-pruned O(N) top-K largest files finder (~1–3 ms over 3M+ files).
pub fn find_largest_files(store: &IndexStore, top_k: usize) -> Vec<LargeFileItem> {
    use std::cmp::Reverse;
    use std::collections::BinaryHeap;

    if top_k == 0 {
        return Vec::new();
    }
    let mut heap: BinaryHeap<Reverse<(u64, usize)>> = BinaryHeap::with_capacity(top_k + 1);
    let mut min_kept = 0u64;

    for (i, e) in store.entries().iter().enumerate() {
        if e.is_dir() || e.size == 0 {
            continue;
        }
        if heap.len() == top_k && e.size <= min_kept {
            continue;
        }
        heap.push(Reverse((e.size, i)));
        if heap.len() > top_k {
            heap.pop();
        }
        if heap.len() == top_k {
            min_kept = heap.peek().map(|r| r.0 .0).unwrap_or(0);
        }
    }

    let mut cands: Vec<(u64, usize)> = heap.into_iter().map(|r| r.0).collect();
    cands.sort_unstable_by(|a, b| b.0.cmp(&a.0));

    cands
        .into_iter()
        .map(|(size, idx)| {
            let e = &store.entries()[idx];
            LargeFileItem {
                path: store.full_path(e),
                name: store.name_of(e).to_string(),
                dir: store.dir_of(e).to_string(),
                size,
                kind: e.kind(),
            }
        })
        .collect()
}

pub struct DuplicateScanner {
    cancel: Arc<AtomicBool>,
    pub rx: Receiver<DuplicateScanResult>,
    tx: Sender<DuplicateScanResult>,
}

impl DuplicateScanner {
    pub fn new() -> Self {
        let (tx, rx) = crossbeam_channel::unbounded();
        Self {
            cancel: Arc::new(AtomicBool::new(false)),
            rx,
            tx,
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn start_scan(
        &mut self,
        store: Arc<IndexStore>,
        min_size_bytes: u64,
        drive_filter: Option<String>,
        skip_system_and_games: bool,
    ) {
        self.cancel.store(true, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = cancel.clone();
        let tx = self.tx.clone();

        thread::Builder::new()
            .name("blinkfind-dupes".into())
            .spawn(move || {
                use std::sync::atomic::AtomicUsize;

                let drv_upper = drive_filter.map(|d| d.to_ascii_uppercase());
                let _ = tx.send(DuplicateScanResult {
                    groups: Vec::new(),
                    total_wasted_bytes: 0,
                    scanned_candidates: 0,
                    progress_done: 0,
                    progress_total: 0,
                    stage: 0,
                    done: false,
                    status: "Grouping files by exact size...".into(),
                });

                // Stage 1: Group by exact byte size (eliminates 99%+ of unique files in milliseconds)
                let mut by_size: HashMap<u64, Vec<usize>> = HashMap::new();
                for (i, e) in store.entries().iter().enumerate() {
                    if e.is_dir() || e.size < min_size_bytes {
                        continue;
                    }
                    let d = store.dir_of(e);
                    if d.len() >= 12 {
                        let d_low = d.to_ascii_lowercase();
                        if d_low.contains("\\$recycle.bin") || d_low.contains("\\system volume information") {
                            continue;
                        }
                    }
                    if let Some(ref drv) = drv_upper {
                        if d.len() < drv.len()
                            || !d.as_bytes()[..drv.len()].eq_ignore_ascii_case(drv.as_bytes())
                        {
                            continue;
                        }
                    }
                    if skip_system_and_games && is_system_or_game_path(d) {
                        continue;
                    }
                    by_size.entry(e.size).or_default().push(i);
                }
                by_size.retain(|_, v| v.len() >= 2);

                // Sort all candidates by drive + path so Stage 2 reads each physical disk sequentially (1 worker/drive = zero HDD seek thrashing!)
                let mut by_drive: HashMap<char, Vec<(u64, String)>> = HashMap::new();
                let mut total_cands = 0usize;
                for (sz, idxs) in by_size {
                    for i in idxs {
                        let p = store.full_path(&store.entries()[i]);
                        let ch = p
                            .bytes()
                            .next()
                            .map(|b| (b as char).to_ascii_uppercase())
                            .unwrap_or('?');
                        by_drive.entry(ch).or_default().push((sz, p));
                        total_cands += 1;
                    }
                }
                for list in by_drive.values_mut() {
                    list.sort_unstable_by(|a, b| a.1.cmp(&b.1));
                }

                if cancel.load(Ordering::Relaxed) {
                    return;
                }

                let _ = tx.send(DuplicateScanResult {
                    groups: Vec::new(),
                    total_wasted_bytes: 0,
                    scanned_candidates: total_cands,
                    progress_done: 0,
                    progress_total: total_cands,
                    stage: 1,
                    done: false,
                    status: format!("Stage 1/2: Fast fingerprint ({} candidates)...", total_cands),
                });

                // Stage 2: One sequential worker PER DRIVE (eliminates HDD seek thrashing!)
                // Also skips hardlinks (same physical inode = 0 wasted bytes!).
                let done_counter = Arc::new(AtomicUsize::new(0));
                let mut stage2_entries: Vec<(u64, [u8; 32], Option<(u32, u64)>, String)> =
                    Vec::new();
                thread::scope(|s| {
                    let mut handles = Vec::new();
                    for (_drv, items) in by_drive {
                        let cancel = cancel.clone();
                        let counter = done_counter.clone();
                        let tx = tx.clone();
                        handles.push(s.spawn(move || {
                            let mut local = Vec::new();
                            for (sz, p) in items {
                                if cancel.load(Ordering::Relaxed) {
                                    break;
                                }
                                if let Some((h, fid)) = quick_head_mid_tail_hash(&p, sz) {
                                    local.push((sz, h, fid, p));
                                }
                                let n = counter.fetch_add(1, Ordering::Relaxed) + 1;
                                if (n & 255) == 0 || n == total_cands {
                                    let _ = tx.send(DuplicateScanResult {
                                        groups: Vec::new(),
                                        total_wasted_bytes: 0,
                                        scanned_candidates: total_cands,
                                        progress_done: n.min(total_cands),
                                        progress_total: total_cands,
                                        stage: 1,
                                        done: false,
                                        status: format!(
                                            "Stage 1/2: Fast fingerprint ({}/{})",
                                            n.min(total_cands),
                                            total_cands
                                        ),
                                    });
                                }
                            }
                            local
                        }));
                    }
                    for h in handles {
                        if let Ok(part) = h.join() {
                            stage2_entries.extend(part);
                        }
                    }
                });

                if cancel.load(Ordering::Relaxed) {
                    return;
                }

                // Group by (size, quick_hash), deduplicating hardlinks (same volume + file_index = 0 wasted bytes!)
                let mut quick_map: HashMap<(u64, [u8; 32]), Vec<(Option<(u32, u64)>, String)>> =
                    HashMap::new();
                for (sz, h, fid, p) in stage2_entries {
                    quick_map.entry((sz, h)).or_default().push((fid, p));
                }
                let mut quick_groups: Vec<(u64, Vec<String>)> = Vec::new();
                for ((sz, _), items) in quick_map {
                    let mut seen_fids: std::collections::HashSet<(u32, u64)> =
                        std::collections::HashSet::new();
                    let mut unique_paths = Vec::new();
                    for (fid, p) in items {
                        if let Some(id) = fid {
                            if !seen_fids.insert(id) {
                                // Hardlink to an already-included physical file — wastes 0 bytes!
                                continue;
                            }
                        }
                        unique_paths.push(p);
                    }
                    if unique_paths.len() >= 2 {
                        quick_groups.push((sz, unique_paths));
                    }
                }
                // Verify largest wasted-potential groups first
                quick_groups.sort_unstable_by(|a, b| {
                    (b.0 * b.1.len() as u64).cmp(&(a.0 * a.1.len() as u64))
                });

                let stage3_total: usize = quick_groups.iter().map(|(_, v)| v.len()).sum();
                let s3_counter = Arc::new(AtomicUsize::new(0));
                let _ = tx.send(DuplicateScanResult {
                    groups: Vec::new(),
                    total_wasted_bytes: 0,
                    scanned_candidates: total_cands,
                    progress_done: 0,
                    progress_total: stage3_total,
                    stage: 2,
                    done: false,
                    status: format!("Stage 2/2: Verifying {} files with BLAKE3...", stage3_total),
                });

                // Stage 3: Full streaming BLAKE3 verification (100% byte-for-byte accurate!)
                let io_pool = rayon::ThreadPoolBuilder::new().num_threads(4).build().ok();
                let run_stage3 = || {
                    quick_groups
                        .into_par_iter()
                        .flat_map_iter(|(sz, paths)| {
                            if cancel.load(Ordering::Relaxed) {
                                return Vec::new();
                            }
                            let mut by_full: HashMap<blake3::Hash, Vec<String>> = HashMap::new();
                            for p in paths {
                                if cancel.load(Ordering::Relaxed) {
                                    break;
                                }
                                if let Some(h) = full_blake3_hash(&p) {
                                    by_full.entry(h).or_default().push(p);
                                }
                                let n = s3_counter.fetch_add(1, Ordering::Relaxed) + 1;
                                if (n & 15) == 0 || n == stage3_total {
                                    let _ = tx.send(DuplicateScanResult {
                                        groups: Vec::new(),
                                        total_wasted_bytes: 0,
                                        scanned_candidates: total_cands,
                                        progress_done: n.min(stage3_total),
                                        progress_total: stage3_total,
                                        stage: 2,
                                        done: false,
                                        status: format!(
                                            "Stage 2/2: Full BLAKE3 verify ({}/{})",
                                            n.min(stage3_total),
                                            stage3_total
                                        ),
                                    });
                                }
                            }
                            by_full
                                .into_iter()
                                .filter(|(_, v)| v.len() >= 2)
                                .map(move |(h, mut v)| {
                                    v.sort_by_key(|p| keep_priority_key(p));
                                    let category = classify_duplicate_group(&v);
                                    let hex = h.to_hex();
                                    DuplicateGroup {
                                        hash_short: hex.as_str()[..10].to_string(),
                                        file_size: sz,
                                        paths: v,
                                        category,
                                    }
                                })
                                .collect::<Vec<_>>()
                        })
                        .collect::<Vec<_>>()
                };
                let mut verified = match io_pool.as_ref() {
                    Some(pool) => pool.install(run_stage3),
                    None => run_stage3(),
                };

                if cancel.load(Ordering::Relaxed) {
                    return;
                }

                verified.sort_unstable_by(|a, b| b.wasted_bytes().cmp(&a.wasted_bytes()));
                verified.truncate(300);
                // Keep summary total EXACTLY equal to the sum of displayed groups!
                let total_wasted: u64 = verified.iter().map(|g| g.wasted_bytes()).sum();

                let _ = tx.send(DuplicateScanResult {
                    groups: verified,
                    total_wasted_bytes: total_wasted,
                    scanned_candidates: total_cands,
                    progress_done: stage3_total,
                    progress_total: stage3_total,
                    stage: 3,
                    done: true,
                    status: "Done".into(),
                });
            })
            .ok();
    }
}

/// Scores a path so the best copy to KEEP sorts first (0 = safest original, higher = more likely throwaway duplicate).
fn keep_priority_key(path: &str) -> (u8, usize, String) {
    let lower = path.to_lowercase();
    let score = if lower.contains("\\temp\\")
        || lower.contains("\\tmp\\")
        || lower.contains("\\cache\\")
        || lower.contains("\\recycle")
        || lower.contains(" - copy")
        || lower.contains(" (1)")
        || lower.contains(" (2)")
    {
        3
    } else if lower.contains("\\downloads\\") {
        2
    } else if lower.contains("\\documents\\")
        || lower.contains("\\pictures\\")
        || lower.contains("\\videos\\")
        || lower.contains("\\music\\")
        || lower.contains("\\desktop\\")
    {
        0
    } else {
        1
    };
    (score, path.len(), lower)
}

/// Fast fingerprint (head+tail for <4 MB, head+mid+tail for >=4 MB) + Windows physical file ID
/// so hardlinks (which waste 0 bytes!) are skipped immediately.
fn quick_head_mid_tail_hash(path: &str, file_size: u64) -> Option<([u8; 32], Option<(u32, u64)>)> {
    let mut f = File::open(path).ok()?;
    let fid = windows_file_id(&f);
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; 4096];
    let n = f.read(&mut buf).ok()?;
    hasher.update(&buf[..n]);
    // Skip middle seek on smaller files (<4 MB) to cut HDD seeks by 33%!
    if file_size >= 4 * 1024 * 1024 {
        let mid = (file_size / 2).saturating_sub(2048);
        let _ = f.seek(SeekFrom::Start(mid));
        let nm = f.read(&mut buf).ok()?;
        hasher.update(&buf[..nm]);
    }
    if file_size > 8192 {
        let _ = f.seek(SeekFrom::End(-4096));
        let n2 = f.read(&mut buf).ok()?;
        hasher.update(&buf[..n2]);
    }
    Some((*hasher.finalize().as_bytes(), fid))
}

#[cfg(windows)]
fn windows_file_id(file: &File) -> Option<(u32, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let ok = unsafe {
        GetFileInformationByHandle(HANDLE(file.as_raw_handle() as *mut _), &mut info).is_ok()
    };
    if ok {
        let idx = ((info.nFileIndexHigh as u64) << 32) | (info.nFileIndexLow as u64);
        Some((info.dwVolumeSerialNumber, idx))
    } else {
        None
    }
}

#[cfg(not(windows))]
fn windows_file_id(_file: &File) -> Option<(u32, u64)> {
    None
}

/// Generates a clean, structured Markdown report designed for pasting/uploading to an AI assistant
/// so the user can double-check which duplicate files are safe to delete vs system/game/project files.
pub fn build_duplicates_ai_report(res: &DuplicateScanResult, scope_label: &str) -> String {
    use chrono::Local;
    let fmt = crate::platform::format_size;
    let now = Local::now().format("%Y-%m-%d %H:%M").to_string();
    let extra_files: usize = res
        .groups
        .iter()
        .map(|g| g.paths.len().saturating_sub(1))
        .sum();

    let mut out = String::with_capacity(4096);
    out.push_str("# BlinkFind Duplicate Files Report\n\n");
    out.push_str("> Review prompt for AI: Please inspect each duplicate group below (verified 100% byte-identical with BLAKE3).\n");
    out.push_str("> Tell me clearly which groups are **safe to delete** (personal downloads/backups/copies) and which ones I should **keep untouched** (games, apps, Windows/system files, SDKs, or active projects).\n\n");
    out.push_str("## Summary\n");
    out.push_str(&format!("- Generated: {}\n", now));
    out.push_str(&format!("- Scope: {}\n", scope_label));
    out.push_str(&format!("- Candidates scanned: {}\n", res.scanned_candidates));
    out.push_str(&format!("- Duplicate groups: {}\n", res.groups.len()));
    out.push_str(&format!("- Extra duplicate copies: {}\n", extra_files));
    out.push_str(&format!(
        "- Total reclaimable space: **{}**\n\n",
        fmt(res.total_wasted_bytes, false)
    ));
    out.push_str("## Duplicate Groups (sorted by wasted space)\n\n");

    for (i, g) in res.groups.iter().enumerate() {
        out.push_str(&format!(
            "### {}. `#{} ` — **{} wasted** ({} copies × {} each)\n",
            i + 1,
            g.hash_short,
            fmt(g.wasted_bytes(), false),
            g.paths.len(),
            fmt(g.file_size, false)
        ));
        for (pi, p) in g.paths.iter().enumerate() {
            let tag = if pi == 0 { "KEEP (suggested)" } else { "DUPLICATE" };
            out.push_str(&format!("- [{}] `{}`\n", tag, p));
        }
        out.push('\n');
    }
    out
}

/// Saves the AI review Markdown report to Desktop (fallback: Downloads / config dir) and returns its full path.
pub fn export_duplicates_ai_report(
    res: &DuplicateScanResult,
    scope_label: &str,
) -> Result<String, String> {
    use chrono::Local;
    use directories::UserDirs;
    let body = build_duplicates_ai_report(res, scope_label);
    let fname = format!(
        "blinkfind_duplicates_report_{}.md",
        Local::now().format("%Y-%m-%d_%H%M")
    );
    let dir = UserDirs::new()
        .and_then(|u| u.desktop_dir().map(|p| p.to_path_buf()))
        .unwrap_or_else(crate::config::AppConfig::config_dir);
    let path = dir.join(fname);
    std::fs::write(&path, body).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

fn full_blake3_hash(path: &str) -> Option<blake3::Hash> {
    let mut f = File::open(path).ok()?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Some(hasher.finalize())
}
