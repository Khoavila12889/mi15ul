//! Wireless ADB (Wi-Fi Debugging) connection, Android 11+ / HyperOS pairing
//! (6-digit code & QR code), mDNS discovery, 1-click USB-to-Wi-Fi switch
//! (`adb tcpip`), and saved wireless endpoint history.

use std::collections::HashSet;
use std::fs;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::hyperos::{resolve_adb_verified, run_adb_shell, run_command_capture};

static QR_NONCE: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MdnsService {
    pub instance: String,
    pub service_type: String,
    pub ip: String,
    pub port: u16,
}

impl MdnsService {
    pub fn endpoint(&self) -> String {
        format!("{}:{}", self.ip, self.port)
    }

    pub fn is_pairing(&self) -> bool {
        self.service_type.contains("pairing")
    }

    pub fn is_connect(&self) -> bool {
        self.service_type.contains("connect") || self.service_type.starts_with("_adb._tcp")
    }

    pub fn kind_label(&self) -> &'static str {
        if self.is_pairing() {
            "Ghép đôi (Pairing)"
        } else if self.is_connect() {
            "Kết nối (Connect)"
        } else {
            "Khác"
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedWifiDevice {
    pub ip: String,
    pub connect_port: u16,
    pub pair_port: Option<u16>,
    pub model: String,
    pub last_connected_epoch: u64,
}

impl SavedWifiDevice {
    pub fn endpoint(&self) -> String {
        format!("{}:{}", self.ip, self.connect_port)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WifiActionReport {
    pub ok: bool,
    pub endpoint: Option<String>,
    pub paired: bool,
    pub connected: bool,
    pub message: String,
    pub raw_output: String,
}

/// A wireless ADB endpoint that is currently listed by `adb devices`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WirelessDevice {
    pub serial: String,
    pub model: String,
    pub state: String,
}

impl WirelessDevice {
    pub fn is_online(&self) -> bool {
        self.state == "device"
    }

    pub fn is_tls_mdns(&self) -> bool {
        self.serial.contains("._adb-tls-") || self.serial.contains("._adb._tcp")
    }
}

/// Combined result of a Wi-Fi device scan: mDNS advertisements, endpoints that
/// are currently listed by ADB (online/offline/unauthorized), previously saved
/// devices, and mDNS daemon status.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WifiScanReport {
    pub services: Vec<MdnsService>,
    pub connected: Vec<WirelessDevice>,
    pub saved: Vec<SavedWifiDevice>,
    pub mdns_available: bool,
    pub mdns_info: String,
}

/// Android 11+ / HyperOS Wireless Debugging QR code pairing session.
///
/// Android's "Pair device with QR code" scanner expects:
/// `WIFI:T:ADB;S:<service_name>;P:<password>;;`
/// Once scanned, the phone advertises `<service_name>` under
/// `_adb-tls-pairing._tcp.` over mDNS and accepts `adb pair <ip>:<port> <password>`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QrPairingSession {
    pub service_name: String,
    pub password: String,
}

impl QrPairingSession {
    pub fn generate() -> Self {
        let nonce = QR_NONCE.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let pid = std::process::id();

        let mut hasher = Sha256::new();
        hasher.update(nanos.to_le_bytes());
        hasher.update(pid.to_le_bytes());
        hasher.update(nonce.to_le_bytes());
        hasher.update(b"android-dashboard-adb-qr-v1");
        let digest = hasher.finalize();

        const ALPHANUM: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
        let svc_suffix: String = digest[0..10]
            .iter()
            .map(|b| ALPHANUM[(*b as usize) % ALPHANUM.len()] as char)
            .collect();
        let password: String = digest[10..22]
            .iter()
            .map(|b| ALPHANUM[(*b as usize) % ALPHANUM.len()] as char)
            .collect();

        Self {
            service_name: format!("studio-{svc_suffix}"),
            password,
        }
    }

    pub fn qr_payload(&self) -> String {
        format!("WIFI:T:ADB;S:{};P:{};;", self.service_name, self.password)
    }
}

pub fn is_wireless_serial(serial: &str) -> bool {
    let s = serial.trim();
    if s.contains("._adb-tls-") || s.contains("._adb._tcp") {
        return true;
    }
    if let Some((host, port)) = s.rsplit_once(':') {
        !host.is_empty()
            && !host.starts_with("emulator-")
            && port.parse::<u16>().is_ok()
            && is_valid_host(host)
    } else {
        false
    }
}

pub fn is_valid_host(host: &str) -> bool {
    let h = host.trim();
    !h.is_empty()
        && h.len() <= 253
        && h.bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        && h.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

pub fn parse_host_port(
    host_or_endpoint: &str,
    port_input: &str,
    default_port: Option<u16>,
) -> Result<(String, u16), String> {
    let raw_host = host_or_endpoint.trim();
    if raw_host.is_empty() {
        return Err("Vui lòng nhập địa chỉ IP của điện thoại (VD: 192.168.1.50).".into());
    }

    let (host, inline_port) = if let Some((h, p)) = raw_host.rsplit_once(':') {
        let parsed = p
            .trim()
            .parse::<u16>()
            .map_err(|_| format!("Cổng (Port) không hợp lệ trong '{raw_host}'."))?;
        (h.trim(), Some(parsed))
    } else {
        (raw_host, None)
    };

    if !is_valid_host(host) {
        return Err(format!("Địa chỉ IP / Host không hợp lệ: '{host}'."));
    }

    let port = if let Some(p) = inline_port {
        p
    } else if !port_input.trim().is_empty() {
        port_input
            .trim()
            .parse::<u16>()
            .map_err(|_| format!("Cổng (Port) không hợp lệ: '{}'.", port_input.trim()))?
    } else if let Some(dp) = default_port {
        dp
    } else {
        return Err("Vui lòng nhập cổng (Port) hiển thị trong mục Gỡ lỗi không dây trên điện thoại.".into());
    };

    if port == 0 {
        return Err("Cổng (Port) phải nằm trong khoảng 1..65535.".into());
    }

    Ok((host.to_string(), port))
}

pub fn validate_pairing_code(code: &str) -> Result<String, String> {
    let clean: String = code
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    if clean.len() < 4 || clean.len() > 32 || !clean.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("Mã ghép nối (Pairing code) phải gồm 6 chữ số hiển thị trên điện thoại.".into());
    }
    Ok(clean)
}

pub fn parse_mdns_services_output(raw: &str) -> Vec<MdnsService> {
    let mut list = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("List of discovered") {
            continue;
        }
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if parts.len() < 3 {
            continue;
        }
        let instance = parts[0].trim();
        let service_type = parts[1].trim();
        let addr = parts[parts.len() - 1].trim();
        if let Some((ip, port_str)) = addr.rsplit_once(':') {
            if is_valid_host(ip) {
                if let Ok(port) = port_str.parse::<u16>() {
                    if port > 0 {
                        list.push(MdnsService {
                            instance: instance.to_string(),
                            service_type: service_type.to_string(),
                            ip: ip.to_string(),
                            port,
                        });
                    }
                }
            }
        }
    }
    list
}

