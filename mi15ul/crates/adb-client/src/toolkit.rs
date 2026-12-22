//! Bộ công cụ nâng cao cho thiết bị Android:
//! 1. Quét tổng thể thiết bị (phần cứng, ROM, pin, bộ nhớ, mạng, bảo mật,
//!    tiến trình nền, dấu hiệu theo dõi) kèm chấm điểm sức khỏe.
//! 2. Dọn rác an toàn: quét trước – xem trước – xóa từng tệp có kiểm chứng
//!    lại đường dẫn/mtime/kích thước, kèm `pm trim-caches` cho cache nội bộ.
//! 3. Kiểm tra app rác / theo dõi Xiaomi (MIUI & HyperOS) dựa trên dữ liệu
//!    tham khảo từ UAD-ng, fadeltd/xiaomi-debloater và ovsky/hyperos-debloater;
//!    liệt kê gói đang cài/đang chạy, cài đặt quyền riêng tư đáng chú ý.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::hyperos::{
    DebloatStatus, is_core_protected_package, parse_default_ime_package,
    parse_default_launcher_package, parse_suspended_packages_from_dumpsys, resolve_adb_verified,
    run_adb_shell,
};
use crate::xiaomi_data::XIAOMI_AUDIT_PRESETS;

// ===========================================================================
// 1. QUÉT THIẾT BỊ
// ===========================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanTone {
    Good,
    Info,
    Warn,
    Bad,
    Muted,
}

#[derive(Clone, Debug)]
pub struct ScanItem {
    pub label: String,
    pub value: String,
    pub hint: String,
    pub tone: ScanTone,
}

#[derive(Clone, Debug)]
pub struct ScanSection {
    pub title: String,
    pub items: Vec<ScanItem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindingSeverity {
    Good,
    Info,
    Warn,
    Critical,
}

impl FindingSeverity {
    pub fn label(self) -> &'static str {
        match self {
            FindingSeverity::Good => "Tốt",
            FindingSeverity::Info => "Thông tin",
            FindingSeverity::Warn => "Cần chú ý",
            FindingSeverity::Critical => "Rủi ro cao",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ScanFinding {
    pub severity: FindingSeverity,
    pub title: String,
    pub detail: String,
}

#[derive(Clone, Debug)]
pub struct DeviceScanReport {
    pub serial: String,
    pub model: String,
    pub rom: String,
    pub score: u32,
    pub sections: Vec<ScanSection>,
    pub findings: Vec<ScanFinding>,
    pub tracking_installed: usize,
    pub tracking_running: usize,
}

impl DeviceScanReport {
    pub fn score_label(&self) -> &'static str {
        match self.score {
            85..=100 => "Tốt",
            65..=84 => "Cần chú ý",
            _ => "Nên xử lý ngay",
        }
    }

    /// Xuất báo cáo dạng văn bản thuần để sao chép / lưu tệp.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        out.push_str("== BÁO CÁO QUÉT THIẾT BỊ ANDROID ==\n");
        out.push_str(&format!("Thiết bị: {} ({})\n", self.model, self.serial));
        out.push_str(&format!("Hệ điều hành: {}\n", self.rom));
        out.push_str(&format!(
            "Điểm sức khỏe: {}/100 ({})\n",
            self.score,
            self.score_label()
        ));
        out.push_str(&format!(
            "Gói theo dõi/quảng cáo có preset: {} đã cài, {} đang chạy\n",
            self.tracking_installed, self.tracking_running
        ));
        out.push_str("\n-- CẢNH BÁO & ĐỀ XUẤT --\n");
        if self.findings.is_empty() {
            out.push_str("- Không phát hiện vấn đề lớn.\n");
        }
        for f in &self.findings {
            out.push_str(&format!("- [{}] {}: {}\n", f.severity.label(), f.title, f.detail));
        }
        for sec in &self.sections {
            out.push_str(&format!("\n-- {} --\n", sec.title));
            for it in &sec.items {
                out.push_str(&format!("{}: {}", it.label, it.value));
                if !it.hint.is_empty() {
                    out.push_str(&format!("  ({})", it.hint));
                }
                out.push('\n');
            }
        }
        out
    }
}

const DEVICE_SCAN_SCRIPT: &str = r#"
echo '@@PROPS'
getprop 2>/dev/null
echo '@@MEM'
cat /proc/meminfo 2>/dev/null
echo '@@CPU'
cat /proc/cpuinfo 2>/dev/null
echo '@@MAXFREQ'
cat /sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq 2>/dev/null
echo '@@DF'
df -k /data /storage/emulated/0 2>/dev/null
echo '@@BATTERY'
dumpsys battery 2>/dev/null
echo '@@DISKSTATS'
dumpsys diskstats 2>/dev/null
echo '@@IP'
ip -4 addr 2>/dev/null || ifconfig 2>/dev/null
echo '@@ROUTE'
ip route 2>/dev/null
echo '@@PKGCOUNTS'
pm list packages 2>/dev/null | wc -l
pm list packages -3 2>/dev/null | wc -l
pm list packages -s 2>/dev/null | wc -l
pm list packages -d 2>/dev/null | wc -l
echo '@@PKGS'
pm list packages 2>/dev/null
echo '@@PS'
ps -A -o NAME 2>/dev/null || ps -A 2>/dev/null
echo '@@TOP'
top -b -n 1 -m 6 2>/dev/null
echo '@@SECURITY'
echo "selinux=$(getenforce 2>/dev/null)"
echo "su=$(command -v su 2>/dev/null)"
echo "adb_enabled=$(settings get global adb_enabled 2>/dev/null)"
echo "dev_options=$(settings get global development_settings_enabled 2>/dev/null)"
echo "adb_wifi=$(settings get global adb_wifi_enabled 2>/dev/null)"
echo "unknown_sources=$(settings get secure install_non_market_apps 2>/dev/null)"
echo '@@END'
"#;

fn shell_output(adb: &str, serial: &str, script: &str, secs: u64) -> String {
    run_adb_shell(adb, serial, script, Duration::from_secs(secs))
        .map(|(_, out)| out)
        .unwrap_or_default()
}

fn split_sections(raw: &str) -> HashMap<String, String> {
    let mut map: HashMap<String, String> = HashMap::new();
    let mut current = String::new();
    for line in raw.lines() {
        let line = line.trim_end_matches('\r');
        if let Some(name) = line.strip_prefix("@@") {
            current = name.trim().to_string();
            map.entry(current.clone()).or_default();
        } else if !current.is_empty() {
            if let Some(entry) = map.get_mut(&current) {
                entry.push_str(line);
                entry.push('\n');
            }
        }
    }
    map
}

fn parse_props(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix('[') else {
            continue;
        };
        let Some((key, value)) = rest.split_once("]: [") else {
            continue;
        };
        let value = value.strip_suffix(']').unwrap_or(value);
        out.insert(key.trim().to_string(), value.trim().to_string());
    }
    out
}

fn parse_meminfo_kb(text: &str) -> HashMap<String, u64> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let Some(raw) = rest.split_whitespace().next() else {
            continue;
        };
        if let Ok(kb) = raw.parse::<u64>() {
            out.insert(key.trim().to_string(), kb);
        }
    }
    out
}

fn parse_key_values(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        out.insert(k.trim().to_string(), v.trim().to_string());
    }
    out
}

fn parse_battery(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some((k, v)) = line.split_once(':') {
            out.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    out
}

/// `df -k` rows: (mount, total_kb, used_kb, avail_kb, use_percent).
fn parse_df_kb(text: &str) -> Vec<(String, u64, u64, u64, u32)> {
    let mut rows = Vec::new();
    for line in text.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 6 {
            continue;
        }
        let (Ok(total), Ok(used), Ok(avail)) = (
            cols[1].parse::<u64>(),
            cols[2].parse::<u64>(),
            cols[3].parse::<u64>(),
        ) else {
            continue;
        };
        let pct = cols[4].trim_end_matches('%').parse::<u32>().unwrap_or(0);
        rows.push((cols[5].to_string(), total, used, avail, pct));
    }
    rows
}

fn parse_diskstats_cache_bytes(text: &str) -> u64 {
    for line in text.lines() {
        let Some(rest) = line.trim().strip_prefix("Cache Size:") else {
            continue;
        };
        let Some(tok) = rest.split_whitespace().next() else {
            continue;
        };
        let (num, mult) = if let Some(n) = tok.strip_suffix('K').or_else(|| tok.strip_suffix('k')) {
            (n, 1024u64)
        } else if let Some(n) = tok.strip_suffix('M') {
            (n, 1024 * 1024)
        } else if let Some(n) = tok.strip_suffix('G') {
            (n, 1024 * 1024 * 1024)
        } else {
            (tok, 1)
        };
        if let Ok(v) = num.parse::<u64>() {
            return v.saturating_mul(mult);
        }
    }
    0
}

fn parse_ipv4(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current_iface = String::new();
    for line in text.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.is_empty() {
            continue;
        }
        // Header dạng `ip addr` ("2: wlan0: <...>") hoặc `ifconfig` ("wlan0: flags=...").
        if !line.starts_with(char::is_whitespace) && cols[0] != "inet" {
            let candidate = if cols[0].ends_with(':')
                && cols[0].trim_end_matches(':').parse::<u32>().is_ok()
            {
                cols.get(1).copied()
            } else {
                Some(cols[0])
            };
            if let Some(name) = candidate {
                let name = name.trim_end_matches(':');
                if !name.is_empty()
                    && !name.starts_with("flags=")
                    && name.chars().next().is_some_and(|c| !c.is_ascii_digit())
                {
                    current_iface = name.to_string();
                }
            }
        }
        let Some(pos) = cols.iter().position(|c| *c == "inet") else {
            continue;
        };
        let Some(addr) = cols.get(pos + 1) else {
            continue;
        };
        let iface = if current_iface.is_empty() {
            "unknown"
        } else {
            current_iface.as_str()
        };
        out.push(format!("{iface}: {addr}"));
    }
    out
}

fn parse_default_route(text: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("default via ") {
            return Some(rest.trim().to_string());
        }
    }
    None
}

fn parse_package_list(text: &str) -> HashSet<String> {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix("package:"))
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

