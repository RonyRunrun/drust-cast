use eframe::egui::{self, Color32, Rounding, Stroke, Visuals};

pub struct DrustColors;

#[allow(dead_code)]
impl DrustColors {
    // Obsidian Glass Surfaces (DESIGN.md v3.0)
    pub const BG_CANVAS: Color32 = Color32::from_rgb(9, 11, 16);
    pub const BG_PANEL: Color32 = Color32::from_rgb(16, 22, 32);
    pub const BG_SURFACE: Color32 = Color32::from_rgb(20, 27, 38);
    pub const BG_ELEVATED: Color32 = Color32::from_rgb(27, 36, 51);
    pub const BG_PRESSED: Color32 = Color32::from_rgb(35, 47, 66);
    pub const BG_VIEWPORT: Color32 = Color32::from_rgb(7, 9, 13);
    // Premultiplied equivalent of rgba(12, 17, 25, 228) — const fn safe in egui 0.29
    pub const BG_HUD: Color32 = Color32::from_rgba_premultiplied(11, 15, 22, 228);

    // Navigation Rail & Floating Stage Dock Tokens (DESIGN.md v3.0)
    pub const BG_RAIL: Color32 = Color32::from_rgb(15, 20, 29);
    // rgba(148, 163, 184, 22)
    pub const NAV_HOVER_BG: Color32 = Color32::from_rgba_premultiplied(13, 14, 16, 22);
    // rgba(34, 211, 238, 34)
    pub const NAV_ACTIVE_BG: Color32 = Color32::from_rgba_premultiplied(5, 28, 32, 34);
    // rgba(103, 232, 249, 97) (~0.38 alpha)
    pub const NAV_ACTIVE_BORDER: Color32 = Color32::from_rgba_premultiplied(39, 88, 95, 97);
    // rgba(34, 211, 238, 64) (~0.25 alpha outer glow)
    pub const NAV_ACTIVE_GLOW: Color32 = Color32::from_rgba_premultiplied(9, 53, 60, 64);
    pub const NAV_ACTIVE_BAR: Color32 = Color32::from_rgb(34, 211, 238);
    pub const NAV_ICON_INACTIVE: Color32 = Color32::from_rgb(148, 163, 184);
    pub const NAV_ICON_ACTIVE: Color32 = Color32::from_rgb(103, 232, 249);
    // rgba(15, 21, 31, 232)
    pub const STAGE_CHROME_BG: Color32 = Color32::from_rgba_premultiplied(14, 19, 28, 232);
    // rgba(148, 163, 184, 42)
    pub const STAGE_FRAME_BORDER: Color32 = Color32::from_rgba_premultiplied(24, 27, 30, 42);

    // Delicate Glass Hairlines
    // rgba(148, 163, 184, 34)
    pub const BORDER_SUBTLE: Color32 = Color32::from_rgba_premultiplied(20, 22, 25, 34);
    // rgba(148, 163, 184, 62)
    pub const BORDER_DEFAULT: Color32 = Color32::from_rgba_premultiplied(36, 40, 45, 62);
    // rgba(148, 163, 184, 105)
    pub const BORDER_STRONG: Color32 = Color32::from_rgba_premultiplied(61, 67, 76, 105);
    pub const BORDER_FOCUS: Color32 = Color32::from_rgb(103, 232, 249);

    // Typography
    pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(241, 245, 249);
    pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(148, 163, 184);
    pub const TEXT_MUTED: Color32 = Color32::from_rgb(100, 116, 139);
    pub const TEXT_DISABLED: Color32 = Color32::from_rgb(71, 85, 105);
    /// Deep obsidian ink on Ice Cyan buttons (WCAG AAA contrast on #22D3EE).
    pub const TEXT_ON_ACCENT: Color32 = Color32::from_rgb(6, 19, 26);
    /// Crisp white text on coral-crimson Stop buttons.
    pub const TEXT_ON_DANGER: Color32 = Color32::WHITE;

