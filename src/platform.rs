use chrono::{DateTime, Local, TimeZone};
use std::path::Path;
use std::process::Command;

#[cfg(windows)]
fn to_wide(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

/// Configures clean dark-mode frameless DWM attributes with ZERO system border or square corner bleed,
/// and binds the exact optically tuned native `.ico` resource frames to the window/taskbar.
#[cfg(windows)]
pub fn apply_windows_frameless_clean(hwnd_raw: isize) {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
        DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, GetWindowLongPtrW, LoadImageW, SendMessageW, GWLP_HINSTANCE, ICON_BIG,
        ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON,
        WM_SETICON,
    };

    let hwnd = HWND(hwnd_raw as *mut _);
    unsafe {
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const _ as *const _,
            std::mem::size_of::<i32>() as u32,
        );
        let no_round = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &no_round as *const _ as *const _,
            std::mem::size_of_val(&no_round) as u32,
        );
        let no_border: u32 = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &no_border as *const _ as *const _,
            std::mem::size_of::<u32>() as u32,
        );

        // Bind exact native resolution frames from embedded resource ID 1 (assets/blinkfind.ico)
        // so Windows taskbar/Alt+Tab/titlebar NEVER downscale a 512x512 bitmap fuzzily.
        let hinst_raw = GetWindowLongPtrW(hwnd, GWLP_HINSTANCE);
        if hinst_raw != 0 {
            let hinst = HINSTANCE(hinst_raw as *mut _);
            let res_id = PCWSTR(1usize as *const u16);
            if let Ok(big_h) = LoadImageW(
                hinst,
                res_id,
                IMAGE_ICON,
                GetSystemMetrics(SM_CXICON),
                GetSystemMetrics(SM_CYICON),
                LR_DEFAULTCOLOR,
            ) {
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    WPARAM(ICON_BIG as usize),
                    LPARAM(big_h.0 as isize),
                );
            }
            if let Ok(small_h) = LoadImageW(
                hinst,
                res_id,
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                LR_DEFAULTCOLOR,
            ) {
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    WPARAM(ICON_SMALL as usize),
                    LPARAM(small_h.0 as isize),
                );
            }
        }
    }
}

#[cfg(not(windows))]
pub fn apply_windows_frameless_clean(_hwnd_raw: isize) {}

/// Trims unused process working-set pages immediately after heavy index/startup allocations.
#[cfg(windows)]
pub fn trim_working_set() {
    use windows::Win32::System::ProcessStatus::K32EmptyWorkingSet;
    use windows::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        let _ = K32EmptyWorkingSet(GetCurrentProcess());
    }
}

#[cfg(not(windows))]
pub fn trim_working_set() {}

