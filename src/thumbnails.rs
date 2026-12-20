use crossbeam_channel::{Receiver, Sender};
use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use lru::LruCache;
use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::num::NonZeroUsize;
use std::path::Path;
use std::thread;

#[derive(Debug, Clone, Hash, PartialEq, Eq)]
pub struct ThumbKey {
    pub path: String,
    pub size: u32,
}

struct ThumbResult {
    key: ThumbKey,
    image: Option<ColorImage>,
}

/// Asynchronous Windows Shell thumbnail & high-res preview loader.
/// Uses native `IShellItemImageFactory::GetImage` to produce crystal-clear Explorer-grade
/// thumbnails for Images, Videos (MP4/MKV/MOV/AVI), PDFs, Office files, Apps & Folders
/// without ever blocking the UI thread.
pub struct ThumbnailCache {
    tx: Sender<ThumbKey>,
    rx: Receiver<ThumbResult>,
    textures: LruCache<ThumbKey, Option<TextureHandle>>,
    in_flight: HashSet<ThumbKey>,
}

impl ThumbnailCache {
    pub fn new(capacity: usize) -> Self {
        let (req_tx, req_rx) = crossbeam_channel::unbounded::<ThumbKey>();
        let (res_tx, res_rx) = crossbeam_channel::unbounded::<ThumbResult>();

        // Dedicated COM STA worker threads for crisp native Windows thumbnails
        for worker_idx in 0..2 {
            let rx_c = req_rx.clone();
            let tx_c = res_tx.clone();
            thread::Builder::new()
                .name(format!("blinkfind-thumb-{}", worker_idx))
                .spawn(move || {
                    #[cfg(windows)]
                    unsafe {
                        let _ = windows::Win32::System::Com::CoInitializeEx(
                            None,
                            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
                        );
                    }

                    while let Ok(key) = rx_c.recv() {
                        let img = load_thumbnail_or_image(&key.path, key.size);
                        let _ = tx_c.send(ThumbResult { key, image: img });
                    }

                    #[cfg(windows)]
                    unsafe {
                        windows::Win32::System::Com::CoUninitialize();
                    }
                })
                .ok();
        }

        Self {
            tx: req_tx,
            rx: res_rx,
            textures: LruCache::new(NonZeroUsize::new(capacity.max(64)).unwrap()),
            in_flight: HashSet::new(),
        }
    }

    /// Uploads any newly decoded thumbnails onto the GPU. Returns true if repaint is needed.
    pub fn poll(&mut self, ctx: &Context) -> bool {
        let mut updated = false;
        let mut budget = 16;
        while budget > 0 {
            match self.rx.try_recv() {
                Ok(res) => {
                    self.in_flight.remove(&res.key);
                    let handle = res.image.map(|ci| {
                        let name = format!("thumb:{}:{}", res.key.size, res.key.path);
                        ctx.load_texture(name, ci, TextureOptions::LINEAR)
                    });
                    self.textures.put(res.key, handle);
                    updated = true;
                    budget -= 1;
                }
                Err(_) => break,
            }
        }
        updated
    }

    /// Fetches a cached GPU texture or schedules background decoding immediately.
    pub fn get_or_request(&mut self, path: &str, size: u32) -> Option<TextureHandle> {
        let key = ThumbKey {
            path: path.to_string(),
            size,
        };
        if let Some(cached) = self.textures.get(&key) {
            return cached.clone();
        }
        if !self.in_flight.contains(&key) && self.in_flight.len() < 96 {
            self.in_flight.insert(key.clone());
            let _ = self.tx.send(key);
        }
        None
    }
}

