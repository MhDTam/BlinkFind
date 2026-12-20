use crate::index::{compute_kind_counts, IndexMode, IndexStore, IndexUpdate};
use crossbeam_channel::Sender;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Attempts to attach a zero-overhead real-time NTFS USN Change Journal monitor on local drives.
/// Returns `true` if USN monitoring ran until cancelled; returns `false` immediately if the process
/// does not have volume-handle permissions (so the caller falls back smoothly to `notify`).
#[cfg(windows)]
pub fn try_run_usn_watcher(
    drives: &[String],
    exclusions: &[String],
    cancel: Arc<AtomicBool>,
    initial_store: Arc<IndexStore>,
    mode: IndexMode,
    tx: Sender<IndexUpdate>,
) -> bool {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FileIdType, GetFinalPathNameByHandleW, OpenFileById, FILE_ATTRIBUTE_DIRECTORY,
        FILE_FLAGS_AND_ATTRIBUTES, FILE_ID_DESCRIPTOR, FILE_ID_DESCRIPTOR_0,
        FILE_NAME_NORMALIZED, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::Ioctl::{
        FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_USN_JOURNAL, READ_USN_JOURNAL_DATA_V0,
        USN_JOURNAL_DATA_V0, USN_REASON_FILE_CREATE, USN_REASON_FILE_DELETE,
        USN_REASON_RENAME_NEW_NAME, USN_REASON_RENAME_OLD_NAME, USN_RECORD_V2,
    };
    use windows::Win32::System::IO::DeviceIoControl;

    struct VolState {
        letter: char,
        handle: HANDLE,
        journal_id: u64,
        next_usn: i64,
        frn_dir_cache: HashMap<u64, String>,
    }

    fn resolve_frn_dir(v: &mut VolState, parent_frn: u64) -> String {
        let frn = parent_frn & 0x0000_FFFF_FFFF_FFFF;
        if let Some(cached) = v.frn_dir_cache.get(&frn) {
            return cached.clone();
        }
        let desc = FILE_ID_DESCRIPTOR {
            dwSize: std::mem::size_of::<FILE_ID_DESCRIPTOR>() as u32,
            Type: FileIdType,
            Anonymous: FILE_ID_DESCRIPTOR_0 { FileId: frn as i64 },
        };
        let resolved = unsafe {
            let Ok(h) = OpenFileById(
                v.handle,
                &desc,
                0, // metadata-only access
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                FILE_FLAGS_AND_ATTRIBUTES(0),
            ) else {
                return format!("{}:\\", v.letter);
            };
            let mut pbuf = vec![0u16; 520];
            let len = GetFinalPathNameByHandleW(h, &mut pbuf, FILE_NAME_NORMALIZED) as usize;
            let _ = CloseHandle(h);
            if len == 0 || len >= pbuf.len() {
                format!("{}:\\", v.letter)
            } else {
                let s = OsString::from_wide(&pbuf[..len])
                    .to_string_lossy()
                    .into_owned();
                s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
            }
        };
        if v.frn_dir_cache.len() > 20_000 {
            v.frn_dir_cache.clear();
        }
        v.frn_dir_cache.insert(frn, resolved.clone());
        resolved
    }

    let mut vols: Vec<VolState> = Vec::new();
    for drv in drives {
        let Some(letter) = drv.chars().next().filter(|c| c.is_ascii_alphabetic()) else {
            continue;
        };
        let letter = letter.to_ascii_uppercase();
        let vol_str = format!(r"\\.\{}:", letter);
        let mut wide: Vec<u16> = vol_str.encode_utf16().collect();
        wide.push(0);

        let handle = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                0x80000000u32, // GENERIC_READ
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                HANDLE::default(),
            )
        };
        let Ok(handle) = handle else {
            continue;
        };
        if handle == INVALID_HANDLE_VALUE {
            continue;
        }

        let mut jdata = USN_JOURNAL_DATA_V0::default();
        let mut bytes_ret = 0u32;
        let ok = unsafe {
            DeviceIoControl(
                handle,
                FSCTL_QUERY_USN_JOURNAL,
                None,
                0,
                Some(&mut jdata as *mut _ as *mut _),
                std::mem::size_of::<USN_JOURNAL_DATA_V0>() as u32,
                Some(&mut bytes_ret),
                None,
            )
        };
        if ok.is_ok() {
            vols.push(VolState {
                letter,
                handle,
                journal_id: jdata.UsnJournalID,
                next_usn: jdata.NextUsn,
                frn_dir_cache: HashMap::new(),
            });
        } else {
            unsafe {
                let _ = CloseHandle(handle);
            }
        }
    }

    if vols.is_empty() {
        return false;
    }

    let excl_lower: Vec<String> = exclusions.iter().map(|s| s.to_lowercase()).collect();
    let mut current_store = initial_store;
    let mut delta_creates: Vec<(String, String, u64, i64, bool)> = Vec::new();
    let mut delta_removes: Vec<(String, String)> = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut last_flush = Instant::now();

    let reason_mask = USN_REASON_FILE_CREATE
        | USN_REASON_FILE_DELETE
        | USN_REASON_RENAME_NEW_NAME
        | USN_REASON_RENAME_OLD_NAME;

    while !cancel.load(Ordering::Relaxed) {
        for v in &mut vols {
            let mut rdata = READ_USN_JOURNAL_DATA_V0 {
                StartUsn: v.next_usn,
                ReasonMask: reason_mask,
                ReturnOnlyOnClose: 0,
                Timeout: 0,
                BytesToWaitFor: 0,
                UsnJournalID: v.journal_id,
            };
            let mut bytes_ret = 0u32;
            let ok = unsafe {
                DeviceIoControl(
                    v.handle,
                    FSCTL_READ_USN_JOURNAL,
                    Some(&mut rdata as *mut _ as *mut _),
                    std::mem::size_of::<READ_USN_JOURNAL_DATA_V0>() as u32,
                    Some(buf.as_mut_ptr() as *mut _),
                    buf.len() as u32,
                    Some(&mut bytes_ret),
                    None,
                )
            };
            if ok.is_err() || (bytes_ret as usize) <= 8 {
                continue;
            }
            let next_usn = i64::from_le_bytes(buf[0..8].try_into().unwrap_or([0; 8]));
            v.next_usn = next_usn;

            let mut offset = 8usize;
            while offset + std::mem::size_of::<USN_RECORD_V2>() <= bytes_ret as usize {
                let rec = unsafe { &*(buf.as_ptr().add(offset) as *const USN_RECORD_V2) };
                let rec_len = rec.RecordLength as usize;
                if rec_len == 0 || offset + rec_len > bytes_ret as usize {
                    break;
                }
                if rec.MajorVersion == 2 && rec.FileNameLength > 0 {
                    let name_start = offset + rec.FileNameOffset as usize;
                    let name_bytes = rec.FileNameLength as usize;
                    if name_start + name_bytes <= bytes_ret as usize {
                        let u16s = unsafe {
                            std::slice::from_raw_parts(
                                buf.as_ptr().add(name_start) as *const u16,
                                name_bytes / 2,
                            )
                        };
                        let name = OsString::from_wide(u16s).to_string_lossy().into_owned();
                        if !name.is_empty() && !name.starts_with('$') {
                            let parent_dir = resolve_frn_dir(v, rec.ParentFileReferenceNumber);
                            let full_path = if parent_dir.ends_with('\\') {
                                format!("{}{}", parent_dir, name)
                            } else {
                                format!("{}\\{}", parent_dir, name)
                            };
                            let lower_full = full_path.to_lowercase();
                            if !excl_lower.iter().any(|ex| lower_full.contains(ex)) {
                                let is_dir =
                                    (rec.FileAttributes & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
                                let unix_ts = ((rec.TimeStamp / 10_000_000) - 11_644_473_600).max(0);

                                if (rec.Reason & (USN_REASON_FILE_DELETE | USN_REASON_RENAME_OLD_NAME))
                                    != 0
                                {
                                    delta_removes.push((parent_dir, name));
                                } else if (rec.Reason
                                    & (USN_REASON_FILE_CREATE | USN_REASON_RENAME_NEW_NAME))
                                    != 0
                                {
                                    let real_size = if is_dir {
                                        0
                                    } else {
                                        std::fs::metadata(&full_path)
                                            .map(|m| m.len())
                                            .unwrap_or(0)
                                    };
                                    delta_creates.push((parent_dir, name, real_size, unix_ts, is_dir));
                                }
                            }
                        }
                    }
                }
                offset += rec_len;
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
                            mode: IndexMode::NtfsMft,
                            drives: drives.to_vec(),
                            indexing: false,
                            status_text: format!("USN Live • {}", mode.badge()),
                            kind_counts: counts,
                        });
                    }
                }
            }
        }

        std::thread::sleep(Duration::from_millis(600));
    }

    for v in vols {
        unsafe {
            let _ = CloseHandle(v.handle);
        }
    }
    true
}

#[cfg(not(windows))]
pub fn try_run_usn_watcher(
    _drives: &[String],
    _exclusions: &[String],
    _cancel: Arc<AtomicBool>,
    _initial_store: Arc<IndexStore>,
    _mode: IndexMode,
    _tx: Sender<IndexUpdate>,
) -> bool {
    false
}