/// Loads the user's real Windows Desktop Wallpaper at tiny 240x135 resolution (~129 KB RAM!)
/// and applies a creamy 3-pass separable Gaussian blur for authentic Mica liquid-glass parallax.
pub fn load_frosted_wallpaper_rgba() -> Option<(u32, u32, Vec<u8>)> {
    #[cfg(windows)]
    {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        use windows::Win32::UI::WindowsAndMessaging::{
            SystemParametersInfoW, SPI_GETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
        };

        let mut buf = vec![0u16; 520];
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETDESKWALLPAPER,
                buf.len() as u32,
                Some(buf.as_mut_ptr() as *mut _),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        };
        if ok.is_err() {
            return None;
        }
        let nul = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let path_str = OsString::from_wide(&buf[..nul])
            .to_string_lossy()
            .into_owned();
        if path_str.is_empty() || !Path::new(&path_str).exists() {
            return None;
        }
        let img = image::open(&path_str).ok()?;
        let small = img
            .resize_exact(240, 135, image::imageops::FilterType::Triangle)
            .to_rgba8();
        let (w, h) = small.dimensions();
        let mut pixels = small.into_raw();
        box_blur_rgba(&mut pixels, w as usize, h as usize, 10, 3);
        Some((w, h, pixels))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
fn box_blur_rgba(data: &mut [u8], w: usize, h: usize, radius: usize, passes: usize) {
    let mut tmp = vec![0u8; data.len()];
    for _ in 0..passes {
        // Horizontal pass
        for y in 0..h {
            for x in 0..w {
                let mut acc = [0u32; 3];
                let x0 = x.saturating_sub(radius);
                let x1 = (x + radius).min(w - 1);
                let cnt = (x1 - x0 + 1) as u32;
                for sx in x0..=x1 {
                    let i = (y * w + sx) * 4;
                    acc[0] += data[i] as u32;
                    acc[1] += data[i + 1] as u32;
                    acc[2] += data[i + 2] as u32;
                }
                let o = (y * w + x) * 4;
                tmp[o] = (acc[0] / cnt) as u8;
                tmp[o + 1] = (acc[1] / cnt) as u8;
                tmp[o + 2] = (acc[2] / cnt) as u8;
                tmp[o + 3] = 255;
            }
        }
        // Vertical pass
        for x in 0..w {
            for y in 0..h {
                let mut acc = [0u32; 3];
                let y0 = y.saturating_sub(radius);
                let y1 = (y + radius).min(h - 1);
                let cnt = (y1 - y0 + 1) as u32;
                for sy in y0..=y1 {
                    let i = (sy * w + x) * 4;
                    acc[0] += tmp[i] as u32;
                    acc[1] += tmp[i + 1] as u32;
                    acc[2] += tmp[i + 2] as u32;
                }
                let o = (y * w + x) * 4;
                data[o] = (acc[0] / cnt) as u8;
                data[o + 1] = (acc[1] / cnt) as u8;
                data[o + 2] = (acc[2] / cnt) as u8;
                data[o + 3] = 255;
            }
        }
    }
}

/// Opens any file, folder, `.lnk` app, or `ms-settings:` URI with Windows Shell.
pub fn open_target(target: &str) {
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let op = to_wide("open");
        let file = to_wide(target);
        unsafe {
            ShellExecuteW(
                None,
                PCWSTR(op.as_ptr()),
                PCWSTR(file.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("xdg-open").arg(target).spawn();
    }
}

pub fn launch_exe(program: &str, args: &[String]) {
    let _ = Command::new(program).args(args).spawn();
}

pub fn reveal_in_explorer(path: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows::core::PCWSTR;
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};

        // Native Win32 shell selection handles spaces, commas, parentheses & Arabic paths 100% accurately!
        let normalized = path.replace('/', "\\");
        let wide = to_wide(&normalized);
        let ok = unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let pidl = ILCreateFromPathW(PCWSTR(wide.as_ptr()));
            if !pidl.is_null() {
                let res = SHOpenFolderAndSelectItems(pidl, None, 0);
                ILFree(Some(pidl));
                res.is_ok()
            } else {
                false
            }
        };
        if !ok {
            // Fallback with properly quoted raw_arg: /select,"<path>"
            let _ = Command::new("explorer.exe")
                .raw_arg(format!("/select,\"{}\"", normalized.replace('"', "")))
                .spawn();
        }
    }
    #[cfg(not(windows))]
    {
        if let Some(parent) = Path::new(path).parent() {
            let _ = Command::new("xdg-open").arg(parent).spawn();
        }
    }
}

pub fn open_in_terminal(path: &str, is_dir: bool) {
    let dir = if is_dir {
        Path::new(path)
    } else {
        Path::new(path).parent().unwrap_or_else(|| Path::new("C:\\"))
    };
    #[cfg(windows)]
    {
        // Try Windows Terminal first, fall back to PowerShell
        if Command::new("wt.exe")
            .arg("-d")
            .arg(dir)
            .spawn()
            .is_err()
        {
            let _ = Command::new("powershell.exe")
                .arg("-NoExit")
                .arg("-Command")
                .arg(format!("Set-Location -LiteralPath '{}'", dir.display()))
                .spawn();
        }
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("sh").current_dir(dir).spawn();
    }
}

pub fn show_file_properties(path: &str) {
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_INVOKEIDLIST, SHELLEXECUTEINFOW};
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOW;

        let verb = to_wide("properties");
        let file = to_wide(path);
        let mut sei = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_INVOKEIDLIST,
            lpVerb: PCWSTR(verb.as_ptr()),
            lpFile: PCWSTR(file.as_ptr()),
            nShow: SW_SHOW.0,
            ..Default::default()
        };
        unsafe {
            let _ = ShellExecuteExW(&mut sei);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}

pub fn copy_to_clipboard(text: &str) -> bool {
    if let Ok(mut cb) = arboard::Clipboard::new() {
        cb.set_text(text.to_string()).is_ok()
    } else {
        false
    }
}

