use std::time::Instant;

use eframe::egui::{self, pos2, vec2, Color32, Margin, Rect, RichText, Rounding, Sense, Stroke, Vec2};

use crate::adb::{AndroidDevice, DeviceConnection, DeviceState};
use crate::config::{ScreenOrientation, ViewportMode};
use crate::diagnostics::{self, LogLevel};
use crate::presets::{AudioCodec, EncodingProfile, MaxResolution, PresetId, VideoCodec};
use crate::session::{AudioStatus, SessionPhase};
use crate::theme::DrustColors;
use crate::ui::{icons, viewport, DrustCastApp, NavTab, ToastTone};

pub fn render_control_hub(app: &mut DrustCastApp, ctx: &egui::Context) {
    let win_width = ctx.screen_rect().width();
    let compact_rail = win_width < 800.0;
    let narrow = win_width < 600.0;
    let compact_header = win_width < 700.0;

    let outer_pad = if narrow { 8.0 } else { 14.0 };
    let panel_gap = if narrow { 8.0 } else { 12.0 };
    let rail_width = if narrow {
        52.0
    } else if compact_rail {
        56.0
    } else {
        184.0
    };

    // Deep Obsidian outer canvas with breathing margin on all 4 sides (Concept 2 framed shell)
    egui::CentralPanel::default()
        .frame(
            egui::Frame::none()
                .fill(Color32::from_rgb(7, 9, 14))
                .inner_margin(Margin::same(outer_pad)),
        )
        .show(ctx, |ui| {
            let full_rect = ui.available_rect_before_wrap();
            let rail_rect = Rect::from_min_size(full_rect.min, vec2(rail_width, full_rect.height()));
            let main_left = (rail_rect.right() + panel_gap).min(full_rect.right());
            let main_rect =
                Rect::from_min_max(pos2(main_left, full_rect.top()), full_rect.max);

            // 1. Left Floating Glass Navigation Rail Card (rounded 12px, clean frosted glass)
            icons::paint_soft_shadow(ui.painter(), rail_rect, 12.0);
            icons::paint_glass_card(
                ui.painter(),
                rail_rect,
                12.0,
                DrustColors::BG_RAIL,
                DrustColors::BORDER_DEFAULT,
                false,
            );
            let rail_inner = rail_rect.shrink2(vec2(if compact_rail { 6.0 } else { 12.0 }, 14.0));
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rail_inner), |ui| {
                render_nav_rail_contents(app, ui, compact_rail);
            });

            // 2. Right Floating Glass Main Workspace Card (rounded 12px, integrated 50px header)
            icons::paint_soft_shadow(ui.painter(), main_rect, 12.0);
            ui.painter()
                .rect_filled(main_rect, Rounding::same(12.0), DrustColors::BG_CANVAS);

            let header_h = 50.0_f32.min(main_rect.height());
            let header_rect = Rect::from_min_size(main_rect.min, vec2(main_rect.width(), header_h));
            let body_rect = Rect::from_min_max(
                pos2(main_rect.left(), header_rect.bottom()),
                main_rect.max,
            );

            // Integrated frosted glass header band at top of Right Card
            ui.painter().rect_filled(
                header_rect,
                Rounding {
                    nw: 12.0,
                    ne: 12.0,
                    sw: 0.0,
                    se: 0.0,
                },
                DrustColors::BG_PANEL,
            );
            // Smooth rounded vertical glass sheen across header (exact 12px top corner fit!)
            icons::paint_rounded_vertical_gradient(
                ui.painter(),
                header_rect.shrink(0.5),
                Rounding {
                    nw: 11.5,
                    ne: 11.5,
                    sw: 0.0,
                    se: 0.0,
                },
                Color32::from_rgba_unmultiplied(226, 238, 255, 12),
                Color32::TRANSPARENT,
            );
            // Hairline divider between integrated header and workspace body
            ui.painter().line_segment(
                [
                    pos2(header_rect.left() + 1.0, header_rect.bottom()),
                    pos2(header_rect.right() - 1.0, header_rect.bottom()),
                ],
                Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE),
            );

            // Outer 1px glass border + 1px specular top highlight around the whole Right Card
            ui.painter().rect_stroke(
                main_rect,
                Rounding::same(12.0),
                Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT),
            );
            ui.painter().line_segment(
                [
                    pos2(main_rect.left() + 10.0, main_rect.top() + 0.75),
                    pos2(main_rect.right() - 10.0, main_rect.top() + 0.75),
                ],
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(241, 245, 249, 44)),
            );

            // Render Top Header contents inside header_rect
            ui.allocate_new_ui(
                egui::UiBuilder::new().max_rect(header_rect.shrink2(vec2(16.0, 8.0))),
                |ui| {
                    render_top_header_contents(app, ui, compact_header);
                },
            );

            // Render Active Workspace Tab inside body_rect
            let body_pad = if narrow { 10.0 } else { 16.0 };
            ui.allocate_new_ui(
                egui::UiBuilder::new().max_rect(body_rect.shrink(body_pad)),
                |ui| match app.active_tab {
                    NavTab::Stage => render_stage_tab(app, ui, ctx, narrow),
                    NavTab::Video => render_video_tab(app, ui, ctx, win_width),
                    NavTab::Audio => render_audio_tab(app, ui),
                    NavTab::Settings => render_settings_tab(app, ui, narrow),
                },
            );
        });
}

// ============================================================================
// 1. Left Navigation Rail Contents
// ============================================================================

fn render_nav_rail_contents(app: &mut DrustCastApp, ui: &mut egui::Ui, compact: bool) {
    let mut stop_clicked = false;
    {
        // Brand Header pinned cleanly at top of sidebar (28px free-standing emblem + bold "Drust Cast")
        if compact {
            ui.vertical_centered(|ui| {
                let (mark_rect, resp) =
                    ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                icons::paint_brand_mark(ui.painter(), mark_rect);
                resp.on_hover_text(format!("Drust Cast v{}", env!("CARGO_PKG_VERSION")));
            });
        } else {
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 32.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    let (mark_rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                    icons::paint_brand_mark(ui.painter(), mark_rect);
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(
                            RichText::new("Drust Cast")
                                .size(15.5)
                                .strong()
                                .color(DrustColors::TEXT_PRIMARY),
                        );
                        ui.label(
                            RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                                .monospace()
                                .size(10.0)
                                .color(DrustColors::TEXT_MUTED),
                        );
                    });
                },
            );
        }

            ui.add_space(10.0);
            let div_rect = ui.available_rect_before_wrap();
            ui.painter().line_segment(
                [
                    pos2(div_rect.left(), div_rect.top()),
                    pos2(div_rect.right(), div_rect.top()),
                ],
                Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE),
            );
            ui.add_space(10.0);

            // 4 Navigation Items
            for tab in NavTab::ALL {
                let active = app.active_tab == tab;
                let row_size = vec2(ui.available_width(), 36.0);
                let (row_rect, resp) = ui.allocate_exact_size(row_size, Sense::click());

                let hovered = resp.hovered();
                if active {
                    icons::paint_glass_card(
                        ui.painter(),
                        row_rect,
                        8.0,
                        DrustColors::NAV_ACTIVE_BG,
                        DrustColors::NAV_ACTIVE_BORDER,
                        true,
                    );
                    // Clean 3px solid #22D3EE left indicator bar inset cleanly inside the pill
                    let bar_rect = Rect::from_min_size(
                        pos2(row_rect.left() + 2.0, row_rect.center().y - 9.0),
                        vec2(3.0, 18.0),
                    );
                    ui.painter().rect_filled(
                        bar_rect,
                        Rounding::same(1.5),
                        DrustColors::NAV_ACTIVE_BAR,
                    );
                } else if hovered {
                    ui.painter().rect_filled(
                        row_rect,
                        Rounding::same(8.0),
                        DrustColors::NAV_HOVER_BG,
                    );
                }

                let icon_color = if active {
                    DrustColors::NAV_ICON_ACTIVE
                } else if hovered {
                    DrustColors::TEXT_PRIMARY
                } else {
                    DrustColors::NAV_ICON_INACTIVE
                };
                let text_color = if active || hovered {
                    DrustColors::TEXT_PRIMARY
                } else {
                    DrustColors::TEXT_SECONDARY
                };

                let icon_rect = if compact {
                    Rect::from_center_size(row_rect.center(), vec2(16.0, 16.0))
                } else {
                    Rect::from_center_size(
                        pos2(row_rect.left() + 18.0, row_rect.center().y),
                        vec2(16.0, 16.0),
                    )
                };

                match tab {
                    NavTab::Stage => icons::paint_nav_stage(ui.painter(), icon_rect, icon_color),
                    NavTab::Video => icons::paint_nav_video(ui.painter(), icon_rect, icon_color),
                    NavTab::Audio => icons::paint_nav_audio(ui.painter(), icon_rect, icon_color),
                    NavTab::Settings => {
                        icons::paint_nav_settings(ui.painter(), icon_rect, icon_color)
                    }
                }

                if !compact {
                    let text_pos = pos2(row_rect.left() + 36.0, row_rect.center().y);
                    let font_id = egui::FontId::proportional(13.0);
                    ui.painter().text(
                        text_pos,
                        egui::Align2::LEFT_CENTER,
                        tab.label(),
                        font_id,
                        text_color,
                    );
                }

                if resp.clicked() {
                    app.active_tab = tab;
                }
                if compact {
                    resp.on_hover_text(tab.label());
                }

                ui.add_space(4.0);
            }

            // Persistent Live Session Footer pinned to bottom of rail
            if let Some(ref session) = app.active_session {
                let phase = session.phase();
                let tel = session.telemetry();
                let model = session.device.model.clone();

                let (dot_color, border_color) = match phase {
                    SessionPhase::Streaming => (
                        DrustColors::STATUS_GREEN,
                        DrustColors::STATUS_GREEN_BORDER,
                    ),
                    SessionPhase::Connecting { .. } => (
                        DrustColors::STATUS_BLUE,
                        DrustColors::STATUS_BLUE_BORDER,
                    ),
                    SessionPhase::Reconnecting { .. } | SessionPhase::Error(_) => (
                        DrustColors::STATUS_RED,
                        DrustColors::STATUS_RED_BORDER,
                    ),
                    SessionPhase::Idle => (
                        DrustColors::TEXT_MUTED,
                        DrustColors::BORDER_SUBTLE,
                    ),
                };

                ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                    if compact {
                        // Compact Stop square button
                        let (stop_rect, stop_resp) =
                            ui.allocate_exact_size(vec2(36.0, 28.0), Sense::click());
                        let fill = if stop_resp.hovered() {
                            DrustColors::DANGER_BTN_HOVER
                        } else {
                            DrustColors::DANGER_BTN
                        };
                        ui.painter()
                            .rect_filled(stop_rect, Rounding::same(6.0), fill);
                        icons::paint_stop_square(
                            ui.painter(),
                            stop_rect,
                            DrustColors::TEXT_ON_DANGER,
                        );
                        if stop_resp.on_hover_text("Stop Casting").clicked() {
                            stop_clicked = true;
                        }

                        ui.add_space(6.0);

                        // Compact Live status tile (click -> Stage)
                        let is_hot = app
                            .battery_thermal
                            .map(|b| b.is_overheat())
                            .unwrap_or(false);
                        let compact_dot = if is_hot {
                            DrustColors::STATUS_RED
                        } else {
                            dot_color
                        };
                        let compact_border = if is_hot {
                            DrustColors::STATUS_RED
                        } else {
                            border_color
                        };
                        let (tile_rect, tile_resp) =
                            ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
                        ui.painter().rect(
                            tile_rect,
                            Rounding::same(8.0),
                            DrustColors::BG_SURFACE,
                            Stroke::new(1.0_f32, compact_border),
                        );
                        ui.painter()
                            .circle_filled(tile_rect.center(), 4.5, compact_dot);
                        let bat_tip = app
                            .battery_thermal
                            .map(|b| {
                                if b.is_overheat() {
                                    format!(
                                        "\n{} {}% · {:.1}°C (OVERHEAT > 44°C)",
                                        b.prefix(),
                                        b.level_pct,
                                        b.temp_c
                                    )
                                } else {
                                    format!("\n{} {}% · {:.1}°C", b.prefix(), b.level_pct, b.temp_c)
                                }
                            })
                            .unwrap_or_default();
                        let tip = format!(
                            "{}\n{:.0} FPS · {} ms{}\nClick to view Stage",
                            model, tel.fps, tel.latency_ms, bat_tip
                        );
                        if tile_resp.on_hover_text(tip).clicked() {
                            app.active_tab = NavTab::Stage;
                        }
                    } else {
                        ui.add_space(12.0);
                        let (vu_l, vu_r) = tel.audio_levels;
                        let card_w = ui.available_width();
                        let is_hot = app
                            .battery_thermal
                            .map(|b| b.is_overheat())
                            .unwrap_or(false);
                        let card_border = if is_hot {
                            DrustColors::STATUS_RED
                        } else {
                            border_color
                        };
                        // Fixed compact height (172px) with explicit row heights & 10px bottom breathing room
                        // so Battery/Thermal pill, VU Meter, and Stop button align flush and never overflow.
                        ui.allocate_ui_with_layout(
                            vec2(card_w, 172.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                let card_rect = ui.available_rect_before_wrap();
                                icons::paint_glass_card(
                                    ui.painter(),
                                    card_rect,
                                    10.0,
                                    DrustColors::BG_SURFACE,
                                    card_border,
                                    false,
                                );

                                egui::Frame::none()
                                    .inner_margin(Margin::same(10.0))
                                    .show(ui, |ui| {
                                        let inner_w = (card_w - 20.0).max(80.0);
                                        ui.set_width(inner_w);
                                        ui.spacing_mut().item_spacing.y = 0.0;

                                        let upper_resp = ui
                                            .vertical(|ui| {
                                                ui.spacing_mut().item_spacing.y = 0.0;
                                                // Row 1: Emerald/Crimson live dot + "Live Status" header (16px)
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 6.0;
                                                    let (dot_r, _) = ui.allocate_exact_size(
                                                        vec2(7.0, 16.0),
                                                        Sense::hover(),
                                                    );
                                                    ui.painter().circle_filled(
                                                        dot_r.center(),
                                                        3.5,
                                                        if is_hot {
                                                            DrustColors::STATUS_RED
                                                        } else {
                                                            dot_color
                                                        },
                                                    );
                                                    ui.label(
                                                        RichText::new("Live Status")
                                                            .size(12.0)
                                                            .strong()
                                                            .color(DrustColors::TEXT_PRIMARY),
                                                    );
                                                });
                                                ui.add_space(4.0);
                                                // Row 2: Device model
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(&model)
                                                            .size(11.5)
                                                            .color(DrustColors::TEXT_SECONDARY),
                                                    )
                                                    .truncate(),
                                                );
                                                ui.add_space(3.0);
                                                // Row 3: Telemetry (FPS · ms)
                                                let meta = match phase {
                                                    SessionPhase::Streaming => format!(
                                                        "{:.0} FPS · {} ms",
                                                        tel.fps, tel.latency_ms
                                                    ),
                                                    SessionPhase::Connecting { .. } => {
                                                        "Connecting...".to_string()
                                                    }
                                                    SessionPhase::Reconnecting { .. } => {
                                                        "Reconnecting...".to_string()
                                                    }
                                                    _ => "Standby".to_string(),
                                                };
                                                ui.label(
                                                    RichText::new(meta)
                                                        .monospace()
                                                        .size(11.0)
                                                        .color(DrustColors::TEXT_MUTED),
                                                );
                                                ui.add_space(7.0);
                                                // Row 3b: Full-width Live Battery & Thermal Pill (22px exact, flush with VU & Stop)
                                                let (bat_text, bat_fg, bat_bg, bat_bd) =
                                                    if let Some(b) = app.battery_thermal {
                                                        match b.thermal_zone() {
                                                            crate::adb::ThermalZone::Overheat => (
                                                                format!(
                                                                    "{}% · {:.1}°C HOT!",
                                                                    b.level_pct, b.temp_c
                                                                ),
                                                                DrustColors::STATUS_RED,
                                                                DrustColors::STATUS_RED_BG,
                                                                DrustColors::STATUS_RED_BORDER,
                                                            ),
                                                            crate::adb::ThermalZone::Warm => (
                                                                format!(
                                                                    "{} {}% · {:.1}°C",
                                                                    b.prefix(),
                                                                    b.level_pct,
                                                                    b.temp_c
                                                                ),
                                                                DrustColors::STATUS_AMBER,
                                                                DrustColors::STATUS_AMBER_BG,
                                                                DrustColors::STATUS_AMBER_BORDER,
                                                            ),
                                                            crate::adb::ThermalZone::Normal => (
                                                                format!(
                                                                    "{} {}% · {:.1}°C",
                                                                    b.prefix(),
                                                                    b.level_pct,
                                                                    b.temp_c
                                                                ),
                                                                DrustColors::STATUS_GREEN,
                                                                DrustColors::STATUS_GREEN_BG,
                                                                DrustColors::STATUS_GREEN_BORDER,
                                                            ),
                                                        }
                                                    } else {
                                                        (
                                                            "BAT --% · --.-°C".to_string(),
                                                            DrustColors::TEXT_MUTED,
                                                            DrustColors::BG_ELEVATED,
                                                            DrustColors::BORDER_SUBTLE,
                                                        )
                                                    };
                                                let (bat_rect, _) = ui.allocate_exact_size(
                                                    vec2(inner_w, 22.0),
                                                    Sense::hover(),
                                                );
                                                ui.painter().rect(
                                                    bat_rect,
                                                    Rounding::same(5.0),
                                                    bat_bg,
                                                    Stroke::new(1.0_f32, bat_bd),
                                                );
                                                ui.painter().text(
                                                    bat_rect.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    bat_text,
                                                    egui::FontId::monospace(10.5),
                                                    bat_fg,
                                                );
                                                ui.add_space(8.0);
                                                // Row 4: Full-width Live Stereo Audio VU Meter (12px exact)
                                                let (vu_rect, _) = ui.allocate_exact_size(
                                                    vec2(inner_w, 12.0),
                                                    Sense::hover(),
                                                );
                                                icons::paint_stereo_vu_meter(
                                                    ui.painter(),
                                                    vu_rect,
                                                    vu_l,
                                                    vu_r,
                                                    false,
                                                );
                                            })
                                            .response
                                            .interact(Sense::click());

                                        if upper_resp
                                            .on_hover_text("Click to jump to Stage")
                                            .clicked()
                                        {
                                            app.active_tab = NavTab::Stage;
                                        }

                                        ui.add_space(10.0);

                                        // Row 5: Full-width crisp coral-crimson Stop button (28px exact)
                                        let (stop_r, stop_resp) = ui.allocate_exact_size(
                                            vec2(inner_w, 28.0),
                                            Sense::click(),
                                        );
                                        let stop_fill = if stop_resp.hovered() {
                                            DrustColors::DANGER_BTN_HOVER
                                        } else {
                                            DrustColors::DANGER_BTN
                                        };
                                        ui.painter().rect(
                                            stop_r,
                                            Rounding::same(6.0),
                                            stop_fill,
                                            Stroke::new(
                                                1.0_f32,
                                                Color32::from_rgba_unmultiplied(255, 255, 255, 28),
                                            ),
                                        );
                                        ui.painter().text(
                                            stop_r.center(),
                                            egui::Align2::CENTER_CENTER,
                                            "Stop",
                                            egui::FontId::proportional(12.0),
                                            DrustColors::TEXT_ON_DANGER,
                                        );
                                        if stop_resp.clicked() {
                                            stop_clicked = true;
                                        }
                                    });
                            },
                        );
                    }
                });
            }
    }

    if stop_clicked {
        app.stop_casting();
    }
}