pub fn check_mdns_status(adb_bin: Option<&str>) -> (bool, String) {
    let adb = resolve_adb_verified(adb_bin);
    let args = vec!["mdns".to_string(), "check".to_string()];
    match run_command_capture(&adb, &args, Duration::from_secs(5)) {
        Ok((ok, out)) => {
            let trimmed = out.trim().to_string();
            let low = trimmed.to_ascii_lowercase();
            let available = ok
                && !low.contains("mdns daemon unavailable")
                && !low.contains("error")
                && !trimmed.is_empty();
            (
                available,
                if trimmed.is_empty() {
                    "mDNS không phản hồi".into()
                } else {
                    trimmed
                },
            )
        }
        Err(e) => (false, e),
    }
}

pub fn discover_mdns_services(adb_bin: Option<&str>) -> Result<Vec<MdnsService>, String> {
    let adb = resolve_adb_verified(adb_bin);
    let args = vec!["mdns".to_string(), "services".to_string()];
    let (_, out) = run_command_capture(&adb, &args, Duration::from_secs(10))?;
    Ok(parse_mdns_services_output(&out))
}

/// Parses ALL wireless endpoints from `adb devices -l` output (including
/// `device`, `offline`, and `unauthorized` states).
pub fn parse_all_wireless_devices_output(raw: &str) -> Vec<WirelessDevice> {
    let mut list = Vec::new();
    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("List of devices") || line.starts_with('*') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(serial) = parts.next() else { continue };
        let Some(state) = parts.next() else { continue };
        if !is_wireless_serial(serial) {
            continue;
        }
        let model = parts
            .find_map(|p| p.strip_prefix("model:"))
            .unwrap_or("")
            .to_string();
        list.push(WirelessDevice {
            serial: serial.to_string(),
            model,
            state: state.to_string(),
        });
    }
    list
}

/// Parses online wireless endpoints (`state == "device"`) from `adb devices -l` output.
pub fn parse_wireless_devices_output(raw: &str) -> Vec<WirelessDevice> {
    parse_all_wireless_devices_output(raw)
        .into_iter()
        .filter(|d| d.state == "device")
        .collect()
}

/// Scans for Wi-Fi devices using every source available:
/// * `adb devices -l` — endpoints currently known to ADB (online, offline, unauthorized).
/// * `adb mdns check` & `adb mdns services` — devices advertising Wireless Debugging in LAN.
/// * previously saved Wi-Fi endpoints.
pub fn scan_wifi_devices(adb_bin: Option<&str>) -> Result<WifiScanReport, String> {
    let adb = resolve_adb_verified(adb_bin);
    let _ = run_command_capture(&adb, &["start-server".to_string()], Duration::from_secs(8));
    let args = vec!["devices".to_string(), "-l".to_string()];
    let (_, out) = run_command_capture(&adb, &args, Duration::from_secs(10))
        .map_err(|e| format!("Không chạy được adb để quét thiết bị: {e}"))?;
    let connected = parse_all_wireless_devices_output(&out);
    let (mdns_available, mdns_info) = check_mdns_status(Some(&adb));
    let services = if mdns_available {
        discover_mdns_services(Some(&adb)).unwrap_or_default()
    } else {
        Vec::new()
    };
    Ok(WifiScanReport {
        services,
        connected,
        saved: load_saved_wifi_devices(),
        mdns_available,
        mdns_info,
    })
}

pub fn parse_wlan_ip_from_output(raw: &str) -> Option<String> {
    let re = Regex::new(
        r"\b((?:192\.168|10\.\d{1,3}|172\.(?:1[6-9]|2\d|3[0-1]))\.\d{1,3}\.\d{1,3})\b",
    )
    .ok()?;
    let valid = |ip: &str| !ip.ends_with(".255") && !ip.ends_with(".0") && ip != "127.0.0.1";

    for key in ["src", "inet"] {
        for line in raw.lines() {
            let mut tokens = line.split_whitespace();
            while let Some(token) = tokens.next() {
                if token == key {
                    if let Some(next) = tokens.next() {
                        let candidate = next.split('/').next().unwrap_or(next);
                        if re.is_match(candidate) && valid(candidate) {
                            return Some(candidate.to_string());
                        }
                    }
                }
            }
        }
    }

    for line in raw.lines() {
        for cap in re.captures_iter(line) {
            if let Some(m) = cap.get(1) {
                let ip = m.as_str();
                if valid(ip) {
                    return Some(ip.to_string());
                }
            }
        }
    }
    None
}