pub fn move_to_recycle_bin(path: &str) -> Result<(), String> {
    trash::delete(path).map_err(|e| e.to_string())
}

pub fn set_start_with_windows(enable: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::System::Registry::{
            RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
            KEY_SET_VALUE, REG_SZ,
        };

        let subkey = to_wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
        let val_name = to_wide("BlinkFind");
        let mut hkey = HKEY::default();

        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                0,
                KEY_SET_VALUE,
                &mut hkey,
            )
        };
        if status.is_err() {
            return Err("Failed to open Windows Run registry key".into());
        }

        let res = if enable {
            let exe = std::env::current_exe()
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .into_owned();
            let quoted = format!("\"{}\" --daemon", exe);
            let data = to_wide(&quoted);
            let bytes = unsafe {
                std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 2)
            };
            unsafe { RegSetValueExW(hkey, PCWSTR(val_name.as_ptr()), 0, REG_SZ, Some(bytes)) }
        } else {
            unsafe { RegDeleteValueW(hkey, PCWSTR(val_name.as_ptr())) }
        };

        unsafe {
            let _ = RegCloseKey(hkey);
        }
        if enable && res.is_err() {
            return Err("Failed to register startup entry".into());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = enable;
        Ok(())
    }
}

pub fn format_size(bytes: u64, is_dir: bool) -> String {
    if is_dir {
        return "Folder".into();
    }
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        if b >= 100.0 * MB {
            format!("{:.0} MB", b / MB)
        } else {
            format!("{:.1} MB", b / MB)
        }
    } else if b >= KB {
        if b >= 100.0 * KB {
            format!("{:.0} KB", b / KB)
        } else {
            format!("{:.1} KB", b / KB)
        }
    } else {
        format!("{} B", bytes)
    }
}

pub fn format_timestamp(unix_secs: i64) -> String {
    if unix_secs <= 0 {
        return "—".into();
    }
    let Some(dt) = Local.timestamp_opt(unix_secs, 0).single() else {
        return "—".into();
    };
    let now: DateTime<Local> = Local::now();
    if dt.date_naive() == now.date_naive() {
        dt.format("Today %H:%M").to_string()
    } else if (now.date_naive() - dt.date_naive()).num_days() == 1 {
        dt.format("Yesterday %H:%M").to_string()
    } else if dt.format("%Y").to_string() == now.format("%Y").to_string() {
        dt.format("%b %d %H:%M").to_string()
    } else {
        dt.format("%Y-%m-%d").to_string()
    }
}

/// Native Win32 OLE Drag & Drop: drag any file from BlinkFind straight into Telegram, Discord,
/// Chrome, Photoshop, Explorer, or Desktop using Shell `IDataObject` (`CF_HDROP`) + `DoDragDrop`.
#[cfg(windows)]
pub fn start_native_file_drag(path: &str) {
    use windows::core::{implement, Error, HRESULT, PCWSTR};
    use windows::Win32::Foundation::{DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, S_OK};
    use windows::Win32::System::Com::IDataObject;
    use windows::Win32::System::Ole::{
        DoDragDrop, IDropSource, IDropSource_Impl, OleInitialize, DROPEFFECT, DROPEFFECT_COPY,
        DROPEFFECT_LINK,
    };
    use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
    use windows::Win32::UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName};

    #[implement(IDropSource)]
    struct SimpleDropSource;

    impl IDropSource_Impl for SimpleDropSource_Impl {
        fn QueryContinueDrag(
            &self,
            fescapepressed: windows::Win32::Foundation::BOOL,
            grfkeystate: MODIFIERKEYS_FLAGS,
        ) -> HRESULT {
            if fescapepressed.as_bool() {
                DRAGDROP_S_CANCEL
            } else if (grfkeystate.0 & MK_LBUTTON.0) == 0 {
                DRAGDROP_S_DROP
            } else {
                S_OK
            }
        }

        fn GiveFeedback(&self, _dweffect: DROPEFFECT) -> HRESULT {
            // DRAGDROP_S_USEDEFAULTCURSORS (0x00040102)
            HRESULT(0x00040102)
        }
    }

    if !Path::new(path).exists() {
        return;
    }

    unsafe {
        let _ = OleInitialize(None);
        let wide = to_wide(path);
        let Ok(item): Result<IShellItem, Error> =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None)
        else {
            return;
        };
        let Ok(data_obj): Result<IDataObject, Error> =
            item.BindToHandler(None, &BHID_DataObject)
        else {
            return;
        };
        let drop_source: IDropSource = SimpleDropSource.into();
        let mut effect = DROPEFFECT(0);
        let _ = DoDragDrop(
            &data_obj,
            &drop_source,
            DROPEFFECT_COPY | DROPEFFECT_LINK,
            &mut effect,
        );
    }
}

