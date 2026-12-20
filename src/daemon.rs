#[cfg(windows)]
use crate::config::AppConfig;
#[cfg(windows)]
use crate::platform::parse_hotkey_string;
#[cfg(windows)]
use std::process::Command;

#[cfg(windows)]
const DAEMON_MUTEX: &str = "Local\\BlinkFind_Daemon_Mutex_v1";
#[cfg(windows)]
const DAEMON_CLASS: &str = "BlinkFind_Daemon_MsgWin_v1";
#[cfg(windows)]
const WM_APP_HOTKEY: u32 = 0x8001; // WM_APP + 1
#[cfg(windows)]
const WM_APP_MENU: u32 = 0x8002; // WM_APP + 2
#[cfg(windows)]
const WM_APP_RELOAD_HOTKEY: u32 = 0x8003; // WM_APP + 3
#[cfg(windows)]
const WM_APP_QUIT: u32 = 0x8004; // WM_APP + 4

#[cfg(windows)]
fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
pub fn is_daemon_running() -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_ACCESS_RIGHTS};

    let name = to_wide(DAEMON_MUTEX);
    unsafe {
        if let Ok(h) = OpenMutexW(
            SYNCHRONIZATION_ACCESS_RIGHTS(0x0010_0000), // SYNCHRONIZE
            false,
            PCWSTR(name.as_ptr()),
        ) {
            let _ = CloseHandle(h);
            return true;
        }
    }
    false
}

#[cfg(windows)]
pub fn ensure_daemon_running() {
    if is_daemon_running() {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        let _ = Command::new(exe)
            .arg("--daemon")
            .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
            .spawn();
    }
}

#[cfg(windows)]
pub fn notify_daemon_reload_hotkey() {
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    let cls = to_wide(DAEMON_CLASS);
    unsafe {
        if let Ok(hwnd) = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()) {
            if !hwnd.0.is_null() {
                let _ = PostMessageW(hwnd, WM_APP_RELOAD_HOTKEY, WPARAM(0), LPARAM(0));
            }
        }
    }
}

