//! Tab "Tối ưu": Quét tổng thể thiết bị, Dọn rác an toàn và Kiểm tra app rác /
//! theo dõi Xiaomi (MIUI & HyperOS). Mọi thao tác xóa/gỡ đều chạy nền qua
//! kênh sự kiện, có xem trước + xác nhận và ghi audit log.

use std::collections::HashSet;
use std::thread;

use adb_client::hyperos::{self, DebloatStatus, DeepRemovalMode};
use adb_client::toolkit::{
    self, DeviceScanReport, FindingSeverity, JunkCleanResult, JunkKind, JunkScan, PrivacyFixReport,
    ScanTone, XiaomiAuditPackage, XiaomiAuditReport,
};
use crossbeam_channel::{Receiver, Sender, unbounded};
use eframe::egui;

use crate::audit;
use crate::format::format_bytes;
use crate::tabs::OptimizeSubTab;
use crate::theme::colors;
use crate::ui_elements;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AuditFilter {
    Installed,
    Running,
    Tracking,
    Present,
}

impl AuditFilter {
    fn label(self) -> &'static str {
        match self {
            Self::Installed => "Đang cài",
            Self::Running => "Đang chạy",
            Self::Tracking => "Theo dõi & QC",
            Self::Present => "Tất cả trên máy",
        }
    }

    fn matches(self, p: &XiaomiAuditPackage) -> bool {
        match self {
            Self::Installed => p.installed,
            Self::Running => p.running,
            Self::Tracking => p.tracking && p.status != DebloatStatus::NotPresent,
            Self::Present => p.status != DebloatStatus::NotPresent,
        }
    }
}

enum OptEvent {
    ScanDone {
        serial: String,
        result: Result<DeviceScanReport, String>,
    },
    JunkScanDone {
        serial: String,
        result: Result<JunkScan, String>,
    },
    JunkProgress {
        serial: String,
        line: String,
    },
    JunkCleanDone {
        serial: String,
        result: Result<JunkCleanResult, String>,
    },
    AuditDone {
        serial: String,
        result: Result<XiaomiAuditReport, String>,
    },
    PrivacyDone {
        serial: String,
        result: Result<PrivacyFixReport, String>,
    },
    AuditLog {
        serial: String,
        line: String,
    },
    AuditActionDone {
        serial: String,
        kind: &'static str,
        message: String,
        error: bool,
    },
}

pub struct OptimizeDialog {
    adb_bin: String,
    selected_serial: Option<String>,

    // Quét thiết bị
    scan_report: Option<DeviceScanReport>,
    scan_busy: bool,
    scan_status: String,
    scan_error: bool,

    // Dọn rác
    junk_scan: Option<JunkScan>,
    junk_selected: HashSet<JunkKind>,
    junk_scanning: bool,
    junk_cleaning: bool,
    junk_confirm: bool,
    junk_status: String,
    junk_error: bool,
    junk_progress: String,
    junk_result: Option<JunkCleanResult>,

    // Xiaomi Bloat & Theo dõi
    audit_report: Option<XiaomiAuditReport>,
    audit_busy: bool,
    audit_status: String,
    audit_error: bool,
    audit_filter: AuditFilter,
    audit_search: String,
    audit_selected: HashSet<String>,
    audit_confirm_remove: bool,
    audit_mode: DeepRemovalMode,
    audit_log: Vec<String>,
    audit_action_message: Option<(String, bool)>,
    audit_rescan_pending: bool,
    privacy_busy: bool,
    privacy_confirm: bool,
    privacy_message: Option<(String, bool)>,

    tx: Sender<OptEvent>,
    rx: Receiver<OptEvent>,
}

impl Default for OptimizeDialog {
    fn default() -> Self {
        let (tx, rx) = unbounded();
        let mut junk_selected = HashSet::new();
        for k in JunkKind::ALL {
            if k.default_selected() {
                junk_selected.insert(k);
            }
        }
        Self {
            adb_bin: String::new(),
            selected_serial: None,
            scan_report: None,
            scan_busy: false,
            scan_status: String::new(),
            scan_error: false,
            junk_scan: None,
            junk_selected,
            junk_scanning: false,
            junk_cleaning: false,
            junk_confirm: false,
            junk_status: "Chọn 'Quét rác' để xem trước các tệp có thể dọn an toàn.".into(),
            junk_error: false,
            junk_progress: String::new(),
            junk_result: None,
            audit_report: None,
            audit_busy: false,
            audit_status: "Chọn 'Quét Xiaomi' để kiểm tra app rác & theo dõi.".into(),
            audit_error: false,
            audit_filter: AuditFilter::Installed,
            audit_search: String::new(),
            audit_selected: HashSet::new(),
            audit_confirm_remove: false,
            audit_mode: DeepRemovalMode::AutoDeep,
            audit_log: Vec::new(),
            audit_action_message: None,
            audit_rescan_pending: false,
            privacy_busy: false,
            privacy_confirm: false,
            privacy_message: None,
            tx,
            rx,
        }
    }
}

impl OptimizeDialog {
    pub fn sync_adb_path(&mut self, adb: &str) {
        self.adb_bin = adb.trim().to_string();
    }

    pub fn bind_device(&mut self, serial: Option<&str>) {
        if self.selected_serial.as_deref() == serial {
            return;
        }
        self.selected_serial = serial.map(str::to_string);
        self.scan_report = None;
        self.scan_busy = false;
        self.scan_status.clear();
        self.scan_error = false;
        self.junk_scan = None;
        self.junk_scanning = false;
        self.junk_cleaning = false;
        self.junk_confirm = false;
        self.junk_status =
            "Chọn 'Quét rác' để xem trước các tệp có thể dọn an toàn.".into();
        self.junk_error = false;
        self.junk_progress.clear();
        self.junk_result = None;
        self.audit_report = None;
        self.audit_busy = false;
        self.audit_status = "Chọn 'Quét Xiaomi' để kiểm tra app rác & theo dõi.".into();
        self.audit_error = false;
        self.audit_selected.clear();
        self.audit_confirm_remove = false;
        self.audit_log.clear();
        self.audit_action_message = None;
        self.audit_rescan_pending = false;
        self.privacy_busy = false;
        self.privacy_confirm = false;
        self.privacy_message = None;
    }

    pub fn is_busy(&self) -> bool {
        self.scan_busy
            || self.junk_scanning
            || self.junk_cleaning
            || self.audit_busy
            || self.privacy_busy
    }

    fn adb_opt(&self) -> Option<&str> {
        if self.adb_bin.trim().is_empty() {
            None
        } else {
            Some(self.adb_bin.as_str())
        }
    }