#[cfg(not(windows))]
pub fn start_native_file_drag(_path: &str) {}

/// Installs official `BlinkFind.lnk` shortcuts on the user's Desktop & Start Menu Programs
/// with the embedded Eye-with-Search `.ico` icon via Win32 `IShellLinkW` + `IPersistFile`.
#[cfg(windows)]
pub fn install_desktop_and_start_shortcuts(logo_png: &[u8]) -> Result<String, String> {
    use crate::config::AppConfig;
    use directories::UserDirs;
    use windows::core::{Interface, PCWSTR};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_str = exe.to_string_lossy().into_owned();
    let work_dir = exe
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();

    // Always write the fresh optically tuned multi-resolution .ico to BlinkFind config dir
    let ico_path = AppConfig::config_dir().join("blinkfind.ico");
    if logo_png.len() >= 4 && &logo_png[..4] == b"\x00\x00\x01\x00" {
        let _ = std::fs::write(&ico_path, logo_png);
    } else if let Ok(img) = image::load_from_memory(logo_png) {
        let resized = img.resize_exact(128, 128, image::imageops::FilterType::Lanczos3);
        let _ = resized.save_with_format(&ico_path, image::ImageFormat::Ico);
    }
    let ico_str = ico_path.to_string_lossy().into_owned();

    let mut targets: Vec<std::path::PathBuf> = Vec::new();
    if let Some(ud) = UserDirs::new() {
        if let Some(desk) = ud.desktop_dir() {
            targets.push(desk.join("BlinkFind.lnk"));
        }
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        let start_dir = Path::new(&appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs");
        if start_dir.exists() {
            targets.push(start_dir.join("BlinkFind.lnk"));
        }
    }

    if targets.is_empty() {
        return Err("Could not locate Desktop or Start Menu".into());
    }

    let mut created = 0usize;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        for lnk_path in &targets {
            let Ok(link): Result<IShellLinkW, _> =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            else {
                continue;
            };
            let exe_w = to_wide(&exe_str);
            let dir_w = to_wide(&work_dir);
            let desc_w = to_wide("BlinkFind — Instant File & Media Finder");
            let ico_w = to_wide(&ico_str);
            let _ = link.SetPath(PCWSTR(exe_w.as_ptr()));
            let _ = link.SetWorkingDirectory(PCWSTR(dir_w.as_ptr()));
            let _ = link.SetDescription(PCWSTR(desc_w.as_ptr()));
            if ico_path.exists() {
                let _ = link.SetIconLocation(PCWSTR(ico_w.as_ptr()), 0);
            }
            if let Ok(pf) = link.cast::<IPersistFile>() {
                let lnk_w = to_wide(&lnk_path.to_string_lossy());
                if pf.Save(PCWSTR(lnk_w.as_ptr()), true).is_ok() {
                    created += 1;
                }
            }
        }
    }

    if created > 0 {
        Ok(format!("Created {} shortcuts (Desktop & Start Menu)", created))
    } else {
        Err("Failed to create shortcuts".into())
    }
}

#[cfg(not(windows))]
pub fn install_desktop_and_start_shortcuts(_logo_png: &[u8]) -> Result<String, String> {
    Err("Shortcuts installer is Windows-only".into())
}

/// Ensures only ONE BlinkFind process runs at a time via a named Win32 Mutex.
/// If another instance is already running, passes any `--path` directory via a tiny IPC file
/// and brings the existing window to the foreground.
#[cfg(windows)]
pub struct SingleInstanceGuard(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

#[cfg(windows)]
pub fn acquire_single_instance(open_path: Option<&str>) -> Option<SingleInstanceGuard> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE,
    };

    let name = to_wide("Local\\BlinkFind_SingleInstance_Mutex_v1");
    let handle = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }.ok()?;
    let already_running = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;

    if already_running {
        if let Some(p) = open_path {
            let ipc = crate::config::AppConfig::config_dir().join("pending_open_path.txt");
            let _ = std::fs::write(ipc, p);
        }
        let title = to_wide("BlinkFind");
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(handle);
            if let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())) {
                if !hwnd.0.is_null() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                    let _ = SetForegroundWindow(hwnd);
                }
            }
        }
        return None;
    }

    Some(SingleInstanceGuard(handle))
}

