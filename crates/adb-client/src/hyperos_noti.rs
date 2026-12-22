//! 7-layer HyperOS Push Notification Fix & Live FCM Delay Diagnostics.
//!
//! Addresses the real root causes of delayed notifications on Chinese HyperOS/MIUI ROMs:
//! 1. MILLET freezer exclusion (`MILLET_NO_RESTRICT_APP`)
//! 2. Android Doze whitelist (`dumpsys deviceidle whitelist +`)
//! 3. App Standby Bucket (`am set-standby-bucket <pkg> active`)
//! 4. Background Network policy (`cmd netpolicy add restrict-background-whitelist <uid>`)
//! 5. AppOps background/wakeup/MIUI Auto-Start permissions (`10008`, `10021`, `WAKE_LOCK`, etc.)
//! 6. Runtime `POST_NOTIFICATIONS` permission grant (Android 13+)
//! 7. Optional system sleep/freezer tuning (`power_supersave_mode_open`, `cached_apps_freezer`) + FCM heartbeat

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::hyperos::{
    self, NOTIFICATION_APPS, is_valid_package, parse_millet_list, resolve_adb_verified,
    run_adb_shell, safe_serial,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NotificationFixOptions {
    pub send_fcm_ping: bool,
    pub auto_include_gms: bool,
    pub tame_powerkeeper_sleep: bool,
    pub disable_cached_freezer: bool,
    pub dry_run: bool,
}

impl Default for NotificationFixOptions {
    fn default() -> Self {
        Self {
            send_fcm_ping: true,
            auto_include_gms: true,
            tame_powerkeeper_sleep: true,
            disable_cached_freezer: false,
            dry_run: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StandbyBucket {
    Exempted,
    Active,
    WorkingSet,
    Frequent,
    Rare,
    Restricted,
    Unknown(String),
}

impl StandbyBucket {
    pub fn label(&self) -> &'static str {
        match self {
            StandbyBucket::Exempted => "EXEMPTED",
            StandbyBucket::Active => "ACTIVE",
            StandbyBucket::WorkingSet => "WORKING_SET",
            StandbyBucket::Frequent => "FREQUENT",
            StandbyBucket::Rare => "RARE",
            StandbyBucket::Restricted => "RESTRICTED",
            StandbyBucket::Unknown(_) => "UNKNOWN",
        }
    }

    pub fn is_healthy(&self) -> bool {
        matches!(self, StandbyBucket::Exempted | StandbyBucket::Active)
    }
}

impl Default for StandbyBucket {
    fn default() -> Self {
        StandbyBucket::Unknown(String::new())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FcmConnectionState {
    #[default]
    Unknown,
    Connected,
    Disconnected,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppNotiHealth {
    pub package: String,
    pub name: String,
    pub category: String,
    pub installed: bool,
    pub in_millet: bool,
    pub in_doze: bool,
    pub in_netpolicy: bool,
    pub appops_bg_ok: bool,
    #[serde(default)]
    pub miui_autostart_ok: Option<bool>,
    #[serde(default)]
    pub greezer_exempt: bool,
    #[serde(default)]
    pub greezer_frozen_secs: u64,
    pub process_running: bool,
    pub bucket: StandbyBucket,
    pub uid: Option<String>,
}

impl AppNotiHealth {
    /// Returns true if the installed app passes all key background & notification layers.
    pub fn is_healthy(&self) -> bool {
        self.installed
            && self.in_millet
            && self.in_doze
            && self.in_netpolicy
            && self.appops_bg_ok
            && self.bucket.is_healthy()
            && self.miui_autostart_ok != Some(false)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FcmHealthReport {
    pub gms_installed: bool,
    pub gsf_installed: bool,
    pub gms_persistent_running: bool,
    #[serde(default)]
    pub fcm_connection: FcmConnectionState,
    #[serde(default)]
    pub fcm_endpoint: String,
    #[serde(default)]
    pub fcm_heartbeat: String,
    #[serde(default)]
    pub fcm_last_ping: String,
    #[serde(default)]
    pub greezer_enabled: bool,
    #[serde(default)]
    pub gms_greezer_exempt: bool,
    pub gms_in_millet: bool,
    pub gms_in_doze: bool,
    pub gms_in_netpolicy: bool,
    pub gms_bucket: StandbyBucket,
    pub device_idle_state: String,
    pub cached_apps_freezer: String,
    pub data_saver_enabled: bool,
    pub powerkeeper_running: bool,
    pub bottlenecks: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct NotiDiagnosticsReport {
    pub fcm: FcmHealthReport,
    pub apps: Vec<AppNotiHealth>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DeepNotificationFixReport {
    pub millet_ok: bool,
    pub millet_total: usize,
    pub doze_ok: usize,
    pub netpolicy_ok: usize,
    pub bucket_ok: usize,
    pub appops_ok: usize,
    pub perm_ok: usize,
    #[serde(default)]
    pub perm_applicable: usize,
    #[serde(default)]
    pub security_exception_detected: bool,
    #[serde(default)]
    pub powerkeeper_tamed: Option<bool>,
    #[serde(default)]
    pub freezer_disabled: Option<bool>,
    pub fcm_ping_sent: bool,
    pub total_pkgs: usize,
    pub dry_run_cmds: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct NotiBackupRecord {
    pub saved_at_epoch: u64,
    pub millet_original: String,
    pub cached_freezer_original: String,
    #[serde(default)]
    pub power_supersave_original: String,
    #[serde(default)]
    pub miui_sleep_mode_original: String,
    pub touched_packages: Vec<String>,
    pub whitelisted_uids: Vec<String>,
    #[serde(default)]
    pub added_doze_packages: Vec<String>,
    #[serde(default)]
    pub added_netpolicy_uids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HyperOsNotiScreen {
    AutoStart,
    BatteryNoRestrict,
    GoogleBasicServices,
    AppDetails(String),
}

// ---------------------------------------------------------------------------
// Storage Helpers
// ---------------------------------------------------------------------------

fn unix_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn noti_backup_path(serial: &str) -> PathBuf {
    hyperos::default_backups_dir().join(format!("{}_noti_backup.json", safe_serial(serial)))
}

pub fn has_noti_backup(serial: &str) -> bool {
    noti_backup_path(serial).is_file()
}

fn load_noti_backup(serial: &str) -> Option<NotiBackupRecord> {
    let p = noti_backup_path(serial);
    fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str::<NotiBackupRecord>(&s).ok())
}

fn save_noti_backup(serial: &str, rec: &NotiBackupRecord) {
    let p = noti_backup_path(serial);
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(rec) {
        let _ = fs::write(p, bytes);
    }
}

fn remove_noti_backup(serial: &str) {
    let p = noti_backup_path(serial);
    let _ = fs::remove_file(p);
}

// ---------------------------------------------------------------------------
// Pure Parsers & Diagnostic Helpers (Unit Tested)
// ---------------------------------------------------------------------------

/// Parses `pm list packages -U` output strictly per line (`package:<pkg> uid:<num>`),
/// preventing `<pkg>` from colliding with `<pkg>.overlay`.
pub fn parse_package_uid_map(raw: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("package:") else {
            continue;
        };
        let mut pkg = None;
        let mut uid = None;
        for token in rest.split_whitespace() {
            if pkg.is_none() {
                if is_valid_package(token) {
                    pkg = Some(token.to_string());
                } else {
                    break;
                }
            } else if let Some(u) = token.strip_prefix("uid:") {
                if !u.is_empty() && u.bytes().all(|b| b.is_ascii_digit()) {
                    uid = Some(u.to_string());
                    break;
                }
            }
        }
        if let (Some(p), Some(u)) = (pkg, uid) {
            map.insert(p, u);
        }
    }
    map
}

/// Filters `pkgs` against installed `uid_map`, preserving order and counting skipped items.
pub fn filter_installed_packages(
    pkgs: &[String],
    uid_map: &HashMap<String, String>,
) -> (Vec<String>, usize) {
    let mut installed = Vec::new();
    let mut skipped = 0usize;
    for p in pkgs {
        if uid_map.contains_key(p) {
            installed.push(p.clone());
        } else {
            skipped += 1;
        }
    }
    (installed, skipped)
}

/// Parses `dumpsys deviceidle whitelist` output (`user,<pkg>,<uid>`, `system-exemption,<pkg>,<uid>`, ...).
pub fn parse_deviceidle_whitelist(raw: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split(',');
        let _tag = parts.next();
        if let Some(pkg_part) = parts.next() {
            let pkg = pkg_part.trim();
            if is_valid_package(pkg) {
                out.insert(pkg.to_string());
            }
        }
    }
    out
}

/// Parses only `user,<pkg>,<uid>` entries from `dumpsys deviceidle whitelist`
/// so rollback never strips system/pre-existing user whitelist entries.
pub fn parse_deviceidle_user_whitelist(raw: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        let mut parts = trimmed.split(',');
        if let (Some(tag), Some(pkg_part)) = (parts.next(), parts.next()) {
            if tag.trim().eq_ignore_ascii_case("user") {
                let pkg = pkg_part.trim();
                if is_valid_package(pkg) {
                    out.insert(pkg.to_string());
                }
            }
        }
    }
    out
}

/// Parses `ps -A -o NAME` output into normalized lowercase process names,
/// avoiding substring false positives (e.g. `com.a.b` matching `com.a.b.overlay`).
pub fn parse_running_processes(raw: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("name") || trimmed.starts_with('[') {
            continue;
        }
        if let Some(tok) = trimmed.split_whitespace().next() {
            if !tok.is_empty() && !tok.starts_with('[') {
                out.insert(tok.to_ascii_lowercase());
            }
        }
    }
    out
}

/// Checks whether `pkg` has an exact main process or `<pkg>:<subproc>` process running.
pub fn is_package_process_running(procs: &HashSet<String>, pkg: &str) -> bool {
    let p = pkg.to_ascii_lowercase();
    if procs.contains(&p) {
        return true;
    }
    let prefix = format!("{p}:");
    procs.iter().any(|name| name.starts_with(&prefix))
}

/// Strictly parses `cmd appops get <pkg> <OP>` output.
/// Returns `Some(true)` on `allow`, `Some(false)` on `ignore`/`deny`/`foreground`,
/// and `None` on `No operations.`, `default`, errors, or empty output.
pub fn parse_appop_allowed(raw: &str) -> Option<bool> {
    let low = raw.to_ascii_lowercase();
    let trimmed = low.trim();
    if trimmed.is_empty()
        || trimmed.contains("no operations")
        || trimmed.contains("error:")
        || trimmed.contains("exception")
    {
        return None;
    }
    if trimmed.contains(": allow") || trimmed == "allow" {
        return Some(true);
    }
    if trimmed.contains(": ignore")
        || trimmed.contains(": deny")
        || trimmed.contains(": foreground")
        || trimmed == "ignore"
        || trimmed == "deny"
    {
        return Some(false);
    }
    None
}

/// Parses `dumpsys activity service com.google.android.gms/.gcm.GcmService` output
/// to detect live FCM socket connectivity (essential on HyperOS 4.0 / Android 16+ where
/// GcmService runs inside `com.google.android.gms` instead of `com.google.android.gms.persistent`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GcmServiceStatus {
    pub service_running: bool,
    pub connection: FcmConnectionState,
    pub endpoint: String,
    pub heartbeat: String,
    pub last_ping: String,
}

pub fn parse_gcm_service_dump(raw: &str) -> GcmServiceStatus {
    let mut st = GcmServiceStatus::default();
    if raw.trim().is_empty() || raw.contains("(nothing)") {
        return st;
    }
    let mut saw_client = false;
    for line in raw.lines() {
        let t = line.trim();
        if t.starts_with("SERVICE com.google.android.gms/.gcm.GcmService")
            && t.contains("pid=")
            && !t.contains("pid=0")
        {
            st.service_running = true;
        }
        if t.starts_with("Client:") {
            saw_client = true;
        }
        if let Some(rest) = t.strip_prefix("connected=") {
            let val = rest.trim();
            if !val.is_empty()
                && !val.eq_ignore_ascii_case("false")
                && !val.eq_ignore_ascii_case("null")
                && !val.eq_ignore_ascii_case("none")
            {
                st.connection = FcmConnectionState::Connected;
                st.endpoint = val.replace(",port=", ":");
            } else {
                st.connection = FcmConnectionState::Disconnected;
            }
        } else if t.eq_ignore_ascii_case("Not connected")
            || t.starts_with("Not connected ")
            || t.starts_with("disconnected")
        {
            if st.connection != FcmConnectionState::Connected {
                st.connection = FcmConnectionState::Disconnected;
            }
        } else if let Some(rest) = t.strip_prefix("Heartbeat:") {
            if st.heartbeat.is_empty() {
                st.heartbeat = rest.trim().to_string();
            }
        } else if let Some(rest) = t.strip_prefix("Last ping:") {
            if st.last_ping.is_empty() {
                st.last_ping = rest.trim().to_string();
            }
        }
    }
    if saw_client && st.connection == FcmConnectionState::Unknown {
        st.connection = FcmConnectionState::Disconnected;
    }
    st
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GreezerAppStats {
    pub exempt: bool,
    pub frozen_secs: u64,
}

#[derive(Clone, Debug, Default)]
pub struct GreezerSummary {
    pub enabled: bool,
    pub apps: HashMap<String, GreezerAppStats>,
}

/// Parses filtered `dumpsys greezer` output to verify whether HyperOS GreezeManager
/// actually honors `NO_RESTRICT_APP` for each package (ignoring isolated `uid >= 90000` entries).
pub fn parse_greezer_dump(raw: &str) -> GreezerSummary {
    let mut out = GreezerSummary::default();
    let mut current_pkg: Option<String> = None;

    for line in raw.lines() {
        let t = line.trim();
        if t.starts_with("enable=true") || t.starts_with("MilletEnable=true") {
            out.enabled = true;
            continue;
        }
        if t.starts_with('[') {
            if let Some((pkg_part, rest)) = t.strip_prefix('[').and_then(|s| s.split_once(']')) {
                let pkg = pkg_part.trim();
                let uid_num: Option<u32> = rest
                    .split_whitespace()
                    .find_map(|tok| tok.strip_prefix("uid="))
                    .and_then(|u| u.parse().ok());
                if is_valid_package(pkg) && uid_num.is_none_or(|u| u < 90000) {
                    current_pkg = Some(pkg.to_string());
                    out.apps.entry(pkg.to_string()).or_default();
                } else {
                    current_pkg = None;
                }
            } else {
                current_pkg = None;
            }
            continue;
        }
        if let Some(ref pkg) = current_pkg {
            if let Some(st) = out.apps.get_mut(pkg) {
                if let Some(fz) = t.strip_prefix("frozen=") {
                    let digits: String = fz.chars().take_while(|c| c.is_ascii_digit()).collect();
                    if let Ok(secs) = digits.parse::<u64>() {
                        st.frozen_secs = secs;
                    }
                } else if t.starts_with("latestNoControl:") && t.contains("NO_RESTRICT_APP") {
                    st.exempt = true;
                }
            }
        }
    }
    out
}

/// Parses `cmd netpolicy list restrict-background-whitelist` output for numeric UIDs.
pub fn parse_netpolicy_uids(raw: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        let body = if trimmed
            .to_ascii_lowercase()
            .starts_with("restrict background whitelisted uids")
        {
            trimmed.split_once(':').map(|(_, r)| r).unwrap_or("")
        } else {
            trimmed
        };
        for token in body.split(|c: char| !c.is_ascii_digit()) {
            if !token.is_empty() {
                out.insert(token.to_string());
            }
        }
    }
    out
}

/// Parses Android `am get-standby-bucket <pkg>` values (numeric or string).
pub fn parse_standby_bucket(raw: &str) -> StandbyBucket {
    let token = raw
        .lines()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or("")
        .to_ascii_lowercase();

    match token.as_str() {
        "5" | "exempted" => StandbyBucket::Exempted,
        "10" | "active" => StandbyBucket::Active,
        "20" | "working_set" | "workingset" => StandbyBucket::WorkingSet,
        "30" | "frequent" => StandbyBucket::Frequent,
        "40" | "rare" => StandbyBucket::Rare,
        "45" | "50" | "restricted" | "never" => StandbyBucket::Restricted,
        other => StandbyBucket::Unknown(other.to_string()),
    }
}

/// Evaluates real HyperOS FCM + background bottlenecks and returns clear Vietnamese reasons.
pub fn evaluate_fcm_bottlenecks(fcm: &FcmHealthReport) -> Vec<String> {
    let mut issues = Vec::new();
    if !fcm.gms_installed || !fcm.gsf_installed {
        issues.push(
            "Thiếu Google Play Services (GMS) hoặc GSF — hãy bật Dịch vụ Google cơ bản trong Cài đặt.".into(),
        );
    } else {
        match fcm.fcm_connection {
            FcmConnectionState::Connected => {}
            FcmConnectionState::Disconnected => {
                issues.push(
                    "FCM (GcmService) hiện KHÔNG kết nối tới mtalk.google.com:5228 — hãy bấm [Đánh thức FCM ngay] hoặc kiểm tra mạng/VPN.".into(),
                );
            }
            FcmConnectionState::Unknown => {
                if !fcm.gms_persistent_running {
                    issues.push(
                        "Tiến trình đẩy FCM (GMS/GcmService) KHÔNG chạy nền — push Google/Zalo/Ngân hàng sẽ đến rất trễ khi tắt màn hình.".into(),
                    );
                }
            }
        }
        if !fcm.gms_in_millet {
            issues.push("GMS (com.google.android.gms) chưa nằm trong MILLET_NO_RESTRICT_APP — HyperOS có thể đóng băng FCM.".into());
        }
        if !fcm.gms_in_doze {
            issues.push("GMS chưa nằm trong Doze Whitelist — Android Doze sẽ gom/trì hoãn push khi máy ngủ sâu.".into());
        }
        if !fcm.gms_in_netpolicy {
            issues.push("GMS chưa được ưu tiên mạng nền (NetPolicy Restrict-Background Whitelist).".into());
        }
        if !fcm.gms_bucket.is_healthy() && !matches!(fcm.gms_bucket, StandbyBucket::Unknown(ref s) if s.is_empty()) {
            issues.push(format!(
                "GMS đang bị hạ Standby Bucket ({}) — cần nâng lên ACTIVE.",
                fcm.gms_bucket.label()
            ));
        }
    }
    if fcm.data_saver_enabled {
        issues.push("Đang bật Trình tiết kiệm dữ liệu (Data Saver) — mạng nền của app chưa whitelist sẽ bị chặn.".into());
    }
    if fcm.powerkeeper_running {
        let gms_protected = fcm.gms_installed
            && fcm.gms_in_millet
            && fcm.gms_in_doze
            && fcm.gms_in_netpolicy
            && fcm.gms_bucket.is_healthy()
            && (!fcm.greezer_enabled || fcm.gms_greezer_exempt)
            && (fcm.fcm_connection == FcmConnectionState::Connected
                || (fcm.fcm_connection == FcmConnectionState::Unknown && fcm.gms_persistent_running));
        if !gms_protected {
            issues.push(
                "PowerKeeper (com.miui.powerkeeper) đang chạy và GMS chưa được miễn trừ đầy đủ — hãy chạy [Áp dụng Fix Thông báo 7 tầng] + [Mở Tự khởi chạy] & [Không hạn chế pin].".into(),
            );
        }
    }
    issues
}

pub fn plan_noti_dry_run_commands(
    serial: &str,
    packages: &[String],
    opts: &NotificationFixOptions,
) -> Vec<String> {
    let mut cmds = Vec::new();
    let mut effective = packages.to_vec();
    if opts.auto_include_gms {
        for gms in ["com.google.android.gms", "com.google.android.gsf"] {
            if !effective.iter().any(|p| p == gms) {
                effective.insert(0, gms.to_string());
            }
        }
    }

    cmds.push(format!(
        "adb -s {serial} shell settings put system MILLET_NO_RESTRICT_APP '<merged_with_{}_pkgs>'",
        effective.len()
    ));
    for pkg in &effective {
        cmds.push(format!(
            "adb -s {serial} shell \"dumpsys deviceidle whitelist +{pkg}; am set-standby-bucket {pkg} active; cmd netpolicy add restrict-background-whitelist <uid({pkg})>; cmd appops set {pkg} RUN_IN_BACKGROUND allow; cmd appops set {pkg} RUN_ANY_IN_BACKGROUND allow; cmd appops set {pkg} WAKE_LOCK allow; cmd appops set {pkg} START_FOREGROUND allow; cmd appops set {pkg} POST_NOTIFICATION allow; cmd appops set {pkg} SCHEDULE_EXACT_ALARM allow; cmd appops set {pkg} 10008 allow; cmd appops set {pkg} 10021 allow; pm grant {pkg} android.permission.POST_NOTIFICATIONS\""
        ));
    }
    if opts.tame_powerkeeper_sleep {
        cmds.push(format!(
            "adb -s {serial} shell \"settings put system power_supersave_mode_open 0; settings put system miui_power_sleep_mode 0\""
        ));
    }
    if opts.disable_cached_freezer {
        cmds.push(format!(
            "adb -s {serial} shell settings put global cached_apps_freezer disabled"
        ));
    }
    if opts.send_fcm_ping {
        cmds.push(format!(
            "adb -s {serial} shell \"am broadcast -a com.google.android.intent.action.GTALK_HEARTBEAT -p com.google.android.gms; am broadcast -a com.google.android.intent.action.MCS_HEARTBEAT -p com.google.android.gms\""
        ));
    }
    cmds
}

// ---------------------------------------------------------------------------
// Live ADB Operations
// ---------------------------------------------------------------------------

pub fn diagnose_notifications(
    adb_bin: Option<&str>,
    serial: &str,
    extra_pkgs: &[String],
) -> Result<NotiDiagnosticsReport, String> {
    let adb = resolve_adb_verified(adb_bin);

    let batch1 = r#"
echo "===PKGS==="
pm list packages -U --user 0 2>/dev/null || pm list packages -U 2>/dev/null
echo "===MILLET==="
settings get system MILLET_NO_RESTRICT_APP 2>/dev/null
echo "===DOZE==="
dumpsys deviceidle whitelist 2>/dev/null
echo "===NETPOLICY==="
cmd netpolicy list restrict-background-whitelist 2>/dev/null
echo "===DATASAVER==="
cmd netpolicy get restrict-background 2>/dev/null
echo "===SYS==="
echo "FREEZER=$(settings get global cached_apps_freezer 2>/dev/null)"
echo "IDLE=$(dumpsys deviceidle get deep 2>/dev/null)"
echo "===PS==="
ps -A -o NAME 2>/dev/null || ps -A 2>/dev/null
echo "===GCM==="
dumpsys activity service com.google.android.gms/.gcm.GcmService 2>/dev/null | head -n 25
echo "===GREEZER==="
dumpsys greezer 2>/dev/null | grep -E "enable=|MilletEnable=|\] uid=|frozen=|latestNoControl:"
"#;

    let (ok, out1) = run_adb_shell(&adb, serial, batch1, Duration::from_secs(20))?;
    if !ok && !out1.contains("===PKGS===") {
        return Err(format!("Không quét được chẩn đoán thông báo: {out1}"));
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Sec {
        None,
        Pkgs,
        Millet,
        Doze,
        Netpolicy,
        DataSaver,
        Sys,
        Ps,
        Gcm,
        Greezer,
    }
    let mut sec = Sec::None;
    let mut pkgs_raw = String::new();
    let mut millet_raw = String::new();
    let mut doze_raw = String::new();
    let mut netpolicy_raw = String::new();
    let mut datasaver_raw = String::new();
    let mut cached_freezer = String::new();
    let mut device_idle = String::new();
    let mut ps_raw = String::new();
    let mut gcm_raw = String::new();
    let mut greezer_raw = String::new();

    for line in out1.lines() {
        let t = line.trim_end_matches('\r');
        match t.trim() {
            "===PKGS===" => { sec = Sec::Pkgs; continue; }
            "===MILLET===" => { sec = Sec::Millet; continue; }
            "===DOZE===" => { sec = Sec::Doze; continue; }
            "===NETPOLICY===" => { sec = Sec::Netpolicy; continue; }
            "===DATASAVER===" => { sec = Sec::DataSaver; continue; }
            "===SYS===" => { sec = Sec::Sys; continue; }
            "===PS===" => { sec = Sec::Ps; continue; }
            "===GCM===" => { sec = Sec::Gcm; continue; }
            "===GREEZER===" => { sec = Sec::Greezer; continue; }
            _ => {}
        }
        match sec {
            Sec::Pkgs => { pkgs_raw.push_str(t); pkgs_raw.push('\n'); }
            Sec::Millet => { millet_raw.push_str(t); }
            Sec::Doze => { doze_raw.push_str(t); doze_raw.push('\n'); }
            Sec::Netpolicy => { netpolicy_raw.push_str(t); netpolicy_raw.push('\n'); }
            Sec::DataSaver => { datasaver_raw.push_str(t); datasaver_raw.push('\n'); }
            Sec::Sys => {
                if let Some(v) = t.strip_prefix("FREEZER=") {
                    cached_freezer = if v.trim() == "null" { "device_config/default".into() } else { v.trim().to_string() };
                } else if let Some(v) = t.strip_prefix("IDLE=") {
                    device_idle = v.trim().to_string();
                }
            }
            Sec::Ps => { ps_raw.push_str(t); ps_raw.push('\n'); }
            Sec::Gcm => { gcm_raw.push_str(t); gcm_raw.push('\n'); }
            Sec::Greezer => { greezer_raw.push_str(t); greezer_raw.push('\n'); }
            Sec::None => {}
        }
    }

    let uid_map = parse_package_uid_map(&pkgs_raw);
    let millet_set: HashSet<String> = parse_millet_list(&millet_raw).into_iter().collect();
    let doze_set = parse_deviceidle_whitelist(&doze_raw);
    let net_uids = parse_netpolicy_uids(&netpolicy_raw);
    let running_procs = parse_running_processes(&ps_raw);
    let gcm_status = parse_gcm_service_dump(&gcm_raw);
    let greezer = parse_greezer_dump(&greezer_raw);

    // Build target app list: NOTIFICATION_APPS + valid custom extra_pkgs
    let mut targets: Vec<(String, String, String)> = NOTIFICATION_APPS
        .iter()
        .map(|a| (a.package.to_string(), a.name.to_string(), a.category.to_string()))
        .collect();
    for raw in extra_pkgs {
        let p = raw.trim();
        if is_valid_package(p) && !targets.iter().any(|(pkg, _, _)| pkg == p) {
            targets.push((p.to_string(), p.to_string(), "Tùy chọn".to_string()));
        }
    }

    let installed_pkgs: Vec<String> = targets
        .iter()
        .filter(|(p, _, _)| uid_map.contains_key(p))
        .map(|(p, _, _)| p.clone())
        .collect();

    // Batch query standby-bucket, RUN_ANY_IN_BACKGROUND, and MIUI Auto-Start (10008) for installed target apps only
    let mut bucket_map: HashMap<String, StandbyBucket> = HashMap::new();
    let mut ops_map: HashMap<String, bool> = HashMap::new();
    let mut autostart_map: HashMap<String, Option<bool>> = HashMap::new();
    if !installed_pkgs.is_empty() {
        let pkg_list_str = installed_pkgs.join(" ");
        let batch2 = format!(
            "for p in {pkg_list_str}; do \
               b=$(am get-standby-bucket \"$p\" 2>/dev/null | tr '\\n' ' '); \
               o=$(cmd appops get \"$p\" RUN_ANY_IN_BACKGROUND 2>/dev/null | tr '\\n' ' '); \
               a=$(cmd appops get \"$p\" 10008 2>/dev/null | tr '\\n' ' '); \
               echo \"APP:$p|$b|$o|$a\"; \
             done"
        );
        if let Ok((_, out2)) = run_adb_shell(&adb, serial, &batch2, Duration::from_secs(30)) {
            for line in out2.lines() {
                if let Some(rest) = line.trim().strip_prefix("APP:") {
                    let parts: Vec<&str> = rest.splitn(4, '|').collect();
                    if parts.len() >= 3 {
                        let pkg = parts[0].trim().to_string();
                        let b = parse_standby_bucket(parts[1]);
                        let bg_ok = parse_appop_allowed(parts[2]).unwrap_or(false);
                        let auto_ok = parts.get(3).and_then(|s| parse_appop_allowed(s));
                        bucket_map.insert(pkg.clone(), b);
                        ops_map.insert(pkg.clone(), bg_ok);
                        autostart_map.insert(pkg, auto_ok);
                    }
                }
            }
        }
    }

    let mut apps = Vec::with_capacity(targets.len());
    for (pkg, name, cat) in targets {
        let uid = uid_map.get(&pkg).cloned();
        let installed = uid.is_some();
        let in_netpolicy = uid.as_ref().is_some_and(|u| net_uids.contains(u));
        let in_millet = millet_set.contains(&pkg);
        let in_doze = doze_set.contains(&pkg);
        let bucket = bucket_map.get(&pkg).cloned().unwrap_or_default();
        let appops_bg_ok = ops_map.get(&pkg).copied().unwrap_or(false);
        let miui_autostart_ok = autostart_map.get(&pkg).copied().flatten();
        let gz_app = greezer.apps.get(&pkg);
        let greezer_exempt = gz_app.is_some_and(|g| g.exempt);
        let greezer_frozen_secs = gz_app.map_or(0, |g| g.frozen_secs);
        let process_running = installed && is_package_process_running(&running_procs, &pkg);
        apps.push(AppNotiHealth {
            package: pkg,
            name,
            category: cat,
            installed,
            in_millet,
            in_doze,
            in_netpolicy,
            appops_bg_ok,
            miui_autostart_ok,
            greezer_exempt,
            greezer_frozen_secs,
            process_running,
            bucket,
            uid,
        });
    }

    let gms_uid = uid_map.get("com.google.android.gms");
    let gms_running = gcm_status.service_running
        || running_procs.contains("com.google.android.gms.persistent")
        || is_package_process_running(&running_procs, "com.google.android.gms");
    let gms_greezer_exempt = greezer
        .apps
        .get("com.google.android.gms")
        .is_some_and(|g| g.exempt);
    let mut fcm = FcmHealthReport {
        gms_installed: gms_uid.is_some(),
        gsf_installed: uid_map.contains_key("com.google.android.gsf"),
        gms_persistent_running: gms_running,
        fcm_connection: gcm_status.connection,
        fcm_endpoint: gcm_status.endpoint,
        fcm_heartbeat: gcm_status.heartbeat,
        fcm_last_ping: gcm_status.last_ping,
        greezer_enabled: greezer.enabled,
        gms_greezer_exempt,
        gms_in_millet: millet_set.contains("com.google.android.gms"),
        gms_in_doze: doze_set.contains("com.google.android.gms"),
        gms_in_netpolicy: gms_uid.is_some_and(|u| net_uids.contains(u)),
        gms_bucket: bucket_map
            .get("com.google.android.gms")
            .cloned()
            .unwrap_or_default(),
        device_idle_state: device_idle,
        cached_apps_freezer: cached_freezer,
        data_saver_enabled: datasaver_raw.to_ascii_lowercase().contains("enabled"),
        powerkeeper_running: is_package_process_running(&running_procs, "com.miui.powerkeeper"),
        bottlenecks: Vec::new(),
    };
    fcm.bottlenecks = evaluate_fcm_bottlenecks(&fcm);

    Ok(NotiDiagnosticsReport { fcm, apps })
}

pub fn apply_deep_notification_fix(
    adb_bin: Option<&str>,
    serial: &str,
    packages: &[String],
    opts: &NotificationFixOptions,
    mut on_log: impl FnMut(String),
) -> Result<DeepNotificationFixReport, String> {
    let mut clean_pkgs = Vec::new();
    for p in packages {
        let pkg = p.trim();
        if pkg.is_empty() {
            continue;
        }
        if !is_valid_package(pkg) {
            return Err(format!("Tên package không hợp lệ: {pkg}"));
        }
        if !clean_pkgs.iter().any(|x| x == pkg) {
            clean_pkgs.push(pkg.to_string());
        }
    }
    if clean_pkgs.is_empty() && !opts.auto_include_gms {
        return Err("Chưa chọn ứng dụng nào để tối ưu thông báo.".into());
    }

    if opts.dry_run {
        let cmds = plan_noti_dry_run_commands(serial, &clean_pkgs, opts);
        for c in &cmds {
            on_log(format!("[DRY-RUN] {c}"));
        }
        return Ok(DeepNotificationFixReport {
            total_pkgs: clean_pkgs.len(),
            dry_run_cmds: cmds,
            ..Default::default()
        });
    }

    let adb = resolve_adb_verified(adb_bin);

    // Single pre-flight shell call to gather packages, SDK, MILLET, freezer, sleep settings,
    // pre-existing Doze user whitelist, and pre-existing NetPolicy UIDs.
    let preflight = r#"
echo "===SDK==="
getprop ro.build.version.sdk 2>/dev/null
echo "===PKGS==="
pm list packages -U --user 0 2>/dev/null || pm list packages -U 2>/dev/null
echo "===MILLET==="
settings get system MILLET_NO_RESTRICT_APP 2>/dev/null
echo "===FREEZER==="
settings get global cached_apps_freezer 2>/dev/null
echo "===SUPERSAVE==="
settings get system power_supersave_mode_open 2>/dev/null
echo "===SLEEPMODE==="
settings get system miui_power_sleep_mode 2>/dev/null
echo "===DOZE==="
dumpsys deviceidle whitelist 2>/dev/null
echo "===NETPOLICY==="
cmd netpolicy list restrict-background-whitelist 2>/dev/null
"#;
    let (_, pre_out) = run_adb_shell(&adb, serial, preflight, Duration::from_secs(20))?;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum PreSec {
        None,
        Sdk,
        Pkgs,
        Millet,
        Freezer,
        SuperSave,
        SleepMode,
        Doze,
        Netpolicy,
    }
    let mut psec = PreSec::None;
    let mut sdk_raw = String::new();
    let mut pkgs_raw = String::new();
    let mut current_millet = String::new();
    let mut current_freezer = String::new();
    let mut current_supersave = String::new();
    let mut current_sleepmode = String::new();
    let mut pre_doze_raw = String::new();
    let mut pre_net_raw = String::new();

    for line in pre_out.lines() {
        let t = line.trim_end_matches('\r');
        match t.trim() {
            "===SDK===" => { psec = PreSec::Sdk; continue; }
            "===PKGS===" => { psec = PreSec::Pkgs; continue; }
            "===MILLET===" => { psec = PreSec::Millet; continue; }
            "===FREEZER===" => { psec = PreSec::Freezer; continue; }
            "===SUPERSAVE===" => { psec = PreSec::SuperSave; continue; }
            "===SLEEPMODE===" => { psec = PreSec::SleepMode; continue; }
            "===DOZE===" => { psec = PreSec::Doze; continue; }
            "===NETPOLICY===" => { psec = PreSec::Netpolicy; continue; }
            _ => {}
        }
        match psec {
            PreSec::Sdk => sdk_raw.push_str(t.trim()),
            PreSec::Pkgs => { pkgs_raw.push_str(t); pkgs_raw.push('\n'); }
            PreSec::Millet => current_millet.push_str(t.trim()),
            PreSec::Freezer => current_freezer.push_str(t.trim()),
            PreSec::SuperSave => current_supersave.push_str(t.trim()),
            PreSec::SleepMode => current_sleepmode.push_str(t.trim()),
            PreSec::Doze => { pre_doze_raw.push_str(t); pre_doze_raw.push('\n'); }
            PreSec::Netpolicy => { pre_net_raw.push_str(t); pre_net_raw.push('\n'); }
            PreSec::None => {}
        }
    }

    let clean_setting = |s: &str| {
        let t = s.trim();
        if t.eq_ignore_ascii_case("null") { String::new() } else { t.to_string() }
    };
    let current_millet = clean_setting(&current_millet);
    let current_freezer = clean_setting(&current_freezer);
    let current_supersave = clean_setting(&current_supersave);
    let current_sleepmode = clean_setting(&current_sleepmode);
    let sdk_int: u32 = sdk_raw.trim().parse().unwrap_or(33);
    let uid_map = parse_package_uid_map(&pkgs_raw);
    let pre_doze_user = parse_deviceidle_user_whitelist(&pre_doze_raw);
    let pre_net_uids = parse_netpolicy_uids(&pre_net_raw);

    if opts.auto_include_gms {
        for gms in ["com.google.android.gsf", "com.google.android.gms"] {
            if uid_map.contains_key(gms) && !clean_pkgs.iter().any(|x| x == gms) {
                clean_pkgs.insert(0, gms.to_string());
            }
        }
    }
    let (installed_pkgs, skipped_uninstalled) = filter_installed_packages(&clean_pkgs, &uid_map);
    if skipped_uninstalled > 0 {
        on_log(format!(
            "[Bộ lọc] Đã bỏ qua {skipped_uninstalled} ứng dụng chưa cài trên máy - chỉ tối ưu {} ứng dụng đang cài.",
            installed_pkgs.len()
        ));
    }
    let clean_pkgs = installed_pkgs;
    if clean_pkgs.is_empty() {
        return Err("Không có ứng dụng nào trong danh sách đã chọn đang được cài trên điện thoại.".into());
    }

    // Create or merge backup record (preserves original baseline, merges newly touched pkgs/UIDs,
    // and only marks Doze/NetPolicy entries that were NOT already whitelisted before we ran).
    let mut rec = match load_noti_backup(serial) {
        Some(existing) => existing,
        None => {
            on_log("[Backup] Đã sao lưu cấu hình thông báo gốc trước khi tối ưu 7 tầng.".into());
            NotiBackupRecord {
                saved_at_epoch: unix_epoch_secs(),
                millet_original: current_millet.clone(),
                cached_freezer_original: current_freezer.clone(),
                power_supersave_original: current_supersave.clone(),
                miui_sleep_mode_original: current_sleepmode.clone(),
                touched_packages: Vec::new(),
                whitelisted_uids: Vec::new(),
                added_doze_packages: Vec::new(),
                added_netpolicy_uids: Vec::new(),
            }
        }
    };
    for pkg in &clean_pkgs {
        if !rec.touched_packages.iter().any(|x| x == pkg) {
            rec.touched_packages.push(pkg.clone());
        }
        if !pre_doze_user.contains(pkg) && !rec.added_doze_packages.iter().any(|x| x == pkg) {
            rec.added_doze_packages.push(pkg.clone());
        }
        if let Some(uid) = uid_map.get(pkg) {
            if !rec.whitelisted_uids.iter().any(|x| x == uid) {
                rec.whitelisted_uids.push(uid.clone());
            }
            if !pre_net_uids.contains(uid) && !rec.added_netpolicy_uids.iter().any(|x| x == uid) {
                rec.added_netpolicy_uids.push(uid.clone());
            }
        }
    }
    save_noti_backup(serial, &rec);

    let mut security_exception_detected = false;

    // Layer 1: MILLET_NO_RESTRICT_APP (prune uninstalled ghost entries while keeping installed ones)
    let mut merged: Vec<String> = parse_millet_list(&current_millet)
        .into_iter()
        .filter(|x| uid_map.contains_key(x))
        .collect();
    let mut added = 0usize;
    for pkg in &clean_pkgs {
        if !merged.iter().any(|x| x == pkg) {
            merged.push(pkg.clone());
            added += 1;
        }
    }
    let millet_csv = merged.join(",");
    let (put_ok, put_out) = run_adb_shell(
        &adb,
        serial,
        &format!(
            "settings put system MILLET_NO_RESTRICT_APP '{millet_csv}' 2>&1; \
             echo '===VERIFY==='; settings get system MILLET_NO_RESTRICT_APP 2>/dev/null"
        ),
        Duration::from_secs(15),
    )?;
    if put_out.contains("SecurityException") {
        security_exception_detected = true;
    }
    let verify_raw = put_out
        .split_once("===VERIFY===")
        .map(|(_, r)| r.trim())
        .unwrap_or("");
    let verify_millet = parse_millet_list(verify_raw);
    let millet_ok = put_ok && clean_pkgs.iter().all(|p| verify_millet.contains(p));
    on_log(format!(
        "[Tầng 1 - MILLET] {} (+{added} mới, tổng {} gói).",
        if millet_ok { "OK" } else { "Cảnh báo" },
        merged.len()
    ));

    // Layers 2..6 batched in chunks of 6 apps per ADB shell invocation (5-6x faster than 1-by-1)
    let mut doze_ok = 0usize;
    let mut netpolicy_ok = 0usize;
    let mut bucket_ok = 0usize;
    let mut appops_ok = 0usize;
    let mut perm_ok = 0usize;
    let mut perm_applicable = 0usize;

    for chunk in clean_pkgs.chunks(6) {
        let mut script = String::new();
        for pkg in chunk {
            let uid_cmd = match uid_map.get(pkg) {
                Some(uid) => format!(
                    "ne=$(cmd netpolicy add restrict-background-whitelist {uid} 2>&1); \
                     if [ $? -eq 0 ]; then N=1; else N=0; case \"$ne\" in *SecurityException*) SEC=1;; esac; fi"
                ),
                None => "N=0".to_string(),
            };
            let is_gms_core = pkg == "com.google.android.gms" || pkg == "com.google.android.gsf";
            let perm_cmd = if sdk_int >= 33 && !is_gms_core {
                format!(
                    "pe=$(pm grant {pkg} android.permission.POST_NOTIFICATIONS 2>&1); \
                     if [ $? -eq 0 ]; then P=1; \
                     else case \"$pe\" in *\"not requested\"*|*\"not a changeable\"*|*\"Unknown permission\"*) P=NA;; *SecurityException*) P=0; SEC=1;; *) P=0;; esac; fi"
                )
            } else {
                "P=NA".to_string()
            };

            script.push_str(&format!(
                "SEC=0; \
                 de=$(dumpsys deviceidle whitelist +{pkg} 2>&1); \
                 if [ $? -eq 0 ]; then D=1; else D=0; case \"$de\" in *SecurityException*) SEC=1;; esac; fi; \
                 am set-standby-bucket {pkg} active >/dev/null 2>&1 && B=1 || B=0; \
                 {uid_cmd}; \
                 cmd appops set {pkg} RUN_IN_BACKGROUND allow >/dev/null 2>&1 || true; \
                 oe=$(cmd appops set {pkg} RUN_ANY_IN_BACKGROUND allow 2>&1); \
                 if [ $? -eq 0 ]; then O=1; else O=0; case \"$oe\" in *SecurityException*) SEC=1;; esac; fi; \
                 cmd appops set {pkg} WAKE_LOCK allow >/dev/null 2>&1 || true; \
                 cmd appops set {pkg} START_FOREGROUND allow >/dev/null 2>&1 || true; \
                 cmd appops set {pkg} POST_NOTIFICATION allow >/dev/null 2>&1 || true; \
                 cmd appops set {pkg} SCHEDULE_EXACT_ALARM allow >/dev/null 2>&1 || true; \
                 cmd appops set {pkg} 10008 allow >/dev/null 2>&1 || true; \
                 cmd appops set {pkg} 10021 allow >/dev/null 2>&1 || true; \
                 {perm_cmd}; \
                 echo \"RES:{pkg}|D=$D|B=$B|N=$N|O=$O|P=$P|SEC=$SEC\";\n"
            ));
        }

        let out = run_adb_shell(&adb, serial, &script, Duration::from_secs(30))
            .ok()
            .map(|(_, o)| o)
            .unwrap_or_default();

        for line in out.lines() {
            let Some(rest) = line.trim().strip_prefix("RES:") else {
                continue;
            };
            let mut parts = rest.split('|');
            let Some(pkg) = parts.next() else {
                continue;
            };
            let mut d = false;
            let mut b = false;
            let mut n = false;
            let mut o = false;
            let mut p_state = "NA";
            let mut sec = false;
            for kv in parts {
                match kv {
                    "D=1" => d = true,
                    "B=1" => b = true,
                    "N=1" => n = true,
                    "O=1" => o = true,
                    "P=1" => p_state = "1",
                    "P=0" => p_state = "0",
                    "SEC=1" => sec = true,
                    _ => {}
                }
            }
            if d { doze_ok += 1; }
            if b { bucket_ok += 1; }
            if n { netpolicy_ok += 1; }
            if o { appops_ok += 1; }
            if p_state == "1" {
                perm_applicable += 1;
                perm_ok += 1;
            } else if p_state == "0" {
                perm_applicable += 1;
            }
            if sec {
                security_exception_detected = true;
            }
            on_log(format!(
                "  - {pkg}: Doze={} | Bucket={} | Net={} | AppOps={}{}",
                if d { "OK" } else { "-" },
                if b { "ACTIVE" } else { "-" },
                if n { "OK" } else { "-" },
                if o { "OK" } else { "-" },
                if sec { " [SecurityException]" } else { "" }
            ));
        }
    }

    let mut powerkeeper_tamed = None;
    if opts.tame_powerkeeper_sleep {
        let out = run_adb_shell(
            &adb,
            serial,
            "settings put system power_supersave_mode_open 0 2>&1; \
             settings put system miui_power_sleep_mode 0 2>&1; \
             echo \"V1=$(settings get system power_supersave_mode_open 2>/dev/null)\"; \
             echo \"V2=$(settings get system miui_power_sleep_mode 2>/dev/null)\"",
            Duration::from_secs(10),
        )
        .ok()
        .map(|(_, o)| o)
        .unwrap_or_default();
        if out.contains("SecurityException") {
            security_exception_detected = true;
        }
        let ok = out.contains("V1=0") && out.contains("V2=0");
        powerkeeper_tamed = Some(ok);
        on_log(format!(
            "[Tầng 5 - PowerKeeper] {}.",
            if ok {
                "Đã tắt chế độ ngủ siêu tiết kiệm pin làm trễ push ban đêm"
            } else {
                "Cảnh báo: ROM không xác nhận ghi power_supersave_mode_open/miui_power_sleep_mode"
            }
        ));
    }

    let mut freezer_disabled = None;
    if opts.disable_cached_freezer {
        let out = run_adb_shell(
            &adb,
            serial,
            "settings put global cached_apps_freezer disabled 2>&1; \
             echo \"VF=$(settings get global cached_apps_freezer 2>/dev/null)\"",
            Duration::from_secs(10),
        )
        .ok()
        .map(|(_, o)| o)
        .unwrap_or_default();
        if out.contains("SecurityException") {
            security_exception_detected = true;
        }
        let ok = out.contains("VF=disabled");
        freezer_disabled = Some(ok);
        on_log(format!(
            "[Tầng 6 - Freezer] {}.",
            if ok {
                "Đã đặt cached_apps_freezer = disabled (tránh đóng băng tiến trình chờ)"
            } else {
                "Cảnh báo: ROM không xác nhận ghi cached_apps_freezer"
            }
        ));
    }

    if security_exception_detected {
        on_log(
            "[Cảnh báo quyền ADB] Phát hiện SecurityException — hãy bật 'Gỡ lỗi USB (Cài đặt bảo mật)' trong Tùy chọn nhà phát triển trên HyperOS rồi chạy lại.".into(),
        );
    }

    let mut fcm_ping_sent = false;
    if opts.send_fcm_ping {
        if send_fcm_heartbeat_now(Some(&adb), serial, |l| on_log(l)).is_ok() {
            fcm_ping_sent = true;
        }
    }

    Ok(DeepNotificationFixReport {
        millet_ok,
        millet_total: merged.len(),
        doze_ok,
        netpolicy_ok,
        bucket_ok,
        appops_ok,
        perm_ok,
        perm_applicable,
        security_exception_detected,
        powerkeeper_tamed,
        freezer_disabled,
        fcm_ping_sent,
        total_pkgs: clean_pkgs.len(),
        dry_run_cmds: Vec::new(),
    })
}

pub fn send_fcm_heartbeat_now(
    adb_bin: Option<&str>,
    serial: &str,
    mut on_log: impl FnMut(String),
) -> Result<String, String> {
    let adb = resolve_adb_verified(adb_bin);
    let script = concat!(
        "am broadcast -a com.google.android.intent.action.GTALK_HEARTBEAT -p com.google.android.gms >/dev/null 2>&1 || true; ",
        "am broadcast -a com.google.android.intent.action.MCS_HEARTBEAT -p com.google.android.gms >/dev/null 2>&1 || true; ",
        "am broadcast -a com.google.android.intent.action.GTALK_HEARTBEAT -p com.google.android.gsf >/dev/null 2>&1 || true; ",
        "am broadcast -a com.google.android.intent.action.MCS_HEARTBEAT -p com.google.android.gsf >/dev/null 2>&1 || true"
    );
    let (ok, out) = run_adb_shell(&adb, serial, script, Duration::from_secs(10))?;
    if ok {
        let msg = "[FCM] Đã gửi tín hiệu đánh thức FCM (GTALK/MCS_HEARTBEAT) - giữ kết nối đẩy luôn tỉnh.".to_string();
        on_log(msg.clone());
        Ok(msg)
    } else {
        Err(format!("Không gửi được FCM heartbeat: {out}"))
    }
}

pub fn rollback_notification_fix(
    adb_bin: Option<&str>,
    serial: &str,
    mut on_log: impl FnMut(String),
) -> Result<String, String> {
    let adb = resolve_adb_verified(adb_bin);
    let rec = load_noti_backup(serial).ok_or_else(|| {
        "Chưa có bản sao lưu Fix Thông báo sâu cho thiết bị này.".to_string()
    })?;

    // Batch restore system/global settings in a single ADB call
    let mut sys_script = String::new();
    if rec.millet_original.trim().is_empty() {
        sys_script.push_str("settings delete system MILLET_NO_RESTRICT_APP >/dev/null 2>&1 || true;\n");
    } else {
        sys_script.push_str(&format!(
            "settings put system MILLET_NO_RESTRICT_APP '{}' >/dev/null 2>&1 || true;\n",
            rec.millet_original
        ));
    }
    if rec.cached_freezer_original.trim().is_empty() {
        sys_script.push_str("settings delete global cached_apps_freezer >/dev/null 2>&1 || true;\n");
    } else {
        sys_script.push_str(&format!(
            "settings put global cached_apps_freezer '{}' >/dev/null 2>&1 || true;\n",
            rec.cached_freezer_original
        ));
    }
    if !rec.power_supersave_original.trim().is_empty() {
        sys_script.push_str(&format!(
            "settings put system power_supersave_mode_open '{}' >/dev/null 2>&1 || true;\n",
            rec.power_supersave_original
        ));
    }
    if !rec.miui_sleep_mode_original.trim().is_empty() {
        sys_script.push_str(&format!(
            "settings put system miui_power_sleep_mode '{}' >/dev/null 2>&1 || true;\n",
            rec.miui_sleep_mode_original
        ));
    }
    let _ = run_adb_shell(&adb, serial, &sys_script, Duration::from_secs(15))?;

    // Determine which Doze / NetPolicy entries are safe to remove (never strip GMS/GSF pre-existing entries)
    let doze_to_remove: HashSet<&str> = if !rec.added_doze_packages.is_empty() {
        rec.added_doze_packages.iter().map(String::as_str).collect()
    } else {
        rec.touched_packages
            .iter()
            .map(String::as_str)
            .filter(|p| *p != "com.google.android.gms" && *p != "com.google.android.gsf")
            .collect()
    };

    // Batch reset packages in chunks of 8
    for chunk in rec.touched_packages.chunks(8) {
        let mut script = String::new();
        for pkg in chunk {
            if !is_valid_package(pkg) {
                continue;
            }
            if doze_to_remove.contains(pkg.as_str()) {
                script.push_str(&format!(
                    "dumpsys deviceidle whitelist -{pkg} >/dev/null 2>&1 || true;\n"
                ));
            }
            script.push_str(&format!(
                "cmd appops set {pkg} RUN_IN_BACKGROUND default >/dev/null 2>&1 || true; \
                 cmd appops set {pkg} RUN_ANY_IN_BACKGROUND default >/dev/null 2>&1 || true; \
                 cmd appops set {pkg} WAKE_LOCK default >/dev/null 2>&1 || true; \
                 cmd appops set {pkg} START_FOREGROUND default >/dev/null 2>&1 || true; \
                 cmd appops set {pkg} SCHEDULE_EXACT_ALARM default >/dev/null 2>&1 || true; \
                 cmd appops set {pkg} 10008 default >/dev/null 2>&1 || true; \
                 cmd appops set {pkg} 10021 default >/dev/null 2>&1 || true;\n"
            ));
        }
        if !script.is_empty() {
            let _ = run_adb_shell(&adb, serial, &script, Duration::from_secs(20));
        }
    }

    // Only remove NetPolicy UIDs that we newly added (prevents stripping pre-existing GMS NetPolicy)
    if !rec.added_netpolicy_uids.is_empty() {
        let mut net_script = String::new();
        for uid in &rec.added_netpolicy_uids {
            if !uid.is_empty() && uid.bytes().all(|b| b.is_ascii_digit()) {
                net_script.push_str(&format!(
                    "cmd netpolicy remove restrict-background-whitelist {uid} >/dev/null 2>&1 || true;\n"
                ));
            }
        }
        if !net_script.is_empty() {
            let _ = run_adb_shell(&adb, serial, &net_script, Duration::from_secs(15));
        }
    }

    remove_noti_backup(serial);

    let msg = format!(
        "Đã khôi phục cấu hình thông báo gốc (MILLET, Doze {}, NetPolicy {}, AppOps cho {} gói).",
        doze_to_remove.len(),
        rec.added_netpolicy_uids.len(),
        rec.touched_packages.len()
    );
    on_log(msg.clone());
    Ok(msg)
}

pub fn open_hyperos_noti_screen(
    adb_bin: Option<&str>,
    serial: &str,
    screen: &HyperOsNotiScreen,
    mut on_log: impl FnMut(String),
) -> Result<String, String> {
    let adb = resolve_adb_verified(adb_bin);
    let attempts: Vec<String> = match screen {
        HyperOsNotiScreen::AutoStart => vec![
            "am start --user 0 -n com.miui.securitycenter/com.miui.permcenter.autostart.AutoStartManagementActivity".into(),
            "am start --user 0 -a miui.intent.action.OP_AUTO_START".into(),
        ],
        HyperOsNotiScreen::BatteryNoRestrict => vec![
            // HyperOS 4.0+ removed HiddenAppsContainerManagementActivity; IGNORE_BATTERY_OPTIMIZATION_SETTINGS works across HyperOS 1..4
            "am start --user 0 -a android.settings.IGNORE_BATTERY_OPTIMIZATION_SETTINGS".into(),
            "am start --user 0 -n com.miui.powerkeeper/.ui.HiddenAppsContainerManagementActivity".into(),
        ],
        HyperOsNotiScreen::GoogleBasicServices => vec![
            // HyperOS 4.0+ uses SYNC_SETTINGS (ManageAccountsSettingsActivity); GOOGLE_ACCOUNT_SETTINGS is missing
            "am start --user 0 -a android.settings.SYNC_SETTINGS".into(),
            "am start --user 0 -a com.android.settings.GOOGLE_ACCOUNT_SETTINGS".into(),
        ],
        HyperOsNotiScreen::AppDetails(pkg) => {
            if !is_valid_package(pkg) {
                return Err(format!("Tên package không hợp lệ: {pkg}"));
            }
            vec![format!(
                "am start --user 0 -a android.settings.APPLICATION_DETAILS_SETTINGS -d package:{pkg}"
            )]
        }
    };

    for cmd in &attempts {
        if let Ok((ok, out)) = run_adb_shell(&adb, serial, cmd, Duration::from_secs(15)) {
            if ok && !out.contains("Error") && !out.contains("Exception") {
                let msg = "Đã mở màn hình cài đặt trên điện thoại — hãy bật Tự khởi chạy / Không hạn chế pin cho app cần nhận thông báo ngay.".to_string();
                on_log(msg.clone());
                return Ok(msg);
            }
        }
    }
    Err("Không mở được màn hình cài đặt HyperOS tương ứng trên thiết bị này.".into())
}

// ---------------------------------------------------------------------------
// Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_exact_package_uid_map() {
        let sample = "\
package:com.android.thememanager uid:6101
package:com.android.thememanager.customthemeconfig.config.overlay uid:10049
package:com.zing.zalo uid:10234
package:com.google.android.gms uid:10125
";
        let map = parse_package_uid_map(sample);
        assert_eq!(map.get("com.android.thememanager").map(String::as_str), Some("6101"));
        assert_eq!(map.get("com.zing.zalo").map(String::as_str), Some("10234"));
        assert_eq!(map.get("com.google.android.gms").map(String::as_str), Some("10125"));

        let requested = vec![
            "com.zing.zalo".to_string(),
            "com.vcb.missing".to_string(),
            "com.google.android.gms".to_string(),
        ];
        let (installed, skipped) = filter_installed_packages(&requested, &map);
        assert_eq!(installed, vec!["com.zing.zalo", "com.google.android.gms"]);
        assert_eq!(skipped, 1);
    }

    #[test]
    fn parses_deviceidle_whitelist_and_netpolicy_uids() {
        let doze = "\
system-exemption,com.google.android.gms,10125
user,com.zing.zalo,10234
system,com.android.vending,10128
";
        let set = parse_deviceidle_whitelist(doze);
        assert!(set.contains("com.google.android.gms"));
        assert!(set.contains("com.zing.zalo"));
        assert!(!set.contains("com.facebook.orca"));

        let net = "\
Restrict background whitelisted UIDs: 10125 10234 1000
";
        let uids = parse_netpolicy_uids(net);
        assert!(uids.contains("10125"));
        assert!(uids.contains("10234"));
        assert!(uids.contains("1000"));
    }

    #[test]
    fn parses_standby_bucket_names_and_numbers() {
        assert_eq!(parse_standby_bucket("10\n"), StandbyBucket::Active);
        assert_eq!(parse_standby_bucket("active"), StandbyBucket::Active);
        assert_eq!(parse_standby_bucket("30"), StandbyBucket::Frequent);
        assert_eq!(parse_standby_bucket("rare\n"), StandbyBucket::Rare);
        assert_eq!(parse_standby_bucket("45"), StandbyBucket::Restricted);
        assert!(StandbyBucket::Active.is_healthy());
        assert!(!StandbyBucket::Rare.is_healthy());
    }

    #[test]
    fn evaluates_fcm_bottlenecks_accurately() {
        let bad = FcmHealthReport {
            gms_installed: true,
            gsf_installed: true,
            gms_persistent_running: false,
            gms_in_millet: false,
            gms_in_doze: false,
            gms_in_netpolicy: false,
            gms_bucket: StandbyBucket::Rare,
            data_saver_enabled: true,
            powerkeeper_running: true,
            ..Default::default()
        };
        let issues = evaluate_fcm_bottlenecks(&bad);
        assert!(issues.len() >= 6, "Expected >= 6 bottlenecks, got {issues:?}");

        let clean = FcmHealthReport {
            gms_installed: true,
            gsf_installed: true,
            gms_persistent_running: true,
            gms_in_millet: true,
            gms_in_doze: true,
            gms_in_netpolicy: true,
            gms_bucket: StandbyBucket::Active,
            data_saver_enabled: false,
            powerkeeper_running: false,
            ..Default::default()
        };
        assert!(evaluate_fcm_bottlenecks(&clean).is_empty());
    }

    #[test]
    fn dry_run_noti_plan_includes_all_seven_layers() {
        let opts = NotificationFixOptions {
            send_fcm_ping: true,
            auto_include_gms: true,
            tame_powerkeeper_sleep: true,
            disable_cached_freezer: true,
            dry_run: true,
        };
        let cmds = plan_noti_dry_run_commands("15e033a2", &["com.zing.zalo".into()], &opts);
        let joined = cmds.join("\n");
        assert!(joined.contains("MILLET_NO_RESTRICT_APP"));
        assert!(joined.contains("com.google.android.gms"));
        assert!(joined.contains("set-standby-bucket com.zing.zalo active"));
        assert!(joined.contains("10008 allow"));
        assert!(joined.contains("cached_apps_freezer disabled"));
        assert!(joined.contains("GTALK_HEARTBEAT"));
    }

    #[test]
    fn parses_live_gcm_service_connection_hyperos4() {
        let sample = "\
SERVICE com.google.android.gms/.gcm.GcmService 14ad393 pid=32232 user=0
  Client:
    DeviceID: 3887587429161244463
    connected=mtalk.google.com/172.217.194.188,port=5228
    Heartbeat: alarm(06:36 initial: 540s)
    Last ping: 47
";
        let st = parse_gcm_service_dump(sample);
        assert!(st.service_running);
        assert_eq!(st.connection, FcmConnectionState::Connected);
        assert_eq!(st.endpoint, "mtalk.google.com/172.217.194.188:5228");
        assert_eq!(st.heartbeat, "alarm(06:36 initial: 540s)");
        assert_eq!(st.last_ping, "47");

        let disc = "\
SERVICE com.google.android.gms/.gcm.GcmService 14ad393 pid=32232 user=0
  Client:
    Not connected
";
        let st2 = parse_gcm_service_dump(disc);
        assert!(st2.service_running);
        assert_eq!(st2.connection, FcmConnectionState::Disconnected);
    }

    #[test]
    fn parses_exact_processes_and_appops_without_false_positives() {
        let ps = "\
NAME
init
[kthreadd]
com.zing.zalo.overlay
com.facebook.katana:sandboxed_process0
com.google.android.gms
";
        let procs = parse_running_processes(ps);
        assert!(!is_package_process_running(&procs, "com.zing.zalo"));
        assert!(is_package_process_running(&procs, "com.facebook.katana"));
        assert!(is_package_process_running(&procs, "com.google.android.gms"));

        assert_eq!(parse_appop_allowed("RUN_ANY_IN_BACKGROUND: allow"), Some(true));
        assert_eq!(parse_appop_allowed("MIUIOP(10008): allow; time=+2h ago"), Some(true));
        assert_eq!(parse_appop_allowed("MIUIOP(10008): ignore; rejectTime=+1d ago"), Some(false));
        assert_eq!(parse_appop_allowed("No operations."), None);
        assert_eq!(parse_appop_allowed("Error: unknown package"), None);
    }

    #[test]
    fn parses_only_user_doze_entries() {
        let doze = "\
system-excidle,com.google.android.gms,10275
system,com.google.android.gms,10275
user,com.zing.zalo,10357
";
        let user_only = parse_deviceidle_user_whitelist(doze);
        assert!(user_only.contains("com.zing.zalo"));
        assert!(!user_only.contains("com.google.android.gms"));
    }

    #[test]
    fn parses_greezer_dump_and_ignores_isolated_uids() {
        let sample = "\
  enable=true (persist.sys.powmillet.enable)
  [com.google.android.gms] uid=10275
    frozen=187781s  bg=300384s  live=300394s  rate=0,63
    latestNoControl: duration=850s reason=NO_RESTRICT_APP
  [org.telegram.messenger] uid=10377
    frozen=0s  bg=4453s  live=4482s  rate=0,00
    latestNoControl: duration=397s reason=NO_RESTRICT_APP
  [org.telegram.messenger] uid=90100
    frozen=0s  bg=0s  live=0s  rate=0,00
";
        let gz = parse_greezer_dump(sample);
        assert!(gz.enabled);
        let gms = gz.apps.get("com.google.android.gms").unwrap();
        assert!(gms.exempt);
        assert_eq!(gms.frozen_secs, 187781);
        let tg = gz.apps.get("org.telegram.messenger").unwrap();
        assert!(tg.exempt);
        assert_eq!(tg.frozen_secs, 0);
    }

    #[test]
    #[ignore = "Requires a live ADB-connected HyperOS device (set ADB_TEST_SERIAL & optional ADB_TEST_BIN)"]
    fn live_diagnose_connected_device() {
        let serial = std::env::var("ADB_TEST_SERIAL").expect("set ADB_TEST_SERIAL");
        let adb_bin = std::env::var("ADB_TEST_BIN").ok();
        let t0 = std::time::Instant::now();
        let rep = diagnose_notifications(
            adb_bin.as_deref(),
            &serial,
            &["com.android.chrome".to_string()],
        )
        .expect("diagnose_notifications failed");
        let elapsed_ms = t0.elapsed().as_millis();
        println!("diagnose_notifications elapsed: {elapsed_ms} ms");
        println!("FCM: {:#?}", rep.fcm);
        let installed: Vec<&AppNotiHealth> = rep.apps.iter().filter(|a| a.installed).collect();
        println!("Installed target apps ({}):", installed.len());
        for a in &installed {
            println!(
                "  {} | millet={} doze={} net={} ops={} auto={:?} run={} bucket={}",
                a.package,
                a.in_millet,
                a.in_doze,
                a.in_netpolicy,
                a.appops_bg_ok,
                a.miui_autostart_ok,
                a.process_running,
                a.bucket.label()
            );
        }
        assert!(rep.fcm.gms_installed);
        assert!(rep.fcm.gms_persistent_running);
        assert_eq!(rep.fcm.fcm_connection, FcmConnectionState::Connected);
        assert!(!rep.fcm.fcm_endpoint.is_empty());
    }
}
