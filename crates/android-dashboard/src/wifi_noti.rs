//! Embedded LAN HTTP receiver for Android Wi-Fi notifications (zero ADB required).
//!
//! Works even when Developer Options / USB Debugging are completely OFF (VNeID-safe).
//! Accepts JSON (`POST /notify`), form-urlencoded, or plain text payloads from
//! companion Android apps, MacroDroid, Tasker, Automate, or curl.

use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use chrono::Local;
use crossbeam_channel::{Receiver, Sender, unbounded};
use serde::{Deserialize, Serialize};

pub const DEFAULT_PORT: u16 = 8765;
const MAX_BODY_BYTES: usize = 64 * 1024;
const MAX_STORED_ITEMS: usize = 500;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WifiNotiConfig {
    pub enabled: bool,
    pub port: u16,
    pub require_token: bool,
    pub token: String,
    pub windows_toast: bool,
}

impl Default for WifiNotiConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            port: DEFAULT_PORT,
            require_token: false,
            token: default_token(),
            windows_toast: true,
        }
    }
}

fn default_token() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(123456);
    format!("{:06}", secs % 1_000_000)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WifiNotification {
    pub id: u64,
    pub received_at: String,
    pub device: String,
    pub app: String,
    pub package: String,
    pub title: String,
    pub text: String,
    #[serde(default)]
    pub remote_ip: String,
    #[serde(default)]
    pub read: bool,
}

#[derive(Debug)]
pub enum WifiNotiEvent {
    Received(WifiNotification),
    ServerStatus(bool, String),
}

pub struct WifiNotiServer {
    stop_flag: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    pub bound_port: u16,
}

impl WifiNotiServer {
    pub fn start(
        port: u16,
        require_token: bool,
        token: String,
        tx: Sender<WifiNotiEvent>,
    ) -> Result<Self, String> {
        let addr = SocketAddr::from(([0, 0, 0, 0], port));
        let listener = TcpListener::bind(addr)
            .map_err(|e| format!("Không mở được cổng {port}: {e}"))?;
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("Lỗi cấu hình socket: {e}"))?;

        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop_flag);
        let tx_clone = tx.clone();

        let handle = thread::spawn(move || {
            let _ = tx_clone.send(WifiNotiEvent::ServerStatus(
                true,
                format!("Đang lắng nghe trên cổng {port} (Wi-Fi LAN)"),
            ));
            let mut next_id = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(1);

            while !stop_clone.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, peer)) => {
                        next_id = next_id.wrapping_add(1);
                        handle_client(
                            stream,
                            peer,
                            next_id,
                            require_token,
                            &token,
                            &tx_clone,
                        );
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(60));
                    }
                    Err(_) => {
                        thread::sleep(Duration::from_millis(120));
                    }
                }
            }
            let _ = tx_clone.send(WifiNotiEvent::ServerStatus(
                false,
                "Đã dừng máy chủ nhận thông báo Wi-Fi.".into(),
            ));
        });

        Ok(Self {
            stop_flag,
            handle: Some(handle),
            bound_port: port,
        })
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for WifiNotiServer {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn create_channel() -> (Sender<WifiNotiEvent>, Receiver<WifiNotiEvent>) {
    unbounded()
}

/// Detects the PC's primary LAN IPv4 address using a non-transmitting UDP route probe.
pub fn detect_lan_ip() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(local) = sock.local_addr() {
                let ip = local.ip().to_string();
                if !ip.starts_with("127.") {
                    return ip;
                }
            }
        }
    }
    "127.0.0.1".to_string()
}

/// Sends a lightweight local test notification via loopback HTTP to verify end-to-end delivery.
pub fn send_test_notification(port: u16, token: Option<&str>) -> Result<(), String> {
    let mut stream = TcpStream::connect_timeout(
        &SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_secs(2),
    )
    .map_err(|e| format!("Không kết nối được localhost:{port}: {e}"))?;
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));

    let body = serde_json::json!({
        "device": "Test Local",
        "app": "Zalo (Test)",
        "package": "com.zing.zalo",
        "title": "Kiểm tra nhận thông báo Wi-Fi",
        "text": "Kết nối LAN hoạt động tốt — mã OTP mẫu: 482910"
    })
    .to_string();

    let auth_hdr = token
        .filter(|t| !t.trim().is_empty())
        .map(|t| format!("X-Auth-Token: {}\r\n", t.trim()))
        .unwrap_or_default();

    let req = format!(
        "POST /notify HTTP/1.1\r\n\
         Host: 127.0.0.1:{port}\r\n\
         Content-Type: application/json; charset=utf-8\r\n\
         {auth_hdr}\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n\
         {body}",
        body.len()
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("Lỗi gửi request test: {e}"))?;
    let mut resp = String::new();
    let _ = stream.read_to_string(&mut resp);
    if resp.contains("200 OK") {
        Ok(())
    } else {
        Err(format!(
            "Server phản hồi không mong đợi: {}",
            resp.lines().next().unwrap_or("(trống)")
        ))
    }
}

