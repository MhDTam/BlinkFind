use crate::config::AppConfig;
use crate::index::{DirSpan, FileEntry, OwnedStoreData};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const MAGIC: &[u8; 8] = b"BLKFND04";
const HEADER_SIZE: usize = 64;
/// Minimum extra free disk headroom required before writing a full index snapshot (512 MiB).
const MIN_FREE_DISK_MARGIN_BYTES: u64 = 512 * 1024 * 1024;
/// Hard ceiling on simultaneously retained `index_v4*.bin` files in the cache directory.
/// One active file + at most one superseded file still being drained by the UI.
const MAX_SIMULTANEOUS_CACHE_FILES: usize = 2;

static SNAPSHOT_SEQ: AtomicU64 = AtomicU64::new(1);

#[inline]
fn align8(n: usize) -> usize {
    (n + 7) & !7
}

fn write_pad(w: &mut BufWriter<File>, count: usize) -> std::io::Result<()> {
    if count > 0 {
        const ZEROS: [u8; 8] = [0u8; 8];
        w.write_all(&ZEROS[..count])?;
    }
    Ok(())
}

/// RAII guard that deletes a temporary `.bin.tmp` file if the write or rename fails.
/// Declare this BEFORE opening the `File` so the handle is dropped and closed first on Windows.
struct TempFileGuard {
    path: Option<PathBuf>,
}

impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(p) = self.path.take() {
            let _ = std::fs::remove_file(p);
        }
    }
}

pub(crate) fn is_index_bin_name(name: &str) -> bool {
    name == "index_v4.bin" || (name.starts_with("index_v4_") && name.ends_with(".bin"))
}

pub(crate) fn is_index_tmp_name(name: &str) -> bool {
    name == "index_v4.bin.tmp" || (name.starts_with("index_v4_") && name.ends_with(".bin.tmp"))
}

fn parse_snapshot_sort_key(name: &str) -> (u128, u64) {
    let Some(rest) = name.strip_prefix("index_v4_").and_then(|s| s.strip_suffix(".bin")) else {
        return (0, 0);
    };
    if let Some((ms_str, seq_str)) = rest.split_once('_') {
        (
            ms_str.parse::<u128>().unwrap_or(0),
            seq_str.parse::<u64>().unwrap_or(0),
        )
    } else {
        (rest.parse::<u128>().unwrap_or(0), 0)
    }
}

fn next_versioned_bin_path(dir: &Path) -> PathBuf {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let seq = SNAPSHOT_SEQ.fetch_add(1, Ordering::Relaxed);
    dir.join(format!("index_v4_{}_{}.bin", ms, seq))
}

#[cfg(windows)]
fn available_disk_bytes(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let mut wide: Vec<u16> = dir.as_os_str().encode_wide().collect();
    wide.push(0);
    let mut free_avail: u64 = 0;
    let res = unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(wide.as_ptr()),
            Some(&mut free_avail),
            None,
            None,
        )
    };
    if res.is_ok() {
        Some(free_avail)
    } else {
        None
    }
}

#[cfg(not(windows))]
fn available_disk_bytes(_dir: &Path) -> Option<u64> {
    None
}

fn ensure_sufficient_disk_space(dir: &Path, needed_bytes: u64) -> std::io::Result<()> {
    if let Some(avail) = available_disk_bytes(dir) {
        let required = needed_bytes
            .saturating_mul(2)
            .max(needed_bytes.saturating_add(MIN_FREE_DISK_MARGIN_BYTES));
        if avail < required {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Other,
                format!(
                    "Insufficient free disk space for index snapshot (need {} bytes, available {} bytes)",
                    required, avail
                ),
            ));
        }
    }
    Ok(())
}

/// Removes stale `index_v4*.bin` files (other than `keep`) and any orphaned `index_v4*.bin.tmp` files.
/// Files currently mapped by another handle on Windows are skipped harmlessly until unmapped.
pub fn prune_stale_cache_files(keep: Option<&Path>) {
    prune_stale_cache_files_in_dir(&AppConfig::cache_dir(), keep);
}

pub(crate) fn prune_stale_cache_files_in_dir(dir: &Path, keep: Option<&Path>) {
    let keep_name = keep.and_then(|p| p.file_name()).and_then(|n| n.to_str());
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if is_index_tmp_name(name) {
            let _ = std::fs::remove_file(&p);
        } else if is_index_bin_name(name) && Some(name) != keep_name {
            let _ = std::fs::remove_file(&p);
        }
    }
}