// ============================================================================
// 2. Integrated Top Header Bar Contents
// ============================================================================

fn render_top_header_contents(app: &mut DrustCastApp, ui: &mut egui::Ui, compact: bool) {
    let mut open_adb_picker = false;
    let mut open_adb_modal = false;
    let mut refresh_clicked = false;
    let mut wifi_clicked = false;
    let mut toggle_mode = false;

    {
        ui.horizontal_centered(|ui| {
                ui.label(
                    RichText::new(app.active_tab.label())
                        .size(15.0)
                        .strong()
                        .color(DrustColors::TEXT_PRIMARY),
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;

                    // Connect Wi-Fi glass pill (exact-measured width, zero overlap!)
                    let wifi_label = if compact { "Wi-Fi" } else { "Connect Wi-Fi" };
                    let wifi_resp = paint_header_glass_pill(
                        ui,
                        wifi_label,
                        12.5,
                        DrustColors::TEXT_PRIMARY,
                        DrustColors::BG_ELEVATED,
                        DrustColors::BORDER_DEFAULT,
                        false,
                        14.0,
                        Sense::click(),
                        |painter, r| icons::paint_wifi_icon(painter, r, DrustColors::ACCENT_TEXT),
                    );
                    if wifi_resp.clicked() {
                        wifi_clicked = true;
                    }

                    // Refresh glass pill
                    let refresh_label = if app.is_scanning {
                        if compact { "..." } else { "Scanning..." }
                    } else if compact {
                        "Ref"
                    } else {
                        "Refresh"
                    };
                    let refresh_ic_col = if app.is_scanning {
                        DrustColors::TEXT_MUTED
                    } else {
                        DrustColors::TEXT_SECONDARY
                    };
                    let refresh_txt_col = if app.is_scanning {
                        DrustColors::TEXT_MUTED
                    } else {
                        DrustColors::TEXT_PRIMARY
                    };
                    let refresh_resp = paint_header_glass_pill(
                        ui,
                        refresh_label,
                        12.5,
                        refresh_txt_col,
                        DrustColors::BG_ELEVATED,
                        DrustColors::BORDER_DEFAULT,
                        false,
                        13.0,
                        if app.is_scanning {
                            Sense::hover()
                        } else {
                            Sense::click()
                        },
                        |painter, r| icons::paint_refresh_icon(painter, r, refresh_ic_col),
                    );
                    if refresh_resp
                        .on_hover_text("Scan for USB and Wi-Fi devices")
                        .clicked()
                        && !app.is_scanning
                    {
                        refresh_clicked = true;
                    }

                    // ADB Status glass pill
                    let adb_ready = app.adb_path.is_some();
                    let (pill_bg, pill_border, dot_color, pill_text) = if adb_ready {
                        (
                            DrustColors::STATUS_GREEN_BG,
                            DrustColors::STATUS_GREEN_BORDER,
                            DrustColors::STATUS_GREEN,
                            if compact { "ADB" } else { "ADB Ready" },
                        )
                    } else {
                        (
                            DrustColors::STATUS_RED_BG,
                            DrustColors::STATUS_RED_BORDER,
                            DrustColors::STATUS_RED,
                            "ADB Missing",
                        )
                    };
                    let pill_resp = paint_header_glass_pill(
                        ui,
                        pill_text,
                        12.0,
                        dot_color,
                        pill_bg,
                        pill_border,
                        false,
                        7.0,
                        Sense::click(),
                        |painter, r| {
                            painter.circle_filled(r.center(), 3.2, dot_color);
                        },
                    );
                    if pill_resp.clicked() {
                        if adb_ready {
                            open_adb_modal = true;
                        } else {
                            open_adb_picker = true;
                        }
                    }

                    // 1-Click Live-Switchable Viewport Mode glass pill (Combined / Separate)
                    let is_separate = app.config.viewport_mode == ViewportMode::Separate;
                    let mode_tip = if is_separate {
                        "Phone screen opens in its own window for OBS capture. Click to combine into app."
                    } else {
                        "Phone screen is docked inside Stage. Click to switch to Separate Window (OBS)."
                    };
                    let icon_col = if is_separate {
                        DrustColors::ACCENT_TEXT
                    } else {
                        DrustColors::TEXT_SECONDARY
                    };
                    let mode_resp = paint_header_glass_pill(
                        ui,
                        app.config.viewport_mode.short_label(),
                        12.5,
                        DrustColors::TEXT_PRIMARY,
                        if is_separate {
                            DrustColors::ACCENT_TINT_BG
                        } else {
                            DrustColors::BG_ELEVATED
                        },
                        if is_separate {
                            DrustColors::ACCENT_PRIMARY
                        } else {
                            DrustColors::BORDER_DEFAULT
                        },
                        is_separate,
                        14.0,
                        Sense::click(),
                        |painter, r| {
                            if is_separate {
                                icons::paint_mode_separate_icon(painter, r, icon_col);
                            } else {
                                icons::paint_mode_docked_icon(painter, r, icon_col);
                            }
                        },
                    );
                    if mode_resp.on_hover_text(mode_tip).clicked() {
                        toggle_mode = true;
                    }
                });
            });
    }

    if toggle_mode {
        let next = app.config.viewport_mode.toggled();
        app.set_viewport_mode(next);
    }
    if open_adb_picker {
        app.open_adb_file_picker();
    }
    if open_adb_modal {
        app.show_adb_modal = true;
    }
    if refresh_clicked {
        app.trigger_refresh();
    }
    if wifi_clicked {
        app.show_wifi_modal = true;
        app.wifi_error = None;
    }
}

/// Exact-width frosted glass header pill (`28px` uniform height) that never expands or overlaps
/// inside `Layout::right_to_left` containers.
#[allow(clippy::too_many_arguments)]
fn paint_header_glass_pill<F>(
    ui: &mut egui::Ui,
    label: &str,
    font_size: f32,
    text_color: Color32,
    base_fill: Color32,
    border: Color32,
    cyan_tint: bool,
    icon_w: f32,
    sense: Sense,
    paint_icon: F,
) -> egui::Response
where
    F: FnOnce(&egui::Painter, Rect),
{
    let font_id = egui::FontId::proportional(font_size);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_id, text_color);
    let pad_x = 10.0_f32;
    let gap = 6.0_f32;
    let total_w = pad_x + icon_w + gap + galley.size().x + pad_x;
    let (rect, resp) = ui.allocate_exact_size(vec2(total_w, 28.0), sense);

    let fill = if resp.hovered() && sense.click {
        Color32::from_rgba_unmultiplied(
            base_fill.r().saturating_add(12),
            base_fill.g().saturating_add(14),
            base_fill.b().saturating_add(18),
            base_fill.a().max(220),
        )
    } else {
        base_fill
    };

    icons::paint_glass_card(ui.painter(), rect, 7.0, fill, border, cyan_tint);

    let icon_rect = Rect::from_center_size(
        pos2(rect.left() + pad_x + icon_w * 0.5, rect.center().y),
        vec2(icon_w, 13.0),
    );
    paint_icon(ui.painter(), icon_rect);

    let text_pos = pos2(
        rect.left() + pad_x + icon_w + gap,
        rect.center().y - galley.size().y * 0.5,
    );
    ui.painter().galley(text_pos, galley, text_color);

    resp
}

// ============================================================================
// 3. Stage Menu (State A: Idle, State B: Docked Live, State C: Separate Live)
// ============================================================================

fn render_stage_tab(app: &mut DrustCastApp, ui: &mut egui::Ui, ctx: &egui::Context, narrow: bool) {
    let is_docked_live = app.active_session.is_some() && app.config.viewport_mode.is_docked();

    if is_docked_live {
        render_docked_stage_live(app, ui, ctx, narrow);
        return;
    }

    // State A (Idle) & State C (Casting Active + Separate Window)
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let content_w = ui.available_width().min(760.0);
            ui.set_max_width(content_w);

            render_diagnostic_and_toasts(app, ui);

            // State C: Live Separate-Window Status Banner
            if let Some(ref session) = app.active_session {
                let tel = session.telemetry();
                let model = session.device.model.clone();
                let mut dock_clicked = false;
                let mut stop_clicked = false;

                egui::Frame::none()
                    .fill(DrustColors::BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, DrustColors::STATUS_GREEN_BORDER))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::same(14.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let (dot_r, _) =
                                        ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                                    ui.painter().circle_filled(
                                        dot_r.center(),
                                        4.0,
                                        DrustColors::STATUS_GREEN,
                                    );
                                    ui.label(
                                        RichText::new("Casting in Separate Window")
                                            .size(14.0)
                                            .strong()
                                            .color(DrustColors::TEXT_PRIMARY),
                                    );
                                });
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(format!(
                                        "{} · Drust Cast - Viewport · Ready for OBS Window Capture",
                                        model
                                    ))
                                    .size(12.0)
                                    .color(DrustColors::TEXT_SECONDARY),
                                );
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(format!(
                                        "{:.0} FPS  ·  {} ms  ·  {:.1} Mbps  ·  {}",
                                        tel.fps,
                                        tel.latency_ms,
                                        tel.bitrate_mbps,
                                        tel.audio_status.label()
                                    ))
                                    .monospace()
                                    .size(12.0)
                                    .color(DrustColors::STATUS_GREEN),
                                );
                            });

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let stop_btn = egui::Button::new(
                                        RichText::new("Stop Casting")
                                            .size(12.5)
                                            .strong()
                                            .color(DrustColors::TEXT_ON_DANGER),
                                    )
                                    .fill(DrustColors::DANGER_BTN)
                                    .stroke(Stroke::NONE)
                                    .rounding(Rounding::same(6.0))
                                    .min_size(vec2(108.0, 32.0));
                                    if ui.add(stop_btn).clicked() {
                                        stop_clicked = true;
                                    }

                                    let dock_btn = egui::Button::new(
                                        RichText::new("Dock to App")
                                            .size(12.5)
                                            .color(DrustColors::TEXT_PRIMARY),
                                    )
                                    .fill(DrustColors::BG_ELEVATED)
                                    .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                                    .rounding(Rounding::same(6.0))
                                    .min_size(vec2(96.0, 32.0));
                                    if ui.add(dock_btn).clicked() {
                                        dock_clicked = true;
                                    }
                                },
                            );
                        });
                    });

                ui.add_space(12.0);

                if dock_clicked {
                    app.set_viewport_mode(ViewportMode::Docked);
                }
                if stop_clicked {
                    app.stop_casting();
                }
            }

            // Inline Quick Orientation + Active Preset Summary Pill
            render_stage_quick_strip(app, ui);
            ui.add_space(14.0);

            // Connected Devices Section
            render_devices_section(app, ui, ctx);
        });
}