/// Extracts a 4-8 digit OTP code if present in notification text/title.
pub fn extract_otp_code(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let looks_like_otp = lower.contains("otp")
        || lower.contains("mã xác")
        || lower.contains("ma xac")
        || lower.contains("xác thực")
        || lower.contains("xac thuc")
        || lower.contains("code")
        || lower.contains("pin");
    if !looks_like_otp {
        return None;
    }
    for tok in text.split(|c: char| !c.is_ascii_digit()) {
        if (4..=8).contains(&tok.len()) {
            return Some(tok.to_string());
        }
    }
    None
}

// ---------------------------------------------------------------------------
// HTTP Request Handler & Payload Parser
// ---------------------------------------------------------------------------

fn handle_client(
    mut stream: TcpStream,
    peer: SocketAddr,
    id: u64,
    require_token: bool,
    expected_token: &str,
    tx: &Sender<WifiNotiEvent>,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));

    let mut reader = BufReader::new(&stream);
    let mut req_line = String::new();
    if reader.read_line(&mut req_line).unwrap_or(0) == 0 {
        return;
    }
    let parts: Vec<&str> = req_line.trim().split_whitespace().collect();
    if parts.len() < 2 {
        write_http(&mut stream, 400, "Bad Request", r#"{"ok":false,"error":"bad request"}"#);
        return;
    }
    let method = parts[0];
    let raw_target = parts[1];
    let (path, query) = raw_target
        .split_once('?')
        .map(|(p, q)| (p, Some(q)))
        .unwrap_or((raw_target, None));

    let mut content_length: usize = 0;
    let mut content_type = String::new();
    let mut header_token = String::new();

    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).unwrap_or(0);
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            let kl = k.trim().to_ascii_lowercase();
            let val = v.trim();
            match kl.as_str() {
                "content-length" => {
                    content_length = val.parse().unwrap_or(0).min(MAX_BODY_BYTES);
                }
                "content-type" => {
                    content_type = val.to_ascii_lowercase();
                }
                "x-auth-token" | "authorization" => {
                    header_token = val
                        .strip_prefix("Bearer ")
                        .or_else(|| val.strip_prefix("bearer "))
                        .unwrap_or(val)
                        .trim()
                        .to_string();
                }
                _ => {}
            }
        }
    }

    if method == "OPTIONS" {
        write_http(&mut stream, 200, "OK", r#"{"ok":true}"#);
        return;
    }

    if method == "GET" && (path == "/health" || path == "/ping" || path == "/") {
        write_http(
            &mut stream,
            200,
            "OK",
            r#"{"ok":true,"service":"android-dashboard-wifi-noti"}"#,
        );
        return;
    }

    if method != "POST" || (path != "/notify" && path != "/") {
        write_http(&mut stream, 404, "Not Found", r#"{"ok":false,"error":"use POST /notify"}"#);
        return;
    }

    let mut body_buf = vec![0u8; content_length];
    if content_length > 0 && reader.read_exact(&mut body_buf).is_err() {
        write_http(&mut stream, 400, "Bad Request", r#"{"ok":false,"error":"incomplete body"}"#);
        return;
    }
    let body_str = String::from_utf8_lossy(&body_buf).to_string();

    let query_token = query.and_then(|q| {
        q.split('&').find_map(|pair| {
            let (k, v) = pair.split_once('=')?;
            (k == "token").then(|| url_decode(v))
        })
    });

    let parsed = parse_notification_payload(&body_str, &content_type);
    let effective_token = if !header_token.is_empty() {
        Some(header_token.as_str())
    } else if let Some(ref qt) = query_token {
        Some(qt.as_str())
    } else {
        parsed.token.as_deref()
    };

    if require_token && !expected_token.is_empty() && effective_token != Some(expected_token) {
        write_http(&mut stream, 401, "Unauthorized", r#"{"ok":false,"error":"invalid token"}"#);
        return;
    }

    if parsed.title.is_empty() && parsed.text.is_empty() {
        write_http(&mut stream, 400, "Bad Request", r#"{"ok":false,"error":"empty title and text"}"#);
        return;
    }

    let noti = WifiNotification {
        id,
        received_at: Local::now().format("%H:%M:%S %d/%m").to_string(),
        device: if parsed.device.is_empty() {
            peer.ip().to_string()
        } else {
            parsed.device
        },
        app: if parsed.app.is_empty() {
            if parsed.package.is_empty() {
                "Android".into()
            } else {
                parsed.package.clone()
            }
        } else {
            parsed.app
        },
        package: parsed.package,
        title: parsed.title,
        text: parsed.text,
        remote_ip: peer.ip().to_string(),
        read: false,
    };

    append_history(&noti);
    let _ = tx.send(WifiNotiEvent::Received(noti));
    write_http(&mut stream, 200, "OK", r#"{"ok":true}"#);
}

fn write_http(stream: &mut TcpStream, status: u16, reason: &str, json_body: &str) {
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: application/json; charset=utf-8\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Access-Control-Allow-Headers: Content-Type, X-Auth-Token, Authorization\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n\
         {json_body}",
        json_body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct ParsedPayload {
    pub device: String,
    pub app: String,
    pub package: String,
    pub title: String,
    pub text: String,
    pub token: Option<String>,
}

/// Parses JSON, `application/x-www-form-urlencoded`, or plain text payloads.
pub fn parse_notification_payload(body: &str, content_type: &str) -> ParsedPayload {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return ParsedPayload::default();
    }

    if trimmed.starts_with('{') || content_type.contains("json") {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
            let pick = |keys: &[&str]| -> String {
                for k in keys {
                    if let Some(s) = val.get(*k).and_then(|v| v.as_str()) {
                        let t = s.trim();
                        if !t.is_empty() {
                            return t.to_string();
                        }
                    }
                }
                String::new()
            };
            let token_val = pick(&["token", "auth", "key"]);
            return ParsedPayload {
                device: pick(&["device", "device_name", "phone"]),
                app: pick(&["app", "app_name", "application", "sender"]),
                package: pick(&["package", "pkg", "package_name"]),
                title: pick(&["title", "subject", "heading"]),
                text: pick(&["text", "message", "body", "content", "msg"]),
                token: (!token_val.is_empty()).then_some(token_val),
            };
        }
    }

    if content_type.contains("x-www-form-urlencoded") || (trimmed.contains('=') && !trimmed.contains('\n')) {
        let mut p = ParsedPayload::default();
        for pair in trimmed.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                let val = url_decode(v);
                match k.trim().to_ascii_lowercase().as_str() {
                    "device" | "device_name" => p.device = val,
                    "app" | "app_name" => p.app = val,
                    "package" | "pkg" => p.package = val,
                    "title" | "subject" => p.title = val,
                    "text" | "message" | "body" | "content" => p.text = val,
                    "token" => {
                        if !val.is_empty() {
                            p.token = Some(val);
                        }
                    }
                    _ => {}
                }
            }
        }
        if !p.title.is_empty() || !p.text.is_empty() {
            return p;
        }
    }

    ParsedPayload {
        text: trimmed.to_string(),
        ..Default::default()
    }
}

fn url_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Ok(s), true) = (
                    std::str::from_utf8(&bytes[i + 1..i + 3]),
                    bytes[i + 1].is_ascii_hexdigit() && bytes[i + 2].is_ascii_hexdigit(),
                ) {
                    if let Ok(v) = u8::from_str_radix(s, 16) {
                        out.push(v);
                        i += 3;
                        continue;
                    }
                }
                out.push(b'%');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

// ---------------------------------------------------------------------------
// Config & History Persistence
// ---------------------------------------------------------------------------

fn data_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("android-dashboard")
}

