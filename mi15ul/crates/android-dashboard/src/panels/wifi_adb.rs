//! Giao diện Kết nối thiết bị qua Wi-Fi Debug (Gỡ lỗi không dây / Wireless ADB)
//! không cần cáp USB:
//! 1. Quét & Kết nối nhanh (adb devices + mDNS LAN + lịch sử thiết bị)
//! 2. Ghép đôi bằng mã QR (Android 11+ / HyperOS: `WIFI:T:ADB;S:...;P:...;;`)
//! 3. Ghép đôi bằng mã 6 số (`adb pair` + tự động dò cổng & kết nối)
//! 4. Chuyển từ cáp USB sang Wi-Fi 1 nút (`adb tcpip 5555`).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use adb_client::hyperos;
use adb_client::wifi::{
    self, MdnsService, QrPairingSession, SavedWifiDevice, WifiActionReport, WifiScanReport,
    WirelessDevice, is_wireless_serial,
};
use crossbeam_channel::{Receiver, Sender, unbounded};
use eframe::egui;
use qrcode::{Color as QrColor, EcLevel, QrCode};

use crate::audit;
use crate::theme::colors;
use crate::ui_elements;

#[derive(Clone, Copy, PartialEq, Eq)]
enum WifiTab {
    ScanConnect,
    QrPair,
    CodePair,
    UsbToWifi,
}

enum WifiEvent {
    ActionDone {
        action: &'static str,
        res: Result<WifiActionReport, String>,
        saved: Vec<SavedWifiDevice>,
    },
    ScanDone(Result<WifiScanReport, String>),
    IpDetected(Option<String>),
    Disconnected(Result<String, String>),
    PhoneSettingsOpened(Result<String, String>),
    QrStatus(String),
    QrDone {
        res: Result<WifiActionReport, String>,
        saved: Vec<SavedWifiDevice>,
    },
}

struct QrMatrix {
    width: usize,
    modules: Vec<bool>,
}

impl QrMatrix {
    fn encode(payload: &str) -> Option<Self> {
        let code = QrCode::with_error_correction_level(payload.as_bytes(), EcLevel::M).ok()?;
        let width = code.width();
        let modules = code
            .into_colors()
            .into_iter()
            .map(|c| matches!(c, QrColor::Dark))
            .collect();
        Some(Self { width, modules })
    }
}

pub struct WifiAdbDialog {
    pub is_open: bool,
    tab: WifiTab,
    adb_bin: String,
    selected_serial: Option<String>,

    pub ip_input: String,
    pub connect_port_input: String,
    pub pair_port_input: String,
    pub pair_code_input: String,
    pub pair_connect_port_input: String,
    pub tcpip_port_input: String,

    mdns_available: Option<bool>,
    mdns_info: String,
    mdns_services: Vec<MdnsService>,
    connected_devices: Vec<WirelessDevice>,
    saved_devices: Vec<SavedWifiDevice>,
    has_scanned_once: bool,

    // QR Code pairing state
    qr_session: QrPairingSession,
    qr_matrix: Option<QrMatrix>,
    qr_listening: bool,
    qr_cancel: Option<Arc<AtomicBool>>,
    qr_status: String,

    busy: bool,
    busy_label: String,
    status: String,
    error: bool,

    pending_connected_endpoint: Option<String>,
    pending_refresh_devices: bool,

    tx: Sender<WifiEvent>,
    rx: Receiver<WifiEvent>,
}

impl Default for WifiAdbDialog {
    fn default() -> Self {
        let (tx, rx) = unbounded();
        let saved_devices = wifi::load_saved_wifi_devices();
        let (ip_input, connect_port_input, pair_port_input) = match saved_devices.first() {
            Some(first) => (
                first.ip.clone(),
                if first.connect_port > 0 {
                    first.connect_port.to_string()
                } else {
                    String::new()
                },
                first.pair_port.map(|p| p.to_string()).unwrap_or_default(),
            ),
            None => (String::new(), String::new(), String::new()),
        };

        let qr_session = QrPairingSession::generate();
        let qr_matrix = QrMatrix::encode(&qr_session.qr_payload());

        Self {
            is_open: false,
            tab: WifiTab::ScanConnect,
            adb_bin: hyperos::resolve_adb_verified(None),
            selected_serial: None,
            ip_input,
            connect_port_input,
            pair_port_input,
            pair_code_input: String::new(),
            pair_connect_port_input: String::new(),
            tcpip_port_input: "5555".to_string(),
            mdns_available: None,
            mdns_info: String::new(),
            mdns_services: Vec::new(),
            connected_devices: Vec::new(),
            saved_devices,
            has_scanned_once: false,
            qr_session,
            qr_matrix,
            qr_listening: false,
            qr_cancel: None,
            qr_status: "Mở tab Quét mã QR để điện thoại quét và tự động ghép đôi + kết nối.".into(),
            busy: false,
            busy_label: String::new(),
            status: "Sẵn sàng kết nối Wi-Fi Debug — hỗ trợ quét LAN, ghép đôi mã QR, mã 6 số và USB → Wi-Fi.".into(),
            error: false,
            pending_connected_endpoint: None,
            pending_refresh_devices: false,
            tx,
            rx,
        }
    }
}