pub fn detect_device_wlan_ip(adb_bin: Option<&str>, serial: &str) -> Option<String> {
    let adb = resolve_adb_verified(adb_bin);
    let script = concat!(
        "ip -4 route get 1.1.1.1 2>/dev/null | grep -oE 'src [0-9.]+' | awk '{print $2}'; ",
        "ip -4 addr show wlan0 2>/dev/null | grep -oE 'inet [0-9.]+' | awk '{print $2}'; ",
        "getprop dhcp.wlan0.ipaddress 2>/dev/null; ",
        "ifconfig wlan0 2>/dev/null"
    );
    let (_, out) = run_adb_shell(&adb, serial, script, Duration::from_secs(10)).ok()?;
    parse_wlan_ip_from_output(&out)
}

pub fn is_adb_connect_output_success(out: &str) -> bool {
    let low = out.to_ascii_lowercase();
    (low.contains("connected to ") || low.contains("already connected to "))
        && !low.contains("cannot connect")
        && !low.contains("failed to connect")
        && !low.contains("failed to authenticate")
        && !low.contains("connection refused")
        && !low.contains("unable to connect")
}

pub fn is_adb_pair_output_success(out: &str) -> bool {
    let low = out.to_ascii_lowercase();
    low.contains("successfully paired to ") && !low.contains("failed:")
}

/// Returns true when `adb connect` failed because this PC is not paired with
/// the phone's Wireless Debugging TLS key (or the pairing was revoked).
pub fn adb_connect_needs_pairing(output: &str) -> bool {
    let low = output.to_ascii_lowercase();
    low.contains("failed to authenticate")
        || low.contains("authentication failed")
        || low.contains("certificate_unknown")
        || low.contains("certificate unknown")
        || low.contains("unauthorized")
}

/// Returns true when a TCP connection to `host:port` succeeds within a short timeout.
///
/// Android 11+/HyperOS Wireless Debugging endpoints use TLS. When the phone does
/// not recognise this PC's ADB key it rejects the TLS handshake with
/// `CERTIFICATE_UNKNOWN`, but the `adb connect` CLI only prints the generic
/// `failed to connect to <ip>:<port>`. An open TCP port therefore tells us the
/// endpoint exists and the failure is almost certainly a missing/revoked pairing.
pub fn endpoint_tcp_open(host: &str, port: u16) -> bool {
    let addr = format!("{host}:{port}");
    let Ok(addrs) = addr.to_socket_addrs() else {
        return false;
    };
    for sock in addrs.take(4) {
        if TcpStream::connect_timeout(&sock, Duration::from_millis(1200)).is_ok() {
            return true;
        }
    }
    false
}

/// Builds an actionable error message when `adb connect` fails.
///
/// Pure helper (unit-tested): distinguishes an unpaired TLS endpoint (port open
/// or advertised over mDNS) from a plain unreachable/mistyped port, and surfaces
/// the phone's pairing endpoint when `_adb-tls-pairing._tcp` is currently advertised.
pub fn connect_error_message(
    ip: &str,
    port: u16,
    first_err: &str,
    mdns: &[MdnsService],
    tcp_open: bool,
) -> String {
    let endpoint = format!("{ip}:{port}");
    let err_text = if first_err.trim().is_empty() {
        "hết thời gian chờ"
    } else {
        first_err.trim()
    };
    let mdns_connect = mdns.iter().find(|s| s.ip == ip && s.is_connect());
    let tls_rejected =
        adb_connect_needs_pairing(first_err) || (tcp_open && mdns_connect.is_some());

    if tls_rejected {
        let pair_svc = mdns.iter().find(|s| s.ip == ip && s.is_pairing());
        let pair_hint = match pair_svc {
            Some(s) => format!(
                " Điện thoại đang mở cổng ghép đôi {} — chuyển sang tab [Ghép đôi mã 6 số], nhập cổng ghép đôi {} và mã 6 số hiển thị trên điện thoại.",
                s.endpoint(),
                s.port
            ),
            None => " Trên điện thoại hãy mở [Gỡ lỗi không dây] → [Ghép nối thiết bị bằng mã ghép nối] để lấy mã 6 số + cổng ghép đôi (rồi nhập ở tab [Ghép đôi mã 6 số]), hoặc [Ghép nối thiết bị bằng mã QR] rồi quét mã QR ở tab [Quét mã QR].".to_string(),
        };
        let mdns_note = match mdns_connect {
            Some(s) if s.port != port => format!(
                " (mDNS đang báo cổng kết nối hiện tại là {})",
                s.endpoint()
            ),
            _ => String::new(),
        };
        return format!(
            "Cổng {endpoint}{mdns_note} đang mở nhưng điện thoại từ chối chứng chỉ ADB ({err_text}) — PC chưa được ghép đôi (pair) với điện thoại này hoặc pairing đã bị xoá. Lưu ý: cổng kết nối khác với cổng ghép đôi và thay đổi mỗi lần bật lại Gỡ lỗi không dây.{pair_hint}"
        );
    }

    format!(
        "Không kết nối được tới {endpoint}: {err_text}. Hãy kiểm tra: (1) Điện thoại & PC cùng mạng Wi-Fi, (2) Đã bật [Gỡ lỗi không dây] trên điện thoại, (3) Đúng cổng kết nối (Connect Port) hiện tại (lưu ý: cổng thay đổi sau mỗi lần bật lại Wi-Fi Debug)."
    )
}

fn unix_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn wifi_history_path() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("android-dashboard")
        .join("wifi-adb.json")
}

pub fn load_saved_wifi_devices() -> Vec<SavedWifiDevice> {
    let p = wifi_history_path();
    fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<SavedWifiDevice>>(&s).ok())
        .unwrap_or_default()
}

