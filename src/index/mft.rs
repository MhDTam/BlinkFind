use crate::index::IndexStore;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

/// Direct NTFS Master File Table (MFT) enumerator writing directly into an interned `IndexStore`.
#[cfg(windows)]
pub fn scan_ntfs_mft(
    drive_letter: char,
    exclusions: &[String],
    cancel: &AtomicBool,
    store: &mut IndexStore,
    dir_lookup: &mut HashMap<String, u32>,
) -> Result<(), String> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_DIRECTORY, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::Ioctl::{FSCTL_ENUM_USN_DATA, MFT_ENUM_DATA_V0, USN_RECORD_V2};
    use windows::Win32::System::IO::DeviceIoControl;

    let volume_path = format!("\\\\.\\{}:", drive_letter);
    let mut wide: Vec<u16> = volume_path.encode_utf16().collect();
    wide.push(0);

    let handle: HANDLE = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            0x8000_0000,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            Default::default(),
            None,
        )
    }
    .map_err(|e| format!("Cannot open volume {}: {}", volume_path, e))?;

    struct RawNode {
        parent_frn: u64,
        name: String,
        is_dir: bool,
        timestamp: i64,
    }

    let mut nodes: HashMap<u64, RawNode> = HashMap::with_capacity(250_000);
    let mut med = MFT_ENUM_DATA_V0 {
        StartFileReferenceNumber: 0,
        LowUsn: 0,
        HighUsn: i64::MAX,
    };
    let mut buffer = vec![0u8; 256 * 1024];
    let mut bytes_returned: u32 = 0;

    loop {
        if cancel.load(Ordering::Relaxed) {
            unsafe {
                let _ = CloseHandle(handle);
            }
            return Err("Cancelled".into());
        }

        let ok = unsafe {
            DeviceIoControl(
                handle,
                FSCTL_ENUM_USN_DATA,
                Some(&med as *const MFT_ENUM_DATA_V0 as *const _),
                std::mem::size_of::<MFT_ENUM_DATA_V0>() as u32,
                Some(buffer.as_mut_ptr() as *mut _),
                buffer.len() as u32,
                Some(&mut bytes_returned),
                None,
            )
        };

        if ok.is_err() || bytes_returned <= 8 {
            break;
        }

        let next_frn = i64::from_le_bytes(buffer[0..8].try_into().unwrap());
        let mut offset = 8usize;
        let limit = bytes_returned as usize;

        while offset + std::mem::size_of::<USN_RECORD_V2>() <= limit {
            let rec = unsafe { &*(buffer.as_ptr().add(offset) as *const USN_RECORD_V2) };
            let rec_len = rec.RecordLength as usize;
            if rec_len == 0 || offset + rec_len > limit {
                break;
            }
            if rec.MajorVersion == 2 {
                let name_offset = offset + rec.FileNameOffset as usize;
                let name_bytes = rec.FileNameLength as usize;
                if name_offset + name_bytes <= limit && name_bytes >= 2 {
                    let utf16_slice = unsafe {
                        std::slice::from_raw_parts(
                            buffer.as_ptr().add(name_offset) as *const u16,
                            name_bytes / 2,
                        )
                    };
                    let name = OsString::from_wide(utf16_slice)
                        .to_string_lossy()
                        .into_owned();
                    if !name.is_empty() && !name.starts_with('$') {
                        let frn = rec.FileReferenceNumber & 0x0000_FFFF_FFFF_FFFF;
                        let parent_frn = rec.ParentFileReferenceNumber & 0x0000_FFFF_FFFF_FFFF;
                        let is_dir = (rec.FileAttributes & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
                        let unix_ts = (rec.TimeStamp / 10_000_000) - 11_644_473_600;
                        nodes.insert(
                            frn,
                            RawNode {
                                parent_frn,
                                name,
                                is_dir,
                                timestamp: unix_ts.max(0),
                            },
                        );
                    }
                }
            }
            offset += rec_len;
        }

        med.StartFileReferenceNumber = next_frn as u64;
    }

    unsafe {
        let _ = CloseHandle(handle);
    }

    if nodes.is_empty() {
        return Err("Empty MFT result".into());
    }

    let drive_root = format!("{}:\\", drive_letter);
    let mut dir_cache: HashMap<u64, String> = HashMap::with_capacity(nodes.len() / 8);
    dir_cache.insert(5, drive_root.clone());

    fn resolve_dir(
        frn: u64,
        nodes: &HashMap<u64, RawNode>,
        cache: &mut HashMap<u64, String>,
        drive_root: &str,
        depth: u8,
    ) -> String {
        if let Some(p) = cache.get(&frn) {
            return p.clone();
        }
        if depth > 64 {
            return drive_root.to_string();
        }
        if let Some(node) = nodes.get(&frn) {
            if node.parent_frn == frn || node.parent_frn == 5 {
                let path = format!("{}{}", drive_root, node.name);
                cache.insert(frn, path.clone());
                return path;
            }
            let parent = resolve_dir(node.parent_frn, nodes, cache, drive_root, depth + 1);
            let path = if parent.ends_with('\\') {
                format!("{}{}", parent, node.name)
            } else {
                format!("{}\\{}", parent, node.name)
            };
            cache.insert(frn, path.clone());
            path
        } else {
            drive_root.to_string()
        }
    }

    let excl_lower: Vec<String> = exclusions.iter().map(|s| s.to_lowercase()).collect();
    let keys: Vec<u64> = nodes.keys().copied().collect();
    store.owned_mut().entries.reserve(keys.len());

    for frn in keys {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".into());
        }
        let node = &nodes[&frn];
        let dir = resolve_dir(node.parent_frn, &nodes, &mut dir_cache, &drive_root, 0);
        let dir_lower = dir.to_lowercase();
        if excl_lower.iter().any(|ex| dir_lower.contains(ex)) {
            continue;
        }
        let dir_idx = store.intern_dir(&dir, dir_lookup);
        store.push_raw(&node.name, dir_idx, 0, node.timestamp, node.is_dir);
    }

    // Hydrate real byte sizes & exact timestamps in parallel at the directory level
    // (1 `read_dir` packet per folder returns ALL file sizes inside it — far faster than per-file stat!)
    hydrate_mft_file_sizes(store, cancel);

    Ok(())
}