impl Drop for WifiAdbDialog {
    fn drop(&mut self) {
        self.stop_qr_listener();
    }
}

impl WifiAdbDialog {
    pub fn bind_device(&mut self, serial: Option<&str>) {
        let next = serial.map(str::to_string);
        if self.selected_serial != next {
            self.selected_serial = next;
        }
    }

    pub fn sync_adb_path(&mut self, adb: &str) {
        if !self.busy && !adb.trim().is_empty() {
            self.adb_bin = hyperos::resolve_adb_verified(Some(adb.trim()));
        }
    }

    pub fn is_busy(&self) -> bool {
        self.busy || self.qr_listening
    }

    fn adb_override(&self) -> Option<String> {
        let s = self.adb_bin.trim();
        if s.is_empty() {
            None
        } else {
            Some(s.to_string())
        }
    }

    /// Trả về `(need_refresh, Some(endpoint_to_select))` cho `App::tick`.
    pub fn take_roster_actions(&mut self) -> (bool, Option<String>) {
        let refresh = std::mem::replace(&mut self.pending_refresh_devices, false);
        let select = self.pending_connected_endpoint.take();
        (refresh || select.is_some(), select)
    }

    pub fn stop_qr_listener(&mut self) {
        if let Some(flag) = self.qr_cancel.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.qr_listening = false;
    }

    pub fn regenerate_and_start_qr(&mut self) {
        self.stop_qr_listener();
        self.qr_session = QrPairingSession::generate();
        self.qr_matrix = QrMatrix::encode(&self.qr_session.qr_payload());
        self.start_qr_listener();
    }

