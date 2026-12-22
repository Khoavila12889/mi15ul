//! App cleanup dialog: list installed packages, select junk apps, and remove
//! them for the primary user. System packages are restored with a single click.

use std::collections::HashSet;
use std::thread;

use adb_client::apps::UninstallOutcome;
use crossbeam_channel::{Receiver, unbounded};
use eframe::egui;

use crate::audit;
use crate::format::format_bytes_mb;
use crate::i18n;
use crate::metrics::PackageStorageState;
use crate::theme::{self, colors};
use crate::ui_elements;

/// Packages that must never be offered for removal: removing them can brick
/// the UI, telephony, permissions, or the default launcher.
const PROTECTED_PACKAGES: &[&str] = &[
    "android",
    "com.android.systemui",
    "com.android.settings",
    "com.android.phone",
    "com.android.shell",
    "com.android.packageinstaller",
    "com.google.android.packageinstaller",
    "com.android.permissioncontroller",
    "com.google.android.permissioncontroller",
    "com.android.providers.settings",
    "com.android.providers.telephony",
    "com.android.providers.contacts",
    "com.android.providers.media",
    "com.android.providers.media.module",
    "com.android.providers.downloads",
    "com.android.server.telecom",
    "com.android.incallui",
    "com.android.dialer",
    "com.google.android.dialer",
    "com.android.contacts",
    "com.google.android.contacts",
    "com.android.mms.service",
    "com.android.messaging",
    "com.google.android.apps.messaging",
    "com.android.bluetooth",
    "com.android.networkstack",
    "com.google.android.networkstack",
    "com.android.networkstack.tethering",
    "com.android.externalstorage",
    "com.android.documentsui",
    "com.google.android.documentsui",
    "com.android.keychain",
    "com.android.certinstaller",
    "com.android.webview",
    "com.google.android.webview",
    "com.google.android.gms",
    "com.google.android.gsf",
    "com.android.vending",
    "com.miui.home",
    "com.miui.securitycenter",
    "com.google.android.apps.nexuslauncher",
    "com.android.launcher3",
    "com.sec.android.app.launcher",
    "com.oplus.launcher",
    "com.oneplus.launcher",
    "com.vivo.launcher",
    "com.bbk.launcher2",
    "com.huawei.android.launcher",
    "com.transsion.XOSLauncher",
];

const LIST_HEIGHT: f32 = 330.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PackageAction {
    Uninstall,
    Restore,
}

impl PackageAction {
    fn verb(self) -> &'static str {
        match self {
            PackageAction::Uninstall => i18n::t("cleanup.verb_uninstall"),
            PackageAction::Restore => i18n::t("cleanup.verb_restore"),
        }
    }
}

enum CleanupEvent {
    ProtectedLoaded(String, Vec<String>),
    Done {
        action: PackageAction,
        package: String,
        result: Result<Option<UninstallOutcome>, String>,
    },
    Finished {
        action: PackageAction,
        succeeded: usize,
        failed: usize,
    },
}

struct Status {
    text: String,
    error: bool,
}

struct Row {
    package: String,
    system: bool,
    size: Option<u64>,
    protected: bool,
}

#[path = "app_icons.rs"]
pub(crate) mod app_icons;
use adb_client::hyperos::{AppInfo, app_info};
#[derive(PartialEq, Copy, Clone)]
enum Filter {
    All,
    User,
    System,
    Ads,
    Core,
}

