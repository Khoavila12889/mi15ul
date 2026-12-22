//! UI card for checking, downloading, verifying, installing, and rolling back OTA updates.
use crate::theme::colors;
use crate::ui_elements;
use crate::updater::{
    self, DownloadProgress, OtaConfig, UpdateInfo,
};
use crossbeam_channel::Receiver;
use eframe::egui;
use std::time::Duration;

enum WorkerEvent {
    CheckDone(Result<Option<UpdateInfo>, String>),
    DownloadDone(Result<std::path::PathBuf, String>),
}

pub struct OtaPanel {
    config: OtaConfig,
    draft: OtaConfig,
    available: Option<UpdateInfo>,
    status: String,
    status_ok: bool,
    worker: Option<Receiver<WorkerEvent>>,
    progress_rx: Option<Receiver<DownloadProgress>>,
    progress: Option<DownloadProgress>,
    checking: bool,
    downloading: bool,
    startup_checked: bool,
    show_config: bool,
    config_msg: Option<String>,
}

impl Default for OtaPanel {
    fn default() -> Self {
        let config = updater::load_config();
        let draft = config.clone();
        Self {
            config,
            draft,
            available: None,
            status: format!("Phiên bản hiện tại: v{}", updater::CURRENT_VERSION),
            status_ok: true,
            worker: None,
            progress_rx: None,
            progress: None,
            checking: false,
            downloading: false,
            startup_checked: false,
            show_config: false,
            config_msg: None,
        }
    }
}

impl OtaPanel {
    /// Returns the newly available version string if an update was detected.
    pub fn available_version(&self) -> Option<&str> {
        self.available.as_ref().map(|u| u.version.as_str())
    }

    /// Background polling called every frame from `TerminalApp::update`.
    pub fn tick(&mut self, ctx: &egui::Context) {
        if !self.startup_checked {
            self.startup_checked = true;
            if self.config.auto_check {
                self.start_check(true);
            }
        }
        if let Some(rx) = &self.progress_rx {
            if let Some(p) = rx.try_iter().last() {
                self.progress = Some(p);
                ctx.request_repaint_after(Duration::from_millis(80));
            }
        }
        if let Some(rx) = &self.worker {
            match rx.try_recv() {
                Ok(WorkerEvent::CheckDone(Ok(Some(info)))) => {
                    self.worker = None;
                    self.checking = false;
                    self.status_ok = true;
                    self.status = format!(
                        "Có bản cập nhật mới: v{} (hiện tại v{}).",
                        info.version,
                        updater::CURRENT_VERSION
                    );
                    self.available = Some(info);
                }
                Ok(WorkerEvent::CheckDone(Ok(None))) => {
                    self.worker = None;
                    self.checking = false;
                    self.available = None;
                    self.status_ok = true;
                    self.status = format!("Không tìm thấy bản mới hơn v{}.", updater::CURRENT_VERSION);
                }
                Ok(WorkerEvent::CheckDone(Err(e))) => {
                    self.worker = None;
                    self.checking = false;
                    self.status_ok = false;
                    self.status = e;
                }
                Ok(WorkerEvent::DownloadDone(Ok(path))) => {
                    self.worker = None;
                    self.progress_rx = None;
                    self.downloading = false;
                    self.progress = Some(DownloadProgress::Installing);
                    match updater::schedule_replace_and_restart(&path) {
                        Ok(()) => {
                            self.status_ok = true;
                            self.status = "Đã xác thực SHA-256. Đang khởi động lại ứng dụng…".into();
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        Err(e) => {
                            self.progress = None;
                            self.status_ok = false;
                            self.status = e;
                        }
                    }
                }
                Ok(WorkerEvent::DownloadDone(Err(e))) => {
                    self.worker = None;
                    self.progress_rx = None;
                    self.downloading = false;
                    self.progress = None;
                    self.status_ok = false;
                    self.status = e;
                }
                Err(crossbeam_channel::TryRecvError::Disconnected) => {
                    self.worker = None;
                    self.progress_rx = None;
                    self.checking = false;
                    self.downloading = false;
                    self.status_ok = false;
                    self.status = "Tác vụ OTA bị ngắt.".into();
                }
                Err(crossbeam_channel::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(150));
                }
            }
        }
    }

    pub fn start_check(&mut self, silent: bool) {
        if self.worker.is_some() {
            return;
        }
        let cfg = self.config.clone();
        let (tx, rx) = crossbeam_channel::bounded(1);
        self.worker = Some(rx);
        self.checking = true;
        if !silent {
            self.status_ok = true;
            self.status = "Đang kiểm tra bản cập nhật…".into();
        }
        std::thread::spawn(move || {
            let _ = tx.send(WorkerEvent::CheckDone(updater::check_for_update(&cfg)));
        });
    }

