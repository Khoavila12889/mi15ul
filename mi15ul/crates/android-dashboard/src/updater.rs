//! OTA self-updater supporting GitHub Releases and custom JSON manifests with SHA-256 verification.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEFAULT_REPO: &str = "Khoavila12889/mi15ul";
const USER_AGENT: &str = concat!("android-dashboard-ota/", env!("CARGO_PKG_VERSION"));
const MAX_DOWNLOAD_BYTES: u64 = 150 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OtaConfig {
    /// GitHub repository in `owner/repo` format.
    pub repo: String,
    /// Optional custom manifest JSON URL (overrides GitHub when non-empty).
    pub manifest_url: String,
    /// Check for updates silently once on startup.
    pub auto_check: bool,
    /// Include GitHub pre-releases when checking releases.
    pub include_prerelease: bool,
}

impl Default for OtaConfig {
    fn default() -> Self {
        Self {
            repo: DEFAULT_REPO.into(),
            manifest_url: String::new(),
            auto_check: true,
            include_prerelease: false,
        }
    }
}

pub fn config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("android-dashboard/ota.json")
}

pub fn load_config() -> OtaConfig {
    fs::read(config_path())
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn save_config(cfg: &OtaConfig) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let data = serde_json::to_vec_pretty(cfg).map_err(|e| e.to_string())?;
    fs::write(path, data).map_err(|e| e.to_string())
}

pub fn updates_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("android-dashboard/updates")
}

#[derive(Clone, Debug)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: String,
    pub download_url: String,
    pub asset_name: String,
    pub sha256: String,
    pub size_bytes: Option<u64>,
    pub html_url: String,
}

#[derive(Clone, Debug)]
pub enum DownloadProgress {
    Bytes { done: u64, total: Option<u64> },
    Verifying,
    Installing,
}

#[derive(Deserialize)]
struct ManifestJson {
    version: String,
    #[serde(default)]
    notes: String,
    url: String,
    #[serde(default)]
    asset_name: String,
    sha256: String,
    #[serde(default)]
    size_bytes: Option<u64>,
    #[serde(default)]
    html_url: String,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

/// Parses `major.minor.patch` from tags like `v0.2.0` or `0.2.0-beta.1`.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64, bool)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let (core, is_pre) = match trimmed.split_once('-') {
        Some((c, _)) => (c, true),
        None => (trimmed, false),
    };
    let core = core.split_once('+').map(|(c, _)| c).unwrap_or(core);
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch, is_pre))
}

pub fn is_newer(current: &str, candidate: &str) -> bool {
    let (Some(cur), Some(cand)) = (parse_semver(current), parse_semver(candidate)) else {
        return false;
    };
    // Order by (major, minor, patch), with stable > pre-release for the same core version.
    (cand.0, cand.1, cand.2, !cand.3) > (cur.0, cur.1, cur.2, !cur.3)
}

pub fn is_allowed_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    if lower.starts_with("https://") {
        return true;
    }
    if let Some(rest) = lower.strip_prefix("http://") {
        let host = rest
            .split('/')
            .next()
            .unwrap_or("")
            .split(':')
            .next()
            .unwrap_or("");
        return host == "localhost"
            || host == "127.0.0.1"
            || host.starts_with("192.168.")
            || host.starts_with("10.");
    }
    false
}

fn valid_sha256_hex(raw: &str) -> Option<String> {
    let cleaned = raw
        .trim()
        .strip_prefix("sha256:")
        .or_else(|| raw.trim().strip_prefix("SHA256:"))
        .unwrap_or(raw.trim());
    let hex = cleaned.split_whitespace().next().unwrap_or("");
    if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(hex.to_ascii_lowercase())
    } else {
        None
    }
}

fn valid_repo(repo: &str) -> bool {
    let mut parts = repo.trim().split('/');
    let owner = parts.next().unwrap_or("");
    let name = parts.next().unwrap_or("");
    parts.next().is_none()
        && !owner.is_empty()
        && !name.is_empty()
        && owner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn platform_asset_hints() -> &'static [&'static str] {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        &["x86_64-pc-windows-msvc.exe", "windows-x86_64.exe", ".exe"]
    }
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        &["aarch64-pc-windows-msvc.exe", "windows-arm64.exe", ".exe"]
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        &["aarch64-apple-darwin"]
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        &["x86_64-apple-darwin"]
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        &["x86_64-unknown-linux-gnu"]
    }
}

fn agent(timeout_secs: u64) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent(USER_AGENT)
        .build()
}

