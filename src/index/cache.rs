use crate::config::AppConfig;
use crate::index::{mmap, DirSpan, FileEntry, IndexStore, OwnedStoreData};
use serde::Deserialize;
use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;
use std::sync::Arc;

pub fn cache_path() -> PathBuf {
    AppConfig::cache_dir().join("index_v3.zst")
}

#[derive(Deserialize)]
struct LegacyIndexStoreV3 {
    entries: Vec<FileEntry>,
    name_arena: String,
    dir_arena: String,
    dir_spans: Vec<(u32, u16)>,
}

/// Saves directly as an ultra-fast zero-copy Win32 memory-mapped binary (`index_v4.bin`).
pub fn save_cache(store: &IndexStore) -> std::io::Result<()> {
    let owned = match &store.backing {
        crate::index::StoreBacking::Owned(d) => return mmap::save_mmap(d).map(|_| ()),
        crate::index::StoreBacking::Mmap(_) => store.to_owned_data(),
    };
    mmap::save_mmap(&owned).map(|_| ())
}

/// Saves an owned snapshot and returns a freshly memory-mapped `IndexStore` (0 MB Private heap!).
pub fn save_and_reload_mmap(store: &IndexStore) -> Option<IndexStore> {
    let path = match &store.backing {
        crate::index::StoreBacking::Owned(d) => mmap::save_mmap(d).ok()?,
        crate::index::StoreBacking::Mmap(_) => return Some(store.clone()),
    };
    let Some(m) = mmap::MmapStore::load(&path) else {
        let _ = std::fs::remove_file(&path);
        return None;
    };
    mmap::prune_stale_cache_files(Some(&path));
    Some(IndexStore::from_mmap(Arc::new(m)))
}

/// Loads the zero-copy `index_v4.bin` mmap instantly (< 1 ms, ~0 MB Private heap RAM!).
/// On first run after upgrade, seamlessly migrates `index_v3.zst` -> `index_v4.bin` and removes old caches.
pub fn load_cache() -> Option<IndexStore> {
    if let Some(m) = mmap::load_latest_mmap() {
        return Some(IndexStore::from_mmap(Arc::new(m)));
    }

    // One-time seamless migration from legacy compressed `index_v3.zst` -> zero-copy `index_v4.bin`
    let v3_path = cache_path();
    if let Ok(file) = File::open(&v3_path) {
        let reader = BufReader::with_capacity(256 * 1024, file);
        let decoder = zstd::stream::Decoder::new(reader).ok()?;
        let legacy: LegacyIndexStoreV3 = bincode::deserialize_from(decoder).ok()?;
        let dir_spans = legacy
            .dir_spans
            .into_iter()
            .map(|(off, len)| DirSpan {
                off,
                len: len as u32,
            })
            .collect();
        let data = OwnedStoreData {
            entries: legacy.entries,
            name_arena: legacy.name_arena,
            dir_arena: legacy.dir_arena,
            dir_spans,
        };
        let path = mmap::save_mmap(&data).ok()?;
        drop(data); // immediately release owned heap copy before mapping!
        let m = mmap::MmapStore::load(&path)?;
        // Clean obsolete compressed caches once mmap is verified
        let _ = std::fs::remove_file(&v3_path);
        let _ = std::fs::remove_file(AppConfig::cache_dir().join("index_v2.zst"));
        let _ = std::fs::remove_file(AppConfig::cache_dir().join("index_v1.zst"));
        return Some(IndexStore::from_mmap(Arc::new(m)));
    }

    None
}

pub fn clear_cache() -> std::io::Result<()> {
    let dir = AppConfig::cache_dir();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.starts_with("index_v") {
                let _ = std::fs::remove_file(p);
            }
        }
    }
    Ok(())
}
