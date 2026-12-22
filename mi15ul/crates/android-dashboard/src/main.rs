mod app;
mod audit;
mod format;
mod i18n;
mod insight;
mod insight_store;
mod layout;
mod layout_store;
mod logcat_pane;
#[cfg(target_os = "macos")]
mod macos;
mod metrics;
mod panels;
mod roster;
mod session;
mod tabs;
mod theme;
mod ui_elements;
mod updater;

use adb_client::{Adb, DeviceState};
use eframe::egui;
use egui_tiles::Tree;

use crate::app::App;
use crate::layout::PanelId;
use crate::panels::settings::SettingsAction;
use crate::tabs::{AppsSubTab, MainTab, OptimizeSubTab, ToolsSubTab};
use crate::theme::colors;

/// Độ rộng sidebar khi mở rộng / thu gọn (chỉ biểu tượng).
const SIDEBAR_WIDTH: f32 = 232.0;
const SIDEBAR_COMPACT_WIDTH: f32 = 60.0;

struct TerminalApp {
    tools: panels::advanced_tools::AdvancedTools,
    inner: App,
    overview_tree: Tree<PanelId>,
    logs_tree: Tree<PanelId>,
    layout_saver: layout_store::LayoutSaver,
    tab: MainTab,
    apps_sub: AppsSubTab,
    optimize_sub: OptimizeSubTab,
    tools_sub: ToolsSubTab,
    sidebar_compact: bool,
}

impl TerminalApp {
    fn new(adb_error: Option<String>) -> Self {
        let should_refresh = adb_error.is_none();
        let tools = panels::advanced_tools::AdvancedTools::default();
        let mut inner = App::new(adb_error, insight_store::load_or_default());
        let (adb_path, fb_path) = tools.tool_paths();
        inner.flash.sync_tool_paths(adb_path, fb_path);
        inner.apk.sync_adb_path(adb_path);
        inner.hyperos.sync_adb_path(adb_path);
        inner.wifi_adb.sync_adb_path(adb_path);
        inner.optimize.sync_adb_path(adb_path);
        if should_refresh {
            inner.refresh_devices();
        }
        let (overview_tree, logs_tree) = layout_store::load_or_default();
        Self {
            tools,
            inner,
            overview_tree,
            logs_tree,
            layout_saver: layout_store::LayoutSaver::default(),
            tab: layout_store::load_selected_tab(),
            apps_sub: AppsSubTab::default(),
            optimize_sub: OptimizeSubTab::default(),
            tools_sub: ToolsSubTab::default(),
            sidebar_compact: false,
        }
    }

    /// Switches the active main tab, persisting the choice. Entering the
    /// Flash tab refreshes the fastboot device list like the old window did.
    fn switch_tab(&mut self, tab: MainTab) {
        if self.tab == tab {
            return;
        }
        self.tab = tab;
        layout_store::save_selected_tab(tab);
        if tab == MainTab::Flash && !self.inner.flash.is_busy() {
            self.inner.flash.refresh_fastboot_devices();
        }
    }

    /// Restores the default tile layout of the Overview and Logs tabs.
    fn reset_layout(&mut self) {
        self.overview_tree = layout::create_overview_tree();
        self.logs_tree = layout::create_logs_tree();
        if layout_store::save(&self.overview_tree, &self.logs_tree) {
            self.layout_saver.clear_dirty();
        } else {
            self.layout_saver.mark_edit();
        }
    }

    fn selected_model(&self) -> Option<String> {
        let serial = self.inner.roster.selected_serial.as_ref()?;
        self.inner
            .roster
            .devices
            .iter()
            .find(|d| &d.serial == serial)
            .map(|d| d.model.clone())
            .filter(|m| !m.is_empty())
    }