fn render_docked_stage_live(
    app: &mut DrustCastApp,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    narrow: bool,
) {
    let mut stop_requested = false;
    let mut reconnect_requested = false;
    let mut pop_out_requested = false;
    let mut orientation_changed = false;
    let mut toggle_screen_off = false;

    // 1. Collapsible Device Bar at top of Stage
    let (active_model, active_conn) = app
        .active_session
        .as_ref()
        .map(|s| (s.device.model.clone(), s.device.connection))
        .unwrap_or_else(|| ("Android Device".to_string(), DeviceConnection::Usb));

    egui::Frame::none()
        .fill(DrustColors::BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE))
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::symmetric(12.0, 6.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (dot_r, _) = ui.allocate_exact_size(vec2(7.0, 7.0), Sense::hover());
                ui.painter()
                    .circle_filled(dot_r.center(), 3.5, DrustColors::STATUS_GREEN);
                ui.label(
                    RichText::new(&active_model)
                        .size(13.0)
                        .strong()
                        .color(DrustColors::TEXT_PRIMARY),
                );
                match active_conn {
                    DeviceConnection::Usb => render_badge(
                        ui,
                        "USB",
                        DrustColors::STATUS_GREEN_BG,
                        DrustColors::STATUS_GREEN_BORDER,
                        DrustColors::STATUS_GREEN,
                    ),
                    DeviceConnection::Wifi => render_badge(
                        ui,
                        "Wi-Fi",
                        DrustColors::STATUS_BLUE_BG,
                        DrustColors::STATUS_BLUE_BORDER,
                        DrustColors::STATUS_BLUE,
                    ),
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let toggle_lbl = if app.stage_devices_expanded {
                        format!("Hide Devices ({})", app.devices.len())
                    } else {
                        format!("Devices ({})", app.devices.len())
                    };
                    let btn = egui::Button::new(
                        RichText::new(toggle_lbl)
                            .size(11.5)
                            .color(DrustColors::TEXT_SECONDARY),
                    )
                    .fill(DrustColors::BG_ELEVATED)
                    .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE))
                    .rounding(Rounding::same(5.0))
                    .min_size(vec2(0.0, 22.0));
                    if ui.add(btn).clicked() {
                        app.stage_devices_expanded = !app.stage_devices_expanded;
                    }
                });
            });

            if app.stage_devices_expanded {
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);
                for dev in &app.devices {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&dev.model)
                                .size(12.0)
                                .color(DrustColors::TEXT_PRIMARY),
                        );
                        ui.label(
                            RichText::new(&dev.serial)
                                .monospace()
                                .size(11.0)
                                .color(DrustColors::TEXT_MUTED),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if app
                                .active_session
                                .as_ref()
                                .map(|s| s.device.serial == dev.serial)
                                .unwrap_or(false)
                            {
                                render_badge(
                                    ui,
                                    "Streaming",
                                    DrustColors::STATUS_GREEN_BG,
                                    DrustColors::STATUS_GREEN_BORDER,
                                    DrustColors::STATUS_GREEN,
                                );
                            } else {
                                ui.label(
                                    RichText::new(dev.connection.label())
                                        .size(11.0)
                                        .color(DrustColors::TEXT_MUTED),
                                );
                            }
                        });
                    });
                }
            }
        });

    // Show critical toasts compactly if present
    if !app.toasts.is_empty() {
        ui.add_space(6.0);
        render_toasts_only(app, ui);
    }

    ui.add_space(10.0);

    // 2. Pure #07090D Cinema Stage Frame + Centered 2-Row Floating Glass Control Dock
    let dock_height = if narrow { 92.0 } else { 78.0 };
    let dock_bottom_pad = 12.0_f32;
    let total_avail = ui.available_size();
    let stage_total_h = total_avail.y.max(260.0 + dock_height + dock_bottom_pad + 8.0);

    let (outer_rect, _) =
        ui.allocate_exact_size(vec2(total_avail.x, stage_total_h), Sense::hover());

    // Paint outer cinema stage card background & 1px delicate glass hairline border
    ui.painter().rect(
        outer_rect,
        Rounding::same(10.0),
        DrustColors::BG_VIEWPORT,
        Stroke::new(1.0_f32, DrustColors::STAGE_FRAME_BORDER),
    );

    let canvas_rect = Rect::from_min_max(
        outer_rect.min,
        pos2(
            outer_rect.right(),
            outer_rect.bottom() - dock_height - dock_bottom_pad - 6.0,
        ),
    );
    let dock_w = (outer_rect.width() - 24.0).clamp(240.0, 564.0);
    let dock_rect = Rect::from_center_size(
        pos2(
            outer_rect.center().x,
            outer_rect.bottom() - dock_bottom_pad - dock_height * 0.5,
        ),
        vec2(dock_w, dock_height),
    );

    // Paint video frame inside canvas_rect with 8px inner breathing margin
    let video_bounds = canvas_rect.shrink(8.0);
    let mut video_dest: Option<(Rect, u32, u32, u8)> = None;
    if let Some(ref tex) = app.viewport_state.texture {
        let raw_size = tex.size_vec2();
        if raw_size.x > 0.0 && raw_size.y > 0.0 && video_bounds.width() > 4.0 && video_bounds.height() > 4.0 {
            let turns = app.config.screen_orientation.effective_quarter_turns(
                raw_size.x,
                raw_size.y,
                app.config.rotation_quarter_turns,
            );
            let display_size = if turns == 1 || turns == 3 {
                vec2(raw_size.y, raw_size.x)
            } else {
                raw_size
            };
            let scale = (video_bounds.width() / display_size.x)
                .min(video_bounds.height() / display_size.y);
            let dest_size = display_size * scale;
            let dest_rect = Rect::from_center_size(video_bounds.center(), dest_size);
            viewport::paint_rotated_texture(ui.painter(), tex.id(), dest_rect, turns);
            video_dest = Some((dest_rect, raw_size.x as u32, raw_size.y as u32, turns));
        }
    }

    // Connecting / Reconnecting Overlays centered cleanly inside the Stage frame
    let phase = app
        .active_session
        .as_ref()
        .map(|s| s.phase())
        .unwrap_or(SessionPhase::Idle);

    // Direct PC-to-Android Mouse & Keyboard Control on the live Stage canvas
    if let Some(ref session) = app.active_session {
        if matches!(phase, SessionPhase::Streaming) {
            if let Some((dest_rect, raw_w, raw_h, turns)) = video_dest {
                let hover_pos =
                    ctx.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()));
                let pointer_blocked_by_chrome =
                    hover_pos.map(|p| dock_rect.contains(p)).unwrap_or(false)
                        || app.show_wifi_modal
                        || app.show_adb_modal;
                let allow_keyboard = !app.show_wifi_modal && !app.show_adb_modal;
                crate::input::handle_canvas_input(
                    ctx,
                    dest_rect,
                    raw_w,
                    raw_h,
                    turns,
                    pointer_blocked_by_chrome,
                    allow_keyboard,
                    app.config.clean_feed,
                    app.config.turn_screen_off,
                    &mut app.viewport_state.touch_state,
                    session,
                );
            }
        } else {
            crate::input::release_if_down(&mut app.viewport_state.touch_state, session);
        }
    }

    match &phase {
        SessionPhase::Connecting { device_model, step } => {
            ui.painter()
                .rect_filled(canvas_rect.shrink(1.0), Rounding::same(7.0), DrustColors::BG_HUD);
            let card_rect = Rect::from_center_size(canvas_rect.center(), vec2(300.0, 152.0));
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(card_rect), |ui| {
                egui::Frame::none()
                    .fill(DrustColors::BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(Margin::same(18.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.vertical_centered(|ui| {
                            ui.add(
                                egui::Spinner::new()
                                    .size(22.0)
                                    .color(DrustColors::ACCENT_TEXT),
                            );
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(format!("Starting cast on {}", device_model))
                                    .size(14.0)
                                    .strong()
                                    .color(DrustColors::TEXT_PRIMARY),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(step.label())
                                    .monospace()
                                    .size(11.5)
                                    .color(DrustColors::TEXT_SECONDARY),
                            );
                            ui.add_space(10.0);
                            let cancel_btn = egui::Button::new(
                                RichText::new("Cancel")
                                    .size(12.5)
                                    .color(DrustColors::TEXT_PRIMARY),
                            )
                            .fill(DrustColors::BG_ELEVATED)
                            .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                            .rounding(Rounding::same(6.0))
                            .min_size(vec2(88.0, 28.0));
                            if ui.add(cancel_btn).clicked() {
                                stop_requested = true;
                            }
                        });
                    });
            });
        }
        SessionPhase::Reconnecting {
            device_model,
            endpoint,
            is_wifi,
            attempt,
            max_attempts,
            retry_at,
            paused,
        } => {
            ui.painter()
                .rect_filled(canvas_rect.shrink(1.0), Rounding::same(7.0), DrustColors::BG_HUD);
            let cause_text = if *is_wifi {
                format!("Wi-Fi connection to {} dropped.", endpoint)
            } else {
                format!("USB connection to {} was interrupted.", device_model)
            };
            let retry_line = if *paused {
                "Auto-reconnect paused. Check cable or Wi-Fi.".to_string()
            } else {
                let secs = retry_at
                    .map(|t| t.saturating_duration_since(Instant::now()).as_secs() + 1)
                    .unwrap_or(1);
                format!(
                    "Reconnecting in {}s... (Attempt {}/{})",
                    secs, attempt, max_attempts
                )
            };
            let card_rect = Rect::from_center_size(canvas_rect.center(), vec2(320.0, 168.0));
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(card_rect), |ui| {
                egui::Frame::none()
                    .fill(DrustColors::BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, DrustColors::STATUS_RED_BORDER))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(Margin::same(18.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new("Connection Lost")
                                .size(14.5)
                                .strong()
                                .color(DrustColors::STATUS_RED),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(cause_text)
                                .size(12.5)
                                .color(DrustColors::TEXT_SECONDARY),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(retry_line)
                                .monospace()
                                .size(11.5)
                                .color(DrustColors::TEXT_MUTED),
                        );
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            let recon_btn = egui::Button::new(
                                RichText::new("Reconnect")
                                    .size(12.5)
                                    .strong()
                                    .color(DrustColors::TEXT_ON_ACCENT),
                            )
                            .fill(DrustColors::ACCENT_PRIMARY)
                            .stroke(Stroke::NONE)
                            .rounding(Rounding::same(6.0))
                            .min_size(vec2(104.0, 30.0));
                            if ui.add(recon_btn).clicked() {
                                reconnect_requested = true;
                            }
                            let close_btn = egui::Button::new(
                                RichText::new("Close")
                                    .size(12.5)
                                    .color(DrustColors::TEXT_PRIMARY),
                            )
                            .fill(DrustColors::BG_ELEVATED)
                            .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                            .rounding(Rounding::same(6.0))
                            .min_size(vec2(76.0, 30.0));
                            if ui.add(close_btn).clicked() {
                                stop_requested = true;
                            }
                        });
                    });
            });
        }
        _ => {}
    }

    // 3. Centered 2-Row Floating Glass Control Dock (Concept 2 with soft shadow + glass sheen)
    icons::paint_soft_shadow(ui.painter(), dock_rect, 12.0);
    icons::paint_glass_card(
        ui.painter(),
        dock_rect,
        12.0,
        DrustColors::STAGE_CHROME_BG,
        DrustColors::BORDER_DEFAULT,
        false,
    );

    let telemetry = app.active_session.as_ref().map(|s| s.telemetry());

    ui.allocate_new_ui(
        egui::UiBuilder::new().max_rect(dock_rect.shrink2(vec2(12.0, 7.0))),
        |ui| {
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 5.0);

                // Row 1 (centered): Emerald dot + Monospace Telemetry
                ui.horizontal(|ui| {
                    let row_w = ui.available_width();
                    if let Some(ref tel) = telemetry {
                        let audio_tag = match &tel.audio_status {
                            AudioStatus::Active(_) => "Audio OK",
                            AudioStatus::Muted => "Muted",
                            AudioStatus::VideoOnly => "No Audio",
                            AudioStatus::Off => "Audio Off",
                        };
                        let bat_suffix = app
                            .battery_thermal
                            .map(|b| {
                                if b.is_overheat() {
                                    format!(" · {}% · {:.1}°C OVERHEAT", b.level_pct, b.temp_c)
                                } else {
                                    format!(" · {} {}% · {:.1}°C", b.prefix(), b.level_pct, b.temp_c)
                                }
                            })
                            .unwrap_or_default();
                        let tel_str = format!(
                            "{:.0} FPS · {} ms · {:.1} Mbps · {}{}",
                            tel.fps, tel.latency_ms, tel.bitrate_mbps, audio_tag, bat_suffix
                        );
                        let est_w = (tel_str.len() as f32 * 6.8 + 16.0).min(row_w);
                        let pad = ((row_w - est_w) * 0.5).max(0.0);
                        ui.add_space(pad);

                        let (dot_r, _) =
                            ui.allocate_exact_size(vec2(6.0, 6.0), Sense::hover());
                        ui.painter()
                            .circle_filled(dot_r.center(), 3.0, DrustColors::STATUS_GREEN);
                        ui.label(
                            RichText::new(tel_str)
                                .monospace()
                                .size(11.5)
                                .color(DrustColors::TEXT_PRIMARY),
                        );
                    }
                });

                // Row 2 (centered): Segmented Orientation Pills + Rotate + Screen Off + Ice Cyan Pop Out
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                    let row_w = ui.available_width();
                    let est_controls_w = 458.0_f32.min(row_w);
                    let pad = ((row_w - est_controls_w) * 0.5).max(0.0);
                    if pad > 2.0 {
                        ui.add_space(pad);
                    }

                    for orient in ScreenOrientation::ALL {
                        let sel = app.config.screen_orientation == orient
                            && app.config.rotation_quarter_turns == 0;
                        let obtn = egui::Button::new(
                            RichText::new(orient.label()).size(11.5).color(if sel {
                                DrustColors::ACCENT_TEXT
                            } else {
                                DrustColors::TEXT_PRIMARY
                            }),
                        )
                        .fill(if sel {
                            DrustColors::ACCENT_TINT_BG
                        } else {
                            DrustColors::BG_ELEVATED
                        })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if sel {
                                DrustColors::NAV_ACTIVE_BORDER
                            } else {
                                DrustColors::BORDER_DEFAULT
                            },
                        ))
                        .rounding(Rounding::same(6.0))
                        .min_size(vec2(0.0, 26.0));
                        if ui.add(obtn).clicked() {
                            app.config.screen_orientation = orient;
                            app.config.rotation_quarter_turns = 0;
                            orientation_changed = true;
                        }
                    }

                    let rot_btn = egui::Button::new(
                        RichText::new("Rotate")
                            .size(11.5)
                            .color(if app.config.rotation_quarter_turns != 0 {
                                DrustColors::ACCENT_TEXT
                            } else {
                                DrustColors::TEXT_PRIMARY
                            }),
                    )
                    .fill(if app.config.rotation_quarter_turns != 0 {
                        DrustColors::ACCENT_TINT_BG
                    } else {
                        DrustColors::BG_ELEVATED
                    })
                    .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                    .rounding(Rounding::same(6.0))
                    .min_size(vec2(0.0, 26.0));
                    if ui
                        .add(rot_btn)
                        .on_hover_text("Rotate 90° clockwise on GPU")
                        .clicked()
                    {
                        app.config.rotation_quarter_turns =
                            (app.config.rotation_quarter_turns + 1) % 4;
                        orientation_changed = true;
                    }

                    // 1-Click Screen Off Quick Toggle (Obsidian Glass ON/OFF tokens)
                    let screen_off_active = app.config.turn_screen_off;
                    let screen_off_tip = if screen_off_active {
                        "Phone screen is OFF — click to turn physical screen back ON"
                    } else {
                        "Turn phone screen OFF while casting (mouse & keyboard still work)"
                    };
                    let screen_off_btn = egui::Button::new(
                        RichText::new("Screen Off").size(11.5).color(if screen_off_active {
                            DrustColors::ACCENT_TEXT
                        } else {
                            DrustColors::TEXT_PRIMARY
                        }),
                    )
                    .fill(if screen_off_active {
                        DrustColors::ACCENT_TINT_BG
                    } else {
                        DrustColors::BG_ELEVATED
                    })
                    .stroke(Stroke::new(
                        1.0_f32,
                        if screen_off_active {
                            DrustColors::ACCENT_PRIMARY
                        } else {
                            DrustColors::BORDER_DEFAULT
                        },
                    ))
                    .rounding(Rounding::same(6.0))
                    .min_size(vec2(0.0, 26.0));
                    if ui
                        .add(screen_off_btn)
                        .on_hover_text(screen_off_tip)
                        .clicked()
                    {
                        toggle_screen_off = true;
                    }

                    // Vivid Ice Cyan Pop Out CTA (dark obsidian ink text for WCAG AAA)
                    let pop_resp = egui::Frame::none()
                        .fill(DrustColors::ACCENT_PRIMARY)
                        .stroke(Stroke::NONE)
                        .rounding(Rounding::same(6.0))
                        .inner_margin(Margin::symmetric(10.0, 0.0))
                        .show(ui, |ui| {
                            ui.set_height(26.0);
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    let (ic_r, _) =
                                        ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                                    icons::paint_pop_out_icon(
                                        ui.painter(),
                                        ic_r,
                                        DrustColors::TEXT_ON_ACCENT,
                                    );
                                    ui.label(
                                        RichText::new("Pop Out")
                                            .size(11.5)
                                            .strong()
                                            .color(DrustColors::TEXT_ON_ACCENT),
                                    );
                                },
                            );
                        })
                        .response
                        .interact(Sense::click());
                    if pop_resp
                        .on_hover_text("Pop out to Separate Window for OBS Window Capture (live)")
                        .clicked()
                    {
                        pop_out_requested = true;
                    }
                });
            });
        },
    );

    if orientation_changed {
        app.save_config();
    }
    if toggle_screen_off {
        app.toggle_turn_screen_off();
    }
    if pop_out_requested {
        app.set_viewport_mode(ViewportMode::Separate);
        ctx.request_repaint();
    }
    if reconnect_requested {
        if let Some(ref mut sess) = app.active_session {
            sess.reconnect_now();
        }
    }
    if stop_requested {
        app.stop_casting();
    }
}