#[cfg(not(windows))]
pub struct SingleInstanceGuard;

#[cfg(not(windows))]
pub fn acquire_single_instance(_open_path: Option<&str>) -> Option<SingleInstanceGuard> {
    Some(SingleInstanceGuard)
}

/// Checks if a secondary launch requested opening BlinkFind filtered to a specific folder.
pub fn take_pending_open_path() -> Option<String> {
    let ipc = crate::config::AppConfig::config_dir().join("pending_open_path.txt");
    if let Ok(raw) = std::fs::read_to_string(&ipc) {
        let _ = std::fs::remove_file(&ipc);
        let p = raw.trim().to_string();
        if !p.is_empty() {
            return Some(p);
        }
    }
    None
}

/// Registers or removes "Search here with BlinkFind" in Windows Explorer folder context menu
/// under `HKCU\Software\Classes` (zero administrator privileges required!).
#[cfg(windows)]
pub fn set_explorer_context_menu(enable: bool, logo_png: &[u8]) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
    };

    let keys = [
        (r"Software\Classes\Directory\shell\BlinkFind", "\"%1\""),
        (
            r"Software\Classes\Directory\Background\shell\BlinkFind",
            "\"%V\"",
        ),
    ];

    if !enable {
        for (sub, _) in &keys {
            let sub_w = to_wide(sub);
            unsafe {
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()));
            }
        }
        return Ok(());
    }

    let exe = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .to_string_lossy()
        .into_owned();
    let ico_path = crate::config::AppConfig::config_dir().join("blinkfind.ico");
    if logo_png.len() >= 4 && &logo_png[..4] == b"\x00\x00\x01\x00" {
        let _ = std::fs::write(&ico_path, logo_png);
    } else if !ico_path.exists() {
        if let Ok(img) = image::load_from_memory(logo_png) {
            let resized = img.resize_exact(128, 128, image::imageops::FilterType::Lanczos3);
            let _ = resized.save_with_format(&ico_path, image::ImageFormat::Ico);
        }
    }
    let ico_str = ico_path.to_string_lossy().into_owned();

    unsafe {
        let write_str = |hk: HKEY, name: Option<&str>, val: &str| {
            let name_w = name.map(to_wide);
            let data = to_wide(val);
            let bytes =
                std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 2);
            let pc = match &name_w {
                Some(w) => PCWSTR(w.as_ptr()),
                None => PCWSTR::null(),
            };
            let _ = RegSetValueExW(hk, pc, 0, REG_SZ, Some(bytes));
        };

        for (sub, arg_fmt) in &keys {
            let sub_w = to_wide(sub);
            let mut hk = HKEY::default();
            if RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(sub_w.as_ptr()),
                0,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut hk,
                None,
            )
            .is_err()
            {
                return Err("Failed to write Explorer context menu registry key".into());
            }
            write_str(hk, None, "Search here with BlinkFind");
            if ico_path.exists() {
                write_str(hk, Some("Icon"), &ico_str);
            }
            let _ = RegCloseKey(hk);

            let cmd_sub = to_wide(&format!(r"{}\command", sub));
            let mut hk_cmd = HKEY::default();
            if RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(cmd_sub.as_ptr()),
                0,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut hk_cmd,
                None,
            )
            .is_ok()
            {
                let cmd_val = format!("\"{}\" --path {}", exe, arg_fmt);
                write_str(hk_cmd, None, &cmd_val);
                let _ = RegCloseKey(hk_cmd);
            }
        }
    }

    Ok(())
}

#[cfg(not(windows))]
pub fn set_explorer_context_menu(_enable: bool, _logo_png: &[u8]) -> Result<(), String> {
    Ok(())
}