pub fn save_wifi_device_entry(ip: &str, connect_port: u16, pair_port: Option<u16>, model: &str) {
    let mut list = load_saved_wifi_devices();
    let now = unix_epoch_secs();
    if let Some(existing) = list.iter_mut().find(|d| d.ip == ip) {
        if connect_port > 0 {
            existing.connect_port = connect_port;
        }
        if pair_port.is_some() {
            existing.pair_port = pair_port;
        }
        if !model.trim().is_empty() {
            existing.model = model.trim().to_string();
        }
        existing.last_connected_epoch = now;
    } else {
        list.insert(
            0,
            SavedWifiDevice {
                ip: ip.to_string(),
                connect_port,
                pair_port,
                model: model.trim().to_string(),
                last_connected_epoch: now,
            },
        );
    }
    list.sort_by(|a, b| b.last_connected_epoch.cmp(&a.last_connected_epoch));
    list.truncate(15);
    let p = wifi_history_path();
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(&list) {
        let _ = fs::write(p, bytes);
    }
}

pub fn remove_saved_wifi_device(ip: &str) -> Vec<SavedWifiDevice> {
    let mut list = load_saved_wifi_devices();
    list.retain(|d| d.ip != ip);
    let p = wifi_history_path();
    if let Ok(bytes) = serde_json::to_vec_pretty(&list) {
        let _ = fs::write(p, bytes);
    }
    list
}

fn probe_adb_ready(adb: &str, serial: &str) -> bool {
    for attempt in 0..3 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(300));
        }
        let ready = run_adb_shell(adb, serial, "echo dashboard-wifi-ok", Duration::from_secs(3))
            .ok()
            .is_some_and(|(ok, out)| ok && out.trim() == "dashboard-wifi-ok");
        if ready {
            return true;
        }
    }
    false
}

fn probe_connected_model(adb: &str, endpoint: &str) -> String {
    run_adb_shell(
        adb,
        endpoint,
        "getprop ro.product.model 2>/dev/null",
        Duration::from_secs(5),
    )
    .ok()
    .map(|(_, o)| o.trim().to_string())
    .unwrap_or_default()
}

fn list_online_wireless_serials(adb: &str) -> Vec<WirelessDevice> {
    let args = vec!["devices".to_string(), "-l".to_string()];
    run_command_capture(adb, &args, Duration::from_secs(6))
        .ok()
        .map(|(_, out)| parse_wireless_devices_output(&out))
        .unwrap_or_default()
}

/// Runs `adb connect <endpoint>` and verifies the transport is actually ready.
/// If ADB reports `already connected` on a stale `offline` transport, disconnects
/// and retries once cleanly.
fn connect_and_verify_endpoint(adb: &str, endpoint: &str) -> Result<String, String> {
    let args = vec!["connect".to_string(), endpoint.to_string()];
    let (_, out) = run_command_capture(adb, &args, Duration::from_secs(12))?;
    if !is_adb_connect_output_success(&out) {
        return Err(out);
    }
    if probe_adb_ready(adb, endpoint) {
        return Ok(out);
    }
    // Stale offline transport — reset and retry once
    let _ = run_command_capture(
        adb,
        &["disconnect".to_string(), endpoint.to_string()],
        Duration::from_secs(5),
    );
    std::thread::sleep(Duration::from_millis(350));
    let (_, retry_out) = run_command_capture(adb, &args, Duration::from_secs(12))?;
    if is_adb_connect_output_success(&retry_out) && probe_adb_ready(adb, endpoint) {
        Ok(retry_out)
    } else {
        Err(format!(
            "Kết nối tới {endpoint} nhưng thiết bị chưa phản hồi ADB shell ({retry_out})."
        ))
    }
}