pub(crate) fn count_cache_bins_in_dir(dir: &Path) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    rd.flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .map(is_index_bin_name)
                .unwrap_or(false)
        })
        .count()
}

/// Atomically writes an owned `IndexStore` snapshot into a flat, 8-byte aligned
/// read-only memory-mappable binary file (`index_v4.bin`).
pub fn save_mmap(data: &OwnedStoreData) -> std::io::Result<PathBuf> {
    save_mmap_in_dir(&AppConfig::cache_dir(), data)
}

pub(crate) fn save_mmap_in_dir(dir: &Path, data: &OwnedStoreData) -> std::io::Result<PathBuf> {
    let _ = std::fs::create_dir_all(dir);
    let path = dir.join("index_v4.bin");

    let entry_bytes_len = data.entries.len() * std::mem::size_of::<FileEntry>();
    let span_bytes_len = data.dir_spans.len() * std::mem::size_of::<DirSpan>();
    let estimated_size = (HEADER_SIZE
        + align8(entry_bytes_len)
        + align8(span_bytes_len)
        + align8(data.name_arena.len())
        + align8(data.dir_arena.len())) as u64;
    ensure_sufficient_disk_space(dir, estimated_size)?;

    let tmp = dir.join(format!(
        "index_v4_{}.bin.tmp",
        SNAPSHOT_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let mut tmp_guard = TempFileGuard::new(tmp.clone());
    let file = File::create(&tmp)?;
    let mut w = BufWriter::with_capacity(512 * 1024, file);

    let entries_count = data.entries.len() as u64;
    let dir_spans_count = data.dir_spans.len() as u64;
    let name_len = data.name_arena.len() as u64;
    let dir_len = data.dir_arena.len() as u64;

    w.write_all(MAGIC)?;
    w.write_all(&entries_count.to_le_bytes())?;
    w.write_all(&dir_spans_count.to_le_bytes())?;
    w.write_all(&name_len.to_le_bytes())?;
    w.write_all(&dir_len.to_le_bytes())?;
    w.write_all(&[0u8; 24])?; // reserved -> 64 bytes total

    // Section 1: entries (`FileEntry` is `#[repr(C)]`, naturally 8-byte aligned)
    let entry_bytes = unsafe {
        std::slice::from_raw_parts(data.entries.as_ptr() as *const u8, entry_bytes_len)
    };
    w.write_all(entry_bytes)?;
    write_pad(&mut w, align8(entry_bytes_len) - entry_bytes_len)?;

    // Section 2: dir_spans (`DirSpan` is `#[repr(C)]`, 8 bytes each)
    let span_bytes = unsafe {
        std::slice::from_raw_parts(data.dir_spans.as_ptr() as *const u8, span_bytes_len)
    };
    w.write_all(span_bytes)?;
    write_pad(&mut w, align8(span_bytes_len) - span_bytes_len)?;

    // Section 3: name_arena UTF-8 bytes
    w.write_all(data.name_arena.as_bytes())?;
    write_pad(&mut w, align8(data.name_arena.len()) - data.name_arena.len())?;

    // Section 4: dir_arena UTF-8 bytes
    w.write_all(data.dir_arena.as_bytes())?;
    write_pad(&mut w, align8(data.dir_arena.len()) - data.dir_arena.len())?;

    w.flush()?;
    drop(w);
    // Replace existing file atomically (on Windows rename fails if destination is currently mapped by us,
    // so fall back to a versioned filename and prune any unmapped older files).
    let final_path = if std::fs::rename(&tmp, &path).is_ok() {
        path
    } else {
        let alt = next_versioned_bin_path(dir);
        std::fs::rename(&tmp, &alt)?;
        alt
    };
    tmp_guard.disarm();
    prune_stale_cache_files_in_dir(dir, Some(&final_path));
    Ok(final_path)
}

#[derive(Debug)]
pub struct MmapStore {
    path: PathBuf,
    delete_on_drop: AtomicBool,
    #[cfg(windows)]
    view: *const u8,
    #[cfg(windows)]
    map_handle: windows::Win32::Foundation::HANDLE,
    #[cfg(windows)]
    file_handle: windows::Win32::Foundation::HANDLE,
    #[cfg(not(windows))]
    backing: Vec<u8>,
    #[cfg(not(windows))]
    view: *const u8,
    entries_off: usize,
    entries_count: usize,
    spans_off: usize,
    spans_count: usize,
    name_off: usize,
    name_len: usize,
    dir_off: usize,
    dir_len: usize,
}

unsafe impl Send for MmapStore {}
unsafe impl Sync for MmapStore {}

impl Drop for MmapStore {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            use windows::Win32::Foundation::CloseHandle;
            use windows::Win32::System::Memory::{UnmapViewOfFile, MEMORY_MAPPED_VIEW_ADDRESS};
            if !self.view.is_null() {
                let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                    Value: self.view as *mut _,
                });
            }
            if !self.map_handle.is_invalid() && !self.map_handle.0.is_null() {
                let _ = CloseHandle(self.map_handle);
            }
            if !self.file_handle.is_invalid() && !self.file_handle.0.is_null() {
                let _ = CloseHandle(self.file_handle);
            }
        }
        // Now that the view, mapping, and file handles are all closed, delete the superseded snapshot.
        if self.delete_on_drop.load(Ordering::Acquire) && !self.path.as_os_str().is_empty() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