fn parse_process_names(text: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some(name) = line.split_whitespace().last() else {
            continue;
        };
        if name.eq_ignore_ascii_case("NAME") || name.eq_ignore_ascii_case("USER") {
            continue;
        }
        let base = name.split(':').next().unwrap_or(name);
        if base.contains('.') && !base.starts_with('[') {
            out.insert(base.to_string());
        }
    }
    out
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn parse_ymd_days(date: &str) -> Option<i64> {
    let mut parts = date.trim().split('-');
    let y = parts.next()?.parse::<i64>().ok()?;
    let m = parts.next()?.parse::<i64>().ok()?;
    let d = parts.next()?.parse::<i64>().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some(days_from_civil(y, m, d))
}

fn today_days() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64 / 86_400)
        .unwrap_or(0)
}

fn scan_item(label: &str, value: impl Into<String>, tone: ScanTone, hint: &str) -> ScanItem {
    ScanItem {
        label: label.to_string(),
        value: value.into(),
        hint: hint.to_string(),
        tone,
    }
}

fn fmt_gb_from_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.1} GB", bytes as f64 / 1_073_741_824.0)
    } else {
        format!("{:.0} MB", bytes as f64 / 1_048_576.0)
    }
}

fn fmt_kb(kb: u64) -> String {
    fmt_gb_from_bytes(kb.saturating_mul(1024))
}

pub fn scan_device(adb_bin: Option<&str>, serial: &str) -> Result<DeviceScanReport, String> {
    let adb = resolve_adb_verified(adb_bin);
    let raw = shell_output(&adb, serial, DEVICE_SCAN_SCRIPT, 30);
    if !raw.contains("@@END") && raw.trim().is_empty() {
        return Err(format!(
            "Không nhận được dữ liệu từ thiết bị {serial}. Kiểm tra kết nối ADB và thử lại."
        ));
    }
    Ok(parse_device_scan(serial, &raw))
}

