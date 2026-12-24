use crate::config::AppLang;
use crate::i18n::t;
use crossbeam_channel::{Receiver, Sender};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

pub const GITHUB_REPO: &str = "MhDTam/BlinkFind";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,
    #[allow(dead_code)]
    pub tag_name: String,
    #[allow(dead_code)]
    pub notes: String,
    #[allow(dead_code)]
    pub html_url: String,
    pub asset_name: String,
    pub download_url: String,
    pub sha256_url: Option<String>,
    #[allow(dead_code)]
    pub asset_size: u64,
}

#[derive(Debug, Clone)]
pub enum UpdateEvent {
    Checking,
    UpToDate,
    Available(UpdateInfo),
    Progress { downloaded: u64, total: u64 },
    Installing,
    Error(UpdateError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    /// The release checksum is missing, unreachable or malformed.
    ChecksumUnavailable,
    /// The downloaded file does not match the release checksum.
    ChecksumMismatch,
    Other(String),
}

impl UpdateError {
    /// Text for the UI. Kept to one short line because shaped Arabic must not wrap.
    pub fn message(&self, lang: AppLang) -> Cow<'_, str> {
        match self {
            Self::ChecksumUnavailable => t(
                lang,
                "لم يُثبَّت التحديث: تعذّر التحقق من الملف، حاول لاحقاً",
                "Update not installed: could not verify the file, try again later",
            ),
            Self::ChecksumMismatch => t(
                lang,
                "لم يُثبَّت التحديث: الملف لا يطابق النسخة المنشورة",
                "Update not installed: the file does not match the published release",
            ),
            Self::Other(msg) => Cow::Borrowed(msg),
        }
    }
}

impl From<String> for UpdateError {
    fn from(msg: String) -> Self {
        Self::Other(msg)
    }
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// Returns `true` when running inside a Microsoft Store MSIX package.
/// Store builds must disable in-app GitHub self-updating to comply with Store policies.
#[cfg(windows)]
pub fn is_msix_packaged() -> bool {
    use windows::Win32::Foundation::APPMODEL_ERROR_NO_PACKAGE;
    use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
    let mut len = 0u32;
    let rc = unsafe { GetCurrentPackageFullName(&mut len, windows::core::PWSTR::null()) };
    rc != APPMODEL_ERROR_NO_PACKAGE
}

#[cfg(not(windows))]
pub fn is_msix_packaged() -> bool {
    false
}

/// Parses `"v1.2.3"`, `"1.2.3-beta"`, or `"v1.2"` into `(major, minor, patch)`.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    Some((major, minor, patch))
}

pub fn is_newer_version(remote_tag: &str, current: &str) -> bool {
    match (parse_semver(remote_tag), parse_semver(current)) {
        (Some(r), Some(c)) => r > c,
        _ => false,
    }
}

pub struct UpdaterController {
    busy: Arc<AtomicBool>,
    pub rx: Receiver<UpdateEvent>,
    tx: Sender<UpdateEvent>,
    pub available: Option<UpdateInfo>,
    pub dismissed: bool,
    pub status: UpdateStatus,
}

#[derive(Debug, Clone)]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate,
    Available(String),
    Downloading(f32),
    Installing,
    Error(UpdateError),
}