    /// Names of the tabs currently running a background job.
    fn busy_jobs(&self) -> Vec<&'static str> {
        let mut jobs = Vec::new();
        if self.inner.apk.is_busy() {
            jobs.push(MainTab::Apps.title());
        }
        if self.inner.hyperos.is_busy() {
            jobs.push(MainTab::HyperOs.title());
        }
        if self.inner.flash.is_busy() {
            jobs.push(MainTab::Flash.title());
        }
        if self.inner.wifi_adb.is_busy() {
            jobs.push("Wi-Fi Debug");
        }
        if self.inner.optimize.is_busy() {
            jobs.push(MainTab::Optimize.title());
        }
        jobs
    }

    // ───────────────────────── Sidebar ─────────────────────────

    fn show_sidebar(&mut self, ctx: &egui::Context) {
        let compact = self.sidebar_compact;
        let width = if compact {
            SIDEBAR_COMPACT_WIDTH
        } else {
            SIDEBAR_WIDTH
        };
        let frame = egui::Frame::default()
            .fill(colors::PANEL_BG)
            .inner_margin(egui::Margin::symmetric(if compact { 6 } else { 12 }, 12));
        egui::SidePanel::left("nav_sidebar")
            .frame(frame)
            .resizable(false)
            .exact_width(width)
            .show_separator_line(true)
            .show(ctx, |ui| {
                // Brand + collapse toggle.
                ui.horizontal(|ui| {
                    if !compact {
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new("◆ Android Dashboard")
                                    .strong()
                                    .size(15.0)
                                    .color(colors::ACCENT_CYAN),
                            );
                            ui.label(
                                egui::RichText::new(format!("v{}", updater::CURRENT_VERSION))
                                    .small()
                                    .color(colors::FOOTER_TEXT),
                            );
                        });
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (icon, hint) = if compact {
                            ("»", "Mở rộng thanh bên")
                        } else {
                            ("«", "Thu gọn thanh bên")
                        };
                        if ui
                            .add(egui::Button::new(icon).frame(false))
                            .on_hover_text(hint)
                            .clicked()
                        {
                            self.sidebar_compact = !self.sidebar_compact;
                        }
                    });
                });
                ui.add_space(10.0);

                if compact {
                    self.sidebar_device_compact(ui);
                } else {
                    self.sidebar_device_card(ui);
                }
                ui.add_space(12.0);

                if !compact {
                    ui.label(
                        egui::RichText::new("CHỨC NĂNG")
                            .size(11.0)
                            .color(colors::PLACEHOLDER_TEXT),
                    );
                    ui.add_space(2.0);
                }
                let apk_q = self.inner.apk.queue_len();
                let items: Vec<(MainTab, ui_elements::NavTabItem<'_>)> = MainTab::ALL
                    .iter()
                    .map(|&tab| {
                        let (badge, busy) = match tab {
                            MainTab::Apps => (
                                (apk_q > 0).then(|| apk_q.to_string()),
                                self.inner.apk.is_busy(),
                            ),
                            MainTab::Optimize => (None, self.inner.optimize.is_busy()),
                            MainTab::HyperOs => (None, self.inner.hyperos.is_busy()),
                            MainTab::Flash => (None, self.inner.flash.is_busy()),
                            MainTab::Tools => (
                                self.tools.ota.available_version().map(|_| "OTA".to_string()),
                                self.inner.wifi_adb.is_busy(),
                            ),
                            _ => (None, false),
                        };
                        (
                            tab,
                            ui_elements::NavTabItem {
                                label: tab.title(),
                                icon: tab.icon(),
                                badge,
                                busy,
                            },
                        )
                    })
                    .collect();
                let mut current = self.tab;
                ui_elements::side_nav(ui, &mut current, &items, compact);
                if current != self.tab {
                    self.switch_tab(current);
                }

                // Footer actions pinned to the bottom of the sidebar.
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    if let Some(new_ver) = self.tools.ota.available_version().map(str::to_string) {
                        let label = if compact {
                            "⬆".to_string()
                        } else {
                            format!("⬆  Cập nhật v{new_ver}")
                        };
                        if ui_elements::accent_button(ui, &label, colors::ACCENT_GREEN)
                            .on_hover_text("Có bản cập nhật mới — mở Công cụ nâng cao → Cập nhật OTA")
                            .clicked()
                        {
                            self.tools_sub = ToolsSubTab::Advanced;
                            self.switch_tab(MainTab::Tools);
                        }
                    }
                    let audit_dir = audit::audit_dir();
                    let audit_label = if compact { "▤" } else { "▤  Mở Audit Log" };
                    if ui
                        .add_sized(
                            [ui.available_width(), 26.0],
                            egui::Button::new(audit_label),
                        )
                        .on_hover_text(format!(
                            "Mở thư mục nhật ký kiểm toán: {}",
                            audit_dir.display()
                        ))
                        .clicked()
                    {
                        ui_elements::open_folder_in_os(&audit_dir);
                    }
                    if matches!(self.tab, MainTab::Overview | MainTab::Logs) {
                        let reset_label = if compact { "⟲" } else { "⟲  Khôi phục bố cục" };
                        if ui
                            .add_sized(
                                [ui.available_width(), 26.0],
                                egui::Button::new(reset_label),
                            )
                            .on_hover_text("Đặt lại vị trí các ô trong Tổng quan và Log & Lỗi")
                            .clicked()
                        {
                            self.reset_layout();
                        }
                    }
                    if self.tab == MainTab::Logs {
                        let ai_label = if compact { "⚙" } else { "⚙  Cài đặt AI" };
                        if ui
                            .add_sized([ui.available_width(), 26.0], egui::Button::new(ai_label))
                            .on_hover_text("Cấu hình nhà cung cấp AI cho phân tích lỗi")
                            .clicked()
                        {
                            self.inner.settings.open_from(self.inner.insight.config());
                        }
                    }
                });
            });
    }

    /// Opens the Wi-Fi drawer, or focuses the inline Wi-Fi sub-tab when the
    /// Tools page is already active (avoids rendering the panel twice).
    fn toggle_wifi_panel(&mut self) {
        if self.tab == MainTab::Tools {
            self.tools_sub = ToolsSubTab::WifiAdb;
            self.inner.wifi_adb.is_open = false;
        } else {
            self.inner.wifi_adb.is_open = !self.inner.wifi_adb.is_open;
        }
    }

    /// Full device card: status, model/serial, picker and connect actions.
    fn sidebar_device_card(&mut self, ui: &mut egui::Ui) {
        ui_elements::tool_subcard(ui, None, |ui| {
            ui.set_width(ui.available_width());
            let serial = self.inner.roster.selected_serial.clone();
            let is_wifi = serial
                .as_deref()
                .is_some_and(adb_client::wifi::is_wireless_serial);
            let (dot, status) = match &serial {
                Some(_) if is_wifi => (colors::ACCENT_CYAN, "Đã kết nối · Wi-Fi"),
                Some(_) => (colors::ACCENT_GREEN, "Đã kết nối · USB"),
                None => (colors::ACCENT_AMBER, "Chưa có thiết bị"),
            };
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                let p = if serial.is_none() {
                    ui_elements::pulse_factor(ui.ctx(), 1.6)
                } else {
                    1.0
                };
                ui.painter().circle_filled(
                    r.center(),
                    4.5,
                    ui_elements::lerp_color(colors::BG_WIDGET, dot, 0.4 + 0.6 * p),
                );
                ui.label(egui::RichText::new(status).size(12.0).color(dot));
            });
            if let Some(serial) = &serial {
                let model = self.selected_model().unwrap_or_else(|| "Thiết bị Android".into());
                ui.label(
                    egui::RichText::new(model)
                        .strong()
                        .size(15.0)
                        .color(colors::OFF_WHITE),
                );
                ui.label(
                    egui::RichText::new(serial)
                        .monospace()
                        .size(11.0)
                        .color(colors::TEXT_MUTED),
                );
            }
            ui.add_space(4.0);

            // Device picker (same roster/selection flow as the Devices panel).
            let mut picked: Option<String> = None;
            let picker_text = match (&serial, self.inner.roster.devices.len()) {
                (_, 0) => "Chưa có thiết bị".to_string(),
                (Some(_), n) if n > 1 => format!("Đổi thiết bị ({n})"),
                (Some(_), _) => "Đổi thiết bị".to_string(),
                (None, n) => format!("Chọn thiết bị ({n})"),
            };
            egui::ComboBox::from_id_salt("device_selector")
                .selected_text(picker_text)
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    if self.inner.roster.devices.is_empty() {
                        ui.label(i18n::t("devices.none_found"));
                    }
                    for device in &self.inner.roster.devices {
                        let tag = if device.is_wireless() { "[Wi-Fi]" } else { "[USB]" };
                        let name = if device.model.is_empty() {
                            format!("{tag} {}", device.serial)
                        } else {
                            format!("{tag} {} ({})", device.model, device.serial)
                        };
                        if device.state == DeviceState::Device {
                            let is_selected = serial.as_deref() == Some(device.serial.as_str());
                            if ui.selectable_label(is_selected, name).clicked() && !is_selected {
                                picked = Some(device.serial.clone());
                            }
                        } else {
                            ui.add_enabled_ui(false, |ui| {
                                ui.label(format!(
                                    "{name} — {}",
                                    i18n::device_state(&device.state)
                                ));
                            });
                        }
                    }
                });
            if let Some(serial) = picked {
                self.inner.select_device(serial);
            }

            ui.add_space(2.0);
            let gap = 6.0;
            let btn_w = ((ui.available_width() - gap) / 2.0).max(64.0);
            let btn_size = [btn_w, 26.0];
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                if self.inner.roster.list_job_in_flight {
                    ui.add_sized(
                        btn_size,
                        egui::Label::new(egui::RichText::new("Đang quét…").size(12.0)),
                    );
                } else if ui_elements::pulsing_cta_button_sized(
                    ui,
                    "↻ Quét",
                    colors::ACCENT_BLUE,
                    serial.is_none(),
                    btn_size,
                )
                .on_hover_text(i18n::t("app.refresh_devices"))
                .clicked()
                {
                    self.inner.refresh_devices();
                }
                let wifi_label = if self.inner.wifi_adb.is_open {
                    "▾ Wi-Fi"
                } else {
                    "✦ Wi-Fi"
                };
                let wifi_color = if is_wifi {
                    colors::ACCENT_GREEN
                } else {
                    colors::ACCENT_CYAN
                };
                if ui_elements::pulsing_cta_button_sized(
                    ui,
                    wifi_label,
                    wifi_color,
                    serial.is_none() && !self.inner.wifi_adb.is_open,
                    btn_size,
                )
                .on_hover_text(
                    "Kết nối / quét điện thoại qua Wi-Fi Debug (Gỡ lỗi không dây), không cần cáp USB",
                )
                .clicked()
                {
                    self.toggle_wifi_panel();
                }
            });
        });
    }

    /// Icon-only device status for the collapsed sidebar.
    fn sidebar_device_compact(&mut self, ui: &mut egui::Ui) {
        let serial = self.inner.roster.selected_serial.clone();
        let color = match &serial {
            Some(s) if adb_client::wifi::is_wireless_serial(s) => colors::ACCENT_CYAN,
            Some(_) => colors::ACCENT_GREEN,
            None => colors::ACCENT_AMBER,
        };
        let hover = match &serial {
            Some(s) => format!("{} ({s})", self.selected_model().unwrap_or_default()),
            None => i18n::t("app.no_adb_device").to_string(),
        };
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new("●").size(18.0).color(color))
                .on_hover_text(hover);
            if ui
                .add(egui::Button::new("↻").frame(false))
                .on_hover_text(i18n::t("app.refresh_devices"))
                .clicked()
            {
                self.inner.refresh_devices();
            }
            if ui
                .add(egui::Button::new("✦").frame(false))
                .on_hover_text("Wi-Fi Debug")
                .clicked()
            {
                self.toggle_wifi_panel();
            }
        });
    }

    // ───────────────────────── Status bar ─────────────────────────

    fn show_status_bar(&mut self, ctx: &egui::Context) {
        let frame = egui::Frame::default()
            .fill(colors::BG_EXTREME)
            .inner_margin(egui::Margin::symmetric(12, 4));
        egui::TopBottomPanel::bottom("status_bar")
            .frame(frame)
            .show_separator_line(true)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    let small = |t: String, c: egui::Color32| egui::RichText::new(t).size(11.5).color(c);
                    match &self.inner.roster.selected_serial {
                        Some(serial) => {
                            let wifi = adb_client::wifi::is_wireless_serial(serial);
                            let mode = if wifi { "Wi-Fi" } else { "USB" };
                            let c = if wifi { colors::ACCENT_CYAN } else { colors::ACCENT_GREEN };
                            ui.label(small(format!("● {mode}"), c));
                            let model = self.selected_model().unwrap_or_default();
                            ui.label(small(format!("{model}  {serial}"), colors::FOOTER_TEXT));
                        }
                        None => {
                            ui.label(small(
                                format!("● {}", i18n::t("app.no_adb_device")),
                                colors::ACCENT_AMBER,
                            ));
                        }
                    }
                    let jobs = self.busy_jobs();
                    if !jobs.is_empty() {
                        ui.spinner();
                        ui.label(small(
                            format!("Đang chạy: {}", jobs.join(", ")),
                            colors::ACCENT_CYAN,
                        ));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(small(
                            format!("v{}", env!("CARGO_PKG_VERSION")),
                            colors::PLACEHOLDER_TEXT,
                        ));
                        let n = self.inner.roster.devices.len();
                        ui.label(small(format!("{n} thiết bị"), colors::PLACEHOLDER_TEXT));
                    });
                });
            });
    }
}