pub(crate) struct PackageLine<'a> {
    pub id: &'a str,
    pub info: AppInfo,
    pub status: &'a str,
    pub color: egui::Color32,
    pub reason: Option<&'a str>,
}
impl PackageLine<'_> {
    pub fn draw(self, ui: &mut egui::Ui, icons: &mut app_icons::Icons) {
        let Self {
            id,
            info,
            status,
            color,
            reason,
        } = self;
        let title = icons
            .name(id)
            .filter(|name| *name != id)
            .or(info.name)
            .unwrap_or_else(|| id.rsplit('.').next().unwrap_or(id))
            .to_owned();
        icons.draw(ui, id, info.group, &title);
        let width = ui.available_width().max(1.);
        let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 46.), egui::Sense::hover());
        let p = ui.painter_at(rect);
        let risk_color = match info.risk {
            "An toàn" => colors::ACCENT_GREEN,
            "Bảo vệ" | "Nên giữ" => colors::ACCENT_RED,
            _ => colors::ACCENT_AMBER,
        };
        let group_color = if info.tracking {
            colors::ACCENT_AMBER
        } else {
            colors::ACCENT_CYAN
        };
        let mut right = rect.right();
        let tight = width < 450.;
        let group = match info.group {
            "Hệ thống" if tight => "HT",
            "Người dùng" if tight => "Cá nhân",
            "Bloatware" if tight => "Cài sẵn",
            "Dịch vụ Trung Quốc" if tight => "DV TQ",
            "Dịch vụ Xiaomi" if tight => "Xiaomi",
            "Bàn phím & Tiện ích" if tight => "Tiện ích",
            "Quảng cáo/Theo dõi" if tight => "QC",
            "Tài nguyên" if tight => "RRO",
            _ => info.group,
        };
        let badge_font = egui::FontId::proportional(if tight { 11. } else { 12. });
        let short_status = if tight {
            status.split(" · ").next().unwrap_or(status)
        } else {
            status
        };
        let risk = if tight && info.risk == "Chưa đánh giá" {
            "Chưa rõ"
        } else {
            info.risk
        };
        for (text, tint) in [
            (short_status, color),
            (risk, risk_color),
            (group, group_color),
        ] {
            let galley = p.layout_no_wrap(text.to_owned(), badge_font.clone(), tint);
            let w = galley.size().x + 12.;
            if right - w < rect.left() + 54. {
                continue;
            }
            let badge = egui::Rect::from_min_size(
                egui::pos2(right - w, rect.top() + 1.),
                egui::vec2(w, 20.),
            );
            p.rect_filled(badge, 6., tint.linear_multiply(0.14));
            p.galley(badge.center() - galley.size() * 0.5, galley, tint);
            right -= w + 5.;
        }
        let detail = match info.group {
            "Bloatware" => format!(
                "{id}  •  [Bloatware] Cài sẵn, có thể không cần dùng. {}",
                info.description
            ),
            "Tài nguyên" => format!("{id}  •  [Tài nguyên] Nên giữ nguyên. {}", info.description),
            _ => format!("{id}  •  [{}] {}", info.group, info.description),
        };
        let hover = format!("{title} · {} · {status}\n{detail}", info.risk);
        response.on_hover_text(if let Some(reason) = reason {
            format!("{hover}\n{reason}")
        } else {
            hover
        });
        for (text, y, size, w, tint) in [
            (
                title,
                1.,
                15.,
                right - rect.left(),
                ui.visuals().strong_text_color(),
            ),
            (detail, 25., 13., width, ui.visuals().text_color()),
        ] {
            let mut job = egui::text::LayoutJob::simple_singleline(
                text,
                egui::FontId::proportional(size),
                tint,
            );
            job.wrap.max_width = w.max(1.);
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
            p.galley(rect.left_top() + egui::vec2(0., y), p.layout_job(job), tint);
        }
    }
}
pub struct AppCleanup {
    search: String,
    filter: Filter,
    pub(crate) icons: app_icons::Icons,
    selected: HashSet<String>,
    /// Active IME and launcher detected from the bound device.
    active_protected: HashSet<String>,
    protected_serial: Option<String>,
    protected_rx: Option<Receiver<CleanupEvent>>,
    /// Removed during this session; hidden from the list until rescanned.
    hidden: HashSet<String>,
    /// Removed/disabled/suspended packages that can be restored in this session.
    removed: Vec<(String, UninstallOutcome)>,
    /// Packages awaiting confirmation.
    pending: Option<Vec<String>>,
    /// System packages in the pending batch; only these (plus disabled/suspended) can be restored.
    pending_system: HashSet<String>,
    status: Option<Status>,
    busy: bool,
    rx: Option<Receiver<CleanupEvent>>,
}