fn parse_device_scan(serial: &str, raw: &str) -> DeviceScanReport {
    let sections = split_sections(raw);
    let get = |name: &str| sections.get(name).map(String::as_str).unwrap_or("");

    let props = parse_props(get("PROPS"));
    let prop = |key: &str| props.get(key).map(String::as_str).unwrap_or("").trim();
    let mem = parse_meminfo_kb(get("MEM"));
    let battery = parse_battery(get("BATTERY"));
    let diskstats_cache = parse_diskstats_cache_bytes(get("DISKSTATS"));
    let df_rows = parse_df_kb(get("DF"));
    let security = parse_key_values(get("SECURITY"));
    let pkg_counts: Vec<usize> = get("PKGCOUNTS")
        .lines()
        .filter_map(|l| l.trim().parse::<usize>().ok())
        .collect();
    let installed_pkgs = parse_package_list(get("PKGS"));
    let processes = parse_process_names(get("PS"));

    // --- Định danh thiết bị / ROM ---
    let brand = prop("ro.product.manufacturer");
    let model_name = prop("ro.product.model");
    let market_name = prop("ro.product.marketname");
    let device_code = prop("ro.product.device");
    let model = if !market_name.is_empty() && market_name != model_name {
        format!("{market_name} ({model_name})")
    } else if !model_name.is_empty() {
        model_name.to_string()
    } else {
        serial.to_string()
    };
    let android_ver = prop("ro.build.version.release");
    let sdk = prop("ro.build.version.sdk");
    let hyperos = prop("ro.mi.os.version.name");
    let miui = prop("ro.miui.ui.version.name");
    let rom = if !hyperos.is_empty() {
        format!("HyperOS {hyperos}")
    } else if !miui.is_empty() {
        format!("MIUI {miui}")
    } else {
        format!("Android {android_ver}")
    };
    let rom_long = if !hyperos.is_empty() || !miui.is_empty() {
        format!("{} · Android {} (SDK {})", rom, android_ver, sdk)
    } else {
        format!("{} (SDK {})", rom, sdk)
    };
    let region = prop("ro.miui.region");
    let security_patch = prop("ro.build.version.security_patch");
    let fingerprint = prop("ro.build.fingerprint");
    let locale = prop("persist.sys.locale");
    let timezone = prop("persist.sys.timezone");
    let bootloader = prop("ro.bootloader");
    let build_incremental = prop("ro.build.version.incremental");

    let mut sections_out: Vec<ScanSection> = Vec::new();
    let mut findings: Vec<ScanFinding> = Vec::new();
    let mut score: i32 = 100;
    let push_finding = |findings: &mut Vec<ScanFinding>,
                            severity: FindingSeverity,
                            title: &str,
                            detail: &str| {
        findings.push(ScanFinding {
            severity,
            title: title.to_string(),
            detail: detail.to_string(),
        });
    };

    // --- Section: Thiết bị & ROM ---
    let mut items = Vec::new();
    items.push(scan_item("Nhà sản xuất", brand, ScanTone::Info, ""));
    items.push(scan_item("Model", model.clone(), ScanTone::Info, &device_code));
    items.push(scan_item("Hệ điều hành", rom_long.clone(), ScanTone::Info, ""));
    if !region.is_empty() {
        items.push(scan_item("Vùng ROM", region, ScanTone::Info, "ro.miui.region"));
    }
    let patch_days = parse_ymd_days(security_patch);
    let mut patch_tone = ScanTone::Muted;
    let patch_hint = if let Some(days) = patch_days {
        let age = today_days() - days;
        if age > 540 {
            patch_tone = ScanTone::Bad;
            score -= 15;
            push_finding(
                &mut findings,
                FindingSeverity::Critical,
                "Bản vá bảo mật quá cũ",
                &format!(
                    "Bản vá {security_patch} đã ~{age} ngày tuổi. Hãy cập nhật hệ thống để vá lỗ hổng."
                ),
            );
            format!("~{age} ngày tuổi")
        } else if age > 365 {
            patch_tone = ScanTone::Warn;
            score -= 10;
            push_finding(
                &mut findings,
                FindingSeverity::Warn,
                "Bản vá bảo mật đã cũ",
                &format!("Bản vá {security_patch} đã ~{age} ngày tuổi. Nên cập nhật HyperOS/MIUI."),
            );
            format!("~{age} ngày tuổi")
        } else {
            patch_tone = ScanTone::Good;
            format!("còn mới (~{age} ngày)")
        }
    } else {
        String::new()
    };
    if !security_patch.is_empty() {
        items.push(scan_item(
            "Bản vá bảo mật",
            security_patch,
            patch_tone,
            &patch_hint,
        ));
    }
    if !fingerprint.is_empty() {
        items.push(scan_item("Build fingerprint", fingerprint, ScanTone::Muted, ""));
    }
    if !build_incremental.is_empty() {
        items.push(scan_item("Bản build", build_incremental, ScanTone::Muted, ""));
    }
    if !locale.is_empty() || !timezone.is_empty() {
        items.push(scan_item(
            "Ngôn ngữ / Múi giờ",
            format!("{locale} · {timezone}"),
            ScanTone::Muted,
            "",
        ));
    }
    sections_out.push(ScanSection {
        title: "Thiết bị & ROM".into(),
        items,
    });

    // --- Section: Phần cứng & Pin ---
    let cpu_text = get("CPU");
    let cpu_cores = cpu_text
        .lines()
        .filter(|l| l.trim_start().starts_with("processor"))
        .count();
    let cpu_name = cpu_text
        .lines()
        .find_map(|l| {
            let l = l.trim();
            for key in ["Hardware", "model name", "Processor"] {
                if let Some(rest) = l.strip_prefix(key) {
                    if let Some((_, v)) = rest.split_once(':') {
                        let v = v.trim();
                        if !v.is_empty() && v != key {
                            return Some(v.to_string());
                        }
                    }
                }
            }
            None
        })
        .unwrap_or_default();
    let max_freq_khz = get("MAXFREQ").trim().parse::<u64>().unwrap_or(0);
    let abi = prop("ro.product.cpu.abi");
    let chipset = {
        let board = prop("ro.board.platform");
        if !board.is_empty() {
            board.to_string()
        } else {
            prop("ro.hardware").to_string()
        }
    };
    let total_kb = mem.get("MemTotal").copied().unwrap_or(0);
    let avail_kb = mem
        .get("MemAvailable")
        .copied()
        .or_else(|| mem.get("MemFree").copied())
        .unwrap_or(0);
    let used_kb = total_kb.saturating_sub(avail_kb);
    let ram_pct = if total_kb > 0 {
        (used_kb as f64 * 100.0 / total_kb as f64).round() as u32
    } else {
        0
    };

    let mut hw_items = Vec::new();
    let cpu_desc = match (cpu_cores, max_freq_khz) {
        (0, 0) => cpu_name.clone(),
        (c, 0) => format!("{cpu_name} · {c} nhân"),
        (0, f) => format!("{cpu_name} · {:.1} GHz", f as f64 / 1_000_000.0),
        (c, f) => format!(
            "{} · {} nhân · tối đa {:.2} GHz",
            cpu_name,
            c,
            f as f64 / 1_000_000.0
        ),
    };
    hw_items.push(scan_item("CPU", cpu_desc, ScanTone::Info, &chipset));
    if !abi.is_empty() {
        hw_items.push(scan_item("Kiến trúc ABI", abi, ScanTone::Info, ""));
    }
    let ram_tone = if ram_pct >= 92 {
        ScanTone::Bad
    } else if ram_pct >= 85 {
        ScanTone::Warn
    } else {
        ScanTone::Good
    };
    if ram_pct >= 92 {
        score -= 10;
        push_finding(
            &mut findings,
            FindingSeverity::Critical,
            "RAM gần như đầy",
            &format!(
                "Đã dùng {used_kb} / {total_kb} kB ({ram_pct}%). Hãy đóng app nền hoặc tắt app rác."
            ),
        );
    } else if ram_pct >= 85 {
        score -= 5;
        push_finding(
            &mut findings,
            FindingSeverity::Warn,
            "RAM đang cao",
            &format!(
                "Đã dùng {used_kb} / {total_kb} kB ({ram_pct}%). Kiểm tra tiến trình nền ở mục Ứng dụng & tiến trình."
            ),
        );
    }
    hw_items.push(scan_item(
        "RAM",
        if total_kb > 0 {
            format!(
                "{} / {} ({}%)",
                fmt_kb(used_kb),
                fmt_kb(total_kb),
                ram_pct
            )
        } else {
            "—".into()
        },
        ram_tone,
        &format!("Còn trống {:.1} MB", avail_kb as f64 / 1024.0),
    ));

    // Battery
    let bat_level = battery
        .get("level")
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(-1);
    let bat_temp = battery
        .get("temperature")
        .and_then(|v| v.parse::<i32>().ok())
        .map(|t| t as f32 / 10.0)
        .unwrap_or(-1.0);
    let bat_voltage = battery
        .get("voltage")
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(-1);
    let bat_health = battery.get("health").map(String::as_str).unwrap_or("");
    let bat_status = battery.get("status").map(String::as_str).unwrap_or("");
    let health_label = match bat_health {
        "2" => "Tốt",
        "3" => "Quá nhiệt",
        "4" => "Hỏng",
        "5" => "Quá áp",
        "6" => "Lỗi",
        "7" => "Quá lạnh",
        "" => "—",
        _ => "Không xác định",
    };
    let status_label = match bat_status {
        "2" => "Đang sạc",
        "3" => "Đang xả pin",
        "4" => "Không sạc",
        "5" => "Đầy pin",
        "" => "—",
        _ => "Không xác định",
    };
    let bat_tone = if bat_temp >= 48.0 || !matches!(bat_health, "2" | "") {
        ScanTone::Bad
    } else if bat_temp >= 42.0 {
        ScanTone::Warn
    } else {
        ScanTone::Good
    };
    if bat_temp >= 48.0 {
        score -= 8;
        push_finding(
            &mut findings,
            FindingSeverity::Critical,
            "Pin quá nóng",
            &format!("Nhiệt độ pin {bat_temp:.1}°C. Tháo sạc/giảm tải và kiểm tra app ngốn pin."),
        );
    } else if bat_temp >= 42.0 {
        score -= 4;
        push_finding(
            &mut findings,
            FindingSeverity::Warn,
            "Pin khá nóng",
            &format!("Nhiệt độ pin {bat_temp:.1}°C. Tránh vừa sạc nhanh vừa chơi game."),
        );
    }
    if !matches!(bat_health, "2" | "") && !bat_health.is_empty() {
        score -= 6;
        push_finding(
            &mut findings,
            FindingSeverity::Warn,
            "Sức khỏe pin bất thường",
            &format!("Trạng thái pin báo: {health_label}."),
        );
    }
    hw_items.push(scan_item(
        "Pin",
        if bat_level >= 0 {
            format!("{bat_level}% · {}", status_label)
        } else {
            "—".into()
        },
        if (0..=15).contains(&bat_level) { ScanTone::Warn } else { ScanTone::Info },
        &format!("Sức khỏe: {health_label} · {:.1}°C", bat_temp.max(0.0)),
    ));
    if bat_temp >= 0.0 || bat_voltage > 0 {
        let voltage_hint = if bat_voltage > 0 {
            format!("Điện áp {:.0} mV", bat_voltage as f32)
        } else {
            String::new()
        };
        hw_items.push(scan_item(
            "Nhiệt độ pin",
            if bat_temp >= 0.0 {
                format!("{bat_temp:.1}°C")
            } else {
                "—".into()
            },
            bat_tone,
            &voltage_hint,
        ));
    }
    sections_out.push(ScanSection {
        title: "Phần cứng & Pin".into(),
        items: hw_items,
    });

    // --- Section: Bộ nhớ ---
    let mut storage_items = Vec::new();
    let data_row = df_rows
        .iter()
        .find(|r| r.0 == "/data")
        .or_else(|| df_rows.first());
    if let Some((mount, total, used, avail, pct)) = data_row {
        let total_b = total.saturating_mul(1024);
        let used_b = used.saturating_mul(1024);
        let avail_b = avail.saturating_mul(1024);
        let tone = if *pct >= 92 {
            ScanTone::Bad
        } else if *pct >= 85 {
            ScanTone::Warn
        } else {
            ScanTone::Good
        };
        if *pct >= 92 {
            score -= 12;
            push_finding(
                &mut findings,
                FindingSeverity::Critical,
                "Bộ nhớ trong sắp đầy",
                &format!(
                    "Đã dùng {} / {} ({}%). Hãy dọn rác ở tab Dọn rác và xóa ảnh/video cũ.",
                    fmt_gb_from_bytes(used_b),
                    fmt_gb_from_bytes(total_b),
                    pct
                ),
            );
        } else if *pct >= 85 {
            score -= 6;
            push_finding(
                &mut findings,
                FindingSeverity::Warn,
                "Bộ nhớ trong đã đầy",
                &format!(
                    "Đã dùng {} / {} ({}%). Nên dọn rác/cache để tránh chậm máy.",
                    fmt_gb_from_bytes(used_b),
                    fmt_gb_from_bytes(total_b),
                    pct
                ),
            );
        }
        storage_items.push(scan_item(
            "Dung lượng trong",
            format!(
                "{} / {} ({}%)",
                fmt_gb_from_bytes(used_b),
                fmt_gb_from_bytes(total_b),
                pct
            ),
            tone,
            &format!(
                "Còn trống {} · gắn tại {mount}",
                fmt_gb_from_bytes(avail_b)
            ),
        ));
    } else {
        storage_items.push(scan_item("Dung lượng trong", "—", ScanTone::Muted, ""));
    }
    if diskstats_cache > 0 {
        storage_items.push(scan_item(
            "Cache nội bộ ứng dụng",
            fmt_gb_from_bytes(diskstats_cache),
            if diskstats_cache > 2 * 1024 * 1024 * 1024 {
                ScanTone::Warn
            } else {
                ScanTone::Info
            },
            "Có thể dọn an toàn bằng pm trim-caches ở tab Dọn rác",
        ));
    }
    sections_out.push(ScanSection {
        title: "Bộ nhớ".into(),
        items: storage_items,
    });

    // --- Section: Mạng ---
    let mut net_items = Vec::new();
    let ips = parse_ipv4(get("IP"));
    net_items.push(scan_item(
        "Địa chỉ IPv4",
        if ips.is_empty() {
            "Không có / không đọc được".into()
        } else {
            ips.join(" · ")
        },
        ScanTone::Info,
        "",
    ));
    if let Some(route) = parse_default_route(get("ROUTE")) {
        net_items.push(scan_item("Tuyến mặc định", route, ScanTone::Muted, ""));
    }
    let debug_is_wifi = serial.contains(':') || serial.starts_with("adb-");
    net_items.push(scan_item(
        "Kênh ADB",
        if debug_is_wifi { "Wi-Fi (không dây)" } else { "USB" },
        if debug_is_wifi {
            ScanTone::Info
        } else {
            ScanTone::Good
        },
        &format!("Serial: {serial}"),
    ));
    sections_out.push(ScanSection {
        title: "Mạng".into(),
        items: net_items,
    });

    // --- Section: Bảo mật & quyền ---
    let mut sec_items = Vec::new();
    let selinux = security.get("selinux").map(String::as_str).unwrap_or("");
    if !selinux.is_empty() {
        let enforcing = selinux.eq_ignore_ascii_case("enforcing");
        if !enforcing {
            score -= 10;
            push_finding(
                &mut findings,
                FindingSeverity::Critical,
                "SELinux không ở chế độ Enforcing",
                &format!("SELinux hiện tại: {selinux}. Thiết bị có thể đã root/can thiệp hệ thống."),
            );
        }
        sec_items.push(scan_item(
            "SELinux",
            selinux,
            if enforcing { ScanTone::Good } else { ScanTone::Bad },
            "",
        ));
    }
    let su = security.get("su").map(String::as_str).unwrap_or("");
    let rooted = !su.is_empty() && su != "null";
    if rooted {
        score -= 8;
        push_finding(
            &mut findings,
            FindingSeverity::Warn,
            "Phát hiện dấu hiệu root",
            &format!("Tìm thấy binary su: {su}. Ứng dụng ngân hàng/VNeID có thể từ chối chạy."),
        );
    }
    sec_items.push(scan_item(
        "Root",
        if rooted { format!("Có dấu hiệu ({su})") } else { "Không phát hiện".into() },
        if rooted { ScanTone::Warn } else { ScanTone::Good },
        "",
    ));

    let flash_locked = prop("ro.boot.flash.locked");
    let vb_state = prop("ro.boot.verifiedbootstate");
    let vbmeta = prop("ro.boot.vbmeta.device_state");
    let bootloader_locked = flash_locked == "1"
        || vbmeta.eq_ignore_ascii_case("locked")
        || vb_state.eq_ignore_ascii_case("green");
    let bootloader_known = !flash_locked.is_empty() || !vb_state.is_empty() || !vbmeta.is_empty();
    if bootloader_known && !bootloader_locked {
        score -= 8;
        push_finding(
            &mut findings,
            FindingSeverity::Warn,
            "Bootloader đang mở khóa",
            &format!(
                "verifiedbootstate={} · flash.locked={}. Bảo mật khởi động và ví ngân hàng có thể bị ảnh hưởng.",
                if vb_state.is_empty() { "?" } else { vb_state },
                if flash_locked.is_empty() { "?" } else { flash_locked }
            ),
        );
    }
    sec_items.push(scan_item(
        "Bootloader",
        if !bootloader_known {
            "Không xác định".to_string()
        } else if bootloader_locked {
            "Đã khóa".to_string()
        } else {
            "Đang mở khóa".to_string()
        },
        if !bootloader_known {
            ScanTone::Muted
        } else if bootloader_locked {
            ScanTone::Good
        } else {
            ScanTone::Warn
        },
        &format!("verifiedbootstate: {} · ro.bootloader: {}", if vb_state.is_empty() { "—" } else { vb_state }, if bootloader.is_empty() { "—" } else { bootloader }),
    ));

    let crypto = prop("ro.crypto.state");
    if !crypto.is_empty() {
        let encrypted = crypto.eq_ignore_ascii_case("encrypted");
        sec_items.push(scan_item(
            "Mã hóa bộ nhớ",
            if encrypted { "Đã mã hóa" } else { crypto },
            if encrypted { ScanTone::Good } else { ScanTone::Warn },
            "",
        ));
    }

    let adb_enabled = security.get("adb_enabled").map(String::as_str).unwrap_or("");
    let dev_options = security.get("dev_options").map(String::as_str).unwrap_or("");
    let adb_wifi = security.get("adb_wifi").map(String::as_str).unwrap_or("");
    let unknown_sources = security
        .get("unknown_sources")
        .map(String::as_str)
        .unwrap_or("");
    if adb_enabled == "1" {
        score -= 3;
        push_finding(
            &mut findings,
            FindingSeverity::Info,
            "USB Debugging (ADB) đang bật",
            "Tắt Tùy chọn nhà phát triển khi không dùng để giảm bề mặt tấn công (nhất là khi dùng ngân hàng).",
        );
    }
    if adb_wifi == "1" {
        score -= 4;
        push_finding(
            &mut findings,
            FindingSeverity::Warn,
            "Gỡ lỗi không dây (Wi-Fi ADB) đang bật",
            "Tắt Wireless Debugging sau khi dùng xong; hoặc dùng Khóa Ngân hàng ở tab HyperOS để tắt ADB & Developer options.",
        );
    }
    if dev_options == "1" {
        score -= 2;
    }
    if unknown_sources == "1" {
        score -= 4;
        push_finding(
            &mut findings,
            FindingSeverity::Warn,
            "Cài ứng dụng từ nguồn không rõ đang bật",
            "Tắt 'Unknown sources' / cài APK ngoài nguồn khi không cần để tránh cài nhầm mã độc.",
        );
    }
    sec_items.push(scan_item(
        "Gỡ lỗi USB (ADB)",
        if adb_enabled == "1" { "Đang bật" } else if adb_enabled == "0" { "Đang tắt" } else { "Không rõ" },
        if adb_enabled == "1" { ScanTone::Warn } else { ScanTone::Good },
        "",
    ));
    sec_items.push(scan_item(
        "Gỡ lỗi không dây",
        if adb_wifi == "1" { "Đang bật" } else if adb_wifi == "0" { "Đang tắt" } else { "Không rõ" },
        if adb_wifi == "1" { ScanTone::Warn } else { ScanTone::Good },
        "",
    ));
    sec_items.push(scan_item(
        "Tùy chọn nhà phát triển",
        if dev_options == "1" { "Đang bật" } else if dev_options == "0" { "Đang tắt" } else { "Không rõ" },
        if dev_options == "1" { ScanTone::Warn } else { ScanTone::Good },
        "",
    ));
    sec_items.push(scan_item(
        "Nguồn không rõ",
        if unknown_sources == "1" { "Đang cho phép" } else if unknown_sources == "0" { "Đang tắt" } else { "Không rõ" },
        if unknown_sources == "1" { ScanTone::Warn } else { ScanTone::Good },
        "",
    ));
    sections_out.push(ScanSection {
        title: "Bảo mật & quyền".into(),
        items: sec_items,
    });

    // --- Section: Ứng dụng & tiến trình ---
    let tracking_presets: HashSet<&'static str> = XIAOMI_AUDIT_PRESETS
        .iter()
        .filter(|p| p.tracking)
        .map(|p| p.package)
        .collect();
    let tracking_installed = installed_pkgs
        .iter()
        .filter(|p| tracking_presets.contains(p.as_str()))
        .count();
    let tracking_running_pkgs: Vec<String> = processes
        .iter()
        .filter(|p| tracking_presets.contains(p.as_str()))
        .cloned()
        .collect();
    let tracking_running = tracking_running_pkgs.len();

    if tracking_installed > 0 {
        score -= (tracking_installed as i32 * 2).min(20);
        push_finding(
            &mut findings,
            if tracking_running > 0 {
                FindingSeverity::Critical
            } else {
                FindingSeverity::Warn
            },
            "Có app theo dõi / quảng cáo Xiaomi",
            &format!(
                "{} gói theo dõi/quảng cáo đã cài, {} đang chạy nền{}. Mở tab 'Xiaomi Bloat & Theo dõi' để xem và gỡ an toàn.",
                tracking_installed,
                tracking_running,
                if tracking_running_pkgs.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", tracking_running_pkgs.join(", "))
                }
            ),
        );
    }
    let top_process = get("TOP")
        .lines()
        .map(str::trim)
        .find(|l| {
            l.split_whitespace()
                .next()
                .is_some_and(|pid| pid.parse::<u32>().is_ok())
                && l.split_whitespace().count() >= 4
        })
        .map(|l| {
            if l.chars().count() > 72 {
                l.chars().take(69).collect::<String>() + "..."
            } else {
                l.to_string()
            }
        })
        .unwrap_or_default();

    let total_pkgs = pkg_counts.first().copied().unwrap_or(installed_pkgs.len());
    let third_party = pkg_counts.get(1).copied().unwrap_or(0);
    let system_pkgs = pkg_counts.get(2).copied().unwrap_or(0);
    let disabled_pkgs = pkg_counts.get(3).copied().unwrap_or(0);
    let mut app_items = Vec::new();
    app_items.push(scan_item(
        "Tổng số gói",
        format!("{total_pkgs} ({system_pkgs} hệ thống · {third_party} người dùng)"),
        ScanTone::Info,
        &format!("{disabled_pkgs} gói đang bị tắt/đóng băng"),
    ));
    app_items.push(scan_item(
        "Tiến trình đang chạy",
        processes.len().to_string(),
        if processes.len() > 500 { ScanTone::Warn } else { ScanTone::Info },
        &top_process,
    ));
    app_items.push(scan_item(
        "Gói theo dõi / QC có preset",
        format!("{tracking_installed} đã cài · {tracking_running} đang chạy"),
        if tracking_running > 0 {
            ScanTone::Bad
        } else if tracking_installed > 0 {
            ScanTone::Warn
        } else {
            ScanTone::Good
        },
        &tracking_running_pkgs.join(", "),
    ));
    sections_out.push(ScanSection {
        title: "Ứng dụng & tiến trình".into(),
        items: app_items,
    });

    // Đảm bảo luôn có ít nhất một ghi nhận tích cực nếu không có cảnh báo.
    if !findings
        .iter()
        .any(|f| matches!(f.severity, FindingSeverity::Warn | FindingSeverity::Critical))
    {
        findings.insert(
            0,
            ScanFinding {
                severity: FindingSeverity::Good,
                title: "Không phát hiện rủi ro lớn".into(),
                detail: "Thiết bị không có dấu hiệu root, bootloader khóa, bản vá bảo mật còn mới và không có app theo dõi nào đang chạy.".into(),
            },
        );
    }

    DeviceScanReport {
        serial: serial.to_string(),
        model,
        rom: rom_long,
        score: score.clamp(0, 100) as u32,
        sections: sections_out,
        findings,
        tracking_installed,
        tracking_running,
    }
}

