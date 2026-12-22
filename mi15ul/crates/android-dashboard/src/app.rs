use std::time::Duration;

use ai_insight::InsightConfig;
use eframe::egui;

use crate::metrics::MetricStore;
use crate::panels::apps::AppCleanup;
use crate::panels::settings::SettingsDialog;
use crate::roster::{DeviceRoster, RosterEvent};
use crate::session::{DeviceSession, SessionStartErrors};
use crate::tabs::MainTab;

pub use crate::insight::{InsightController, InsightStatus};
pub use crate::logcat_pane::{CachedLogLine, ErrorsTab, LogcatPane, LogcatTagFilter};
pub use crate::metrics::PackageStorageState;

const REPAINT_INTERVAL: Duration = Duration::from_millis(200);

pub struct App {
    pub roster: DeviceRoster,
    session: DeviceSession,
    pub logcat: LogcatPane,
    pub logcat_errors: LogcatPane,
    pub metrics: MetricStore,
    pub insight: InsightController,
    pub cleanup: AppCleanup,
    pub backup: crate::panels::backup::BackupDialog,
    pub flash: crate::panels::flash::FlashDialog,
    pub apk: crate::panels::apk_installer::ApkInstallerDialog,
    pub hyperos: crate::panels::hyperos::HyperOsDialog,
    pub wifi_adb: crate::panels::wifi_adb::WifiAdbDialog,
    pub optimize: crate::panels::optimize::OptimizeDialog,
    pub settings: SettingsDialog,
    /// Tab chính mà một panel muốn chuyển tới (ví dụ nút "Dọn ứng dụng…"
    /// ở Chi tiết bộ nhớ chuyển sang tab Ứng dụng). `TerminalApp` đọc và
    /// xóa mỗi khung hình.
    pub requested_tab: Option<MainTab>,
}

impl App {
    pub fn new(adb_error: Option<String>, insight: InsightConfig) -> Self {
        App {
            roster: DeviceRoster::new(adb_error),
            session: DeviceSession::default(),
            logcat: LogcatPane::default(),
            logcat_errors: LogcatPane {
                accept_errors_only: true,
                ..LogcatPane::default()
            },
            metrics: MetricStore::default(),
            insight: InsightController::new(insight),
            cleanup: AppCleanup::default(),
            backup: crate::panels::backup::BackupDialog::default(),
            flash: crate::panels::flash::FlashDialog::default(),
            apk: crate::panels::apk_installer::ApkInstallerDialog::default(),
            hyperos: crate::panels::hyperos::HyperOsDialog::default(),
            wifi_adb: crate::panels::wifi_adb::WifiAdbDialog::default(),
            optimize: crate::panels::optimize::OptimizeDialog::default(),
            settings: SettingsDialog::default(),
            requested_tab: None,
        }
    }

    pub fn refresh_devices(&mut self) {
        self.roster.request_refresh();
    }

    pub fn select_device(&mut self, serial: String) {
        if self.roster.selected_serial.as_deref() == Some(serial.as_str()) {
            return;
        }

        self.session.stop();
        self.clear_view_state();
        self.cleanup.reset();
        self.roster.selected_serial = Some(serial.clone());
        let errors = self.session.start(&serial);
        self.apply_start_errors(errors);
    }

    pub fn deselect_device(&mut self) {
        if self.roster.selected_serial.is_none() {
            return;
        }

        self.session.stop();
        self.clear_view_state();
        self.cleanup.reset();
        self.roster.selected_serial = None;
    }

    pub fn shutdown(&mut self) {
        self.session.stop();
    }