fn fetch_sha256_sidecar(client: &ureq::Agent, url: &str) -> Result<String, String> {
    if !is_allowed_url(url) {
        return Err("URL tệp SHA-256 không hợp lệ (chỉ chấp nhận HTTPS hoặc mạng LAN).".into());
    }
    let body = client
        .get(url)
        .call()
        .map_err(|e| format!("Không tải được tệp SHA-256: {e}"))?
        .into_string()
        .map_err(|e| format!("Không đọc được tệp SHA-256: {e}"))?;
    valid_sha256_hex(&body).ok_or_else(|| "Định dạng SHA-256 không hợp lệ.".into())
}

fn select_gh_release_update(
    client: &ureq::Agent,
    release: &GhRelease,
) -> Result<Option<UpdateInfo>, String> {
    let version = release.tag_name.trim().trim_start_matches(['v', 'V']);
    if !is_newer(CURRENT_VERSION, version) {
        return Ok(None);
    }
    let hints = platform_asset_hints();
    let asset = hints
        .iter()
        .find_map(|hint| {
            release.assets.iter().find(|a| {
                let lower = a.name.to_ascii_lowercase();
                !lower.ends_with(".sha256")
                    && !lower.ends_with(".json")
                    && lower.contains(hint)
            })
        })
        .ok_or_else(|| {
            format!(
                "Phát hành v{version} chưa có bản dựng tương thích cho nền tảng này (cần tệp {}).",
                hints.first().copied().unwrap_or("binary")
            )
        })?;
    if !is_allowed_url(&asset.browser_download_url) {
        return Err("URL tải bản cập nhật không hợp lệ.".into());
    }
    // Prefer GitHub's native asset digest, else fetch matching `.sha256` sidecar.
    let sha256 = if let Some(d) = asset.digest.as_deref().and_then(valid_sha256_hex) {
        d
    } else {
        let sidecar_name = format!("{}.sha256", asset.name);
        let sidecar = release
            .assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(&sidecar_name))
            .ok_or_else(|| {
                format!("Bản phát hành v{version} thiếu tệp xác thực SHA-256 ({sidecar_name}).")
            })?;
        fetch_sha256_sidecar(client, &sidecar.browser_download_url)?
    };
    Ok(Some(UpdateInfo {
        version: version.into(),
        notes: release.body.trim().into(),
        download_url: asset.browser_download_url.clone(),
        asset_name: asset.name.clone(),
        sha256,
        size_bytes: Some(asset.size),
        html_url: release.html_url.clone(),
    }))
}

/// Checks for an available update. Returns `Ok(None)` when already up to date.
pub fn check_for_update(cfg: &OtaConfig) -> Result<Option<UpdateInfo>, String> {
    let client = agent(20);
    let custom = cfg.manifest_url.trim();
    if !custom.is_empty() {
        if !is_allowed_url(custom) {
            return Err("URL manifest phải dùng HTTPS (hoặc localhost/LAN).".into());
        }
        let manifest: ManifestJson = client
            .get(custom)
            .call()
            .map_err(|e| format!("Không kiểm tra được manifest OTA: {e}"))?
            .into_json()
            .map_err(|e| format!("Manifest OTA không đúng định dạng JSON: {e}"))?;
        let version = manifest.version.trim().trim_start_matches(['v', 'V']);
        if !is_newer(CURRENT_VERSION, version) {
            return Ok(None);
        }
        if !is_allowed_url(&manifest.url) {
            return Err("URL tải trong manifest phải dùng HTTPS (hoặc localhost/LAN).".into());
        }
        let sha256 = valid_sha256_hex(&manifest.sha256)
            .ok_or_else(|| "Manifest thiếu hoặc sai mã SHA-256 (cần 64 ký tự hex).".to_string())?;
        let asset_name = if manifest.asset_name.trim().is_empty() {
            manifest
                .url
                .rsplit('/')
                .next()
                .unwrap_or("android-dashboard-update.exe")
                .into()
        } else {
            manifest.asset_name.trim().into()
        };
        return Ok(Some(UpdateInfo {
            version: version.into(),
            notes: manifest.notes.trim().into(),
            download_url: manifest.url,
            asset_name,
            sha256,
            size_bytes: manifest.size_bytes,
            html_url: manifest.html_url,
        }));
    }

    let repo = cfg.repo.trim();
    if !valid_repo(repo) {
        return Err("Tên kho GitHub không hợp lệ (định dạng đúng: owner/repo).".into());
    }
    if cfg.include_prerelease {
        let url = format!("https://api.github.com/repos/{repo}/releases?per_page=10");
        let releases: Vec<GhRelease> = client
            .get(&url)
            .set("Accept", "application/vnd.github+json")
            .call()
            .map_err(|e| format!("Không kết nối được GitHub Releases: {e}"))?
            .into_json()
            .map_err(|e| format!("Phản hồi GitHub không hợp lệ: {e}"))?;
        let Some(latest) = releases.iter().find(|r| !r.draft) else {
            return Ok(None);
        };
        select_gh_release_update(&client, latest)
    } else {
        let url = format!("https://api.github.com/repos/{repo}/releases/latest");
        let release: GhRelease = match client
            .get(&url)
            .set("Accept", "application/vnd.github+json")
            .call()
        {
            Ok(resp) => resp
                .into_json()
                .map_err(|e| format!("Phản hồi GitHub không hợp lệ: {e}"))?,
            Err(ureq::Error::Status(404, _)) => return Ok(None),
            Err(e) => return Err(format!("Không kết nối được GitHub Releases: {e}")),
        };
        if release.draft || release.prerelease {
            return Ok(None);
        }
        select_gh_release_update(&client, &release)
    }
}

