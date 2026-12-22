//! UI panel for Wi-Fi Notification Receiver (no USB Debugging / ADB required).

use std::collections::VecDeque;

use crossbeam_channel::{Receiver, Sender};
use eframe::egui;

use crate::theme::colors;
use crate::ui_elements;
use crate::wifi_noti::{
    self, WifiNotiConfig, WifiNotiEvent, WifiNotiServer, WifiNotification,
};

const MAX_UI_ITEMS: usize = 500;

pub struct WifiNotiPanel {
    cfg: WifiNotiConfig,
    port_input: String,
    lan_ip: String,
    server: Option<WifiNotiServer>,
    running: bool,
    status: String,
    error: bool,

    items: VecDeque<WifiNotification>,
    search: String,
    app_filter: String,
    show_guide: bool,
    copied_toast: Option<String>,

    tx: Sender<WifiNotiEvent>,
    rx: Receiver<WifiNotiEvent>,
}

impl Default for WifiNotiPanel {
    fn default() -> Self {
        let (tx, rx) = wifi_noti::create_channel();
        let cfg = wifi_noti::load_config();
        let port_input = cfg.port.to_string();
        let lan_ip = wifi_noti::detect_lan_ip();
        let items = wifi_noti::load_history();

        let mut panel = Self {
            cfg,
            port_input,
            lan_ip,
            server: None,
            running: false,
            status: "Chưa khởi động máy chủ nhận thông báo Wi-Fi.".into(),
            error: false,
            items,
            search: String::new(),
            app_filter: String::new(),
            show_guide: false,
            copied_toast: None,
            tx,
            rx,
        };
        if panel.cfg.enabled {
            panel.start_server();
        }
        panel
    }
}