// ===========================================================================
// 2. DỌN RÁC
// ===========================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum JunkKind {
    AppCache,
    Thumbnails,
    Logs,
    Temp,
    SystemCache,
    ApkLeftovers,
}

impl JunkKind {
    pub const ALL: [Self; 6] = [
        Self::AppCache,
        Self::Thumbnails,
        Self::Logs,
        Self::Temp,
        Self::SystemCache,
        Self::ApkLeftovers,
    ];
    pub const FILE_KINDS: [Self; 5] = [
        Self::AppCache,
        Self::Thumbnails,
        Self::Logs,
        Self::Temp,
        Self::ApkLeftovers,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::AppCache => "Cache ngoài của ứng dụng",
            Self::Thumbnails => "Ảnh thu nhỏ (thumbnails)",
            Self::Logs => "Tệp log / báo cáo lỗi",
            Self::Temp => "Tệp tạm & bản sao lưu cũ",
            Self::SystemCache => "Cache nội bộ ứng dụng (pm trim-caches)",
            Self::ApkLeftovers => "APK cài đặt còn sót",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Self::AppCache => "Thư mục cache/code_cache trong /sdcard/Android/data/*",
            Self::Thumbnails => ".thumbnails trong DCIM, Pictures, Movies, Gallery",
            Self::Logs => "Tệp .log/.dmp/logcat trong thư mục log & Download",
            Self::Temp => "Tệp .tmp/.bak/.old và thư mục tmp/.trash",
            Self::SystemCache => "Dọn cache trong /data qua API hệ thống, an toàn như Cài đặt > Bộ nhớ",
            Self::ApkLeftovers => "Tệp .apk trong Download và bộ nhớ trong (cân nhắc, có thể là bộ cài bạn cần)",
        }
    }

    pub fn default_selected(self) -> bool {
        !matches!(self, Self::ApkLeftovers)
    }

    pub fn caution(self) -> bool {
        matches!(self, Self::ApkLeftovers)
    }

    fn marker(self) -> &'static str {
        match self {
            Self::AppCache => "AppCache",
            Self::Thumbnails => "Thumbnails",
            Self::Logs => "Logs",
            Self::Temp => "Temp",
            Self::SystemCache => "SystemCache",
            Self::ApkLeftovers => "ApkLeftovers",
        }
    }
}

#[derive(Clone, Debug)]
pub struct JunkFile {
    pub path: String,
    pub mtime: i64,
    pub bytes: u64,
    pub kind: JunkKind,
}

#[derive(Clone, Debug)]
pub struct JunkScan {
    pub serial: String,
    pub files: Vec<JunkFile>,
    pub system_cache_bytes: u64,
    pub skipped_entries: usize,
}

impl JunkScan {
    pub fn kind_stats(&self, kind: JunkKind) -> (u64, usize) {
        if kind == JunkKind::SystemCache {
            return (self.system_cache_bytes, 0);
        }
        let mut bytes = 0u64;
        let mut count = 0usize;
        for f in &self.files {
            if f.kind == kind {
                bytes += f.bytes;
                count += 1;
            }
        }
        (bytes, count)
    }

    pub fn selected_totals(&self, selected: &HashSet<JunkKind>) -> (u64, usize) {
        let mut bytes = 0u64;
        let mut files = 0usize;
        for &k in selected {
            let (b, c) = self.kind_stats(k);
            bytes += b;
            files += c;
        }
        (bytes, files)
    }
}

#[derive(Clone, Debug, Default)]
pub struct JunkCleanResult {
    pub deleted_files: usize,
    pub deleted_bytes: u64,
    pub skipped: usize,
    pub failed: usize,
    pub system_cache_trimmed: bool,
    pub system_cache_message: String,
}

const JUNK_SCAN_SCRIPT: &str = r#"
SD=$(readlink -f /sdcard 2>/dev/null); [ -n "$SD" ] || SD=/sdcard
echo '@@DISKSTATS'
dumpsys diskstats 2>/dev/null
echo '@@AppCache'
for d in "$SD"/Android/data/*/cache "$SD"/Android/data/*/code_cache; do
  [ -d "$d" ] || continue
  find "$d" -type f -print0 2>/dev/null | xargs -0 -r -n 100 stat -c '%Y|%s|%n' 2>/dev/null
