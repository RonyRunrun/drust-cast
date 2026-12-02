use eframe::egui::{self, Color32, RichText, Rounding, Stroke, Vec2};
use qrcode::{Color as QrColor, QrCode};

use crate::theme::DrustColors;
use crate::ui::{DrustCastApp, PairMode, WifiModalTab};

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
    let mut submit_connect = false;
    let mut submit_pair = false;
    let mut cancel_clicked = false;
    let mut clicked_recent: Option<String> = None;
    let mut regenerate_qr = false;
    let mut reset_adb_clicked = false;

    let busy = app.wifi_connecting || app.wifi_pairing || app.adb_resetting;

    egui::Window::new("Connect via Wi-Fi")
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
            // Top segmented tab bar: Connect (IP:PORT) | Pair Device (Android 11+)
            egui::Frame::none()
                .fill(DrustColors::BG_RAIL)
                .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE))
                .rounding(Rounding::same(8.0))
                .inner_margin(egui::Margin::same(3.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let tab_w = (ui.available_width() - 6.0) * 0.5;
                        for (tab, label) in [
                            (WifiModalTab::Connect, "Connect (IP:PORT)"),
                            (WifiModalTab::Pair, "Pair Device (Android 11+)"),
                        ] {
                            let active = app.wifi_modal_tab == tab;
                            let btn = egui::Button::new(
                                RichText::new(label)
                                    .size(12.0)
                                    .strong()
                                    .color(if active {
                                        DrustColors::ACCENT_TEXT
                                    } else {
                                        DrustColors::TEXT_SECONDARY
                                    }),
                            )
                            .fill(if active {
                                DrustColors::NAV_ACTIVE_BG
                            } else {
                                Color32::TRANSPARENT
                            })
                            .stroke(if active {
                                Stroke::new(1.0_f32, DrustColors::NAV_ACTIVE_BORDER)
                            } else {
                                Stroke::NONE
                            })
                            .rounding(Rounding::same(6.0))
                            .min_size(Vec2::new(tab_w, 28.0));

                            if ui.add_enabled(!busy, btn).clicked() && !active {
                                app.wifi_modal_tab = tab;
                                app.wifi_error = None;
                            }
                        }
                    });
                });

            ui.add_space(14.0);

            match app.wifi_modal_tab {
                WifiModalTab::Connect => {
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
                            .interactive(!busy),
                    );

                    if input_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        submit_connect = true;
                    }

                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Port defaults to 5555 if omitted. For Android 11+ Wireless Debugging, enter the connect port shown on your phone.")
                            .size(11.5)
                            .color(DrustColors::TEXT_MUTED),
                    );

                    // Auto-discovered Android 11+ Wireless Debugging devices via ADB mDNS (1-Click Connect)
                    if !app.mdns_connect_services.is_empty() {
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new("Discovered on Wi-Fi (1-Click Connect)")
                                .size(12.0)
                                .strong()
                                .color(DrustColors::STATUS_GREEN),
                        );
                        ui.add_space(4.0);
                        for svc in &app.mdns_connect_services {
                            let label = format!("Connect  {}", svc.endpoint);
                            let btn = egui::Button::new(
                                RichText::new(label)
                                    .monospace()
                                    .size(12.0)
                                    .strong()
                                    .color(DrustColors::STATUS_GREEN),
                            )
                            .fill(DrustColors::STATUS_GREEN_BG)
                            .stroke(Stroke::new(1.0_f32, DrustColors::STATUS_GREEN_BORDER))
                            .rounding(Rounding::same(6.0))
                            .min_size(Vec2::new(ui.available_width(), 30.0));
                            if ui.add_enabled(!busy, btn).clicked() {
                                clicked_recent = Some(svc.endpoint.clone());
                            }
                            ui.add_space(4.0);
                        }
                    }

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
                                if ui.add_enabled(!busy, chip).clicked() {
                                    clicked_recent = Some(ip.clone());
                                }
                            }
                        });
                    }
                }
                WifiModalTab::Pair => {
                    // Sub-mode pills: 6-Digit Code | QR Code
                    ui.horizontal(|ui| {
                        for (mode, label) in [
                            (PairMode::Code, "6-Digit Code"),
                            (PairMode::Qr, "QR Code"),
                        ] {
                            let active = app.wifi_pair_mode == mode;
                            let btn = egui::Button::new(
                                RichText::new(label)
                                    .size(12.0)
                                    .strong()
                                    .color(if active {
                                        DrustColors::TEXT_ON_ACCENT
                                    } else {
                                        DrustColors::TEXT_SECONDARY
                                    }),
                            )
                            .fill(if active {
                                DrustColors::ACCENT_PRIMARY
                            } else {
                                DrustColors::BG_ELEVATED
                            })
                            .stroke(if active {
                                Stroke::NONE
                            } else {
                                Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT)
                            })
                            .rounding(Rounding::same(6.0))
                            .min_size(Vec2::new(108.0, 28.0));

                            if ui.add_enabled(!busy, btn).clicked() && !active {
                                app.wifi_pair_mode = mode;
                                app.wifi_error = None;
                            }
                        }
                    });

                    ui.add_space(10.0);

                    match app.wifi_pair_mode {
                        PairMode::Code => {
                            ui.label(
                                RichText::new(
                                    "Phone: Developer Options -> Wireless debugging -> Pair device with pairing code",
                                )
                                .size(11.5)
                                .color(DrustColors::TEXT_SECONDARY),
                            );
                            ui.add_space(10.0);

                            ui.label(
                                RichText::new("Pairing IP Address & Port")
                                    .size(12.5)
                                    .color(DrustColors::TEXT_PRIMARY),
                            );
                            ui.add_space(4.0);
                            let ep_resp = ui.add_sized(
                                Vec2::new(ui.available_width(), 32.0),
                                egui::TextEdit::singleline(&mut app.wifi_pair_endpoint_input)
                                    .font(egui::TextStyle::Monospace)
                                    .hint_text("192.168.1.50:37123")
                                    .interactive(!busy),
                            );

                            ui.add_space(10.0);
                            ui.label(
                                RichText::new("6-Digit Pairing Code")
                                    .size(12.5)
                                    .color(DrustColors::TEXT_PRIMARY),
                            );
                            ui.add_space(4.0);
                            let code_resp = ui.add_sized(
                                Vec2::new(180.0, 32.0),
                                egui::TextEdit::singleline(&mut app.wifi_pair_code_input)
                                    .font(egui::TextStyle::Monospace)
                                    .hint_text("482910")
                                    .interactive(!busy),
                            );

                            if (ep_resp.lost_focus() || code_resp.lost_focus())
                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                            {
                                submit_pair = true;
                            }

                            ui.add_space(10.0);
                            egui::Frame::none()
                                .fill(DrustColors::STATUS_BLUE_BG)
                                .stroke(Stroke::new(1.0_f32, DrustColors::STATUS_BLUE_BORDER))
                                .rounding(Rounding::same(6.0))
                                .inner_margin(egui::Margin::same(8.0))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(
                                            "After pairing succeeds, Drust Cast auto-discovers the connect port via ADB mDNS and connects automatically.",
                                        )
                                        .size(11.5)
                                        .color(DrustColors::STATUS_BLUE),
                                    );
                                });
                        }
                        PairMode::Qr => {
                            ui.vertical_centered(|ui| {
                                render_qr_code_card(ui, &app.qr_pair_session.payload, 204.0);
                                ui.add_space(10.0);
                                ui.label(
                                    RichText::new(&app.qr_mdns_status)
                                        .size(11.5)
                                        .strong()
                                        .color(DrustColors::STATUS_GREEN),
                                );
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(
                                        "Phone: Wireless debugging -> Pair device with QR code (Windows Wi-Fi should be Private)",
                                    )
                                    .size(11.0)
                                    .color(DrustColors::TEXT_SECONDARY),
                                );
                                if !app.mdns_connect_services.is_empty() {
                                    ui.add_space(8.0);
                                    ui.label(
                                        RichText::new(
                                            "Already paired device found — click to connect immediately:",
                                        )
                                        .size(11.0)
                                        .strong()
                                        .color(DrustColors::ACCENT_TEXT),
                                    );
                                    ui.add_space(4.0);
                                    for svc in &app.mdns_connect_services {
                                        let btn = egui::Button::new(
                                            RichText::new(format!("Connect  {}", svc.endpoint))
                                                .monospace()
                                                .size(12.0)
                                                .strong()
                                                .color(DrustColors::STATUS_GREEN),
                                        )
                                        .fill(DrustColors::STATUS_GREEN_BG)
                                        .stroke(Stroke::new(
                                            1.0_f32,
                                            DrustColors::STATUS_GREEN_BORDER,
                                        ))
                                        .rounding(Rounding::same(6.0))
                                        .min_size(Vec2::new(240.0, 30.0));
                                        if ui.add_enabled(!busy, btn).clicked() {
                                            clicked_recent = Some(svc.endpoint.clone());
                                        }
                                        ui.add_space(4.0);
                                    }
                                }
                            });
                        }
                    }
                }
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
            ui.horizontal(|ui| {
                if app.wifi_modal_tab == WifiModalTab::Pair && app.wifi_pair_mode == PairMode::Qr {
                    let regen_btn = egui::Button::new(
                        RichText::new("Regenerate QR")
                            .size(12.0)
                            .color(DrustColors::TEXT_PRIMARY),
                    )
                    .fill(DrustColors::BG_ELEVATED)
                    .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                    .rounding(Rounding::same(6.0))
                    .min_size(Vec2::new(112.0, 32.0));
                    if ui.add_enabled(!busy, regen_btn).clicked() {
                        regenerate_qr = true;
                    }
                }

                let can_reset = app.active_session.is_none() && !busy;
                let reset_btn = egui::Button::new(
                    RichText::new(if app.adb_resetting {
                        "Resetting..."
                    } else {
                        "Reset ADB"
                    })
                    .size(12.0)
                    .color(DrustColors::TEXT_SECONDARY),
                )
                .fill(DrustColors::BG_PANEL)
                .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE))
                .rounding(Rounding::same(6.0))
                .min_size(Vec2::new(86.0, 32.0));
                if ui
                    .add_enabled(can_reset, reset_btn)
                    .on_hover_text(
                        "Restart ADB daemon to refresh mDNS discovery after switching Wi-Fi networks.",
                    )
                    .on_disabled_hover_text("Stop active cast before resetting ADB")
                    .clicked()
                {
                    reset_adb_clicked = true;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    match (app.wifi_modal_tab, app.wifi_pair_mode) {
                        (WifiModalTab::Connect, _) => {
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

                            if ui.add_enabled(!busy, connect_btn).clicked() {
                                submit_connect = true;
                            }
                        }
                        (WifiModalTab::Pair, PairMode::Code) => {
                            let pair_btn = egui::Button::new(
                                RichText::new(if app.wifi_pairing {
                                    "Pairing..."
                                } else {
                                    "Pair Device"
                                })
                                .size(13.0)
                                .strong()
                                .color(DrustColors::TEXT_ON_ACCENT),
                            )
                            .fill(DrustColors::ACCENT_PRIMARY)
                            .stroke(Stroke::NONE)
                            .rounding(Rounding::same(6.0))
                            .min_size(Vec2::new(112.0, 32.0));

                            if ui.add_enabled(!busy, pair_btn).clicked() {
                                submit_pair = true;
                            }
                        }
                        (WifiModalTab::Pair, PairMode::Qr) => {}
                    }

                    if busy {
                        ui.add(egui::Spinner::new().size(16.0).color(DrustColors::ACCENT_TEXT));
                    }

                    let cancel_label = if app.wifi_modal_tab == WifiModalTab::Pair
                        && app.wifi_pair_mode == PairMode::Qr
                    {
                        "Close"
                    } else {
                        "Cancel"
                    };
                    let cancel_btn = egui::Button::new(
                        RichText::new(cancel_label)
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
        });

    if cancel_clicked {
        open = false;
    }

    if regenerate_qr {
        app.regenerate_qr_pair();
    }
    if reset_adb_clicked {
        app.trigger_reset_adb_server();
    }

    if let Some(ip) = clicked_recent {
        app.wifi_input = ip.clone();
        app.start_wifi_connect(&ip);
    } else if submit_connect && !busy {
        let input = app.wifi_input.clone();
        app.start_wifi_connect(&input);
    } else if submit_pair && !busy {
        let ep = app.wifi_pair_endpoint_input.clone();
        let code = app.wifi_pair_code_input.clone();
        app.start_wifi_pair(&ep, &code);
    }

    if !open {
        app.close_wifi_modal();
    } else {
        app.set_wifi_modal_mdns_watch(true);
        let should_watch_qr =
            app.wifi_modal_tab == WifiModalTab::Pair && app.wifi_pair_mode == PairMode::Qr;
        app.set_qr_pair_watch(should_watch_qr);
    }
}

fn render_qr_code_card(ui: &mut egui::Ui, payload: &str, card_size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(card_size), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(8.0), Color32::WHITE);
    painter.rect_stroke(
        rect,
        Rounding::same(8.0),
        Stroke::new(2.0_f32, DrustColors::ACCENT_PRIMARY),
    );

    let Ok(code) = QrCode::new(payload.as_bytes()) else {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "QR Error",
            egui::FontId::proportional(12.0),
            Color32::BLACK,
        );
        return;
    };

    let width = code.width();
    let pad = 18.0;
    let inner = rect.shrink(pad);
    let cell = (inner.width() / width as f32).floor().max(1.0);
    let grid_size = cell * width as f32;
    let origin = egui::pos2(
        inner.center().x - grid_size * 0.5,
        inner.center().y - grid_size * 0.5,
    );

    for y in 0..width {
        for x in 0..width {
            if code[(x, y)] == QrColor::Dark {
                let min = egui::pos2(origin.x + x as f32 * cell, origin.y + y as f32 * cell);
                let module_rect = egui::Rect::from_min_size(min, Vec2::splat(cell));
                painter.rect_filled(module_rect, Rounding::ZERO, Color32::BLACK);
            }
        }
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