impl eframe::App for TerminalApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.inner.tick(ctx);
        self.tools.ota.tick(ctx);

        if let Some(tab) = self.inner.requested_tab.take() {
            self.switch_tab(tab);
        }

        // Global drag-and-drop routing: APK bundles go to the Apps tab,
        // anything else (ROM folders, images, manifests) to the Flash tab,
        // whose own drop handler consumes the files this same frame.
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            let (apk_paths, rest): (Vec<_>, Vec<_>) = dropped
                .into_iter()
                .partition(|p| adb_client::apk::classify_apk_path(p).is_some());
            if !apk_paths.is_empty() {
                self.inner.apk.enqueue_paths(apk_paths);
                self.apps_sub = AppsSubTab::Apk;
                self.switch_tab(MainTab::Apps);
            } else if !rest.is_empty() {
                self.switch_tab(MainTab::Flash);
            }
        }

        #[cfg(target_os = "macos")]
        {
            let title = ui_elements::title_bar(ctx, _frame);
            if title.reset_layout {
                self.reset_layout();
            }
            if title.open_ai_settings {
                self.inner.settings.open_from(self.inner.insight.config());
                self.switch_tab(MainTab::Logs);
            }
        }

        // Order matters: outer panels first so the sidebar spans full height
        // above the status bar and drawers sit inside the content column.
        self.show_status_bar(ctx);
        self.show_sidebar(ctx);

        let drawer_frame = egui::Frame::default()
            .fill(colors::PANEL_BG)
            .inner_margin(egui::Margin::symmetric(12, 8));

        let wifi_inline = self.tab == MainTab::Tools && self.tools_sub == ToolsSubTab::WifiAdb;
        if self.inner.wifi_adb.is_open && !wifi_inline {
            egui::TopBottomPanel::top("wifi_adb_drawer")
                .frame(drawer_frame)
                .show_separator_line(true)
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("wifi_adb_drawer_scroll")
                        .max_height(340.0)
                        .show(ui, |ui| {
                            self.inner.wifi_adb.show_in(ui, true);
                        });
                });
        }

        // AI provider settings live as a docked sheet inside the Log & Lỗi
        // tab (opened from the Insight panel's Configure action).
        if self.tab == MainTab::Logs && self.inner.settings.is_open() {
            egui::TopBottomPanel::bottom("ai_settings_sheet")
                .frame(drawer_frame)
                .resizable(false)
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(360.0)
                        .show(ui, |ui| {
                            ui_elements::tool_card(ui, |ui| {
                                ui_elements::section_header(ui, i18n::t("settings.title"), "");
                                ui.add_space(4.0);
                                if let Some(action) =
                                    panels::settings::show_in(ui, &mut self.inner.settings)
                                {
                                    match action {
                                        SettingsAction::Save(config) => {
                                            insight_store::save(&config);
                                            self.inner.insight.set_config(config);
                                        }
                                        SettingsAction::Cancel => {}
                                    }
                                }
                            });
                        });
                });
        }

        let mut layout_dirty = false;
        let mut goto: Option<MainTab> = None;
        egui::CentralPanel::default()
            .frame(ui_elements::shell_frame(ctx))
            .show(ctx, |ui| {
                ui_elements::canvas_margin_frame().show(ui, |ui| {
                    let tab = self.tab;
                    ui_elements::page_header(ui, tab.icon(), tab.title(), tab.subtitle(), |_| {});
                    // Sub-tab selector under the page header.
                    match tab {
                        MainTab::Apps => {
                            let apk_q = self.inner.apk.queue_len();
                            let apk_label = if apk_q > 0 {
                                format!("Cài APK ({apk_q})")
                            } else {
                                "Cài APK".to_string()
                            };
                            let items = [
                                (AppsSubTab::Cleanup, "Dọn ứng dụng"),
                                (AppsSubTab::Apk, apk_label.as_str()),
                            ];
                            ui_elements::sub_tab_pills(ui, &mut self.apps_sub, &items);
                            ui.add_space(8.0);
                        }
                        MainTab::Optimize => {
                            let items = [
                                (OptimizeSubTab::Scan, "Quét thiết bị"),
                                (OptimizeSubTab::Junk, "Dọn rác"),
                                (OptimizeSubTab::Xiaomi, "Xiaomi Bloat & Theo dõi"),
                            ];
                            ui_elements::sub_tab_pills(ui, &mut self.optimize_sub, &items);
                            ui.add_space(8.0);
                        }
                        MainTab::Tools => {
                            let items = [
                                (ToolsSubTab::WifiAdb, "Wi-Fi Debug"),
                                (ToolsSubTab::Advanced, "Công cụ nâng cao"),
                                (ToolsSubTab::Backup, "Sao lưu"),
                            ];
                            ui_elements::sub_tab_pills(ui, &mut self.tools_sub, &items);
                            ui.add_space(8.0);
                        }
                        _ => {}
                    }

                    match tab {
                        MainTab::Overview => {
                            layout::show(ui, &mut self.overview_tree, &mut self.inner, &mut layout_dirty);
                        }
                        MainTab::Logs => {
                            layout::show(ui, &mut self.logs_tree, &mut self.inner, &mut layout_dirty);
                        }
                        MainTab::Apps => {
                            egui::ScrollArea::vertical()
                                .id_salt(("apps_scroll", self.apps_sub as u8))
                                .auto_shrink([false, false])
                                .show(ui, |ui| match self.apps_sub {
                                    AppsSubTab::Cleanup => {
                                        let serial = self.inner.roster.selected_serial.clone();
                                        self.inner.cleanup.show_in(
                                            ui,
                                            serial.as_deref(),
                                            &self.inner.metrics.app_storage,
                                        );
                                    }
                                    AppsSubTab::Apk => {
                                        self.inner.apk.show_in(ui, ctx);
                                    }
                                });
                        }
                        MainTab::Optimize => {
                            egui::ScrollArea::vertical()
                                .id_salt(("optimize_scroll", self.optimize_sub as u8))
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    let serial = self.inner.roster.selected_serial.clone();
                                    self.inner.optimize.show_in(
                                        ui,
                                        serial.as_deref(),
                                        self.optimize_sub,
                                        &mut self.inner.cleanup.icons,
                                    );
                                });
                        }
                        MainTab::HyperOs => {
                            egui::ScrollArea::vertical()
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    self.inner.hyperos.show_in(ui, ctx);
                                });
                        }
                        MainTab::Flash => {
                            egui::ScrollArea::vertical()
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    let serial = self.inner.roster.selected_serial.clone();
                                    self.inner.flash.show_in(ui, ctx, serial.as_deref());
                                });
                        }
                        MainTab::Tools => {
                            egui::ScrollArea::vertical()
                                .id_salt(("tools_scroll", self.tools_sub as u8))
                                .auto_shrink([false, false])
                                .show(ui, |ui| match self.tools_sub {
                                    ToolsSubTab::WifiAdb => {
                                        self.inner.wifi_adb.show_in(ui, false);
                                    }
                                    ToolsSubTab::Advanced => {
                                        let serial = self.inner.roster.selected_serial.clone();
                                        if let Some(tab) = self.tools.show_in(
                                            ui,
                                            ctx,
                                            serial.as_deref(),
                                            &mut self.inner.flash,
                                            &mut self.inner.apk,
                                            &mut self.inner.hyperos,
                                        ) {
                                            goto = Some(tab);
                                        }
                                    }
                                    ToolsSubTab::Backup => {
                                        self.inner.backup.show_in(ui, ctx);
                                    }
                                });
                        }
                    }
                });
            });
        if let Some(tab) = goto {
            if tab == MainTab::Apps && self.inner.apk.queue_len() > 0 {
                self.apps_sub = AppsSubTab::Apk;
            }
            self.switch_tab(tab);
        }
        if layout_dirty {
            self.layout_saver.mark_edit();
        }
        self.layout_saver
            .tick(ctx, &self.overview_tree, &self.logs_tree);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.layout_saver
            .flush(&self.overview_tree, &self.logs_tree);
        self.inner.shutdown();
    }
}

fn main() -> eframe::Result<()> {
    init_tracing();

    let adb_error = Adb::check_available().err().map(|e| e.to_string());

    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icons/app.png"))
        .expect("app icon");

    #[allow(unused_mut)]
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size(theme::DEFAULT_WINDOW_SIZE)
        .with_min_inner_size([960.0, 600.0])
        .with_title(i18n::t("app.title"))
        .with_icon(icon);
    #[cfg(target_os = "macos")]
    {
        // Content draws under the traffic lights; we paint a dark grey title strip.
        viewport = viewport
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        i18n::t("app.title"),
        options,
        Box::new(|cc| {
            theme::configure(&cc.egui_ctx);

            Ok(Box::new(TerminalApp::new(adb_error)))
        }),
    )
}

/// Installs a stderr `tracing` subscriber.
/// Uses `RUST_LOG` when set; otherwise `ai_insight=info,android_dashboard=info`.
fn init_tracing() {
    use tracing_subscriber::EnvFilter;

    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("ai_insight=info,android_dashboard=info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(true)
        .init();
}