done
echo '@@Thumbnails'
for d in "$SD"/DCIM/.thumbnails "$SD"/Pictures/.thumbnails "$SD"/Movies/.thumbnails "$SD"/.thumbnails "$SD"/Android/.thumbnails "$SD"/MIUI/Gallery/.thumbnails "$SD"/MIUI/Gallery/cloud/.thumbnailFile "$SD"/tencent/MicroMsg/.thumbnails; do
  [ -d "$d" ] || continue
  find "$d" -type f -print0 2>/dev/null | xargs -0 -r -n 100 stat -c '%Y|%s|%n' 2>/dev/null
done
echo '@@Logs'
for d in "$SD"/logs "$SD"/log "$SD"/Download/logs; do
  [ -d "$d" ] || continue
  find "$d" -type f \( -name '*.log' -o -name '*.log.*' -o -name '*.dmp' -o -name 'logcat*' \) -print0 2>/dev/null | xargs -0 -r -n 100 stat -c '%Y|%s|%n' 2>/dev/null
done
find "$SD" "$SD"/Download -maxdepth 1 -type f \( -name '*.log' -o -name '*.log.*' -o -name '*.dmp' -o -name 'logcat*' \) -print0 2>/dev/null | xargs -0 -r -n 100 stat -c '%Y|%s|%n' 2>/dev/null
echo '@@Temp'
for d in "$SD"/tmp "$SD"/.tmp "$SD"/.trash; do
  [ -d "$d" ] || continue
  find "$d" -type f -print0 2>/dev/null | xargs -0 -r -n 100 stat -c '%Y|%s|%n' 2>/dev/null
done
find "$SD" "$SD"/Download -maxdepth 1 -type f \( -name '*.tmp' -o -name '*.temp' -o -name '*.bak' -o -name '*.old' \) -print0 2>/dev/null | xargs -0 -r -n 100 stat -c '%Y|%s|%n' 2>/dev/null
echo '@@ApkLeftovers'
find "$SD" "$SD"/Download -maxdepth 1 -type f -name '*.apk' -print0 2>/dev/null | xargs -0 -r -n 100 stat -c '%Y|%s|%n' 2>/dev/null
echo '@@END'
"#;

fn strip_storage_prefix(path: &str) -> Option<&str> {
    for prefix in ["/storage/emulated/0/", "/sdcard/"] {
        if let Some(rest) = path.strip_prefix(prefix) {
            return Some(rest);
        }
    }
    None
}

fn safe_rel_segments(rel: &str) -> Option<Vec<&str>> {
    if rel.is_empty() || rel.chars().any(|c| c.is_control() || c == '\\') {
        return None;
    }
    let segs: Vec<&str> = rel.split('/').collect();
    if segs.iter().any(|s| s.is_empty() || *s == "." || *s == "..") {
        return None;
    }
    Some(segs)
}

fn is_log_filename(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low.ends_with(".log")
        || low.ends_with(".dmp")
        || low.contains(".log.")
        || low.starts_with("logcat")
}

fn is_temp_filename(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low.ends_with(".tmp")
        || low.ends_with(".temp")
        || low.ends_with(".bak")
        || low.ends_with(".old")
}

/// Kiểm tra đường dẫn có nằm trong vùng rác an toàn đã cho phép hay không.
/// Mọi thao tác xóa đều gọi lại hàm này trước khi gửi lệnh xuống thiết bị.
pub fn is_safe_junk_path(kind: JunkKind, path: &str) -> bool {
    let Some(rel) = strip_storage_prefix(path) else {
        return false;
    };
    let Some(segs) = safe_rel_segments(rel) else {
        return false;
    };
    let name = *segs.last().unwrap_or(&"");
    let top_level = segs.len() == 1;
    let in_download = segs.len() == 2 && segs[0] == "Download";
    match kind {
        JunkKind::AppCache => {
            segs.len() >= 5
                && segs[0] == "Android"
                && segs[1] == "data"
                && !segs[2].is_empty()
                && (segs[3] == "cache" || segs[3] == "code_cache")
        }
        JunkKind::Thumbnails => {
            const THUMB_PREFIXES: &[&str] = &[
                "DCIM/.thumbnails/",
                "Pictures/.thumbnails/",
                "Movies/.thumbnails/",
                ".thumbnails/",
                "Android/.thumbnails/",
                "MIUI/Gallery/.thumbnails/",
                "MIUI/Gallery/cloud/.thumbnailFile/",
                "tencent/MicroMsg/.thumbnails/",
            ];
            THUMB_PREFIXES
                .iter()
                .any(|prefix| rel.starts_with(prefix) && rel.len() > prefix.len())
        }
        JunkKind::Logs => {
            let in_log_dir = (rel.starts_with("logs/")
                || rel.starts_with("log/")
                || rel.starts_with("Download/logs/"))
                && segs.len() >= 2;
            (in_log_dir || top_level || in_download) && is_log_filename(name)
        }
        JunkKind::Temp => {
            let in_temp_dir = (rel.starts_with("tmp/")
                || rel.starts_with(".tmp/")
                || rel.starts_with(".trash/"))
                && segs.len() >= 2;
            in_temp_dir || ((top_level || in_download) && is_temp_filename(name))
        }
        JunkKind::ApkLeftovers => (top_level || in_download) && name.to_ascii_lowercase().ends_with(".apk"),
        JunkKind::SystemCache => false,
    }
}

pub fn scan_junk(adb_bin: Option<&str>, serial: &str) -> Result<JunkScan, String> {
    let adb = resolve_adb_verified(adb_bin);
    let raw = shell_output(&adb, serial, JUNK_SCAN_SCRIPT, 120);
    if !raw.contains("@@END") && raw.trim().is_empty() {
        return Err(format!(
            "Không quét được bộ nhớ thiết bị {serial}. Kiểm tra kết nối ADB và thử lại."
        ));
    }
    Ok(parse_junk_scan(serial, &raw))
}

fn parse_junk_scan(serial: &str, raw: &str) -> JunkScan {
    let sections = split_sections(raw);
    let system_cache_bytes =
        parse_diskstats_cache_bytes(sections.get("DISKSTATS").map(String::as_str).unwrap_or(""));
    let mut files = Vec::new();
    let mut skipped_entries = 0usize;
    for kind in JunkKind::FILE_KINDS {
        let text = sections
            .get(kind.marker())
            .map(String::as_str)
            .unwrap_or("");
        for line in text.lines() {
            let line = line.trim_end_matches('\r');
            if line.trim().is_empty() {
                continue;
            }
            let mut parts = line.splitn(3, '|');
            let mtime = parts.next().and_then(|v| v.parse::<i64>().ok());
            let bytes = parts.next().and_then(|v| v.parse::<u64>().ok());
            let path = parts.next();
            match (mtime, bytes, path) {
                (Some(mtime), Some(bytes), Some(path)) if is_safe_junk_path(kind, path) => {
                    files.push(JunkFile {
                        path: path.to_string(),
                        mtime,
                        bytes,
                        kind,
                    });
                }
                _ => skipped_entries += 1,
            }
        }
    }
    // Loại trùng phòng trường hợp nhiều mẫu quét chồng nhau, rồi sắp xếp giảm dần theo dung lượng.
    files.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    files.dedup_by(|a, b| a.path == b.path && a.kind == b.kind);
    JunkScan {
        serial: serial.to_string(),
        files,
        system_cache_bytes,
        skipped_entries,
    }
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

fn build_junk_delete_script(files: &[JunkFile]) -> Result<String, String> {
    let mut script = String::new();
    for f in files {
        if !is_safe_junk_path(f.kind, &f.path) {
            return Err("Danh sách xóa không hợp lệ. Hãy quét lại.".into());
        }
        let p = shell_quote(&f.path);
        let expected = shell_quote(&format!("{}|{}", f.mtime, f.bytes));
        script.push_str(&format!(
            "p={p}; if [ ! -L \"$p\" ] && [ -f \"$p\" ] && [ \"$(readlink -f \"$p\" 2>/dev/null)\" = \"$p\" ] && [ \"$(stat -c '%Y|%s' \"$p\" 2>/dev/null)\" = {expected} ]; then if rm -- \"$p\" 2>/dev/null; then echo DELETED; else echo FAILED; fi; else echo SKIPPED; fi\n"
        ));
    }
    Ok(script)
}

/// Xóa các tệp rác đã được người dùng chọn sau khi quét.
/// Mỗi tệp được kiểm chứng lại đường dẫn, không phải symlink, mtime/kích thước
/// không đổi so với lúc quét; tệp thay đổi sẽ bị bỏ qua (SKIPPED).
pub fn clean_junk(
    adb_bin: Option<&str>,
    serial: &str,
    scan: &JunkScan,
    selected: &HashSet<JunkKind>,
    mut on_progress: impl FnMut(String),
) -> Result<JunkCleanResult, String> {
    let adb = resolve_adb_verified(adb_bin);
    let targets: Vec<JunkFile> = scan
        .files
        .iter()
        .filter(|f| selected.contains(&f.kind))
        .cloned()
        .collect();
    let total_targets = targets.len();
    let mut result = JunkCleanResult::default();

    for chunk in targets.chunks(20) {
        let script = build_junk_delete_script(chunk)?;
        let (_, output) = run_adb_shell(&adb, serial, &script, Duration::from_secs(60)).map_err(
            |e| {
                format!(
                    "Đã xóa {} tệp trước khi gặp lỗi: {e}. Hãy quét lại trước khi tiếp tục.",
                    result.deleted_files
                )
            },
        )?;
        let mut accounted = 0usize;
        for line in output.lines() {
            match line.trim() {
                "DELETED" => {
                    result.deleted_files += 1;
                    accounted += 1;
                }
                "SKIPPED" => {
                    result.skipped += 1;
                    accounted += 1;
                }
                "FAILED" => {
                    result.failed += 1;
                    accounted += 1;
                }
                _ => {}
            }
        }
        if accounted != chunk.len() {
            return Err(format!(
                "Kết quả xóa không đầy đủ ({} / {} tệp). Đã xóa {} tệp; hãy quét lại trước khi tiếp tục.",
                accounted,
                chunk.len(),
                result.deleted_files
            ));
        }
        // Cộng dung lượng thực tế của các tệp đã xóa (DELETED) trong chunk này:
        // vì output chỉ trả DELETED/SKIPPED/FAILED theo thứ tự từng tệp, ta ánh xạ lại theo thứ tự.
        let statuses: Vec<&str> = output
            .lines()
            .map(str::trim)
            .filter(|l| matches!(*l, "DELETED" | "SKIPPED" | "FAILED"))
            .collect();
        for (f, status) in chunk.iter().zip(statuses.iter()) {
            if *status == "DELETED" {
                result.deleted_bytes = result.deleted_bytes.saturating_add(f.bytes);
            }
        }
        let processed = result.deleted_files + result.skipped + result.failed;
        if processed < total_targets || !targets.is_empty() {
            on_progress(format!("Đang dọn rác: {processed}/{total_targets} tệp…"));
        }
    }

    if selected.contains(&JunkKind::SystemCache) {
        match run_adb_shell(&adb, serial, "pm trim-caches 999999999999", Duration::from_secs(90)) {
            Ok((true, out)) => {
                let low = out.to_ascii_lowercase();
                if low.contains("exception") || low.contains("error") || low.contains("denied") {
                    result.system_cache_trimmed = false;
                    result.system_cache_message = out.trim().to_string();
                } else {
                    result.system_cache_trimmed = true;
                    result.system_cache_message = if out.trim().is_empty() {
                        "Đã dọn cache nội bộ ứng dụng.".into()
                    } else {
                        out.trim().to_string()
                    };
                }
            }
            Ok((false, out)) => {
                result.system_cache_trimmed = false;
                result.system_cache_message = if out.trim().is_empty() {
                    "Thiết bị từ chối pm trim-caches.".into()
                } else {
                    out.trim().to_string()
                };
            }
            Err(e) => {
                result.system_cache_trimmed = false;
                result.system_cache_message = e;
            }
        }
    }
    Ok(result)
}

// ===========================================================================
// 3. KIỂM TRA APP RÁC / THEO DÕI XIAOMI
// ===========================================================================

#[derive(Clone, Debug)]
pub struct TelemetrySetting {
    pub namespace: String,
    pub key: String,
    pub value: String,
    pub risky: bool,
    pub note: String,
}

#[derive(Clone, Debug)]
pub struct XiaomiAuditPackage {
    pub package: String,
    pub group: &'static str,
    pub risk: &'static str,
    pub description: &'static str,
    pub tracking: bool,
    pub status: DebloatStatus,
    pub installed: bool,
    pub running: bool,
    pub restorable: bool,
    pub protected_reason: Option<String>,
}

#[derive(Clone, Debug)]
pub struct XiaomiAuditReport {
    pub themes_enabled: bool,
    pub animation_scales: [String; 3],
    pub serial: String,
    pub model: String,
    pub rom: String,
    pub packages: Vec<XiaomiAuditPackage>,
    pub settings: Vec<TelemetrySetting>,
    pub installed_tracking: usize,
    pub running_tracking: usize,
    pub installed_bloat: usize,
    pub removed_or_disabled: usize,
    pub risky_settings: usize,
    pub score: u32,
}

impl XiaomiAuditReport {
    pub fn score_label(&self) -> &'static str {
        match self.score {
            85..=100 => "Gọn gàng",
            65..=84 => "Nên tối ưu",
            _ => "Nhiều theo dõi / rác",
        }
    }
}