/// Downloads the verified update binary into `updates_dir()`.
pub fn download_and_verify(
    info: &UpdateInfo,
    on_progress: impl Fn(DownloadProgress),
) -> Result<PathBuf, String> {
    if !is_allowed_url(&info.download_url) {
        return Err("URL tải không hợp lệ.".into());
    }
    let expected = valid_sha256_hex(&info.sha256)
        .ok_or_else(|| "Mã SHA-256 không hợp lệ.".to_string())?;
    let dir = updates_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let safe_name: String = info
        .asset_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect();
    let dest = dir.join(if safe_name.is_empty() {
        format!("android-dashboard-{}.bin", info.version)
    } else {
        safe_name
    });
    let part = dest.with_extension("part");

    let client = agent(180);
    let resp = client
        .get(&info.download_url)
        .call()
        .map_err(|e| format!("Tải bản cập nhật thất bại: {e}"))?;
    let total = resp
        .header("content-length")
        .and_then(|v| v.parse::<u64>().ok())
        .or(info.size_bytes);
    if total.is_some_and(|t| t > MAX_DOWNLOAD_BYTES) {
        return Err("Tệp cập nhật vượt quá giới hạn dung lượng cho phép (150 MB).".into());
    }

    let mut reader = resp.into_reader();
    let mut file = File::create(&part).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut done = 0u64;
    let mut first_bytes = [0u8; 2];
    let mut first_len = 0usize;

    loop {
        let n = reader.read(&mut buf).map_err(|e| {
            let _ = fs::remove_file(&part);
            format!("Lỗi đọc dữ liệu tải về: {e}")
        })?;
        if n == 0 {
            break;
        }
        if first_len < 2 {
            let take = (2 - first_len).min(n);
            first_bytes[first_len..first_len + take].copy_from_slice(&buf[..take]);
            first_len += take;
        }
        done += n as u64;
        if done > MAX_DOWNLOAD_BYTES {
            let _ = fs::remove_file(&part);
            return Err("Tệp cập nhật vượt quá giới hạn dung lượng cho phép (150 MB).".into());
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(|e| {
            let _ = fs::remove_file(&part);
            format!("Lỗi ghi tệp tạm: {e}")
        })?;
        on_progress(DownloadProgress::Bytes { done, total });
    }
    file.flush().map_err(|e| e.to_string())?;
    drop(file);

    on_progress(DownloadProgress::Verifying);
    let actual = format!("{:x}", hasher.finalize());
    if actual != expected {
        let _ = fs::remove_file(&part);
        return Err(format!(
            "Sai mã SHA-256! Mong đợi {expected}, nhận được {actual}. Đã hủy tệp tải."
        ));
    }
    #[cfg(target_os = "windows")]
    if dest.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        && (first_len < 2 || &first_bytes != b"MZ")
    {
        let _ = fs::remove_file(&part);
        return Err("Tệp tải về không phải tệp thực thi Windows (.exe) hợp lệ.".into());
    }

    if dest.exists() {
        let _ = fs::remove_file(&dest);
    }
    fs::rename(&part, &dest).map_err(|e| e.to_string())?;
    Ok(dest)
}

pub fn backup_exe_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let mut name = exe.file_name()?.to_os_string();
    name.push(".bak");
    Some(exe.with_file_name(name))
}

pub fn has_rollback_backup() -> bool {
    backup_exe_path().is_some_and(|p| p.is_file())
}