/// After `adb pair` succeeds, Android 11+ / HyperOS devices may:
/// 1. Auto-connect immediately via ADB's built-in mDNS TLS transport (`adb-..._adb-tls-connect._tcp`).
/// 2. Advertise a new connect port under `_adb-tls-connect._tcp.` on mDNS.
/// 3. Accept `adb connect <ip>:<explicit_port>` if the user entered the main connect port.
///
/// This function tries all of those reliably instead of blindly failing on a default port 5555.
fn auto_connect_after_pair(
    adb: &str,
    ip: &str,
    pair_port: u16,
    explicit_connect_port: Option<u16>,
    before_online: &HashSet<String>,
    pair_out: &str,
) -> WifiActionReport {
    let valid_explicit = explicit_connect_port.filter(|&p| p > 0 && p != pair_port);
    let non_default_explicit = valid_explicit.filter(|&p| p != 5555);

    // 1. If user explicitly supplied a non-5555 connect port (typical Android 11+ random port), try it first.
    if let Some(cport) = non_default_explicit {
        let ep = format!("{ip}:{cport}");
        if let Ok(conn_out) = connect_and_verify_endpoint(adb, &ep) {
            let model = probe_connected_model(adb, &ep);
            save_wifi_device_entry(ip, cport, Some(pair_port), &model);
            let label = if model.is_empty() {
                ep.clone()
            } else {
                format!("{model} ({ep})")
            };
            return WifiActionReport {
                ok: true,
                endpoint: Some(ep),
                paired: true,
                connected: true,
                message: format!("Đã ghép đôi và tự động kết nối Wi-Fi Debug tới {label}!"),
                raw_output: format!("{pair_out}\n{conn_out}"),
            };
        }
    }

    // 2. Poll mDNS `_adb-tls-connect._tcp` and `adb devices -l` (ADB server often auto-connects TLS!)
    for attempt in 0..10 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(500));
        }

        // 2a. Check mDNS connect service for this IP
        if let Ok(services) = discover_mdns_services(Some(adb)) {
            if let Some(svc) = services
                .into_iter()
                .find(|s| s.ip == ip && s.is_connect() && s.port != pair_port)
            {
                let ep = svc.endpoint();
                if let Ok(conn_out) = connect_and_verify_endpoint(adb, &ep) {
                    let model = probe_connected_model(adb, &ep);
                    save_wifi_device_entry(ip, svc.port, Some(pair_port), &model);
                    let label = if model.is_empty() {
                        ep.clone()
                    } else {
                        format!("{model} ({ep})")
                    };
                    return WifiActionReport {
                        ok: true,
                        endpoint: Some(ep),
                        paired: true,
                        connected: true,
                        message: format!(
                            "Đã ghép đôi và tự động tìm thấy cổng kết nối Wi-Fi Debug: {label}!"
                        ),
                        raw_output: format!("{pair_out}\n{conn_out}"),
                    };
                }
            }
        }

        // 2b. Check `adb devices -l` for newly-appeared online wireless / TLS-mDNS device
        let now_online = list_online_wireless_serials(adb);
        let ip_prefix = format!("{ip}:");
        let candidate = now_online
            .iter()
            .find(|d| d.serial.starts_with(&ip_prefix))
            .or_else(|| {
                now_online
                    .iter()
                    .find(|d| d.is_tls_mdns() && !before_online.contains(&d.serial))
            })
            .or_else(|| {
                now_online.iter().find(|d| {
                    d.is_tls_mdns()
                        && detect_device_wlan_ip(Some(adb), &d.serial).as_deref() == Some(ip)
                })
            });

        if let Some(dev) = candidate {
            if probe_adb_ready(adb, &dev.serial) {
                let model = if dev.model.is_empty() {
                    probe_connected_model(adb, &dev.serial)
                } else {
                    dev.model.clone()
                };
                let saved_port = dev
                    .serial
                    .rsplit_once(':')
                    .and_then(|(_, p)| p.parse::<u16>().ok())
                    .unwrap_or(0);
                save_wifi_device_entry(ip, saved_port, Some(pair_port), &model);
                let label = if model.is_empty() {
                    dev.serial.clone()
                } else {
                    format!("{model} ({})", dev.serial)
                };
                return WifiActionReport {
                    ok: true,
                    endpoint: Some(dev.serial.clone()),
                    paired: true,
                    connected: true,
                    message: format!(
                        "Đã ghép đôi và tự động kết nối Wi-Fi Debug tới {label}!"
                    ),
                    raw_output: pair_out.to_string(),
                };
            }
        }
    }

    // 3. Fallback: try saved history connect_port for this IP, or 5555 if explicitly provided
    let mut fallback_ports = Vec::new();
    if let Some(saved) = load_saved_wifi_devices().into_iter().find(|d| d.ip == ip) {
        if saved.connect_port > 0 && saved.connect_port != pair_port {
            fallback_ports.push(saved.connect_port);
        }
    }
    if let Some(p) = valid_explicit {
        if !fallback_ports.contains(&p) {
            fallback_ports.push(p);
        }
    }

    for cport in fallback_ports {
        let ep = format!("{ip}:{cport}");
        if let Ok(conn_out) = connect_and_verify_endpoint(adb, &ep) {
            let model = probe_connected_model(adb, &ep);
            save_wifi_device_entry(ip, cport, Some(pair_port), &model);
            return WifiActionReport {
                ok: true,
                endpoint: Some(ep.clone()),
                paired: true,
                connected: true,
                message: format!("Đã ghép đôi và kết nối Wi-Fi Debug tới {ep}!"),
                raw_output: format!("{pair_out}\n{conn_out}"),
            };
        }
    }

    save_wifi_device_entry(ip, 0, Some(pair_port), "");
    WifiActionReport {
        ok: true,
        endpoint: None,
        paired: true,
        connected: false,
        message: format!(
            "Đã ghép đôi thành công với {ip} (cổng ghép đôi {pair_port})! Không tự dò được cổng kết nối mDNS — hãy nhập [Cổng kết nối] hiển thị ở màn hình chính 'Gỡ lỗi không dây' trên điện thoại rồi bấm [Kết nối Wi-Fi]."
        ),
        raw_output: pair_out.to_string(),
    }
}

/// Connects to an already-paired wireless ADB endpoint (`adb connect <ip>:<port>`),
/// or verifies an already-advertised TLS mDNS serial.
pub fn connect_wireless_device(
    adb_bin: Option<&str>,
    host_or_endpoint: &str,
    port_input: &str,
) -> Result<WifiActionReport, String> {
    let adb = resolve_adb_verified(adb_bin);
    let trimmed = host_or_endpoint.trim();

    // Direct TLS mDNS serial (e.g. `adb-15e033a2-6wuoD4._adb-tls-connect._tcp`)
    if trimmed.contains("._adb-tls-") || trimmed.contains("._adb._tcp") {
        if probe_adb_ready(&adb, trimmed) {
            let model = probe_connected_model(&adb, trimmed);
            let label = if model.is_empty() {
                trimmed.to_string()
            } else {
                format!("{model} ({trimmed})")
            };
            return Ok(WifiActionReport {
                ok: true,
                endpoint: Some(trimmed.to_string()),
                paired: false,
                connected: true,
                message: format!("Đã kết nối Wi-Fi Debug (mDNS TLS) tới {label}!"),
                raw_output: String::new(),
            });
        }
    }

    let (ip, port) = parse_host_port(host_or_endpoint, port_input, Some(5555))?;
    let endpoint = format!("{ip}:{port}");

    match connect_and_verify_endpoint(&adb, &endpoint) {
        Ok(out) => {
            let model = probe_connected_model(&adb, &endpoint);
            save_wifi_device_entry(&ip, port, None, &model);
            let label = if model.is_empty() {
                endpoint.clone()
            } else {
                format!("{model} ({endpoint})")
            };
            Ok(WifiActionReport {
                ok: true,
                endpoint: Some(endpoint),
                paired: false,
                connected: true,
                message: format!("Đã kết nối Wi-Fi Debug thành công tới {label}!"),
                raw_output: out,
            })
        }
        Err(first_err) => {
            let mdns_services = discover_mdns_services(Some(&adb)).unwrap_or_default();

            // If the port changed, try the mDNS-advertised connect service for the same IP
            if let Some(svc) = mdns_services
                .iter()
                .find(|s| s.ip == ip && s.is_connect() && s.port != port)
            {
                let alt_ep = svc.endpoint();
                if let Ok(out) = connect_and_verify_endpoint(&adb, &alt_ep) {
                    let model = probe_connected_model(&adb, &alt_ep);
                    save_wifi_device_entry(&ip, svc.port, None, &model);
                    let label = if model.is_empty() {
                        alt_ep.clone()
                    } else {
                        format!("{model} ({alt_ep})")
                    };
                    return Ok(WifiActionReport {
                        ok: true,
                        endpoint: Some(alt_ep),
                        paired: false,
                        connected: true,
                        message: format!(
                            "Cổng {port} không phản hồi — đã tự động kết nối qua cổng mDNS mới {label}!"
                        ),
                        raw_output: out,
                    });
                }
            }

            let tcp_open = endpoint_tcp_open(&ip, port);
            Err(connect_error_message(
                &ip,
                port,
                &first_err,
                &mdns_services,
                tcp_open,
            ))
        }
    }
}