fn load_thumbnail_or_image(path: &str, size: u32) -> Option<ColorImage> {
    let p = Path::new(path);
    if !p.exists() {
        return None;
    }

    // For large high-res previews of standard image files, decode directly with `image` crate
    // so photos appear razor-sharp with full aspect ratio!
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if size >= 200
        && matches!(
            ext.as_str(),
            "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "ico"
        )
    {
        if let Ok(meta) = std::fs::metadata(p) {
            if meta.len() <= 25 * 1024 * 1024 {
                if let Ok(dyn_img) = image::open(p) {
                    let resized = dyn_img.thumbnail(size, size).to_rgba8();
                    let (w, h) = resized.dimensions();
                    return Some(ColorImage::from_rgba_unmultiplied(
                        [w as usize, h as usize],
                        resized.as_raw(),
                    ));
                }
            }
        }
    }

    // Native Windows Shell thumbnail (handles MP4, MKV, MOV, AVI videos, HEIC, PDF, Office, EXE, LNK, Folders!)
    #[cfg(windows)]
    {
        if let Some(img) = load_windows_shell_thumbnail(path, size) {
            return Some(img);
        }
    }

    // Fallback direct decode for small image thumbnails
    if matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "ico"
    ) {
        if let Ok(dyn_img) = image::open(p) {
            let resized = dyn_img.thumbnail(size, size).to_rgba8();
            let (w, h) = resized.dimensions();
            return Some(ColorImage::from_rgba_unmultiplied(
                [w as usize, h as usize],
                resized.as_raw(),
            ));
        }
    }

    None
}

#[cfg(windows)]
fn load_windows_shell_thumbnail(path: &str, size: u32) -> Option<ColorImage> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
    };
    use windows::Win32::UI::Shell::{
        IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK,
        SIIGBF_RESIZETOFIT,
    };

    let mut wide: Vec<u16> = path.encode_utf16().collect();
    wide.push(0);

    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;

        let sz = SIZE {
            cx: size as i32,
            cy: size as i32,
        };
        let hbmp = factory
            .GetImage(sz, SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK)
            .ok()?;

        let mut bmp = BITMAP::default();
        let got = GetObjectW(
            HGDIOBJ(hbmp.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bmp as *mut _ as *mut _),
        );
        if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight <= 0 {
            let _ = DeleteObject(HGDIOBJ(hbmp.0));
            return None;
        }

        let w = bmp.bmWidth as usize;
        let h = bmp.bmHeight as usize;
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: bmp.bmWidth,
                biHeight: -bmp.bmHeight, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bgra = vec![0u8; w * h * 4];
        let hdc = CreateCompatibleDC(None);
        let lines = GetDIBits(
            hdc,
            hbmp,
            0,
            h as u32,
            Some(bgra.as_mut_ptr() as *mut _),
            &mut bi,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(hdc);
        let _ = DeleteObject(HGDIOBJ(hbmp.0));

        if lines == 0 {
            return None;
        }

        // Convert BGRA -> RGBA and fix zero-alpha opaque bitmaps (common for video frames!)
        let mut any_nonzero_alpha = false;
        for chunk in bgra.chunks_exact_mut(4) {
            chunk.swap(0, 2); // B <-> R
            if chunk[3] != 0 {
                any_nonzero_alpha = true;
            }
        }
        if !any_nonzero_alpha {
            for chunk in bgra.chunks_exact_mut(4) {
                chunk[3] = 255;
            }
        }

        Some(ColorImage::from_rgba_unmultiplied([w, h], &bgra))
    }
}

/// Reads up to `max_bytes` of UTF-8 text for live code/document preview.
pub fn read_text_preview(path: &str, max_bytes: usize) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let mut buf = vec![0u8; max_bytes];
    let n = f.read(&mut buf).ok()?;
    if n == 0 {
        return Some(String::new());
    }
    let slice = &buf[..n];
    // Skip binary files containing null bytes
    if slice.iter().take(512).any(|&b| b == 0) {
        return None;
    }
    Some(String::from_utf8_lossy(slice).into_owned())
}

/// Fast media metadata summary for images (dimensions/aspect/MP) and videos/audio (duration/resolution/bitrate).
#[derive(Debug, Clone, Default)]
pub struct MediaMetadata {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_secs: Option<f64>,
    pub bitrate_kbps: Option<u32>,
}

impl MediaMetadata {
    pub fn format_badges(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let (Some(w), Some(h)) = (self.width, self.height) {
            if w > 0 && h > 0 {
                let mp = (w as f64 * h as f64) / 1_000_000.0;
                if mp >= 1.0 {
                    out.push(format!("{}×{} ({:.1} MP)", w, h, mp));
                } else {
                    out.push(format!("{}×{}", w, h));
                }
                let ratio = w as f64 / h as f64;
                if (ratio - 16.0 / 9.0).abs() < 0.08 {
                    out.push("16:9".into());
                } else if (ratio - 4.0 / 3.0).abs() < 0.06 {
                    out.push("4:3".into());
                } else if (ratio - 1.0).abs() < 0.04 {
                    out.push("1:1".into());
                } else if ratio < 0.85 {
                    out.push("Portrait".into());
                }
            }
        }
        if let Some(d) = self.duration_secs {
            if d > 0.0 {
                let total = d.round() as u64;
                let hrs = total / 3600;
                let mins = (total % 3600) / 60;
                let secs = total % 60;
                if hrs > 0 {
                    out.push(format!("{}:{:02}:{:02}", hrs, mins, secs));
                } else {
                    out.push(format!("{}:{:02}", mins, secs));
                }
            }
        }
        if let Some(br) = self.bitrate_kbps {
            if br >= 1000 {
                out.push(format!("{:.1} Mbps", br as f64 / 1000.0));
            } else if br > 0 {
                out.push(format!("{} kbps", br));
            }
        }
        out
    }
}