fn render_stage_quick_strip(app: &mut DrustCastApp, ui: &mut egui::Ui) {
    let mut changed = false;
    let mut jump_to_video = false;
    let eff = app.config.effective_encoding();
    let preset_pill = format!(
        "{} · {} {}fps",
        app.config.active_preset.display_name(),
        eff.max_resolution.label(),
        eff.max_fps
    );

    egui::Frame::none()
        .fill(DrustColors::BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE))
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::symmetric(12.0, 8.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                ui.label(
                    RichText::new("Orientation")
                        .size(12.0)
                        .strong()
                        .color(DrustColors::TEXT_SECONDARY),
                );

                for orient in ScreenOrientation::ALL {
                    let selected = app.config.screen_orientation == orient
                        && app.config.rotation_quarter_turns == 0;
                    let btn = egui::Button::new(
                        RichText::new(orient.label()).size(12.0).color(if selected {
                            DrustColors::ACCENT_TEXT
                        } else {
                            DrustColors::TEXT_PRIMARY
                        }),
                    )
                    .fill(if selected {
                        DrustColors::ACCENT_TINT_BG
                    } else {
                        DrustColors::BG_ELEVATED
                    })
                    .stroke(Stroke::new(
                        1.0_f32,
                        if selected {
                            DrustColors::ACCENT_PRIMARY
                        } else {
                            DrustColors::BORDER_DEFAULT
                        },
                    ))
                    .rounding(Rounding::same(6.0))
                    .min_size(vec2(0.0, 26.0));
                    if ui.add(btn).clicked() {
                        app.config.screen_orientation = orient;
                        app.config.rotation_quarter_turns = 0;
                        changed = true;
                    }
                }

                let rot_deg = (app.config.rotation_quarter_turns % 4) as u16 * 90;
                let rot_label = if rot_deg == 0 {
                    "Rotate 90°".to_string()
                } else {
                    format!("Rotate +{}°", rot_deg)
                };
                let rot_btn = egui::Button::new(
                    RichText::new(rot_label).size(12.0).color(if rot_deg != 0 {
                        DrustColors::ACCENT_TEXT
                    } else {
                        DrustColors::TEXT_PRIMARY
                    }),
                )
                .fill(if rot_deg != 0 {
                    DrustColors::ACCENT_TINT_BG
                } else {
                    DrustColors::BG_ELEVATED
                })
                .stroke(Stroke::new(
                    1.0_f32,
                    if rot_deg != 0 {
                        DrustColors::ACCENT_PRIMARY
                    } else {
                        DrustColors::BORDER_DEFAULT
                    },
                ))
                .rounding(Rounding::same(6.0))
                .min_size(vec2(0.0, 26.0));
                if ui.add(rot_btn).clicked() {
                    app.config.rotation_quarter_turns =
                        (app.config.rotation_quarter_turns + 1) % 4;
                    changed = true;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let p_btn = egui::Button::new(
                        RichText::new(preset_pill)
                            .monospace()
                            .size(11.0)
                            .color(DrustColors::TEXT_SECONDARY),
                    )
                    .fill(DrustColors::BG_PANEL)
                    .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE))
                    .rounding(Rounding::same(5.0))
                    .min_size(vec2(0.0, 26.0));
                    if ui
                        .add(p_btn)
                        .on_hover_text("Click to configure Video presets")
                        .clicked()
                    {
                        jump_to_video = true;
                    }
                });
            });
        });

    if changed {
        app.save_config();
    }
    if jump_to_video {
        app.active_tab = NavTab::Video;
    }
}

// ============================================================================
// 4. Video Menu
// ============================================================================

