use std::f32::consts::PI;

use eframe::egui::{self, pos2, vec2, Color32, Painter, Rect, Rounding, Stroke};

use crate::theme::DrustColors;

/// Concept 2 free-standing interlocking metallic silver-cyan ribbon "D" emblem.
/// Crisp and bold at 28x28px / 30x30px with zero outer box.
pub fn paint_brand_mark(painter: &Painter, rect: Rect) {
    let c = rect.center();
    let s = rect.width().min(rect.height());
    let silver_hi = Color32::from_rgb(226, 232, 240);
    let silver_mid = Color32::from_rgb(168, 184, 204);
    let cyan_rim = DrustColors::ACCENT_TEXT;

    let ribbon_w = (s * 0.145).max(2.6);
    let accent_w = (s * 0.11).max(2.0);

    // 1. Bold outer "D" ribbon arc curving from top-left around the right to bottom-left
    let left_x = c.x - s * 0.28;
    let top_y = c.y - s * 0.36;
    let bot_y = c.y + s * 0.36;
    let arc_cx = c.x - s * 0.04;
    let rx = s * 0.38;
    let ry = s * 0.36;
    let steps = 16;

    let mut outer_pts = Vec::with_capacity(steps + 3);
    outer_pts.push(pos2(left_x, top_y));
    for i in 0..=steps {
        let t = -PI * 0.5 + PI * (i as f32 / steps as f32);
        outer_pts.push(pos2(arc_cx + rx * t.cos(), c.y + ry * t.sin()));
    }
    outer_pts.push(pos2(left_x + s * 0.06, bot_y));
    painter.add(egui::Shape::line(
        outer_pts,
        Stroke::new(ribbon_w, silver_hi),
    ));

    // 2. Interlocking diagonal S-wave ribbon sweeping from upper-left stem through center to lower-right
    let s_pts = vec![
        pos2(left_x + s * 0.02, top_y + s * 0.08),
        pos2(left_x + s * 0.10, c.y - s * 0.16),
        pos2(c.x + s * 0.04, c.y - s * 0.02),
        pos2(c.x + s * 0.14, c.y + s * 0.14),
        pos2(c.x - s * 0.04, bot_y - s * 0.06),
    ];
    painter.add(egui::Shape::line(s_pts, Stroke::new(accent_w, silver_mid)));

    // 3. Crisp vertical-curved left inner accent stroke (completes the "D" silhouette with negative space)
    let stem_pts = vec![
        pos2(left_x + s * 0.02, c.y - s * 0.04),
        pos2(left_x + s * 0.02, bot_y - s * 0.04),
    ];
    painter.add(egui::Shape::line(stem_pts, Stroke::new(ribbon_w * 0.85, cyan_rim)));

    // 4. Subtle cyan highlight node at the top-left ribbon start
    painter.circle_filled(
        pos2(left_x + s * 0.02, top_y + s * 0.02),
        (ribbon_w * 0.45).max(1.4),
        cyan_rim,
    );
}

/// Crisp geometric circular Refresh arrow icon.
pub fn paint_refresh_icon(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.36;
    let stroke = Stroke::new(1.35_f32, color);

    // 270-degree arc from 25° to 305° (open at top-right)
    let start_deg = 35.0_f32;
    let end_deg = 320.0_f32;
    let steps = 14;
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let deg = start_deg + (end_deg - start_deg) * (i as f32 / steps as f32);
        let rad = deg.to_radians();
        pts.push(pos2(c.x + r * rad.cos(), c.y + r * rad.sin()));
    }
    if let Some(&tip) = pts.last() {
        painter.add(egui::Shape::line(pts, stroke));
        // Compact arrowhead at arc tip
        painter.line_segment([tip, pos2(tip.x - 3.6, tip.y - 0.6)], stroke);
        painter.line_segment([tip, pos2(tip.x - 0.4, tip.y - 3.6)], stroke);
    }
}

