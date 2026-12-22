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
    self, NOTIFICATION_APPS, get_setting, is_valid_package, parse_millet_list,
    resolve_adb_verified, run_adb_shell, safe_serial,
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
    pub notifications_allowed: Option<bool>,
    #[serde(default)]
    pub autostart_allowed: Option<bool>,
    pub process_running: bool,
    pub bucket: StandbyBucket,
    pub uid: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FcmHealthReport {
    pub gms_installed: bool,
    pub gsf_installed: bool,
    pub gms_persistent_running: bool,
    #[serde(default)]
    pub fcm_connected: Option<bool>,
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
    pub fcm_ping_sent: bool,
    pub total_pkgs: usize,
    pub dry_run_cmds: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct NotiBackupRecord {
    pub saved_at_epoch: u64,
    pub millet_original: String,
    pub cached_freezer_original: String,
    pub touched_packages: Vec<String>,
    pub whitelisted_uids: Vec<String>,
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

fn fcm_connection(raw: &str) -> Option<bool> {
    let value = raw.lines().find_map(|line| line.trim().strip_prefix("connected="))?.trim();
    match value {
        "true" => Some(true),
        "false" | "null" | "none" | "disconnected" => Some(false),
        address if address.split_once(",port=").is_some_and(|(host,port)| !host.is_empty() && port.parse::<u16>().is_ok()) => Some(true),
        _ => None,
    }
}

fn xiaomi_autostart(raw: &str) -> Option<bool> {
    let mut allowed = None;
    for line in raw.split(';') {
        let Some((_, mode)) = line.trim().split_once("MIUIOP(10008): ") else { continue };
        match mode.trim() {
            "ignore" | "deny" | "errored" => return Some(false),
            "allow" => allowed = Some(true),
            _ => {}
        }
    }
    allowed
}

fn notification_access(grant: &str, ops: &str) -> Option<bool> {
    let mut allowed = ops.trim().starts_with("No operations");
    for line in ops.split(';') {
        let Some((_, mode)) = line.trim().split_once("POST_NOTIFICATION: ") else { continue };
        match mode.split_whitespace().next() {
            Some("deny" | "ignore" | "errored") => return Some(false),
            Some("allow" | "default") => allowed = true,
            _ => {}
        }
    }
    match grant.trim() {
        "false" => Some(false),
        "true" if allowed => Some(true),
        _ => None,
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
        if fcm.fcm_connected == Some(false) {
            issues.push("Google Push báo mất kết nối khi quét. Kiểm tra mạng rồi quét lại.".into());
        } else if fcm.fcm_connected.is_none() && !fcm.gms_persistent_running {
            issues.push("Chưa xác minh được trạng thái dịch vụ Google Push.".into());
        }
        if !fcm.gms_in_millet {
            issues.push("GMS (com.google.android.gms) chưa nằm trong MILLET_NO_RESTRICT_APP — HyperOS có thể đóng băng FCM.".into());
        }
        if !fcm.gms_in_doze {
            issues.push("GMS chưa nằm trong Doze Whitelist — Android Doze sẽ gom/trì hoãn push khi máy ngủ sâu.".into());
        }
        if fcm.data_saver_enabled && !fcm.gms_in_netpolicy {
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
dumpsys activity service com.google.android.gms/.gcm.GcmService 2>/dev/null | grep -m 1 '^[[:space:]]*connected='
echo ===END===
"#;

    let (ok, out1) = run_adb_shell(&adb, serial, batch1, Duration::from_secs(20))?;
    if !ok || !out1.contains("===END===") || !out1.lines().any(|line| line.starts_with("package:")) {
        return Err("Lượt quét ADB bị gián đoạn hoặc không đọc được danh sách gói.".into());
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
            Sec::None => {}
        }
    }

    let uid_map = parse_package_uid_map(&pkgs_raw);
    let millet_set: HashSet<String> = parse_millet_list(&millet_raw).into_iter().collect();
    let doze_set = parse_deviceidle_whitelist(&doze_raw);
    let net_uids = parse_netpolicy_uids(&netpolicy_raw);
    let ps_lower = ps_raw.to_ascii_lowercase();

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

    // Batch query standby-bucket and RUN_ANY_IN_BACKGROUND for installed target apps only
    let mut bucket_map: HashMap<String, StandbyBucket> = HashMap::new();
    let mut ops_map: HashMap<String, bool> = HashMap::new();
    let mut permission_map = HashMap::new();
    let mut autostart_map = HashMap::new();
    if !installed_pkgs.is_empty() {
        let pkg_list_str = installed_pkgs.join(" ");
        let batch2 = format!(
            "for p in {pkg_list_str}; do \
               b=$(am get-standby-bucket \"$p\" 2>/dev/null | tr '\\n' ' '); \
               o=$(cmd appops get \"$p\" RUN_ANY_IN_BACKGROUND 2>/dev/null | tr '\\n' ' '); \
               g=$(dumpsys package \"$p\" | awk '/^    User [0-9]+:/ {{u=($2==\"0:\")}} u && /android.permission.POST_NOTIFICATIONS: granted=/ {{print ($0 ~ /granted=true/ ? \"true\" : \"false\"); exit}}'); \
               n=$(cmd appops get --user 0 \"$p\" POST_NOTIFICATION 2>/dev/null | tr '\\n' ';'); \
               a=$(cmd appops get --user 0 \"$p\" 10008 2>/dev/null | tr '\\n' ';'); \
               echo \"APP:$p|$b|$o|$g|$n|$a\"; \
             done"
        );
        if let Ok((_, out2)) = run_adb_shell(&adb, serial, &batch2, Duration::from_secs(30)) {
            for line in out2.lines() {
                if let Some(rest) = line.trim().strip_prefix("APP:") {
                    let parts: Vec<&str> = rest.splitn(6, '|').collect();
                    if parts.len() == 6 {
                        let pkg = parts[0].trim().to_string();
                        autostart_map.insert(pkg.clone(), xiaomi_autostart(parts[5]));
                        permission_map.insert(pkg.clone(), notification_access(parts[3], parts[4]));
                        let b = parse_standby_bucket(parts[1]);
                        let o_low = parts[2].to_ascii_lowercase();
                        let bg_ok = o_low.contains("allow") || (!o_low.contains("ignore") && !o_low.contains("deny") && !o_low.is_empty());
                        bucket_map.insert(pkg.clone(), b);
                        ops_map.insert(pkg, bg_ok);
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
        let process_running = installed && ps_lower.contains(&pkg.to_ascii_lowercase());
        apps.push(AppNotiHealth {
            notifications_allowed: permission_map.get(&pkg).copied().flatten(),
            autostart_allowed: autostart_map.get(&pkg).copied().flatten(),
            package: pkg,
            name,
            category: cat,
            installed,
            in_millet,
            in_doze,
            in_netpolicy,
            appops_bg_ok,
            process_running,
            bucket,
            uid,
        });
    }

    let gms_uid = uid_map.get("com.google.android.gms");
    let mut fcm = FcmHealthReport {
        gms_installed: gms_uid.is_some(),
        gsf_installed: uid_map.contains_key("com.google.android.gsf"),
        gms_persistent_running: ps_lower.lines().any(|line| line.trim() == "com.google.android.gms.persistent"),
        fcm_connected: fcm_connection(&gcm_raw),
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
        powerkeeper_running: ps_lower.contains("com.miui.powerkeeper"),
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
    let (_, pkgs_raw) = run_adb_shell(
        &adb,
        serial,
        "pm list packages -U --user 0 2>/dev/null || pm list packages -U 2>/dev/null",
        Duration::from_secs(15),
    )?;
    let uid_map = parse_package_uid_map(&pkgs_raw);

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

    // Save backup before first deep fix
    let current_millet = get_setting(&adb, serial, "system", "MILLET_NO_RESTRICT_APP");
    let current_freezer = get_setting(&adb, serial, "global", "cached_apps_freezer");
    if load_noti_backup(serial).is_none() {
        let touched_uids: Vec<String> = clean_pkgs
            .iter()
            .filter_map(|p| uid_map.get(p).cloned())
            .collect();
        let rec = NotiBackupRecord {
            saved_at_epoch: unix_epoch_secs(),
            millet_original: current_millet.clone(),
            cached_freezer_original: current_freezer.clone(),
            touched_packages: clean_pkgs.clone(),
            whitelisted_uids: touched_uids,
        };
        save_noti_backup(serial, &rec);
        on_log("[Backup] Đã sao lưu cấu hình thông báo gốc trước khi tối ưu 7 tầng.".into());
    }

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
    let (put_ok, _) = run_adb_shell(
        &adb,
        serial,
        &format!("settings put system MILLET_NO_RESTRICT_APP '{millet_csv}'"),
        Duration::from_secs(15),
    )?;
    let verify_millet = parse_millet_list(&get_setting(&adb, serial, "system", "MILLET_NO_RESTRICT_APP"));
    let millet_ok = put_ok && clean_pkgs.iter().all(|p| verify_millet.contains(p));
    on_log(format!(
        "[Tầng 1 - MILLET] {} (+{added} mới, tổng {} gói).",
        if millet_ok { "OK" } else { "Cảnh báo" },
        merged.len()
    ));

    // Layers 2..6 per package in one batched shell invocation per app
    let mut doze_ok = 0usize;
    let mut netpolicy_ok = 0usize;
    let mut bucket_ok = 0usize;
    let mut appops_ok = 0usize;
    let mut perm_ok = 0usize;

    for pkg in &clean_pkgs {
        let uid_cmd = match uid_map.get(pkg) {
            Some(uid) => format!(
                "cmd netpolicy add restrict-background-whitelist {uid} >/dev/null 2>&1 && echo NET=1 || echo NET=0"
            ),
            None => "echo NET=0".to_string(),
        };
        let script = format!(
            "dumpsys deviceidle whitelist +{pkg} >/dev/null 2>&1 && echo DOZE=1 || echo DOZE=0; \
             am set-standby-bucket {pkg} active >/dev/null 2>&1 && echo BUCKET=1 || echo BUCKET=0; \
             {uid_cmd}; \
             cmd appops set {pkg} RUN_IN_BACKGROUND allow >/dev/null 2>&1 || true; \
             cmd appops set {pkg} RUN_ANY_IN_BACKGROUND allow >/dev/null 2>&1 && echo OPS=1 || echo OPS=0; \
             cmd appops set {pkg} WAKE_LOCK allow >/dev/null 2>&1 || true; \
             cmd appops set {pkg} START_FOREGROUND allow >/dev/null 2>&1 || true; \
             cmd appops set {pkg} POST_NOTIFICATION allow >/dev/null 2>&1 || true; \
             cmd appops set {pkg} SCHEDULE_EXACT_ALARM allow >/dev/null 2>&1 || true; \
             cmd appops set {pkg} 10008 allow >/dev/null 2>&1 || true; \
             cmd appops set {pkg} 10021 allow >/dev/null 2>&1 || true; \
             pm grant {pkg} android.permission.POST_NOTIFICATIONS >/dev/null 2>&1 && echo PERM=1 || echo PERM=0"
        );
        let out = run_adb_shell(&adb, serial, &script, Duration::from_secs(15))
            .ok()
            .map(|(_, o)| o)
            .unwrap_or_default();

        let d = out.contains("DOZE=1");
        let b = out.contains("BUCKET=1");
        let n = out.contains("NET=1");
        let o = out.contains("OPS=1");
        let p = out.contains("PERM=1");
        if d { doze_ok += 1; }
        if b { bucket_ok += 1; }
        if n { netpolicy_ok += 1; }
        if o { appops_ok += 1; }
        if p { perm_ok += 1; }

        on_log(format!(
            "  - {pkg}: Doze={} | Bucket={} | Net={} | AppOps={}",
            if d { "OK" } else { "-" },
            if b { "ACTIVE" } else { "-" },
            if n { "OK" } else { "-" },
            if o { "OK" } else { "-" }
        ));
    }

    if opts.tame_powerkeeper_sleep {
        let _ = run_adb_shell(
            &adb,
            serial,
            "settings put system power_supersave_mode_open 0 >/dev/null 2>&1 || true; \
             settings put system miui_power_sleep_mode 0 >/dev/null 2>&1 || true",
            Duration::from_secs(10),
        );
        on_log("[Tầng 5 - PowerKeeper] Đã tắt chế độ ngủ siêu tiết kiệm pin làm trễ push ban đêm.".into());
    }

    if opts.disable_cached_freezer {
        let _ = run_adb_shell(
            &adb,
            serial,
            "settings put global cached_apps_freezer disabled",
            Duration::from_secs(10),
        );
        on_log("[Tầng 6 - Freezer] Đã đặt cached_apps_freezer = disabled (tránh đóng băng tiến trình chờ).".into());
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

    let millet_cmd = if rec.millet_original.trim().is_empty() {
        "settings delete system MILLET_NO_RESTRICT_APP".to_string()
    } else {
        format!(
            "settings put system MILLET_NO_RESTRICT_APP '{}'",
            rec.millet_original
        )
    };
    let _ = run_adb_shell(&adb, serial, &millet_cmd, Duration::from_secs(15))?;

    let freezer_cmd = if rec.cached_freezer_original.trim().is_empty() {
        "settings delete global cached_apps_freezer".to_string()
    } else {
        format!(
            "settings put global cached_apps_freezer '{}'",
            rec.cached_freezer_original
        )
    };
    let _ = run_adb_shell(&adb, serial, &freezer_cmd, Duration::from_secs(10));

    for pkg in &rec.touched_packages {
        let reset_cmd = format!(
            "dumpsys deviceidle whitelist -{pkg} >/dev/null 2>&1 || true; \
             cmd appops set {pkg} RUN_IN_BACKGROUND default >/dev/null 2>&1 || true; \
             cmd appops set {pkg} RUN_ANY_IN_BACKGROUND default >/dev/null 2>&1 || true; \
             cmd appops set {pkg} WAKE_LOCK default >/dev/null 2>&1 || true; \
             cmd appops set {pkg} START_FOREGROUND default >/dev/null 2>&1 || true; \
             cmd appops set {pkg} SCHEDULE_EXACT_ALARM default >/dev/null 2>&1 || true; \
             cmd appops set {pkg} 10008 default >/dev/null 2>&1 || true; \
             cmd appops set {pkg} 10021 default >/dev/null 2>&1 || true"
        );
        let _ = run_adb_shell(&adb, serial, &reset_cmd, Duration::from_secs(12));
    }
    for uid in &rec.whitelisted_uids {
        let _ = run_adb_shell(
            &adb,
            serial,
            &format!("cmd netpolicy remove restrict-background-whitelist {uid} >/dev/null 2>&1 || true"),
            Duration::from_secs(10),
        );
    }

    let msg = format!(
        "Đã khôi phục cấu hình thông báo gốc (MILLET, Doze, NetPolicy, AppOps cho {} gói).",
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
            "am start --user 0 -n com.miui.powerkeeper/.ui.HiddenAppsContainerManagementActivity".into(),
            "am start --user 0 -a android.settings.IGNORE_BATTERY_OPTIMIZATION_SETTINGS".into(),
        ],
        HyperOsNotiScreen::GoogleBasicServices => vec![
            "am start --user 0 -a com.android.settings.GOOGLE_ACCOUNT_SETTINGS".into(),
            "am start --user 0 -a android.settings.SYNC_SETTINGS".into(),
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
    #[ignore = "requires an authorized device with Google Play services"]
    fn read_notification_diagnostics_from_device() {
        let serial = std::env::var("ANDROID_SERIAL").expect("Set ANDROID_SERIAL to the intended device");
        let adb = std::env::var("ANDROID_DASHBOARD_ADB").ok();
        let report = diagnose_notifications(adb.as_deref(), &serial, &[]).unwrap();
        assert!(report.fcm.gms_installed);
        println!("Google Push connected={:?}, MILLET={}", report.fcm.fcm_connected, report.fcm.gms_in_millet);
        for app in report.apps.iter().filter(|app| app.installed && matches!(app.package.as_str(), "com.zing.zalo" | "com.facebook.orca" | "com.google.android.gm")) {
            println!("{} notifications={:?} autostart={:?}", app.package, app.notifications_allowed, app.autostart_allowed);
            assert!(app.notifications_allowed.is_some());
        }
    }

    #[test]
    fn notification_diagnostics_on_hyperos_four() {
        assert_eq!(fcm_connection("SERVICE gcm pid=4\nconnected=false"), Some(false));
        assert_eq!(fcm_connection("connected=mtalk.google.com/host,port=5228"), Some(true));
        assert_eq!(fcm_connection("Permission denied"), None);
        assert_eq!(notification_access("false", "POST_NOTIFICATION: allow"), Some(false));
        assert_eq!(notification_access("true", "Uid mode: POST_NOTIFICATION: ignore;POST_NOTIFICATION: allow;"), Some(false));
        assert_eq!(notification_access("true", "POST_NOTIFICATION: allow;"), Some(true));
        assert_eq!(notification_access("", "No operations."), None);
        assert_eq!(xiaomi_autostart("MIUIOP(10008): allow; rejectTime=yesterday"), Some(true));
        assert_eq!(xiaomi_autostart("MIUIOP(10008): ignore; time=now"), Some(false));
        assert_eq!(xiaomi_autostart("Unknown operation"), None);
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
}