pub const XIAOMI_AUDIT_GROUPS: &[&str] = &[
    "Theo dõi & QC",
    "Game",
    "Cài sẵn",
    "App rác & Preload",
    "AI & Trợ lý TQ",
    "Dịch vụ TQ",
    "Dịch vụ Xiaomi",
    "Bàn phím & Tiện ích",
    "Tiện ích OEM",
];

const XIAOMI_AUDIT_SCRIPT: &str = r#"
echo '@@ENABLED'
pm list packages -e --user 0 2>/dev/null
echo '@@DISABLED'
pm list packages -d --user 0 2>/dev/null
echo '@@ALL'
pm list packages -u 2>/dev/null
echo '@@SUSPENDED'
dumpsys package packages 2>/dev/null | grep -E '^  Package \[|suspended=true'
echo '@@RUNNING'
ps -A -o NAME 2>/dev/null || ps -A 2>/dev/null
echo '@@SET_SECURE'
settings list secure 2>/dev/null | grep -iE 'upload_log_pref|upload_debug_log_pref|track|advert|personaliz|experience|analytic|recommend|suggest|usage|limit_ad|scan|unknown|install_non'
echo '@@SET_GLOBAL'
settings list global 2>/dev/null | grep -iE 'track|advert|personaliz|experience|analytic|recommend|suggest|ota|auto_update|auto_install|scan_always|adb|debug|development|install_non'
echo '@@SET_SYSTEM'
settings list system 2>/dev/null | grep -iE 'track|advert|personaliz|experience|analytic|recommend|suggest'
echo '@@ANIMATIONS'
settings get global window_animation_scale
settings get global transition_animation_scale
settings get global animator_duration_scale
echo '@@META'
echo "model=$(getprop ro.product.model 2>/dev/null)"
echo "brand=$(getprop ro.product.manufacturer 2>/dev/null)"
echo "hyperos=$(getprop ro.mi.os.version.name 2>/dev/null)"
echo "miui=$(getprop ro.miui.ui.version.name 2>/dev/null)"
echo "android=$(getprop ro.build.version.release 2>/dev/null)"
echo "region=$(getprop ro.miui.region 2>/dev/null)"
echo '@@IME'
settings get secure default_input_method 2>/dev/null
echo '@@LAUNCHER'
cmd package resolve-activity --brief -c android.intent.category.HOME -a android.intent.action.MAIN 2>/dev/null
echo '@@END'
"#;

fn evaluate_setting(_namespace: &str, key: &str, value: &str) -> (bool, String) {
    let l = key.to_ascii_lowercase();
    let v = value.trim();
    if l.contains("limit_ad") {
        if v == "0" {
            (
                true,
                "Đang cho phép cá nhân hóa quảng cáo (nên đặt limit_ad_tracking=1)".into(),
            )
        } else if v == "1" {
            (false, "Đã giới hạn theo dõi quảng cáo".into())
        } else {
            (false, format!("Giá trị hiện tại: {v}"))
        }
    } else if l.contains("user_experience") {
        if v == "1" {
            (
                true,
                "Chương trình trải nghiệm người dùng đang bật (gửi dữ liệu sử dụng)".into(),
            )
        } else {
            (false, "Chương trình trải nghiệm người dùng đã tắt".into())
        }
    } else if matches!(l.as_str(),"upload_log_pref"|"upload_debug_log_pref"){
        (v=="1","Tùy chọn gửi nhật ký chẩn đoán Xiaomi, không phải công tắc quảng cáo.".into())
    } else if l.contains("personalized") {
        if v == "1" {
            (true, "Quảng cáo / đề xuất cá nhân hóa đang bật".into())
        } else {
            if v=="0" {(false,"Cá nhân hóa đã tắt".into())}
            else {(false,"Giá trị riêng của ROM, kiểm tra trong mục Dịch vụ quảng cáo.".into())}
        }
    } else if l.contains("scan_always")
        || l.contains("wifi_scan")
        || l.contains("ble_scan")
        || l.contains("bluetooth_scan")
    {
        if v == "1" {
            (true, "Quét Wi-Fi/Bluetooth luôn bật (dùng cho định vị)".into())
        } else {
            (false, "Quét nền đã tắt".into())
        }
    } else if l.contains("adb_enabled") || l.contains("adb_wifi") {
        if v == "1" {
            (true, "ADB / Gỡ lỗi không dây đang bật".into())
        } else {
            (false, "ADB đang tắt".into())
        }
    } else if l.contains("development_settings") {
        if v == "1" {
            (true, "Tùy chọn nhà phát triển đang bật".into())
        } else {
            (false, "Tùy chọn nhà phát triển đã tắt".into())
        }
    } else if l.contains("install_non_market") {
        if v == "1" {
            (true, "Cho phép cài app ngoài nguồn (Unknown sources)".into())
        } else {
            (false, "Cài app ngoài nguồn đang tắt".into())
        }
    } else if l.contains("auto_update") || l.contains("auto_install") || l.contains("ota") {
        if v == "1" {
            (true, "Tự động cập nhật / cài đặt đang bật".into())
        } else {
            (false, "Tự động cập nhật đã tắt".into())
        }
    } else if v == "1" {
        (true, "Cài đặt theo dõi / đề xuất đang bật".into())
    } else if v == "0" {
        (false, "Đang tắt".into())
    } else {
        (false, format!("Giá trị: {v}"))
    }
}

fn is_privacy_setting_key(key: &str) -> bool {
    let l = key.to_ascii_lowercase();
    [
        "limit_ad",
        "user_experience",
        "personalized",
        "upload_log_pref",
        "upload_debug_log_pref",
        "ad_tracking",
        "analytics",
        "tracking",
        "recommend",
        "suggest",
        "scan_always",
        "wifi_scan",
        "ble_scan",
        "bluetooth_scan",
        "ota_disable",
        "auto_update",
        "auto_install",
        "usage_stats",
        "anonymous",
        "install_non_market",
        "adb_enabled",
        "adb_wifi",
        "development_settings",
        "miui_optimization",
        "send_diagnostic",
        "diagnostic",
    ]
    .iter()
    .any(|kw| l.contains(kw))
}

fn parse_settings_section(namespace: &str, text: &str, out: &mut Vec<TelemetrySetting>) {
    let mut seen = HashSet::new();
    for line in text.lines() {
        let line = line.trim();
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        if key.is_empty() || value.is_empty() || value == "null" {
            continue;
        }
        if key.ends_with("_time") || !is_privacy_setting_key(key) || !seen.insert(key.to_string()) {
            continue;
        }
        let (risky, note) = evaluate_setting(namespace, key, value);
        out.push(TelemetrySetting {
            namespace: namespace.to_string(),
            key: key.to_string(),
            value: value.to_string(),
            risky,
            note,
        });
    }
}

pub fn xiaomi_audit_scan(adb_bin: Option<&str>, serial: &str) -> Result<XiaomiAuditReport, String> {
    let adb = resolve_adb_verified(adb_bin);
    let raw = shell_output(&adb, serial, XIAOMI_AUDIT_SCRIPT, 60);
    if !raw.contains("@@END") && raw.trim().is_empty() {
        return Err(format!(
            "Không quét được thiết bị {serial}. Kiểm tra kết nối ADB và thử lại."
        ));
    }
    Ok(parse_xiaomi_audit(serial, &raw))
}

