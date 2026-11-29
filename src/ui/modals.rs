use eframe::egui::{self, RichText, Rounding, Stroke, Vec2};

use crate::theme::DrustColors;
use crate::ui::DrustCastApp;

pub fn render_modals(app: &mut DrustCastApp, ctx: &egui::Context) {
    if app.show_wifi_modal {
        render_wifi_connect_modal(app, ctx);
    }
    if app.show_adb_modal {
        render_adb_path_modal(app, ctx);
    }
}

fn render_wifi_connect_modal(app: &mut DrustCastApp, ctx: &egui::Context) {
    let mut open = app.show_wifi_modal;
    let mut submit_now = false;
    let mut cancel_clicked = false;
    let mut clicked_recent: Option<String> = None;

    egui::Window::new("Connect via Wi-Fi")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(Vec2::new(380.0, 0.0))
        .frame(
            egui::Frame::window(&ctx.style())
                .fill(DrustColors::BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                .rounding(Rounding::same(10.0))
                .inner_margin(egui::Margin::same(20.0)),
        )
        .show(ctx, |ui| {
            ui.label(
                RichText::new("Device IP Address and Port")
                    .size(13.0)
                    .color(DrustColors::TEXT_PRIMARY),
            );
            ui.add_space(4.0);

            let input_resp = ui.add_sized(
                Vec2::new(ui.available_width(), 32.0),
                egui::TextEdit::singleline(&mut app.wifi_input)
                    .font(egui::TextStyle::Monospace)
                    .hint_text("192.168.1.50:5555")
                    .interactive(!app.wifi_connecting),
            );

            if input_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                submit_now = true;
            }

            ui.add_space(4.0);
            ui.label(
                RichText::new("Port defaults to 5555 if omitted.")
                    .size(11.5)
                    .color(DrustColors::TEXT_MUTED),
            );

            if !app.config.recent_wifi_ips.is_empty() {
                ui.add_space(12.0);
                ui.label(
                    RichText::new("Recent connections")
                        .size(12.0)
                        .color(DrustColors::TEXT_SECONDARY),
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for ip in &app.config.recent_wifi_ips {
                        let chip = egui::Button::new(
                            RichText::new(ip)
                                .monospace()
                                .size(12.0)
                                .color(DrustColors::TEXT_PRIMARY),
                        )
                        .fill(DrustColors::BG_ELEVATED)
                        .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                        .rounding(Rounding::same(4.0));
                        if ui.add_enabled(!app.wifi_connecting, chip).clicked() {
                            clicked_recent = Some(ip.clone());
                        }
                    }
                });
            }

            if let Some(ref err) = app.wifi_error {
                ui.add_space(10.0);
                egui::Frame::none()
                    .fill(DrustColors::STATUS_RED_BG)
                    .stroke(Stroke::new(1.0_f32, DrustColors::STATUS_RED_BORDER))
                    .rounding(Rounding::same(6.0))
                    .inner_margin(egui::Margin::same(8.0))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(err)
                                .size(12.0)
                                .color(DrustColors::STATUS_RED),
                        );
                    });
            }

            ui.add_space(16.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let connect_btn = egui::Button::new(
                    RichText::new(if app.wifi_connecting {
                        "Connecting..."
                    } else {
                        "Connect"
                    })
                    .size(13.0)
                    .strong()
                    .color(DrustColors::TEXT_ON_ACCENT),
                )
                .fill(DrustColors::ACCENT_PRIMARY)
                .stroke(Stroke::NONE)
                .rounding(Rounding::same(6.0))
                .min_size(Vec2::new(104.0, 32.0));

                if ui.add_enabled(!app.wifi_connecting, connect_btn).clicked() {
                    submit_now = true;
                }

                if app.wifi_connecting {
                    ui.add(egui::Spinner::new().size(16.0).color(DrustColors::ACCENT_TEXT));
                }

                let cancel_btn = egui::Button::new(
                    RichText::new("Cancel")
                        .size(13.0)
                        .color(DrustColors::TEXT_PRIMARY),
                )
                .fill(DrustColors::BG_ELEVATED)
                .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                .rounding(Rounding::same(6.0))
                .min_size(Vec2::new(76.0, 32.0));

                if ui.add(cancel_btn).clicked() {
                    cancel_clicked = true;
                }
            });
        });

    if cancel_clicked {
        open = false;
    }

    if let Some(ip) = clicked_recent {
        app.wifi_input = ip.clone();
        app.start_wifi_connect(&ip);
    } else if submit_now && !app.wifi_connecting {
        let input = app.wifi_input.clone();
        app.start_wifi_connect(&input);
    }

    if !open {
        app.show_wifi_modal = false;
        app.wifi_error = None;
    }
}

fn render_adb_path_modal(app: &mut DrustCastApp, ctx: &egui::Context) {
    let mut open = app.show_adb_modal;
    let mut pick_adb = false;

    egui::Window::new("ADB Path Configuration")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(Vec2::new(420.0, 0.0))
        .frame(
            egui::Frame::window(&ctx.style())
                .fill(DrustColors::BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                .rounding(Rounding::same(10.0))
                .inner_margin(egui::Margin::same(20.0)),
        )
        .show(ctx, |ui| {
            ui.label(
                RichText::new("Current adb.exe Path")
                    .size(13.0)
                    .color(DrustColors::TEXT_PRIMARY),
            );
            ui.add_space(6.0);

            let current_display = app
                .adb_path
                .as_ref()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| "Not found".to_string());

            egui::Frame::none()
                .fill(DrustColors::BG_PANEL)
                .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE))
                .rounding(Rounding::same(5.0))
                .inner_margin(egui::Margin::same(8.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(current_display)
                            .monospace()
                            .size(12.0)
                            .color(DrustColors::TEXT_SECONDARY),
                    );
                });

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let locate_btn = egui::Button::new(
                    RichText::new("Locate adb.exe...")
                        .size(13.0)
                        .strong()
                        .color(DrustColors::TEXT_ON_ACCENT),
                )
                .fill(DrustColors::ACCENT_PRIMARY)
                .stroke(Stroke::NONE)
                .rounding(Rounding::same(6.0))
                .min_size(Vec2::new(136.0, 32.0));
                if ui.add(locate_btn).clicked() {
                    pick_adb = true;
                }

                ui.hyperlink_to(
                    RichText::new("Download Platform Tools")
                        .size(12.5)
                        .color(DrustColors::ACCENT_TEXT),
                    "https://developer.android.com/tools/releases/platform-tools",
                );
            });
        });

    if pick_adb {
        app.open_adb_file_picker();
    }
    if !open {
        app.show_adb_modal = false;
    }
}