impl MmapStore {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Marks this snapshot to be automatically deleted once the last `Arc<MmapStore>` is dropped
    /// and its Windows file mapping handles are closed.
    pub fn mark_delete_on_drop(&self) {
        self.delete_on_drop.store(true, Ordering::Release);
    }

    pub fn load(path: &Path) -> Option<Self> {
        let file_len = std::fs::metadata(path).ok()?.len() as usize;
        if file_len < HEADER_SIZE {
            return None;
        }

        #[cfg(windows)]
        let (view, map_handle, file_handle) = {
            use std::os::windows::ffi::OsStrExt;
            use windows::core::PCWSTR;
            use windows::Win32::Foundation::INVALID_HANDLE_VALUE;
            use windows::Win32::Storage::FileSystem::{
                CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_DELETE, FILE_SHARE_READ,
                FILE_SHARE_WRITE, OPEN_EXISTING,
            };
            use windows::Win32::System::Memory::{
                CreateFileMappingW, MapViewOfFile, FILE_MAP_READ, PAGE_READONLY,
            };

            let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
            wide.push(0);
            let file_handle = unsafe {
                CreateFileW(
                    PCWSTR(wide.as_ptr()),
                    0x80000000u32, // GENERIC_READ
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    None,
                    OPEN_EXISTING,
                    FILE_ATTRIBUTE_NORMAL,
                    windows::Win32::Foundation::HANDLE::default(),
                )
            }
            .ok()?;
            if file_handle == INVALID_HANDLE_VALUE {
                return None;
            }
            let map_handle = unsafe {
                CreateFileMappingW(
                    file_handle,
                    None,
                    PAGE_READONLY,
                    0,
                    0,
                    PCWSTR::null(),
                )
            }
            .ok()?;
            if map_handle.is_invalid() || map_handle.0.is_null() {
                unsafe {
                    let _ = windows::Win32::Foundation::CloseHandle(file_handle);
                }
                return None;
            }
            let mapped = unsafe { MapViewOfFile(map_handle, FILE_MAP_READ, 0, 0, 0) };
            if mapped.Value.is_null() {
                unsafe {
                    let _ = windows::Win32::Foundation::CloseHandle(map_handle);
                    let _ = windows::Win32::Foundation::CloseHandle(file_handle);
                }
                return None;
            }
            (mapped.Value as *const u8, map_handle, file_handle)
        };

        #[cfg(not(windows))]
        let backing = std::fs::read(path).ok()?;
        #[cfg(not(windows))]
        let view = backing.as_ptr();

        let bytes = unsafe { std::slice::from_raw_parts(view, file_len) };
        if &bytes[0..8] != MAGIC {
            #[cfg(windows)]
            {
                let tmp = Self {
                    path: PathBuf::new(),
                    delete_on_drop: AtomicBool::new(false),
                    view,
                    map_handle,
                    file_handle,
                    entries_off: 0,
                    entries_count: 0,
                    spans_off: 0,
                    spans_count: 0,
                    name_off: 0,
                    name_len: 0,
                    dir_off: 0,
                    dir_len: 0,
                };
                drop(tmp);
            }
            return None;
        }
        let read_u64 = |off: usize| -> u64 {
            u64::from_le_bytes(bytes[off..off + 8].try_into().unwrap_or([0; 8]))
        };
        let entries_count = read_u64(8) as usize;
        let spans_count = read_u64(16) as usize;
        let name_len = read_u64(24) as usize;
        let dir_len = read_u64(32) as usize;

        let entries_off = HEADER_SIZE;
        let entries_bytes = entries_count.checked_mul(std::mem::size_of::<FileEntry>())?;
        let spans_off = entries_off.checked_add(align8(entries_bytes))?;
        let spans_bytes = spans_count.checked_mul(std::mem::size_of::<DirSpan>())?;
        let name_off = spans_off.checked_add(align8(spans_bytes))?;
        let dir_off = name_off.checked_add(align8(name_len))?;
        let total_needed = dir_off.checked_add(dir_len)?;
        if total_needed > file_len {
            #[cfg(windows)]
            {
                let tmp = Self {
                    path: PathBuf::new(),
                    delete_on_drop: AtomicBool::new(false),
                    view,
                    map_handle,
                    file_handle,
                    entries_off: 0,
                    entries_count: 0,
                    spans_off: 0,
                    spans_count: 0,
                    name_off: 0,
                    name_len: 0,
                    dir_off: 0,
                    dir_len: 0,
                };
                drop(tmp);
            }
            return None;
        }

        // Validate UTF-8 arena boundaries once at load? Keep fast O(1) mmap by validating UTF-8 at write time
        // (and checking our written magic). Zero startup page faults!
        Some(Self {
            path: path.to_path_buf(),
            delete_on_drop: AtomicBool::new(false),
            #[cfg(windows)]
            view,
            #[cfg(windows)]
            map_handle,
            #[cfg(windows)]
            file_handle,
            #[cfg(not(windows))]
            backing,
            #[cfg(not(windows))]
            view,
            entries_off,
            entries_count,
            spans_off,
            spans_count,
            name_off,
            name_len,
            dir_off,
            dir_len,
        })
    }