fn parse_xiaomi_audit(serial: &str, raw: &str) -> XiaomiAuditReport {
    let sections = split_sections(raw);
    let get = |name: &str| sections.get(name).map(String::as_str).unwrap_or("");

    let enabled = parse_package_list(get("ENABLED"));
    let disabled = parse_package_list(get("DISABLED"));
    let all = parse_package_list(get("ALL"));
    let suspended = parse_suspended_packages_from_dumpsys(get("SUSPENDED"));
    let running = parse_process_names(get("RUNNING"));
    let meta = parse_key_values(get("META"));
    let active_ime = parse_default_ime_package(get("IME"));
    let active_launcher = parse_default_launcher_package(get("LAUNCHER"));

    let mut settings = Vec::new();
    parse_settings_section("secure", get("SET_SECURE"), &mut settings);
    parse_settings_section("global", get("SET_GLOBAL"), &mut settings);
    parse_settings_section("system", get("SET_SYSTEM"), &mut settings);
    settings.sort_by(|a, b| {
        b.risky
            .cmp(&a.risky)
            .then_with(|| a.namespace.cmp(&b.namespace))
            .then_with(|| a.key.cmp(&b.key))
    });

    let mut packages = Vec::with_capacity(XIAOMI_AUDIT_PRESETS.len());
    let mut installed_tracking = 0usize;
    let mut running_tracking = 0usize;
    let mut installed_bloat = 0usize;
    let mut removed_or_disabled = 0usize;

    for preset in XIAOMI_AUDIT_PRESETS {
        let pkg = preset.package;
        let is_suspended = suspended.contains(pkg);
        let is_enabled = !is_suspended && enabled.contains(pkg);
        let is_disabled = !is_suspended && !is_enabled && disabled.contains(pkg);
        let exists_uninstalled =
            !is_suspended && !is_enabled && !is_disabled && all.contains(pkg);
        let status = if is_suspended {
            DebloatStatus::SuspendedUser0
        } else if is_enabled {
            DebloatStatus::Installed
        } else if is_disabled {
            DebloatStatus::DisabledUser0
        } else if exists_uninstalled {
            DebloatStatus::RemovedUser0
        } else {
            DebloatStatus::NotPresent
        };
        let installed = status == DebloatStatus::Installed;
        let restorable = matches!(
            status,
            DebloatStatus::DisabledUser0
                | DebloatStatus::SuspendedUser0
                | DebloatStatus::RemovedUser0
        );
        let is_running = running.contains(pkg);
        let protected_reason = if is_core_protected_package(pkg) {
            Some("Gói lõi hệ thống".to_string())
        } else if active_ime.as_deref() == Some(pkg) {
            Some("Bàn phím đang dùng".to_string())
        } else if active_launcher.as_deref() == Some(pkg) {
            Some("Màn hình chính đang dùng".to_string())
        } else {
            None
        };
        if preset.tracking && installed {
            installed_tracking += 1;
        }
        if preset.tracking && is_running {
            running_tracking += 1;
        }
        if installed && !preset.tracking {
            installed_bloat += 1;
        }
        if restorable || is_suspended {
            removed_or_disabled += 1;
        }
        packages.push(XiaomiAuditPackage {
            package: pkg.to_string(),
            group: preset.group,
            risk: preset.risk,
            description: preset.description,
            tracking: preset.tracking,
            status,
            installed,
            running: is_running,
            restorable,
            protected_reason,
        });
    }

    let risky_settings = settings.iter().filter(|s| s.risky).count();
    let score_i = 100
        - (installed_tracking as i32 * 3).min(30)
        - (running_tracking as i32 * 4).min(20)
        - (risky_settings as i32 * 3).min(15)
        - (installed_bloat as i32 / 8).min(10);

    let model = meta
        .get("model")
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| serial.to_string());
    let hyperos = meta.get("hyperos").map(String::as_str).unwrap_or("");
    let miui = meta.get("miui").map(String::as_str).unwrap_or("");
    let android = meta.get("android").map(String::as_str).unwrap_or("");
    let rom = if !hyperos.is_empty() {
        format!("HyperOS {hyperos} · Android {android}")
    } else if !miui.is_empty() {
        format!("MIUI {miui} · Android {android}")
    } else {
        format!("Android {android}")
    };

    let mut scales=get("ANIMATIONS").lines();
    XiaomiAuditReport {
        themes_enabled: enabled.contains("com.android.thememanager") && !suspended.contains("com.android.thememanager"),
        animation_scales: std::array::from_fn(|_|match scales.next().map(str::trim) {
            Some("null")=>"mặc định".into(),
            Some(n) if n.parse::<f32>().is_ok()=>format!("{n}×"),
            _=>"chưa rõ".into()
        }),
        serial: serial.to_string(),
        model,
        rom,
        packages,
        settings,
        installed_tracking,
        running_tracking,
        installed_bloat,
        removed_or_disabled,
        risky_settings,
        score: score_i.clamp(0, 100) as u32,
    }
}

#[derive(Clone, Debug)]
pub struct PrivacyFixStep {
    pub label: &'static str,
    pub ok: bool,
    pub output: String,
}

#[derive(Clone, Debug)]
pub struct PrivacyFixReport {
    pub steps: Vec<PrivacyFixStep>,
}

impl PrivacyFixReport {
    pub fn ok_count(&self) -> usize {
        self.steps.iter().filter(|s| s.ok).count()
    }
}

#[derive(Clone, Copy)]
pub enum XiaomiAction {
    Privacy,
    Diagnostics,
    Fast,
    Normal,
}

fn verify_setting(ok: bool, out: &str, expected: &str) -> Result<(), String> {
    let low = out.to_ascii_lowercase();
    if low.contains("permission") || low.contains("securityexception") || low.contains("denied") {
        return Err(
            "HyperOS chặn ghi. Kiểm tra Gỡ lỗi USB (Cài đặt bảo mật) và kết nối lại.".into(),
        );
    }
    if out.trim() == "unsupported" {
        return Err("ROM không có tùy chọn này hoặc giá trị chưa được hỗ trợ.".into());
    }
    if !ok || out.trim() != expected {
        return Err("Không xác minh được giá trị sau khi ghi.".into());
    }
    Ok(())
}

/// Only write the fixed keys for the selected action. Confirm each value on the device.
pub fn apply_xiaomi_action(
    adb_bin: Option<&str>,
    serial: &str,
    action: XiaomiAction,
) -> Result<PrivacyFixReport, String> {
    let adb = resolve_adb_verified(adb_bin);
    let scale = if matches!(action, XiaomiAction::Fast) {
        "0.5"
    } else {
        "1.0"
    };
    let specs: &[(&str, &str, &str, &str)] = match action {
        XiaomiAction::Diagnostics => &[
            ("Tải nhật ký", "secure", "upload_log_pref", "0"),
            ("Tải nhật ký gỡ lỗi", "secure", "upload_debug_log_pref", "0"),
        ],
        XiaomiAction::Privacy => &[
            (
                "Trải nghiệm người dùng",
                "secure",
                "user_experience_program",
                "0",
            ),
            (
                "Giới hạn theo dõi quảng cáo",
                "secure",
                "limit_ad_tracking",
                "1",
            ),
            ("Quét Wi-Fi nền", "global", "wifi_scan_always_enabled", "0"),
            (
                "Quét Bluetooth nền",
                "global",
                "ble_scan_always_enabled",
                "0",
            ),
        ],
        _ => &[
            ("Cửa sổ", "global", "window_animation_scale", scale),
            (
                "Chuyển màn hình",
                "global",
                "transition_animation_scale",
                scale,
            ),
            ("Hiệu ứng", "global", "animator_duration_scale", scale),
        ],
    };
    let mut steps = Vec::new();
    for &(label, ns, key, value) in specs {
        let write = format!("settings put {ns} {key} {value} && settings get {ns} {key}");
        // Xiaomi-specific preferences may be absent on other ROMs.
        let cmd = if matches!(action, XiaomiAction::Diagnostics) {
            format!("case $(settings get {ns} {key}) in 1) {write} ;; 0) echo 0 ;; *) echo unsupported ;; esac")
        } else {
            write
        };
        let check = run_adb_shell(&adb, serial, &cmd, Duration::from_secs(15))
            .and_then(|(ok, out)| verify_setting(ok, &out, value));
        steps.push(PrivacyFixStep {
            label,
            ok: check.is_ok(),
            output: check.err().unwrap_or_default(),
        });
    }
    Ok(PrivacyFixReport { steps })
}