    // Brand Accent (Ice Cyan Broadcast)
    pub const ACCENT_PRIMARY: Color32 = Color32::from_rgb(34, 211, 238);
    pub const ACCENT_HOVER: Color32 = Color32::from_rgb(56, 189, 248);
    pub const ACCENT_PRESSED: Color32 = Color32::from_rgb(6, 182, 212);
    pub const ACCENT_TEXT: Color32 = Color32::from_rgb(103, 232, 249);
    // rgba(34, 211, 238, 30)
    pub const ACCENT_TINT_BG: Color32 = Color32::from_rgba_premultiplied(4, 25, 28, 30);

    // Semantic Broadcast Status Tokens
    pub const STATUS_GREEN: Color32 = Color32::from_rgb(52, 211, 153);
    pub const STATUS_GREEN_BG: Color32 = Color32::from_rgb(14, 38, 32);
    pub const STATUS_GREEN_BORDER: Color32 = Color32::from_rgb(26, 77, 61);

    pub const STATUS_AMBER: Color32 = Color32::from_rgb(251, 191, 36);
    pub const STATUS_AMBER_BG: Color32 = Color32::from_rgb(40, 31, 14);
    pub const STATUS_AMBER_BORDER: Color32 = Color32::from_rgb(94, 68, 24);

    pub const STATUS_RED: Color32 = Color32::from_rgb(248, 113, 113);
    pub const STATUS_RED_BG: Color32 = Color32::from_rgb(42, 20, 25);
    pub const STATUS_RED_BORDER: Color32 = Color32::from_rgb(100, 38, 46);
    pub const DANGER_BTN: Color32 = Color32::from_rgb(220, 76, 84);
    pub const DANGER_BTN_HOVER: Color32 = Color32::from_rgb(200, 60, 68);

    pub const STATUS_BLUE: Color32 = Color32::from_rgb(56, 189, 248);
    pub const STATUS_BLUE_BG: Color32 = Color32::from_rgb(14, 34, 52);
    pub const STATUS_BLUE_BORDER: Color32 = Color32::from_rgb(28, 69, 106);

    // Stereo Audio VU Meter Unlit LED Slot — rgba(148, 163, 184, 28)
    pub const VU_UNLIT_BG: Color32 = Color32::from_rgba_premultiplied(16, 18, 20, 28);
}

pub fn apply_drust_theme(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    let mut visuals = Visuals::dark();

    visuals.window_fill = DrustColors::BG_CANVAS;
    visuals.panel_fill = DrustColors::BG_PANEL;
    visuals.faint_bg_color = DrustColors::BG_SURFACE;
    visuals.extreme_bg_color = DrustColors::BG_VIEWPORT;
    visuals.window_stroke = Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE);
    visuals.window_rounding = Rounding::same(10.0);

    visuals.widgets.noninteractive.bg_fill = DrustColors::BG_SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, DrustColors::BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, DrustColors::TEXT_SECONDARY);
    visuals.widgets.noninteractive.rounding = Rounding::same(6.0);

    visuals.widgets.inactive.bg_fill = DrustColors::BG_ELEVATED;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, DrustColors::BORDER_DEFAULT);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, DrustColors::TEXT_PRIMARY);
    visuals.widgets.inactive.rounding = Rounding::same(6.0);

    visuals.widgets.hovered.bg_fill = DrustColors::BG_PRESSED;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, DrustColors::BORDER_STRONG);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, DrustColors::TEXT_PRIMARY);
    visuals.widgets.hovered.rounding = Rounding::same(6.0);

    visuals.widgets.active.bg_fill = DrustColors::BG_PRESSED;
    visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, DrustColors::BORDER_FOCUS);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, DrustColors::TEXT_PRIMARY);
    visuals.widgets.active.rounding = Rounding::same(6.0);

    visuals.selection.bg_fill = DrustColors::ACCENT_TINT_BG;
    visuals.selection.stroke = Stroke::new(1.5_f32, DrustColors::BORDER_FOCUS);

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size.y = 28.0;
    ctx.set_style(style);
}
