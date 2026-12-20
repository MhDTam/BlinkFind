use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogKind {
    WindowsSetting,
    SystemTool,
    InstalledApp,
    BlinkCommand,
}

impl CatalogKind {
    pub fn badge(&self) -> &'static str {
        match self {
            Self::WindowsSetting => "SETTING",
            Self::SystemTool => "SYSTEM",
            Self::InstalledApp => "APP",
            Self::BlinkCommand => "ACTION",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogAction {
    OpenUri(String),
    LaunchExe { program: String, args: Vec<String> },
    OpenPath(String),
    AppCommand(AppCommandId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppCommandId {
    SwitchMiniMode,
    SwitchFullMode,
    ToggleViewGrid,
    TogglePreviewPane,
    OpenBlinkSettings,
    RebuildIndex,
    ClearCache,
    ToggleStartup,
    OpenStorageCleaner,
    OpenClipboardHistory,
    InstallShortcuts,
}

#[derive(Debug, Clone)]
pub struct CatalogItem {
    pub title: String,
    pub subtitle: String,
    pub keywords_lower: String,
    pub kind: CatalogKind,
    pub action: CatalogAction,
    pub icon_path: Option<String>,
}

fn setting(title: &str, subtitle: &str, keywords: &str, uri: &str) -> CatalogItem {
    CatalogItem {
        title: title.into(),
        subtitle: subtitle.into(),
        keywords_lower: format!("{} {} {}", title, subtitle, keywords).to_lowercase(),
        kind: CatalogKind::WindowsSetting,
        action: CatalogAction::OpenUri(uri.into()),
        icon_path: None,
    }
}

fn sys_tool(title: &str, subtitle: &str, keywords: &str, program: &str, args: &[&str]) -> CatalogItem {
    CatalogItem {
        title: title.into(),
        subtitle: subtitle.into(),
        keywords_lower: format!("{} {} {}", title, subtitle, keywords).to_lowercase(),
        kind: CatalogKind::SystemTool,
        action: CatalogAction::LaunchExe {
            program: program.into(),
            args: args.iter().map(|s| (*s).into()).collect(),
        },
        icon_path: None,
    }
}

fn blink_cmd(title: &str, subtitle: &str, keywords: &str, cmd: AppCommandId) -> CatalogItem {
    CatalogItem {
        title: title.into(),
        subtitle: subtitle.into(),
        keywords_lower: format!("{} {} {}", title, subtitle, keywords).to_lowercase(),
        kind: CatalogKind::BlinkCommand,
        action: CatalogAction::AppCommand(cmd),
        icon_path: None,
    }
}

/// Builds the combined catalog of Windows Settings (EN + AR keywords), System Tools,
/// BlinkFind internal settings/commands, and installed Start Menu apps.
pub fn build_catalog() -> Vec<CatalogItem> {
    let mut items = vec![
        // --- BlinkFind App Commands & Settings ---
        blink_cmd(
            "BlinkFind Settings",
            "Configure drives, exclusions, glass opacity, hotkey & startup",
            "settings preferences config options اعدادات الضبط شفافية زجاج",
            AppCommandId::OpenBlinkSettings,
        ),
        blink_cmd(
            "Switch to Full Mode",
            "Expand BlinkFind into full workspace with sidebar, grid & preview",
            "full expand workspace mode كامل توسيع نافذة كاملة",
            AppCommandId::SwitchFullMode,
        ),
        blink_cmd(
            "Switch to Mini Mode",
            "Collapse BlinkFind back to compact floating mini window",
            "mini compact small mode مصغر مني صغير",
            AppCommandId::SwitchMiniMode,
        ),
        blink_cmd(
            "Storage Cleaner & Duplicates",
            "Find largest files & exact BLAKE3 duplicate files to free space",
            "duplicates cleaner storage largest big space مساحة مكرر مكررة تكرار حجم كبير تنظيف",
            AppCommandId::OpenStorageCleaner,
        ),
        blink_cmd(
            "Clipboard History",
            "Browse and re-copy recent copied text snippets",
            "clipboard history paste copy cb حافظة سجل نسخ لصق",
            AppCommandId::OpenClipboardHistory,
        ),
        blink_cmd(
            "Install Desktop & Start Menu Shortcuts",
            "Create official BlinkFind shortcuts on Desktop and Start Menu",
            "shortcut install desktop start menu اختصار سطح المكتب قائمة ابدأ تثبيت",
            AppCommandId::InstallShortcuts,
        ),
        blink_cmd(
            "Toggle Media Grid / List View",
            "Switch between crystal-clear visual thumbnail grid and sortable list",
            "grid gallery list thumbnails images videos شبكة صور فيديو عرض",
            AppCommandId::ToggleViewGrid,
        ),
        blink_cmd(
            "Toggle Quick Preview Inspector",
            "Show or hide live image, video & code preview panel",
            "preview inspector panel معاينة صور فيديو كود",
            AppCommandId::TogglePreviewPane,
        ),
        blink_cmd(
            "Rebuild File Index Now",
            "Force a full fresh MFT / parallel drive scan",
            "reindex refresh rebuild index scan فهرسة تحديث الفهرس",
            AppCommandId::RebuildIndex,
        ),
        blink_cmd(
            "Clear Index Cache",
            "Delete saved disk cache and rebuild from scratch",
            "cache clear reset مسح الكاش",
            AppCommandId::ClearCache,
        ),
        blink_cmd(
            "Toggle Start with Windows",
            "Enable or disable automatic launch at Windows sign-in",
            "startup autostart boot تشغيل تلقائي بدء التشغيل",
            AppCommandId::ToggleStartup,
        ),
        // --- Windows Settings (ms-settings:) ---
        setting("Windows Settings", "Open Windows Settings home", "settings control اعدادات ويندوز النظام", "ms-settings:"),
        setting("Display Settings", "Resolution, scale, HDR, night light & refresh rate", "screen monitor resolution refresh display الشاشة الدقة الاضاءة العرض", "ms-settings:display"),
        setting("Sound & Audio Settings", "Output devices, microphone, volume mixer", "audio speaker mic volume sound الصوت السماعات المايك", "ms-settings:sound"),
        setting("Wi-Fi Settings", "Manage wireless networks & known hotspots", "wifi wireless internet network واي فاي انترنت شبكة", "ms-settings:network-wifi"),
        setting("Network & Internet", "Ethernet, Wi-Fi, VPN, proxy & status", "ethernet internet network ip الشبكة الانترنت", "ms-settings:network-status"),
        setting("VPN Settings", "Add or connect to a VPN profile", "vpn tunnel proxy في بي ان", "ms-settings:network-vpn"),
        setting("Proxy Settings", "Configure manual or automatic HTTP proxy", "proxy network بروكسي", "ms-settings:network-proxy"),
        setting("Bluetooth & Devices", "Pair headphones, mice, keyboards & USB devices", "bluetooth devices headphones mouse بلوتوث اجهزة سماعة", "ms-settings:bluetooth"),
        setting("Printers & Scanners", "Manage printers and print queues", "printer scanner طابعة ماسح", "ms-settings:printers"),
        setting("Storage & Disk Cleanup", "Disk usage breakdown, Storage Sense & temp files", "storage disk space cleanup drive التخزين المساحة القرص", "ms-settings:storagesense"),
        setting("Windows Update", "Check for OS updates, drivers & security patches", "update patch windows تحديثات ويندوز", "ms-settings:windowsupdate"),
        setting("Installed Apps", "Uninstall, repair or modify installed applications", "apps programs uninstall remove التطبيقات البرامج ازالة", "ms-settings:appsfeatures"),
        setting("Default Apps", "Choose default browser, media player & file associations", "default apps browser associations التطبيقات الافتراضية", "ms-settings:defaultapps"),
        setting("Startup Apps", "Control which apps launch when Windows boots", "startup boot autostart تطبيقات بدء التشغيل", "ms-settings:startupapps"),
        setting("Personalization & Themes", "Background wallpaper, colors, dark mode & transparency", "wallpaper theme dark light colors personalization التخصيص الخلفية الثيم الالوان", "ms-settings:personalization"),
        setting("Taskbar Settings", "Taskbar alignment, system tray icons & behavior", "taskbar tray icons شريط المهام", "ms-settings:taskbar"),
        setting("Power & Battery", "Sleep timer, screen timeout & power mode", "power battery sleep performance الطاقة البطارية السكون", "ms-settings:powersleep"),
        setting("Notifications & Focus", "App alerts, Do Not Disturb & focus sessions", "notifications alerts dnd الاشعارات التنبيهات", "ms-settings:notifications"),
        setting("Privacy & Security", "Permissions for camera, mic, location & security", "privacy security permissions الخصوصية الامان", "ms-settings:privacy"),
        setting("Windows Security & Defender", "Virus protection, firewall & device security", "defender antivirus firewall security الحماية الفيروسات الجدار الناري", "ms-settings:windowsdefender"),
        setting("Accounts & Sign-in", "Windows Hello, PIN, password & Microsoft account", "account user password pin login الحساب كلمة المرور", "ms-settings:yourinfo"),
        setting("Time & Language", "Date, timezone, Arabic/English keyboard & region", "language keyboard arabic time date اللغة الكيبورد الوقت التاريخ عربي", "ms-settings:regionlanguage"),
        setting("Mouse & Touchpad", "Pointer speed, scrolling & buttons", "mouse cursor pointer touchpad الماوس الفأرة", "ms-settings:mousetouchpad"),
        setting("Keyboard & Typing", "Autocorrect, layout & accessibility", "keyboard typing layout لوحة المفاتيح الكيبورد", "ms-settings:typing"),
        setting("Gaming & Game Mode", "Game Mode, Xbox Game Bar & captures", "gaming game mode fps الالعاب", "ms-settings:gaming-gamemode"),
        setting("Graphics & GPU Preferences", "Choose high-performance GPU per app", "gpu graphics nvidia amd directx كرت الشاشة الرسوميات", "ms-settings:display-advancedgraphics"),
        setting("About This PC", "CPU, RAM, Windows version & device specs", "about specs cpu ram system info حول الجهاز المواصفات المعالج الرام", "ms-settings:about"),
        setting("Clipboard History", "Enable Win+V clipboard history & sync", "clipboard copy paste الحافظة النسخ", "ms-settings:clipboard"),
        setting("Developer Mode", "Enable Developer Mode, sudo & script execution", "developer mode dev المطورين", "ms-settings:developers"),
        setting("Recovery & Reset PC", "Advanced startup, restore & troubleshooting", "recovery reset restore الاستعادة اعادة تعيين", "ms-settings:recovery"),
        // --- Classic Windows System Tools ---
        sys_tool("Task Manager", "Monitor CPU, GPU, RAM & running processes", "taskmgr processes cpu ram مدير المهام العمليات", "taskmgr.exe", &[]),
        sys_tool("Control Panel", "Classic Windows Control Panel", "control panel لوحة التحكم", "control.exe", &[]),
        sys_tool("Device Manager", "Inspect hardware drivers & connected devices", "devmgmt drivers hardware مدير الاجهزة التعريفات", "mmc.exe", &["devmgmt.msc"]),
        sys_tool("Disk Management", "Manage partitions, drive letters & volumes", "diskmgmt partitions drives ادارة الاقراص", "mmc.exe", &["diskmgmt.msc"]),
        sys_tool("Environment Variables", "Edit Windows PATH and system environment variables", "env path variables system متغيرات البيئة", "rundll32.exe", &["sysdm.cpl,EditEnvironmentVariables"]),
        sys_tool("Services", "Manage Windows background services", "services.msc خدمات النظام", "mmc.exe", &["services.msc"]),
        sys_tool("Registry Editor", "Open Windows Registry Editor (regedit)", "regedit registry السجل", "regedit.exe", &[]),
        sys_tool("Windows Terminal / PowerShell", "Launch PowerShell command line", "terminal cmd powershell console الطرفية اوامر", "powershell.exe", &[]),
        sys_tool("Snipping Tool", "Capture screenshots or screen recordings", "screenshot snip capture لقطة شاشة تصوير", "explorer.exe", &["ms-screenclip:"]),
        sys_tool("Calculator", "Open Windows Calculator app", "calc math حاسبة", "calc.exe", &[]),
        sys_tool("Notepad", "Open Windows Notepad text editor", "notepad text المفكرة", "notepad.exe", &[]),
    ];

    // Scan Windows Start Menu for installed apps (.lnk)
    scan_start_menu_apps(&mut items);
    items
}

fn scan_start_menu_apps(out: &mut Vec<CatalogItem>) {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(pd) = std::env::var("ProgramData") {
        dirs.push(PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Ok(ad) = std::env::var("APPDATA") {
        dirs.push(PathBuf::from(ad).join(r"Microsoft\Windows\Start Menu\Programs"));
    }

    let mut seen = std::collections::HashSet::new();
    for dir in dirs {
        if !dir.exists() {
            continue;
        }
        collect_shortcuts(&dir, 0, &mut seen, out);
    }
}

fn collect_shortcuts(
    dir: &Path,
    depth: u8,
    seen: &mut std::collections::HashSet<String>,
    out: &mut Vec<CatalogItem>,
) {
    if depth > 4 {
        return;
    }
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_shortcuts(&path, depth + 1, seen, out);
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            let ext_l = ext.to_ascii_lowercase();
            if ext_l == "lnk" || ext_l == "appref-ms" {
                let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                let stem_l = stem.to_lowercase();
                if stem_l.contains("uninstall") || stem_l.contains("readme") || !seen.insert(stem_l.clone()) {
                    continue;
                }
                let full = path.to_string_lossy().into_owned();
                out.push(CatalogItem {
                    title: stem.to_string(),
                    subtitle: "Installed Application".into(),
                    keywords_lower: format!("{} app application program تطبيق برنامج", stem_l),
                    kind: CatalogKind::InstalledApp,
                    action: CatalogAction::OpenPath(full.clone()),
                    icon_path: Some(full),
                });
            }
        }
    }
}

/// Safe recursive-descent arithmetic evaluator for instant omni-bar math (e.g. `= 1920 * 1080` or `250 / 4`).
pub fn evaluate_calculator(raw: &str) -> Option<(String, String)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let explicit = trimmed.starts_with('=');
    let expr = trimmed.strip_prefix('=').unwrap_or(trimmed).trim();
    if expr.is_empty() {
        return None;
    }

    // 1. Try instant unit conversion first (e.g. `500mb to gb`, `=100cm to inch`, `37c to f`, `2kg الى lb`)
    if let Some(conv) = evaluate_unit_conversion(expr) {
        return Some(conv);
    }

    let has_op = expr
        .chars()
        .any(|c| matches!(c, '+' | '-' | '*' | '/' | '%' | '^'));
    if !explicit && !has_op {
        return None;
    }
    if !expr
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | '+' | '-' | '*' | '/' | '%' | '^' | '(' | ')' | ' '))
    {
        return None;
    }

    let tokens = tokenize_math(expr)?;
    let mut pos = 0usize;
    let val = parse_add_sub(&tokens, &mut pos)?;
    if pos != tokens.len() || !val.is_finite() {
        return None;
    }
    Some((expr.to_string(), format_num(val)))
}

fn format_num(val: f64) -> String {
    if (val - val.round()).abs() < 1e-9 && val.abs() < 1e15 {
        format!("{}", val.round() as i64)
    } else {
        let s = format!("{:.4}", val);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UnitDim {
    Data,
    Length,
    Weight,
    Time,
    Speed,
    Area,
    Temp,
}

fn parse_unit(u: &str) -> Option<(UnitDim, f64, &'static str)> {
    let s = u.trim().to_ascii_lowercase();
    let (dim, factor, label) = match s.as_str() {
        // Data (base: Bytes)
        "b" | "byte" | "bytes" => (UnitDim::Data, 1.0, "B"),
        "kb" | "kib" => (UnitDim::Data, 1024.0, "KB"),
        "mb" | "mib" => (UnitDim::Data, 1024.0 * 1024.0, "MB"),
        "gb" | "gib" => (UnitDim::Data, 1024.0 * 1024.0 * 1024.0, "GB"),
        "tb" | "tib" => (UnitDim::Data, 1024.0_f64.powi(4), "TB"),
        // Length (base: meters)
        "mm" => (UnitDim::Length, 0.001, "mm"),
        "cm" => (UnitDim::Length, 0.01, "cm"),
        "m" | "meter" | "meters" => (UnitDim::Length, 1.0, "m"),
        "km" => (UnitDim::Length, 1000.0, "km"),
        "in" | "inch" | "inches" => (UnitDim::Length, 0.0254, "in"),
        "ft" | "foot" | "feet" => (UnitDim::Length, 0.3048, "ft"),
        "yd" | "yard" | "yards" => (UnitDim::Length, 0.9144, "yd"),
        "mi" | "mile" | "miles" => (UnitDim::Length, 1609.344, "mi"),
        // Weight (base: grams)
        "mg" => (UnitDim::Weight, 0.001, "mg"),
        "g" | "gram" | "grams" => (UnitDim::Weight, 1.0, "g"),
        "kg" | "kilo" => (UnitDim::Weight, 1000.0, "kg"),
        "t" | "ton" | "tonne" => (UnitDim::Weight, 1_000_000.0, "t"),
        "oz" | "ounce" => (UnitDim::Weight, 28.349523125, "oz"),
        "lb" | "lbs" | "pound" | "pounds" => (UnitDim::Weight, 453.59237, "lb"),
        // Time (base: seconds)
        "ms" => (UnitDim::Time, 0.001, "ms"),
        "s" | "sec" | "secs" | "second" | "seconds" => (UnitDim::Time, 1.0, "s"),
        "min" | "mins" | "minute" | "minutes" => (UnitDim::Time, 60.0, "min"),
        "h" | "hr" | "hrs" | "hour" | "hours" => (UnitDim::Time, 3600.0, "h"),
        "d" | "day" | "days" => (UnitDim::Time, 86400.0, "d"),
        "wk" | "week" | "weeks" => (UnitDim::Time, 604800.0, "wk"),
        // Speed (base: m/s)
        "mps" | "m/s" => (UnitDim::Speed, 1.0, "m/s"),
        "kph" | "kmh" | "km/h" => (UnitDim::Speed, 1.0 / 3.6, "km/h"),
        "mph" => (UnitDim::Speed, 0.44704, "mph"),
        "kn" | "knot" | "knots" => (UnitDim::Speed, 0.514444, "knots"),
        // Area (base: m^2)
        "sqm" | "m2" => (UnitDim::Area, 1.0, "m²"),
        "sqft" | "ft2" => (UnitDim::Area, 0.09290304, "ft²"),
        "km2" | "sqkm" => (UnitDim::Area, 1_000_000.0, "km²"),
        "acre" | "acres" => (UnitDim::Area, 4046.8564224, "acres"),
        "ha" | "hectare" => (UnitDim::Area, 10_000.0, "ha"),
        // Temperature (special: factor encodes 0=C, 1=F, 2=K)
        "c" | "°c" | "celsius" => (UnitDim::Temp, 0.0, "°C"),
        "f" | "°f" | "fahrenheit" => (UnitDim::Temp, 1.0, "°F"),
        "k" | "kelvin" => (UnitDim::Temp, 2.0, "K"),
        _ => return None,
    };
    Some((dim, factor, label))
}

fn evaluate_unit_conversion(expr: &str) -> Option<(String, String)> {
    let lower = expr.to_lowercase();
    let (lhs_raw, rhs_raw) = if let Some((l, r)) = lower.split_once(" to ") {
        (l.trim(), r.trim())
    } else if let Some((l, r)) = lower.split_once(" in ") {
        (l.trim(), r.trim())
    } else if let Some((l, r)) = lower.split_once("->") {
        (l.trim(), r.trim())
    } else if let Some((l, r)) = lower.split_once(" الى ") {
        (l.trim(), r.trim())
    } else if let Some((l, r)) = lower.split_once(" إلى ") {
        (l.trim(), r.trim())
    } else {
        return None;
    };

    if lhs_raw.is_empty() || rhs_raw.is_empty() {
        return None;
    }

    // Split lhs into leading number + unit (supports both "500mb" and "500 mb")
    let mut num_end = 0usize;
    for (idx, ch) in lhs_raw.char_indices() {
        if ch.is_ascii_digit() || ch == '.' || (idx == 0 && (ch == '-' || ch == '+')) {
            num_end = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    if num_end == 0 {
        return None;
    }
    let val: f64 = lhs_raw[..num_end].parse().ok()?;
    let from_u = lhs_raw[num_end..].trim();
    if from_u.is_empty() {
        return None;
    }

    let (d1, f1, l1) = parse_unit(from_u)?;
    let (d2, f2, l2) = parse_unit(rhs_raw)?;
    if d1 != d2 {
        return None;
    }

    let converted = if d1 == UnitDim::Temp {
        let c = match f1 as i32 {
            0 => val,
            1 => (val - 32.0) * 5.0 / 9.0,
            _ => val - 273.15,
        };
        match f2 as i32 {
            0 => c,
            1 => c * 9.0 / 5.0 + 32.0,
            _ => c + 273.15,
        }
    } else {
        val * f1 / f2
    };

    if !converted.is_finite() {
        return None;
    }
    let lhs_disp = format!("{} {}", format_num(val), l1);
    let rhs_disp = format!("{} {}", format_num(converted), l2);
    Some((lhs_disp, rhs_disp))
}

#[derive(Debug, Clone, Copy)]
enum Tok {
    Num(f64),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    LParen,
    RParen,
}

fn tokenize_math(s: &str) -> Option<Vec<Tok>> {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < bytes.len() {
        let c = bytes[i] as char;
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if c.is_ascii_digit() || c == '.' {
            let start = i;
            while i < bytes.len() && ((bytes[i] as char).is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            let num: f64 = s[start..i].parse().ok()?;
            out.push(Tok::Num(num));
            continue;
        }
        out.push(match c {
            '+' => Tok::Plus,
            '-' => Tok::Minus,
            '*' => Tok::Star,
            '/' => Tok::Slash,
            '%' => Tok::Percent,
            '^' => Tok::Caret,
            '(' => Tok::LParen,
            ')' => Tok::RParen,
            _ => return None,
        });
        i += 1;
    }
    Some(out)
}

fn parse_add_sub(toks: &[Tok], pos: &mut usize) -> Option<f64> {
    let mut lhs = parse_mul_div(toks, pos)?;
    while *pos < toks.len() {
        match toks[*pos] {
            Tok::Plus => {
                *pos += 1;
                lhs += parse_mul_div(toks, pos)?;
            }
            Tok::Minus => {
                *pos += 1;
                lhs -= parse_mul_div(toks, pos)?;
            }
            _ => break,
        }
    }
    Some(lhs)
}

fn parse_mul_div(toks: &[Tok], pos: &mut usize) -> Option<f64> {
    let mut lhs = parse_pow(toks, pos)?;
    while *pos < toks.len() {
        match toks[*pos] {
            Tok::Star => {
                *pos += 1;
                lhs *= parse_pow(toks, pos)?;
            }
            Tok::Slash => {
                *pos += 1;
                let rhs = parse_pow(toks, pos)?;
                if rhs == 0.0 {
                    return None;
                }
                lhs /= rhs;
            }
            Tok::Percent => {
                *pos += 1;
                let rhs = parse_pow(toks, pos)?;
                if rhs == 0.0 {
                    return None;
                }
                lhs %= rhs;
            }
            _ => break,
        }
    }
    Some(lhs)
}

fn parse_pow(toks: &[Tok], pos: &mut usize) -> Option<f64> {
    let base = parse_unary(toks, pos)?;
    if *pos < toks.len() && matches!(toks[*pos], Tok::Caret) {
        *pos += 1;
        let exp = parse_pow(toks, pos)?;
        return Some(base.powf(exp));
    }
    Some(base)
}

fn parse_unary(toks: &[Tok], pos: &mut usize) -> Option<f64> {
    if *pos >= toks.len() {
        return None;
    }
    match toks[*pos] {
        Tok::Minus => {
            *pos += 1;
            Some(-parse_unary(toks, pos)?)
        }
        Tok::Plus => {
            *pos += 1;
            parse_unary(toks, pos)
        }
        Tok::Num(n) => {
            *pos += 1;
            Some(n)
        }
        Tok::LParen => {
            *pos += 1;
            let v = parse_add_sub(toks, pos)?;
            if *pos < toks.len() && matches!(toks[*pos], Tok::RParen) {
                *pos += 1;
                Some(v)
            } else {
                None
            }
        }
        _ => None,
    }
}