// ===========================================================================
// TESTS
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xiaomi_settings_readback(){
        let report=parse_xiaomi_audit("test","@@ENABLED\npackage:com.android.thememanager\n@@ANIMATIONS\n0.5\n1.0\nnull\n@@END\n");
        assert!(report.themes_enabled);
        assert_eq!(report.animation_scales,["0.5×","1.0×","mặc định"]);
        assert!(!evaluate_setting("global","personalized_ad_enabled","3").1.contains("đã tắt"));
        assert!(verify_setting(true,"0.5","0.5").is_ok());
        assert!(verify_setting(true,"1.0","0.5").is_err());
        assert!(verify_setting(true,"SecurityException: Permission denial","0.5").is_err());
    }

    #[test]
    fn props_and_sections_parse() {
        let raw = "@@PROPS\n[ro.product.model]: [25019PNF3C]\n[ro.mi.os.version.name]: [2.0.5.0]\n@@END\n";
        let sections = split_sections(raw);
        let props = parse_props(&sections["PROPS"]);
        assert_eq!(props.get("ro.product.model").map(String::as_str), Some("25019PNF3C"));
        assert_eq!(
            props.get("ro.mi.os.version.name").map(String::as_str),
            Some("2.0.5.0")
        );
    }

    #[test]
    fn parse_mem_battery_df_diskstats() {
        let mem = parse_meminfo_kb("MemTotal: 8025332 kB\nMemAvailable: 3456789 kB\n");
        assert_eq!(mem["MemTotal"], 8_025_332);
        let bat = parse_battery("level: 85\ntemperature: 315\nhealth: 2\nstatus: 2\n");
        assert_eq!(bat["temperature"], "315");
        let df = parse_df_kb(
            "Filesystem 1K-blocks Used Available Use% Mounted on\n/dev/block/dm-0 100000 60000 40000 60% /data\n",
        );
        assert_eq!(df.len(), 1);
        assert_eq!(df[0].0, "/data");
        assert_eq!(df[0].4, 60);
        assert_eq!(
            parse_diskstats_cache_bytes("Latency: 1ms\nCache Size: 2048K\n"),
            2048 * 1024
        );
        assert_eq!(parse_diskstats_cache_bytes("Cache Size: 1048576\n"), 1_048_576);
    }

    #[test]
    fn parse_ipv4_and_process_names() {
        let ips = parse_ipv4(
            "1: lo: <LOOPBACK,UP> mtu 65536\n    inet 127.0.0.1/8 scope host lo\n2: wlan0: <UP> mtu 1500\n    inet 10.0.0.5/24 brd 10.0.0.255 scope global wlan0\n",
        );
        assert!(ips.iter().any(|s| s.contains("wlan0") && s.contains("10.0.0.5/24")));
        let ifcfg = parse_ipv4(
            "wlan0: flags=4163<UP,BROADCAST,RUNNING,MULTICAST>  mtu 1500\n        inet 192.168.1.9  netmask 255.255.255.0  broadcast 192.168.1.255\n",
        );
        assert!(ifcfg.iter().any(|s| s == "wlan0: 192.168.1.9"));
        let procs = parse_process_names(
            "NAME\ncom.miui.analytics\ncom.xiaomi.security.onetrack:remote\n[kswapd0]\n",
        );
        assert!(procs.contains("com.miui.analytics"));
        assert!(procs.contains("com.xiaomi.security.onetrack"));
        assert_eq!(procs.len(), 2);
    }

    #[test]
    fn device_scan_marks_unlocked_and_tracking() {
        let raw = r#"
@@PROPS
[ro.product.model]: [25019PNF3C]
[ro.product.manufacturer]: [Xiaomi]
[ro.mi.os.version.name]: [2.0.5.0]
[ro.build.version.release]: [15]
[ro.build.version.sdk]: [35]
[ro.build.version.security_patch]: [2026-11-01]
[ro.boot.flash.locked]: [0]
[ro.boot.verifiedbootstate]: [orange]
[ro.crypto.state]: [encrypted]
@@MEM
MemTotal: 8000000 kB
MemAvailable: 2000000 kB
@@CPU
processor : 0
processor : 1
Hardware : SM7550
@@MAXFREQ
2400000
@@DF
Filesystem 1K-blocks Used Available Use% Mounted on
/dev/block/dm-0 100000000 91000000 9000000 91% /data
@@BATTERY
level: 80
temperature: 350
health: 2
status: 2
voltage: 4100
@@DISKSTATS
Cache Size: 1024K
@@IP
2: wlan0: <UP>
    inet 10.0.0.5/24 scope global wlan0
@@ROUTE
default via 10.0.0.1 dev wlan0
@@PKGCOUNTS
100
30
70
2
@@PKGS
package:com.miui.analytics
package:com.example.app
@@PS
NAME
com.miui.analytics
com.example.app
@@TOP
Tasks: 10 total
PID USER PR NI VIRT RES SHR S %CPU %MEM TIME+ ARGS
1234 u0_a1 10 -10 1G 500M 100M S 10.0 5.0 0:10.00 com.example.app
@@SECURITY
selinux=Enforcing
su=
adb_enabled=1
dev_options=1
adb_wifi=1
unknown_sources=0
@@END
"#;
        let report = parse_device_scan("10.0.1.2:5555", raw);
        assert!(report.findings.iter().any(|f| f.title.contains("Bootloader")));
        assert!(report.findings.iter().any(|f| f.title.contains("theo dõi")));
        assert!(report.findings.iter().any(|f| f.title.contains("Bộ nhớ")));
        assert_eq!(report.tracking_installed, 1);
        assert_eq!(report.tracking_running, 1);
        assert!(report.score < 100);
        assert!(report.to_text().contains("BÁO CÁO QUÉT THIẾT BỊ"));
    }

    #[test]
    fn junk_path_validation_is_strict() {
        let r = "/storage/emulated/0";
        assert!(is_safe_junk_path(
            JunkKind::AppCache,
            &format!("{r}/Android/data/com.foo/cache/a.bin")
        ));
        assert!(is_safe_junk_path(
            JunkKind::Thumbnails,
            &format!("{r}/DCIM/.thumbnails/1.jpg")
        ));
        assert!(!is_safe_junk_path(
            JunkKind::Thumbnails,
            &format!("{r}/DCIM/photo.jpg")
        ));
        assert!(is_safe_junk_path(JunkKind::Logs, &format!("{r}/logcat.txt")));
        assert!(is_safe_junk_path(
            JunkKind::Logs,
            &format!("{r}/Download/logs/old.log")
        ));
        assert!(!is_safe_junk_path(
            JunkKind::Logs,
            &format!("{r}/Download/important.txt")
        ));
        assert!(is_safe_junk_path(JunkKind::Temp, &format!("{r}/Download/a.tmp")));
        assert!(is_safe_junk_path(
            JunkKind::ApkLeftovers,
            &format!("{r}/Download/app.apk")
        ));
        assert!(!is_safe_junk_path(
            JunkKind::ApkLeftovers,
            &format!("{r}/Android/data/com.foo/files/a.apk")
        ));
        for bad in [
            format!("{r}/Android/data/com.foo/cache/../../DCIM/a.jpg"),
            format!("{r}/Android/data/com.foo/cache/./a.bin"),
            "/data/data/com.foo/cache/a.bin".to_string(),
            format!("{r}/Android/data/com.foo/cache/"),
        ] {
            assert!(!is_safe_junk_path(JunkKind::AppCache, &bad), "accepted {bad}");
        }
    }

    #[test]
    fn junk_delete_script_revalidates() {
        let good = JunkFile {
            path: "/storage/emulated/0/Download/a.tmp".into(),
            mtime: 100,
            bytes: 5,
            kind: JunkKind::Temp,
        };
        let script = build_junk_delete_script(&[good]).unwrap();
        assert!(script.contains("readlink -f"));
        assert!(script.contains("'100|5'"));
        let bad = JunkFile {
            path: "/storage/emulated/0/DCIM/photo.jpg".into(),
            mtime: 1,
            bytes: 5,
            kind: JunkKind::Temp,
        };
        assert!(build_junk_delete_script(&[bad]).is_err());
    }

    #[test]
    fn parse_junk_scan_collects_and_skips_unsafe() {
        let root = "/storage/emulated/0";
        let raw = format!(
            "@@DISKSTATS\nCache Size: 4096K\n@@AppCache\n1|100|{root}/Android/data/com.foo/cache/a.tmp\n2|20|{root}/DCIM/evil.jpg\n@@Thumbnails\n3|30|{root}/DCIM/.thumbnails/t.jpg\n@@Logs\n@@Temp\n4|40|{root}/Download/b.bak\n@@ApkLeftovers\n5|50|{root}/Download/setup.apk\n@@END\n"
        );
        let scan = parse_junk_scan("dev", &raw);
        assert_eq!(scan.files.len(), 4);
        assert_eq!(scan.skipped_entries, 1);
        assert_eq!(scan.system_cache_bytes, 4096 * 1024);
        assert_eq!(scan.kind_stats(JunkKind::Thumbnails), (30, 1));
        let mut selected = HashSet::new();
        selected.insert(JunkKind::SystemCache);
        selected.insert(JunkKind::AppCache);
        assert_eq!(scan.selected_totals(&selected), (4096 * 1024 + 100, 1));
    }

    #[test]
    fn settings_evaluation_and_audit_parse() {
        assert!(evaluate_setting("secure", "limit_ad_tracking", "0").0);
        assert!(!evaluate_setting("secure", "limit_ad_tracking", "1").0);
        assert!(evaluate_setting("secure", "user_experience_program", "1").0);
        assert!(evaluate_setting("global", "wifi_scan_always_enabled", "1").0);
        let raw = r#"
@@ENABLED
package:com.miui.analytics
package:com.miui.hybrid
package:com.example.keep
@@DISABLED
package:com.miui.msa.global
@@ALL
package:com.miui.analytics
package:com.miui.hybrid
package:com.miui.msa.global
package:com.example.keep
@@SUSPENDED
@@RUNNING
NAME
com.miui.analytics
com.example.keep
@@SET_SECURE
user_experience_program=1
limit_ad_tracking=0
@@SET_GLOBAL
wifi_scan_always_enabled=1
@@SET_SYSTEM
@@META
model=25019PNF3C
hyperos=2.0.5.0
android=15
@@IME
com.example.keyboard/.Keyboard
@@LAUNCHER
com.example.launcher/.Home
@@END
"#;
        let report = parse_xiaomi_audit("dev", raw);
        let analytics = report
            .packages
            .iter()
            .find(|p| p.package == "com.miui.analytics")
            .unwrap();
        assert_eq!(analytics.status, DebloatStatus::Installed);
        assert!(analytics.running && analytics.tracking);
        let msa = report
            .packages
            .iter()
            .find(|p| p.package == "com.miui.msa.global")
            .unwrap();
        assert_eq!(msa.status, DebloatStatus::DisabledUser0);
        assert!(msa.restorable);
        assert_eq!(report.installed_tracking, 2);
        assert_eq!(report.running_tracking, 1);
        assert!(report.risky_settings >= 3);
        assert!(report.score < 100);
        assert_eq!(report.rom, "HyperOS 2.0.5.0 · Android 15");
    }

    #[test]
    fn xiaomi_presets_are_unique_and_safe() {
        let mut seen = HashSet::new();
        for p in XIAOMI_AUDIT_PRESETS {
            assert!(seen.insert(p.package), "duplicate preset {}", p.package);
            assert!(crate::hyperos::is_valid_package(p.package));
            assert!(!is_core_protected_package(p.package), "core package {}", p.package);
            assert!(!p.package.is_empty());
            assert!(!p.description.is_empty());
            assert!(XIAOMI_AUDIT_GROUPS.contains(&p.group) || p.group == "Theo dõi & QC");
            assert!(p.risk == "An toàn" || p.risk == "Cân nhắc");
            assert_ne!(p.package, "com.xiaomi.finddevice");
            assert_ne!(p.package, "com.android.updater");
            assert_ne!(p.package, "com.xiaomi.account");
        }
        assert!(XIAOMI_AUDIT_PRESETS.len() >= 300);
        assert!(XIAOMI_AUDIT_PRESETS.iter().any(|p| p.tracking));
    }
}