#[cfg(windows)]
#[allow(dead_code)]
pub fn notify_daemon_quit() {
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    let cls = to_wide(DAEMON_CLASS);
    unsafe {
        if let Ok(hwnd) = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()) {
            if !hwnd.0.is_null() {
                let _ = PostMessageW(hwnd, WM_APP_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

#[cfg(windows)]
fn find_ui_window() -> Option<windows::Win32::Foundation::HWND> {
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    let title = to_wide("BlinkFind");
    unsafe {
        if let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())) {
            if !hwnd.0.is_null() {
                return Some(hwnd);
            }
        }
    }
    None
}

#[cfg(windows)]
fn spawn_ui(extra_args: &[&str]) {
    if let Ok(exe) = std::env::current_exe() {
        let mut cmd = Command::new(exe);
        cmd.arg("--ui");
        for a in extra_args {
            cmd.arg(a);
        }
        let _ = cmd.spawn();
    }
}

#[cfg(windows)]
fn toggle_ui() {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
    if let Some(hwnd) = find_ui_window() {
        // Close UI cleanly so 100% of NVIDIA/OpenGL driver RAM returns immediately to Windows!
        unsafe {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    } else {
        spawn_ui(&[]);
    }
}

#[cfg(windows)]
fn build_tray_icon() -> Option<(tray_icon::TrayIcon, String, String, String, String)> {
    use tray_icon::menu::{Menu, MenuItem};
    use tray_icon::{Icon, TrayIconBuilder};

    let img = image::load_from_memory(crate::APP_ICON_PNG_BYTES)
        .ok()?
        .resize_exact(32, 32, image::imageops::FilterType::Lanczos3)
        .to_rgba8();
    let (w, h) = img.dimensions();
    let icon = Icon::from_rgba(img.into_raw(), w, h).ok()?;

    let item_mini = MenuItem::new("Show Mini Search", true, None);
    let item_full = MenuItem::new("Show Full Finder", true, None);
    let item_rebuild = MenuItem::new("Rebuild Index", true, None);
    let item_quit = MenuItem::new("Quit BlinkFind", true, None);
    let menu = Menu::new();
    let _ = menu.append(&item_mini);
    let _ = menu.append(&item_full);
    let _ = menu.append(&item_rebuild);
    let _ = menu.append(&item_quit);

    let id_mini = item_mini.id().0.clone();
    let id_full = item_full.id().0.clone();
    let id_rebuild = item_rebuild.id().0.clone();
    let id_quit = item_quit.id().0.clone();

    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("BlinkFind")
        .with_icon(icon)
        .build()
        .ok()?;
    Some((tray, id_mini, id_full, id_rebuild, id_quit))
}

#[cfg(windows)]
unsafe extern "system" fn wnd_proc(
    hwnd: windows::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{DefWindowProcW, PostQuitMessage, WM_DESTROY};
    if msg == WM_DESTROY {
        unsafe { PostQuitMessage(0) };
        return windows::Win32::Foundation::LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Ultra-lightweight resident tray & global hotkey daemon (zero OpenGL / zero eframe!).
/// Uses ~10–15 MB RAM and 0.00% idle CPU while blocked inside Win32 `GetMessageW`.
#[cfg(windows)]
pub fn run_daemon() {
    use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
    use tray_icon::menu::MenuEvent;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, WPARAM,
    };
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DispatchMessageW, GetMessageW, PostMessageW, RegisterClassW,
        TranslateMessage, HWND_MESSAGE, MSG, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE,
        WNDCLASSW,
    };

    let mname = to_wide(DAEMON_MUTEX);
    let Ok(mutex_h) = (unsafe { CreateMutexW(None, false, PCWSTR(mname.as_ptr())) }) else {
        return;
    };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            let _ = CloseHandle(mutex_h);
        }
        return;
    }

    // Create a hidden message-only window so `GetMessageW` blocks at literal 0.00% CPU
    let cls_w = to_wide(DAEMON_CLASS);
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        lpszClassName: PCWSTR(cls_w.as_ptr()),
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&wc);
    }
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(cls_w.as_ptr()),
            PCWSTR(cls_w.as_ptr()),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            None,
            None,
            None,
        )
    };
    let Ok(hwnd) = hwnd else {
        unsafe {
            let _ = CloseHandle(mutex_h);
        }
        return;
    };
    let hwnd_raw = hwnd.0 as isize;

    let mut cfg = AppConfig::load();
    let hk_mgr = GlobalHotKeyManager::new().ok();
    let mut active_hk = parse_hotkey_string(&cfg.hotkey_label)
        .or_else(|| parse_hotkey_string("Alt+Space"));
    let mut active_hk_id = None;
    if let (Some(mgr), Some(hk)) = (&hk_mgr, active_hk) {
        if mgr.register(hk).is_ok() {
            active_hk_id = Some(hk.id());
        } else {
            active_hk = None;
        }
    }

    // Push OS events directly into our Win32 message queue (zero polling threads!)
    GlobalHotKeyEvent::set_event_handler(Some(move |ev: GlobalHotKeyEvent| {
        if ev.state == HotKeyState::Pressed {
            unsafe {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_APP_HOTKEY,
                    WPARAM(ev.id as usize),
                    LPARAM(0),
                );
            }
        }
    }));

    let tray_bundle = build_tray_icon();
    let (id_mini, id_full, id_rebuild, id_quit) = match &tray_bundle {
        Some((_, a, b, c, d)) => (a.clone(), b.clone(), c.clone(), d.clone()),
        None => (String::new(), String::new(), String::new(), String::new()),
    };
    let (menu_tx, menu_rx) = crossbeam_channel::unbounded::<String>();
    MenuEvent::set_event_handler(Some(move |ev: MenuEvent| {
        let _ = menu_tx.send(ev.id.0);
        unsafe {
            let _ = PostMessageW(
                HWND(hwnd_raw as *mut _),
                WM_APP_MENU,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }));

    // Trim unused startup pages once (from loading the 32x32 tray PNG)
    crate::platform::trim_working_set();

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            match msg.message {
                WM_APP_HOTKEY => {
                    let ev_id = msg.wParam.0 as u32;
                    if active_hk_id == Some(ev_id) {
                        toggle_ui();
                    }
                }
                WM_APP_MENU => {
                    while let Ok(id) = menu_rx.try_recv() {
                        if id == id_mini {
                            if let Some(uh) = find_ui_window() {
                                let _ = PostMessageW(uh, WM_CLOSE, WPARAM(0), LPARAM(0));
                            }
                            spawn_ui(&["--mode", "mini"]);
                        } else if id == id_full {
                            if let Some(uh) = find_ui_window() {
                                let _ = PostMessageW(uh, WM_CLOSE, WPARAM(0), LPARAM(0));
                            }
                            spawn_ui(&["--mode", "full"]);
                        } else if id == id_rebuild {
                            spawn_ui(&["--rebuild"]);
                        } else if id == id_quit {
                            if let Some(uh) = find_ui_window() {
                                let _ = PostMessageW(uh, WM_CLOSE, WPARAM(0), LPARAM(0));
                            }
                            let _ = PostMessageW(hwnd, WM_APP_QUIT, WPARAM(0), LPARAM(0));
                        }
                    }
                }
                WM_APP_RELOAD_HOTKEY => {
                    cfg = AppConfig::load();
                    if let Some(mgr) = &hk_mgr {
                        let prev_hk = active_hk.take();
                        let prev_id = active_hk_id.take();
                        if let Some(old) = prev_hk {
                            let _ = mgr.unregister(old);
                        }
                        if let Some(next_hk) = parse_hotkey_string(&cfg.hotkey_label) {
                            if mgr.register(next_hk).is_ok() {
                                active_hk = Some(next_hk);
                                active_hk_id = Some(next_hk.id());
                            } else if let Some(old) = prev_hk {
                                if mgr.register(old).is_ok() {
                                    active_hk = Some(old);
                                    active_hk_id = prev_id;
                                }
                            }
                        }
                    }
                }
                WM_APP_QUIT => break,
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        let _ = CloseHandle(mutex_h);
    }
}

#[cfg(not(windows))]
pub fn ensure_daemon_running() {}
#[cfg(not(windows))]
pub fn is_daemon_running() -> bool {
    false
}
#[cfg(not(windows))]
pub fn notify_daemon_reload_hotkey() {}
#[cfg(not(windows))]
#[allow(dead_code)]
pub fn notify_daemon_quit() {}
#[cfg(not(windows))]
pub fn run_daemon() {}