impl WifiNotiPanel {
    pub fn unread_count(&self) -> usize {
        self.items.iter().filter(|n| !n.read).count()
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn mark_all_read(&mut self) {
        for n in &mut self.items {
            n.read = true;
        }
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        let mut changed = false;
        while let Ok(ev) = self.rx.try_recv() {
            changed = true;
            match ev {
                WifiNotiEvent::Received(noti) => {
                    if self.cfg.windows_toast {
                        wifi_noti::show_windows_toast(&noti.app, &noti.title, &noti.text);
                    }
                    self.items.push_front(noti);
                    while self.items.len() > MAX_UI_ITEMS {
                        self.items.pop_back();
                    }
                }
                WifiNotiEvent::ServerStatus(running, msg) => {
                    self.running = running;
                    self.status = msg;
                    self.error = false;
                }
            }
        }
        if changed {
            ctx.request_repaint();
        }
    }

    fn start_server(&mut self) {
        self.stop_server();
        let port = self.port_input.trim().parse::<u16>().unwrap_or(self.cfg.port);
        if port < 1024 {
            self.status = "Vui lòng chọn cổng từ 1024 đến 65535.".into();
            self.error = true;
            return;
        }
        self.cfg.port = port;
        self.cfg.enabled = true;
        wifi_noti::save_config(&self.cfg);
        self.lan_ip = wifi_noti::detect_lan_ip();

        match WifiNotiServer::start(
            self.cfg.port,
            self.cfg.require_token,
            self.cfg.token.clone(),
            self.tx.clone(),
        ) {
            Ok(srv) => {
                self.server = Some(srv);
                self.running = true;
                self.status = format!(
                    "Đang lắng nghe tại http://{}:{}/notify (không cần USB Debug)",
                    self.lan_ip, self.cfg.port
                );
                self.error = false;
            }
            Err(e) => {
                self.running = false;
                self.status = e;
                self.error = true;
            }
        }
    }

    fn stop_server(&mut self) {
        if let Some(mut srv) = self.server.take() {
            srv.stop();
        }
        self.running = false;
        self.cfg.enabled = false;
        wifi_noti::save_config(&self.cfg);
        self.status = "Đã dừng máy chủ nhận thông báo Wi-Fi.".into();
        self.error = false;
    }

    fn endpoint_url(&self) -> String {
        if self.cfg.require_token && !self.cfg.token.trim().is_empty() {
            format!(
                "http://{}:{}/notify?token={}",
                self.lan_ip,
                self.cfg.port,
                self.cfg.token.trim()
            )
        } else {
            format!("http://{}:{}/notify", self.lan_ip, self.cfg.port)
        }
    }

    pub fn show_in(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.poll(ctx);

        // Card 1: Server control & LAN endpoint
        ui_elements::tool_card(ui, |ui| {
            ui_elements::section_header(
                ui,
                "Nhận Thông báo qua Wi-Fi LAN (Không cần USB Debug / An toàn cho VNeID)",
                "Điện thoại đẩy thông báo qua mạng Wi-Fi nội bộ — hoạt động ngay cả khi đã tắt hoàn toàn Tùy chọn nhà phát triển",
            );
            ui.add_space(6.0);

            ui.horizontal_wrapped(|ui| {
                ui_elements::status_pill(
                    ui,
                    if self.running {
                        "Máy chủ: ĐANG CHẠY"
                    } else {
                        "Máy chủ: ĐÃ DỪNG"
                    },
                    if self.running {
                        colors::ACCENT_GREEN
                    } else {
                        colors::ACCENT_AMBER
                    },
                );
                let url = self.endpoint_url();
                ui_elements::status_pill(ui, &url, colors::ACCENT_CYAN);
                if ui.button("Sao chép URL").clicked() {
                    ctx.copy_text(url.clone());
                    self.copied_toast = Some(format!("Đã sao chép: {url}"));
                }
                if ui.button("Làm mới IP").clicked() {
                    self.lan_ip = wifi_noti::detect_lan_ip();
                }
            });

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Cổng (Port):");
                ui.add(
                    egui::TextEdit::singleline(&mut self.port_input)
                        .desired_width(68.0)
                        .hint_text("8765"),
                );
                let mut cfg_changed = false;
                if ui
                    .checkbox(&mut self.cfg.require_token, "Bắt buộc Token")
                    .changed()
                {
                    cfg_changed = true;
                }
                if self.cfg.require_token {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.cfg.token)
                            .desired_width(96.0)
                            .hint_text("Mã PIN"),
                    );
                }
                if ui
                    .checkbox(&mut self.cfg.windows_toast, "Hiện popup Windows")
                    .changed()
                {
                    wifi_noti::save_config(&self.cfg);
                }
                if cfg_changed {
                    wifi_noti::save_config(&self.cfg);
                }
            });

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let start_label = if self.running {
                    "Khởi động lại máy chủ"
                } else {
                    "Bật nhận thông báo Wi-Fi"
                };
                if ui_elements::pulsing_cta_button(
                    ui,
                    start_label,
                    colors::ACCENT_GREEN,
                    !self.running,
                )
                .clicked()
                {
                    self.start_server();
                }
                if ui
                    .add_enabled(self.running, egui::Button::new("Dừng máy chủ"))
                    .clicked()
                {
                    self.stop_server();
                }
                if ui
                    .add_enabled(self.running, egui::Button::new("Gửi thông báo test"))
                    .clicked()
                {
                    let tok = self
                        .cfg
                        .require_token
                        .then_some(self.cfg.token.as_str());
                    match wifi_noti::send_test_notification(self.cfg.port, tok) {
                        Ok(()) => {
                            self.status = "Đã gửi thông báo thử nghiệm thành công!".into();
                            self.error = false;
                        }
                        Err(e) => {
                            self.status = e;
                            self.error = true;
                        }
                    }
                }
                if ui
                    .button(if self.show_guide {
                        "Ẩn hướng dẫn cài trên điện thoại ▲"
                    } else {
                        "Hướng dẫn cài trên điện thoại (MacroDroid / Tasker) ▼"
                    })
                    .clicked()
                {
                    self.show_guide = !self.show_guide;
                }
            });

            if !self.status.is_empty() {
                ui.add_space(4.0);
                ui.small(
                    egui::RichText::new(&self.status).color(if self.error {
                        colors::ACCENT_RED
                    } else {
                        colors::LOG_INFO
                    }),
                );
            }
            if let Some(ref toast) = self.copied_toast {
                ui.small(egui::RichText::new(toast).color(colors::ACCENT_GREEN));
            }

            if self.show_guide {
                ui.add_space(6.0);
                let url = self.endpoint_url();
                let fw_cmd = format!(
                    "New-NetFirewallRule -DisplayName 'AndroidDashboard WifiNoti' -Direction Inbound -Protocol TCP -LocalPort {} -Action Allow",
                    self.cfg.port
                );
                let sample_json = r#"{"device":"Xiaomi 15 Ultra","app":"[not_app_name]","package":"[not_app_package]","title":"[not_title]","text":"[notification]"}"#;
                ui_elements::tool_subcard(ui, Some(colors::ACCENT_CYAN), |ui| {
                    ui.label(
                        egui::RichText::new("Cách gửi thông báo từ Xiaomi lên PC (không cần USB Debug):")
                            .strong(),
                    );
                    ui.small("1. Mở cổng Windows Firewall (chạy 1 lần bằng PowerShell Admin nếu điện thoại không kết nối được):");
                    ui.horizontal(|ui| {
                        ui.code(&fw_cmd);
                        if ui.small_button("Copy lệnh Firewall").clicked() {
                            ctx.copy_text(fw_cmd.clone());
                            self.copied_toast = Some("Đã sao chép lệnh mở Windows Firewall.".into());
                        }
                    });
                    ui.small("2. Trên điện thoại cài MacroDroid (miễn phí trên Play Store) → cấp quyền Truy cập thông báo (không cần Chế độ nhà phát triển).");
                    ui.small("3. Tạo Macro mới: Trigger = Notification Received (chọn Zalo, Ngân hàng, Messenger...) → Action = HTTP Request (POST):");
                    ui.small(format!("   • URL: {url}"));
                    ui.small("   • Content-Type: application/json");
                    ui.horizontal(|ui| {
                        ui.code(sample_json);
                        if ui.small_button("Copy JSON mẫu").clicked() {
                            ctx.copy_text(sample_json.to_string());
                            self.copied_toast = Some("Đã sao chép JSON mẫu cho MacroDroid.".into());
                        }
                    });
                    ui.small(format!(
                        "4. Kiểm tra kết nối: mở trình duyệt trên điện thoại vào http://{}:{}/health thấy {{\"ok\":true}} là thành công.",
                        self.lan_ip, self.cfg.port
                    ));
                });
            }
        });

        ui.add_space(8.0);

        // Card 2: Real-time notification feed
        ui_elements::tool_card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "Hộp thư Thông báo ({} mục · {} chưa đọc)",
                        self.items.len(),
                        self.unread_count()
                    ))
                    .strong(),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .desired_width(180.0)
                        .hint_text("Tìm nội dung / tiêu đề..."),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut self.app_filter)
                        .desired_width(130.0)
                        .hint_text("Lọc tên app..."),
                );
                if ui.button("Đánh dấu đã đọc").clicked() {
                    self.mark_all_read();
                }
                if ui.button("Xóa lịch sử").clicked() {
                    self.items.clear();
                    wifi_noti::clear_history();
                }
            });

            ui.add_space(6.0);
            let q = self.search.trim().to_ascii_lowercase();
            let af = self.app_filter.trim().to_ascii_lowercase();

            if self.items.is_empty() {
                ui.label("Chưa có thông báo nào. Bấm [Gửi thông báo test] hoặc cấu hình điện thoại gửi vào URL ở trên.");
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("wifi_noti_feed_scroll")
                    .max_height(420.0)
                    .show(ui, |ui| {
                        let mut shown = 0usize;
                        for n in &self.items {
                            if !q.is_empty()
                                && !n.title.to_ascii_lowercase().contains(&q)
                                && !n.text.to_ascii_lowercase().contains(&q)
                                && !n.app.to_ascii_lowercase().contains(&q)
                            {
                                continue;
                            }
                            if !af.is_empty()
                                && !n.app.to_ascii_lowercase().contains(&af)
                                && !n.package.to_ascii_lowercase().contains(&af)
                            {
                                continue;
                            }
                            shown += 1;
                            let accent = if !n.read {
                                Some(colors::ACCENT_CYAN)
                            } else {
                                None
                            };
                            ui_elements::tool_subcard(ui, accent, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui_elements::status_pill(ui, &n.app, colors::ACCENT_BLUE);
                                    if !n.device.is_empty() {
                                        ui_elements::status_pill(ui, &n.device, colors::ACCENT_GREEN);
                                    }
                                    ui.small(&n.received_at);
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.small_button("Sao chép").clicked() {
                                                let full = if n.title.is_empty() {
                                                    n.text.clone()
                                                } else {
                                                    format!("{}: {}", n.title, n.text)
                                                };
                                                ctx.copy_text(full);
                                                self.copied_toast = Some("Đã sao chép nội dung thông báo.".into());
                                            }
                                            if let Some(otp) = wifi_noti::extract_otp_code(&format!(
                                                "{} {}",
                                                n.title, n.text
                                            )) {
                                                if ui
                                                    .small_button(format!("Copy OTP: {otp}"))
                                                    .clicked()
                                                {
                                                    ctx.copy_text(otp.clone());
                                                    self.copied_toast =
                                                        Some(format!("Đã sao chép mã OTP: {otp}"));
                                                }
                                            }
                                        },
                                    );
                                });
                                if !n.title.is_empty() {
                                    ui.label(egui::RichText::new(&n.title).strong());
                                }
                                if !n.text.is_empty() {
                                    ui.label(&n.text);
                                }
                            });
                            ui.add_space(4.0);
                        }
                        if shown == 0 {
                            ui.small("Không có thông báo nào khớp bộ lọc hiện tại.");
                        }
                    });
            }
        });
    }
}