fn render_video_tab(
    app: &mut DrustCastApp,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    win_width: f32,
) {
    let mut orientation_changed = false;
    let mut preset_changed = false;
    let mut save_clicked = false;
    let mut discard_clicked = false;

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let content_w = ui.available_width().min(720.0);
            ui.set_max_width(content_w);

            // 1. Screen Orientation Card
            egui::Frame::none()
                .fill(DrustColors::BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE))
                .rounding(Rounding::same(8.0))
                .inner_margin(Margin::same(14.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Screen Orientation")
                                .size(14.0)
                                .strong()
                                .color(DrustColors::TEXT_PRIMARY),
                        );
                        if app.config.rotation_quarter_turns != 0 {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let reset_btn = egui::Button::new(
                                        RichText::new("Reset")
                                            .size(11.5)
                                            .color(DrustColors::ACCENT_TEXT),
                                    )
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(Stroke::NONE);
                                    if ui.add(reset_btn).clicked() {
                                        app.config.rotation_quarter_turns = 0;
                                        orientation_changed = true;
                                    }
                                },
                            );
                        }
                    });
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("Rotates live on GPU with zero reconnect delay.")
                            .size(12.0)
                            .color(DrustColors::TEXT_MUTED),
                    );
                    ui.add_space(10.0);

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        for orient in ScreenOrientation::ALL {
                            let selected = app.config.screen_orientation == orient
                                && app.config.rotation_quarter_turns == 0;
                            let btn = egui::Button::new(
                                RichText::new(orient.label()).size(12.5).color(if selected {
                                    DrustColors::ACCENT_TEXT
                                } else {
                                    DrustColors::TEXT_PRIMARY
                                }),
                            )
                            .fill(if selected {
                                DrustColors::ACCENT_TINT_BG
                            } else {
                                DrustColors::BG_ELEVATED
                            })
                            .stroke(Stroke::new(
                                1.0_f32,
                                if selected {
                                    DrustColors::ACCENT_PRIMARY
                                } else {
                                    DrustColors::BORDER_DEFAULT
                                },
                            ))
                            .rounding(Rounding::same(6.0))
                            .min_size(vec2(76.0, 30.0));
                            if ui.add(btn).clicked() {
                                app.config.screen_orientation = orient;
                                app.config.rotation_quarter_turns = 0;
                                orientation_changed = true;
                            }
                        }

                        let rot_deg = (app.config.rotation_quarter_turns % 4) as u16 * 90;
                        let rot_label = if rot_deg == 0 {
                            "Rotate 90°".to_string()
                        } else {
                            format!("Rotate +{}°", rot_deg)
                        };
                        let rot_btn = egui::Button::new(
                            RichText::new(rot_label).size(12.5).color(if rot_deg != 0 {
                                DrustColors::ACCENT_TEXT
                            } else {
                                DrustColors::TEXT_PRIMARY
                            }),
                        )
                        .fill(if rot_deg != 0 {
                            DrustColors::ACCENT_TINT_BG
                        } else {
                            DrustColors::BG_ELEVATED
                        })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if rot_deg != 0 {
                                DrustColors::ACCENT_PRIMARY
                            } else {
                                DrustColors::BORDER_DEFAULT
                            },
                        ))
                        .rounding(Rounding::same(6.0))
                        .min_size(vec2(96.0, 30.0));
                        if ui.add(rot_btn).clicked() {
                            app.config.rotation_quarter_turns =
                                (app.config.rotation_quarter_turns + 1) % 4;
                            orientation_changed = true;
                        }
                    });
                });

            ui.add_space(16.0);

            // 2. Streamer Presets (2-col on >= 680px, 1-col on narrow)
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Streamer Presets")
                        .size(14.0)
                        .strong()
                        .color(DrustColors::TEXT_PRIMARY),
                );
                if app.active_session.is_some() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new("Click Save & Reconnect to apply immediately.")
                                .size(11.5)
                                .color(DrustColors::TEXT_MUTED),
                        );
                    });
                }
            });
            ui.add_space(8.0);

            let use_two_cols = win_width >= 680.0;
            if use_two_cols {
                let col_w = ((content_w - 10.0) * 0.5).max(160.0);
                for chunk in PresetId::ALL.chunks(2) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        for &preset in chunk {
                            ui.allocate_ui_with_layout(
                                vec2(col_w, 72.0),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    if render_preset_card(
                                        ui,
                                        app.config.active_preset == preset,
                                        preset,
                                    ) {
                                        app.config.active_preset = preset;
                                        preset_changed = true;
                                    }
                                },
                            );
                        }
                    });
                    ui.add_space(8.0);
                }
            } else {
                for preset in PresetId::ALL {
                    if render_preset_card(ui, app.config.active_preset == preset, preset) {
                        app.config.active_preset = preset;
                        preset_changed = true;
                    }
                    ui.add_space(8.0);
                }
            }

            // 3. Custom Encoding Drawer
            if app.config.active_preset == PresetId::Custom {
                ui.add_space(6.0);
                egui::Frame::none()
                    .fill(DrustColors::BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::same(14.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new("Custom Encoder Parameters")
                                .size(13.5)
                                .strong()
                                .color(DrustColors::TEXT_PRIMARY),
                        );
                        ui.add_space(10.0);

                        // Max Resolution
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Max Resolution")
                                    .size(12.5)
                                    .color(DrustColors::TEXT_SECONDARY),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    egui::ComboBox::from_id_salt("v2_custom_res")
                                        .selected_text(
                                            app.config.custom_encoding.max_resolution.label(),
                                        )
                                        .width(130.0)
                                        .show_ui(ui, |ui| {
                                            for res in MaxResolution::ALL {
                                                if ui
                                                    .selectable_value(
                                                        &mut app
                                                            .config
                                                            .custom_encoding
                                                            .max_resolution,
                                                        res,
                                                        res.label(),
                                                    )
                                                    .changed()
                                                {
                                                    preset_changed = true;
                                                }
                                            }
                                        });
                                },
                            );
                        });
                        ui.add_space(6.0);

                        // Max FPS
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Max FPS")
                                    .size(12.5)
                                    .color(DrustColors::TEXT_SECONDARY),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    egui::ComboBox::from_id_salt("v2_custom_fps")
                                        .selected_text(format!(
                                            "{} FPS",
                                            app.config.custom_encoding.max_fps
                                        ))
                                        .width(130.0)
                                        .show_ui(ui, |ui| {
                                            for fps in EncodingProfile::ALLOWED_FPS {
                                                if ui
                                                    .selectable_value(
                                                        &mut app.config.custom_encoding.max_fps,
                                                        fps,
                                                        format!("{} FPS", fps),
                                                    )
                                                    .changed()
                                                {
                                                    preset_changed = true;
                                                }
                                            }
                                        });
                                },
                            );
                        });
                        ui.add_space(6.0);

                        // Video Codec
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Video Codec")
                                    .size(12.5)
                                    .color(DrustColors::TEXT_SECONDARY),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    for codec in [VideoCodec::H265, VideoCodec::H264] {
                                        let active =
                                            app.config.custom_encoding.video_codec == codec;
                                        let btn = egui::Button::new(
                                            RichText::new(codec.label()).size(12.0).color(
                                                if active {
                                                    DrustColors::ACCENT_TEXT
                                                } else {
                                                    DrustColors::TEXT_PRIMARY
                                                },
                                            ),
                                        )
                                        .fill(if active {
                                            DrustColors::ACCENT_TINT_BG
                                        } else {
                                            DrustColors::BG_ELEVATED
                                        })
                                        .stroke(Stroke::new(
                                            1.0_f32,
                                            if active {
                                                DrustColors::ACCENT_PRIMARY
                                            } else {
                                                DrustColors::BORDER_DEFAULT
                                            },
                                        ))
                                        .rounding(Rounding::same(5.0))
                                        .min_size(vec2(60.0, 26.0));
                                        if ui.add(btn).clicked() {
                                            app.config.custom_encoding.video_codec = codec;
                                            preset_changed = true;
                                        }
                                    }
                                },
                            );
                        });
                        ui.add_space(8.0);

                        // Video Bitrate
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Video Bitrate")
                                    .size(12.5)
                                    .color(DrustColors::TEXT_SECONDARY),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} Mbps",
                                            app.config.custom_encoding.video_bitrate_usb_mbps
                                        ))
                                        .monospace()
                                        .size(12.0)
                                        .color(DrustColors::TEXT_PRIMARY),
                                    );
                                },
                            );
                        });
                        let mut bitrate = app.config.custom_encoding.video_bitrate_usb_mbps;
                        if ui
                            .add(
                                egui::Slider::new(
                                    &mut bitrate,
                                    EncodingProfile::MIN_VIDEO_BITRATE_MBPS
                                        ..=EncodingProfile::MAX_VIDEO_BITRATE_MBPS,
                                )
                                .show_value(false),
                            )
                            .changed()
                        {
                            app.config.custom_encoding.video_bitrate_usb_mbps = bitrate;
                            app.config.custom_encoding.video_bitrate_wifi_mbps = bitrate;
                            preset_changed = true;
                        }
                        ui.add_space(8.0);

                        // Audio Codec
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Audio Codec")
                                    .size(12.5)
                                    .color(DrustColors::TEXT_SECONDARY),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    egui::ComboBox::from_id_salt("v2_custom_audio_codec")
                                        .selected_text(
                                            app.config.custom_encoding.audio_codec.label(),
                                        )
                                        .width(130.0)
                                        .show_ui(ui, |ui| {
                                            for codec in AudioCodec::ALL {
                                                if ui
                                                    .selectable_value(
                                                        &mut app
                                                            .config
                                                            .custom_encoding
                                                            .audio_codec,
                                                        codec,
                                                        codec.label(),
                                                    )
                                                    .changed()
                                                {
                                                    preset_changed = true;
                                                }
                                            }
                                        });
                                },
                            );
                        });
                        ui.add_space(8.0);

                        // Audio Bitrate
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Audio Bitrate")
                                    .size(12.5)
                                    .color(DrustColors::TEXT_SECONDARY),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} kbps",
                                            app.config.custom_encoding.audio_bitrate_kbps
                                        ))
                                        .monospace()
                                        .size(12.0)
                                        .color(DrustColors::TEXT_PRIMARY),
                                    );
                                },
                            );
                        });
                        if ui
                            .add(
                                egui::Slider::new(
                                    &mut app.config.custom_encoding.audio_bitrate_kbps,
                                    64..=320,
                                )
                                .step_by(32.0)
                                .show_value(false),
                            )
                            .changed()
                        {
                            preset_changed = true;
                        }
                        ui.add_space(8.0);

                        // Audio Jitter Buffer
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Audio Jitter Buffer")
                                    .size(12.5)
                                    .color(DrustColors::TEXT_SECONDARY),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} ms",
                                            app.config.custom_encoding.audio_buffer_ms
                                        ))
                                        .monospace()
                                        .size(12.0)
                                        .color(DrustColors::TEXT_PRIMARY),
                                    );
                                },
                            );
                        });
                        if ui
                            .add(
                                egui::Slider::new(
                                    &mut app.config.custom_encoding.audio_buffer_ms,
                                    EncodingProfile::MIN_AUDIO_BUFFER_MS
                                        ..=EncodingProfile::MAX_AUDIO_BUFFER_MS,
                                )
                                .show_value(false),
                            )
                            .changed()
                        {
                            preset_changed = true;
                        }
                    });
            }

            // 4. Save & Auto-Reconnect Action Bar
            ui.add_space(12.0);
            let is_casting = app.active_session.is_some();
            let recently_saved = app
                .video_saved_at
                .map(|t| t.elapsed() < std::time::Duration::from_secs(2))
                .unwrap_or(false);

            egui::Frame::none()
                .fill(DrustColors::BG_SURFACE)
                .stroke(Stroke::new(
                    1.0_f32,
                    if app.video_dirty {
                        DrustColors::STATUS_AMBER_BORDER
                    } else {
                        DrustColors::BORDER_SUBTLE
                    },
                ))
                .rounding(Rounding::same(8.0))
                .inner_margin(Margin::symmetric(14.0, 10.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (status_txt, status_col) = if app.video_dirty {
                            (
                                if is_casting {
                                    "Unsaved changes — Save will reconnect cast."
                                } else {
                                    "Unsaved preset changes."
                                },
                                DrustColors::STATUS_AMBER,
                            )
                        } else if recently_saved {
                            ("Preset saved!", DrustColors::STATUS_GREEN)
                        } else {
                            (
                                "All video preset settings are saved.",
                                DrustColors::TEXT_MUTED,
                            )
                        };
                        ui.label(RichText::new(status_txt).size(12.0).color(status_col));

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;

                            let save_label = if is_casting {
                                "Save & Reconnect"
                            } else {
                                "Save Preset"
                            };
                            let save_btn = egui::Button::new(
                                RichText::new(save_label)
                                    .size(12.5)
                                    .strong()
                                    .color(DrustColors::TEXT_ON_ACCENT),
                            )
                            .fill(DrustColors::ACCENT_PRIMARY)
                            .stroke(Stroke::NONE)
                            .rounding(Rounding::same(6.0))
                            .min_size(vec2(if is_casting { 138.0 } else { 108.0 }, 30.0));
                            if ui.add(save_btn).clicked() {
                                save_clicked = true;
                            }

                            if app.video_dirty {
                                let cancel_btn = egui::Button::new(
                                    RichText::new("Cancel")
                                        .size(12.5)
                                        .color(DrustColors::TEXT_PRIMARY),
                                )
                                .fill(DrustColors::BG_ELEVATED)
                                .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                                .rounding(Rounding::same(6.0))
                                .min_size(vec2(72.0, 30.0));
                                if ui.add(cancel_btn).clicked() {
                                    discard_clicked = true;
                                }
                            }
                        });
                    });
                });
        });

    if orientation_changed {
        app.save_config();
    }
    if preset_changed {
        app.video_dirty = true;
    }
    if discard_clicked {
        app.discard_video_changes();
    }
    if save_clicked {
        app.save_and_apply_video_settings(ctx);
    }
}

fn render_preset_card(ui: &mut egui::Ui, selected: bool, preset: PresetId) -> bool {
    let fill = if selected {
        DrustColors::ACCENT_TINT_BG
    } else {
        DrustColors::BG_SURFACE
    };
    let stroke = if selected {
        Stroke::new(1.5_f32, DrustColors::ACCENT_PRIMARY)
    } else {
        Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT)
    };

    let resp = egui::Frame::none()
        .fill(fill)
        .stroke(stroke)
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::symmetric(12.0, 10.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(48.0);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(preset.display_name())
                            .size(13.0)
                            .strong()
                            .color(if selected {
                                DrustColors::ACCENT_TEXT
                            } else {
                                DrustColors::TEXT_PRIMARY
                            }),
                    );
                    if preset.is_default() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            render_badge(
                                ui,
                                "Default",
                                DrustColors::BG_ELEVATED,
                                DrustColors::BORDER_SUBTLE,
                                DrustColors::TEXT_MUTED,
                            );
                        });
                    }
                });
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(preset.summary())
                            .monospace()
                            .size(11.0)
                            .color(DrustColors::TEXT_MUTED),
                    )
                    .wrap(),
                );
            });
        })
        .response
        .interact(Sense::click());

    resp.clicked() && !selected
}

// ============================================================================
// 5. Audio Menu
// ============================================================================