impl UpdaterController {
    pub fn new() -> Self {
        let (tx, rx) = crossbeam_channel::unbounded();
        Self {
            busy: Arc::new(AtomicBool::new(false)),
            rx,
            tx,
            available: None,
            dismissed: false,
            status: UpdateStatus::Idle,
        }
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(ev) = self.rx.try_recv() {
            changed = true;
            match ev {
                UpdateEvent::Checking => self.status = UpdateStatus::Checking,
                UpdateEvent::UpToDate => {
                    self.available = None;
                    self.status = UpdateStatus::UpToDate;
                }
                UpdateEvent::Available(info) => {
                    self.status = UpdateStatus::Available(info.version.clone());
                    self.available = Some(info);
                    self.dismissed = false;
                }
                UpdateEvent::Progress { downloaded, total } => {
                    let frac = if total > 0 {
                        (downloaded as f32 / total as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    self.status = UpdateStatus::Downloading(frac);
                }
                UpdateEvent::Installing => self.status = UpdateStatus::Installing,
                UpdateEvent::Error(e) => self.status = UpdateStatus::Error(e),
            }
        }
        changed
    }

    pub fn check_in_background(&self, delay_secs: u64) {
        if is_msix_packaged() || self.busy.swap(true, Ordering::SeqCst) {
            return;
        }
        let tx = self.tx.clone();
        let busy = self.busy.clone();
        thread::Builder::new()
            .name("blinkfind-updater".into())
            .spawn(move || {
                if delay_secs > 0 {
                    thread::sleep(std::time::Duration::from_secs(delay_secs));
                } else {
                    let _ = tx.send(UpdateEvent::Checking);
                }
                match fetch_latest_release() {
                    Ok(Some(info)) => {
                        let _ = tx.send(UpdateEvent::Available(info));
                    }
                    Ok(None) => {
                        let _ = tx.send(UpdateEvent::UpToDate);
                    }
                    Err(err) => {
                        // Only surface error on manual checks (delay_secs == 0)
                        if delay_secs == 0 {
                            let _ = tx.send(UpdateEvent::Error(err.into()));
                        }
                    }
                }
                busy.store(false, Ordering::SeqCst);
            })
            .ok();
    }

    pub fn install_update(&self, info: UpdateInfo) {
        if is_msix_packaged() || self.busy.swap(true, Ordering::SeqCst) {
            return;
        }
        let tx = self.tx.clone();
        let busy = self.busy.clone();
        thread::Builder::new()
            .name("blinkfind-update-dl".into())
            .spawn(move || {
                let res = download_and_launch_installer(&info, &tx);
                if let Err(err) = res {
                    let _ = tx.send(UpdateEvent::Error(err));
                }
                busy.store(false, Ordering::SeqCst);
            })
            .ok();
    }
}

fn fetch_latest_release() -> Result<Option<UpdateInfo>, String> {
    let url = format!("https://api.github.com/repos/{}/releases/latest", GITHUB_REPO);
    let body = http_get_bytes(&url, true, &|_, _| {})?;
    let rel: GhRelease =
        serde_json::from_slice(&body).map_err(|e| format!("Invalid release metadata: {}", e))?;

    if !is_newer_version(&rel.tag_name, CURRENT_VERSION) {
        return Ok(None);
    }

    // Prefer portable windows x64 zip, then direct .exe asset
    let asset = rel
        .assets
        .iter()
        .find(|a| {
            let l = a.name.to_ascii_lowercase();
            l.ends_with(".zip") && (l.contains("win") || l.contains("x64"))
        })
        .or_else(|| {
            rel.assets
                .iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
        })
        .ok_or_else(|| "No Windows download asset found in latest release".to_string())?;

    let sha_name = format!("{}.sha256", asset.name);
    let sha256_url = rel
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(&sha_name))
        .map(|a| a.browser_download_url.clone());

    let ver = rel
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();

    Ok(Some(UpdateInfo {
        version: ver,
        tag_name: rel.tag_name,
        notes: rel.body,
        html_url: rel.html_url,
        asset_name: asset.name.clone(),
        download_url: asset.browser_download_url.clone(),
        sha256_url,
        asset_size: asset.size,
    }))
}

type ProgressFn<'a> = &'a dyn Fn(u64, u64);

/// Reads the digest from a `.sha256` asset (`<64 hex digits>  <file name>`).
fn parse_sha256(raw: &[u8]) -> Option<String> {
    let tok = std::str::from_utf8(raw).ok()?.split_whitespace().next()?;
    (tok.len() == 64 && tok.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| tok.to_ascii_lowercase())
}

fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Downloads the release asset into `dir` and returns its path.
/// The file is only written to disk once it matches the release checksum.
fn download_verified(
    info: &UpdateInfo,
    dir: &Path,
    fetch: &dyn Fn(&str, ProgressFn) -> Result<Vec<u8>, String>,
    on_progress: ProgressFn,
) -> Result<PathBuf, UpdateError> {
    // Checksum first, so an unverifiable release does not cost a full download
    let expected = info
        .sha256_url
        .as_deref()
        .and_then(|url| fetch(url, &|_, _| {}).ok())
        .and_then(|raw| parse_sha256(&raw))
        .ok_or(UpdateError::ChecksumUnavailable)?;

    let bytes = fetch(&info.download_url, on_progress)?;
    if sha256_hex(&bytes) != expected {
        return Err(UpdateError::ChecksumMismatch);
    }

    let asset_path = dir.join(&info.asset_name);
    fs::write(&asset_path, &bytes).map_err(|e| e.to_string())?;
    Ok(asset_path)
}

fn download_and_launch_installer(
    info: &UpdateInfo,
    tx: &Sender<UpdateEvent>,
) -> Result<(), UpdateError> {
    let tmp_dir = std::env::temp_dir().join(format!("BlinkFind_update_{}", info.version));
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;

    let asset_path = download_verified(
        info,
        &tmp_dir,
        &|url, on_progress| http_get_bytes(url, false, on_progress),
        &|done, total| {
            let _ = tx.send(UpdateEvent::Progress {
                downloaded: done,
                total: if total > 0 { total } else { info.asset_size },
            });
        },
    )
    .inspect_err(|_| {
        let _ = fs::remove_dir_all(&tmp_dir);
    })?;

    let _ = tx.send(UpdateEvent::Installing);

    // Locate the new `blinkfind.exe` (extract from .zip using our built-in `zip` crate if needed)
    let new_exe_path: PathBuf = if info.asset_name.to_ascii_lowercase().ends_with(".zip") {
        extract_exe_from_zip(&asset_path, &tmp_dir, "blinkfind.exe")?
    } else {
        asset_path.clone()
    };

    let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    spawn_swap_script(&new_exe_path, &current_exe, &tmp_dir)?;
    Ok(())
}

fn extract_exe_from_zip(zip_path: &Path, out_dir: &Path, target_name: &str) -> Result<PathBuf, String> {
    let f = File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(f).map_err(|e| format!("Invalid zip: {}", e))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let fname = Path::new(entry.name())
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");
        if fname.eq_ignore_ascii_case(target_name) {
            let dest = out_dir.join(target_name);
            let mut out = File::create(&dest).map_err(|e| e.to_string())?;
            let mut buf = [0u8; 64 * 1024];
            loop {
                let n = entry.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            }
            return Ok(dest);
        }
    }
    Err(format!("{} not found inside downloaded zip", target_name))
}