impl Default for AppCleanup {
    fn default() -> Self {
        Self {
            search: String::new(),
            filter: Filter::All,
            icons: Default::default(),
            selected: HashSet::new(),
            active_protected: HashSet::new(),
            protected_serial: None,
            protected_rx: None,
            hidden: HashSet::new(),
            removed: Vec::new(),
            pending: None,
            pending_system: HashSet::new(),
            status: None,
            busy: false,
            rx: None,
        }
    }
}

impl AppCleanup {
    /// Prepares the tab view, keeping the current search and selection
    /// but dropping any stale pending confirmation.
    pub fn open(&mut self) {
        self.pending = None;
        self.pending_system.clear();
    }

    /// Drops all state, e.g. when the selected device changes.
    pub fn reset(&mut self) {
        let rx = self.rx.take();
        drop(rx);
        let prx = self.protected_rx.take();
        drop(prx);
        *self = Self::default();
    }

    /// Applies worker results. Returns true when the UI needs a repaint.
    pub fn tick(&mut self) -> bool {
        let mut events = Vec::new();
        if let Some(rx) = self.rx.as_ref() {
            while let Ok(event) = rx.try_recv() {
                events.push(event);
            }
        }
        if let Some(prx) = self.protected_rx.as_ref() {
            while let Ok(event) = prx.try_recv() {
                events.push(event);
            }
        }
        if events.is_empty() {
            return false;
        }

        for event in events {
            match event {
                CleanupEvent::ProtectedLoaded(serial, pkgs) => {
                    self.protected_rx = None;
                    if self.protected_serial.as_deref() == Some(serial.as_str()) {
                        for p in &pkgs {
                            self.selected.remove(p);
                        }
                        self.active_protected = pkgs.into_iter().collect();
                    }
                }
                CleanupEvent::Done {
                    action,
                    package,
                    result,
                } => match result {
                    Ok(outcome_opt) => {
                        if action == PackageAction::Uninstall {
                            let outcome = outcome_opt.unwrap_or(UninstallOutcome::Uninstalled);
                            self.hidden.insert(package.clone());
                            self.selected.remove(&package);
                            let restorable = outcome != UninstallOutcome::Uninstalled
                                || self.pending_system.contains(&package);
                            if restorable && !self.removed.iter().any(|(name, _)| name == &package)
                            {
                                self.removed.push((package, outcome));
                            }
                        } else {
                            self.hidden.remove(&package);
                            self.removed.retain(|(name, _)| name != &package);
                        }
                    }
                    Err(message) => {
                        self.status = Some(Status {
                            text: message,
                            error: true,
                        });
                    }
                },
                CleanupEvent::Finished {
                    action,
                    succeeded,
                    failed,
                } => {
                    self.busy = false;
                    self.rx = None;
                    let ok_s = succeeded.to_string();
                    let fail_s = failed.to_string();
                    self.status = Some(Status {
                        text: if failed == 0 {
                            i18n::tf(
                                "cleanup.result_ok",
                                &[("verb", action.verb()), ("ok", &ok_s)],
                            )
                        } else {
                            i18n::tf(
                                "cleanup.result_fail",
                                &[("verb", action.verb()), ("ok", &ok_s), ("fail", &fail_s)],
                            )
                        },
                        error: failed > 0,
                    });
                    if action == PackageAction::Uninstall {
                        self.pending = None;
                        self.pending_system.clear();
                    }
                }
            }
        }
        true
    }