fn render_audio_tab(app: &mut DrustCastApp, ui: &mut egui::Ui) {
    let mut config_changed = false;
    let mut refresh_audio = false;

    let effective_profile = app.config.effective_encoding();
    let effective_audio_off = effective_profile.audio_codec == AudioCodec::Off;
    let active_below_11 = app
        .active_session
        .as_ref()
        .map(|s| s.device.is_android_below_11())
        .unwrap_or(false);
    let audio_controls_enabled = !effective_audio_off && !active_below_11;

    let live_tel = app.active_session.as_ref().map(|s| s.telemetry());
    let live_audio_status = live_tel.as_ref().map(|t| t.audio_status.clone());
    let (vu_l, vu_r) = live_tel.as_ref().map(|t| t.audio_levels).unwrap_or((0.0, 0.0));

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let content_w = ui.available_width().min(720.0);
            ui.set_max_width(content_w);

            // 0. Live Stereo Audio VU Meter Card
            egui::Frame::none()
                .fill(DrustColors::BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE))
                .rounding(Rounding::same(10.0))
                .inner_margin(Margin::same(14.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Live Stereo Audio VU Meter")
                                .size(14.0)
                                .strong()
                                .color(DrustColors::TEXT_PRIMARY),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let peak_pct = (vu_l.max(vu_r) * 100.0).round() as u32;
                            ui.label(
                                RichText::new(format!("Peak {}%", peak_pct))
                                    .monospace()
                                    .size(11.5)
                                    .color(DrustColors::TEXT_MUTED),
                            );
                        });
                    });
                    ui.add_space(10.0);
                    let (vu_rect, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
                    icons::paint_stereo_vu_meter(ui.painter(), vu_rect, vu_l, vu_r, true);
                });

            ui.add_space(12.0);

            // 1. WASAPI Output Card
            egui::Frame::none()
                .fill(DrustColors::BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE))
                .rounding(Rounding::same(8.0))
                .inner_margin(Margin::same(14.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("WASAPI Audio Output")
                                .size(14.0)
                                .strong()
                                .color(DrustColors::TEXT_PRIMARY),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            match live_audio_status {
                                Some(AudioStatus::Active(_)) => render_badge(
                                    ui,
                                    "Audio Active",
                                    DrustColors::STATUS_GREEN_BG,
                                    DrustColors::STATUS_GREEN_BORDER,
                                    DrustColors::STATUS_GREEN,
                                ),
                                Some(AudioStatus::Muted) => render_badge(
                                    ui,
                                    "Muted",
                                    DrustColors::STATUS_AMBER_BG,
                                    DrustColors::STATUS_AMBER_BORDER,
                                    DrustColors::STATUS_AMBER,
                                ),
                                Some(AudioStatus::VideoOnly) => render_badge(
                                    ui,
                                    "No Audio (< Android 11)",
                                    DrustColors::STATUS_AMBER_BG,
                                    DrustColors::STATUS_AMBER_BORDER,
                                    DrustColors::STATUS_AMBER,
                                ),
                                _ => render_badge(
                                    ui,
                                    "Standby",
                                    DrustColors::BG_ELEVATED,
                                    DrustColors::BORDER_SUBTLE,
                                    DrustColors::TEXT_MUTED,
                                ),
                            }
                        });
                    });

                    ui.add_space(10.0);

                    // Output Device selector + Refresh button
                    ui.label(
                        RichText::new("Output Device")
                            .size(12.0)
                            .color(DrustColors::TEXT_SECONDARY),
                    );
                    ui.add_space(4.0);

                    let selected_dev_label = app
                        .config
                        .audio_output_device
                        .clone()
                        .unwrap_or_else(|| "System Default".to_string());

                    ui.add_enabled_ui(audio_controls_enabled, |ui| {
                        let mut device_changed = false;
                        ui.horizontal(|ui| {
                            let combo_w = (ui.available_width() - 82.0).max(140.0);
                            egui::ComboBox::from_id_salt("v2_audio_output_device")
                                .selected_text(selected_dev_label)
                                .width(combo_w)
                                .show_ui(ui, |ui| {
                                    if ui
                                        .selectable_label(
                                            app.config.audio_output_device.is_none(),
                                            "System Default",
                                        )
                                        .clicked()
                                    {
                                        app.config.audio_output_device = None;
                                        device_changed = true;
                                    }
                                    for dev in &app.audio_devices {
                                        let is_sel = app.config.audio_output_device.as_deref()
                                            == Some(dev.as_str());
                                        if ui.selectable_label(is_sel, dev).clicked() {
                                            app.config.audio_output_device = Some(dev.clone());
                                            device_changed = true;
                                        }
                                    }
                                });

                            let ref_btn = egui::Button::new(
                                RichText::new("Refresh")
                                    .size(12.0)
                                    .color(DrustColors::TEXT_PRIMARY),
                            )
                            .fill(DrustColors::BG_ELEVATED)
                            .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                            .rounding(Rounding::same(6.0))
                            .min_size(vec2(72.0, 28.0));
                            if ui.add(ref_btn).clicked() {
                                refresh_audio = true;
                            }
                        });

                        if device_changed {
                            config_changed = true;
                            if let Some(ref mut sess) = app.active_session {
                                sess.switch_audio_device(app.config.audio_output_device.clone());
                            }
                        }

                        ui.add_space(12.0);

                        // Master Volume + Mute
                        ui.label(
                            RichText::new("Master Volume")
                                .size(12.0)
                                .color(DrustColors::TEXT_SECONDARY),
                        );
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let muted = app.config.audio_muted;
                            let mute_btn = egui::Button::new(
                                RichText::new(if muted { "Muted" } else { "Mute" })
                                    .size(12.0)
                                    .color(if muted {
                                        DrustColors::STATUS_RED
                                    } else {
                                        DrustColors::TEXT_PRIMARY
                                    }),
                            )
                            .fill(if muted {
                                DrustColors::STATUS_RED_BG
                            } else {
                                DrustColors::BG_ELEVATED
                            })
                            .stroke(Stroke::new(
                                1.0_f32,
                                if muted {
                                    DrustColors::STATUS_RED_BORDER
                                } else {
                                    DrustColors::BORDER_DEFAULT
                                },
                            ))
                            .rounding(Rounding::same(6.0))
                            .min_size(vec2(64.0, 30.0));

                            if ui.add(mute_btn).clicked() {
                                app.config.audio_muted = !app.config.audio_muted;
                                config_changed = true;
                                if let Some(ref mut sess) = app.active_session {
                                    sess.set_muted(app.config.audio_muted);
                                }
                            }

                            let mut vol_pct = (app.config.audio_volume * 100.0).round() as u32;
                            if ui
                                .add(egui::Slider::new(&mut vol_pct, 0..=100).show_value(false))
                                .changed()
                            {
                                app.config.audio_volume = vol_pct as f32 / 100.0;
                                config_changed = true;
                                if let Some(ref mut sess) = app.active_session {
                                    sess.set_volume(app.config.audio_volume);
                                }
                            }

                            ui.label(
                                RichText::new(format!("{}%", vol_pct))
                                    .monospace()
                                    .size(12.5)
                                    .color(DrustColors::TEXT_PRIMARY),
                            );
                        });
                    });

                    if active_below_11 {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Internal audio requires Android 11 or newer.")
                                .size(11.5)
                                .color(DrustColors::STATUS_AMBER),
                        );
                    } else if effective_audio_off {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Audio is turned off in the active Custom preset.")
                                .size(11.5)
                                .color(DrustColors::TEXT_MUTED),
                        );
                    }

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(8.0);

                    // Live Audio Pipeline Readout (codec, bitrate, buffer)
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 16.0;
                        ui.label(
                            RichText::new(format!(
                                "Codec: {}",
                                effective_profile.audio_codec.label()
                            ))
                            .monospace()
                            .size(11.5)
                            .color(DrustColors::TEXT_MUTED),
                        );
                        ui.label(
                            RichText::new(format!(
                                "Bitrate: {} kbps",
                                effective_profile.audio_bitrate_kbps
                            ))
                            .monospace()
                            .size(11.5)
                            .color(DrustColors::TEXT_MUTED),
                        );
                        ui.label(
                            RichText::new(format!(
                                "Jitter Buffer: {} ms",
                                effective_profile.audio_buffer_ms
                            ))
                            .monospace()
                            .size(11.5)
                            .color(DrustColors::TEXT_MUTED),
                        );
                    });
                });

            ui.add_space(12.0);

            // 2. A/V Sync Offset Card
            egui::Frame::none()
                .fill(DrustColors::BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE))
                .rounding(Rounding::same(8.0))
                .inner_margin(Margin::same(14.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("A/V Sync Offset")
                                .size(14.0)
                                .strong()
                                .color(DrustColors::TEXT_PRIMARY),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let offset = app.config.audio_sync_offset_ms;
                            let sign = if offset >= 0 { "+" } else { "" };
                            ui.label(
                                RichText::new(format!("{}{} ms", sign, offset))
                                    .monospace()
                                    .size(12.5)
                                    .color(DrustColors::TEXT_PRIMARY),
                            );
                            if offset != 0 {
                                let reset_btn = egui::Button::new(
                                    RichText::new("Reset")
                                        .size(11.5)
                                        .color(DrustColors::ACCENT_TEXT),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE);
                                if ui.add(reset_btn).clicked() {
                                    app.config.audio_sync_offset_ms = 0;
                                    config_changed = true;
                                    if let Some(ref mut sess) = app.active_session {
                                        sess.set_sync_offset_ms(0);
                                    }
                                }
                            }
                        });
                    });
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("Adjust if game audio leads or trails video in OBS Studio.")
                            .size(12.0)
                            .color(DrustColors::TEXT_MUTED),
                    );
                    ui.add_space(8.0);

                    ui.add_enabled_ui(audio_controls_enabled, |ui| {
                        if ui
                            .add(
                                egui::Slider::new(
                                    &mut app.config.audio_sync_offset_ms,
                                    -200..=200,
                                )
                                .step_by(5.0)
                                .show_value(false),
                            )
                            .changed()
                        {
                            config_changed = true;
                            if let Some(ref mut sess) = app.active_session {
                                sess.set_sync_offset_ms(app.config.audio_sync_offset_ms);
                            }
                        }
                    });
                });
        });

    if refresh_audio {
        app.audio_devices = crate::audio::list_output_devices();
    }
    if config_changed {
        app.save_config();
    }
}

// ============================================================================
// 6. Settings Menu
// ============================================================================

fn render_settings_tab(app: &mut DrustCastApp, ui: &mut egui::Ui, narrow: bool) {
    let mut config_changed = false;
    let mut new_viewport_mode: Option<ViewportMode> = None;
    let mut locate_adb = false;
    let mut reset_adb = false;
    let mut copy_report = false;
    let mut email_report = false;
    let mut open_logs = false;

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let content_w = ui.available_width().min(720.0);
            ui.set_max_width(content_w);

            // 1. Prominent 2-Card Viewport Mode Selector
            ui.label(
                RichText::new("Viewport Mode")
                    .size(14.0)
                    .strong()
                    .color(DrustColors::TEXT_PRIMARY),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new("Switch anytime, even during a live cast.")
                    .size(12.0)
                    .color(DrustColors::TEXT_MUTED),
            );
            ui.add_space(8.0);

            if narrow {
                if render_viewport_mode_card(
                    ui,
                    ViewportMode::Docked,
                    app.config.viewport_mode == ViewportMode::Docked,
                ) {
                    new_viewport_mode = Some(ViewportMode::Docked);
                }
                ui.add_space(8.0);
                if render_viewport_mode_card(
                    ui,
                    ViewportMode::Separate,
                    app.config.viewport_mode == ViewportMode::Separate,
                ) {
                    new_viewport_mode = Some(ViewportMode::Separate);
                }
            } else {
                let card_w = ((content_w - 12.0) * 0.5).max(180.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.allocate_ui_with_layout(
                        vec2(card_w, 114.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            if render_viewport_mode_card(
                                ui,
                                ViewportMode::Docked,
                                app.config.viewport_mode == ViewportMode::Docked,
                            ) {
                                new_viewport_mode = Some(ViewportMode::Docked);
                            }
                        },
                    );
                    ui.allocate_ui_with_layout(
                        vec2(card_w, 114.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            if render_viewport_mode_card(
                                ui,
                                ViewportMode::Separate,
                                app.config.viewport_mode == ViewportMode::Separate,
                            ) {
                                new_viewport_mode = Some(ViewportMode::Separate);
                            }
                        },
                    );
                });
            }

            ui.add_space(16.0);

            // 2. Streamer Controls Card
            egui::Frame::none()
                .fill(DrustColors::BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE))
                .rounding(Rounding::same(8.0))
                .inner_margin(Margin::same(14.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("Streamer Controls")
                            .size(14.0)
                            .strong()
                            .color(DrustColors::TEXT_PRIMARY),
                    );
                    ui.add_space(8.0);

                    if render_toggle_row(
                        ui,
                        "Turn Phone Screen Off",
                        "Saves phone battery and reduces heat while casting.",
                        &mut app.config.turn_screen_off,
                    ) {
                        config_changed = true;
                        if let Some(ref mut sess) = app.active_session {
                            sess.set_turn_screen_off(app.config.turn_screen_off);
                        }
                    }

                    if render_toggle_row(
                        ui,
                        "Keep Device Awake",
                        "Prevents Android sleep timeout while connected.",
                        &mut app.config.stay_awake,
                    ) {
                        config_changed = true;
                    }

                    if render_toggle_row(
                        ui,
                        "Clipboard Auto-Sync (PC <-> Android)",
                        "Sync copied text both ways automatically while casting. Ctrl+V pastes PC clipboard directly.",
                        &mut app.config.clipboard_autosync,
                    ) {
                        config_changed = true;
                        if let Some(ref sess) = app.active_session {
                            sess.set_clipboard_autosync(app.config.clipboard_autosync);
                        }
                    }

                    if render_toggle_row(
                        ui,
                        "Clean Feed Mode for OBS",
                        "Hides hover HUD in Separate Window (shortcut: Ctrl+Shift+C).",
                        &mut app.config.clean_feed,
                    ) {
                        config_changed = true;
                    }

                    if render_toggle_row(
                        ui,
                        "Always on Top",
                        "Keeps Separate Window above other apps.",
                        &mut app.config.always_on_top,
                    ) {
                        config_changed = true;
                    }
                });

            ui.add_space(16.0);

            // 3. ADB & Server Card
            egui::Frame::none()
                .fill(DrustColors::BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE))
                .rounding(Rounding::same(8.0))
                .inner_margin(Margin::same(14.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("ADB & Streaming Server")
                                .size(14.0)
                                .strong()
                                .color(DrustColors::TEXT_PRIMARY),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if app.adb_path.is_some() {
                                render_badge(
                                    ui,
                                    "Ready",
                                    DrustColors::STATUS_GREEN_BG,
                                    DrustColors::STATUS_GREEN_BORDER,
                                    DrustColors::STATUS_GREEN,
                                );
                            } else {
                                render_badge(
                                    ui,
                                    "Missing",
                                    DrustColors::STATUS_RED_BG,
                                    DrustColors::STATUS_RED_BORDER,
                                    DrustColors::STATUS_RED,
                                );
                            }
                        });
                    });
                    ui.add_space(8.0);

                    let adb_path_text = app
                        .adb_path
                        .as_ref()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_else(|| "Not found (install Platform Tools or locate adb.exe)".to_string());

                    ui.label(
                        RichText::new("ADB Executable")
                            .size(12.0)
                            .color(DrustColors::TEXT_SECONDARY),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(&adb_path_text)
                                .monospace()
                                .size(11.5)
                                .color(DrustColors::TEXT_MUTED),
                        )
                        .truncate(),
                    )
                    .on_hover_text(&adb_path_text);

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let pick_btn = egui::Button::new(
                            RichText::new("Locate adb.exe...")
                                .size(12.5)
                                .color(DrustColors::TEXT_PRIMARY),
                        )
                        .fill(DrustColors::BG_ELEVATED)
                        .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                        .rounding(Rounding::same(6.0))
                        .min_size(vec2(0.0, 28.0));
                        if ui.add(pick_btn).clicked() {
                            locate_adb = true;
                        }

                        if app.config.custom_adb_path.is_some() {
                            let rst_btn = egui::Button::new(
                                RichText::new("Reset to Auto")
                                    .size(12.0)
                                    .color(DrustColors::ACCENT_TEXT),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE);
                            if ui.add(rst_btn).clicked() {
                                reset_adb = true;
                            }
                        }
                    });

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("scrcpy-server")
                                .size(12.5)
                                .color(DrustColors::TEXT_SECONDARY),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if let Some((_, ref ver)) = app.server_jar {
                                ui.label(
                                    RichText::new(format!("v{} bundled", ver))
                                        .monospace()
                                        .size(12.0)
                                        .color(DrustColors::STATUS_GREEN),
                                );
                            } else {
                                ui.label(
                                    RichText::new("Missing in assets/scrcpy-server")
                                        .monospace()
                                        .size(12.0)
                                        .color(DrustColors::STATUS_RED),
                                );
                            }
                        });
                    });
                });

            ui.add_space(16.0);

            // 4. Diagnostics & Error Report Card
            let warns = diagnostics::warn_count();
            let errs = diagnostics::error_count();
            let (diag_label, diag_bg, diag_border, diag_fg) = if errs > 0 && warns > 0 {
                (
                    format!(
                        "{} {} / {} {}",
                        warns,
                        if warns == 1 { "Warning" } else { "Warnings" },
                        errs,
                        if errs == 1 { "Error" } else { "Errors" }
                    ),
                    DrustColors::STATUS_RED_BG,
                    DrustColors::STATUS_RED_BORDER,
                    DrustColors::STATUS_RED,
                )
            } else if errs > 0 {
                (
                    format!("{} {}", errs, if errs == 1 { "Error" } else { "Errors" }),
                    DrustColors::STATUS_RED_BG,
                    DrustColors::STATUS_RED_BORDER,
                    DrustColors::STATUS_RED,
                )
            } else if warns > 0 {
                (
                    format!(
                        "{} {}",
                        warns,
                        if warns == 1 { "Warning" } else { "Warnings" }
                    ),
                    DrustColors::STATUS_AMBER_BG,
                    DrustColors::STATUS_AMBER_BORDER,
                    DrustColors::STATUS_AMBER,
                )
            } else {
                (
                    "0 Errors".to_string(),
                    DrustColors::STATUS_GREEN_BG,
                    DrustColors::STATUS_GREEN_BORDER,
                    DrustColors::STATUS_GREEN,
                )
            };

            egui::Frame::none()
                .fill(DrustColors::BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE))
                .rounding(Rounding::same(8.0))
                .inner_margin(Margin::same(14.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Diagnostics & Error Report")
                                .size(14.0)
                                .strong()
                                .color(DrustColors::TEXT_PRIMARY),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            render_badge(ui, &diag_label, diag_bg, diag_border, diag_fg);
                        });
                    });
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(
                            "Local diagnostic logs and one-click support report for troubleshooting.",
                        )
                        .size(12.0)
                        .color(DrustColors::TEXT_MUTED),
                    );
                    ui.add_space(10.0);

                    // Recessed #0B0E14 monospace log preview box (80px tall scroll area)
                    let log_entries = diagnostics::recent_entries(40);
                    egui::Frame::none()
                        .fill(Color32::from_rgb(11, 14, 20))
                        .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE))
                        .rounding(Rounding::same(6.0))
                        .inner_margin(Margin::symmetric(10.0, 6.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            egui::ScrollArea::vertical()
                                .id_salt("diagnostics_log_preview")
                                .min_scrolled_height(80.0)
                                .max_height(80.0)
                                .stick_to_bottom(true)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    if log_entries.is_empty() {
                                        ui.label(
                                            RichText::new("No diagnostic log entries recorded yet.")
                                                .monospace()
                                                .size(11.0)
                                                .color(DrustColors::TEXT_MUTED),
                                        );
                                    } else {
                                        for entry in &log_entries {
                                            let line_color = match entry.level {
                                                LogLevel::Info => DrustColors::TEXT_SECONDARY,
                                                LogLevel::Warn => DrustColors::STATUS_AMBER,
                                                LogLevel::Error => DrustColors::STATUS_RED,
                                            };
                                            ui.label(
                                                RichText::new(entry.format_line())
                                                    .monospace()
                                                    .size(11.0)
                                                    .color(line_color),
                                            );
                                        }
                                    }
                                });
                        });

                    ui.add_space(10.0);

                    let just_copied = app
                        .copied_report_at
                        .map(|t| t.elapsed().as_secs() < 2)
                        .unwrap_or(false);
                    let copy_label = if just_copied { "Copied!" } else { "Copy Report" };

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);

                        let copy_btn = egui::Button::new(
                            RichText::new(copy_label)
                                .size(12.5)
                                .strong()
                                .color(DrustColors::TEXT_ON_ACCENT),
                        )
                        .fill(DrustColors::ACCENT_PRIMARY)
                        .stroke(Stroke::NONE)
                        .rounding(Rounding::same(6.0))
                        .min_size(vec2(96.0, 28.0));
                        if ui.add(copy_btn).clicked() {
                            copy_report = true;
                        }

                        let email_btn = egui::Button::new(
                            RichText::new("Email Report")
                                .size(12.5)
                                .color(DrustColors::TEXT_PRIMARY),
                        )
                        .fill(DrustColors::BG_ELEVATED)
                        .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                        .rounding(Rounding::same(6.0))
                        .min_size(vec2(0.0, 28.0));
                        if ui
                            .add(email_btn)
                            .on_hover_text(format!(
                                "Copies full report and opens mail client to {}",
                                app.config.support_email
                            ))
                            .clicked()
                        {
                            email_report = true;
                        }

                        let folder_btn = egui::Button::new(
                            RichText::new("Open Logs Folder")
                                .size(12.5)
                                .color(DrustColors::TEXT_PRIMARY),
                        )
                        .fill(DrustColors::BG_ELEVATED)
                        .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                        .rounding(Rounding::same(6.0))
                        .min_size(vec2(0.0, 28.0));
                        if ui.add(folder_btn).clicked() {
                            open_logs = true;
                        }

                        if !narrow {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new("drust-cast.log · local only")
                                            .monospace()
                                            .size(11.0)
                                            .color(DrustColors::TEXT_MUTED),
                                    );
                                },
                            );
                        }
                    });

                    if narrow {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("drust-cast.log · local only")
                                .monospace()
                                .size(11.0)
                                .color(DrustColors::TEXT_MUTED),
                        );
                    }
                });
        });

    if let Some(mode) = new_viewport_mode {
        app.set_viewport_mode(mode);
    }
    if config_changed {
        app.save_config();
    }
    if locate_adb {
        app.open_adb_file_picker();
    }
    if reset_adb {
        app.reset_custom_adb_path();
    }
    if copy_report {
        app.copy_error_report(ui.ctx());
    }
    if email_report {
        let report = app.copy_error_report(ui.ctx());
        let mailto = diagnostics::build_mailto_url(&app.config.support_email, &report);
        diagnostics::open_mailto(&mailto);
    }
    if open_logs {
        diagnostics::open_logs_folder();
    }
}