#[cfg(windows)]
fn spawn_swap_script(new_exe: &Path, target_exe: &Path, tmp_dir: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const DETACHED_PROCESS: u32 = 0x0000_0008;

    let pid = std::process::id();
    let script_path = tmp_dir.join("apply_update.ps1");
    let esc = |p: &Path| p.to_string_lossy().replace('\'', "''");
    let script = format!(
        r#"$ErrorActionPreference = 'SilentlyContinue'
$pidToWait = {pid}
for ($i = 0; $i -lt 40; $i++) {{
    if (-not (Get-Process -Id $pidToWait -ErrorAction SilentlyContinue)) {{ break }}
    Start-Sleep -Milliseconds 200
}}
Get-Process -Name 'blinkfind' -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 400
$newExe = '{new_exe}'
$targetExe = '{target_exe}'
$bakExe = "$targetExe.bak"
if (Test-Path $targetExe) {{ Copy-Item -LiteralPath $targetExe -Destination $bakExe -Force }}
for ($i = 0; $i -lt 20; $i++) {{
    try {{
        Copy-Item -LiteralPath $newExe -Destination $targetExe -Force -ErrorAction Stop
        Remove-Item -LiteralPath $bakExe -Force
        break
    }} catch {{
        Start-Sleep -Milliseconds 250
    }}
}}
Start-Process -FilePath $targetExe
Start-Sleep -Milliseconds 600
Remove-Item -LiteralPath '{tmp_dir}' -Recurse -Force
"#,
        pid = pid,
        new_exe = esc(new_exe),
        target_exe = esc(target_exe),
        tmp_dir = esc(tmp_dir),
    );
    fs::write(&script_path, script).map_err(|e| e.to_string())?;
    std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-WindowStyle",
            "Hidden",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            script_path.to_str().unwrap_or_default(),
        ])
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
        .spawn()
        .map_err(|e| format!("Failed to start updater helper: {}", e))?;
    Ok(())
}

#[cfg(not(windows))]
fn spawn_swap_script(_new_exe: &Path, _target_exe: &Path, _tmp_dir: &Path) -> Result<(), String> {
    Err("Self-update is Windows-only".into())
}