/// Crisp geometric Wi-Fi icon: 3 concentric upward signal arcs + base dot.
pub fn paint_wifi_icon(painter: &Painter, rect: Rect, color: Color32) {
    let origin = pos2(rect.center().x, rect.bottom() - 2.2);
    let s = rect.width().min(rect.height());
    let stroke = Stroke::new(1.35_f32, color);

    painter.circle_filled(origin, 1.25, color);

    for &frac in &[0.26_f32, 0.48_f32, 0.70_f32] {
        let r = s * frac;
        let steps = 8;
        let mut pts = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let deg = -135.0_f32 + 90.0_f32 * (i as f32 / steps as f32);
            let rad = deg.to_radians();
            pts.push(pos2(origin.x + r * rad.cos(), origin.y + r * rad.sin()));
        }
        painter.add(egui::Shape::line(pts, stroke));
    }
}

/// Real-time 14-segment Stereo Audio VU Meter (Top = Left, Bottom = Right).
/// Color zones: 0..9 Emerald Green, 9..12 Amber, 12..14 Red; unlit = subtle glass slot.
pub fn paint_stereo_vu_meter(
    painter: &Painter,
    rect: Rect,
    left_level: f32,
    right_level: f32,
    show_labels: bool,
) {
    const SEGMENTS: usize = 14;
    let label_w = if show_labels { 14.0 } else { 0.0 };
    let row_gap = if rect.height() >= 18.0 { 4.0 } else { 2.5 };
    let row_h = ((rect.height() - row_gap) * 0.5).max(3.0);
    let seg_gap = 2.0_f32;
    let bar_left = rect.left() + label_w;
    let bar_w = (rect.width() - label_w).max(28.0);
    let seg_w = ((bar_w - seg_gap * (SEGMENTS as f32 - 1.0)) / SEGMENTS as f32).max(2.0);
    let rounding = Rounding::same(if row_h >= 6.0 { 2.0 } else { 1.2 });

    let rows = [("L", left_level, rect.top()), ("R", right_level, rect.top() + row_h + row_gap)];
    for (lbl, level, y) in rows {
        if show_labels {
            painter.text(
                pos2(rect.left(), y + row_h * 0.5),
                egui::Align2::LEFT_CENTER,
                lbl,
                egui::FontId::monospace(10.0),
                DrustColors::TEXT_MUTED,
            );
        }
        let lit = (level.clamp(0.0, 1.0) * SEGMENTS as f32).round() as usize;
        for i in 0..SEGMENTS {
            let x = bar_left + i as f32 * (seg_w + seg_gap);
            let seg_rect = Rect::from_min_size(pos2(x, y), vec2(seg_w, row_h));
            let color = if i < lit {
                if i < 9 {
                    DrustColors::STATUS_GREEN
                } else if i < 12 {
                    DrustColors::STATUS_AMBER
                } else {
                    DrustColors::STATUS_RED
                }
            } else {
                DrustColors::VU_UNLIT_BG
            };
            painter.rect_filled(seg_rect, rounding, color);
        }
    }
}

/// Stage icon: outer rounded phone silhouette + horizontal home-bar line at bottom.
pub fn paint_nav_stage(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let phone = Rect::from_center_size(c, vec2(10.5, 14.0));
    painter.rect_stroke(phone, Rounding::same(2.0), Stroke::new(1.5_f32, color));
    painter.line_segment(
        [
            pos2(c.x - 2.2, phone.bottom() - 2.6),
            pos2(c.x + 2.2, phone.bottom() - 2.6),
        ],
        Stroke::new(1.4_f32, color),
    );
}