pub fn config_path() -> PathBuf {
    data_dir().join("wifi-noti-config.json")
}

pub fn history_path() -> PathBuf {
    data_dir().join("wifi-notifications.jsonl")
}

pub fn load_config() -> WifiNotiConfig {
    fs::read_to_string(config_path())
        .ok()
        .and_then(|s| serde_json::from_str::<WifiNotiConfig>(&s).ok())
        .unwrap_or_default()
}

pub fn save_config(cfg: &WifiNotiConfig) {
    let p = config_path();
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(cfg) {
        let _ = fs::write(p, bytes);
    }
}

pub fn load_history() -> VecDeque<WifiNotification> {
    let mut items = VecDeque::new();
    let Ok(raw) = fs::read_to_string(history_path()) else {
        return items;
    };
    for line in raw.lines() {
        if let Ok(mut n) = serde_json::from_str::<WifiNotification>(line) {
            n.read = true;
            items.push_front(n);
            if items.len() > MAX_STORED_ITEMS {
                items.pop_back();
            }
        }
    }
    items
}

fn append_history(noti: &WifiNotification) {
    let p = history_path();
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(line) = serde_json::to_string(noti) {
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(p) {
            let _ = writeln!(f, "{line}");
        }
    }
}

pub fn clear_history() {
    let _ = fs::remove_file(history_path());
}