/// Zero-dependency native Windows HTTPS GET via WinHTTP (supports TLS 1.2/1.3 & GitHub redirects).
#[cfg(windows)]
fn http_get_bytes(
    url: &str,
    is_json_api: bool,
    on_progress: &dyn Fn(u64, u64),
) -> Result<Vec<u8>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Networking::WinHttp::{
        WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
        WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
        WinHttpSetOption, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
        WINHTTP_FLAG_SECURE, WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS,
        WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    };

    let to_wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| "Only HTTPS URLs are allowed".to_string())?;
    let (host_port, path_part) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().unwrap_or(443)),
        None => (host_port, 443),
    };

    unsafe {
        let ua = to_wide(&format!("BlinkFind/{}", CURRENT_VERSION));
        let h_session = WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if h_session.is_null() {
            return Err("WinHttpOpen failed".into());
        }
        let _ = WinHttpSetTimeouts(h_session, 8000, 8000, 15000, 60000);
        let redir_policy = WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS.to_le_bytes();
        let _ = WinHttpSetOption(
            Some(h_session),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(&redir_policy),
        );

        let host_w = to_wide(host);
        let h_connect = WinHttpConnect(h_session, PCWSTR(host_w.as_ptr()), port, 0);
        if h_connect.is_null() {
            let _ = WinHttpCloseHandle(h_session);
            return Err("Connection failed".into());
        }

        let verb_w = to_wide("GET");
        let path_w = to_wide(path_part);
        let h_req = WinHttpOpenRequest(
            h_connect,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if h_req.is_null() {
            let _ = WinHttpCloseHandle(h_connect);
            let _ = WinHttpCloseHandle(h_session);
            return Err("WinHttpOpenRequest failed".into());
        }

        let headers = if is_json_api {
            to_wide("Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n")
        } else {
            to_wide("Accept: application/octet-stream\r\n")
        };
        let sent = WinHttpSendRequest(
            h_req,
            Some(&headers[..headers.len() - 1]),
            None,
            0,
            0,
            0,
        );
        let ok_recv = sent.is_ok() && WinHttpReceiveResponse(h_req, std::ptr::null_mut()).is_ok();
        if !ok_recv {
            let _ = WinHttpCloseHandle(h_req);
            let _ = WinHttpCloseHandle(h_connect);
            let _ = WinHttpCloseHandle(h_session);
            return Err("Failed to reach GitHub Releases".into());
        }

        let mut status_code = 0u32;
        let mut sz = std::mem::size_of::<u32>() as u32;
        let _ = WinHttpQueryHeaders(
            h_req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status_code as *mut _ as *mut _),
            &mut sz,
            std::ptr::null_mut(),
        );
        if status_code >= 400 {
            let _ = WinHttpCloseHandle(h_req);
            let _ = WinHttpCloseHandle(h_connect);
            let _ = WinHttpCloseHandle(h_session);
            return Err(format!("GitHub returned HTTP {}", status_code));
        }

        let mut content_len = 0u32;
        let mut cl_sz = std::mem::size_of::<u32>() as u32;
        let _ = WinHttpQueryHeaders(
            h_req,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut content_len as *mut _ as *mut _),
            &mut cl_sz,
            std::ptr::null_mut(),
        );
        let total = content_len as u64;

        let mut data = Vec::with_capacity(if total > 0 && total < 64 * 1024 * 1024 {
            total as usize
        } else {
            4096
        });
        loop {
            let mut avail = 0u32;
            if WinHttpQueryDataAvailable(h_req, &mut avail).is_err() || avail == 0 {
                break;
            }
            let start = data.len();
            data.resize(start + avail as usize, 0);
            let mut read = 0u32;
            if WinHttpReadData(
                h_req,
                data[start..].as_mut_ptr() as *mut _,
                avail,
                &mut read,
            )
            .is_err()
            {
                let _ = WinHttpCloseHandle(h_req);
                let _ = WinHttpCloseHandle(h_connect);
                let _ = WinHttpCloseHandle(h_session);
                return Err("Download interrupted".into());
            }
            data.truncate(start + read as usize);
            on_progress(data.len() as u64, total);
        }

        let _ = WinHttpCloseHandle(h_req);
        let _ = WinHttpCloseHandle(h_connect);
        let _ = WinHttpCloseHandle(h_session);
        Ok(data)
    }
}