    pub fn start_qr_listener(&mut self) {
        self.stop_qr_listener();
        let cancel = Arc::new(AtomicBool::new(false));
        self.qr_cancel = Some(cancel.clone());
        self.qr_listening = true;
        self.error = false;
        self.qr_status =
            "Đang chờ điện thoại quét mã QR (Gỡ lỗi không dây → Ghép nối thiết bị bằng mã QR)..."
                .into();

        let adb = self.adb_override();
        let session = self.qr_session.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let tx_status = tx.clone();
            let res = wifi::wait_and_pair_qr(
                adb.as_deref(),
                &session,
                &cancel,
                Duration::from_secs(180),
                move |msg| {
                    let _ = tx_status.send(WifiEvent::QrStatus(msg));
                },
            );
            let saved = wifi::load_saved_wifi_devices();
            let _ = tx.send(WifiEvent::QrDone { res, saved });
        });
    }

    pub fn tick(&mut self) -> bool {
        let mut changed = false;
        while let Ok(ev) = self.rx.try_recv() {
            changed = true;
            match ev {
                WifiEvent::ActionDone { action, res, saved } => {
                    self.busy = false;
                    self.saved_devices = saved;
                    match res {
                        Ok(rep) => {
                            self.status = rep.message.clone();
                            self.error = false;
                            self.pending_refresh_devices = true;
                            if let Some(ref ep) = rep.endpoint {
                                if let Some((h, p)) = ep.rsplit_once(':') {
                                    self.ip_input = h.to_string();
                                    self.connect_port_input = p.to_string();
                                }
                                self.pending_connected_endpoint = Some(ep.clone());
                            }
                            audit::record(
                                rep.endpoint
                                    .as_deref()
                                    .or(self.selected_serial.as_deref())
                                    .unwrap_or(""),
                                None,
                                "wifi_adb",
                                action,
                                "",
                                true,
                                &rep.message,
                            );
                            // Refresh scanner list in background after a successful connect/pair
                            self.start_discover_mdns();
                        }
                        Err(e) => {
                            if action == "connect" && e.contains("chưa được ghép đôi") {
                                self.tab = WifiTab::CodePair;
                            }
                            self.status = e.clone();
                            self.error = true;
                            audit::record(
                                self.selected_serial.as_deref().unwrap_or(""),
                                None,
                                "wifi_adb",
                                action,
                                "",
                                false,
                                e.as_str(),
                            );
                        }
                    }
                }
                WifiEvent::ScanDone(res) => {
                    self.busy = false;
                    self.has_scanned_once = true;
                    match res {
                        Ok(report) => {
                            self.mdns_available = Some(report.mdns_available);
                            self.mdns_info = report.mdns_info.clone();

                            if self.ip_input.trim().is_empty() {
                                if let Some(first) =
                                    report.connected.iter().find(|d| d.is_online())
                                {
                                    if let Some((h, p)) = first.serial.rsplit_once(':') {
                                        self.ip_input = h.to_string();
                                        self.connect_port_input = p.to_string();
                                    }
                                } else if let Some(first_conn) =
                                    report.services.iter().find(|s| s.is_connect())
                                {
                                    self.ip_input = first_conn.ip.clone();
                                    self.connect_port_input = first_conn.port.to_string();
                                }
                            }
                            if let Some(first_pair) =
                                report.services.iter().find(|s| s.is_pairing())
                            {
                                if self.ip_input.trim().is_empty() {
                                    self.ip_input = first_pair.ip.clone();
                                }
                                self.pair_port_input = first_pair.port.to_string();
                            }

                            let online_cnt =
                                report.connected.iter().filter(|d| d.is_online()).count();
                            self.status = format!(
                                "Quét xong: {online_cnt}/{} thiết bị Wi-Fi trong ADB, {} dịch vụ LAN (mDNS), {} thiết bị đã lưu.",
                                report.connected.len(),
                                report.services.len(),
                                report.saved.len()
                            );
                            self.error = false;
                            self.mdns_services = report.services;
                            self.connected_devices = report.connected;
                            self.saved_devices = report.saved;
                        }
                        Err(e) => {
                            self.status = e;
                            self.error = true;
                        }
                    }
                }
                WifiEvent::IpDetected(ip_opt) => {
                    self.busy = false;
                    match ip_opt {
                        Some(ip) => {
                            self.ip_input = ip.clone();
                            self.status = format!("Đã đọc IP Wi-Fi của điện thoại: {ip}");
                            self.error = false;
                        }
                        None => {
                            self.status = "Không đọc được IP Wi-Fi từ thiết bị đang cắm (hãy kiểm tra điện thoại đã bật Wi-Fi chưa).".into();
                            self.error = true;
                        }
                    }
                }
                WifiEvent::Disconnected(res) => {
                    self.busy = false;
                    match res {
                        Ok(msg) => {
                            self.status = msg;
                            self.error = false;
                            self.pending_refresh_devices = true;
                            self.start_discover_mdns();
                        }
                        Err(e) => {
                            self.status = e;
                            self.error = true;
                        }
                    }
                }
                WifiEvent::PhoneSettingsOpened(res) => {
                    self.busy = false;
                    match res {
                        Ok(msg) => {
                            self.status = msg;
                            self.error = false;
                        }
                        Err(e) => {
                            self.status = e;
                            self.error = true;
                        }
                    }
                }
                WifiEvent::QrStatus(msg) => {
                    self.qr_status = msg.clone();
                    self.status = msg;
                    self.error = false;
                }
                WifiEvent::QrDone { res, saved } => {
                    self.qr_listening = false;
                    self.qr_cancel = None;
                    self.saved_devices = saved;
                    match res {
                        Ok(rep) => {
                            self.qr_status = rep.message.clone();
                            self.status = rep.message.clone();
                            self.error = false;
                            self.pending_refresh_devices = true;
                            if let Some(ref ep) = rep.endpoint {
                                if let Some((h, p)) = ep.rsplit_once(':') {
                                    self.ip_input = h.to_string();
                                    self.connect_port_input = p.to_string();
                                }
                                self.pending_connected_endpoint = Some(ep.clone());
                            }
                            audit::record(
                                rep.endpoint.as_deref().unwrap_or(""),
                                None,
                                "wifi_adb",
                                "qr_pair_and_connect",
                                "",
                                true,
                                &rep.message,
                            );
                            self.start_discover_mdns();
                        }
                        Err(e) => {
                            self.qr_status = e.clone();
                            self.status = e;
                            self.error = true;
                        }
                    }
                }
            }
        }
        changed
    }

    pub fn start_connect(&mut self, host: String, port: String) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.busy_label = if port.trim().is_empty() {
            format!("Đang kết nối Wi-Fi tới {host}...")
        } else {
            format!("Đang kết nối Wi-Fi tới {host}:{port}...")
        };
        self.error = false;
        let adb = self.adb_override();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = wifi::connect_wireless_device(adb.as_deref(), &host, &port);
            let saved = wifi::load_saved_wifi_devices();
            let _ = tx.send(WifiEvent::ActionDone {
                action: "connect",
                res,
                saved,
            });
        });
    }

    pub fn start_pair_and_connect(&mut self) {
        if self.busy {
            return;
        }
        let host = self.ip_input.trim().to_string();
        let pair_port = self.pair_port_input.trim().to_string();
        let code = self.pair_code_input.trim().to_string();
        let connect_port = self.pair_connect_port_input.trim().to_string();
        self.busy = true;
        self.busy_label = format!("Đang ghép đôi & tự động kết nối với {host}:{pair_port}...");
        self.error = false;
        let adb = self.adb_override();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = wifi::pair_and_connect_wireless_device(
                adb.as_deref(),
                &host,
                &pair_port,
                &code,
                &connect_port,
            );
            let saved = wifi::load_saved_wifi_devices();
            let _ = tx.send(WifiEvent::ActionDone {
                action: "pair_and_connect",
                res,
                saved,
            });
        });
    }

    pub fn start_usb_to_wifi(&mut self, usb_serial: String) {
        if self.busy {
            return;
        }
        let port = self.tcpip_port_input.trim().to_string();
        let ip_override = self.ip_input.trim().to_string();
        self.busy = true;
        self.busy_label = format!("Đang bật ADB Wi-Fi (cổng {port}) từ thiết bị {usb_serial}...");
        self.error = false;
        let adb = self.adb_override();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = wifi::enable_usb_to_wifi_adb(adb.as_deref(), &usb_serial, &port, "")
                .or_else(|e| {
                    if !ip_override.is_empty() {
                        wifi::enable_usb_to_wifi_adb(
                            adb.as_deref(),
                            &usb_serial,
                            &port,
                            &ip_override,
                        )
                    } else {
                        Err(e)
                    }
                });
            let saved = wifi::load_saved_wifi_devices();
            let _ = tx.send(WifiEvent::ActionDone {
                action: "usb_to_wifi",
                res,
                saved,
            });
        });
    }

    pub fn start_discover_mdns(&mut self) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.busy_label = "Đang quét thiết bị Wi-Fi (adb devices + mDNS LAN)...".into();
        self.error = false;
        let adb = self.adb_override();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = wifi::scan_wifi_devices(adb.as_deref());
            let _ = tx.send(WifiEvent::ScanDone(res));
        });
    }

    pub fn start_detect_ip(&mut self, serial: String) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.busy_label = "Đang đọc địa chỉ IP Wi-Fi của điện thoại...".into();
        self.error = false;
        let adb = self.adb_override();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let ip = wifi::detect_device_wlan_ip(adb.as_deref(), &serial);
            let _ = tx.send(WifiEvent::IpDetected(ip));
        });
    }

    pub fn start_disconnect(&mut self, endpoint: Option<String>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.busy_label = "Đang ngắt kết nối ADB Wi-Fi...".into();
        self.error = false;
        let adb = self.adb_override();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = wifi::disconnect_wireless_device(adb.as_deref(), endpoint.as_deref());
            let _ = tx.send(WifiEvent::Disconnected(res));
        });
    }

    pub fn start_open_phone_settings(&mut self, serial: String) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.busy_label = "Đang mở Tùy chọn nhà phát triển trên điện thoại...".into();
        self.error = false;
        let adb = self.adb_override();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = wifi::open_wireless_debugging_on_phone(adb.as_deref(), &serial);
            let _ = tx.send(WifiEvent::PhoneSettingsOpened(res));
        });
    }

    pub fn show_in(&mut self, ui: &mut egui::Ui, show_close_btn: bool) {
        if !self.has_scanned_once && !self.busy {
            self.start_discover_mdns();
        }

        let cur_serial = self.selected_serial.clone();
        let cur_is_wifi = cur_serial.as_deref().is_some_and(is_wireless_serial);
        let cur_is_usb = cur_serial.is_some() && !cur_is_wifi;

        ui_elements::tool_card(ui, |ui| {
            // Header row
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Kết nối Wi-Fi Debug (Gỡ lỗi không dây)")
                        .strong()
                        .size(15.0)
                        .color(colors::OFF_WHITE),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if show_close_btn && ui.button("✕ Đóng").clicked() {
                        self.stop_qr_listener();
                        self.is_open = false;
                    }
                    if let Some(ref s) = cur_serial {
                        ui_elements::status_pill(
                            ui,
                            &format!("● {} {}", if cur_is_wifi { "[Wi-Fi]" } else { "[USB]" }, s),
                            if cur_is_wifi {
                                colors::ACCENT_CYAN
                            } else {
                                colors::ACCENT_GREEN
                            },
                        );
                    } else {
                        ui_elements::status_pill(ui, "Chưa kết nối máy", colors::ACCENT_AMBER);
                    }
                });
            });

            ui.add_space(6.0);

            // Clean mode selector tabs
            ui.horizontal_wrapped(|ui| {
                let tabs = [
                    (WifiTab::ScanConnect, "📡 Quét & Kết nối"),
                    (WifiTab::QrPair, "📱 Quét mã QR (Khuyên dùng)"),
                    (WifiTab::CodePair, "🔑 Ghép đôi mã 6 số"),
                    (WifiTab::UsbToWifi, "🔌 USB → Wi-Fi (5555)"),
                ];
                for (t, label) in tabs {
                    let active = self.tab == t;
                    let btn = egui::Button::new(
                        egui::RichText::new(label)
                            .strong()
                            .color(if active {
                                colors::OFF_WHITE
                            } else {
                                colors::TEXT_MUTED
                            }),
                    )
                    .fill(if active {
                        colors::BG_WIDGET
                    } else {
                        colors::SURFACE_SUBCARD
                    })
                    .stroke(egui::Stroke::new(
                        1.0,
                        if active {
                            colors::ACCENT_CYAN
                        } else {
                            colors::BORDER_SUBTLE
                        },
                    ));
                    if ui.add(btn).clicked() && self.tab != t {
                        if self.tab == WifiTab::QrPair {
                            self.stop_qr_listener();
                        }
                        self.tab = t;
                        if t == WifiTab::QrPair {
                            self.start_qr_listener();
                        } else if t == WifiTab::ScanConnect && !self.busy {
                            self.start_discover_mdns();
                        }
                    }
                }
            });

            ui.add_space(6.0);

            match self.tab {
                WifiTab::ScanConnect => self.show_scan_and_connect_tab(ui, &cur_serial, cur_is_wifi),
                WifiTab::QrPair => self.show_qr_pair_tab(ui),
                WifiTab::CodePair => self.show_code_pair_tab(ui),
                WifiTab::UsbToWifi => self.show_usb_to_wifi_tab(ui, &cur_serial, cur_is_usb),
            }

            // Unified Status Bar
            ui.add_space(6.0);
            egui::Frame::NONE
                .fill(colors::SURFACE_SUBCARD)
                .stroke(egui::Stroke::new(1.0, colors::BORDER_SUBTLE))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if self.busy {
                            ui.spinner();
                            ui.label(egui::RichText::new(&self.busy_label).color(colors::LOG_INFO));
                        } else if self.qr_listening {
                            ui.spinner();
                            ui.label(
                                egui::RichText::new(&self.qr_status).color(colors::ACCENT_CYAN),
                            );
                        } else {
                            ui.colored_label(
                                if self.error {
                                    colors::ERROR
                                } else {
                                    colors::ACCENT_GREEN
                                },
                                &self.status,
                            );
                        }
                    });
                });
        });
    }

    fn show_scan_and_connect_tab(
        &mut self,
        ui: &mut egui::Ui,
        cur_serial: &Option<String>,
        cur_is_wifi: bool,
    ) {
        // Quick connect bar
        ui_elements::tool_subcard(ui, Some(colors::ACCENT_CYAN), |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Kết nối nhanh qua IP & Cổng")
                        .strong()
                        .color(colors::OFF_WHITE),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(ok) = self.mdns_available {
                        ui_elements::status_pill(
                            ui,
                            if ok { "mDNS: Sẵn sàng" } else { "mDNS: Tắt" },
                            if ok {
                                colors::ACCENT_GREEN
                            } else {
                                colors::ACCENT_AMBER
                            },
                        );
                    }
                    if ui
                        .add_enabled(!self.busy, egui::Button::new("⟳ Quét lại thiết bị"))
                        .clicked()
                    {
                        self.start_discover_mdns();
                    }
                });
            });
            ui.small("Nhập IP:Port hiển thị trong [Gỡ lỗi không dây] trên điện thoại (hoặc bấm 1 chạm ở danh sách quét bên dưới).");
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("IP:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.ip_input)
                        .hint_text("192.168.1.50 hoặc 192.168.1.50:41311")
                        .desired_width(210.0),
                );
                ui.label("Port:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.connect_port_input)
                        .hint_text("41311 / 5555")
                        .desired_width(90.0),
                );

                if ui
                    .add_enabled_ui(!self.busy, |ui| {
                        ui_elements::pulsing_cta_button(
                            ui,
                            "Kết nối ngay",
                            colors::ACCENT_GREEN,
                            !self.busy && !self.ip_input.trim().is_empty(),
                        )
                    })
                    .inner
                    .clicked()
                {
                    self.start_connect(
                        self.ip_input.trim().to_string(),
                        self.connect_port_input.trim().to_string(),
                    );
                }

                if cur_is_wifi {
                    if let Some(ep) = cur_serial {
                        if ui
                            .add_enabled(!self.busy, egui::Button::new("Ngắt máy này"))
                            .clicked()
                        {
                            self.start_disconnect(Some(ep.clone()));
                        }
                    }
                }
                if ui
                    .add_enabled(!self.busy, egui::Button::new("Ngắt tất cả Wi-Fi"))
                    .clicked()
                {
                    self.start_disconnect(None);
                }
            });
        });

        ui.add_space(6.0);

        // Structured Device Scanner Results
        ui_elements::tool_subcard(ui, None, |ui| {
            ui.label(
                egui::RichText::new("Kết quả quét thiết bị Wi-Fi")
                    .strong()
                    .color(colors::OFF_WHITE),
            );
            ui.add_space(4.0);

            let has_any = !self.connected_devices.is_empty()
                || !self.mdns_services.is_empty()
                || !self.saved_devices.is_empty();

            if !has_any {
                if self.busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.small("Đang quét mạng LAN và thiết bị ADB...");
                    });
                } else {
                    ui.small("Chưa tìm thấy thiết bị Wi-Fi nào. Hãy bật [Gỡ lỗi không dây] trên điện thoại hoặc chuyển sang tab [Quét mã QR] để ghép đôi nhanh.");
                }
                return;
            }

            // Group A: Currently listed by ADB (`adb devices -l`)
            if !self.connected_devices.is_empty() {
                ui.small(
                    egui::RichText::new(format!(
                        "Thiết bị Wi-Fi trong ADB ({})",
                        self.connected_devices.len()
                    ))
                    .strong()
                    .color(colors::ACCENT_CYAN),
                );
                let connected_snap = self.connected_devices.clone();
                for dev in connected_snap {
                    let is_active = cur_serial.as_deref() == Some(dev.serial.as_str());
                    egui::Frame::NONE
                        .fill(if is_active {
                            colors::BG_WIDGET
                        } else {
                            colors::SURFACE_SUBCARD
                        })
                        .stroke(egui::Stroke::new(
                            1.0,
                            if is_active {
                                colors::ACCENT_CYAN
                            } else {
                                colors::BORDER_SUBTLE
                            },
                        ))
                        .corner_radius(egui::CornerRadius::same(5))
                        .inner_margin(egui::Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                let (state_txt, state_col) = match dev.state.as_str() {
                                    "device" => ("● Sẵn sàng", colors::ACCENT_GREEN),
                                    "offline" => ("● Ngoại tuyến", colors::ACCENT_AMBER),
                                    "unauthorized" => ("● Chưa cấp quyền", colors::ERROR),
                                    other => (other, colors::TEXT_MUTED),
                                };
                                ui_elements::status_pill(ui, state_txt, state_col);

                                let name = if dev.model.is_empty() {
                                    dev.serial.clone()
                                } else {
                                    format!("{}  ·  {}", dev.model, dev.serial)
                                };
                                ui.label(egui::RichText::new(name).color(colors::OFF_WHITE));

                                if dev.is_online() {
                                    if !is_active
                                        && ui
                                            .add_enabled(!self.busy, egui::Button::new("Chọn máy này"))
                                            .clicked()
                                    {
                                        self.pending_connected_endpoint = Some(dev.serial.clone());
                                        self.pending_refresh_devices = true;
                                        if let Some((h, p)) = dev.serial.rsplit_once(':') {
                                            self.ip_input = h.to_string();
                                            self.connect_port_input = p.to_string();
                                        }
                                    }
                                } else if ui
                                    .add_enabled(!self.busy, egui::Button::new("Kết nối lại"))
                                    .clicked()
                                {
                                    self.start_connect(dev.serial.clone(), String::new());
                                }

                                if ui
                                    .add_enabled(!self.busy, egui::Button::new("Ngắt"))
                                    .clicked()
                                {
                                    self.start_disconnect(Some(dev.serial.clone()));
                                }
                            });
                        });
                    ui.add_space(3.0);
                }
            }

            // Group B: LAN mDNS Services
            if !self.mdns_services.is_empty() {
                ui.add_space(4.0);
                ui.small(
                    egui::RichText::new(format!(
                        "Dịch vụ Wi-Fi Debug phát hiện trong LAN ({})",
                        self.mdns_services.len()
                    ))
                    .strong()
                    .color(colors::ACCENT_GREEN),
                );
                let services_snap = self.mdns_services.clone();
                let has_mdns_connect = services_snap.iter().any(|s| s.is_connect());
                for svc in services_snap {
                    egui::Frame::NONE
                        .fill(colors::SURFACE_SUBCARD)
                        .stroke(egui::Stroke::new(1.0, colors::BORDER_SUBTLE))
                        .corner_radius(egui::CornerRadius::same(5))
                        .inner_margin(egui::Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui_elements::status_pill(
                                    ui,
                                    svc.kind_label(),
                                    if svc.is_connect() {
                                        colors::ACCENT_GREEN
                                    } else {
                                        colors::ACCENT_AMBER
                                    },
                                );
                                ui.label(
                                    egui::RichText::new(format!("{}:{}", svc.ip, svc.port))
                                        .strong()
                                        .color(colors::OFF_WHITE),
                                );
                                ui.small(
                                    egui::RichText::new(format!("({})", svc.instance))
                                        .color(colors::TEXT_MUTED),
                                );
                                if svc.is_connect() {
                                    if ui
                                        .add_enabled(!self.busy, egui::Button::new("Kết nối ngay"))
                                        .clicked()
                                    {
                                        self.ip_input = svc.ip.clone();
                                        self.connect_port_input = svc.port.to_string();
                                        self.start_connect(svc.ip, svc.port.to_string());
                                    }
                                } else if svc.is_pairing()
                                    && ui
                                        .add_enabled(!self.busy, egui::Button::new("Ghép đôi"))
                                        .clicked()
                                {
                                    self.ip_input = svc.ip;
                                    self.pair_port_input = svc.port.to_string();
                                    self.tab = WifiTab::CodePair;
                                }
                            });
                        });
                    ui.add_space(3.0);
                }
                if has_mdns_connect
                    && !self.connected_devices.iter().any(|d| d.is_online())
                {
                    ui.small(
                        egui::RichText::new(
                            "Thiết bị chỉ hiện qua mDNS nghĩa là cổng ADB đang mở nhưng PC có thể chưa được ghép đôi. Nếu [Kết nối ngay] báo lỗi từ chối chứng chỉ, hãy ghép đôi ở tab [Quét mã QR] hoặc [Ghép đôi mã 6 số] (trên điện thoại: Gỡ lỗi không dây → Ghép nối thiết bị bằng mã ghép nối / mã QR).",
                        )
                            .color(colors::ACCENT_AMBER),
                    );
                }
            }

            // Group C: Saved History
            if !self.saved_devices.is_empty() {
                ui.add_space(4.0);
                ui.small(
                    egui::RichText::new(format!(
                        "Thiết bị Wi-Fi đã lưu ({})",
                        self.saved_devices.len()
                    ))
                    .strong()
                    .color(colors::TEXT_MUTED),
                );
                let saved_snap = self.saved_devices.clone();
                for dev in saved_snap {
                    ui.horizontal_wrapped(|ui| {
                        let title = if dev.model.is_empty() {
                            if dev.connect_port > 0 {
                                format!("{}:{}", dev.ip, dev.connect_port)
                            } else {
                                dev.ip.clone()
                            }
                        } else if dev.connect_port > 0 {
                            format!("{} ({}:{})", dev.model, dev.ip, dev.connect_port)
                        } else {
                            format!("{} ({})", dev.model, dev.ip)
                        };
                        ui.small(format!("• {title}"));
                        if dev.connect_port > 0
                            && ui
                                .add_enabled(!self.busy, egui::Button::new("Kết nối lại"))
                                .clicked()
                        {
                            self.ip_input = dev.ip.clone();
                            self.connect_port_input = dev.connect_port.to_string();
                            self.start_connect(dev.ip.clone(), dev.connect_port.to_string());
                        }
                        if ui.small_button("Điền IP").clicked() {
                            self.ip_input = dev.ip.clone();
                            if dev.connect_port > 0 {
                                self.connect_port_input = dev.connect_port.to_string();
                            }
                            if let Some(pp) = dev.pair_port {
                                self.pair_port_input = pp.to_string();
                            }
                        }
                        if ui.small_button("Xóa").clicked() {
                            self.saved_devices = wifi::remove_saved_wifi_device(&dev.ip);
                        }
                    });
                }
            }
        });
    }

    fn show_qr_pair_tab(&mut self, ui: &mut egui::Ui) {
        ui_elements::tool_subcard(ui, Some(colors::ACCENT_CYAN), |ui| {
            ui.horizontal(|ui| {
                // Left: Crisp scannable QR code canvas
                if let Some(ref qr) = self.qr_matrix {
                    render_qr_code(ui, qr, 184.0);
                } else {
                    ui.label("Không tạo được mã QR.");
                }

                ui.add_space(12.0);

                // Right: Instructions & controls
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new("Ghép đôi & Kết nối nhanh bằng mã QR")
                            .strong()
                            .size(14.0)
                            .color(colors::OFF_WHITE),
                    );
                    ui.add_space(4.0);
                    ui.small("1. Đảm bảo điện thoại và PC đang dùng cùng mạng Wi-Fi.");
                    ui.small("2. Trên điện thoại: Cài đặt → Tùy chọn nhà phát triển → Gỡ lỗi không dây.");
                    ui.small("3. Bấm [Ghép nối thiết bị bằng mã QR] và đưa camera quét mã bên trái.");
                    ui.small("4. Ứng dụng sẽ TỰ ĐỘNG ghép đôi và kết nối Wi-Fi Debug ngay lập tức!");

                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("⟳ Tạo mã QR mới").clicked() {
                            self.regenerate_and_start_qr();
                        }
                        if self.qr_listening {
                            if ui.button("■ Dừng chờ quét").clicked() {
                                self.stop_qr_listener();
                                self.qr_status = "Đã tạm dừng chờ quét mã QR.".into();
                            }
                        } else if ui_elements::pulsing_cta_button(
                            ui,
                            "▶ Bắt đầu chờ điện thoại quét",
                            colors::ACCENT_GREEN,
                            true,
                        )
                        .clicked()
                        {
                            self.start_qr_listener();
                        }
                    });

                    ui.add_space(6.0);
                    ui.small(
                        egui::RichText::new(format!(
                            "Phiên QR: {}  |  Chuẩn: WIFI:T:ADB",
                            self.qr_session.service_name
                        ))
                        .color(colors::TEXT_MUTED),
                    );
                });
            });
        });
    }

    fn show_code_pair_tab(&mut self, ui: &mut egui::Ui) {
        ui_elements::tool_subcard(ui, Some(colors::ACCENT_BLUE), |ui| {
            ui.label(
                egui::RichText::new(
                    "Ghép đôi bằng mã 6 số (Android 11+ / HyperOS) + Tự động kết nối",
                )
                .strong()
                .color(colors::OFF_WHITE),
            );
            ui.small("Trên điện thoại: [Gỡ lỗi không dây] → [Ghép nối thiết bị bằng mã ghép nối] → Nhập IP, Cổng ghép nối và Mã 6 số bên dưới. (Ô Cổng kết nối có thể để trống để tự dò mDNS, hoặc điền cổng ở màn hình chính Gỡ lỗi không dây).");
            ui.add_space(6.0);

            ui.horizontal_wrapped(|ui| {
                ui.label("Địa chỉ IP:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.ip_input)
                        .hint_text("VD: 192.168.1.50")
                        .desired_width(160.0),
                );
                ui.label("Cổng ghép nối (Pair Port):");
                ui.add(
                    egui::TextEdit::singleline(&mut self.pair_port_input)
                        .hint_text("VD: 42819")
                        .desired_width(90.0),
                );
                ui.label("Mã 6 số:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.pair_code_input)
                        .hint_text("123456")
                        .desired_width(95.0),
                );
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Cổng kết nối (Tùy chọn):");
                ui.add(
                    egui::TextEdit::singleline(&mut self.pair_connect_port_input)
                        .hint_text("Để trống = tự dò mDNS")
                        .desired_width(155.0),
                );

                if ui
                    .add_enabled_ui(!self.busy, |ui| {
                        ui_elements::pulsing_cta_button(
                            ui,
                            "Ghép đôi & Tự động Kết nối",
                            colors::ACCENT_BLUE,
                            !self.busy
                                && !self.ip_input.trim().is_empty()
                                && !self.pair_port_input.trim().is_empty()
                                && !self.pair_code_input.trim().is_empty(),
                        )
                    })
                    .inner
                    .clicked()
                {
                    self.start_pair_and_connect();
                }
            });
        });
    }

    fn show_usb_to_wifi_tab(
        &mut self,
        ui: &mut egui::Ui,
        cur_serial: &Option<String>,
        cur_is_usb: bool,
    ) {
        ui_elements::tool_subcard(ui, Some(colors::ACCENT_AMBER), |ui| {
            ui.label(
                egui::RichText::new("Chuyển từ cáp USB sang Wi-Fi bằng 1 nút (adb tcpip)")
                    .strong()
                    .color(colors::OFF_WHITE),
            );
            ui.small("Dành cho máy đang cắm cáp USB (hoặc Android cũ chưa có Gỡ lỗi không dây). Sau khi bật thành công bạn có thể rút cáp USB.");
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Cổng TCP:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.tcpip_port_input)
                        .hint_text("5555")
                        .desired_width(65.0),
                );
                if ui
                    .add_enabled_ui(!self.busy && cur_serial.is_some(), |ui| {
                        ui_elements::pulsing_cta_button(
                            ui,
                            "Bật ADB Wi-Fi từ cáp USB (1 nút)",
                            colors::ACCENT_AMBER,
                            !self.busy && cur_is_usb,
                        )
                    })
                    .inner
                    .clicked()
                {
                    if let Some(s) = cur_serial.clone() {
                        self.start_usb_to_wifi(s);
                    }
                }
                if ui
                    .add_enabled(
                        !self.busy && cur_serial.is_some(),
                        egui::Button::new("Đọc IP Wi-Fi của máy"),
                    )
                    .clicked()
                {
                    if let Some(s) = cur_serial.clone() {
                        self.start_detect_ip(s);
                    }
                }
                if ui
                    .add_enabled(
                        !self.busy && cur_serial.is_some(),
                        egui::Button::new("Mở trang Gỡ lỗi không dây trên ĐT"),
                    )
                    .clicked()
                {
                    if let Some(s) = cur_serial.clone() {
                        self.start_open_phone_settings(s);
                    }
                }
            });
        });
    }
}

/// Renders a crisp, high-contrast QR code with a 4-module white quiet zone
/// directly via `egui::Painter` so phone cameras scan it effortlessly.
fn render_qr_code(ui: &mut egui::Ui, qr: &QrMatrix, size_px: f32) {
    let quiet = 3usize;
    let total_modules = qr.width + quiet * 2;
    let cell = (size_px / total_modules as f32).floor().max(2.0);
    let actual_size = cell * total_modules as f32;

    let (rect, _resp) = ui.allocate_exact_size(egui::vec2(actual_size, actual_size), egui::Sense::hover());
    let painter = ui.painter_at(rect);

    // Pure white background + quiet zone
    painter.rect_filled(rect, egui::CornerRadius::same(6), egui::Color32::WHITE);

    for y in 0..qr.width {
        for x in 0..qr.width {
            if qr.modules[y * qr.width + x] {
                let min = egui::pos2(
                    rect.min.x + (x + quiet) as f32 * cell,
                    rect.min.y + (y + quiet) as f32 * cell,
                );
                let max = egui::pos2(min.x + cell, min.y + cell);
                painter.rect_filled(egui::Rect::from_min_max(min, max), 0.0, egui::Color32::BLACK);
            }
        }
    }
}
