use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Margin, Rect, RichText, Rounding, Sense, Stroke, Vec2};

use crate::config::ViewportMode;
use crate::session::SessionPhase;
use crate::theme::DrustColors;
use crate::ui::{DrustCastApp, NavTab};

pub fn render_casting_viewport(app: &mut DrustCastApp, ctx: &egui::Context) {
    let initial_size = match app.config.screen_orientation {
        crate::config::ScreenOrientation::Landscape => [960.0, 540.0],
        _ => [405.0, 720.0],
    };
    let builder = egui::ViewportBuilder::default()
        .with_title("Drust Cast - Viewport")
        .with_inner_size(initial_size)
        .with_min_inner_size([240.0, 240.0])
        .with_window_level(if app.config.always_on_top {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        });

    let viewport_id = app.viewport_id;
    let mut stop_requested = false;
    let mut reconnect_requested = false;
    let mut toggle_clean_feed = false;
    let mut toggle_screen_off = false;
    let mut rotate_requested = false;
    let mut dock_requested = false;

    ctx.show_viewport_immediate(viewport_id, builder, |viewport_ctx, _class| {
        if viewport_ctx.input(|i| i.viewport().close_requested()) {
            stop_requested = true;
        }

        // Apply live Always-on-Top changes to the already-open viewport window.
        if app.viewport_state.applied_always_on_top != Some(app.config.always_on_top) {
            let level = if app.config.always_on_top {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            };
            viewport_ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
            app.viewport_state.applied_always_on_top = Some(app.config.always_on_top);
        }

        // Ctrl+Shift+C toggles Clean Feed Mode from the viewport window as well.
        if viewport_ctx
            .input(|i| i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::C))
        {
            toggle_clean_feed = true;
        }

        // Pull latest decoded video frame into GPU texture (drop-stale-frame policy,
        // resetting handle cleanly if switching from Docked -> Separate).
        app.sync_viewport_texture(viewport_ctx, false);

        // Track pointer movement for 2-second HUD auto-hide when not in Clean Feed Mode.
        let show_hud = if app.config.clean_feed {
            false
        } else {
            let hover_pos = viewport_ctx.input(|i| i.pointer.hover_pos());
            if let Some(pos) = hover_pos {
                if app.viewport_state.last_pointer_pos != Some(pos) {
                    app.viewport_state.last_pointer_pos = Some(pos);
                    app.viewport_state.last_pointer_move = Some(Instant::now());
                }
            } else {
                app.viewport_state.last_pointer_pos = None;
                app.viewport_state.last_pointer_move = None;
            }

            let recently_moved = app
                .viewport_state
                .last_pointer_move
                .map(|t| t.elapsed() < Duration::from_secs(2))
                .unwrap_or(false);

            let visible = app.viewport_state.hud_pinned || recently_moved;
            if visible && !app.viewport_state.hud_pinned {
                viewport_ctx.request_repaint_after(Duration::from_millis(250));
            }
            visible
        };

        let phase = app
            .active_session
            .as_ref()
            .map(|s| s.phase())
            .unwrap_or(SessionPhase::Idle);
        let telemetry = app.active_session.as_ref().map(|s| s.telemetry());

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(DrustColors::BG_VIEWPORT))
            .show(viewport_ctx, |ui| {
                let avail_rect = ui.max_rect();

                // 1. Render pure aspect-ratio-locked video canvas with zero-CPU GPU orientation rotation
                let mut video_dest: Option<(Rect, u32, u32, u8)> = None;
                if let Some(ref tex) = app.viewport_state.texture {
                    let raw_size = tex.size_vec2();
                    if raw_size.x > 0.0 && raw_size.y > 0.0 {
                        let turns = app.config.screen_orientation.effective_quarter_turns(
                            raw_size.x,
                            raw_size.y,
                            app.config.rotation_quarter_turns,
                        );
                        let display_tex_size = if turns == 1 || turns == 3 {
                            Vec2::new(raw_size.y, raw_size.x)
                        } else {
                            raw_size
                        };

                        // Automatically resize the Viewport window when displayed orientation/aspect changes.
                        let disp_dims = (
                            display_tex_size.x.round() as u32,
                            display_tex_size.y.round() as u32,
                        );
                        if app.viewport_state.last_display_dims != Some(disp_dims) {
                            let target_window = compute_ideal_viewport_size(
                                display_tex_size.x,
                                display_tex_size.y,
                            );
                            viewport_ctx
                                .send_viewport_cmd(egui::ViewportCommand::InnerSize(target_window));
                            app.viewport_state.last_display_dims = Some(disp_dims);
                        }

                        let dest_size = if app.viewport_state.scale_one_to_one {
                            display_tex_size
                        } else {
                            let scale = (avail_rect.width() / display_tex_size.x)
                                .min(avail_rect.height() / display_tex_size.y);
                            display_tex_size * scale
                        };
                        let dest_rect = Rect::from_center_size(avail_rect.center(), dest_size);
                        paint_rotated_texture(ui.painter(), tex.id(), dest_rect, turns);
                        video_dest =
                            Some((dest_rect, raw_size.x as u32, raw_size.y as u32, turns));
                    }
                }

                // 2. Render Standard Mode Hover HUD (completely skipped in Clean Feed Mode)
                let mut active_hud_rect: Option<Rect> = None;
                if show_hud && matches!(phase, SessionPhase::Streaming) {
                    if let Some(ref tel) = telemetry {
                        let hud_rect = Rect::from_min_size(
                            avail_rect.min,
                            Vec2::new(avail_rect.width(), 36.0),
                        );
                        active_hud_rect = Some(hud_rect);
                        ui.painter().rect_filled(hud_rect, Rounding::ZERO, DrustColors::BG_HUD);

                        ui.allocate_new_ui(
                            egui::UiBuilder::new().max_rect(hud_rect.shrink2(Vec2::new(10.0, 4.0))),
                            |ui| {
                                ui.horizontal_centered(|ui| {
                                    // Left telemetry readout (compact on narrow portrait viewports < 620px)
                                    let (dot, _) =
                                        ui.allocate_exact_size(Vec2::new(6.0, 6.0), Sense::hover());
                                    ui.painter().circle_filled(
                                        dot.center(),
                                        3.0,
                                        DrustColors::STATUS_GREEN,
                                    );
                                    let bat_part = app
                                        .battery_thermal
                                        .map(|b| {
                                            if b.is_overheat() {
                                                format!(" | {}% | {:.1}°C HOT!", b.level_pct, b.temp_c)
                                            } else {
                                                format!(
                                                    " | {} {}% | {:.1}°C",
                                                    b.prefix(),
                                                    b.level_pct,
                                                    b.temp_c
                                                )
                                            }
                                        })
                                        .unwrap_or_default();
                                    let text = if avail_rect.width() < 620.0 {
                                        let short_bat = app
                                            .battery_thermal
                                            .map(|b| format!(" | {:.1}°C", b.temp_c))
                                            .unwrap_or_default();
                                        format!(
                                            "{:.0} FPS | {} ms{}",
                                            tel.fps, tel.latency_ms, short_bat
                                        )
                                    } else {
                                        format!(
                                            "{:.0} FPS | {} ms | {:.1} Mbps | {} | {}{}",
                                            tel.fps,
                                            tel.latency_ms,
                                            tel.bitrate_mbps,
                                            tel.connection.label(),
                                            tel.audio_status.label(),
                                            bat_part
                                        )
                                    };
                                    ui.label(
                                        RichText::new(text)
                                            .monospace()
                                            .size(12.0)
                                            .color(DrustColors::TEXT_PRIMARY),
                                    );

                                    // Right compact controls — declared in reverse for Layout::right_to_left
                                    // Visual L->R order: Fit/1:1 | Rotate | Screen Off | Clean Feed | Pin | Dock | Disconnect
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.x = 4.0;

                                            let disc_btn = egui::Button::new(
                                                RichText::new("Disconnect")
                                                    .size(11.5)
                                                    .color(DrustColors::STATUS_RED),
                                            )
                                            .fill(DrustColors::STATUS_RED_BG)
                                            .stroke(Stroke::new(
                                                1.0_f32,
                                                DrustColors::STATUS_RED_BORDER,
                                            ))
                                            .rounding(Rounding::same(5.0))
                                            .min_size(Vec2::new(0.0, 26.0));
                                            if ui.add(disc_btn).clicked() {
                                                stop_requested = true;
                                            }

                                            let dock_btn = egui::Button::new(
                                                RichText::new("Dock")
                                                    .size(11.5)
                                                    .color(DrustColors::ACCENT_TEXT),
                                            )
                                            .fill(DrustColors::BG_ELEVATED)
                                            .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                                            .rounding(Rounding::same(5.0))
                                            .min_size(Vec2::new(0.0, 26.0));
                                            if ui
                                                .add(dock_btn)
                                                .on_hover_text(
                                                    "Combine phone screen back into the main app Stage",
                                                )
                                                .clicked()
                                            {
                                                dock_requested = true;
                                            }

                                            let pin_active = app.viewport_state.hud_pinned;
                                            let pin_btn = egui::Button::new(
                                                RichText::new("Pin").size(11.5).color(
                                                    if pin_active {
                                                        DrustColors::ACCENT_TEXT
                                                    } else {
                                                        DrustColors::TEXT_PRIMARY
                                                    },
                                                ),
                                            )
                                            .fill(if pin_active {
                                                DrustColors::ACCENT_TINT_BG
                                            } else {
                                                DrustColors::BG_ELEVATED
                                            })
                                            .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                                            .rounding(Rounding::same(5.0))
                                            .min_size(Vec2::new(0.0, 26.0));
                                            if ui
                                                .add(pin_btn)
                                                .on_hover_text("Pin HUD telemetry bar")
                                                .clicked()
                                            {
                                                app.viewport_state.hud_pinned =
                                                    !app.viewport_state.hud_pinned;
                                            }

                                            let cf_btn = egui::Button::new(
                                                RichText::new("Clean Feed")
                                                    .size(11.5)
                                                    .color(DrustColors::TEXT_PRIMARY),
                                            )
                                            .fill(DrustColors::BG_ELEVATED)
                                            .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                                            .rounding(Rounding::same(5.0))
                                            .min_size(Vec2::new(0.0, 26.0));
                                            if ui
                                                .add(cf_btn)
                                                .on_hover_text(
                                                    "Clean Feed Mode for OBS (Ctrl+Shift+C)",
                                                )
                                                .clicked()
                                            {
                                                toggle_clean_feed = true;
                                            }

                                            // 1-Click Screen Off Quick Toggle
                                            let screen_off_active = app.config.turn_screen_off;
                                            let screen_off_tip = if screen_off_active {
                                                "Phone screen is OFF — click to turn physical screen back ON"
                                            } else {
                                                "Turn phone screen OFF while casting (mouse & keyboard still work)"
                                            };
                                            let screen_off_btn = egui::Button::new(
                                                RichText::new("Screen Off").size(11.5).color(
                                                    if screen_off_active {
                                                        DrustColors::ACCENT_TEXT
                                                    } else {
                                                        DrustColors::TEXT_PRIMARY
                                                    },
                                                ),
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
                                            .rounding(Rounding::same(5.0))
                                            .min_size(Vec2::new(0.0, 26.0));
                                            if ui
                                                .add(screen_off_btn)
                                                .on_hover_text(screen_off_tip)
                                                .clicked()
                                            {
                                                toggle_screen_off = true;
                                            }

                                            let rot_btn = egui::Button::new(
                                                RichText::new("Rotate")
                                                    .size(11.5)
                                                    .color(DrustColors::TEXT_PRIMARY),
                                            )
                                            .fill(DrustColors::BG_ELEVATED)
                                            .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                                            .rounding(Rounding::same(5.0))
                                            .min_size(Vec2::new(0.0, 26.0));
                                            if ui
                                                .add(rot_btn)
                                                .on_hover_text("Rotate viewport 90° clockwise")
                                                .clicked()
                                            {
                                                rotate_requested = true;
                                            }

                                            let scale_lbl = if app.viewport_state.scale_one_to_one {
                                                "1:1"
                                            } else {
                                                "Fit"
                                            };
                                            let scale_btn = egui::Button::new(
                                                RichText::new(scale_lbl)
                                                    .size(11.5)
                                                    .color(DrustColors::TEXT_PRIMARY),
                                            )
                                            .fill(DrustColors::BG_ELEVATED)
                                            .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                                            .rounding(Rounding::same(5.0))
                                            .min_size(Vec2::new(0.0, 26.0));
                                            if ui
                                                .add(scale_btn)
                                                .on_hover_text("Toggle Fit / 1:1 native pixel scale")
                                                .clicked()
                                            {
                                                app.viewport_state.scale_one_to_one =
                                                    !app.viewport_state.scale_one_to_one;
                                            }
                                        },
                                    );
                                });
                            },
                        );
                    }
                }

                // Direct PC-to-Android Mouse & Keyboard Control on Separate Viewport canvas
                if let Some(ref session) = app.active_session {
                    if matches!(phase, SessionPhase::Streaming) {
                        if let Some((dest_rect, raw_w, raw_h, turns)) = video_dest {
                            let hover_pos = viewport_ctx.input(|i| {
                                i.pointer.hover_pos().or_else(|| i.pointer.interact_pos())
                            });
                            let blocked_by_hud = active_hud_rect
                                .and_then(|hr| hover_pos.map(|p| hr.contains(p)))
                                .unwrap_or(false);
                            let outside_avail = hover_pos
                                .map(|p| !avail_rect.contains(p))
                                .unwrap_or(false);
                            crate::input::handle_canvas_input(
                                viewport_ctx,
                                dest_rect,
                                raw_w,
                                raw_h,
                                turns,
                                blocked_by_hud || outside_avail,
                                true,
                                app.config.clean_feed,
                                app.config.turn_screen_off,
                                &mut app.viewport_state.touch_state,
                                session,
                            );
                        }
                    } else {
                        crate::input::release_if_down(
                            &mut app.viewport_state.touch_state,
                            session,
                        );
                    }
                }

                // 2b. Drag-and-Drop File & APK Overlay + Dispatch on Separate Viewport
                app.handle_file_drop_and_overlay(viewport_ctx, avail_rect);

                // 3. Connecting Overlay
                if let SessionPhase::Connecting { device_model, step } = &phase {
                    ui.painter()
                        .rect_filled(avail_rect, Rounding::ZERO, DrustColors::BG_HUD);

                    egui::Area::new(egui::Id::new("drust_connecting_card"))
                        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                        .show(viewport_ctx, |ui| {
                            egui::Frame::none()
                                .fill(DrustColors::BG_SURFACE)
                                .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE))
                                .rounding(Rounding::same(10.0))
                                .inner_margin(Margin::same(20.0))
                                .show(ui, |ui| {
                                    ui.set_width(300.0);
                                    ui.vertical_centered(|ui| {
                                        ui.add(
                                            egui::Spinner::new()
                                                .size(24.0)
                                                .color(DrustColors::ACCENT_TEXT),
                                        );
                                        ui.add_space(10.0);
                                        ui.label(
                                            RichText::new(format!(
                                                "Starting cast on {}",
                                                device_model
                                            ))
                                            .size(14.5)
                                            .strong()
                                            .color(DrustColors::TEXT_PRIMARY),
                                        );
                                        ui.add_space(6.0);
                                        ui.label(
                                            RichText::new(step.label())
                                                .monospace()
                                                .size(12.0)
                                                .color(DrustColors::TEXT_SECONDARY),
                                        );
                                        ui.add_space(14.0);
                                        let cancel_btn = egui::Button::new(
                                            RichText::new("Cancel")
                                                .size(13.0)
                                                .color(DrustColors::TEXT_PRIMARY),
                                        )
                                        .fill(DrustColors::BG_ELEVATED)
                                        .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                                        .rounding(Rounding::same(6.0))
                                        .min_size(Vec2::new(96.0, 30.0));
                                        if ui.add(cancel_btn).clicked() {
                                            stop_requested = true;
                                        }
                                    });
                                });
                        });
                }

                // 4. Connection Lost / Reconnecting Overlay
                if let SessionPhase::Reconnecting {
                    device_model,
                    endpoint,
                    is_wifi,
                    attempt,
                    max_attempts,
                    retry_at,
                    paused,
                } = &phase
                {
                    ui.painter()
                        .rect_filled(avail_rect, Rounding::ZERO, DrustColors::BG_HUD);

                    let cause_text = if *is_wifi {
                        format!("Wi-Fi connection to {} dropped.", endpoint)
                    } else {
                        format!("USB connection to {} was interrupted.", device_model)
                    };

                    let retry_line = if *paused {
                        "Auto-reconnect paused. Check your cable or Wi-Fi network.".to_string()
                    } else {
                        let secs = retry_at
                            .map(|t| t.saturating_duration_since(Instant::now()).as_secs() + 1)
                            .unwrap_or(1);
                        format!(
                            "Reconnecting in {}s... (Attempt {}/{})",
                            secs, attempt, max_attempts
                        )
                    };

                    egui::Area::new(egui::Id::new("drust_reconnect_card"))
                        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                        .show(viewport_ctx, |ui| {
                            egui::Frame::none()
                                .fill(DrustColors::BG_SURFACE)
                                .stroke(Stroke::new(1.0_f32, DrustColors::STATUS_RED_BORDER))
                                .rounding(Rounding::same(10.0))
                                .inner_margin(Margin::same(20.0))
                                .show(ui, |ui| {
                                    ui.set_width(320.0);
                                    ui.label(
                                        RichText::new("Connection Lost")
                                            .size(15.0)
                                            .strong()
                                            .color(DrustColors::STATUS_RED),
                                    );
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(cause_text)
                                            .size(13.0)
                                            .color(DrustColors::TEXT_SECONDARY),
                                    );
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(retry_line)
                                            .monospace()
                                            .size(12.0)
                                            .color(DrustColors::TEXT_MUTED),
                                    );
                                    ui.add_space(14.0);
                                    ui.horizontal(|ui| {
                                        let recon_btn = egui::Button::new(
                                            RichText::new("Reconnect Now")
                                                .size(13.0)
                                                .strong()
                                                .color(DrustColors::TEXT_ON_ACCENT),
                                        )
                                        .fill(DrustColors::ACCENT_PRIMARY)
                                        .stroke(Stroke::NONE)
                                        .rounding(Rounding::same(6.0))
                                        .min_size(Vec2::new(124.0, 32.0));
                                        if ui.add(recon_btn).clicked() {
                                            reconnect_requested = true;
                                        }

                                        let back_btn = egui::Button::new(
                                            RichText::new("Back to Hub")
                                                .size(13.0)
                                                .color(DrustColors::TEXT_PRIMARY),
                                        )
                                        .fill(DrustColors::BG_ELEVATED)
                                        .stroke(Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT))
                                        .rounding(Rounding::same(6.0))
                                        .min_size(Vec2::new(104.0, 32.0));
                                        if ui.add(back_btn).clicked() {
                                            stop_requested = true;
                                        }
                                    });
                                });
                        });
                }
            });
    });

    if dock_requested {
        app.set_viewport_mode(ViewportMode::Docked);
        app.active_tab = NavTab::Stage;
    }
    if toggle_clean_feed {
        app.config.clean_feed = !app.config.clean_feed;
        app.save_config();
    }
    if toggle_screen_off {
        app.toggle_turn_screen_off();
    }
    if rotate_requested {
        app.config.rotation_quarter_turns = (app.config.rotation_quarter_turns + 1) % 4;
        app.save_config();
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

/// Computes a clean, aspect-ratio-matched window inner size for Portrait or Landscape frames.
fn compute_ideal_viewport_size(disp_w: f32, disp_h: f32) -> Vec2 {
    if disp_w <= 0.0 || disp_h <= 0.0 {
        return Vec2::new(405.0, 720.0);
    }
    let aspect = disp_w / disp_h;
    if disp_w > disp_h {
        // Landscape: wide horizontal window (960px wide, height matched to game aspect)
        let w = 960.0_f32;
        let h = (w / aspect).clamp(320.0, 640.0);
        Vec2::new(w, h)
    } else {
        // Portrait: tall vertical window (720px tall, width matched to phone aspect)
        let h = 720.0_f32;
        let w = (h * aspect).clamp(280.0, 560.0);
        Vec2::new(w, h)
    }
}

/// Paints a texture onto `rect` rotated clockwise by `quarter_turns` (`0..4`) entirely on GPU.
pub fn paint_rotated_texture(
    painter: &egui::Painter,
    tex_id: egui::TextureId,
    rect: Rect,
    quarter_turns: u8,
) {
    let (uv_tl, uv_tr, uv_br, uv_bl) = match quarter_turns % 4 {
        1 => (
            egui::pos2(0.0, 1.0),
            egui::pos2(0.0, 0.0),
            egui::pos2(1.0, 0.0),
            egui::pos2(1.0, 1.0),
        ),
        2 => (
            egui::pos2(1.0, 1.0),
            egui::pos2(0.0, 1.0),
            egui::pos2(0.0, 0.0),
            egui::pos2(1.0, 0.0),
        ),
        3 => (
            egui::pos2(1.0, 0.0),
            egui::pos2(1.0, 1.0),
            egui::pos2(0.0, 1.0),
            egui::pos2(0.0, 0.0),
        ),
        _ => (
            egui::pos2(0.0, 0.0),
            egui::pos2(1.0, 0.0),
            egui::pos2(1.0, 1.0),
            egui::pos2(0.0, 1.0),
        ),
    };

    let mut mesh = egui::Mesh::with_texture(tex_id);
    mesh.vertices.push(egui::epaint::Vertex {
        pos: rect.left_top(),
        uv: uv_tl,
        color: Color32::WHITE,
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: rect.right_top(),
        uv: uv_tr,
        color: Color32::WHITE,
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: rect.right_bottom(),
        uv: uv_br,
        color: Color32::WHITE,
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: rect.left_bottom(),
        uv: uv_bl,
        color: Color32::WHITE,
    });
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}
