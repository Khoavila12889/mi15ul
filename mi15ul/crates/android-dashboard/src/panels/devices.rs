use adb_client::DeviceState;
use eframe::egui;

use crate::i18n;
use crate::roster::DeviceRoster;
use crate::theme;
use crate::ui_elements;

pub enum DevicesAction {
    Refresh,
    Select(String),
    OpenWifiDebug,
}

pub fn devices_panel(
    ui: &mut egui::Ui,
    roster: &DeviceRoster,
    icon: Option<egui::ImageSource<'static>>,
) -> Option<DevicesAction> {
    let mut refresh = false;
    let mut open_wifi_header = false;
    let mut open_wifi_body = false;
    let mut selected = None;
    let refreshed_at = roster.devices_refreshed_at;
    let list_job_in_flight = roster.list_job_in_flight;

    ui_elements::panel_with_custom_footer(
        ui,
        icon,
        i18n::t("panel.devices"),
        |ui| {
            if ui_elements::header_action(
                ui,
                "Wi-Fi Debug…",
                "Mở bảng Kết nối thiết bị qua Wi-Fi Debug (QR / Mã 6 số / Quét LAN)",
            ) {
                open_wifi_header = true;
            }
        },
        |ui| {
            selected = show_devices_body(ui, roster, &mut open_wifi_body);
        },
        |ui| {
            refresh = ui_elements::devices_footer(ui, refreshed_at, list_job_in_flight);
        },
    );

    if open_wifi_header || open_wifi_body {
        Some(DevicesAction::OpenWifiDebug)
    } else if refresh {
        Some(DevicesAction::Refresh)
    } else {
        selected.map(DevicesAction::Select)
    }
}

fn show_devices_body(
    ui: &mut egui::Ui,
    roster: &DeviceRoster,
    open_wifi: &mut bool,
) -> Option<String> {
    if let Some(error) = &roster.adb_error {
        ui_elements::error_label(ui, i18n::t("devices.adb_not_available"));
        ui.label(i18n::adb_error_vi(error));
        return None;
    }

    if let Some(error) = &roster.list_error {
        ui_elements::error_label(ui, i18n::adb_error_vi(error));
    }

    if roster.devices.is_empty() {
        if roster.list_job_in_flight {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    egui::RichText::new("Đang quét thiết bị ADB (USB & Wi-Fi)...")
                        .color(theme::colors::LOG_INFO),
                );
            });
        } else {
            ui.label(i18n::t("devices.none_found"));
            ui.label(i18n::t("devices.connect_hint"));
            ui.add_space(6.0);
            if ui_elements::pulsing_cta_button(
                ui,
                "Kết nối qua Wi-Fi Debug (QR / Mã 6 số)…",
                theme::colors::ACCENT_CYAN,
                true,
            )
            .clicked()
            {
                *open_wifi = true;
            }
        }
        return None;
    }

    let mut selected = None;
    egui::ScrollArea::vertical()
        .id_salt(egui::Id::new("device_list"))
        .auto_shrink([false, false])
        .max_height(ui.available_height())
        .show(ui, |ui| {
            ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                for device in &roster.devices {
                    let is_selected =
                        roster.selected_serial.as_deref() == Some(device.serial.as_str());
                    let model = if device.model.is_empty() {
                        &device.serial
                    } else {
                        &device.model
                    };
                    let is_wifi = device.is_wireless();
                    let conn_tag = if is_wifi { "Wi-Fi" } else { "USB" };
                    let conn_color = if is_wifi {
                        theme::colors::ACCENT_CYAN
                    } else {
                        theme::colors::ACCENT_GREEN
                    };

                    let fill = if is_selected {
                        theme::colors::BG_WIDGET
                    } else {
                        theme::colors::SURFACE_SUBCARD
                    };
                    let stroke = if is_selected {
                        egui::Stroke::new(1.5, conn_color)
                    } else {
                        egui::Stroke::new(1.0, theme::colors::BORDER_SUBTLE)
                    };

                    let frame_resp = egui::Frame::NONE
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(egui::CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui_elements::status_pill(ui, conn_tag, conn_color);
                                ui.label(
                                    egui::RichText::new(model)
                                        .strong()
                                        .color(if is_selected {
                                            theme::colors::OFF_WHITE
                                        } else {
                                            theme::colors::HEADER_ICON
                                        }),
                                );
                            });
                            if device.state == DeviceState::Device {
                                ui.small(
                                    egui::RichText::new(device.display_details())
                                        .color(theme::colors::TEXT_MUTED),
                                );
                                ui.small(
                                    egui::RichText::new(i18n::t("devices.adb_connected"))
                                        .color(theme::colors::ACCENT_GREEN),
                                );
                            } else {
                                ui.small(
                                    egui::RichText::new(format!(
                                        "{} ({})",
                                        device.serial,
                                        i18n::device_state(&device.state)
                                    ))
                                    .color(theme::colors::ACCENT_AMBER),
                                );
                                ui.small(match &device.state {
                                    DeviceState::Offline => i18n::t("devices.hint_offline"),
                                    DeviceState::Unauthorized => {
                                        i18n::t("devices.hint_unauthorized")
                                    }
                                    _ => i18n::t("devices.hint_other"),
                                });
                            }
                        });

                    if device.state == DeviceState::Device {
                        let click = frame_resp
                            .response
                            .interact(egui::Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if click.clicked() && !is_selected {
                            selected = Some(device.serial.clone());
                        }
                    }
                    ui.add_space(4.0);
                }
            });
        });
    selected
}