#[cfg(not(windows))]
fn http_get_bytes(
    _url: &str,
    _is_json_api: bool,
    _on_progress: &dyn Fn(u64, u64),
) -> Result<Vec<u8>, String> {
    Err("Updater is Windows-only".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_semver_comparison() {
        assert_eq!(parse_semver("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_semver("1.0.0-beta.1"), Some((1, 0, 0)));
        assert!(is_newer_version("v1.0.1", "1.0.0"));
        assert!(is_newer_version("v1.1.0", "1.0.9"));
        assert!(is_newer_version("v2.0.0", "1.99.99"));
        assert!(!is_newer_version("v1.0.0", "1.0.0"));
        assert!(!is_newer_version("v0.9.9", "1.0.0"));
    }

    const ASSET_URL: &str = "https://example.com/app.zip";
    const SUM_URL: &str = "https://example.com/app.zip.sha256";
    // SHA-256 of "abc" (FIPS 180-2 test vector)
    const ABC_SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    /// Runs `download_verified` against canned responses. Returns its result and
    /// the names of the files left in the target directory.
    fn run_download(
        case: &str,
        sha256_url: Option<&str>,
        checksum: Result<Vec<u8>, String>,
        asset: Result<&[u8], String>,
    ) -> (Result<PathBuf, UpdateError>, Vec<String>) {
        let dir = std::env::temp_dir().join(format!(
            "blinkfind_updater_test_{}_{}",
            std::process::id(),
            case
        ));
        fs::create_dir_all(&dir).unwrap();
        let info = UpdateInfo {
            version: "9.9.9".into(),
            tag_name: "v9.9.9".into(),
            notes: String::new(),
            html_url: String::new(),
            asset_name: "app.zip".into(),
            download_url: ASSET_URL.into(),
            sha256_url: sha256_url.map(Into::into),
            asset_size: 3,
        };
        let res = download_verified(
            &info,
            &dir,
            &|url, _| match url {
                SUM_URL => checksum.clone(),
                ASSET_URL => asset.clone().map(<[u8]>::to_vec),
                other => panic!("unexpected request: {other}"),
            },
            &|_, _| {},
        );
        let files = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        let _ = fs::remove_dir_all(&dir);
        (res, files)
    }

    #[test]
    fn test_matching_checksum_is_accepted() {
        // Same layout as release.yml: digest, two spaces, file name, CRLF
        let lower = format!("{ABC_SHA256}  app.zip\r\n");
        let upper = format!("{} *app.zip\n", ABC_SHA256.to_uppercase());
        for (case, sum) in [("match_lower", lower), ("match_upper", upper)] {
            let (res, files) = run_download(case, Some(SUM_URL), Ok(sum.into_bytes()), Ok(b"abc"));
            assert!(res.unwrap().ends_with("app.zip"));
            assert_eq!(files, ["app.zip"]);
        }
    }

    #[test]
    fn test_mismatching_file_is_refused() {
        let sum = format!("{ABC_SHA256}  app.zip\r\n").into_bytes();
        for (case, body) in [("changed", &b"abd"[..]), ("truncated", b"ab"), ("empty", b"")] {
            let (res, files) = run_download(case, Some(SUM_URL), Ok(sum.clone()), Ok(body));
            assert_eq!(res, Err(UpdateError::ChecksumMismatch), "{case}");
            assert!(files.is_empty(), "{case}");
        }
    }

    #[test]
    fn test_unusable_checksum_is_refused() {
        let cases = [
            ("not_published", None, Ok(vec![])),
            ("unreachable", Some(SUM_URL), Err("GitHub returned HTTP 404".into())),
            ("empty_sum", Some(SUM_URL), Ok(vec![])),
            ("html", Some(SUM_URL), Ok(b"<html>Not found</html>".to_vec())),
            ("short", Some(SUM_URL), Ok(ABC_SHA256.as_bytes()[..63].to_vec())),
            ("not_hex", Some(SUM_URL), Ok("z".repeat(64).into_bytes())),
            ("not_utf8", Some(SUM_URL), Ok(vec![0xff; 64])),
        ];
        for (case, url, sum) in cases {
            let (res, files) = run_download(case, url, sum, Ok(b"abc"));
            assert_eq!(res, Err(UpdateError::ChecksumUnavailable), "{case}");
            assert!(files.is_empty(), "{case}");
        }
    }

    #[test]
    fn test_failed_download_reports_its_own_error() {
        let sum = Ok(ABC_SHA256.as_bytes().to_vec());
        let (res, files) =
            run_download("interrupted", Some(SUM_URL), sum, Err("Download interrupted".into()));
        assert_eq!(res, Err(UpdateError::Other("Download interrupted".into())));
        assert!(files.is_empty());
    }

    #[test]
    fn test_verification_messages_are_translated() {
        for err in [UpdateError::ChecksumUnavailable, UpdateError::ChecksumMismatch] {
            assert!(err.message(AppLang::En).is_ascii());
            assert!(!err.message(AppLang::Ar).is_ascii());
        }
    }
}