    #[inline]
    pub fn entries(&self) -> &[FileEntry] {
        unsafe {
            std::slice::from_raw_parts(
                self.view.add(self.entries_off) as *const FileEntry,
                self.entries_count,
            )
        }
    }

    #[inline]
    pub fn dir_spans(&self) -> &[DirSpan] {
        unsafe {
            std::slice::from_raw_parts(
                self.view.add(self.spans_off) as *const DirSpan,
                self.spans_count,
            )
        }
    }

    #[inline]
    pub fn name_arena(&self) -> &str {
        unsafe {
            let s = std::slice::from_raw_parts(self.view.add(self.name_off), self.name_len);
            std::str::from_utf8_unchecked(s)
        }
    }

    #[inline]
    pub fn dir_arena(&self) -> &str {
        unsafe {
            let s = std::slice::from_raw_parts(self.view.add(self.dir_off), self.dir_len);
            std::str::from_utf8_unchecked(s)
        }
    }
}

/// Streams an existing `MmapStore` + small batch of creates/removes straight into a new
/// read-only `index_v4_<ts>_<seq>.bin` using < 1 MB RAM (NEVER clones the 200 MB index into heap!).
/// Returns `Ok(None)` without touching disk if the batch produces zero actual changes.
pub fn apply_delta_streaming(
    base: &MmapStore,
    creates: &[(String, String, u64, i64, bool)], // (dir, name, size, modified, is_dir)
    removes: &[(String, String)],                 // (dir, name)
) -> std::io::Result<Option<PathBuf>> {
    apply_delta_streaming_in_dir(&AppConfig::cache_dir(), base, creates, removes)
}