/// Optional lightweight Windows balloon/toast notification via PowerShell (non-blocking).
#[cfg(target_os = "windows")]
pub fn show_windows_toast(app: &str, title: &str, body: &str) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    let clean = |s: &str| {
        s.replace('\'', "''")
            .replace(['\r', '\n'], " ")
            .chars()
            .take(140)
            .collect::<String>()
    };
    let head = clean(&if title.is_empty() {
        app.to_string()
    } else {
        format!("[{app}] {title}")
    });
    let msg = clean(body);

    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms; \
         $n = New-Object System.Windows.Forms.NotifyIcon; \
         $n.Icon = [System.Drawing.SystemIcons]::Information; \
         $n.Visible = $true; \
         $n.ShowBalloonTip(4000, '{head}', '{msg}', [System.Windows.Forms.ToolTipIcon]::Info); \
         Start-Sleep -Milliseconds 4200; \
         $n.Dispose()"
    );
    thread::spawn(move || {
        let _ = std::process::Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    });
}

#[cfg(not(target_os = "windows"))]
pub fn show_windows_toast(_app: &str, _title: &str, _body: &str) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_json_and_form_payloads() {
        let j = r#"{"app":"Zalo","package":"com.zing.zalo","title":"Minh","text":"OTP 123456","token":"999999"}"#;
        let p = parse_notification_payload(j, "application/json");
        assert_eq!(p.app, "Zalo");
        assert_eq!(p.package, "com.zing.zalo");
        assert_eq!(p.title, "Minh");
        assert_eq!(p.text, "OTP 123456");
        assert_eq!(p.token.as_deref(), Some("999999"));

        let f = "app=MB+Bank&title=Bi%E1%BA%BFn+%C4%91%E1%BB%99ng&text=Ma+OTP+654321";
        let pf = parse_notification_payload(f, "application/x-www-form-urlencoded");
        assert_eq!(pf.app, "MB Bank");
        assert_eq!(pf.text, "Ma OTP 654321");
    }

    #[test]
    fn extracts_otp_codes_safely() {
        assert_eq!(extract_otp_code("Mã xác thực OTP của bạn là 482910."), Some("482910".into()));
        assert_eq!(extract_otp_code("Hôm nay ăn gì 123456"), None);
    }

    #[test]
    fn server_accepts_post_notify_over_loopback() {
        let (tx, rx) = create_channel();
        // Bind ephemeral port by trying 18765
        let mut srv = WifiNotiServer::start(18765, true, "secret".into(), tx).unwrap();
        thread::sleep(Duration::from_millis(80));
        assert!(send_test_notification(18765, Some("wrong")).is_err());
        assert!(send_test_notification(18765, Some("secret")).is_ok());

        let mut got = None;
        for _ in 0..10 {
            if let Ok(WifiNotiEvent::Received(n)) = rx.recv_timeout(Duration::from_millis(200)) {
                got = Some(n);
                break;
            }
        }
        srv.stop();
        let noti = got.expect("expected received notification");
        assert_eq!(noti.app, "Zalo (Test)");
        assert_eq!(extract_otp_code(&noti.text).as_deref(), Some("482910"));
    }
}