fn render_viewport_mode_card(ui: &mut egui::Ui, mode: ViewportMode, selected: bool) -> bool {
    let fill = if selected {
        DrustColors::ACCENT_TINT_BG
    } else {
        DrustColors::BG_SURFACE
    };
    let stroke = if selected {
        Stroke::new(1.5_f32, DrustColors::ACCENT_PRIMARY)
    } else {
        Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT)
    };

    let (title, desc) = match mode {
        ViewportMode::Docked => (
            "Combined (In-App)",
            "Embeds the live phone screen inside the Stage tab. Clean single-window setup.",
        ),
        ViewportMode::Separate => (
            "Separate Window (OBS)",
            "Opens a dedicated 'Drust Cast - Viewport' window for OBS & TikTok LIVE Studio Window Capture.",
        ),
    };

    let resp = egui::Frame::none()
        .fill(fill)
        .stroke(stroke)
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::same(12.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(88.0);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (icon_r, _) = ui.allocate_exact_size(vec2(26.0, 20.0), Sense::hover());
                    let ic_col = if selected {
                        DrustColors::ACCENT_TEXT
                    } else {
                        DrustColors::TEXT_SECONDARY
                    };
                    match mode {
                        ViewportMode::Docked => {
                            icons::paint_mode_docked_icon(ui.painter(), icon_r, ic_col)
                        }
                        ViewportMode::Separate => {
                            icons::paint_mode_separate_icon(ui.painter(), icon_r, ic_col)
                        }
                    }
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(title)
                            .size(13.5)
                            .strong()
                            .color(if selected {
                                DrustColors::ACCENT_TEXT
                            } else {
                                DrustColors::TEXT_PRIMARY
                            }),
                    );
                    if selected {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            render_badge(
                                ui,
                                "Active",
                                DrustColors::ACCENT_PRIMARY,
                                DrustColors::ACCENT_PRIMARY,
                                DrustColors::TEXT_ON_ACCENT,
                            );
                        });
                    }
                });
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(desc)
                            .size(12.0)
                            .color(DrustColors::TEXT_SECONDARY),
                    )
                    .wrap(),
                );
            });
        })
        .response
        .interact(Sense::click());

    resp.clicked() && !selected
}

// ============================================================================
// Shared Stage Sub-Components (Diagnostics, Toasts, Devices, Empty State)
// ============================================================================

fn render_diagnostic_and_toasts(app: &mut DrustCastApp, ui: &mut egui::Ui) {
    let mut locate_adb_clicked = false;
    if app.adb_path.is_none() {
        egui::Frame::none()
            .fill(DrustColors::STATUS_RED_BG)
            .stroke(Stroke::new(1.0_f32, DrustColors::STATUS_RED_BORDER))
            .rounding(Rounding::same(8.0))
            .inner_margin(Margin::same(12.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("ADB not found")
                        .size(13.5)
                        .strong()
                        .color(DrustColors::STATUS_RED),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Drust Cast requires Android Platform Tools (adb.exe) to communicate with your phone.")
                        .size(12.0)
                        .color(DrustColors::TEXT_SECONDARY),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let btn = egui::Button::new(
                        RichText::new("Locate adb.exe...")
                            .size(12.5)
                            .strong()
                            .color(DrustColors::TEXT_ON_ACCENT),
                    )
                    .fill(DrustColors::ACCENT_PRIMARY)
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(6.0))
                    .min_size(vec2(0.0, 30.0));
                    if ui.add(btn).clicked() {
                        locate_adb_clicked = true;
                    }
                    ui.hyperlink_to(
                        RichText::new("Download Platform Tools")
                            .size(12.5)
                            .color(DrustColors::ACCENT_TEXT),
                        "https://developer.android.com/tools/releases/platform-tools",
                    );
                });
            });
        ui.add_space(8.0);
    }

    if app.server_jar.is_none() {
        egui::Frame::none()
            .fill(DrustColors::STATUS_RED_BG)
            .stroke(Stroke::new(1.0_f32, DrustColors::STATUS_RED_BORDER))
            .rounding(Rounding::same(8.0))
            .inner_margin(Margin::same(12.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("Streaming server binary missing")
                        .size(13.5)
                        .strong()
                        .color(DrustColors::STATUS_RED),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Expected assets/scrcpy-server next to the application.")
                        .size(12.0)
                        .color(DrustColors::TEXT_SECONDARY),
                );
            });
        ui.add_space(8.0);
    }

    let below_11_version = app
        .active_session
        .as_ref()
        .filter(|s| s.device.is_android_below_11())
        .map(|s| s.device.android_version.clone())
        .or_else(|| {
            app.devices
                .iter()
                .find(|d| d.is_android_below_11())
                .map(|d| d.android_version.clone())
        });

    if let Some(ver) = below_11_version {
        let ver_label = if ver.is_empty() {
            "unknown".to_string()
        } else {
            ver
        };
        egui::Frame::none()
            .fill(DrustColors::STATUS_AMBER_BG)
            .stroke(Stroke::new(1.0_f32, DrustColors::STATUS_AMBER_BORDER))
            .rounding(Rounding::same(8.0))
            .inner_margin(Margin::same(12.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(format!("Android < 11 detected (Android {})", ver_label))
                        .size(13.0)
                        .strong()
                        .color(DrustColors::STATUS_AMBER),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new("Internal audio capture requires Android 11 or newer. Drust Cast will cast video only for this device.")
                        .size(12.0)
                        .color(DrustColors::TEXT_SECONDARY),
                );
            });
        ui.add_space(8.0);
    }

    render_toasts_only(app, ui);

    if locate_adb_clicked {
        app.open_adb_file_picker();
    }
}

fn render_toasts_only(app: &mut DrustCastApp, ui: &mut egui::Ui) {
    let mut dismiss_id: Option<u64> = None;
    let mut copy_report_clicked = false;
    for toast in &app.toasts {
        let (bg, border, fg) = match toast.tone {
            ToastTone::Green => (
                DrustColors::STATUS_GREEN_BG,
                DrustColors::STATUS_GREEN_BORDER,
                DrustColors::STATUS_GREEN,
            ),
            ToastTone::Blue => (
                DrustColors::STATUS_BLUE_BG,
                DrustColors::STATUS_BLUE_BORDER,
                DrustColors::STATUS_BLUE,
            ),
            ToastTone::Amber => (
                DrustColors::STATUS_AMBER_BG,
                DrustColors::STATUS_AMBER_BORDER,
                DrustColors::STATUS_AMBER,
            ),
            ToastTone::Red => (
                DrustColors::STATUS_RED_BG,
                DrustColors::STATUS_RED_BORDER,
                DrustColors::STATUS_RED,
            ),
        };
        egui::Frame::none()
            .fill(bg)
            .stroke(Stroke::new(1.0_f32, border))
            .rounding(Rounding::same(8.0))
            .inner_margin(Margin::symmetric(12.0, 8.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&toast.text).size(12.5).color(fg));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let x_btn = egui::Button::new(
                            RichText::new("X").size(11.0).strong().color(fg),
                        )
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::NONE);
                        if ui.add(x_btn).clicked() {
                            dismiss_id = Some(toast.id);
                        }

                        if toast.tone == ToastTone::Red {
                            let copy_btn = egui::Button::new(
                                RichText::new("Copy Report")
                                    .size(11.0)
                                    .strong()
                                    .color(DrustColors::ACCENT_TEXT),
                            )
                            .fill(DrustColors::BG_ELEVATED)
                            .stroke(Stroke::new(1.0_f32, border))
                            .rounding(Rounding::same(4.0))
                            .min_size(vec2(0.0, 22.0));
                            if ui.add(copy_btn).clicked() {
                                copy_report_clicked = true;
                            }
                        }
                    });
                });
            });
        ui.add_space(6.0);
    }
    if let Some(id) = dismiss_id {
        app.toasts.retain(|t| t.id != id);
    }
    if copy_report_clicked {
        app.copy_error_report(ui.ctx());
        app.push_toast(ToastTone::Green, "Diagnostic report copied to clipboard.");
    }
}