/// Parses a human-readable hotkey like `"Alt+Space"`, `"Ctrl+Shift+F"`, `"Ctrl+K"`, `"F9"`.
pub fn parse_hotkey_string(spec: &str) -> Option<global_hotkey::hotkey::HotKey> {
    use global_hotkey::hotkey::{Code, HotKey, Modifiers};
    let mut mods = Modifiers::empty();
    let mut code: Option<Code> = None;

    for raw in spec.split('+') {
        let tok = raw.trim().to_ascii_lowercase();
        match tok.as_str() {
            "alt" => mods |= Modifiers::ALT,
            "ctrl" | "control" => mods |= Modifiers::CONTROL,
            "shift" => mods |= Modifiers::SHIFT,
            "win" | "super" | "meta" => mods |= Modifiers::SUPER,
            "space" => code = Some(Code::Space),
            "tab" => code = Some(Code::Tab),
            "enter" => code = Some(Code::Enter),
            "f1" => code = Some(Code::F1),
            "f2" => code = Some(Code::F2),
            "f3" => code = Some(Code::F3),
            "f4" => code = Some(Code::F4),
            "f5" => code = Some(Code::F5),
            "f6" => code = Some(Code::F6),
            "f7" => code = Some(Code::F7),
            "f8" => code = Some(Code::F8),
            "f9" => code = Some(Code::F9),
            "f10" => code = Some(Code::F10),
            "f11" => code = Some(Code::F11),
            "f12" => code = Some(Code::F12),
            "a" => code = Some(Code::KeyA),
            "b" => code = Some(Code::KeyB),
            "c" => code = Some(Code::KeyC),
            "d" => code = Some(Code::KeyD),
            "e" => code = Some(Code::KeyE),
            "f" => code = Some(Code::KeyF),
            "g" => code = Some(Code::KeyG),
            "h" => code = Some(Code::KeyH),
            "i" => code = Some(Code::KeyI),
            "j" => code = Some(Code::KeyJ),
            "k" => code = Some(Code::KeyK),
            "l" => code = Some(Code::KeyL),
            "m" => code = Some(Code::KeyM),
            "n" => code = Some(Code::KeyN),
            "o" => code = Some(Code::KeyO),
            "p" => code = Some(Code::KeyP),
            "q" => code = Some(Code::KeyQ),
            "r" => code = Some(Code::KeyR),
            "s" => code = Some(Code::KeyS),
            "t" => code = Some(Code::KeyT),
            "u" => code = Some(Code::KeyU),
            "v" => code = Some(Code::KeyV),
            "w" => code = Some(Code::KeyW),
            "x" => code = Some(Code::KeyX),
            "y" => code = Some(Code::KeyY),
            "z" => code = Some(Code::KeyZ),
            _ => return None,
        }
    }

    let c = code?;
    let m = if mods.is_empty() { None } else { Some(mods) };
    Some(HotKey::new(m, c))
}

/// Compresses multiple files into a `.zip` archive using Windows' built-in `tar.exe` or pure-Rust `zip`.
pub fn compress_files_to_zip(paths: &[String], dest_zip: &Path) -> Result<usize, String> {
    use std::io::Write;
    let file = std::fs::File::create(dest_zip).map_err(|e| e.to_string())?;
    let mut writer = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut count = 0usize;
    let mut buf = Vec::new();
    for p in paths {
        let path = Path::new(p);
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().map(|s| s.to_string_lossy().into_owned()) else {
            continue;
        };
        if writer.start_file(name, opts).is_err() {
            continue;
        }
        buf.clear();
        if let Ok(mut f) = std::fs::File::open(path) {
            if std::io::Read::read_to_end(&mut f, &mut buf).is_ok() && writer.write_all(&buf).is_ok()
            {
                count += 1;
            }
        }
    }
    writer.finish().map_err(|e| e.to_string())?;
    Ok(count)
}

/// Opens a native Windows folder picker dialog (via PowerShell fallback for clean zero-bloat STA safety).
pub fn pick_folder_dialog(prompt: &str) -> Option<String> {
    #[cfg(windows)]
    {
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.FolderBrowserDialog; $d.Description = '{}'; if ($d.ShowDialog() -eq 'OK') {{ Write-Output $d.SelectedPath }}",
            prompt.replace('\'', "")
        );
        let out = Command::new("powershell.exe")
            .args(["-NoProfile", "-STA", "-Command", &script])
            .output()
            .ok()?;
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if s.is_empty() { None } else { Some(s) }
    }
    #[cfg(not(windows))]
    {
        let _ = prompt;
        None
    }
}