/// Reads instant header-only dimensions for images, and Windows Shell `IPropertyStore`
/// properties (frame size, duration, bitrate) for video/audio files!
pub fn read_media_metadata(path: &str) -> MediaMetadata {
    let mut meta = MediaMetadata::default();
    let p = Path::new(path);
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico"
    ) {
        if let Ok((w, h)) = image::image_dimensions(p) {
            meta.width = Some(w);
            meta.height = Some(h);
        }
        return meta;
    }

    #[cfg(windows)]
    if matches!(
        ext.as_str(),
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "m4v" | "mp3" | "wav" | "flac" | "m4a" | "ogg" | "aac"
    ) {
        read_shell_media_props(path, &mut meta);
    }

    meta
}

#[cfg(windows)]
fn read_shell_media_props(path: &str, meta: &mut MediaMetadata) {
    use windows::core::{GUID, PCWSTR};
    use windows::Win32::UI::Shell::PropertiesSystem::{
        IPropertyStore, PROPERTYKEY, SHGetPropertyStoreFromParsingName, GPS_FASTPROPERTIESONLY,
    };

    const PKEY_MEDIA_DURATION: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x64440490_4c8b_11d1_8b70_080036b11a03),
        pid: 3,
    };
    const PKEY_VIDEO_FRAME_WIDTH: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x64440491_4c8b_11d1_8b70_080036b11a03),
        pid: 3,
    };
    const PKEY_VIDEO_FRAME_HEIGHT: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x64440491_4c8b_11d1_8b70_080036b11a03),
        pid: 4,
    };
    const PKEY_VIDEO_BITRATE: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x64440491_4c8b_11d1_8b70_080036b11a03),
        pid: 8,
    };
    const PKEY_AUDIO_BITRATE: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x64440490_4c8b_11d1_8b70_080036b11a03),
        pid: 4,
    };

    let mut wide: Vec<u16> = path.encode_utf16().collect();
    wide.push(0);

    unsafe {
        let Ok(store): Result<IPropertyStore, _> =
            SHGetPropertyStoreFromParsingName(PCWSTR(wide.as_ptr()), None, GPS_FASTPROPERTIESONLY)
        else {
            return;
        };

        if let Ok(pv) = store.GetValue(&PKEY_MEDIA_DURATION) {
            if let Ok(v) = u64::try_from(&pv) {
                if v > 0 {
                    // 100-nanosecond units -> seconds
                    meta.duration_secs = Some(v as f64 / 10_000_000.0);
                }
            }
        }
        if let Ok(pv) = store.GetValue(&PKEY_VIDEO_FRAME_WIDTH) {
            if let Ok(v) = u32::try_from(&pv) {
                if v > 0 {
                    meta.width = Some(v);
                }
            }
        }
        if let Ok(pv) = store.GetValue(&PKEY_VIDEO_FRAME_HEIGHT) {
            if let Ok(v) = u32::try_from(&pv) {
                if v > 0 {
                    meta.height = Some(v);
                }
            }
        }
        if let Ok(pv) = store.GetValue(&PKEY_VIDEO_BITRATE) {
            if let Ok(v) = u32::try_from(&pv) {
                if v > 0 {
                    meta.bitrate_kbps = Some(v / 1000);
                }
            }
        }
        if meta.bitrate_kbps.is_none() {
            if let Ok(pv) = store.GetValue(&PKEY_AUDIO_BITRATE) {
                if let Ok(v) = u32::try_from(&pv) {
                    if v > 0 {
                        meta.bitrate_kbps = Some(v / 1000);
                    }
                }
            }
        }
    }
}