/// Video icon: rounded 14x10 frame + small right-pointing play triangle inside.
pub fn paint_nav_video(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let frame = Rect::from_center_size(c, vec2(14.0, 10.5));
    painter.rect_stroke(frame, Rounding::same(2.0), Stroke::new(1.5_f32, color));
    let pts = vec![
        pos2(c.x - 1.8, c.y - 2.5),
        pos2(c.x + 2.6, c.y),
        pos2(c.x - 1.8, c.y + 2.5),
    ];
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// Audio icon: 3 vertical equalizer bars of staggered height (6px, 12px, 8px).
pub fn paint_nav_audio(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let stroke = Stroke::new(1.8_f32, color);
    let bars = [(-4.2_f32, 3.0_f32), (0.0_f32, 6.0_f32), (4.2_f32, 4.0_f32)];
    for (dx, half_h) in bars {
        painter.line_segment(
            [pos2(c.x + dx, c.y - half_h), pos2(c.x + dx, c.y + half_h)],
            stroke,
        );
    }
}

/// Settings icon: 3 horizontal slider tracks with offset small circular knobs.
pub fn paint_nav_settings(painter: &Painter, rect: Rect, color: Color32) {
    let left = rect.center().x - 6.5;
    let right = rect.center().x + 6.5;
    let cy = rect.center().y;
    let rows = [(-4.2_f32, -2.0_f32), (0.0_f32, 2.5_f32), (4.2_f32, -1.0_f32)];
    for (dy, knob_dx) in rows {
        let y = cy + dy;
        painter.line_segment([pos2(left, y), pos2(right, y)], Stroke::new(1.4_f32, color));
        painter.circle_filled(pos2(rect.center().x + knob_dx, y), 2.1, color);
    }
}

/// Schematic icon for Combined (In-App) mode: app shell with embedded phone frame.
pub fn paint_mode_docked_icon(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = Stroke::new(1.4_f32, color);
    let outer = rect.shrink(1.0);
    painter.rect_stroke(outer, Rounding::same(2.0), stroke);
    // Left mini rail divider
    let split_x = outer.left() + outer.width() * 0.30;
    painter.line_segment(
        [pos2(split_x, outer.top()), pos2(split_x, outer.bottom())],
        Stroke::new(1.1_f32, color),
    );
    // Embedded phone frame inside right stage area
    let stage_cx = (split_x + outer.right()) * 0.5;
    let phone = Rect::from_center_size(
        pos2(stage_cx, outer.center().y),
        vec2(outer.width() * 0.34, outer.height() * 0.64),
    );
    painter.rect_filled(phone, Rounding::same(1.5), color.linear_multiply(0.35));
    painter.rect_stroke(phone, Rounding::same(1.5), Stroke::new(1.1_f32, color));
}

/// Schematic icon for Separate Window (OBS) mode: two detached windows.
pub fn paint_mode_separate_icon(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = Stroke::new(1.4_f32, color);
    let left_win = Rect::from_min_max(
        pos2(rect.left() + 1.0, rect.top() + 2.0),
        pos2(rect.center().x + 1.0, rect.bottom() - 2.0),
    );
    let right_win = Rect::from_min_max(
        pos2(rect.center().x + 3.0, rect.top() + 1.0),
        pos2(rect.right() - 1.0, rect.bottom() - 1.0),
    );
    painter.rect_stroke(left_win, Rounding::same(1.5), stroke);
    painter.rect_filled(right_win, Rounding::same(1.5), color.linear_multiply(0.28));
    painter.rect_stroke(right_win, Rounding::same(1.5), stroke);
}

/// Pop Out icon: small box with top-right outward arrow.
pub fn paint_pop_out_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = Stroke::new(1.35_f32, color);
    let b = rect.shrink(2.0);
    // Bottom-left box frame (open at top-right)
    let mid_x = b.center().x;
    let mid_y = b.center().y;
    painter.line_segment([pos2(b.left(), b.top()), pos2(mid_x, b.top())], s);
    painter.line_segment([pos2(b.left(), b.top()), pos2(b.left(), b.bottom())], s);
    painter.line_segment([pos2(b.left(), b.bottom()), pos2(b.right(), b.bottom())], s);
    painter.line_segment([pos2(b.right(), mid_y), pos2(b.right(), b.bottom())], s);
    // Outward diagonal arrow
    painter.line_segment([pos2(mid_x - 1.0, mid_y + 1.0), pos2(b.right(), b.top())], s);
    painter.line_segment([pos2(b.right() - 4.0, b.top()), pos2(b.right(), b.top())], s);
    painter.line_segment([pos2(b.right(), b.top()), pos2(b.right(), b.top() + 4.0)], s);
}