pub(crate) fn apply_delta_streaming_in_dir(
    dir: &Path,
    base: &MmapStore,
    creates: &[(String, String, u64, i64, bool)],
    removes: &[(String, String)],
) -> std::io::Result<Option<PathBuf>> {
    use crate::index::FileKind;
    use std::collections::HashMap;

    let base_entries = base.entries();
    let base_spans = base.dir_spans();
    let base_names = base.name_arena();
    let base_dirs = base.dir_arena();

    // Find dir indices only for the tiny handful of directories touched in this batch (usually 1–20!)
    let mut dir_map: HashMap<&str, u32> = HashMap::with_capacity(creates.len() + removes.len());
    for (di, sp) in base_spans.iter().enumerate() {
        let s = sp.off as usize;
        let en = s + sp.len as usize;
        let d = base_dirs.get(s..en).unwrap_or("");
        if creates.iter().any(|c| c.0.eq_ignore_ascii_case(d))
            || removes.iter().any(|r| r.0.eq_ignore_ascii_case(d))
        {
            dir_map.insert(d, di as u32);
        }
    }

    // Build tiny filter set of (dir_idx, name_lower) to exclude from base entries (replaces removed + overwritten)
    let mut skip_keys: Vec<(u32, String)> = Vec::with_capacity(creates.len() + removes.len());
    for (d, n) in removes {
        if let Some((&_, &di)) = dir_map.iter().find(|(k, _)| k.eq_ignore_ascii_case(d)) {
            skip_keys.push((di, n.to_ascii_lowercase()));
        }
    }
    for (d, n, _, _, _) in creates {
        if let Some((&_, &di)) = dir_map.iter().find(|(k, _)| k.eq_ignore_ascii_case(d)) {
            skip_keys.push((di, n.to_ascii_lowercase()));
        }
    }

    // Prepare tiny delta arena bytes for newly created files & any brand-new directories
    let mut extra_name_bytes: Vec<u8> = Vec::new();
    let mut extra_dir_bytes: Vec<u8> = Vec::new();
    let mut extra_spans: Vec<DirSpan> = Vec::new();
    let mut extra_entries: Vec<FileEntry> = Vec::with_capacity(creates.len());
    let mut new_dir_map: HashMap<String, u32> = HashMap::new();

    for (dir_s, name_s, size, modified, is_dir) in creates {
        if name_s.is_empty() {
            continue;
        }
        let dir_idx = if let Some((&_, &di)) = dir_map.iter().find(|(k, _)| k.eq_ignore_ascii_case(dir_s)) {
            di
        } else {
            let key = dir_s.to_ascii_lowercase();
            if let Some(&di) = new_dir_map.get(&key) {
                di
            } else {
                let di = (base_spans.len() + extra_spans.len()) as u32;
                let off = (base_dirs.len() + extra_dir_bytes.len()) as u32;
                extra_dir_bytes.extend_from_slice(dir_s.as_bytes());
                extra_spans.push(DirSpan {
                    off,
                    len: dir_s.len() as u32,
                });
                new_dir_map.insert(key, di);
                di
            }
        };

        let name_off = (base_names.len() + extra_name_bytes.len()) as u32;
        extra_name_bytes.extend_from_slice(name_s.as_bytes());
        let ext_slice = if *is_dir {
            ""
        } else {
            match name_s.rfind('.') {
                Some(dot) if dot > 0 && dot + 1 < name_s.len() => &name_s[dot + 1..],
                _ => "",
            }
        };
        let ext_len = if ext_slice.len() <= u8::MAX as usize {
            ext_slice.len() as u8
        } else {
            0
        };
        let kind = FileKind::from_ext(ext_slice, *is_dir);
        extra_entries.push(FileEntry {
            name_off,
            name_len: name_s.len().min(u16::MAX as usize) as u16,
            ext_len,
            flags: FileEntry::pack_flags(*is_dir, kind),
            dir_idx,
            size: *size,
            modified: *modified,
        });
    }

    // Count kept entries in one ultra-fast zero-alloc pass if we have skip_keys
    let mut kept_count = base_entries.len();
    let skip_empty = skip_keys.is_empty();
    let should_skip = |e: &FileEntry| -> bool {
        if skip_empty {
            return false;
        }
        let s = e.name_off as usize;
        let en = s + e.name_len as usize;
        let nm = base_names.get(s..en).unwrap_or("");
        skip_keys
            .iter()
            .any(|(di, nl)| *di == e.dir_idx && nm.eq_ignore_ascii_case(nl))
    };
    if !skip_empty {
        kept_count = base_entries.iter().filter(|e| !should_skip(e)).count();
    }

    // If nothing is being added and nothing in the base index matched removals (e.g. transient temp files),
    // skip rewriting a 200 MB file completely!
    if extra_entries.is_empty() && kept_count == base_entries.len() {
        return Ok(None);
    }

    // Sweep any previously unmapped snapshots/tmp files first, then enforce a hard cap on disk usage.
    let _ = std::fs::create_dir_all(dir);
    prune_stale_cache_files_in_dir(dir, Some(base.path()));
    if count_cache_bins_in_dir(dir) >= MAX_SIMULTANEOUS_CACHE_FILES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::WouldBlock,
            "Previous index snapshot is still mapped; deferring new snapshot write",
        ));
    }

    let esz = std::mem::size_of::<FileEntry>();
    let ssz = std::mem::size_of::<DirSpan>();
    let total_entries = (kept_count + extra_entries.len()) as u64;
    let total_spans = (base_spans.len() + extra_spans.len()) as u64;
    let total_name_len = (base_names.len() + extra_name_bytes.len()) as u64;
    let total_dir_len = (base_dirs.len() + extra_dir_bytes.len()) as u64;
    let total_entry_bytes = (kept_count + extra_entries.len()) * esz;
    let total_span_bytes = (base_spans.len() + extra_spans.len()) * ssz;

    let estimated_size = (HEADER_SIZE
        + align8(total_entry_bytes)
        + align8(total_span_bytes)
        + align8(total_name_len as usize)
        + align8(total_dir_len as usize)) as u64;
    ensure_sufficient_disk_space(dir, estimated_size)?;

    let path = next_versioned_bin_path(dir);
    let tmp = path.with_extension("bin.tmp");
    let mut tmp_guard = TempFileGuard::new(tmp.clone());
    let file = File::create(&tmp)?;
    let mut w = BufWriter::with_capacity(512 * 1024, file);

    w.write_all(MAGIC)?;
    w.write_all(&total_entries.to_le_bytes())?;
    w.write_all(&total_spans.to_le_bytes())?;
    w.write_all(&total_name_len.to_le_bytes())?;
    w.write_all(&total_dir_len.to_le_bytes())?;
    w.write_all(&[0u8; 24])?;

    // Stream entries straight from mmap -> BufWriter!
    if skip_empty {
        let raw = unsafe {
            std::slice::from_raw_parts(base_entries.as_ptr() as *const u8, base_entries.len() * esz)
        };
        w.write_all(raw)?;
    } else {
        for e in base_entries {
            if !should_skip(e) {
                let raw = unsafe {
                    std::slice::from_raw_parts(e as *const FileEntry as *const u8, esz)
                };
                w.write_all(raw)?;
            }
        }
    }
    let extra_raw = unsafe {
        std::slice::from_raw_parts(extra_entries.as_ptr() as *const u8, extra_entries.len() * esz)
    };
    w.write_all(extra_raw)?;
    write_pad(&mut w, align8(total_entry_bytes) - total_entry_bytes)?;

    // Stream dir_spans
    let base_span_raw = unsafe {
        std::slice::from_raw_parts(base_spans.as_ptr() as *const u8, base_spans.len() * ssz)
    };
    w.write_all(base_span_raw)?;
    let extra_span_raw = unsafe {
        std::slice::from_raw_parts(extra_spans.as_ptr() as *const u8, extra_spans.len() * ssz)
    };
    w.write_all(extra_span_raw)?;
    write_pad(&mut w, align8(total_span_bytes) - total_span_bytes)?;

    // Stream name_arena
    w.write_all(base_names.as_bytes())?;
    w.write_all(&extra_name_bytes)?;
    write_pad(&mut w, align8(total_name_len as usize) - total_name_len as usize)?;

    // Stream dir_arena
    w.write_all(base_dirs.as_bytes())?;
    w.write_all(&extra_dir_bytes)?;
    write_pad(&mut w, align8(total_dir_len as usize) - total_dir_len as usize)?;

    w.flush()?;
    drop(w);
    std::fs::rename(&tmp, &path)?;
    tmp_guard.disarm();
    Ok(Some(path))
}

