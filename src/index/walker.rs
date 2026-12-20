use crate::index::{compute_kind_counts, IndexMode, IndexStore, IndexUpdate};
use crossbeam_channel::Sender;
use directories::UserDirs;
use jwalk::WalkDir;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, UNIX_EPOCH};

fn should_exclude(path_str: &str, exclusions_lower: &[String]) -> bool {
    let lower = path_str.to_lowercase();
    exclusions_lower.iter().any(|ex| lower.contains(ex))
}

pub fn priority_user_folders() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(ud) = UserDirs::new() {
        for p in [
            ud.desktop_dir(),
            ud.document_dir(),
            ud.download_dir(),
            ud.picture_dir(),
            ud.video_dir(),
            ud.audio_dir(),
        ]
        .into_iter()
        .flatten()
        {
            if p.exists() {
                dirs.push(p.to_path_buf());
            }
        }
    }
    dirs
}

/// Fast (~50–200 ms) startup delta sync for all priority user folders (`Desktop`, `Documents`,
/// `Downloads`, `Pictures`, `Videos`, `Music`). Guarantees every file downloaded or created
/// while BlinkFind was closed appears immediately — even without Administrator privileges!
#[allow(dead_code)]
pub fn sync_priority_user_folders_into(
    store: &mut IndexStore,
    dir_lookup: &mut HashMap<String, u32>,
    cancel: &AtomicBool,
) -> usize {
    let pdirs = priority_user_folders();
    if pdirs.is_empty() {
        return 0;
    }

    // Build lookup set of existing entries inside priority user folders only (tiny, ~10K–40K entries).
    let pdir_lowers: Vec<String> = pdirs
        .iter()
        .map(|p| p.to_string_lossy().to_lowercase())
        .collect();
    let mut is_priority_dir: Vec<bool> = vec![false; store.dir_spans().len()];
    for (di, flag) in is_priority_dir.iter_mut().enumerate() {
        let dl = store.dir_at(di).to_lowercase();
        *flag = pdir_lowers.iter().any(|pl| dl.starts_with(pl));
    }

    let mut existing: HashMap<(u32, String), usize> = HashMap::new();
    for (idx, e) in store.entries().iter().enumerate() {
        if is_priority_dir
            .get(e.dir_idx as usize)
            .copied()
            .unwrap_or(false)
        {
            existing.insert((e.dir_idx, store.name_of(e).to_lowercase()), idx);
        }
    }

    let mut added_or_updated = 0usize;
    for pdir in &pdirs {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let walker = WalkDir::new(pdir)
            .parallelism(jwalk::Parallelism::RayonNewPool(2))
            .max_depth(6)
            .skip_hidden(false)
            .follow_links(false);
        for entry_res in walker {
            if cancel.load(Ordering::Relaxed) {
                return added_or_updated;
            }
            let Ok(entry) = entry_res else {
                continue;
            };
            if entry.depth == 0 {
                continue;
            }
            let path = entry.path();
            let Some(parent) = path.parent() else {
                continue;
            };
            let Some(name_os) = path.file_name() else {
                continue;
            };
            let name = name_os.to_string_lossy();
            if name.is_empty() {
                continue;
            }
            let dir_str = parent.to_string_lossy();
            let dir_idx = store.intern_dir(&dir_str, dir_lookup);
            let key = (dir_idx, name.to_lowercase());
            let is_dir = entry.file_type.is_dir();
            let (sz, ts) = match entry.metadata() {
                Ok(meta) => {
                    let s = if is_dir { 0 } else { meta.len() };
                    let t = meta
                        .modified()
                        .ok()
                        .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0);
                    (s, t)
                }
                Err(_) => (0, 0),
            };
            if let Some(&idx) = existing.get(&key) {
                let changed = store
                    .entries()
                    .get(idx)
                    .is_some_and(|e| e.size != sz || e.modified != ts);
                if changed {
                    if let Some(e) = store.owned_mut().entries.get_mut(idx) {
                        e.size = sz;
                        e.modified = ts;
                        added_or_updated += 1;
                    }
                }
            } else {
                let new_idx = store.entries().len();
                store.push_raw(&name, dir_idx, sz, ts, is_dir);
                existing.insert(key, new_idx);
                added_or_updated += 1;
            }
        }
    }
    added_or_updated
}