/// Pairs with an Android 11+ / HyperOS device via 6-digit pairing code
/// (`adb pair <ip>:<pair_port> <code>`), then automatically connects via
/// explicit port, mDNS discovery, or ADB's auto-connected TLS transport.
pub fn pair_and_connect_wireless_device(
    adb_bin: Option<&str>,
    host_or_pair_endpoint: &str,
    pair_port_input: &str,
    pairing_code_input: &str,
    connect_port_input: &str,
) -> Result<WifiActionReport, String> {
    let (ip, pair_port) = parse_host_port(host_or_pair_endpoint, pair_port_input, None)?;
    let code = validate_pairing_code(pairing_code_input)?;
    let pair_endpoint = format!("{ip}:{pair_port}");
    let adb = resolve_adb_verified(adb_bin);

    let before_online: HashSet<String> = list_online_wireless_serials(&adb)
        .into_iter()
        .map(|d| d.serial)
        .collect();

    let pair_args = vec!["pair".to_string(), pair_endpoint.clone(), code];
    let (_, pair_out) = run_command_capture(&adb, &pair_args, Duration::from_secs(20))?;

    if !is_adb_pair_output_success(&pair_out) {
        return Err(format!(
            "Ghép đôi (adb pair {pair_endpoint}) thất bại: {}. Hãy bấm lại [Ghép nối thiết bị bằng mã ghép nối] trên điện thoại để lấy mã 6 số và cổng ghép nối mới.",
            if pair_out.is_empty() {
                "không có phản hồi"
            } else {
                &pair_out
            }
        ));
    }

    let explicit_connect_port = connect_port_input
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|&p| p > 0 && p != pair_port);

    Ok(auto_connect_after_pair(
        &adb,
        &ip,
        pair_port,
        explicit_connect_port,
        &before_online,
        &pair_out,
    ))
}