    /// Renders the cleanup UI inside the Apps tab.
    pub fn show_in(
        &mut self,
        ui: &mut egui::Ui,
        serial: Option<&str>,
        storage: &PackageStorageState,
    ) {
        if let Some(s) = serial {
            if self.protected_serial.as_deref() != Some(s) {
                self.protected_serial = Some(s.to_string());
                self.active_protected.clear();
                let (tx, rx) = unbounded();
                self.protected_rx = Some(rx);
                let serial_owned = s.to_string();
                thread::spawn(move || {
                    let pkgs = adb_client::apps::query_active_protected_packages(&serial_owned);
                    let _ = tx.send(CleanupEvent::ProtectedLoaded(serial_owned, pkgs));
                });
            }
        }

        ui_elements::tool_card(ui, |ui| {
            ui_elements::section_header(ui, i18n::t("cleanup.title"), "");
            ui.add_space(4.0);
            if self.pending.is_some() {
                self.show_confirmation(ui, serial, storage);
            } else {
                self.show_list(ui, serial, storage);
            }
        });
    }

    fn show_list(
        &mut self,
        ui: &mut egui::Ui,
        serial: Option<&str>,
        storage: &PackageStorageState,
    ) {
        if let Some(serial) = serial {
            ui.label(
                egui::RichText::new(i18n::tf("cleanup.device", &[("serial", serial)]))
                    .small()
                    .color(colors::FOOTER_TEXT),
            );
        }

        ui.add_space(theme::ITEM_SPACING_Y);
        self.icons.update(ui, serial);
        let old = (self.filter, self.search.clone());
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Tìm tên ứng dụng hoặc mã gói")
                    .desired_width(265.),
            );
            if ui.button("Đặt lại").clicked() {
                self.search.clear();
                self.filter = Filter::All;
            }
            if ui.button(i18n::t("cleanup.clear_selection")).clicked() {
                self.selected.clear();
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (f, t) in [
                (Filter::All, "Tất cả"),
                (Filter::User, "Người dùng"),
                (Filter::System, "Hệ thống"),
                (Filter::Ads, "Quảng cáo/Theo dõi"),
                (Filter::Core, "Được bảo vệ"),
            ] {
                ui.selectable_value(&mut self.filter, f, t);
            }
        });
        if self.filter == Filter::Ads {
            ui.small("Phân loại quảng cáo và theo dõi theo danh mục mã gói, không quét quảng cáo bên trong ứng dụng.");
        }
        let rows = self.visible_rows(storage);
        let changed = old.0 != self.filter || old.1 != self.search;
        self.selected
            .retain(|id| rows.iter().any(|r| !r.protected && r.package == *id));
        if rows.is_empty() {
            ui.label(if storage.packages.is_empty() {
                i18n::t("cleanup.waiting_scan")
            } else {
                i18n::t("cleanup.no_match")
            });
            self.show_status(ui);
            self.show_removed(ui, serial);
            return;
        }

        ui.horizontal(|ui| {
            let selectable: Vec<&str> = rows
                .iter()
                .filter(|row| !row.protected)
                .map(|row| row.package.as_str())
                .collect();
            if ui.button(i18n::t("cleanup.select_all")).clicked() {
                for package in selectable {
                    self.selected.insert(package.to_string());
                }
            }
            let shown = rows.len().to_string();
            let total = storage.packages.len().to_string();
            ui.label(
                egui::RichText::new(i18n::tf(
                    "cleanup.package_count",
                    &[("shown", &shown), ("total", &total)],
                ))
                .small()
                .color(colors::FOOTER_TEXT),
            );
            if storage.scanning {
                ui.spinner();
            }
        });
        ui.add_space(theme::ITEM_SPACING_Y);

        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("cleanup_rows")
            .auto_shrink([false, false])
            .max_height(LIST_HEIGHT);
        if changed {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show_rows(ui, 52., rows.len(), |ui, range| {
            for i in range {
                ui.push_id(&rows[i].package, |ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), 52.),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| self.row_ui(ui, &rows[i]),
                    );
                });
            }
        });
        ui.add_space(theme::ITEM_SPACING_Y);
        ui.separator();
        self.show_selection_bar(ui, serial, storage);
        self.show_status(ui);
        self.show_removed(ui, serial);
        self.show_hint(ui);
    }

    fn row_ui(&mut self, ui: &mut egui::Ui, row: &Row) {
        let mut checked = self.selected.contains(&row.package);
        ui.add_enabled_ui(!row.protected && !self.busy, |ui| {
            if ui.checkbox(&mut checked, "").changed() {
                if checked {
                    self.selected.insert(row.package.clone());
                } else {
                    self.selected.remove(&row.package);
                }
            }
        });
        let id = &row.package;
        let info = app_info(id, row.system, row.protected);
        let status = match row.size {
            Some(n) => format!("Đã cài · {}", format_bytes_mb(n)),
            None => "Đã cài".into(),
        };
        PackageLine {
            id,
            info,
            status: &status,
            color: colors::ACCENT_GREEN,
            reason: row
                .protected
                .then_some("Gói đang được bảo vệ, không thể gỡ."),
        }
        .draw(ui, &mut self.icons);
    }

    fn show_selection_bar(
        &mut self,
        ui: &mut egui::Ui,
        serial: Option<&str>,
        storage: &PackageStorageState,
    ) {
        let selected_bytes: u64 = self
            .selected
            .iter()
            .filter_map(|package| storage.sizes.get(package).copied())
            .sum();

        let count_s = self.selected.len().to_string();
        let size_s = format_bytes_mb(selected_bytes);
        ui.horizontal(|ui| {
            ui.label(i18n::tf(
                "cleanup.selected_summary",
                &[("count", &count_s), ("size", &size_s)],
            ));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_uninstall = !self.busy && serial.is_some() && !self.selected.is_empty();
                if ui
                    .add_enabled_ui(can_uninstall, |ui| {
                        ui_elements::pulsing_cta_button(
                            ui,
                            i18n::t("cleanup.uninstall_selected"),
                            colors::ACCENT_RED,
                            can_uninstall,
                        )
                    })
                    .inner
                    .clicked()
                {
                    let mut packages: Vec<String> = self.selected.iter().cloned().collect();
                    packages.sort();
                    packages.retain(|package| {
                        !is_protected(package) && !self.active_protected.contains(package)
                    });
                    if !packages.is_empty() {
                        self.pending_system = packages
                            .iter()
                            .filter(|package| storage.is_system(package))
                            .cloned()
                            .collect();
                        self.pending = Some(packages);
                    }
                }
            });
        });
    }

    fn show_status(&mut self, ui: &mut egui::Ui) {
        if let Some(status) = &self.status {
            ui.add_space(theme::ITEM_SPACING_Y);
            let color = if status.error {
                colors::ERROR
            } else {
                colors::LOG_INFO
            };
            ui.label(egui::RichText::new(&status.text).small().color(color));
        }
        if self.busy {
            ui.add_space(theme::ITEM_SPACING_Y);
            ui_elements::busy_banner(ui, i18n::t("cleanup.running_adb"));
        }
    }

    fn show_removed(&mut self, ui: &mut egui::Ui, serial: Option<&str>) {
        if self.removed.is_empty() {
            return;
        }

        ui.add_space(theme::ITEM_SPACING_Y);
        ui.separator();
        ui.label(
            egui::RichText::new(i18n::t("cleanup.removed_session"))
                .small()
                .color(colors::FOOTER_TEXT),
        );
        let removed = self.removed.clone();
        for (package, outcome) in removed {
            let outcome_label = match outcome {
                UninstallOutcome::Uninstalled => i18n::t("cleanup.outcome_uninstalled"),
                UninstallOutcome::Disabled => i18n::t("cleanup.outcome_disabled"),
                UninstallOutcome::Suspended => i18n::t("cleanup.outcome_suspended"),
            };
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&package).monospace().small());
                ui.label(
                    egui::RichText::new(format!("({outcome_label})"))
                        .small()
                        .color(colors::FOOTER_TEXT),
                );
                if ui
                    .add_enabled(
                        !self.busy && serial.is_some(),
                        egui::Button::new(i18n::t("cleanup.restore")),
                    )
                    .clicked()
                {
                    if let Some(serial) = serial {
                        self.start_batch(serial.to_string(), PackageAction::Restore, vec![package]);
                    }
                }
            });
        }
    }

    fn show_hint(&self, ui: &mut egui::Ui) {
        ui.add_space(theme::ITEM_SPACING_Y);
        ui.label(
            egui::RichText::new(i18n::t("cleanup.hint"))
                .small()
                .color(colors::FOOTER_TEXT),
        );
    }

    fn show_confirmation(
        &mut self,
        ui: &mut egui::Ui,
        serial: Option<&str>,
        storage: &PackageStorageState,
    ) {
        let packages = self.pending.clone().unwrap_or_default();
        let total_bytes: u64 = packages
            .iter()
            .filter_map(|package| storage.sizes.get(package).copied())
            .sum();

        let count_s = packages.len().to_string();
        let size_s = format_bytes_mb(total_bytes);
        ui.heading(i18n::t("cleanup.confirm_title"));
        ui.label(i18n::tf(
            "cleanup.confirm_summary",
            &[("count", &count_s), ("size", &size_s)],
        ));
        ui.add_space(theme::ITEM_SPACING_Y);

        egui::ScrollArea::vertical()
            .id_salt(egui::Id::new("cleanup_confirm"))
            .max_height(260.0)
            .show(ui, |ui| {
                for package in &packages {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(package).monospace());
                        if storage.is_system(package) {
                            ui.label(
                                egui::RichText::new(i18n::t("cleanup.kind_system"))
                                    .small()
                                    .color(colors::LOG_WARNING),
                            );
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                storage
                                    .sizes
                                    .get(package)
                                    .map(|bytes| format_bytes_mb(*bytes))
                                    .unwrap_or_else(|| "…".to_string()),
                            );
                        });
                    });
                }
            });

        ui.add_space(theme::ITEM_SPACING_Y);
        ui.label(
            egui::RichText::new(i18n::t("cleanup.confirm_warning"))
                .small()
                .color(colors::LOG_WARNING),
        );
        ui.add_space(theme::ITEM_SPACING_Y);

        ui.horizontal(|ui| {
            // Destructive action on the left, Cancel on the right (where the
            // "Uninstall selected…" button was). This prevents a double-click
            // from selecting a package and confirming removal in one gesture.
            let can_run = !self.busy && serial.is_some();
            if ui
                .add_enabled_ui(can_run, |ui| {
                    ui_elements::pulsing_cta_button(
                        ui,
                        &i18n::tf("cleanup.confirm_btn", &[("count", &count_s)]),
                        colors::ACCENT_RED,
                        can_run,
                    )
                })
                .inner
                .clicked()
            {
                if let Some(serial) = serial {
                    self.start_batch(
                        serial.to_string(),
                        PackageAction::Uninstall,
                        packages.clone(),
                    );
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(i18n::t("common.cancel")).clicked() {
                    self.pending = None;
                    self.pending_system.clear();
                }
            });
        });
    }

    fn start_batch(&mut self, serial: String, action: PackageAction, packages: Vec<String>) {
        let (tx, rx) = unbounded();
        self.rx = Some(rx);
        self.busy = true;
        self.status = None;
        self.pending = None;

        thread::spawn(move || {
            let mut succeeded = 0;
            let mut failed = 0;
            for package in packages {
                let result = match action {
                    PackageAction::Uninstall => {
                        adb_client::apps::uninstall_package_deep(&serial, &package).map(Some)
                    }
                    PackageAction::Restore => {
                        adb_client::apps::restore_package_deep(&serial, &package).map(|()| None)
                    }
                }
                .map_err(|err| i18n::adb_error_vi(&err.user_message()));

                // Audit log: một dòng cho mỗi package đã gỡ / khôi phục.
                let audit_action = match action {
                    PackageAction::Uninstall => "app.uninstall",
                    PackageAction::Restore => "app.restore",
                };
                match &result {
                    Ok(outcome) => {
                        let detail = match outcome {
                            Some(o) => format!("outcome={o:?}"),
                            None => String::new(),
                        };
                        audit::record(&serial, None, audit_action, &package, &detail, true, "");
                    }
                    Err(e) => {
                        audit::record(&serial, None, audit_action, &package, "", false, e);
                    }
                }

                if result.is_ok() {
                    succeeded += 1;
                } else {
                    failed += 1;
                }
                if tx
                    .send(CleanupEvent::Done {
                        action,
                        package,
                        result,
                    })
                    .is_err()
                {
                    return;
                }
            }
            let _ = tx.send(CleanupEvent::Finished {
                action,
                succeeded,
                failed,
            });
        });
    }

    fn visible_rows(&self, storage: &PackageStorageState) -> Vec<Row> {
        let needle = self.search.trim().to_lowercase();
        let mut rows: Vec<Row> = storage
            .packages
            .iter()
            .filter(|package| !self.hidden.contains(*package))
            .filter(|package| {
                needle.is_empty()
                    || package.to_lowercase().contains(&needle)
                    || app_info(package, storage.is_system(package), false)
                        .name
                        .is_some_and(|name| name.to_lowercase().contains(&needle))
                    || self
                        .icons
                        .name(package)
                        .is_some_and(|n| n.to_lowercase().contains(&needle))
            })
            .map(|package| Row {
                package: package.clone(),
                system: storage.is_system(package),
                size: storage.sizes.get(package).copied(),
                protected: is_protected(package) || self.active_protected.contains(package),
            })
            .filter(|r| match self.filter {
                Filter::All => true,
                Filter::User => !r.system,
                Filter::System => r.system,
                Filter::Core => r.protected,
                Filter::Ads => app_info(&r.package, r.system, r.protected).tracking,
            })
            .collect();

        rows.sort_by(|left, right| match (left.size, right.size) {
            (Some(left_size), Some(right_size)) => right_size
                .cmp(&left_size)
                .then_with(|| left.package.cmp(&right.package)),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => left.package.cmp(&right.package),
        });
        rows
    }
}

