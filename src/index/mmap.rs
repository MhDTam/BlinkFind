use crate::config::AppConfig;
use crate::index::{DirSpan, FileEntry, OwnedStoreData};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 8] = b"BLKFND04";
const HEADER_SIZE: usize = 64;

pub fn mmap_path() -> PathBuf {
    AppConfig::cache_dir().join("index_v4.bin")
}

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

/// Atomically writes an owned `IndexStore` snapshot into a flat, 8-byte aligned
/// read-only memory-mappable binary file (`index_v4.bin`).
pub fn save_mmap(data: &OwnedStoreData) -> std::io::Result<PathBuf> {
    let path = mmap_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("bin.tmp");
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
    let entry_bytes_len = data.entries.len() * std::mem::size_of::<FileEntry>();
    let entry_bytes = unsafe {
        std::slice::from_raw_parts(data.entries.as_ptr() as *const u8, entry_bytes_len)
    };
    w.write_all(entry_bytes)?;
    write_pad(&mut w, align8(entry_bytes_len) - entry_bytes_len)?;

    // Section 2: dir_spans (`DirSpan` is `#[repr(C)]`, 8 bytes each)
    let span_bytes_len = data.dir_spans.len() * std::mem::size_of::<DirSpan>();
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
    // so callers can also write to a versioned path or unlink old mapping first).
    if std::fs::rename(&tmp, &path).is_err() {
        let alt = AppConfig::cache_dir().join(format!(
            "index_v4_{}.bin",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        ));
        std::fs::rename(&tmp, &alt)?;
        return Ok(alt);
    }
    Ok(path)
}

#[derive(Debug)]
pub struct MmapStore {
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
    }
}

impl MmapStore {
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
/// read-only `index_v4_<ts>.bin` using < 1 MB RAM (NEVER clones the 200 MB index into heap!).
pub fn apply_delta_streaming(
    base: &MmapStore,
    creates: &[(String, String, u64, i64, bool)], // (dir, name, size, modified, is_dir)
    removes: &[(String, String)],                 // (dir, name)
) -> std::io::Result<PathBuf> {
    use crate::index::FileKind;
    use std::collections::HashMap;

    let path = AppConfig::cache_dir().join(format!(
        "index_v4_{}.bin",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    ));
    let tmp = path.with_extension("bin.tmp");
    let file = File::create(&tmp)?;
    let mut w = BufWriter::with_capacity(512 * 1024, file);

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

    let total_entries = (kept_count + extra_entries.len()) as u64;
    let total_spans = (base_spans.len() + extra_spans.len()) as u64;
    let total_name_len = (base_names.len() + extra_name_bytes.len()) as u64;
    let total_dir_len = (base_dirs.len() + extra_dir_bytes.len()) as u64;

    w.write_all(MAGIC)?;
    w.write_all(&total_entries.to_le_bytes())?;
    w.write_all(&total_spans.to_le_bytes())?;
    w.write_all(&total_name_len.to_le_bytes())?;
    w.write_all(&total_dir_len.to_le_bytes())?;
    w.write_all(&[0u8; 24])?;

    // Stream entries straight from mmap -> BufWriter!
    let esz = std::mem::size_of::<FileEntry>();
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
    let total_entry_bytes = (kept_count + extra_entries.len()) * esz;
    write_pad(&mut w, align8(total_entry_bytes) - total_entry_bytes)?;

    // Stream dir_spans
    let ssz = std::mem::size_of::<DirSpan>();
    let base_span_raw = unsafe {
        std::slice::from_raw_parts(base_spans.as_ptr() as *const u8, base_spans.len() * ssz)
    };
    w.write_all(base_span_raw)?;
    let extra_span_raw = unsafe {
        std::slice::from_raw_parts(extra_spans.as_ptr() as *const u8, extra_spans.len() * ssz)
    };
    w.write_all(extra_span_raw)?;
    let total_span_bytes = (base_spans.len() + extra_spans.len()) * ssz;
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
    Ok(path)
}

/// Loads the newest valid `index_v4*.bin` file in cache dir and prunes obsolete older siblings.
pub fn load_latest_mmap() -> Option<MmapStore> {
    let dir = AppConfig::cache_dir();
    let mut cands: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name == "index_v4.bin" || (name.starts_with("index_v4_") && name.ends_with(".bin")) {
                let m = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                cands.push((m, p));
            }
        }
    }
    cands.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    let mut loaded: Option<MmapStore> = None;
    for (_, p) in &cands {
        if loaded.is_none() {
            loaded = MmapStore::load(p);
        } else {
            let _ = std::fs::remove_file(p); // best-effort cleanup of older mapped file
        }
    }
    loaded
}