    /// Copies spawn failures onto the logcat panes and metric snapshots.
    fn apply_start_errors(&mut self, errors: SessionStartErrors) {
        if let Some(message) = errors.logcat {
            self.logcat.error = Some(message.clone());
            self.logcat_errors.error = Some(message);
        }
        self.metrics.ram_error = errors.ram;
        self.metrics.storage_gauge_error = errors.storage_gauge;
        self.metrics.storage_breakdown_error = errors.storage_breakdown;
        self.metrics.network_error = errors.network;
        self.metrics.protocol_error = errors.protocol;
        if let Some(message) = errors.app_storage {
            self.metrics.app_storage.error = Some(message);
        } else if self.session.has_app_storage() {
            self.metrics.app_storage.scanning = true;
        }
    }

    /// Resets logcat panes, metric snapshots, and insight request state.
    fn clear_view_state(&mut self) {
        self.logcat.reset_view();
        self.logcat_errors.reset_view();
        self.metrics = MetricStore::default();
        self.insight.reset();
    }

    fn apply_roster_event(&mut self, event: RosterEvent) {
        match event {
            RosterEvent::Unchanged => {}
            RosterEvent::LostSelection => self.deselect_device(),
            RosterEvent::AutoSelect(serial) => self.select_device(serial),
        }
    }

    pub fn tick(&mut self, ctx: &egui::Context) {
        self.backup
            .bind_device(self.roster.selected_serial.as_deref());
        if self.backup.tick() {
            ctx.request_repaint();
        }
        self.flash
            .bind_adb_device(self.roster.selected_serial.as_deref());
        if self.flash.tick() {
            ctx.request_repaint();
        }
        if self.flash.is_busy() {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
        self.apk
            .bind_device(self.roster.selected_serial.as_deref());
        if self.apk.tick() {
            ctx.request_repaint();
        }
        if self.apk.is_busy() {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
        self.hyperos
            .bind_device(self.roster.selected_serial.as_deref());
        if self.hyperos.tick() {
            ctx.request_repaint();
        }
        if self.hyperos.is_busy() {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
        self.wifi_adb
            .bind_device(self.roster.selected_serial.as_deref());
        if self.wifi_adb.tick() {
            ctx.request_repaint();
        }
        if self.wifi_adb.is_busy() {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
        self.optimize
            .bind_device(self.roster.selected_serial.as_deref());
        if self.optimize.tick() {
            ctx.request_repaint();
        }
        if self.optimize.is_busy() {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
        let (wifi_need_refresh, wifi_select) = self.wifi_adb.take_roster_actions();
        if let Some(ep) = wifi_select {
            self.roster.preferred_serial = Some(ep);
        }
        if wifi_need_refresh {
            self.roster.request_refresh();
        }
        let mut needs_repaint = false;
        if let Some(event) = self.roster.drain_list() {
            self.apply_roster_event(event);
            needs_repaint = true;
        }

        let outcome =
            self.session
                .drain_into(&mut self.logcat, &mut self.logcat_errors, &mut self.metrics);
        if outcome.error_accepted {
            self.insight.note_error();
            if !outcome.high_severity_fps.is_empty() {
                self.insight.note_high_severity(outcome.high_severity_fps);
            }
        }
        if outcome.ui_changed {
            needs_repaint = true;
        }
        if self.insight.drain(self.roster.selected_serial.as_deref()) {
            needs_repaint = true;
        }
        if self.cleanup.tick() {
            needs_repaint = true;
        }
        self.maybe_request_insight();
        if needs_repaint {
            ctx.request_repaint();
        }
        if self.roster.selected_serial.is_some() || self.roster.list_job_in_flight {
            ctx.request_repaint_after(REPAINT_INTERVAL);
        }
    }

    /// Queues an insight POST when recent errors settle or the digest changes.
    fn maybe_request_insight(&mut self) {
        let Some(serial) = self.roster.selected_serial.clone() else {
            return;
        };
        let model = self
            .roster
            .devices
            .iter()
            .find(|device| device.serial == serial)
            .map(|device| device.model.clone())
            .unwrap_or_else(|| "unknown".to_string());
        self.insight
            .maybe_request(&serial, &model, self.logcat_errors.insight_lines());
    }
}