    fn start_download(&mut self, info: UpdateInfo) {
        if self.worker.is_some() {
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        let (ptx, prx) = crossbeam_channel::unbounded();
        self.worker = Some(rx);
        self.progress_rx = Some(prx);
        self.progress = Some(DownloadProgress::Bytes {
            done: 0,
            total: info.size_bytes,
        });
        self.downloading = true;
        self.status_ok = true;
        self.status = format!("Đang tải v{}…", info.version);
        std::thread::spawn(move || {
            let res = updater::download_and_verify(&info, |p| {
                let _ = ptx.send(p);
            });
            let _ = tx.send(WorkerEvent::DownloadDone(res));
        });
    }

    pub fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let busy = self.worker.is_some();
        ui_elements::tool_card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui_elements::section_header(
                    ui,
                    "Cập nhật Android Dashboard",
                    "Tải bản dựng mới qua HTTPS, kiểm tra SHA-256, tự thay thế và khởi động lại.",
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui_elements::status_pill(
                        ui,
                        &format!("v{}", updater::CURRENT_VERSION),
                        if self.available.is_some() {
                            colors::ACCENT_AMBER
                        } else {
                            colors::ACCENT_GREEN
                        },
                    );
                });
            });
            ui.add_space(4.0);

            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!busy, egui::Button::new("↻ Kiểm tra cập nhật"))
                    .clicked()
                {
                    self.start_check(false);
                }
                if let Some(info) = self.available.clone() {
                    let label = format!("⬆ Tải & cài đặt v{}", info.version);
                    if ui
                        .add_enabled_ui(!busy, |ui| {
                            ui_elements::accent_button(ui, &label, colors::ACCENT_GREEN)
                        })
                        .inner
                        .clicked()
                    {
                        self.start_download(info.clone());
                    }
                    if !info.html_url.is_empty() {
                        ui.hyperlink_to("Xem ghi chú trên GitHub", &info.html_url);
                    }
                }
                if updater::has_rollback_backup()
                    && ui
                        .add_enabled(!busy, egui::Button::new("⟲ Khôi phục bản trước (.bak)"))
                        .clicked()
                {
                    match updater::rollback_and_restart() {
                        Ok(()) => {
                            self.status_ok = true;
                            self.status = "Đang khôi phục bản trước và khởi động lại…".into();
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        Err(e) => {
                            self.status_ok = false;
                            self.status = e;
                        }
                    }
                }
                if ui
                    .small_button(if self.show_config {
                        "Ẩn cấu hình"
                    } else {
                        "Cấu hình nguồn OTA"
                    })
                    .clicked()
                {
                    self.show_config = !self.show_config;
                }
                if busy {
                    ui.spinner();
                }
            });

            if let Some(prog) = &self.progress {
                ui.add_space(4.0);
                match prog {
                    DownloadProgress::Bytes { done, total } => {
                        let mb_done = *done as f64 / 1_048_576.0;
                        let (frac, text) = if let Some(t) = total {
                            let f = if *t > 0 {
                                (*done as f32 / *t as f32).clamp(0.0, 1.0)
                            } else {
                                0.0
                            };
                            (f, format!("{mb_done:.1} / {:.1} MB", *t as f64 / 1_048_576.0))
                        } else {
                            (0.0, format!("{mb_done:.1} MB"))
                        };
                        ui.add(egui::ProgressBar::new(frac).text(text).show_percentage());
                    }
                    DownloadProgress::Verifying => {
                        ui.label("Đang xác thực mã SHA-256…");
                    }
                    DownloadProgress::Installing => {
                        ui.label("Đang cài đặt và khởi động lại…");
                    }
                }
            }

            if !self.status.is_empty() {
                ui.add_space(3.0);
                let color = if self.status_ok {
                    colors::LOG_INFO
                } else {
                    colors::LOG_WARNING
                };
                ui.label(egui::RichText::new(&self.status).small().color(color));
            }

            if let Some(info) = &self.available {
                if !info.notes.is_empty() {
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .id_salt("ota_release_notes")
                        .max_height(100.0)
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(&info.notes)
                                    .small()
                                    .color(colors::FOOTER_TEXT),
                            );
                        });
                }
            }

            if self.show_config {
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(4.0);
                egui::Grid::new("ota_config_grid")
                    .num_columns(2)
                    .spacing([8.0, 4.0])
                    .show(ui, |ui| {
                        ui.label("Kho GitHub (owner/repo):");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.draft.repo)
                                .desired_width(280.0)
                                .hint_text(updater::DEFAULT_REPO),
                        );
                        ui.end_row();
                        ui.label("URL manifest JSON (tùy chọn):");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.draft.manifest_url)
                                .desired_width(280.0)
                                .hint_text("https://.../latest.json (để trống = dùng GitHub)"),
                        );
                        ui.end_row();
                        ui.label("");
                        ui.checkbox(&mut self.draft.auto_check, "Tự kiểm tra khi mở ứng dụng");
                        ui.end_row();
                        ui.label("");
                        ui.checkbox(&mut self.draft.include_prerelease, "Gồm bản pre-release");
                        ui.end_row();
                    });
                ui.horizontal(|ui| {
                    if ui.button("Lưu cấu hình OTA").clicked() {
                        match updater::save_config(&self.draft) {
                            Ok(()) => {
                                self.config = self.draft.clone();
                                self.config_msg = Some("Đã lưu cấu hình OTA.".into());
                            }
                            Err(e) => self.config_msg = Some(format!("Lỗi lưu cấu hình: {e}")),
                        }
                    }
                    if let Some(msg) = &self.config_msg {
                        ui.small(msg);
                    }
                });
            }
        });
    }
}