/// Compact geometric Stop square icon.
pub fn paint_stop_square(painter: &Painter, rect: Rect, color: Color32) {
    let sq = Rect::from_center_size(rect.center(), vec2(8.0, 8.0));
    painter.rect_filled(sq, Rounding::same(1.5), color);
}

/// Calm geometric phone outline for empty state.
pub fn paint_phone_empty_icon(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let phone = Rect::from_center_size(c, vec2(22.0, 34.0));
    painter.rect_stroke(phone, Rounding::same(4.0), Stroke::new(1.6_f32, color));
    painter.line_segment(
        [
            pos2(c.x - 4.0, phone.bottom() - 4.5),
            pos2(c.x + 4.0, phone.bottom() - 4.5),
        ],
        Stroke::new(1.5_f32, color),
    );
    painter.circle_filled(pos2(c.x, phone.top() + 4.0), 1.3, color);
}

/// Paints a silky-smooth GPU vertex-interpolated radial Ice Cyan backlight.
#[allow(dead_code)]
pub fn paint_ambient_cyan_glow(painter: &Painter, center: egui::Pos2, radius: f32) {
    let segments: usize = 36;
    let center_col = Color32::from_rgba_unmultiplied(34, 211, 238, 30);
    let edge_col = Color32::TRANSPARENT;

    let mut mesh = egui::Mesh::default();
    mesh.vertices.push(egui::epaint::Vertex {
        pos: center,
        uv: egui::epaint::WHITE_UV,
        color: center_col,
    });
    for i in 0..=segments {
        let angle = (i as f32 / segments as f32) * std::f32::consts::TAU;
        mesh.vertices.push(egui::epaint::Vertex {
            pos: pos2(
                center.x + radius * angle.cos(),
                center.y + radius * angle.sin(),
            ),
            uv: egui::epaint::WHITE_UV,
            color: edge_col,
        });
    }
    for i in 1..=segments as u32 {
        mesh.add_triangle(0, i, i + 1);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Paints a true rounded-rectangle vertical GPU gradient (`top_col` -> `bottom_col`)
/// so gradient corners NEVER poke out past rounded card/pill borders.
pub fn paint_rounded_vertical_gradient(
    painter: &Painter,
    rect: Rect,
    rounding: Rounding,
    top_col: Color32,
    bottom_col: Color32,
) {
    if rect.width() <= 1.0 || rect.height() <= 1.0 {
        return;
    }
    let max_r = (rect.width() * 0.5).min(rect.height() * 0.5);
    let r_nw = rounding.nw.min(max_r);
    let r_ne = rounding.ne.min(max_r);
    let r_se = rounding.se.min(max_r);
    let r_sw = rounding.sw.min(max_r);

    let lerp_color = |y: f32| -> Color32 {
        let t = ((y - rect.top()) / rect.height()).clamp(0.0, 1.0);
        let lerp_u8 = |a: u8, b: u8| -> u8 {
            ((a as f32) + ((b as f32) - (a as f32)) * t).round() as u8
        };
        Color32::from_rgba_premultiplied(
            lerp_u8(top_col.r(), bottom_col.r()),
            lerp_u8(top_col.g(), bottom_col.g()),
            lerp_u8(top_col.b(), bottom_col.b()),
            lerp_u8(top_col.a(), bottom_col.a()),
        )
    };

    let arc_steps: usize = 6;
    let mut ring: Vec<egui::Pos2> = Vec::with_capacity((arc_steps + 1) * 4);
    let corners = [
        (pos2(rect.left() + r_nw, rect.top() + r_nw), r_nw, PI, 1.5 * PI),
        (pos2(rect.right() - r_ne, rect.top() + r_ne), r_ne, 1.5 * PI, 2.0 * PI),
        (pos2(rect.right() - r_se, rect.bottom() - r_se), r_se, 0.0, 0.5 * PI),
        (pos2(rect.left() + r_sw, rect.bottom() - r_sw), r_sw, 0.5 * PI, PI),
    ];
    for (center, r, start_a, end_a) in corners {
        if r <= 0.5 {
            ring.push(center);
        } else {
            for i in 0..=arc_steps {
                let a = start_a + (end_a - start_a) * (i as f32 / arc_steps as f32);
                ring.push(pos2(center.x + r * a.cos(), center.y + r * a.sin()));
            }
        }
    }

    if ring.len() < 3 {
        return;
    }

    let c = rect.center();
    let mut mesh = egui::Mesh::default();
    mesh.vertices.push(egui::epaint::Vertex {
        pos: c,
        uv: egui::epaint::WHITE_UV,
        color: lerp_color(c.y),
    });
    for &p in &ring {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: p,
            uv: egui::epaint::WHITE_UV,
            color: lerp_color(p.y),
        });
    }
    let count = ring.len() as u32;
    for i in 1..=count {
        let next = if i == count { 1 } else { i + 1 };
        mesh.add_triangle(0, i, next);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Paints a subtle soft elevation drop shadow beneath floating glass surfaces (e.g. Floating Dock).
pub fn paint_soft_shadow(painter: &Painter, rect: Rect, rounding: f32) {
    let layers = [
        (vec2(0.0, 6.0), 6.0_f32, Color32::from_rgba_unmultiplied(0, 0, 0, 34)),
        (vec2(0.0, 3.0), 3.0_f32, Color32::from_rgba_unmultiplied(0, 0, 0, 48)),
    ];
    for (offset, expand, col) in layers {
        let r = rect.translate(offset).expand(expand);
        painter.rect_filled(r, Rounding::same(rounding + expand * 0.5), col);
    }
}

/// Paints a frosted Obsidian Glass surface: true rounded-corner vertical sheen gradient +
/// crisp 1px border + subtle 1px top specular highlight rim (zero corner bleed).
pub fn paint_glass_card(
    painter: &Painter,
    rect: Rect,
    rounding: f32,
    base_fill: Color32,
    border: Color32,
    cyan_tint: bool,
) {
    let r = Rounding::same(rounding);
    painter.rect_filled(rect, r, base_fill);

    // True rounded vertical gradient sheen (exact rounded corner fit, zero square poke-out!)
    let top_sheen = if cyan_tint {
        Color32::from_rgba_unmultiplied(103, 232, 249, 18)
    } else {
        Color32::from_rgba_unmultiplied(226, 238, 255, 11)
    };
    paint_rounded_vertical_gradient(
        painter,
        rect.shrink(0.5),
        Rounding::same((rounding - 0.5).max(0.0)),
        top_sheen,
        Color32::TRANSPARENT,
    );

    // 1px outer glass border
    painter.rect_stroke(rect, r, Stroke::new(1.0_f32, border));

    // Crisp 1px top specular highlight edge (strictly inside rounded corners)
    let inset = (rounding + 2.0).max(6.0);
    if rect.width() > inset * 2.0 + 4.0 {
        let spec_col = if cyan_tint {
            Color32::from_rgba_unmultiplied(165, 243, 252, 64)
        } else {
            Color32::from_rgba_unmultiplied(241, 245, 249, 32)
        };
        painter.line_segment(
            [
                pos2(rect.left() + inset, rect.top() + 0.75),
                pos2(rect.right() - inset, rect.top() + 0.75),
            ],
            Stroke::new(1.0_f32, spec_col),
        );
    }
}