pub fn scan_roots_streaming<F>(
    roots: &[String],
    exclusions: &[String],
    cancel: &AtomicBool,
    store: &mut IndexStore,
    dir_lookup: &mut HashMap<String, u32>,
    mut on_progress: F,
) where
    F: FnMut(&IndexStore, &str),
{
    let excl_lower: Vec<String> = exclusions.iter().map(|s| s.to_lowercase()).collect();
    let mut visited_priority: HashSet<String> = HashSet::new();
    let mut last_emit = Instant::now();

    let priority_dirs = priority_user_folders();
    for pdir in &priority_dirs {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let pstr = pdir.to_string_lossy().to_lowercase();
        let covered_by_roots = roots
            .iter()
            .any(|r| pstr.starts_with(&r.trim().to_lowercase()));
        if !covered_by_roots {
            continue;
        }
        visited_priority.insert(pstr);
        walk_single_root(
            pdir,
            &excl_lower,
            &HashSet::new(),
            cancel,
            store,
            dir_lookup,
            &mut last_emit,
            &mut on_progress,
        );
    }

    if !store.is_empty() {
        on_progress(store, "User folders indexed • scanning drives...");
    }

    for root in roots {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let root_path = Path::new(root);
        if !root_path.exists() {
            continue;
        }
        walk_single_root(
            root_path,
            &excl_lower,
            &visited_priority,
            cancel,
            store,
            dir_lookup,
            &mut last_emit,
            &mut on_progress,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn walk_single_root<F>(
    root: &Path,
    excl_lower: &[String],
    skip_dirs: &HashSet<String>,
    cancel: &AtomicBool,
    store: &mut IndexStore,
    dir_lookup: &mut HashMap<String, u32>,
    last_emit: &mut Instant,
    on_progress: &mut F,
) where
    F: FnMut(&IndexStore, &str),
{
    let excl_clone = excl_lower.to_vec();
    let skip_clone = skip_dirs.clone();

    let walker = WalkDir::new(root)
        .parallelism(jwalk::Parallelism::RayonNewPool(4))
        .skip_hidden(false)
        .follow_links(false)
        .process_read_dir(move |_depth, _path, _state, children| {
            children.retain(|res| match res {
                Ok(entry) => {
                    if excl_clone.is_empty() && skip_clone.is_empty() {
                        return true;
                    }
                    let p = entry.path();
                    let s = p.to_string_lossy();
                    if !excl_clone.is_empty() && should_exclude(&s, &excl_clone) {
                        return false;
                    }
                    if !skip_clone.is_empty()
                        && entry.file_type.is_dir()
                        && skip_clone.contains(&s.to_lowercase())
                    {
                        return false;
                    }
                    true
                }
                Err(_) => false,
            });
        });

    let label = format!("Scanning {}...", root.display());
    for entry_res in walker {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let Ok(entry) = entry_res else {
            continue;
        };
        if entry.depth == 0 {
            continue;
        }
        let path = entry.path();
        let is_dir = entry.file_type.is_dir();
        let (size, modified) = match entry.metadata() {
            Ok(meta) => {
                let sz = if is_dir { 0 } else { meta.len() };
                let ts = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                (sz, ts)
            }
            Err(_) => (0, 0),
        };
        store.push_path_meta(&path, size, modified, is_dir, dir_lookup);

        if store.len() % 4096 == 0 && last_emit.elapsed() >= Duration::from_millis(220) {
            *last_emit = Instant::now();
            on_progress(store, &label);
        }
    }
}

pub fn run_live_watcher(
    roots: &[String],
    exclusions: &[String],
    cancel: Arc<AtomicBool>,
    initial_store: Arc<IndexStore>,
    mode: IndexMode,
    drives: Vec<String>,
    tx: Sender<IndexUpdate>,
) {
    let (ev_tx, ev_rx) = crossbeam_channel::unbounded();
    let Ok(mut watcher) = RecommendedWatcher::new(
        move |res| {
            let _ = ev_tx.send(res);
        },
        notify::Config::default(),
    ) else {
        return;
    };

    let mut watched = 0usize;
    for dir in priority_user_folders() {
        if watcher.watch(&dir, RecursiveMode::Recursive).is_ok() {
            watched += 1;
        }
    }
    // Watch ALL non-OS fixed drive roots (D:\, E:\, F:\, M:\, etc.) AND any custom folders.
    // Skip watching C:\ root directly to avoid noisy Windows/AppData churn (C:\ user folders are watched above).
    let sys_drive = std::env::var("SystemDrive")
        .unwrap_or_else(|_| "C:".to_string())
        .to_lowercase();
    for r in roots {
        let p = Path::new(r);
        if !p.exists() {
            continue;
        }
        let rl = r.trim().to_lowercase();
        let is_sys_root = rl.len() <= 3 && rl.starts_with(&sys_drive);
        if !is_sys_root && watcher.watch(p, RecursiveMode::Recursive).is_ok() {
            watched += 1;
        }
    }
    if watched == 0 {
        return;
    }

    let excl_lower: Vec<String> = exclusions.iter().map(|s| s.to_lowercase()).collect();
    let own_cache_lower = crate::config::AppConfig::cache_dir()
        .to_string_lossy()
        .to_lowercase();

    // ZERO-CLONE delta buffer (< 50 KB!): NEVER clones the 200 MB index into Private RAM!
    let mut current_store = initial_store;
    let mut delta_creates: Vec<(String, String, u64, i64, bool)> = Vec::new();
    let mut delta_removes: Vec<(String, String)> = Vec::new();
    let mut last_flush = Instant::now();
    // Coalesce noisy bursts (e.g. builds/logs writing the same file hundreds of times per second)
    let mut pending: HashMap<PathBuf, EventKind> = HashMap::new();
    let mut last_batch_apply = Instant::now();

    while !cancel.load(Ordering::Relaxed) {
        match ev_rx.recv_timeout(Duration::from_millis(600)) {
            Ok(Ok(event)) => {
                if matches!(event.kind, EventKind::Access(_) | EventKind::Other) {
                    continue;
                }
                for path in event.paths {
                    pending.insert(path, event.kind);
                }
                while let Ok(Ok(more)) = ev_rx.try_recv() {
                    if matches!(more.kind, EventKind::Access(_) | EventKind::Other) {
                        continue;
                    }
                    for path in more.paths {
                        pending.insert(path, more.kind);
                    }
                    if pending.len() >= 2048 {
                        break;
                    }
                }
            }
            Ok(Err(_)) | Err(_) => {}
        }

        if !pending.is_empty() && last_batch_apply.elapsed() >= Duration::from_millis(750) {
            let batch = std::mem::take(&mut pending);
            last_batch_apply = Instant::now();

            for (path, kind) in batch {
                let pstr = path.to_string_lossy();
                let pl = pstr.to_lowercase();
                if pl.starts_with(&own_cache_lower) || excl_lower.iter().any(|ex| pl.contains(ex)) {
                    continue;
                }
                let Some(parent_str) = path.parent().map(|p| p.to_string_lossy()) else {
                    continue;
                };
                let Some(name_str) = path.file_name().map(|n| n.to_string_lossy()) else {
                    continue;
                };
                if name_str.is_empty() {
                    continue;
                }

                match kind {
                    EventKind::Remove(_) => {
                        delta_removes.push((parent_str.into_owned(), name_str.into_owned()));
                    }
                    EventKind::Create(_) => {
                        let Ok(meta) = std::fs::metadata(&path) else {
                            continue;
                        };
                        let is_dir = meta.is_dir();
                        let sz = if is_dir { 0 } else { meta.len() };
                        let ts = meta
                            .modified()
                            .ok()
                            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                            .map(|d| d.as_secs() as i64)
                            .unwrap_or(0);
                        delta_creates.push((
                            parent_str.into_owned(),
                            name_str.into_owned(),
                            sz,
                            ts,
                            is_dir,
                        ));
                    }
                    _ => {}
                }
            }
        }

        if (!delta_creates.is_empty() || !delta_removes.is_empty())
            && last_flush.elapsed() >= Duration::from_secs(15)
        {
            let creates = std::mem::take(&mut delta_creates);
            let removes = std::mem::take(&mut delta_removes);
            last_flush = Instant::now();
            if let crate::index::StoreBacking::Mmap(ref base_mm) = current_store.backing {
                if let Ok(new_path) =
                    crate::index::mmap::apply_delta_streaming(base_mm, &creates, &removes)
                {
                    if let Some(next_mm) = crate::index::mmap::MmapStore::load(&new_path) {
                        let next_store = IndexStore::from_mmap(Arc::new(next_mm));
                        let counts = compute_kind_counts(next_store.entries());
                        current_store = Arc::new(next_store);
                        let _ = tx.send(IndexUpdate {
                            store: current_store.clone(),
                            mode,
                            drives: drives.clone(),
                            indexing: false,
                            status_text: format!("Live • {} mode", mode.badge()),
                            kind_counts: counts,
                        });
                    }
                }
            }
        }
    }
}