/// Spawns a detached updater helper that replaces the running executable,
/// keeps a `.bak` rollback copy, and relaunches the app.
#[cfg(target_os = "windows")]
pub fn schedule_replace_and_restart(new_binary: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let current = std::env::current_exe().map_err(|e| e.to_string())?;
    let bak = backup_exe_path().ok_or("Không xác định được đường dẫn sao lưu.")?;
    if !new_binary.is_file() {
        return Err("Không tìm thấy tệp cập nhật đã tải.".into());
    }
    let pid = std::process::id();
    let script_path = updates_dir().join(format!("apply-ota-{pid}.cmd"));
    let script = format!(
        "@echo off\r\n\
         setlocal\r\n\
         set \"PID={pid}\"\r\n\
         set \"SRC={src}\"\r\n\
         set \"DST={dst}\"\r\n\
         set \"BAK={bak}\"\r\n\
         for /L %%i in (1,1,30) do (\r\n\
           tasklist /FI \"PID eq %PID%\" 2>NUL | find \"%PID%\" >NUL\r\n\
           if errorlevel 1 goto ready\r\n\
           ping -n 2 127.0.0.1 >NUL\r\n\
         )\r\n\
         :ready\r\n\
         if exist \"%BAK%\" del /F /Q \"%BAK%\" >NUL 2>&1\r\n\
         move /Y \"%DST%\" \"%BAK%\" >NUL 2>&1\r\n\
         if errorlevel 1 goto failed\r\n\
         move /Y \"%SRC%\" \"%DST%\" >NUL 2>&1\r\n\
         if errorlevel 1 (\r\n\
           move /Y \"%BAK%\" \"%DST%\" >NUL 2>&1\r\n\
           goto failed\r\n\
         )\r\n\
         start \"\" \"%DST%\"\r\n\
         :failed\r\n\
         del /F /Q \"%~f0\" >NUL 2>&1\r\n",
        src = new_binary.display(),
        dst = current.display(),
        bak = bak.display(),
    );
    fs::create_dir_all(updates_dir()).map_err(|e| e.to_string())?;
    fs::write(&script_path, script.as_bytes()).map_err(|e| e.to_string())?;
    Command::new("cmd.exe")
        .args(["/C", &script_path.display().to_string()])
        .creation_flags(0x08000000 | 0x00000200) // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP
        .spawn()
        .map_err(|e| format!("Không khởi chạy được trình thay thế OTA: {e}"))?;
    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub fn schedule_replace_and_restart(new_binary: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let current = std::env::current_exe().map_err(|e| e.to_string())?;
    let bak = backup_exe_path().ok_or("Không xác định được đường dẫn sao lưu.")?;
    if !new_binary.is_file() {
        return Err("Không tìm thấy tệp cập nhật đã tải.".into());
    }
    let staged = current.with_extension("ota-new");
    fs::copy(new_binary, &staged).map_err(|e| e.to_string())?;
    fs::set_permissions(&staged, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    let _ = fs::copy(&current, &bak);
    fs::rename(&staged, &current).map_err(|e| {
        let _ = fs::remove_file(&staged);
        e.to_string()
    })?;
    let _ = Command::new(&current).spawn();
    Ok(())
}

pub fn rollback_and_restart() -> Result<(), String> {
    let bak = backup_exe_path().ok_or("Không tìm thấy bản sao lưu trước đó.")?;
    if !bak.is_file() {
        return Err("Không có tệp .bak để khôi phục.".into());
    }
    let dir = updates_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let staged = dir.join("rollback-stage.exe");
    fs::copy(&bak, &staged).map_err(|e| format!("Không sao chép được bản sao lưu: {e}"))?;
    schedule_replace_and_restart(&staged)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer("0.1.0", "0.1.1"));
        assert!(is_newer("0.1.0", "v0.2.0"));
        assert!(is_newer("0.2.0-beta.1", "0.2.0"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.2.0", "0.1.9"));
        assert!(!is_newer("0.2.0", "0.2.0-rc.1"));
        assert_eq!(parse_semver("not-a-version"), None);
    }

    #[test]
    fn url_and_sha256_validation() {
        assert!(is_allowed_url("https://github.com/Khoavila12889/mi15ul"));
        assert!(is_allowed_url("http://127.0.0.1:8080/latest.json"));
        assert!(is_allowed_url("http://192.168.1.10/latest.json"));
        assert!(!is_allowed_url("http://evil.example.com/app.exe"));
        assert!(!is_allowed_url("file:///C:/foo.exe"));

        let h = "a".repeat(64);
        assert_eq!(valid_sha256_hex(&format!("sha256:{h}")), Some(h.clone()));
        assert_eq!(valid_sha256_hex(&format!("{h}  app.exe\n")), Some(h));
        assert_eq!(valid_sha256_hex("deadbeef"), None);
    }

    #[test]
    fn repo_validation() {
        assert!(valid_repo("Khoavila12889/mi15ul"));
        assert!(!valid_repo("https://github.com/a/b"));
        assert!(!valid_repo("onlyowner"));
        assert!(!valid_repo("a/b/c"));
    }
}