fn is_protected(package: &str) -> bool {
    PROTECTED_PACKAGES.contains(&package)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_packages_are_protected() {
        assert!(is_protected("com.android.systemui"));
        assert!(is_protected("com.miui.home"));
        assert!(!is_protected("com.facebook.katana"));
    }

    #[test]
    fn filters_combine_with_search_and_exclude_removed() {
        let mut storage = PackageStorageState::default();
        storage.packages = [
            "com.miui.msa.global",
            "com.android.systemui",
            "org.reader.ads",
        ]
        .map(String::from)
        .to_vec();
        storage.system.extend(storage.packages[..2].iter().cloned());
        let mut panel = AppCleanup {
            filter: Filter::Ads,
            ..Default::default()
        };
        assert_eq!(
            panel.visible_rows(&storage)[0].package,
            "com.miui.msa.global"
        );
        assert_eq!(panel.visible_rows(&storage).len(), 1);
        panel.filter = Filter::User;
        assert_eq!(panel.visible_rows(&storage)[0].package, "org.reader.ads");
        panel.search = " SYSTEMUI ".into();
        assert!(panel.visible_rows(&storage).is_empty());
        panel.filter = Filter::System;
        assert!(panel.visible_rows(&storage)[0].protected);
        panel.hidden.insert("com.android.systemui".into());
        assert!(panel.visible_rows(&storage).is_empty());
    }
    #[test]
    fn render_list_at_two_widths() {
        for w in [360., 900.] {
            let ctx = egui::Context::default();
            let mut panel = AppCleanup::default();
            let mut storage = PackageStorageState::default();
            storage.packages = vec!["com.miui.msa.global".into(), "com.android.systemui".into()];
            panel.selected.insert("com.android.systemui".into());
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(w, 800.),
                )),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    panel.show_list(ui, None, &storage);
                });
            });
            assert!(panel.selected.is_empty());
        }
    }
}