/// Populates real `size` and `modified` fields on indexed MFT file entries by reading
/// directory listings in parallel via `rayon`. Safe to cancel at any time.
#[cfg(windows)]
fn hydrate_mft_file_sizes(store: &mut IndexStore, cancel: &AtomicBool) {
    use rayon::prelude::*;
    use std::time::UNIX_EPOCH;

    let d = store.owned_mut();
    if d.entries.is_empty() || d.dir_spans.is_empty() {
        return;
    }

    // Group file entry indices by `dir_idx`
    let num_dirs = d.dir_spans.len();
    let mut dir_to_entries: Vec<Vec<usize>> = vec![Vec::new(); num_dirs];
    for (idx, e) in d.entries.iter().enumerate() {
        if !e.is_dir() && (e.dir_idx as usize) < num_dirs {
            dir_to_entries[e.dir_idx as usize].push(idx);
        }
    }

    let name_arena = &d.name_arena;
    let dir_arena = &d.dir_arena;
    let dir_spans = &d.dir_spans;
    let entries = &d.entries;

    // Collect (entry_idx, real_size, real_modified) updates in parallel across directories
    let updates: Vec<(usize, u64, i64)> = dir_to_entries
        .par_iter()
        .enumerate()
        .filter(|(_, list)| !list.is_empty())
        .flat_map_iter(|(di, list)| {
            if cancel.load(Ordering::Relaxed) {
                return Vec::new();
            }
            let sp = dir_spans[di];
            let dir_path = &dir_arena[sp.off as usize..(sp.off as usize + sp.len as usize)];
            let Ok(rd) = std::fs::read_dir(dir_path) else {
                return Vec::new();
            };
            // Build quick lowercase filename -> entry_idx map for this folder
            let mut local_map: HashMap<String, usize> = HashMap::with_capacity(list.len());
            for &ei in list {
                let e = &entries[ei];
                let nm = &name_arena[e.name_off as usize..(e.name_off as usize + e.name_len as usize)];
                local_map.insert(nm.to_lowercase(), ei);
            }
            let mut out = Vec::with_capacity(list.len());
            for dent in rd.flatten() {
                let fname = dent.file_name().to_string_lossy().to_lowercase();
                if let Some(&ei) = local_map.get(&fname) {
                    if let Ok(meta) = dent.metadata() {
                        if meta.is_file() {
                            let sz = meta.len();
                            let ts = meta
                                .modified()
                                .ok()
                                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                                .map(|d| d.as_secs() as i64)
                                .unwrap_or(0);
                            out.push((ei, sz, ts));
                        }
                    }
                }
            }
            out
        })
        .collect();

    for (ei, sz, ts) in updates {
        d.entries[ei].size = sz;
        if ts > 0 {
            d.entries[ei].modified = ts;
        }
    }
}

#[cfg(not(windows))]
pub fn scan_ntfs_mft(
    _drive_letter: char,
    _exclusions: &[String],
    _cancel: &AtomicBool,
    _store: &mut IndexStore,
    _dir_lookup: &mut HashMap<String, u32>,
) -> Result<(), String> {
    Err("NTFS MFT only supported on Windows".into())
}