/// Loads the newest valid `index_v4*.bin` file in cache dir and prunes obsolete older siblings
/// as well as any orphaned `.bin.tmp` files left behind by interrupted writes.
pub fn load_latest_mmap() -> Option<MmapStore> {
    load_latest_mmap_in_dir(&AppConfig::cache_dir())
}

pub(crate) fn load_latest_mmap_in_dir(dir: &Path) -> Option<MmapStore> {
    let mut cands: Vec<(std::time::SystemTime, (u128, u64), PathBuf)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if is_index_tmp_name(name) {
                let _ = std::fs::remove_file(&p);
            } else if is_index_bin_name(name) {
                let m = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                cands.push((m, parse_snapshot_sort_key(name), p));
            }
        }
    }
    cands.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let mut loaded: Option<MmapStore> = None;
    for (_, _, p) in &cands {
        if loaded.is_none() {
            loaded = MmapStore::load(p);
            if loaded.is_none() {
                let _ = std::fs::remove_file(p); // remove corrupt/truncated bin
            }
        } else {
            let _ = std::fs::remove_file(p); // best-effort cleanup of older mapped file
        }
    }
    loaded
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::IndexStore;
    use std::collections::HashMap;
    use std::sync::Arc;

    struct TestDir(PathBuf);
    impl TestDir {
        fn new(label: &str) -> Self {
            let unique = format!(
                "blinkfind_mmap_test_{}_{}_{}",
                label,
                std::process::id(),
                SNAPSHOT_SEQ.fetch_add(1, Ordering::Relaxed)
            );
            let dir = std::env::temp_dir().join(unique);
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("create temp test dir");
            Self(dir)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn make_sample_data() -> OwnedStoreData {
        let mut store = IndexStore::with_capacity(8, 4);
        let mut lookup = HashMap::new();
        let d1 = store.intern_dir(r"C:\Users\moham\Downloads", &mut lookup);
        store.push_raw("report.pdf", d1, 1024, 1_700_000_000, false);
        store.push_raw("photo.png", d1, 2048, 1_700_000_001, false);
        store.to_owned_data()
    }

    #[test]
    fn temp_file_guard_removes_on_drop_unless_disarmed() {
        let td = TestDir::new("temp_guard");
        let leaked = td.path().join("index_v4_1.bin.tmp");
        {
            let _guard = TempFileGuard::new(leaked.clone());
            std::fs::write(&leaked, b"partial").unwrap();
            assert!(leaked.exists());
        }
        assert!(!leaked.exists(), "undisarmed TempFileGuard must delete temp file");

        let kept = td.path().join("index_v4_2.bin.tmp");
        {
            let mut guard = TempFileGuard::new(kept.clone());
            std::fs::write(&kept, b"complete").unwrap();
            guard.disarm();
        }
        assert!(kept.exists(), "disarmed TempFileGuard must keep file");
    }

    #[test]
    fn superseded_snapshot_is_deleted_when_last_arc_drops() {
        let td = TestDir::new("delete_on_drop");
        let data = make_sample_data();
        let p1 = save_mmap_in_dir(td.path(), &data).expect("save initial mmap");
        let mm1 = Arc::new(MmapStore::load(&p1).expect("load mm1"));

        let creates = vec![(
            r"C:\Users\moham\Downloads".to_string(),
            "new_doc.docx".to_string(),
            4096,
            1_700_000_010,
            false,
        )];
        let p2 = apply_delta_streaming_in_dir(td.path(), &mm1, &creates, &[])
            .expect("apply delta")
            .expect("delta should write new snapshot");
        assert_ne!(p1, p2);
        let mm2 = Arc::new(MmapStore::load(&p2).expect("load mm2"));
        assert_eq!(mm2.entries().len(), 3);

        mm1.mark_delete_on_drop();
        drop(mm1);

        assert!(!p1.exists(), "old snapshot must be removed as soon as its Arc drops");
        assert!(p2.exists(), "new active snapshot must remain");
        assert_eq!(count_cache_bins_in_dir(td.path()), 1);
        drop(mm2);
    }

    #[test]
    fn noop_delta_does_not_create_new_snapshot_file() {
        let td = TestDir::new("noop_delta");
        let data = make_sample_data();
        let p1 = save_mmap_in_dir(td.path(), &data).expect("save initial mmap");
        let mm1 = MmapStore::load(&p1).expect("load mm1");

        let removes = vec![(r"C:\Temp".to_string(), "short_lived.tmp".to_string())];
        let res = apply_delta_streaming_in_dir(td.path(), &mm1, &[], &removes)
            .expect("noop delta should succeed");
        assert!(res.is_none(), "removing non-existent file must not rewrite mmap");
        assert_eq!(count_cache_bins_in_dir(td.path()), 1);
    }

    #[test]
    fn hard_cap_blocks_third_simultaneous_snapshot_when_old_file_is_locked() {
        let td = TestDir::new("hard_cap");
        let data = make_sample_data();
        let p1 = save_mmap_in_dir(td.path(), &data).expect("save p1");
        let mm1 = Arc::new(MmapStore::load(&p1).expect("load mm1"));

        let c1 = vec![(
            r"C:\Users\moham\Downloads".to_string(),
            "one.txt".to_string(),
            10,
            1_700_000_002,
            false,
        )];
        let p2 = apply_delta_streaming_in_dir(td.path(), &mm1, &c1, &[])
            .expect("first delta")
            .expect("p2 created");
        let mm2 = Arc::new(MmapStore::load(&p2).expect("load mm2"));
        assert_eq!(count_cache_bins_in_dir(td.path()), 2);

        // Hold an undeletable lock on p1 (without FILE_SHARE_DELETE on Windows) so prune cannot remove it
        #[cfg(windows)]
        let lock_handle = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0x0000_0001 | 0x0000_0002) // FILE_SHARE_READ | FILE_SHARE_WRITE (no DELETE)
                .open(&p1)
                .expect("lock p1 against deletion")
        };

        let c2 = vec![(
            r"C:\Users\moham\Downloads".to_string(),
            "two.txt".to_string(),
            20,
            1_700_000_003,
            false,
        )];

        #[cfg(windows)]
        {
            let err = apply_delta_streaming_in_dir(td.path(), &mm2, &c2, &[])
                .expect_err("must refuse writing a 3rd simultaneous bin while 2 remain locked");
            assert_eq!(err.kind(), std::io::ErrorKind::WouldBlock);
            assert_eq!(count_cache_bins_in_dir(td.path()), 2);
            drop(lock_handle);
        }

        // Once unlocked and mm1 is marked & dropped, p1 is deleted and delta #2 succeeds cleanly
        mm1.mark_delete_on_drop();
        drop(mm1);
        assert_eq!(count_cache_bins_in_dir(td.path()), 1);

        let p3 = apply_delta_streaming_in_dir(td.path(), &mm2, &c2, &[])
            .expect("delta after cleanup")
            .expect("p3 created");
        let mm3 = Arc::new(MmapStore::load(&p3).expect("load mm3"));
        mm2.mark_delete_on_drop();
        drop(mm2);
        assert_eq!(count_cache_bins_in_dir(td.path()), 1);
        assert_eq!(mm3.entries().len(), 4);
    }

    #[test]
    fn load_latest_mmap_cleans_stale_bins_corrupt_bins_and_tmp_files() {
        let td = TestDir::new("startup_cleanup");
        let data = make_sample_data();
        let p1 = save_mmap_in_dir(td.path(), &data).expect("save p1");
        let mm1 = MmapStore::load(&p1).expect("load p1");

        let c1 = vec![(
            r"C:\Users\moham\Downloads".to_string(),
            "latest.pdf".to_string(),
            999,
            1_700_000_099,
            false,
        )];
        let p2 = apply_delta_streaming_in_dir(td.path(), &mm1, &c1, &[])
            .expect("apply delta")
            .expect("p2 created");
        drop(mm1);

        // Plant orphaned .bin.tmp files and a corrupt newer-looking .bin file
        let tmp1 = td.path().join("index_v4.bin.tmp");
        let tmp2 = td.path().join("index_v4_1798638001144.bin.tmp");
        let corrupt = td.path().join("index_v4_9999999999999_999.bin");
        std::fs::write(&tmp1, b"junk").unwrap();
        std::fs::write(&tmp2, b"junk2").unwrap();
        std::fs::write(&corrupt, b"BADMAGIC123456789012345678901234567890123456789012345678901234567890").unwrap();

        let loaded = load_latest_mmap_in_dir(td.path()).expect("must load latest valid snapshot");
        assert_eq!(loaded.path(), p2.as_path());
        assert_eq!(loaded.entries().len(), 3);
        assert!(!p1.exists(), "older valid snapshot must be pruned on startup");
        assert!(!tmp1.exists(), "orphaned index_v4.bin.tmp must be pruned");
        assert!(!tmp2.exists(), "orphaned versioned .bin.tmp must be pruned");
        assert!(!corrupt.exists(), "corrupt snapshot must be pruned");
        assert_eq!(count_cache_bins_in_dir(td.path()), 1);
    }
}