/// Waits for a phone to scan the generated QR code (`WIFI:T:ADB;S:<svc>;P:<pwd>;;`),
/// detects its `_adb-tls-pairing._tcp` mDNS broadcast, pairs automatically, and
/// auto-connects to the device.
pub fn wait_and_pair_qr(
    adb_bin: Option<&str>,
    session: &QrPairingSession,
    cancel: &AtomicBool,
    timeout: Duration,
    mut on_status: impl FnMut(String),
) -> Result<WifiActionReport, String> {
    let adb = resolve_adb_verified(adb_bin);
    let _ = run_command_capture(&adb, &["start-server".to_string()], Duration::from_secs(8));

    let (mdns_ok, mdns_info) = check_mdns_status(Some(&adb));
    if !mdns_ok {
        return Err(format!(
            "ADB mDNS chưa sẵn sàng để quét QR ({mdns_info}). Hãy cập nhật platform-tools mới nhất hoặc dùng tab [Mã 6 số]."
        ));
    }

    let before_online: HashSet<String> = list_online_wireless_serials(&adb)
        .into_iter()
        .map(|d| d.serial)
        .collect();

    let started = Instant::now();
    on_status("Đang chờ điện thoại quét mã QR (Gỡ lỗi không dây → Ghép nối thiết bị bằng mã QR)...".into());

    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Đã dừng chờ quét mã QR.".into());
        }
        if started.elapsed() >= timeout {
            return Err(
                "Hết thời gian chờ quét mã QR. Hãy bấm [Tạo mã QR mới] và quét lại trên điện thoại."
                    .into(),
            );
        }

        if let Ok(services) = discover_mdns_services(Some(&adb)) {
            if let Some(svc) = services.into_iter().find(|s| {
                s.is_pairing()
                    && (s.instance == session.service_name
                        || s.instance.starts_with(&session.service_name))
            }) {
                let pair_ep = svc.endpoint();
                on_status(format!(
                    "Đã nhận tín hiệu QR từ {pair_ep} — đang ghép đôi tự động..."
                ));
                let pair_args = vec![
                    "pair".to_string(),
                    pair_ep.clone(),
                    session.password.clone(),
                ];
                let (_, pair_out) =
                    run_command_capture(&adb, &pair_args, Duration::from_secs(20))?;
                if !is_adb_pair_output_success(&pair_out) {
                    return Err(format!(
                        "Ghép đôi QR với {pair_ep} thất bại: {}. Hãy tạo mã QR mới và thử lại.",
                        if pair_out.is_empty() {
                            "không có phản hồi"
                        } else {
                            &pair_out
                        }
                    ));
                }
                on_status(format!(
                    "Ghép đôi QR thành công với {} — đang tự động kết nối Wi-Fi Debug...",
                    svc.ip
                ));
                return Ok(auto_connect_after_pair(
                    &adb,
                    &svc.ip,
                    svc.port,
                    None,
                    &before_online,
                    &pair_out,
                ));
            }
        }

        for _ in 0..7 {
            if cancel.load(Ordering::Relaxed) {
                return Err("Đã dừng chờ quét mã QR.".into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// Switches a currently connected USB device to TCP/IP mode (`adb tcpip <port>`),
/// detects its Wi-Fi IP address, and connects over Wi-Fi in one click.
pub fn enable_usb_to_wifi_adb(
    adb_bin: Option<&str>,
    usb_serial: &str,
    port_input: &str,
    ip_override: &str,
) -> Result<WifiActionReport, String> {
    let adb = resolve_adb_verified(adb_bin);
    let port: u16 = if port_input.trim().is_empty() {
        5555
    } else {
        port_input
            .trim()
            .parse::<u16>()
            .map_err(|_| format!("Cổng TCP/IP không hợp lệ: '{}'.", port_input.trim()))?
    };

    let detected_ip = if !ip_override.trim().is_empty() {
        let (h, _) = parse_host_port(ip_override, "", Some(port))?;
        Some(h)
    } else {
        detect_device_wlan_ip(Some(&adb), usb_serial)
    };

    let ip = detected_ip.ok_or_else(|| {
        "Không tự đọc được IP Wi-Fi của điện thoại (hãy chắc chắn điện thoại đang bật Wi-Fi cùng mạng với PC, hoặc nhập IP vào ô Địa chỉ IP).".to_string()
    })?;

    let tcp_args = vec![
        "-s".to_string(),
        usb_serial.to_string(),
        "tcpip".to_string(),
        port.to_string(),
    ];
    let (tcp_ok, tcp_out) = run_command_capture(&adb, &tcp_args, Duration::from_secs(15))?;
    if !tcp_ok && !tcp_out.to_ascii_lowercase().contains("restarting in tcp mode") {
        return Err(format!("Lệnh `adb tcpip {port}` thất bại: {tcp_out}"));
    }

    // Give adbd on the phone time to restart in TCP mode
    std::thread::sleep(Duration::from_millis(1600));

    let endpoint = format!("{ip}:{port}");
    match connect_and_verify_endpoint(&adb, &endpoint) {
        Ok(conn_out) => {
            let model = probe_connected_model(&adb, &endpoint);
            save_wifi_device_entry(&ip, port, None, &model);
            Ok(WifiActionReport {
                ok: true,
                endpoint: Some(endpoint.clone()),
                paired: false,
                connected: true,
                message: format!(
                    "Đã mở cổng TCP {port} và kết nối Wi-Fi tới {endpoint} — bạn có thể RÚT CÁP USB ngay bây giờ!"
                ),
                raw_output: format!("{tcp_out}\n{conn_out}"),
            })
        }
        Err(conn_err) => Err(format!(
            "Đã bật `adb tcpip {port}` trên máy nhưng chưa kết nối được tới {endpoint}: {conn_err}. Hãy kiểm tra PC và điện thoại có cùng mạng Wi-Fi không rồi bấm [Kết nối Wi-Fi]."
        )),
    }
}

/// Disconnects a specific wireless endpoint or all wireless ADB connections.
pub fn disconnect_wireless_device(
    adb_bin: Option<&str>,
    endpoint: Option<&str>,
) -> Result<String, String> {
    let adb = resolve_adb_verified(adb_bin);
    let mut args = vec!["disconnect".to_string()];
    if let Some(ep) = endpoint.map(str::trim).filter(|s| !s.is_empty()) {
        args.push(ep.to_string());
    }
    let (_, out) = run_command_capture(&adb, &args, Duration::from_secs(10))?;
    let target = endpoint.unwrap_or("tất cả thiết bị Wi-Fi");
    Ok(format!(
        "Đã ngắt kết nối ADB Wi-Fi ({target}): {}",
        if out.is_empty() { "OK" } else { &out }
    ))
}

/// Opens Developer Options on a connected device so the user can toggle Wireless Debugging.
pub fn open_wireless_debugging_on_phone(
    adb_bin: Option<&str>,
    serial: &str,
) -> Result<String, String> {
    let adb = resolve_adb_verified(adb_bin);
    let cmd = "am start -a android.settings.APPLICATION_DEVELOPMENT_SETTINGS >/dev/null 2>&1 || am start -a com.android.settings.APPLICATION_DEVELOPMENT_SETTINGS >/dev/null 2>&1";
    let (ok, out) = run_adb_shell(&adb, serial, cmd, Duration::from_secs(10))?;
    if ok {
        Ok("Đã mở màn hình Tùy chọn nhà phát triển trên điện thoại — hãy cuộn tới mục [Gỡ lỗi không dây] (Wireless debugging).".into())
    } else {
        Err(format!("Không mở được Tùy chọn nhà phát triển: {out}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_host_and_port_variants() {
        assert_eq!(
            parse_host_port("192.168.1.50:39123", "", None).unwrap(),
            ("192.168.1.50".to_string(), 39123)
        );
        assert_eq!(
            parse_host_port("192.168.1.50", "41234", None).unwrap(),
            ("192.168.1.50".to_string(), 41234)
        );
        assert_eq!(
            parse_host_port("192.168.1.50", "", Some(5555)).unwrap(),
            ("192.168.1.50".to_string(), 5555)
        );
        assert!(parse_host_port("192.168.1.50;rm", "5555", None).is_err());
        assert!(parse_host_port("", "5555", None).is_err());
    }

    #[test]
    fn validates_pairing_codes_and_wireless_serials() {
        assert_eq!(validate_pairing_code(" 123 456 ").unwrap(), "123456");
        assert!(validate_pairing_code("12").is_err());
        assert!(validate_pairing_code("12345;").is_err());

        assert!(is_wireless_serial("192.168.1.50:39123"));
        assert!(is_wireless_serial("adb-15e033a2-xyz._adb-tls-connect._tcp"));
        assert!(!is_wireless_serial("15e033a2"));
        assert!(!is_wireless_serial("emulator-5554"));
    }

    #[test]
    fn parses_mdns_and_wlan_ip_outputs() {
        let mdns_raw = "\
List of discovered mdns services
adb-15e033a2-abcd\t_adb-tls-connect._tcp.\t192.168.1.88:39111
adb-15e033a2-abcd\t_adb-tls-pairing._tcp.\t192.168.1.88:44222
";
        let services = parse_mdns_services_output(mdns_raw);
        assert_eq!(services.len(), 2);
        assert!(services[0].is_connect());
        assert_eq!(services[0].endpoint(), "192.168.1.88:39111");
        assert!(services[1].is_pairing());
        assert_eq!(services[1].port, 44222);

        let ip_raw = "1.1.1.1 via 192.168.1.1 dev wlan0 src 192.168.1.88 uid 0\n";
        assert_eq!(
            parse_wlan_ip_from_output(ip_raw),
            Some("192.168.1.88".to_string())
        );
    }

    #[test]
    fn parses_wireless_devices_from_adb_output() {
        let raw = "\
List of devices attached
10.0.1.135:36337       device product:xuanyuan model:25019PNF3C device:xuanyuan transport_id:88
ABCD1234               device product:usb model:USBPhone
192.168.1.9:5555       offline
";
        let devices = parse_wireless_devices_output(raw);
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].serial, "10.0.1.135:36337");
        assert_eq!(devices[0].model, "25019PNF3C");
        assert_eq!(devices[0].state, "device");

        let all = parse_all_wireless_devices_output(raw);
        assert_eq!(all.len(), 2);
        assert_eq!(all[1].serial, "192.168.1.9:5555");
        assert_eq!(all[1].state, "offline");
    }

    #[test]
    fn generates_valid_android_qr_pairing_payload() {
        let s1 = QrPairingSession::generate();
        let s2 = QrPairingSession::generate();
        assert_ne!(s1.service_name, s2.service_name);
        assert!(s1.service_name.starts_with("studio-"));
        assert_eq!(s1.password.len(), 12);
        let payload = s1.qr_payload();
        assert!(payload.starts_with("WIFI:T:ADB;S:studio-"));
        assert!(payload.ends_with(";;"));
        assert!(payload.contains(&format!(";P:{};;", s1.password)));
    }

    #[test]
    fn classifies_adb_connect_and_pair_outputs() {
        assert!(is_adb_connect_output_success("connected to 192.168.1.88:39111\n"));
        assert!(is_adb_connect_output_success("already connected to 192.168.1.88:5555"));
        assert!(!is_adb_connect_output_success(
            "cannot connect to 192.168.1.88:39111: No connection could be made (10061)"
        ));
        assert!(is_adb_pair_output_success(
            "Successfully paired to 192.168.1.88:44222 [guid=adb-15e033a2]"
        ));
        assert!(!is_adb_pair_output_success("Failed: Wrong password or connection was dropped."));
    }

    #[test]
    fn classifies_unpaired_tls_connect_failure() {
        assert!(adb_connect_needs_pairing(
            "failed to authenticate to 10.0.1.191:40455"
        ));
        assert!(adb_connect_needs_pairing(
            "Post-handshake SSL_peek failed [SSLV3_ALERT_CERTIFICATE_UNKNOWN]"
        ));
        assert!(!adb_connect_needs_pairing(
            "failed to connect to 10.0.1.191:40455"
        ));

        let mdns = parse_mdns_services_output(
            "adb-23cdadf9-SmAoKn\t_adb-tls-connect._tcp\t10.0.1.191:40455\n",
        );
        // Open TCP port + mDNS connect advertisement => phone rejected our ADB key.
        let msg = connect_error_message(
            "10.0.1.191",
            40455,
            "failed to connect to 10.0.1.191:40455",
            &mdns,
            true,
        );
        assert!(msg.contains("chưa được ghép đôi"), "msg: {msg}");
        assert!(msg.contains("Ghép đôi mã 6 số"), "msg: {msg}");

        // Pairing service advertised => point the user at the live pairing port.
        let mdns_with_pair = parse_mdns_services_output(
            "adb-23cdadf9-SmAoKn\t_adb-tls-connect._tcp\t10.0.1.191:40455\n\
             adb-23cdadf9-SmAoKn\t_adb-tls-pairing._tcp\t10.0.1.191:41234\n",
        );
        let msg = connect_error_message(
            "10.0.1.191",
            40455,
            "failed to connect to 10.0.1.191:40455",
            &mdns_with_pair,
            true,
        );
        assert!(msg.contains("10.0.1.191:41234"), "msg: {msg}");

        // Wrong/stale port with mDNS advertising a new one => mention the new port.
        let msg = connect_error_message(
            "10.0.1.191",
            41311,
            "failed to connect to 10.0.1.191:41311",
            &mdns,
            true,
        );
        assert!(msg.contains("10.0.1.191:40455"), "msg: {msg}");

        // Closed TCP port => generic network/port guidance, not pairing.
        let msg = connect_error_message(
            "10.0.1.191",
            41311,
            "failed to connect to 10.0.1.191:41311",
            &mdns,
            false,
        );
        assert!(!msg.contains("chưa được ghép đôi"), "msg: {msg}");
        assert!(msg.contains("cùng mạng Wi-Fi"), "msg: {msg}");
    }
}