fn render_devices_section(app: &mut DrustCastApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    ui.horizontal(|ui| {
        let heading = if app.devices.is_empty() {
            "Connected Devices".to_string()
        } else {
            format!("Connected Devices ({})", app.devices.len())
        };
        ui.label(
            RichText::new(heading)
                .size(14.0)
                .strong()
                .color(DrustColors::TEXT_PRIMARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new("Auto-scanning")
                    .monospace()
                    .size(11.0)
                    .color(DrustColors::TEXT_MUTED),
            );
        });
    });
    ui.add_space(8.0);

    let discovered_wifi = app.unconnected_mdns_connect_services();
    if app.devices.is_empty() {
        if !discovered_wifi.is_empty() {
            render_mdns_discovered_section(app, ui, &discovered_wifi);
            ui.add_space(10.0);
        }
        render_empty_state(app, ui);
        return;
    }

    let devices_snapshot = app.devices.clone();
    let active_serial = app
        .active_session
        .as_ref()
        .map(|s| s.device.serial.clone());
    let active_connecting = app
        .active_session
        .as_ref()
        .map(|s| s.is_connecting())
        .unwrap_or(false);

    let mut start_device: Option<AndroidDevice> = None;
    let mut stop_clicked = false;
    let mut switch_serial: Option<String> = None;
    let mut disconnect_ep: Option<String> = None;

    for device in &devices_snapshot {
        let is_this_casting = active_serial.as_deref() == Some(device.serial.as_str());
        let another_is_casting = active_serial.is_some() && !is_this_casting;
        let is_switching = app.switching_serial.as_deref() == Some(device.serial.as_str());
        let can_cast_env = app.adb_path.is_some() && app.server_jar.is_some();

        let (card_fill, card_stroke) = if is_this_casting {
            (
                DrustColors::BG_SURFACE,
                Stroke::new(1.5_f32, DrustColors::STATUS_GREEN),
            )
        } else if device.state == DeviceState::Unauthorized {
            (
                DrustColors::STATUS_AMBER_BG,
                Stroke::new(1.5_f32, DrustColors::STATUS_AMBER_BORDER),
            )
        } else {
            (
                DrustColors::BG_SURFACE,
                Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE),
            )
        };

        egui::Frame::none()
            .fill(card_fill)
            .stroke(card_stroke)
            .rounding(Rounding::same(8.0))
            .inner_margin(Margin::same(14.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());

                // Top Row: Model + Badges
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&device.model)
                            .size(15.0)
                            .strong()
                            .color(DrustColors::TEXT_PRIMARY),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if device.state == DeviceState::Unauthorized {
                            render_badge(
                                ui,
                                "Unauthorized",
                                DrustColors::STATUS_AMBER_BG,
                                DrustColors::STATUS_AMBER_BORDER,
                                DrustColors::STATUS_AMBER,
                            );
                        } else if device.state == DeviceState::Offline {
                            render_badge(
                                ui,
                                "Offline",
                                DrustColors::STATUS_RED_BG,
                                DrustColors::STATUS_RED_BORDER,
                                DrustColors::STATUS_RED,
                            );
                        } else if !device.android_version.is_empty() {
                            if device.is_android_below_11() {
                                render_badge(
                                    ui,
                                    &format!("Android {} (No Audio)", device.android_version),
                                    DrustColors::STATUS_AMBER_BG,
                                    DrustColors::STATUS_AMBER_BORDER,
                                    DrustColors::STATUS_AMBER,
                                );
                            } else {
                                render_badge(
                                    ui,
                                    &format!("Android {}", device.android_version),
                                    DrustColors::BG_ELEVATED,
                                    DrustColors::BORDER_SUBTLE,
                                    DrustColors::TEXT_SECONDARY,
                                );
                            }
                        }

                        match device.connection {
                            DeviceConnection::Usb => render_badge(
                                ui,
                                "USB",
                                DrustColors::STATUS_GREEN_BG,
                                DrustColors::STATUS_GREEN_BORDER,
                                DrustColors::STATUS_GREEN,
                            ),
                            DeviceConnection::Wifi => render_badge(
                                ui,
                                "Wi-Fi",
                                DrustColors::STATUS_BLUE_BG,
                                DrustColors::STATUS_BLUE_BORDER,
                                DrustColors::STATUS_BLUE,
                            ),
                        }
                    });
                });

                ui.add_space(4.0);

                // Middle Row: Serial + Capability
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&device.serial)
                            .monospace()
                            .size(12.0)
                            .color(DrustColors::TEXT_MUTED),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if is_this_casting {
                            render_badge(
                                ui,
                                "Streaming",
                                DrustColors::STATUS_GREEN_BG,
                                DrustColors::STATUS_GREEN_BORDER,
                                DrustColors::STATUS_GREEN,
                            );
                        } else if device.state == DeviceState::Online {
                            if device.audio_capable() {
                                ui.label(
                                    RichText::new("Audio Ready")
                                        .size(12.0)
                                        .color(DrustColors::TEXT_SECONDARY),
                                );
                            } else {
                                ui.label(
                                    RichText::new("Video Only")
                                        .size(12.0)
                                        .color(DrustColors::STATUS_AMBER),
                                );
                            }
                        }
                    });
                });

                if device.state == DeviceState::Unauthorized {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("Unlock your phone and tap Allow USB Debugging.")
                            .size(12.0)
                            .color(DrustColors::TEXT_SECONDARY),
                    );
                }

                ui.add_space(12.0);

                // Action Row
                ui.horizontal_wrapped(|ui| {
                    if !is_this_casting && device.state == DeviceState::Online {
                        match device.connection {
                            DeviceConnection::Usb => {
                                let lbl = if is_switching {
                                    "Switching..."
                                } else {
                                    "Switch to Wi-Fi"
                                };
                                let btn = egui::Button::new(
                                    RichText::new(lbl)
                                        .size(12.5)
                                        .color(DrustColors::TEXT_PRIMARY),
                                )
                                .fill(DrustColors::BG_ELEVATED)
                                .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                                .rounding(Rounding::same(6.0))
                                .min_size(vec2(0.0, 30.0));
                                if ui.add_enabled(!is_switching, btn).clicked() {
                                    switch_serial = Some(device.serial.clone());
                                }
                                if is_switching {
                                    ui.add(
                                        egui::Spinner::new()
                                            .size(14.0)
                                            .color(DrustColors::ACCENT_TEXT),
                                    );
                                }
                            }
                            DeviceConnection::Wifi => {
                                let btn = egui::Button::new(
                                    RichText::new("Disconnect")
                                        .size(12.5)
                                        .color(DrustColors::TEXT_SECONDARY),
                                )
                                .fill(DrustColors::BG_ELEVATED)
                                .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE))
                                .rounding(Rounding::same(6.0))
                                .min_size(vec2(0.0, 30.0));
                                if ui.add(btn).clicked() {
                                    disconnect_ep = Some(device.serial.clone());
                                }
                            }
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if device.state == DeviceState::Unauthorized {
                            let wait_btn = egui::Button::new(
                                RichText::new("Waiting for Approval...")
                                    .size(13.0)
                                    .color(DrustColors::TEXT_DISABLED),
                            )
                            .fill(DrustColors::BG_ELEVATED)
                            .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE))
                            .rounding(Rounding::same(6.0))
                            .min_size(vec2(148.0, 36.0));
                            ui.add_enabled(false, wait_btn);
                        } else if is_this_casting && active_connecting {
                            let conn_btn = egui::Button::new(
                                RichText::new("Connecting...")
                                    .size(13.0)
                                    .strong()
                                    .color(DrustColors::TEXT_ON_ACCENT),
                            )
                            .fill(DrustColors::ACCENT_PRESSED)
                            .stroke(Stroke::NONE)
                            .rounding(Rounding::same(6.0))
                            .min_size(vec2(132.0, 36.0));
                            ui.add_enabled(false, conn_btn);
                            ui.add(
                                egui::Spinner::new()
                                    .size(16.0)
                                    .color(DrustColors::ACCENT_TEXT),
                            );
                        } else if is_this_casting {
                            let stop_btn = egui::Button::new(
                                RichText::new("Stop Casting")
                                    .size(13.0)
                                    .strong()
                                    .color(DrustColors::TEXT_ON_DANGER),
                            )
                            .fill(DrustColors::DANGER_BTN)
                            .stroke(Stroke::NONE)
                            .rounding(Rounding::same(6.0))
                            .min_size(vec2(132.0, 36.0));
                            if ui.add(stop_btn).clicked() {
                                stop_clicked = true;
                            }
                        } else {
                            let enabled = can_cast_env
                                && !another_is_casting
                                && device.state == DeviceState::Online;
                            let start_btn = egui::Button::new(
                                RichText::new("Start Casting")
                                    .size(13.0)
                                    .strong()
                                    .color(if enabled {
                                        DrustColors::TEXT_ON_ACCENT
                                    } else {
                                        DrustColors::TEXT_DISABLED
                                    }),
                            )
                            .fill(if enabled {
                                DrustColors::ACCENT_PRIMARY
                            } else {
                                DrustColors::BG_ELEVATED
                            })
                            .stroke(Stroke::NONE)
                            .rounding(Rounding::same(6.0))
                            .min_size(vec2(132.0, 36.0));
                            let resp = ui.add_enabled(enabled, start_btn);
                            if another_is_casting {
                                resp.on_disabled_hover_text("Stop active cast first");
                            } else if resp.clicked() {
                                start_device = Some(device.clone());
                            }
                        }
                    });
                });
            });

        ui.add_space(10.0);
    }

    if stop_clicked {
        app.stop_casting();
    }
    if let Some(dev) = start_device {
        app.start_casting(dev, ctx);
    }
    if let Some(serial) = switch_serial {
        app.trigger_switch_usb_to_wifi(serial);
    }
    if let Some(ep) = disconnect_ep {
        app.trigger_disconnect_wifi(ep);
    }

    if !discovered_wifi.is_empty() {
        ui.add_space(12.0);
        render_mdns_discovered_section(app, ui, &discovered_wifi);
    }
}

fn render_mdns_discovered_section(
    app: &mut DrustCastApp,
    ui: &mut egui::Ui,
    discovered: &[crate::adb::MdnsService],
) {
    ui.label(
        RichText::new("DISCOVERED ON WI-FI (READY TO CONNECT)")
            .size(11.0)
            .strong()
            .color(DrustColors::STATUS_BLUE),
    );
    ui.add_space(6.0);

    let mut connect_endpoint: Option<String> = None;
    for svc in discovered {
        egui::Frame::none()
            .fill(DrustColors::BG_SURFACE)
            .stroke(Stroke::new(1.0_f32, DrustColors::STATUS_BLUE_BORDER))
            .rounding(Rounding::same(10.0))
            .inner_margin(Margin::symmetric(14.0, 12.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            render_badge(
                                ui,
                                "Wi-Fi Ready",
                                DrustColors::STATUS_BLUE_BG,
                                DrustColors::STATUS_BLUE_BORDER,
                                DrustColors::STATUS_BLUE,
                            );
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(&svc.endpoint)
                                    .monospace()
                                    .size(13.5)
                                    .strong()
                                    .color(DrustColors::TEXT_PRIMARY),
                            );
                        });
                        ui.add_space(3.0);
                        ui.label(
                            RichText::new(
                                "Paired Android Wireless Debugging device found on this network — no QR re-pairing needed.",
                            )
                            .size(11.5)
                            .color(DrustColors::TEXT_SECONDARY),
                        );
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let btn = egui::Button::new(
                            RichText::new(if app.wifi_connecting {
                                "Connecting..."
                            } else {
                                "Connect Wi-Fi"
                            })
                            .size(12.5)
                            .strong()
                            .color(DrustColors::TEXT_ON_ACCENT),
                        )
                        .fill(DrustColors::ACCENT_PRIMARY)
                        .stroke(Stroke::NONE)
                        .rounding(Rounding::same(6.0))
                        .min_size(vec2(118.0, 32.0));

                        if ui.add_enabled(!app.wifi_connecting, btn).clicked() {
                            connect_endpoint = Some(svc.endpoint.clone());
                        }
                    });
                });
            });
        ui.add_space(6.0);
    }

    if let Some(ep) = connect_endpoint {
        app.start_wifi_connect(&ep);
    }
}

fn render_empty_state(app: &mut DrustCastApp, ui: &mut egui::Ui) {
    ui.add_space(12.0);
    egui::Frame::none()
        .fill(DrustColors::BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE))
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::same(24.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                let (icon_r, _) = ui.allocate_exact_size(vec2(36.0, 42.0), Sense::hover());
                icons::paint_phone_empty_icon(ui.painter(), icon_r, DrustColors::TEXT_MUTED);
                ui.add_space(10.0);
                ui.label(
                    RichText::new("No Android devices detected")
                        .size(15.0)
                        .strong()
                        .color(DrustColors::TEXT_PRIMARY),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Enable USB Debugging and connect via USB cable, or pair over Wi-Fi.")
                        .size(12.5)
                        .color(DrustColors::TEXT_SECONDARY),
                );
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    let wifi_btn = egui::Button::new(
                        RichText::new("Connect Wi-Fi")
                            .size(12.5)
                            .color(DrustColors::TEXT_PRIMARY),
                    )
                    .fill(DrustColors::BG_ELEVATED)
                    .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                    .rounding(Rounding::same(6.0))
                    .min_size(vec2(116.0, 32.0));
                    if ui.add(wifi_btn).clicked() {
                        app.show_wifi_modal = true;
                        app.wifi_error = None;
                    }

                    let ref_btn = egui::Button::new(
                        RichText::new("Refresh")
                            .size(12.5)
                            .color(DrustColors::TEXT_SECONDARY),
                    )
                    .fill(DrustColors::BG_PANEL)
                    .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE))
                    .rounding(Rounding::same(6.0))
                    .min_size(vec2(84.0, 32.0));
                    if ui.add(ref_btn).clicked() {
                        app.trigger_refresh();
                    }

                    let reset_btn = egui::Button::new(
                        RichText::new(if app.adb_resetting {
                            "Resetting..."
                        } else {
                            "Reset ADB mDNS"
                        })
                        .size(12.5)
                        .color(DrustColors::TEXT_SECONDARY),
                    )
                    .fill(DrustColors::BG_PANEL)
                    .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE))
                    .rounding(Rounding::same(6.0))
                    .min_size(vec2(126.0, 32.0));
                    let can_reset = app.active_session.is_none() && !app.adb_resetting;
                    if ui
                        .add_enabled(can_reset, reset_btn)
                        .on_hover_text(
                            "Restarts ADB daemon to refresh Wi-Fi discovery after switching networks (e.g. Office <-> Home).",
                        )
                        .clicked()
                    {
                        app.trigger_reset_adb_server();
                    }
                });
            });
        });
}

// ============================================================================
// Primitive Helpers
// ============================================================================

fn render_badge(ui: &mut egui::Ui, label: &str, bg: Color32, border: Color32, text: Color32) {
    egui::Frame::none()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .rounding(Rounding::same(4.0))
        .inner_margin(Margin::symmetric(6.0, 2.0))
        .show(ui, |ui| {
            ui.label(RichText::new(label).size(11.0).strong().color(text));
        });
}

fn render_toggle_row(ui: &mut egui::Ui, title: &str, subtitle: &str, value: &mut bool) -> bool {
    let mut switch_changed = false;
    let label_max_width = (ui.available_width() - 48.0).max(80.0);
    let resp = ui
        .horizontal(|ui| {
            ui.set_min_height(36.0);
            ui.vertical(|ui| {
                ui.set_max_width(label_max_width);
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add(
                    egui::Label::new(
                        RichText::new(title)
                            .size(13.0)
                            .color(DrustColors::TEXT_PRIMARY),
                    )
                    .wrap(),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(subtitle)
                            .size(11.5)
                            .color(DrustColors::TEXT_MUTED),
                    )
                    .wrap(),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if render_switch(ui, value) {
                    switch_changed = true;
                }
            });
        })
        .response
        .interact(Sense::click());

    let mut changed = switch_changed;
    if !switch_changed && resp.clicked() {
        *value = !*value;
        changed = true;
    }
    ui.add_space(4.0);
    changed
}

/// Custom 36x20px Studio Dark toggle switch with 14px circular thumb.
fn render_switch(ui: &mut egui::Ui, on: &mut bool) -> bool {
    let desired_size = Vec2::new(36.0, 20.0);
    let (rect, resp) = ui.allocate_exact_size(desired_size, Sense::click());
    let mut changed = false;
    if resp.clicked() {
        *on = !*on;
        changed = true;
    }
    let painter = ui.painter();
    let track_fill = if *on {
        DrustColors::ACCENT_PRIMARY
    } else {
        DrustColors::BG_ELEVATED
    };
    let track_stroke = if *on {
        Stroke::new(1.0_f32, DrustColors::ACCENT_TEXT)
    } else {
        Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT)
    };
    painter.rect(rect, Rounding::same(10.0), track_fill, track_stroke);

    let thumb_x = if *on {
        rect.right() - 10.0
    } else {
        rect.left() + 10.0
    };
    painter.circle_filled(
        pos2(thumb_x, rect.center().y),
        7.0,
        if *on {
            DrustColors::TEXT_ON_ACCENT
        } else {
            DrustColors::TEXT_PRIMARY
        },
    );
    changed
}