    pub fn tick(&mut self) -> bool {
        let mut events = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            events.push(ev);
        }
        let mut changed = false;
        let selected = self.selected_serial.clone();
        for ev in events {
            match ev {
                OptEvent::ScanDone { serial, result } => {
                    if selected.as_deref() != Some(serial.as_str()) {
                        continue;
                    }
                    self.scan_busy = false;
                    changed = true;
                    match result {
                        Ok(report) => {
                            self.scan_status =
                                format!("Đã quét {} lúc {}", report.model, chrono::Local::now().format("%H:%M:%S"));
                            self.scan_error = false;
                            self.scan_report = Some(report);
                        }
                        Err(e) => {
                            self.scan_status = e;
                            self.scan_error = true;
                        }
                    }
                }
                OptEvent::JunkScanDone { serial, result } => {
                    if selected.as_deref() != Some(serial.as_str()) {
                        continue;
                    }
                    self.junk_scanning = false;
                    changed = true;
                    match result {
                        Ok(scan) => {
                            let total: u64 = scan.files.iter().map(|f| f.bytes).sum::<u64>()
                                + scan.system_cache_bytes;
                            let count = scan.files.len();
                            self.junk_status = format!(
                                "Quét xong: {count} tệp · ước tính {} (kể cả cache nội bộ). Chưa xóa gì.",
                                format_bytes(total)
                            );
                            self.junk_error = false;
                            self.junk_result = None;
                            self.junk_confirm = false;
                            self.junk_scan = Some(scan);
                        }
                        Err(e) => {
                            self.junk_status = e;
                            self.junk_error = true;
                        }
                    }
                }
                OptEvent::JunkProgress { serial, line } => {
                    if selected.as_deref() != Some(serial.as_str()) {
                        continue;
                    }
                    self.junk_progress = line;
                    changed = true;
                }
                OptEvent::JunkCleanDone { serial, result } => {
                    if selected.as_deref() != Some(serial.as_str()) {
                        continue;
                    }
                    self.junk_cleaning = false;
                    self.junk_progress.clear();
                    changed = true;
                    self.junk_scan = None;
                    self.junk_confirm = false;
                    match result {
                        Ok(res) => {
                            let msg = format!(
                                "Đã xóa {} tệp rác ({}), bỏ qua {} tệp đã thay đổi, lỗi {}.",
                                res.deleted_files,
                                format_bytes(res.deleted_bytes),
                                res.skipped,
                                res.failed
                            );
                            audit::record(
                                &serial,
                                None,
                                "optimize.junk_clean",
                                "junk",
                                &format!(
                                    "deleted={} bytes={} skipped={} failed={} trim_cache={}",
                                    res.deleted_files,
                                    res.deleted_bytes,
                                    res.skipped,
                                    res.failed,
                                    res.system_cache_trimmed
                                ),
                                res.failed == 0,
                                if res.failed > 0 { "có tệp lỗi" } else { "" },
                            );
                            self.junk_status = msg;
                            self.junk_error = res.failed > 0;
                            self.junk_result = Some(res);
                        }
                        Err(e) => {
                            self.junk_status = e;
                            self.junk_error = true;
                        }
                    }
                }
                OptEvent::AuditDone { serial, result } => {
                    if selected.as_deref() != Some(serial.as_str()) {
                        continue;
                    }
                    self.audit_busy = false;
                    changed = true;
                    match result {
                        Ok(report) => {
                            self.audit_status = format!(
                                "Đã quét {} lúc {}",
                                report.model,
                                chrono::Local::now().format("%H:%M:%S")
                            );
                            self.audit_error = false;
                            // Bỏ chọn các gói không còn khả dụng sau khi quét lại.
                            let selectable: HashSet<&str> = report
                                .packages
                                .iter()
                                .filter(|p| {
                                    (p.installed || p.restorable) && p.protected_reason.is_none()
                                })
                                .map(|p| p.package.as_str())
                                .collect();
                            self.audit_selected.retain(|p| selectable.contains(p.as_str()));
                            self.audit_report = Some(report);
                        }
                        Err(e) => {
                            self.audit_status = e;
                            self.audit_error = true;
                        }
                    }
                }
                OptEvent::PrivacyDone { serial, result } => {
                    if selected.as_deref() != Some(serial.as_str()) {
                        continue;
                    }
                    self.privacy_busy = false;
                    self.privacy_confirm = false;
                    changed = true;
                    match result {
                        Ok(report) => {
                            let ok = report.ok_count();
                            let total = report.steps.len();
                            let failed_labels: Vec<String> = report
                                .steps
                                .iter()
                                .filter(|s| !s.ok)
                                .map(|s| format!("{} ({})", s.label, s.output))
                                .collect();
                            let ok_all = ok == total;
                            let msg = if ok_all {
                                format!("Đã áp dụng {ok}/{total} giá trị cài đặt. Đang quét lại…")
                            } else {
                                format!(
                                    "Áp dụng {ok}/{total} cài đặt. Lỗi: {}",
                                    failed_labels.join("; ")
                                )
                            };
                            audit::record(
                                &serial,
                                None,
                                "optimize.privacy",
                                "settings",
                                &format!("ok={ok}/{total}"),
                                ok_all,
                                &failed_labels.join("; "),
                            );
                            self.privacy_message = Some((msg, !ok_all));
                            self.audit_rescan_pending = true;
                        }
                        Err(e) => {
                            self.privacy_message = Some((e, true));
                        }
                    }
                }
                OptEvent::AuditLog { serial, line } => {
                    if selected.as_deref() != Some(serial.as_str()) {
                        continue;
                    }
                    self.audit_log.push(line);
                    if self.audit_log.len() > 300 {
                        let drop = self.audit_log.len() - 300;
                        self.audit_log.drain(0..drop);
                    }
                    changed = true;
                }
                OptEvent::AuditActionDone {
                    serial,
                    kind,
                    message,
                    error,
                } => {
                    if selected.as_deref() != Some(serial.as_str()) {
                        continue;
                    }
                    self.audit_busy = false;
                    changed = true;
                    self.audit_action_message = Some((message.clone(), error));
                    audit::record(
                        &serial,
                        None,
                        kind,
                        "batch",
                        if error { "completed_with_errors" } else { "completed" },
                        !error,
                        &message,
                    );
                    // Giữ lại selected để người dùng thấy gói nào vừa xử lý; quét lại sẽ lọc.
                    self.audit_confirm_remove = false;
                    self.audit_rescan_pending = true;
                }
            }
        }
        if self.audit_rescan_pending
            && !self.audit_busy
            && !self.privacy_busy
            && !self.junk_scanning
            && !self.junk_cleaning
        {
            if let Some(serial) = self.selected_serial.clone() {
                self.audit_rescan_pending = false;
                self.start_audit_scan(&serial);
                changed = true;
            }
        }
        changed
    }

    fn start_scan(&mut self, serial: &str) {
        self.scan_busy = true;
        self.scan_error = false;
        self.scan_status = format!("Đang quét thiết bị {serial}…");
        let tx = self.tx.clone();
        let adb = self.adb_opt().map(str::to_string);
        let s = serial.to_string();
        thread::spawn(move || {
            let result = toolkit::scan_device(adb.as_deref(), &s);
            let _ = tx.send(OptEvent::ScanDone { serial: s, result });
        });
    }

    fn start_junk_scan(&mut self, serial: &str) {
        self.junk_scanning = true;
        self.junk_error = false;
        self.junk_result = None;
        self.junk_status = format!("Đang quét rác trên {serial} (có thể mất vài giây)…");
        let tx = self.tx.clone();
        let adb = self.adb_opt().map(str::to_string);
        let s = serial.to_string();
        thread::spawn(move || {
            let result = toolkit::scan_junk(adb.as_deref(), &s);
            let _ = tx.send(OptEvent::JunkScanDone { serial: s, result });
        });
    }

    fn start_junk_clean(&mut self, serial: &str) {
        let Some(scan) = self.junk_scan.clone() else {
            return;
        };
        let selected = self.junk_selected.clone();
        self.junk_cleaning = true;
        self.junk_error = false;
        self.junk_progress = "Đang chuẩn bị xóa…".into();
        self.junk_status = format!("Đang dọn rác trên {serial}…");
        let tx = self.tx.clone();
        let adb = self.adb_opt().map(str::to_string);
        let s = serial.to_string();
        thread::spawn(move || {
            let progress_tx = tx.clone();
            let progress_serial = s.clone();
            let result = toolkit::clean_junk(
                adb.as_deref(),
                &s,
                &scan,
                &selected,
                move |line| {
                    let _ = progress_tx.send(OptEvent::JunkProgress {
                        serial: progress_serial.clone(),
                        line,
                    });
                },
            );
            let _ = tx.send(OptEvent::JunkCleanDone { serial: s, result });
        });
    }

    fn start_audit_scan(&mut self, serial: &str) {
        self.audit_busy = true;
        self.audit_error = false;
        self.audit_action_message = None;
        self.audit_status = format!("Đang kiểm tra app rác & theo dõi trên {serial}…");
        let tx = self.tx.clone();
        let adb = self.adb_opt().map(str::to_string);
        let s = serial.to_string();
        thread::spawn(move || {
            let result = toolkit::xiaomi_audit_scan(adb.as_deref(), &s);
            let _ = tx.send(OptEvent::AuditDone { serial: s, result });
        });
    }

    fn start_privacy_fix(&mut self, serial: &str, action: toolkit::XiaomiAction) {
        self.privacy_busy = true;
        self.privacy_message = None;
        let tx = self.tx.clone();
        let adb = self.adb_opt().map(str::to_string);
        let s = serial.to_string();
        thread::spawn(move || {
            let result = toolkit::apply_xiaomi_action(adb.as_deref(), &s,action);
            let _ = tx.send(OptEvent::PrivacyDone { serial: s, result });
        });
    }

    fn start_audit_remove(&mut self, serial: &str, packages: Vec<String>) {
        if packages.is_empty() {
            return;
        }
        self.audit_busy = true;
        self.audit_confirm_remove = false;
        self.audit_action_message = None;
        self.audit_log.clear();
        self.audit_status = format!("Đang gỡ/tắt {} gói trên {serial}…", packages.len());
        let tx = self.tx.clone();
        let adb = self.adb_opt().map(str::to_string);
        let s = serial.to_string();
        let mode = self.audit_mode;
        thread::spawn(move || {
            let backups = hyperos::default_backups_dir();
            let log_tx = tx.clone();
            let log_serial = s.clone();
            let report = hyperos::uninstall_packages(
                adb.as_deref(),
                &s,
                &packages,
                mode,
                &backups,
                move |line| {
                    let _ = log_tx.send(OptEvent::AuditLog {
                        serial: log_serial.clone(),
                        line,
                    });
                },
            );
            let msg = format!(
                "Đã gỡ {} · tắt {} · đóng băng {} · bỏ qua bảo vệ {} · lỗi {}",
                report.uninstalled,
                report.disabled,
                report.frozen,
                report.skipped_protected,
                report.failed
            );
            let _ = tx.send(OptEvent::AuditActionDone {
                serial: s,
                kind: "optimize.xiaomi_remove",
                message: msg,
                error: report.failed > 0,
            });
        });
    }

    fn start_audit_restore(&mut self, serial: &str, packages: Vec<String>) {
        if packages.is_empty() {
            return;
        }
        self.audit_busy = true;
        self.audit_confirm_remove = false;
        self.audit_action_message = None;
        self.audit_log.clear();
        self.audit_status = format!("Đang khôi phục {} gói trên {serial}…", packages.len());
        let tx = self.tx.clone();
        let adb = self.adb_opt().map(str::to_string);
        let s = serial.to_string();
        thread::spawn(move || {
            let backups = hyperos::default_backups_dir();
            let log_tx = tx.clone();
            let log_serial = s.clone();
            let report = hyperos::restore_packages(
                adb.as_deref(),
                &s,
                &packages,
                &backups,
                move |line| {
                    let _ = log_tx.send(OptEvent::AuditLog {
                        serial: log_serial.clone(),
                        line,
                    });
                },
            );
            let msg = format!("Đã khôi phục {} gói · lỗi {}", report.ok, report.fail);
            let _ = tx.send(OptEvent::AuditActionDone {
                serial: s,
                kind: "optimize.xiaomi_restore",
                message: msg,
                error: report.fail > 0,
            });
        });
    }

    pub fn show_in(
        &mut self,
        ui: &mut egui::Ui,
        serial: Option<&str>,
        subtab: OptimizeSubTab,
        icons: &mut super::apps::app_icons::Icons,
    ) {
        if self.selected_serial.as_deref() != serial {
            self.bind_device(serial);
        }
        match subtab {
            OptimizeSubTab::Scan => self.show_scan(ui, serial),
            OptimizeSubTab::Junk => self.show_junk(ui, serial),
            OptimizeSubTab::Xiaomi => self.show_xiaomi(ui, serial,icons),
        }
    }

    // -----------------------------------------------------------------------
    // Quét thiết bị
    // -----------------------------------------------------------------------

    fn show_scan(&mut self, ui: &mut egui::Ui, serial: Option<&str>) {
        ui_elements::tool_card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui_elements::section_header(
                    ui,
                    "Quét tổng thể thiết bị",
                    "Chẩn đoán phần cứng, ROM, pin, bộ nhớ, mạng, bảo mật & tiến trình nền qua ADB",
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    device_pill(ui, serial);
                });
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let can_scan = serial.is_some() && !self.scan_busy;
                if ui
                    .add_enabled_ui(can_scan, |ui| {
                        ui_elements::accent_button(ui, "Quét thiết bị", colors::ACCENT_BLUE)
                    })
                    .inner
                    .clicked()
                {
                    if let Some(s) = serial {
                        self.start_scan(s);
                    }
                }
                if self.scan_busy {
                    ui.spinner();
                    ui.label("Đang thu thập thông số…");
                }
                if !self.scan_status.is_empty() && !self.scan_busy {
                    let color = if self.scan_error {
                        colors::ERROR
                    } else {
                        colors::TEXT_MUTED
                    };
                    ui.label(egui::RichText::new(&self.scan_status).small().color(color));
                }
            });
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(
                    "Chỉ đọc thông tin, không thay đổi thiết bị. Cảnh báo dựa trên bản vá bảo mật, bootloader/root, bộ nhớ, pin, ADB và app theo dõi Xiaomi.",
                )
                .small()
                .color(colors::TEXT_MUTED),
            );
        });

        let Some(report) = &self.scan_report else {
            return;
        };

        ui.add_space(6.0);
        ui_elements::tool_card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let score_color = score_color(report.score);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{}/100", report.score))
                            .size(34.0)
                            .strong()
                            .color(score_color),
                    );
                    ui.label(
                        egui::RichText::new(report.score_label())
                            .small()
                            .strong()
                            .color(score_color),
                    );
                });
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(&report.model)
                            .strong()
                            .color(colors::OFF_WHITE),
                    );
                    ui.label(egui::RichText::new(&report.rom).small().color(colors::TEXT_MUTED));
                    ui.label(
                        egui::RichText::new(format!(
                            "Serial: {}  ·  Theo dõi/QC: {} đã cài · {} đang chạy",
                            report.serial, report.tracking_installed, report.tracking_running
                        ))
                        .small()
                        .color(colors::FOOTER_TEXT),
                    );
                });
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button("Sao chép báo cáo").clicked() {
                    ui.ctx().copy_text(report.to_text());
                    self.scan_status = "Đã sao chép báo cáo vào bộ nhớ tạm.".into();
                    self.scan_error = false;
                }
                if ui.button("Lưu báo cáo .txt").clicked() {
                    let dir = super::advanced_tools::reports_dir();
                    let path = dir.join(format!(
                        "device-scan-{}-{}.txt",
                        audit::sanitize_serial(&report.serial),
                        chrono::Local::now().format("%Y%m%d-%H%M%S")
                    ));
                    let result = std::fs::create_dir_all(&dir)
                        .and_then(|_| std::fs::write(&path, report.to_text()));
                    match result {
                        Ok(_) => {
                            self.scan_status = format!("Đã lưu báo cáo: {}", path.display());
                            self.scan_error = false;
                        }
                        Err(e) => {
                            self.scan_status = format!("Không lưu được báo cáo: {e}");
                            self.scan_error = true;
                        }
                    }
                }
            });
        });

        ui.add_space(6.0);
        ui_elements::tool_card(ui, |ui| {
            ui_elements::section_header(ui, "Cảnh báo & đề xuất", "Ưu tiên xử lý các mục màu đỏ/cam trước.");
            ui.add_space(4.0);
            for f in &report.findings {
                let color = finding_color(f.severity);
                ui_elements::tool_subcard(ui, Some(color), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui_elements::status_pill(ui, f.severity.label(), color);
                        ui.label(
                            egui::RichText::new(&f.title)
                                .strong()
                                .color(colors::OFF_WHITE),
                        );
                    });
                    ui.label(
                        egui::RichText::new(&f.detail)
                            .small()
                            .color(colors::TEXT_MUTED),
                    );
                });
                ui.add_space(4.0);
            }
        });

        for sec in &report.sections {
            ui.add_space(6.0);
            ui_elements::tool_card(ui, |ui| {
                ui.label(
                    egui::RichText::new(&sec.title)
                        .strong()
                        .color(colors::OFF_WHITE),
                );
                ui.add_space(4.0);
                egui::Grid::new(("device_scan_sec", &sec.title))
                    .num_columns(2)
                    .spacing([14.0, 5.0])
                    .striped(true)
                    .show(ui, |ui| {
                        for it in &sec.items {
                            ui.label(
                                egui::RichText::new(&it.label)
                                    .small()
                                    .color(colors::TEXT_MUTED),
                            );
                            let mut resp = ui.label(
                                egui::RichText::new(&it.value).color(tone_color(it.tone)),
                            );
                            if !it.hint.is_empty() {
                                resp = resp.on_hover_text(&it.hint);
                            }
                            let _ = resp;
                            ui.end_row();
                        }
                    });
            });
        }
    }

    // -----------------------------------------------------------------------
    // Dọn rác
    // -----------------------------------------------------------------------

    fn show_junk(&mut self, ui: &mut egui::Ui, serial: Option<&str>) {
        let busy = self.junk_scanning || self.junk_cleaning;
        let mut start_scan = false;

        ui_elements::tool_card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui_elements::section_header(
                    ui,
                    "Dọn rác an toàn",
                    "Quét trước – xem trước – xóa từng tệp có kiểm chứng lại đường dẫn, mtime & kích thước",
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    device_pill(ui, serial);
                });
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let can_scan = serial.is_some() && !busy;
                if ui
                    .add_enabled_ui(can_scan, |ui| {
                        ui_elements::accent_button(ui, "Quét rác", colors::ACCENT_BLUE)
                    })
                    .inner
                    .clicked()
                {
                    start_scan = true;
                }
                if self.junk_scanning {
                    ui.spinner();
                    ui.label("Đang quét cache, thumbnail, log & tệp tạm…");
                }
                if self.junk_cleaning {
                    ui.spinner();
                    ui.label(
                        if self.junk_progress.is_empty() {
                            "Đang dọn rác…"
                        } else {
                            self.junk_progress.as_str()
                        },
                    );
                }
            });
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(
                    "Tham khảo cơ chế quét/xem trước của SD Maid SE & Canta: chỉ xóa cache ngoài, thumbnail, log, tệp tạm và (tùy chọn) APK còn sót. Không đụng ảnh, tin nhắn hay dữ liệu ứng dụng. Không có thùng rác.",
                )
                .small()
                .color(colors::TEXT_MUTED),
            );
            if !self.junk_status.is_empty() {
                ui.add_space(3.0);
                let color = if self.junk_error {
                    colors::ERROR
                } else {
                    colors::TEXT_MUTED
                };
                ui.label(egui::RichText::new(&self.junk_status).small().color(color));
            }
        });
        if start_scan {
            if let Some(s) = serial {
                self.start_junk_scan(s);
            }
        }

        if let Some(res) = &self.junk_result {
            ui.add_space(6.0);
            ui_elements::tool_card(ui, |ui| {
                ui_elements::section_header(ui, "Kết quả dọn rác", "");
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui_elements::status_pill(
                        ui,
                        &format!("Đã xóa {} tệp", res.deleted_files),
                        colors::ACCENT_GREEN,
                    );
                    ui_elements::status_pill(
                        ui,
                        &format!("Giải phóng {}", format_bytes(res.deleted_bytes)),
                        colors::ACCENT_CYAN,
                    );
                    if res.skipped > 0 {
                        ui_elements::status_pill(
                            ui,
                            &format!("Bỏ qua {}", res.skipped),
                            colors::ACCENT_AMBER,
                        );
                    }
                    if res.failed > 0 {
                        ui_elements::status_pill(
                            ui,
                            &format!("Lỗi {}", res.failed),
                            colors::ACCENT_RED,
                        );
                    }
                });
                if !res.system_cache_message.is_empty() {
                    ui.add_space(5.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "Cache nội bộ: {}{}",
                            if res.system_cache_trimmed { "OK — " } else { "Chưa dọn được — " },
                            res.system_cache_message
                        ))
                        .small()
                        .color(if res.system_cache_trimmed {
                            colors::ACCENT_GREEN
                        } else {
                            colors::ERROR
                        }),
                    );
                }
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(
                        "Danh sách quét đã được làm mới trạng thái. Nhấn 'Quét rác' để xem lượng rác còn lại.",
                    )
                    .small()
                    .color(colors::TEXT_MUTED),
                );
            });
        }

        let Some(scan) = &self.junk_scan else {
            return;
        };

        let mut toggles: Vec<(JunkKind, bool)> = Vec::new();
        let mut start_clean = false;

        ui.add_space(6.0);
        ui_elements::tool_card(ui, |ui| {
            ui_elements::section_header(
                ui,
                "Chọn loại rác cần dọn",
                "Bỏ tick loại bạn muốn giữ lại. 'APK cài đặt còn sót' mặc định không chọn.",
            );
            ui.add_space(4.0);
            for kind in JunkKind::ALL {
                let (bytes, count) = scan.kind_stats(kind);
                let mut checked = self.junk_selected.contains(&kind);
                ui.horizontal_wrapped(|ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        if ui.checkbox(&mut checked, "").changed() {
                            toggles.push((kind, checked));
                        }
                    });
                    ui.label(
                        egui::RichText::new(kind.label())
                            .strong()
                            .color(colors::OFF_WHITE),
                    );
                    if kind.caution() {
                        ui_elements::status_pill(ui, "Cân nhắc", colors::ACCENT_AMBER);
                    }
                    if kind == JunkKind::SystemCache {
                        ui.label(
                            egui::RichText::new(format!("~{} ước tính", format_bytes(bytes)))
                                .small()
                                .color(colors::TEXT_MUTED),
                        );
                    } else {
                        ui.label(
                            egui::RichText::new(format!(
                                "{} · {} tệp",
                                format_bytes(bytes),
                                count
                            ))
                            .small()
                            .color(colors::TEXT_MUTED),
                        );
                    }
                });
                ui.label(
                    egui::RichText::new(format!("   {}", kind.detail()))
                        .small()
                        .color(colors::FOOTER_TEXT),
                );
                ui.add_space(4.0);
            }
            let (sel_bytes, sel_files) = scan.selected_totals(&self.junk_selected);
            ui.separator();
            ui.label(
                egui::RichText::new(format!(
                    "Đã chọn: {} tệp · ước tính {}",
                    sel_files,
                    format_bytes(sel_bytes)
                ))
                .strong()
                .color(colors::ACCENT_CYAN),
            );
            if scan.skipped_entries > 0 {
                ui.label(
                    egui::RichText::new(format!(
                        "Đã bỏ qua {} dòng dữ liệu không xác định/không an toàn khi quét.",
                        scan.skipped_entries
                    ))
                    .small()
                    .color(colors::ACCENT_AMBER),
                );
            }
        });

        ui.add_space(6.0);
        ui_elements::tool_card(ui, |ui| {
            ui_elements::section_header(
                ui,
                "Xem trước tệp sẽ xóa",
                "Tệp đã thay đổi, là symlink hoặc không còn tồn tại sẽ tự động bị bỏ qua khi xóa.",
            );
            ui.add_space(4.0);
            if scan.files.is_empty() {
                ui.label(
                    egui::RichText::new("Không tìm thấy tệp rác trong các thư mục đã quét.")
                        .color(colors::TEXT_MUTED),
                );
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("junk_preview_scroll")
                    .max_height(240.0)
                    .auto_shrink([false, true])
                    .show_rows(ui, 20.0, scan.files.len(), |ui, range| {
                        for f in &scan.files[range] {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(format!("{:<12}", short_kind(f.kind)))
                                        .monospace()
                                        .small()
                                        .color(colors::TEXT_MUTED),
                                );
                                ui.label(
                                    egui::RichText::new(format_bytes(f.bytes))
                                        .small()
                                        .color(colors::ACCENT_CYAN),
                                );
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&f.path)
                                            .monospace()
                                            .small()
                                            .color(colors::FOOTER_TEXT),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&f.path);
                            });
                        }
                    });
            }
        });

        ui.add_space(6.0);
        ui_elements::tool_card(ui, |ui| {
            let (sel_bytes, sel_files) = scan.selected_totals(&self.junk_selected);
            let has_system_cache = self.junk_selected.contains(&JunkKind::SystemCache);
            let has_work = sel_files > 0 || has_system_cache;
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(!busy && has_work, |ui| {
                    ui.checkbox(
                        &mut self.junk_confirm,
                        "Tôi xác nhận xóa các tệp rác đã chọn (không có thùng rác)",
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let can_clean = serial.is_some()
                        && !busy
                        && self.junk_confirm
                        && has_work;
                    if ui
                        .add_enabled_ui(can_clean, |ui| {
                            ui_elements::pulsing_cta_button(
                                ui,
                                &format!("Xóa rác đã chọn ({})", format_bytes(sel_bytes)),
                                colors::ACCENT_RED,
                                can_clean,
                            )
                        })
                        .inner
                        .clicked()
                    {
                        start_clean = true;
                    }
                });
            });
            ui.label(
                egui::RichText::new(
                    "Cache nội bộ dùng pm trim-caches (an toàn, giống Cài đặt > Bộ nhớ > Dọn cache). Ứng dụng có thể tải lại dữ liệu khi mở lần sau.",
                )
                .small()
                .color(colors::TEXT_MUTED),
            );
        });

        // Áp dụng thay đổi tick sau khi đã kết thúc borrow `scan`.
        for (kind, on) in toggles {
            if on {
                self.junk_selected.insert(kind);
            } else {
                self.junk_selected.remove(&kind);
            }
        }
        if start_clean {
            if let Some(s) = serial {
                self.start_junk_clean(s);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Xiaomi Bloat & Theo dõi
    // -----------------------------------------------------------------------

    fn show_xiaomi(&mut self, ui: &mut egui::Ui, serial: Option<&str>, icons: &mut super::apps::app_icons::Icons) {
icons.update(ui,serial);
        let busy = self.audit_busy || self.privacy_busy;
        let mut start_scan = false;
        let mut action = None;

        ui_elements::tool_card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui_elements::section_header(
                    ui,
                    "Kiểm tra app rác & theo dõi Xiaomi",
                    "Dựa trên UAD-ng, fadeltd/xiaomi-debloater & ovsky/hyperos-debloater — an toàn, có thể khôi phục",
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    device_pill(ui, serial);
                });
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let can_scan = serial.is_some() && !busy;
                if ui
                    .add_enabled_ui(can_scan, |ui| {
                        ui_elements::accent_button(ui, "Quét Xiaomi", colors::ACCENT_BLUE)
                    })
                    .inner
                    .clicked()
                {
                    start_scan = true;
                }
                if busy {
                    ui.spinner();
                    ui.label("Đang xử lý…");
                }
                if !self.audit_status.is_empty() && !busy {
                    let color = if self.audit_error {
                        colors::ERROR
                    } else {
                        colors::TEXT_MUTED
                    };
                    ui.label(
                        egui::RichText::new(&self.audit_status)
                            .small()
                            .color(color),
                    );
                }
            });
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(
                    "Gói lõi hệ thống (Security, Launcher, Updater, Find Device, Mi Account…) đã bị loại khỏi danh sách và luôn được bảo vệ. Mọi thao tác gỡ chỉ áp dụng cho User 0 và có thể khôi phục bằng nút 'Khôi phục' hoặc tab HyperOS.",
                )
                .small()
                .color(colors::TEXT_MUTED),
            );
            if !self.audit_log.is_empty() {
                ui.add_space(3.0);
                egui::CollapsingHeader::new(format!("Nhật ký thao tác ({})", self.audit_log.len()))
                    .default_open(false)
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("audit_log_scroll")
                            .max_height(150.0)
                            .show(ui, |ui| {
                                for line in self.audit_log.iter().rev().take(80).collect::<Vec<_>>().into_iter().rev() {
                                    ui.label(
                                        egui::RichText::new(line)
                                            .monospace()
                                            .small()
                                            .color(colors::TEXT_MUTED),
                                    );
                                }
                            });
                    });
            }
        });
        if start_scan {
            if let Some(s) = serial {
                self.start_audit_scan(s);
            }
        }

        let Some(report) = &self.audit_report else {
            return;
        };

        // --- Tóm tắt điểm ---
        ui.add_space(6.0);
        ui_elements::tool_card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let sc = score_color(report.score);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{}/100", report.score))
                            .size(30.0)
                            .strong()
                            .color(sc),
                    );
                    ui.label(
                        egui::RichText::new(report.score_label())
                            .small()
                            .strong()
                            .color(sc),
                    );
                });
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(&report.model)
                            .strong()
                            .color(colors::OFF_WHITE),
                    );
                    ui.label(egui::RichText::new(&report.rom).small().color(colors::TEXT_MUTED));
                });
            });
            ui.add_space(5.0);
            ui.horizontal_wrapped(|ui| {
                let tracking_color = if report.running_tracking > 0 {
                    colors::ACCENT_RED
                } else if report.installed_tracking > 0 {
                    colors::ACCENT_AMBER
                } else {
                    colors::ACCENT_GREEN
                };
                ui_elements::status_pill(
                    ui,
                    &format!(
                        "Theo dõi/QC: {} đã cài · {} đang chạy",
                        report.installed_tracking, report.running_tracking
                    ),
                    tracking_color,
                );
                ui_elements::status_pill(
                    ui,
                    &format!("App rác khác đã cài: {}", report.installed_bloat),
                    if report.installed_bloat > 0 {
                        colors::ACCENT_AMBER
                    } else {
                        colors::ACCENT_GREEN
                    },
                );
                ui_elements::status_pill(
                    ui,
                    &format!("Cài đặt riêng tư đáng chú ý: {}", report.risky_settings),
                    if report.risky_settings > 0 {
                        colors::ACCENT_AMBER
                    } else {
                        colors::ACCENT_GREEN
                    },
                );
                if report.removed_or_disabled > 0 {
                    ui_elements::status_pill(
                        ui,
                        &format!("Đã gỡ/tắt có thể khôi phục: {}", report.removed_or_disabled),
                        colors::TEXT_MUTED,
                    );
                }
            });
        });

        ui_elements::tool_card(ui, |ui| {
            ui_elements::section_header(
                ui,
                "Quảng cáo Xiaomi và Chủ đề",
                "Trạng thái của người dùng chính. Gỡ MSA vẫn có thể còn quảng cáo tích hợp trong ứng dụng.",
            );
            ui.horizontal_wrapped(|ui| {
                for (id, name) in [
                    ("com.miui.msa.global", "MSA"),
                    ("com.miui.analytics", "Analytics"),
                    ("com.xiaomi.mipicks", "GetApps"),
                    ("com.xiaomi.glgm", "Game Center"),
                    ("com.android.providers.partnerbookmarks", "Dấu trang đối tác"),
                    ("com.miui.systemAdSolution", "Quảng cáo nội địa"),
                ] {
                    if let Some(pkg) = report.packages.iter().find(|p| p.package == id) {
                        ui_elements::status_pill(
                            ui,
                            &format!("{name} · {}", pkg.status.label()),
                            if pkg.installed {
                                colors::ACCENT_AMBER
                            } else {
                                colors::TEXT_MUTED
                            },
                        );
                    }
                }
            });
            if report.themes_enabled {
                ui.label("Chủ đề → Tài khoản của tôi → Cài đặt → tắt “Hiển thị quảng cáo” và “Kiến nghị cá nhân” nếu có.");
                ui.small(
                    "Giao diện gốc: Tài khoản của tôi → Chủ đề → Mặc định → Áp dụng.",
                );
            }
            ui.separator();
            ui.label(format!(
                "Hiệu ứng  •  Cửa sổ {}   ·   Chuyển màn hình {}   ·   Hoạt ảnh {}",
                report.animation_scales[0], report.animation_scales[1], report.animation_scales[2]
            ));
            ui.add_enabled_ui(!busy && serial.is_some(), |ui| {
                ui.horizontal_wrapped(|ui| {
                    let uploads = report.settings.iter().any(|s|
                        s.namespace == "secure" && s.value == "1"
                        && matches!(s.key.as_str(), "upload_log_pref" | "upload_debug_log_pref")
                    );
                    if uploads && ui.button("Tắt tải nhật ký Xiaomi").clicked() {
                        action = Some(toolkit::XiaomiAction::Diagnostics);
                    }
                    if ui.button("Giảm hiệu ứng 0,5×").clicked() {
                        action = Some(toolkit::XiaomiAction::Fast);
                    }
                    if ui.button("Đặt hiệu ứng 1×").clicked() {
                        action = Some(toolkit::XiaomiAction::Normal);
                    }
                    ui.small("0,5× và 1× chỉ thay đổi thời gian chuyển cảnh.");
                });
            });
        });
        // --- Cài đặt quyền riêng tư ---
        ui.add_space(6.0);
        ui_elements::tool_card(ui, |ui| {
            ui_elements::section_header(
                ui,
                "Cài đặt theo dõi & quyền riêng tư",
                "Đọc từ settings secure/global/system. Có thể tắt nhanh bằng ADB (không cần root, bật lại được trong Cài đặt).",
            );
            ui.add_space(4.0);
            if report.settings.is_empty() {
                ui.label(
                    egui::RichText::new("Không tìm thấy khóa cài đặt theo dõi/quảng cáo nào trên máy này.")
                        .small()
                        .color(colors::TEXT_MUTED),
                );
            } else {
                for s in &report.settings {
                    let uncertain = s.key.contains("personalized") && !matches!(s.value.as_str(), "0" | "1");
                    let color = if s.risky || uncertain {
                        colors::ACCENT_AMBER
                    } else {
                        colors::ACCENT_GREEN
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(format!("{}:{}", s.namespace, s.key))
                                .monospace()
                                .small()
                                .color(colors::OFF_WHITE),
                        );
                        ui_elements::status_pill(
                            ui,
                            if uncertain {"Cần kiểm tra"} else if s.risky { "Nên kiểm tra" } else { "Ổn" },
                            color,
                        );
                        ui.label(
                            egui::RichText::new(format!("= {}", s.value))
                                .monospace()
                                .small()
                                .color(colors::TEXT_MUTED),
                        );
                        ui.label(
                            egui::RichText::new(&s.note)
                                .small()
                                .color(colors::TEXT_MUTED),
                        );
                    });
                }
            }
            ui.add_space(5.0);
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    ui.checkbox(
                        &mut self.privacy_confirm,
                        "Tôi xác nhận tắt Chương trình trải nghiệm, giới hạn theo dõi quảng cáo & quét Wi-Fi/Bluetooth",
                    );
                });
                let can_privacy = serial.is_some() && !busy && self.privacy_confirm;
                if ui
                    .add_enabled_ui(can_privacy, |ui| {
                        ui_elements::accent_button(
                            ui,
                            "Tắt theo dõi & quét nền",
                            colors::ACCENT_GREEN,
                        )
                    })
                    .inner
                    .clicked()
                {
                    action=Some(toolkit::XiaomiAction::Privacy);
                }
            });
            if let Some((msg, err)) = &self.privacy_message {
                ui.add_space(3.0);
                ui.label(
                    egui::RichText::new(msg)
                        .small()
                        .color(if *err { colors::ERROR } else { colors::ACCENT_GREEN }),
                );
            }
        });

        // --- Danh sách gói ---
        let mut filter = self.audit_filter;
        let mut search = self.audit_search.clone();
        let mut mode = self.audit_mode;
        let mut toggles: Vec<(String, bool)> = Vec::new();
        let mut clear_selection = false;
        let mut select_safe: Option<Vec<String>> = None;
        let mut select_tracking: Option<Vec<String>> = None;
        let mut confirm_remove: Option<Vec<String>> = None;
        let mut pending_restore: Option<Vec<String>> = None;
        let mut toggle_confirm = false;
        let mut cancel_confirm = false;

        ui.add_space(6.0);
        ui_elements::tool_card(ui, |ui| {
            ui_elements::section_header(
                ui,
                "Danh sách gói rác / theo dõi",
                "Tick gói để gỡ/tắt (nếu đang cài) hoặc khôi phục (nếu đã gỡ/tắt trước đó).",
            );
            ui.add_space(4.0);
            let filters = [
                (AuditFilter::Installed, AuditFilter::Installed.label()),
                (AuditFilter::Running, AuditFilter::Running.label()),
                (AuditFilter::Tracking, AuditFilter::Tracking.label()),
                (AuditFilter::Present, AuditFilter::Present.label()),
            ];
            ui_elements::sub_tab_pills(ui, &mut filter, &filters);
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Tìm:");
                ui.add(
                    egui::TextEdit::singleline(&mut search)
                        .hint_text("Tên ứng dụng, mã gói, nhóm…")
                        .desired_width(240.0),
                );
                if ui.button("Chọn gói An toàn đang cài").clicked() {
                    select_safe = Some(
                        report
                            .packages
                            .iter()
                            .filter(|p| {
                                p.installed && adb_client::hyperos::app_info(&p.package,true,false).risk == "An toàn" && p.protected_reason.is_none()
                            })
                            .map(|p| p.package.clone())
                            .collect(),
                    );
                }
                if ui.button("Chọn gói Theo dõi đang chạy").clicked() {
                    select_tracking = Some(
                        report
                            .packages
                            .iter()
                            .filter(|p| p.running && p.tracking && p.protected_reason.is_none())
                            .map(|p| p.package.clone())
                            .collect(),
                    );
                }
                if ui.button("Bỏ chọn hết").clicked() {
                    clear_selection = true;
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("Chế độ:").small().color(colors::TEXT_MUTED));
                ui.radio_value(
                    &mut mode,
                    DeepRemovalMode::AutoDeep,
                    "Gỡ sâu tự động (Gỡ → Tắt → Đóng băng)",
                );
                ui.radio_value(
                    &mut mode,
                    DeepRemovalMode::FreezeOnly,
                    "Chỉ Tắt / Đóng băng (an toàn tối đa)",
                );
            });
            ui.add_space(3.0);

            let query = search.trim().to_lowercase();
            let rows: Vec<&XiaomiAuditPackage> = report
                .packages
                .iter()
                .filter(|p| filter.matches(p))
                .filter(|p| {
                    query.is_empty()
                        || p.package.to_ascii_lowercase().contains(&query)
                        || icons
                            .name(&p.package)
                            .is_some_and(|n| n.to_lowercase().contains(&query))
                        || adb_client::hyperos::app_info(&p.package, true, false)
                            .name
                            .is_some_and(|n| n.to_lowercase().contains(&query))
                        || adb_client::hyperos::app_info(&p.package, true, false)
                            .group
                            .to_lowercase()
                            .contains(&query)
                        || p.group.to_lowercase().contains(&query)
                        || p.description.to_lowercase().contains(&query)
                })
                .collect();
            let shown_present = report
                .packages
                .iter()
                .filter(|p| p.status != DebloatStatus::NotPresent)
                .count();
            ui.label(
                egui::RichText::new(format!(
                    "Hiển thị {} / {} gói ({} gói có mặt trên máy, tổng {} preset)",
                    rows.len(),
                    report.packages.len(),
                    shown_present,
                    report.packages.len()
                ))
                .small()
                .color(colors::TEXT_MUTED),
            );
            ui.add_space(3.0);

            if rows.is_empty() {
                ui.label(
                    egui::RichText::new("Không có gói nào khớp bộ lọc / tìm kiếm.")
                        .color(colors::TEXT_MUTED),
                );
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("xiaomi_audit_scroll")
                    .max_height(360.0)
                    .auto_shrink([false, true])
                    .show_rows(ui, 52., rows.len(), |ui, range| {
                        for i in range {
                            let p = rows[i];
                            ui.push_id(&p.package, |ui| {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(ui.available_width(), 52.),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        let selectable = (p.installed || p.restorable)
                                            && p.protected_reason.is_none();
                                        let mut checked = self.audit_selected.contains(&p.package);
                                        if ui
                                            .add_enabled(
                                                selectable && !busy,
                                                egui::Checkbox::without_text(&mut checked),
                                            )
                                            .changed()
                                        {
                                            toggles.push((p.package.clone(), checked));
                                        }
                                        let info = adb_client::hyperos::app_info(
                                            &p.package,
                                            true,
                                            p.protected_reason.is_some(),
                                        );
                                        let status = if p.running {
                                            "Đang chạy"
                                        } else if p.installed {
                                            "Đã cài"
                                        } else {
                                            p.status.label()
                                        };
                                        super::apps::PackageLine {
                                            id: &p.package,
                                            info,
                                            status,
                                            color: status_color(p.status),
                                            reason: p.protected_reason.as_deref(),
                                        }
                                        .draw(ui, icons);
                                    },
                                );
                            });
                        }
                    });
            }

            // Tổng hợp lựa chọn
            let mut to_remove: Vec<String> = Vec::new();
            let mut to_restore: Vec<String> = Vec::new();
            for p in &report.packages {
                if !self.audit_selected.contains(&p.package) || p.protected_reason.is_some() {
                    continue;
                }
                if p.installed {
                    to_remove.push(p.package.clone());
                } else if p.restorable {
                    to_restore.push(p.package.clone());
                }
            }
            ui.add_space(5.0);
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "Đã chọn: {} gói đang cài (gỡ/tắt) · {} gói đã gỡ/tắt (khôi phục)",
                        to_remove.len(),
                        to_restore.len()
                    ))
                    .strong()
                    .color(colors::ACCENT_CYAN),
                );
                if ui
                    .add_enabled_ui(
                        !to_remove.is_empty() && !busy && serial.is_some(),
                        |ui| {
                            ui_elements::accent_button(
                                ui,
                                &format!("Gỡ / Tắt mục đã chọn ({})", to_remove.len()),
                                colors::ACCENT_RED,
                            )
                        },
                    )
                    .inner
                    .clicked()
                {
                    toggle_confirm = true;
                }
                if ui
                    .add_enabled_ui(
                        !to_restore.is_empty() && !busy && serial.is_some(),
                        |ui| {
                            ui_elements::accent_button(
                                ui,
                                &format!("Khôi phục mục đã chọn ({})", to_restore.len()),
                                colors::ACCENT_GREEN,
                            )
                        },
                    )
                    .inner
                    .clicked()
                {
                    pending_restore = Some(to_restore.clone());
                }
            });

            if self.audit_confirm_remove && !to_remove.is_empty() {
                ui.add_space(5.0);
                ui_elements::tool_subcard(ui, Some(colors::ACCENT_RED), |ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "Xác nhận xử lý {} gói đang cài theo chế độ: {}",
                            to_remove.len(),
                            mode.label()
                        ))
                        .strong()
                        .color(colors::ACCENT_RED),
                    );
                    ui.label(
                        egui::RichText::new(
                            "Gói sẽ bị gỡ cho User 0 (hoặc tắt/đóng băng nếu hệ thống chặn). Có thể khôi phục lại bằng nút 'Khôi phục' hoặc tab HyperOS. Không có thao tác nào đụng gói lõi hệ thống.",
                        )
                        .small()
                        .color(colors::TEXT_MUTED),
                    );
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled_ui(!busy, |ui| {
                                ui_elements::accent_button(
                                    ui,
                                    "Xác nhận gỡ / tắt",
                                    colors::ACCENT_RED,
                                )
                            })
                            .inner
                            .clicked()
                        {
                            confirm_remove = Some(to_remove.clone());
                        }
                        if ui.button("Hủy").clicked() {
                            cancel_confirm = true;
                        }
                    });
                });
            }
            if let Some((msg, err)) = &self.audit_action_message {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(msg)
                        .small()
                        .color(if *err { colors::ERROR } else { colors::ACCENT_GREEN }),
                );
            }
        });

        self.audit_filter = filter;
        self.audit_search = search;
        self.audit_mode = mode;
        if toggle_confirm {
            self.audit_confirm_remove = true;
        }
        if cancel_confirm {
            self.audit_confirm_remove = false;
        }
        for (pkg, on) in toggles {
            if on {
                self.audit_selected.insert(pkg);
            } else {
                self.audit_selected.remove(&pkg);
            }
        }
        if clear_selection {
            self.audit_selected.clear();
            self.audit_confirm_remove = false;
        }
        if let Some(pkgs) = select_safe {
            self.audit_selected.extend(pkgs);
        }
        if let Some(pkgs) = select_tracking {
            self.audit_selected.extend(pkgs);
        }
        if let Some(pkgs) = confirm_remove {
            if let Some(s) = serial {
                self.start_audit_remove(s, pkgs);
            }
        }
        if let Some(pkgs) = pending_restore {
            if let Some(s) = serial {
                self.start_audit_restore(s, pkgs);
            }
        }
        if let Some(action) = action {
            if let Some(s) = serial {
                self.start_privacy_fix(s, action);
            }
        }
    }
}

// ===========================================================================
// Helpers UI
// ===========================================================================

fn device_pill(ui: &mut egui::Ui, serial: Option<&str>) {
    if let Some(s) = serial {
        ui_elements::status_pill(ui, &format!("● {s}"), colors::ACCENT_GREEN);
    } else {
        ui_elements::status_pill(ui, "○ Chưa chọn thiết bị", colors::ACCENT_AMBER);
    }
}

fn score_color(score: u32) -> egui::Color32 {
    if score >= 85 {
        colors::ACCENT_GREEN
    } else if score >= 65 {
        colors::ACCENT_AMBER
    } else {
        colors::ACCENT_RED
    }
}

fn tone_color(tone: ScanTone) -> egui::Color32 {
    match tone {
        ScanTone::Good => colors::ACCENT_GREEN,
        ScanTone::Info => colors::OFF_WHITE,
        ScanTone::Warn => colors::ACCENT_AMBER,
        ScanTone::Bad => colors::ACCENT_RED,
        ScanTone::Muted => colors::TEXT_MUTED,
    }
}

fn finding_color(sev: FindingSeverity) -> egui::Color32 {
    match sev {
        FindingSeverity::Good => colors::ACCENT_GREEN,
        FindingSeverity::Info => colors::ACCENT_CYAN,
        FindingSeverity::Warn => colors::ACCENT_AMBER,
        FindingSeverity::Critical => colors::ACCENT_RED,
    }
}

fn short_kind(kind: JunkKind) -> &'static str {
    match kind {
        JunkKind::AppCache => "APP CACHE",
        JunkKind::Thumbnails => "THUMBNAIL",
        JunkKind::Logs => "LOG",
        JunkKind::Temp => "TEMP",
        JunkKind::SystemCache => "TRIM",
        JunkKind::ApkLeftovers => "APK",
    }
}

fn status_color(s: DebloatStatus) -> egui::Color32 {
    match s {
        DebloatStatus::Installed => colors::ACCENT_GREEN,
        DebloatStatus::DisabledUser0 | DebloatStatus::SuspendedUser0 => colors::ACCENT_AMBER,
        DebloatStatus::RemovedUser0 => colors::TEXT_MUTED,
        DebloatStatus::NotPresent => colors::PLACEHOLDER_TEXT,
    }
}
