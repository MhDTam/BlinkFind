use crate::config::AppTheme;
use crate::index::FileKind;
use egui::epaint::{Mesh, Vertex};
use egui::{
    pos2, vec2, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, Visuals,
};
use std::sync::Arc;

// Continuous-curvature squircle corners + generous floating drop shadow margin.
pub const WINDOW_RADIUS: u8 = 24;
pub const SHADOW_MARGIN: f32 = 18.0;

#[inline]
pub fn ease_out_cubic(t: f32) -> f32 {
    let x = 1.0 - t.clamp(0.0, 1.0);
    1.0 - x * x * x
}

/// Critically-damped smooth spring for silky, natural UI & window height motion.
#[derive(Debug, Clone, Copy)]
pub struct SpringState {
    pub pos: f32,
    pub vel: f32,
}

impl SpringState {
    pub fn new(pos: f32) -> Self {
        Self { pos, vel: 0.0 }
    }

    pub fn snap(&mut self, pos: f32) {
        self.pos = pos;
        self.vel = 0.0;
    }

    /// Steps the spring toward `target`. Returns `true` if still animating.
    pub fn step(&mut self, target: f32, stiffness: f32, damping: f32, dt: f32) -> bool {
        let dt = dt.clamp(0.001, 0.033);
        let disp = self.pos - target;
        if disp.abs() < 0.08 && self.vel.abs() < 0.25 {
            self.pos = target;
            self.vel = 0.0;
            return false;
        }
        let accel = -stiffness * disp - damping * self.vel;
        self.vel += accel * dt;
        self.pos += self.vel * dt;
        true
    }
}

#[inline]
pub fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

#[inline]
pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        lerp_f32(a.r() as f32, b.r() as f32, t).round() as u8,
        lerp_f32(a.g() as f32, b.g() as f32, t).round() as u8,
        lerp_f32(a.b() as f32, b.b() as f32, t).round() as u8,
        lerp_f32(a.a() as f32, b.a() as f32, t).round() as u8,
    )
}

#[inline]
pub fn smooth_damp(current: f32, target: f32, speed: f32, dt: f32) -> (f32, bool) {
    let diff = target - current;
    if diff.abs() < 0.002 {
        return (target, false);
    }
    let factor = 1.0 - (-speed * dt.clamp(0.001, 0.05)).exp();
    (current + diff * factor, true)
}

/// Dual-theme palette powering both Porcelain Frost (Light Mica) and Glacial Ice Prism (Dark Mica).
pub struct GlacialPalette {
    pub is_light: bool,
    pub glass_opacity: f32,
    pub glass_panel: Color32,
    pub glass_card: Color32,
    pub glass_search: Color32,
    pub search_border: Color32,
    pub glass_chip: Color32,
    pub glass_row_selected: Color32,
    pub meta_box_bg: Color32,
    pub border_soft: Color32,
    pub border_bright: Color32,
    pub ice_accent: Color32,
    pub ice_pill_bg: Color32,
    pub ice_pill_text: Color32,
    pub latency_pill_bg: Color32,
    pub latency_pill_text: Color32,
    pub text_strong: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub divider: Color32,
}

impl GlacialPalette {
    pub fn for_theme(theme: AppTheme, opacity: f32) -> Self {
        let op = opacity.clamp(0.55, 1.0);
        let panel_a = (op * 255.0).round() as u8;
        match theme {
            AppTheme::PorcelainLight => {
                // Calm cool-pearl neutral ramp (optical drafting glass on porcelain paper).
                Self {
                    is_light: true,
                    glass_opacity: op,
                    glass_panel: Color32::from_rgba_unmultiplied(252, 253, 255, panel_a),
                    glass_card: Color32::from_rgb(255, 255, 255),
                    glass_search: Color32::from_rgb(255, 255, 255),
                    search_border: Color32::from_rgba_unmultiplied(15, 23, 42, 30),
                    glass_chip: Color32::from_rgba_unmultiplied(15, 23, 42, 13),
                    glass_row_selected: Color32::from_rgb(255, 255, 255),
                    meta_box_bg: Color32::from_rgba_unmultiplied(15, 23, 42, 10),
                    border_soft: Color32::from_rgba_unmultiplied(15, 23, 42, 22),
                    border_bright: Color32::from_rgba_unmultiplied(15, 23, 42, 30),
                    ice_accent: Color32::from_rgb(29, 95, 214),
                    ice_pill_bg: Color32::from_rgb(29, 95, 214),
                    ice_pill_text: Color32::WHITE,
                    latency_pill_bg: Color32::from_rgba_unmultiplied(15, 23, 42, 11),
                    latency_pill_text: Color32::from_rgb(71, 85, 105),
                    text_strong: Color32::from_rgb(15, 23, 42),
                    text_primary: Color32::from_rgb(30, 41, 59),
                    text_secondary: Color32::from_rgb(71, 85, 105),
                    text_muted: Color32::from_rgb(100, 116, 139),
                    divider: Color32::from_rgba_unmultiplied(15, 23, 42, 20),
                }
            }
            AppTheme::GlacialDark => {
                // Exact mirror of Porcelain Frost Light — deep neutral graphite-slate surfaces, zero neon wash!
                Self {
                    is_light: false,
                    glass_opacity: op,
                    glass_panel: Color32::from_rgba_unmultiplied(24, 28, 34, panel_a),
                    glass_card: Color32::from_rgb(28, 32, 39),
                    glass_search: Color32::from_rgb(30, 34, 42),
                    search_border: Color32::from_rgba_unmultiplied(241, 245, 249, 28),
                    glass_chip: Color32::from_rgb(32, 37, 45),
                    glass_row_selected: Color32::from_rgb(48, 55, 67),
                    meta_box_bg: Color32::from_rgb(28, 32, 39),
                    border_soft: Color32::from_rgba_unmultiplied(241, 245, 249, 22),
                    border_bright: Color32::from_rgba_unmultiplied(241, 245, 249, 44),
                    ice_accent: Color32::from_rgb(96, 165, 250),
                    ice_pill_bg: Color32::from_rgb(59, 130, 246),
                    ice_pill_text: Color32::WHITE,
                    latency_pill_bg: Color32::from_rgba_unmultiplied(241, 245, 249, 14),
                    latency_pill_text: Color32::from_rgb(176, 188, 204),
                    text_strong: Color32::from_rgb(241, 245, 249),
                    text_primary: Color32::from_rgb(220, 228, 238),
                    text_secondary: Color32::from_rgb(164, 176, 192),
                    text_muted: Color32::from_rgb(122, 136, 154),
                    divider: Color32::from_rgba_unmultiplied(241, 245, 249, 20),
                }
            }
        }
    }
}

pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn medium_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}

/// Calm, muted semantic file-type dot colors (never candy/neon).
pub fn kind_dot_color(kind: FileKind, ext: &str) -> Color32 {
    let el = ext.to_ascii_lowercase();
    match el.as_str() {
        "pdf" | "doc" | "docx" => return Color32::from_rgb(204, 72, 72),
        "md" | "txt" | "rtf" | "log" => return Color32::from_rgb(56, 152, 132),
        "fig" | "psd" | "ai" | "xd" => return Color32::from_rgb(112, 92, 198),
        "svg" | "ico" | "webp" => return Color32::from_rgb(198, 148, 48),
        "png" | "jpg" | "jpeg" | "bmp" => return Color32::from_rgb(56, 118, 206),
        _ => {}
    }
    match kind {
        FileKind::Document => Color32::from_rgb(204, 72, 72),
        FileKind::Image => Color32::from_rgb(56, 118, 206),
        FileKind::Video => Color32::from_rgb(112, 92, 198),
        FileKind::Code => Color32::from_rgb(56, 152, 132),
        FileKind::Audio => Color32::from_rgb(188, 92, 142),
        FileKind::Archive => Color32::from_rgb(198, 148, 48),
        FileKind::Folder => Color32::from_rgb(76, 132, 202),
        FileKind::Executable => Color32::from_rgb(66, 144, 178),
        FileKind::Other => Color32::from_rgb(122, 136, 154),
    }
}

pub fn apply_glacial_style(ctx: &Context, theme: AppTheme, opacity: f32) {
    let pal = GlacialPalette::for_theme(theme, opacity);
    let mut visuals = if pal.is_light {
        Visuals::light()
    } else {
        Visuals::dark()
    };
    // Keep CentralPanel transparent for our custom squircle Mica surface,
    // while making ALL right-click context menus, dropdowns, tooltips & popups 100% OPAQUE!
    visuals.window_fill = if pal.is_light {
        Color32::from_rgb(252, 253, 255)
    } else {
        Color32::from_rgb(24, 35, 45)
    };
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.menu_corner_radius = CornerRadius::same(10);
    visuals.panel_fill = Color32::TRANSPARENT;
    visuals.extreme_bg_color = if pal.is_light {
        Color32::from_rgb(246, 248, 251)
    } else {
        Color32::from_rgb(17, 25, 33)
    };
    visuals.faint_bg_color = if pal.is_light {
        Color32::from_rgb(238, 242, 247)
    } else {
        Color32::from_rgb(31, 45, 57)
    };
    visuals.selection.bg_fill = if pal.is_light {
        Color32::from_rgba_unmultiplied(29, 95, 214, 38)
    } else {
        Color32::from_rgba_unmultiplied(138, 218, 244, 48)
    };
    visuals.selection.stroke = Stroke::new(1.0_f32, pal.ice_accent);

    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, pal.text_primary);
    visuals.widgets.noninteractive.bg_fill = visuals.window_fill;
    visuals.widgets.inactive.bg_fill = if pal.is_light {
        Color32::from_rgb(242, 245, 249)
    } else {
        Color32::from_rgb(32, 46, 58)
    };
    visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, pal.text_secondary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(7);

    visuals.widgets.hovered.bg_fill = if pal.is_light {
        Color32::from_rgb(232, 238, 246)
    } else {
        Color32::from_rgb(42, 60, 75)
    };
    visuals.widgets.hovered.weak_bg_fill = visuals.widgets.hovered.bg_fill;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, pal.text_strong);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(7);

    visuals.widgets.active.bg_fill = if pal.is_light {
        Color32::from_rgb(220, 230, 244)
    } else {
        Color32::from_rgb(52, 74, 92)
    };
    visuals.widgets.active.weak_bg_fill = visuals.widgets.active.bg_fill;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, pal.text_strong);
    visuals.widgets.active.corner_radius = CornerRadius::same(7);

    visuals.popup_shadow = egui::epaint::Shadow {
        offset: [0, 8],
        blur: 22,
        spread: 0,
        color: Color32::from_black_alpha(if pal.is_light { 36 } else { 130 }),
    };
    visuals.window_stroke = Stroke::new(
        1.0_f32,
        if pal.is_light {
            Color32::from_rgb(212, 220, 232)
        } else {
            Color32::from_rgba_unmultiplied(226, 238, 248, 48)
        },
    );
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.scroll.bar_width = 5.0;
    style.animation_time = 0.16;
    ctx.set_style(style);

    ctx.options_mut(|o| {
        o.tessellation_options.round_text_to_pixels = true;
    });
}

pub fn install_system_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();

    // Prefer crisp Inter (Regular / Medium / SemiBold) if installed, falling back smoothly to Segoe UI + Arabic
    // Deduplicate loaded font bytes so Segoe UI / Inter files are never stored twice in RAM!
    let mut loaded_paths: std::collections::HashMap<String, Arc<FontData>> =
        std::collections::HashMap::new();
    let mut load_font = |fonts: &mut FontDefinitions, name: &str, paths: &[&str]| -> bool {
        for path in paths {
            if let Some(arc) = loaded_paths.get(*path) {
                fonts.font_data.insert(name.to_owned(), arc.clone());
                return true;
            }
            if let Ok(bytes) = std::fs::read(path) {
                let arc = Arc::new(FontData::from_owned(bytes));
                loaded_paths.insert((*path).to_string(), arc.clone());
                fonts.font_data.insert(name.to_owned(), arc);
                return true;
            }
        }
        false
    };

    let has_inter_reg = load_font(
        &mut fonts,
        "ui_regular",
        &[
            r"C:\Windows\Fonts\Inter-Regular.ttf",
            r"C:\Windows\Fonts\segoeui.ttf",
        ],
    );
    let has_inter_med = load_font(
        &mut fonts,
        "ui_medium",
        &[
            r"C:\Windows\Fonts\Inter-Medium.ttf",
            r"C:\Windows\Fonts\seguisb.ttf",
            r"C:\Windows\Fonts\segoeui.ttf",
        ],
    );
    let has_inter_semi = load_font(
        &mut fonts,
        "ui_bold",
        &[
            r"C:\Windows\Fonts\Inter-SemiBold.ttf",
            r"C:\Windows\Fonts\segoeuib.ttf",
            r"C:\Windows\Fonts\segoeui.ttf",
        ],
    );
    // Clean Arabic + Unicode symbol fallback:
    // Use Dubai (Regular / Medium / Bold) scaled +1.16x so Arabic glyphs are super crisp, balanced, and ~+1pt larger
    // while Inter keeps rendering all Latin, paths, and numbers cleanly!
    let load_scaled = |fonts: &mut FontDefinitions, name: &str, paths: &[&str], scale: f32, y_off: f32| -> bool {
        for path in paths {
            if let Ok(bytes) = std::fs::read(path) {
                let mut fd = FontData::from_owned(bytes);
                fd.tweak.scale = scale;
                fd.tweak.y_offset_factor = y_off;
                fonts.font_data.insert(name.to_owned(), Arc::new(fd));
                return true;
            }
        }
        false
    };
    let has_ar_reg = load_scaled(
        &mut fonts,
        "ar_regular",
        &[
            r"C:\Windows\Fonts\DUBAI-REGULAR.TTF",
            r"C:\Windows\Fonts\segoeui.ttf",
            r"C:\Windows\Fonts\arial.ttf",
        ],
        1.16,
        -0.02,
    );
    let has_ar_med = load_scaled(
        &mut fonts,
        "ar_medium",
        &[
            r"C:\Windows\Fonts\DUBAI-MEDIUM.TTF",
            r"C:\Windows\Fonts\seguisb.ttf",
            r"C:\Windows\Fonts\segoeui.ttf",
        ],
        1.16,
        -0.02,
    );
    let has_ar_bold = load_scaled(
        &mut fonts,
        "ar_bold",
        &[
            r"C:\Windows\Fonts\DUBAI-BOLD.TTF",
            r"C:\Windows\Fonts\segoeuib.ttf",
            r"C:\Windows\Fonts\segoeui.ttf",
        ],
        1.16,
        -0.02,
    );
    let has_fallback = load_font(
        &mut fonts,
        "ui_fallback",
        &[r"C:\Windows\Fonts\segoeui.ttf", r"C:\Windows\Fonts\arial.ttf"],
    );

    let prop = fonts.families.entry(FontFamily::Proportional).or_default();
    if has_fallback {
        prop.insert(0, "ui_fallback".into());
    }
    if has_ar_reg {
        prop.insert(0, "ar_regular".into());
    }
    if has_inter_reg {
        prop.insert(0, "ui_regular".into());
    }

    let med = fonts
        .families
        .entry(FontFamily::Name("medium".into()))
        .or_default();
    if has_inter_med {
        med.push("ui_medium".into());
    }
    if has_inter_reg {
        med.push("ui_regular".into());
    }
    if has_ar_med {
        med.push("ar_medium".into());
    }
    if has_fallback {
        med.push("ui_fallback".into());
    }

    let bold = fonts
        .families
        .entry(FontFamily::Name("bold".into()))
        .or_default();
    if has_inter_semi {
        bold.push("ui_bold".into());
    }
    if has_inter_med {
        bold.push("ui_medium".into());
    }
    if has_ar_bold {
        bold.push("ar_bold".into());
    }
    if has_fallback {
        bold.push("ui_fallback".into());
    }

    // Ensure monospace labels (e.g. Cleaner stats, duplicate metadata, paths) render crisp Arabic glyphs instead of tofu boxes
    let mono = fonts.families.entry(FontFamily::Monospace).or_default();
    if has_ar_reg && !mono.iter().any(|n| n == "ar_regular") {
        mono.push("ar_regular".into());
    }
    if has_fallback && !mono.iter().any(|n| n == "ui_fallback") {
        mono.push("ui_fallback".into());
    }

    ctx.set_fonts(fonts);
}

/// Smooth animated calm drafting-glass toggle switch (supports true RTL slide direction).
#[allow(dead_code)]
pub fn soft_toggle_switch(ui: &mut Ui, on: &mut bool, pal: &GlacialPalette) -> Response {
    let rtl = ui.layout().main_dir() == egui::Direction::RightToLeft;
    soft_toggle_switch_dir(ui, on, pal, rtl)
}

pub fn soft_toggle_switch_dir(
    ui: &mut Ui,
    on: &mut bool,
    pal: &GlacialPalette,
    rtl: bool,
) -> Response {
    let desired_size = vec2(36.0, 20.0);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }

    let how_on = ui.ctx().animate_bool_with_time(response.id, *on, 0.16);
    let track_off = if pal.is_light {
        Color32::from_rgba_unmultiplied(15, 23, 42, 32)
    } else {
        Color32::from_rgba_unmultiplied(241, 245, 249, 26)
    };
    let track_on = pal.ice_pill_bg;
    let track_fill = lerp_color(track_off, track_on, how_on);

    let border_col = if response.hovered() {
        lerp_color(pal.border_bright, pal.ice_pill_bg, how_on)
    } else {
        lerp_color(pal.border_soft, pal.ice_pill_bg, how_on)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(10),
        track_fill,
        Stroke::new(0.9_f32, border_col),
        StrokeKind::Inside,
    );

    let r = 7.0_f32;
    let x_left = rect.min.x + r + 3.0;
    let x_right = rect.max.x - r - 3.0;
    let thumb_x = if rtl {
        lerp_f32(x_right, x_left, how_on)
    } else {
        lerp_f32(x_left, x_right, how_on)
    };
    let center = pos2(thumb_x, rect.center().y);
    if pal.is_light {
        ui.painter().circle_filled(
            pos2(center.x, center.y + 0.8),
            r + 0.4,
            Color32::from_rgba_unmultiplied(15, 23, 42, 24),
        );
    }
    let thumb_col = if pal.is_light {
        Color32::WHITE
    } else {
        lerp_color(Color32::from_rgb(203, 213, 225), Color32::WHITE, how_on)
    };
    ui.painter().circle_filled(center, r, thumb_col);

    response
}

/// Clean hairline horizontal slider supporting true RTL fill direction (right -> left).
pub fn glass_slider_dir(
    ui: &mut Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    width: f32,
    rtl: bool,
    pal: &GlacialPalette,
) -> Response {
    let desired = vec2(width, 20.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click_and_drag());
    let lo = *range.start();
    let hi = *range.end();
    let span = (hi - lo).max(1e-6);

    let pad_x = 8.0_f32;
    let rail_left = rect.min.x + pad_x;
    let rail_right = rect.max.x - pad_x;
    let rail_w = (rail_right - rail_left).max(1.0);

    if resp.clicked() || resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let mut t = ((pos.x - rail_left) / rail_w).clamp(0.0, 1.0);
            if rtl {
                t = 1.0 - t;
            }
            let new_val = lo + t * span;
            if (new_val - *value).abs() > 1e-5 {
                *value = new_val;
                resp.mark_changed();
            }
        }
    }

    let t = ((*value - lo) / span).clamp(0.0, 1.0);
    let cy = rect.center().y;
    let rail_h = 4.0_f32;
    let rail_rect = Rect::from_min_max(pos2(rail_left, cy - rail_h * 0.5), pos2(rail_right, cy + rail_h * 0.5));
    let track_bg = if pal.is_light {
        Color32::from_rgba_unmultiplied(15, 23, 42, 24)
    } else {
        Color32::from_rgba_unmultiplied(241, 245, 249, 28)
    };
    ui.painter().rect_filled(rail_rect, CornerRadius::same(2), track_bg);

    let knob_x = if rtl {
        rail_right - t * rail_w
    } else {
        rail_left + t * rail_w
    };
    let fill_rect = if rtl {
        Rect::from_min_max(pos2(knob_x, rail_rect.min.y), pos2(rail_right, rail_rect.max.y))
    } else {
        Rect::from_min_max(pos2(rail_left, rail_rect.min.y), pos2(knob_x, rail_rect.max.y))
    };
    if fill_rect.width() > 1.0 {
        ui.painter().rect_filled(fill_rect, CornerRadius::same(2), pal.ice_accent);
    }

    let knob_r = if resp.hovered() || resp.dragged() { 7.5 } else { 6.5 };
    if pal.is_light {
        ui.painter().circle_filled(
            pos2(knob_x, cy + 1.0),
            knob_r + 0.8,
            Color32::from_rgba_unmultiplied(15, 23, 42, 28),
        );
    }
    ui.painter().circle_filled(pos2(knob_x, cy), knob_r, Color32::WHITE);
    ui.painter().circle_stroke(
        pos2(knob_x, cy),
        knob_r,
        Stroke::new(1.0_f32, if resp.hovered() || resp.dragged() { pal.ice_accent } else { pal.border_bright }),
    );
    resp
}

/// Computes ultra-smooth continuous-curvature squircle (superellipse) perimeter points
/// and outward unit normals for hardware sub-pixel anti-aliasing.
/// Unlike circular arcs, superellipse corners eliminate the abrupt curvature jump
/// where straight edges meet the corner.
fn squircle_ring_with_normals(rect: Rect, radius: f32) -> (Vec<Pos2>, Vec<Vec2>) {
    let r = radius.min(rect.width() * 0.48).min(rect.height() * 0.48);
    let mut pts: Vec<Pos2> = Vec::with_capacity(172);
    if r <= 0.5 {
        pts.push(rect.left_top());
        pts.push(rect.right_top());
        pts.push(rect.right_bottom());
        pts.push(rect.left_bottom());
    } else {
        // Superellipse exponent ~3.4 gives silky iOS/Fluent-style continuous corners.
        // Extend the corner reach slightly (1.18 * r) so curvature transitions seamlessly into the straight edges.
        let reach = (r * 1.18).min(rect.width() * 0.49).min(rect.height() * 0.49);
        const EXP: f32 = 2.0 / 3.4;
        const SEGS: usize = 36;
        let corners = [
            // Top-right: angle -PI/2 -> 0
            (pos2(rect.max.x - reach, rect.min.y + reach), 1.0_f32, -1.0_f32, true),
            // Bottom-right: angle 0 -> PI/2
            (pos2(rect.max.x - reach, rect.max.y - reach), 1.0_f32, 1.0_f32, false),
            // Bottom-left: angle PI/2 -> PI
            (pos2(rect.min.x + reach, rect.max.y - reach), -1.0_f32, 1.0_f32, true),
            // Top-left: angle PI -> 3*PI/2
            (pos2(rect.min.x + reach, rect.min.y + reach), -1.0_f32, -1.0_f32, false),
        ];
        for (c, sx, sy, sweep_x_first) in corners {
            for i in 0..=SEGS {
                let u = i as f32 / SEGS as f32;
                let ang = if sweep_x_first {
                    u * std::f32::consts::FRAC_PI_2
                } else {
                    (1.0 - u) * std::f32::consts::FRAC_PI_2
                };
                let cx = ang.sin().max(0.0).powf(EXP) * reach * sx;
                let cy = ang.cos().max(0.0).powf(EXP) * reach * sy;
                pts.push(pos2(c.x + cx, c.y + cy));
            }
        }
    }

    let n = pts.len();
    let mut normals = Vec::with_capacity(n);
    for i in 0..n {
        let prev = pts[(i + n - 1) % n];
        let next = pts[(i + 1) % n];
        let tx = next.x - prev.x;
        let ty = next.y - prev.y;
        // Outward normal for clockwise screen-space winding (y down): (ty, -tx)
        let len = (tx * tx + ty * ty).sqrt().max(1e-5);
        normals.push(vec2(ty / len, -tx / len));
    }
    (pts, normals)
}

/// Paints a sub-pixel alpha-feathered vertical gradient strictly inside a continuous squircle.
/// An outer 1.05px feather strip fades alpha cleanly to 0 for silky anti-aliased curves on any DPI.
fn paint_aa_squircle_gradient(
    painter: &Painter,
    ring: &[Pos2],
    normals: &[Vec2],
    rect: Rect,
    top_col: Color32,
    bot_col: Color32,
    feather_px: f32,
) {
    let h = rect.height().max(1.0);
    let n = ring.len();
    let mut mesh = Mesh::default();
    mesh.vertices.reserve(1 + n * 2);
    mesh.indices.reserve(n * 9);

    let center = rect.center();
    let mid_col = lerp_color(top_col, bot_col, 0.50);
    mesh.vertices.push(Vertex {
        pos: center,
        uv: egui::epaint::WHITE_UV,
        color: mid_col,
    });

    let base_idx = 1u32;
    for i in 0..n {
        let pt = ring[i];
        let nrm = normals[i];
        let t = ((pt.y - rect.min.y) / h).clamp(0.0, 1.0);
        let t_curved = t * t * (3.0 - 2.0 * t);
        let col = lerp_color(top_col, bot_col, t_curved);
        let zero_col = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 0);
        mesh.vertices.push(Vertex {
            pos: pos2(pt.x - nrm.x * 0.25, pt.y - nrm.y * 0.25),
            uv: egui::epaint::WHITE_UV,
            color: col,
        });
        mesh.vertices.push(Vertex {
            pos: pos2(pt.x + nrm.x * feather_px, pt.y + nrm.y * feather_px),
            uv: egui::epaint::WHITE_UV,
            color: zero_col,
        });
    }

    for i in 0..n {
        let j = (i + 1) % n;
        let i0 = base_idx + (i * 2) as u32;
        let o0 = i0 + 1;
        let i1 = base_idx + (j * 2) as u32;
        let o1 = i1 + 1;
        mesh.indices.extend_from_slice(&[0, i0, i1]);
        mesh.indices.extend_from_slice(&[i0, o0, i1]);
        mesh.indices.extend_from_slice(&[o0, o1, i1]);
    }

    painter.add(Shape::mesh(mesh));
}

/// Paints a blurred desktop wallpaper texture inside a continuous squircle with AA feathering.
fn paint_aa_squircle_wallpaper(
    painter: &Painter,
    ring: &[Pos2],
    normals: &[Vec2],
    rect: Rect,
    tex_id: egui::TextureId,
    uv_rect: Rect,
    alpha: u8,
) {
    let w = rect.width().max(1.0);
    let h = rect.height().max(1.0);
    let n = ring.len();
    let tint = Color32::from_rgba_unmultiplied(255, 255, 255, alpha);
    let tint_zero = Color32::from_rgba_unmultiplied(255, 255, 255, 0);

    let map_uv = |pt: Pos2| -> Pos2 {
        let fx = ((pt.x - rect.min.x) / w).clamp(0.0, 1.0);
        let fy = ((pt.y - rect.min.y) / h).clamp(0.0, 1.0);
        pos2(
            lerp_f32(uv_rect.min.x, uv_rect.max.x, fx),
            lerp_f32(uv_rect.min.y, uv_rect.max.y, fy),
        )
    };

    let mut mesh = Mesh::with_texture(tex_id);
    mesh.vertices.reserve(1 + n * 2);
    mesh.indices.reserve(n * 9);

    let center = rect.center();
    mesh.vertices.push(Vertex {
        pos: center,
        uv: map_uv(center),
        color: tint,
    });

    let base_idx = 1u32;
    for i in 0..n {
        let pt = ring[i];
        let nrm = normals[i];
        let inner = pos2(pt.x - nrm.x * 0.25, pt.y - nrm.y * 0.25);
        let outer = pos2(pt.x + nrm.x * 1.15, pt.y + nrm.y * 1.15);
        mesh.vertices.push(Vertex {
            pos: inner,
            uv: map_uv(inner),
            color: tint,
        });
        mesh.vertices.push(Vertex {
            pos: outer,
            uv: map_uv(outer),
            color: tint_zero,
        });
    }

    for i in 0..n {
        let j = (i + 1) % n;
        let i0 = base_idx + (i * 2) as u32;
        let o0 = i0 + 1;
        let i1 = base_idx + (j * 2) as u32;
        let o1 = i1 + 1;
        mesh.indices.extend_from_slice(&[0, i0, i1]);
        mesh.indices.extend_from_slice(&[i0, o0, i1]);
        mesh.indices.extend_from_slice(&[o0, o1, i1]);
    }
    painter.add(Shape::mesh(mesh));
}

/// Paints a soft, multi-layer squircle-matched elevation shadow (never clips at corners).
fn paint_squircle_shadow(painter: &Painter, card_rect: Rect, rad: f32, is_light: bool) {
    let layers: &[(f32, f32, u8)] = if is_light {
        &[(0.0, 2.0, 12), (2.5, 5.0, 9), (6.0, 8.5, 6), (10.0, 11.5, 3)]
    } else {
        &[(0.0, 2.0, 32), (2.5, 5.0, 24), (6.0, 8.0, 16), (10.0, 10.5, 8)]
    };
    for &(expand, y_off, alpha) in layers {
        let r = card_rect.expand(expand).translate(vec2(0.0, y_off));
        let (sring, snorm) = squircle_ring_with_normals(r, rad + expand * 0.6);
        let c = Color32::from_black_alpha(alpha);
        paint_aa_squircle_gradient(painter, &sring, &snorm, r, c, c, 4.5);
    }
}

/// Paints the smooth continuous-curvature squircle Mica window (both Porcelain Light and Glacial Dark).
pub fn paint_glacial_prism_frame(
    painter: &Painter,
    card_rect: Rect,
    pal: &GlacialPalette,
    maximized: bool,
    wallpaper: Option<(egui::TextureId, Rect)>,
) {
    let rad = if maximized { 0.0 } else { WINDOW_RADIUS as f32 };

    // 1. Soft multi-layer squircle drop shadow
    if !maximized {
        paint_squircle_shadow(painter, card_rect, rad, pal.is_light);
    }

    let (ring, normals) = squircle_ring_with_normals(card_rect, rad);

    let frame_a = (pal.glass_opacity.clamp(0.55, 1.0) * 255.0).round() as u8;
    let sheen_scale = pal.glass_opacity.clamp(0.55, 1.0);

    if pal.is_light {
        // Cool-pearl ceramic surface honoring live Glass Opacity setting
        paint_aa_squircle_gradient(
            painter,
            &ring,
            &normals,
            card_rect,
            Color32::from_rgba_unmultiplied(249, 250, 252, frame_a),
            Color32::from_rgba_unmultiplied(240, 243, 247, frame_a),
            1.15,
        );
        if let Some((tex_id, uv_rect)) = wallpaper {
            let wp_a = (18.0 + (1.0 - sheen_scale) * 90.0).round().clamp(14.0, 96.0) as u8;
            paint_aa_squircle_wallpaper(painter, &ring, &normals, card_rect, tex_id, uv_rect, wp_a);
        }
        paint_aa_squircle_gradient(
            painter,
            &ring,
            &normals,
            card_rect,
            Color32::from_rgba_unmultiplied(255, 255, 255, (96.0 * sheen_scale) as u8),
            Color32::from_rgba_unmultiplied(236, 240, 245, (20.0 * sheen_scale) as u8),
            1.1,
        );
    } else {
        // Dark Porcelain Frost honoring live Glass Opacity setting
        paint_aa_squircle_gradient(
            painter,
            &ring,
            &normals,
            card_rect,
            Color32::from_rgba_unmultiplied(25, 28, 34, frame_a),
            Color32::from_rgba_unmultiplied(17, 20, 25, frame_a),
            1.15,
        );
        if let Some((tex_id, uv_rect)) = wallpaper {
            let wp_a = (18.0 + (1.0 - sheen_scale) * 90.0).round().clamp(14.0, 96.0) as u8;
            paint_aa_squircle_wallpaper(painter, &ring, &normals, card_rect, tex_id, uv_rect, wp_a);
        }
        paint_aa_squircle_gradient(
            painter,
            &ring,
            &normals,
            card_rect,
            Color32::from_rgba_unmultiplied(255, 255, 255, (10.0 * sheen_scale) as u8),
            Color32::from_rgba_unmultiplied(0, 0, 0, (24.0 * sheen_scale) as u8),
            1.1,
        );
    }

    // 2. Subtle footer hairline (inset cleanly away from the squircle corners)
    let footer_y = card_rect.max.y - 34.0;
    let sep_inset = if maximized { 16.0 } else { 22.0 };
    painter.line_segment(
        [
            pos2(card_rect.min.x + sep_inset, footer_y),
            pos2(card_rect.max.x - sep_inset, footer_y),
        ],
        Stroke::new(0.8_f32, pal.divider),
    );

    // 3. Silky anti-aliased perimeter border + delicate inner optical catchlight
    if !maximized {
        let inner_ring: Vec<Pos2> = ring
            .iter()
            .zip(normals.iter())
            .map(|(p, n)| pos2(p.x - n.x * 1.1, p.y - n.y * 1.1))
            .collect();
        let sheen_col = if pal.is_light {
            Color32::from_rgba_unmultiplied(255, 255, 255, 165)
        } else {
            Color32::from_rgba_unmultiplied(226, 240, 252, 24)
        };
        painter.add(Shape::closed_line(inner_ring, Stroke::new(0.85_f32, sheen_col)));
        painter.add(Shape::closed_line(ring, Stroke::new(1.0_f32, pal.border_bright)));
    }
}

/// Unified 1.5px stroke vector window control icons (`—`, `□`, `❐`, `×`).
pub fn paint_win_control(painter: &Painter, center: Pos2, kind: u8, color: Color32) {
    let s = Stroke::new(1.4_f32, color);
    let r = 4.5;
    match kind {
        0 => {
            painter.line_segment(
                [pos2(center.x - r, center.y), pos2(center.x + r, center.y)],
                s,
            );
        }
        1 => {
            let bx = Rect::from_center_size(center, vec2(r * 2.0, r * 2.0));
            painter.rect_stroke(bx, CornerRadius::same(1), s, StrokeKind::Inside);
        }
        2 => {
            let front =
                Rect::from_center_size(pos2(center.x - 1.2, center.y + 1.2), vec2(8.0, 8.0));
            let back =
                Rect::from_center_size(pos2(center.x + 1.4, center.y - 1.4), vec2(8.0, 8.0));
            painter.rect_stroke(back, CornerRadius::same(1), s, StrokeKind::Inside);
            painter.rect_stroke(front, CornerRadius::same(1), s, StrokeKind::Inside);
        }
        _ => {
            painter.line_segment(
                [
                    pos2(center.x - r, center.y - r),
                    pos2(center.x + r, center.y + r),
                ],
                s,
            );
            painter.line_segment(
                [
                    pos2(center.x + r, center.y - r),
                    pos2(center.x - r, center.y + r),
                ],
                s,
            );
        }
    }
}

// Glow removed (unslop): depth comes strictly from surface steps and quiet hairlines.
pub fn paint_cyan_pill_glow(_painter: &Painter, _pill_rect: Rect, _is_light: bool) {}

pub fn paint_lightning_bolt(painter: &Painter, center: Pos2, color: Color32) {
    let x = center.x;
    let y = center.y;
    let top_tri = vec![
        pos2(x + 1.2, y - 5.0),
        pos2(x - 2.8, y + 0.5),
        pos2(x + 0.4, y + 0.5),
    ];
    let bot_tri = vec![
        pos2(x - 0.4, y - 0.5),
        pos2(x + 2.8, y - 0.5),
        pos2(x - 1.2, y + 5.0),
    ];
    painter.add(Shape::convex_polygon(top_tri, color, Stroke::NONE));
    painter.add(Shape::convex_polygon(bot_tri, color, Stroke::NONE));
}

/// Resolution-independent vector Radar Pupil logo (#09), optically tuned for crisp
/// sub-pixel anti-aliasing inside the header bar at any DPI (zero bitmap downsampling blur/jaggies).
pub fn paint_radar_pupil_logo(painter: &Painter, center: Pos2, width: f32, is_light: bool) {
    let hw = width * 0.5;
    let ctrl_h = hw * 0.90;
    let st = (width * 0.058).clamp(1.55, 2.05);

    let eye_col = if is_light {
        Color32::from_rgb(20, 28, 42)
    } else {
        Color32::from_rgb(239, 244, 250)
    };
    let lens_bg = Color32::from_rgb(19, 33, 54);
    let lens_rim = Color32::from_rgb(10, 18, 32);
    let ring1 = if is_light {
        Color32::from_rgba_unmultiplied(72, 148, 255, 165)
    } else {
        Color32::from_rgba_unmultiplied(96, 172, 255, 175)
    };
    let ring2 = if is_light {
        Color32::from_rgba_unmultiplied(68, 192, 255, 225)
    } else {
        Color32::from_rgba_unmultiplied(108, 212, 255, 235)
    };
    let pupil_halo = Color32::from_rgba_unmultiplied(56, 168, 255, 90);
    let pupil_outer = Color32::from_rgb(48, 128, 255);
    let pupil_core = Color32::from_rgb(148, 232, 255);
    let gloss = Color32::from_rgba_unmultiplied(255, 255, 255, 42);

    let left = pos2(center.x - hw, center.y);
    let right = pos2(center.x + hw, center.y);

    let cubic = |p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, t: f32| -> Pos2 {
        let mt = 1.0 - t;
        let mt2 = mt * mt;
        let t2 = t * t;
        pos2(
            mt2 * mt * p0.x + 3.0 * mt2 * t * p1.x + 3.0 * mt * t2 * p2.x + t2 * t * p3.x,
            mt2 * mt * p0.y + 3.0 * mt2 * t * p1.y + 3.0 * mt * t2 * p2.y + t2 * t * p3.y,
        )
    };

    // Sleek magnifying glass nestled gracefully INSIDE the eye almond with generous breathing room.
    let lens_r = hw * 0.305;
    let bezel_r = lens_r + st * 0.36;
    let ang = std::f32::consts::FRAC_PI_4;
    let dx_dir = ang.cos();
    let dy_dir = ang.sin();
    let hx0 = center.x + dx_dir * (bezel_r + st * 0.30);
    let hy0 = center.y + dy_dir * (bezel_r + st * 0.30);
    let hx1 = center.x + dx_dir * (bezel_r + hw * 0.42);
    let hy1 = center.y + dy_dir * (bezel_r + hw * 0.42);

    // Distance helper from point to handle segment for a clean symmetric eyelid gap
    let seg_dx = hx1 - hx0;
    let seg_dy = hy1 - hy0;
    let seg_len_sq = (seg_dx * seg_dx + seg_dy * seg_dy).max(0.001);
    let gap_r = st * 1.45;
    let near_handle = |p: Pos2| -> bool {
        let t = (((p.x - hx0) * seg_dx + (p.y - hy0) * seg_dy) / seg_len_sq).clamp(0.0, 1.0);
        let qx = hx0 + t * seg_dx;
        let qy = hy0 + t * seg_dy;
        (p.x - qx).hypot(p.y - qy) < gap_r
    };

    // Smooth upper eye arc (48 segments)
    let steps = 48;
    let mut top_pts = Vec::with_capacity(steps + 1);
    let c1_top = pos2(center.x - hw * 0.47, center.y - ctrl_h);
    let c2_top = pos2(center.x + hw * 0.47, center.y - ctrl_h);
    for i in 0..=steps {
        top_pts.push(cubic(left, c1_top, c2_top, right, i as f32 / steps as f32));
    }
    painter.add(egui::epaint::PathShape::line(top_pts, Stroke::new(st, eye_col)));

    // Smooth lower eye arc split cleanly around the diagonal handle
    let c1_bot = pos2(center.x + hw * 0.47, center.y + ctrl_h);
    let c2_bot = pos2(center.x - hw * 0.47, center.y + ctrl_h);
    let mut cur_run: Vec<Pos2> = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let p = cubic(right, c1_bot, c2_bot, left, i as f32 / steps as f32);
        if near_handle(p) {
            if cur_run.len() >= 2 {
                painter.add(egui::epaint::PathShape::line(
                    std::mem::take(&mut cur_run),
                    Stroke::new(st, eye_col),
                ));
            } else {
                cur_run.clear();
            }
        } else {
            cur_run.push(p);
        }
    }
    if cur_run.len() >= 2 {
        painter.add(egui::epaint::PathShape::line(cur_run, Stroke::new(st, eye_col)));
    }
    // Crisp rounded eye corners
    painter.circle_filled(left, st * 0.48, eye_col);
    painter.circle_filled(right, st * 0.48, eye_col);

    // Optical dark navy lens interior
    painter.circle_filled(center, lens_r, lens_bg);
    painter.circle_stroke(center, lens_r - 0.25, Stroke::new(0.7_f32, lens_rim));

    // Subtle upper-left specular glass sheen inside lens
    painter.circle_filled(
        pos2(center.x - lens_r * 0.30, center.y - lens_r * 0.30),
        lens_r * 0.44,
        gloss,
    );

    // Delicate concentric sonar/radar rings
    painter.circle_stroke(center, lens_r * 0.72, Stroke::new(0.75_f32, ring1));
    painter.circle_stroke(center, lens_r * 0.45, Stroke::new(0.8_f32, ring2));

    // Glowing radar pupil core
    painter.circle_filled(center, lens_r * 0.32, pupil_halo);
    painter.circle_filled(center, lens_r * 0.22, pupil_outer);
    painter.circle_filled(center, lens_r * 0.13, pupil_core);

    // Outer magnifying glass bezel ring (slender, elegant)
    painter.circle_stroke(center, bezel_r, Stroke::new(st * 0.92, eye_col));

    // Refined rounded handle with clean collar neck
    let neck_p0 = pos2(center.x + dx_dir * bezel_r, center.y + dy_dir * bezel_r);
    let h_start = pos2(hx0, hy0);
    let h_end = pos2(hx1, hy1);
    painter.line_segment([neck_p0, h_start], Stroke::new(st * 0.58, eye_col));
    painter.line_segment([h_start, h_end], Stroke::new(st * 0.98, eye_col));
    painter.circle_filled(h_start, st * 0.46, eye_col);
    painter.circle_filled(h_end, st * 0.49, eye_col);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_glass_opacity_actually_drives_palette_alpha() {
        let light_lo = GlacialPalette::for_theme(AppTheme::PorcelainLight, 0.55);
        let light_hi = GlacialPalette::for_theme(AppTheme::PorcelainLight, 1.00);
        assert!(light_lo.glass_opacity < light_hi.glass_opacity);
        assert!(light_lo.glass_panel.a() < light_hi.glass_panel.a());

        let dark_lo = GlacialPalette::for_theme(AppTheme::GlacialDark, 0.55);
        let dark_hi = GlacialPalette::for_theme(AppTheme::GlacialDark, 1.00);
        assert!(dark_lo.glass_opacity < dark_hi.glass_opacity);
        assert!(dark_lo.glass_panel.a() < dark_hi.glass_panel.a());
    }
}

pub fn paint_search_magnifier(painter: &Painter, center: Pos2, color: Color32) {
    let r = 5.8;
    let c = pos2(center.x - 1.4, center.y - 1.4);
    painter.circle_stroke(c, r, Stroke::new(1.5_f32, color));
    let h1 = pos2(c.x + r * 0.72, c.y + r * 0.72);
    let h2 = pos2(c.x + r * 1.45, c.y + r * 1.45);
    painter.line_segment([h1, h2], Stroke::new(1.5_f32, color));
}

/// Clean 1.5px stroke settings gear icon (replaces Unicode `⚙`).
pub fn paint_icon_gear(painter: &Painter, center: Pos2, r: f32, color: Color32) {
    let s = Stroke::new(1.35_f32, color);
    painter.circle_stroke(center, r * 0.58, s);
    painter.circle_stroke(center, r * 0.24, Stroke::new(1.15_f32, color));
    for i in 0..8 {
        let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
        let p0 = pos2(center.x + ang.cos() * r * 0.62, center.y + ang.sin() * r * 0.62);
        let p1 = pos2(center.x + ang.cos() * r * 0.96, center.y + ang.sin() * r * 0.96);
        painter.line_segment([p0, p1], s);
    }
}

/// Clean 1.4px stroke star outline icon (replaces Unicode `★`).
pub fn paint_icon_star(painter: &Painter, center: Pos2, r: f32, color: Color32) {
    let mut pts = Vec::with_capacity(10);
    for i in 0..10 {
        let ang = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::PI / 5.0;
        let rad = if i % 2 == 0 { r } else { r * 0.44 };
        pts.push(pos2(center.x + ang.cos() * rad, center.y + ang.sin() * rad));
    }
    painter.add(Shape::closed_line(pts, Stroke::new(1.35_f32, color)));
}

/// Clean diagonal expand arrow icon (replaces `↗`).
pub fn paint_icon_expand(painter: &Painter, center: Pos2, r: f32, color: Color32) {
    let s = Stroke::new(1.35_f32, color);
    let bl = pos2(center.x - r * 0.72, center.y + r * 0.72);
    let tr = pos2(center.x + r * 0.72, center.y - r * 0.72);
    painter.line_segment([bl, tr], s);
    painter.line_segment([tr, pos2(tr.x - r * 0.65, tr.y)], s);
    painter.line_segment([tr, pos2(tr.x, tr.y + r * 0.65)], s);
}

/// Clean close/clear X icon (replaces stray `×` text buttons).
pub fn paint_icon_close(painter: &Painter, center: Pos2, r: f32, color: Color32) {
    let s = Stroke::new(1.35_f32, color);
    painter.line_segment(
        [pos2(center.x - r, center.y - r), pos2(center.x + r, center.y + r)],
        s,
    );
    painter.line_segment(
        [pos2(center.x + r, center.y - r), pos2(center.x - r, center.y + r)],
        s,
    );
}

/// Clean 3-line list icon.
pub fn paint_icon_list(painter: &Painter, center: Pos2, r: f32, color: Color32) {
    let s = Stroke::new(1.4_f32, color);
    for dy in [-r * 0.6, 0.0, r * 0.6] {
        painter.line_segment(
            [pos2(center.x - r, center.y + dy), pos2(center.x + r, center.y + dy)],
            s,
        );
    }
}

/// Clean 2x2 grid icon.
pub fn paint_icon_grid(painter: &Painter, center: Pos2, r: f32, color: Color32) {
    let s = Stroke::new(1.25_f32, color);
    let sz = r * 0.78;
    for dx in [-r * 0.52, r * 0.52] {
        for dy in [-r * 0.52, r * 0.52] {
            let b = Rect::from_center_size(pos2(center.x + dx, center.y + dy), vec2(sz, sz));
            painter.rect_stroke(b, CornerRadius::same(1), s, StrokeKind::Inside);
        }
    }
}

/// Clean 1.4px stroke monochrome Settings navigation icons (zero emojis).
pub fn paint_icon_sliders(painter: &Painter, center: Pos2, r: f32, color: Color32) {
    let s = Stroke::new(1.35_f32, color);
    let ys = [center.y - r * 0.56, center.y, center.y + r * 0.56];
    let knobs = [-r * 0.32, r * 0.36, -r * 0.10];
    for (y, kx) in ys.iter().zip(knobs.iter()) {
        painter.line_segment([pos2(center.x - r, *y), pos2(center.x + r, *y)], s);
        painter.circle_filled(pos2(center.x + *kx, *y), 2.1, color);
    }
}

pub fn paint_icon_appearance(painter: &Painter, center: Pos2, r: f32, color: Color32) {
    let s = Stroke::new(1.35_f32, color);
    painter.circle_stroke(center, r * 0.52, s);
    for i in 0..8 {
        let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
        painter.line_segment(
            [
                pos2(center.x + ang.cos() * r * 0.76, center.y + ang.sin() * r * 0.76),
                pos2(center.x + ang.cos() * r * 1.0, center.y + ang.sin() * r * 1.0),
            ],
            s,
        );
    }
}

pub fn paint_icon_search_nav(painter: &Painter, center: Pos2, r: f32, color: Color32) {
    let s = Stroke::new(1.4_f32, color);
    let c = pos2(center.x - r * 0.18, center.y - r * 0.18);
    let cr = r * 0.62;
    painter.circle_stroke(c, cr, s);
    painter.line_segment(
        [pos2(c.x + cr * 0.72, c.y + cr * 0.72), pos2(center.x + r * 0.92, center.y + r * 0.92)],
        s,
    );
}

pub fn paint_icon_system(painter: &Painter, center: Pos2, r: f32, color: Color32) {
    let s = Stroke::new(1.35_f32, color);
    let b = Rect::from_center_size(pos2(center.x, center.y - r * 0.12), vec2(r * 1.75, r * 1.25));
    painter.rect_stroke(b, CornerRadius::same(2), s, StrokeKind::Inside);
    painter.line_segment([pos2(center.x - r * 0.45, center.y + r * 0.78), pos2(center.x + r * 0.45, center.y + r * 0.78)], s);
    painter.line_segment([pos2(center.x, center.y + r * 0.50), pos2(center.x, center.y + r * 0.78)], s);
}

pub fn paint_icon_database(painter: &Painter, center: Pos2, r: f32, color: Color32) {
    let s = Stroke::new(1.35_f32, color);
    let w = r * 1.5;
    let x0 = center.x - w * 0.5;
    let x1 = center.x + w * 0.5;
    let top_y = center.y - r * 0.58;
    let bot_y = center.y + r * 0.58;
    let top_box = Rect::from_center_size(pos2(center.x, top_y), vec2(w, r * 0.46));
    painter.rect_stroke(top_box, CornerRadius::same(3), s, StrokeKind::Inside);
    painter.line_segment([pos2(x0, top_y + r * 0.1), pos2(x0, bot_y)], s);
    painter.line_segment([pos2(x1, top_y + r * 0.1), pos2(x1, bot_y)], s);
    painter.line_segment([pos2(x0, center.y + r * 0.08), pos2(x1, center.y + r * 0.08)], s);
    painter.line_segment([pos2(x0, bot_y), pos2(x1, bot_y)], s);
}

/// Clean vector icon for catalog item kinds (0=Setting, 1=Tool, 2=App, 3=Command).
pub fn paint_icon_catalog(painter: &Painter, center: Pos2, r: f32, kind_idx: u8, color: Color32) {
    match kind_idx {
        0 => paint_icon_gear(painter, center, r, color),
        1 => {
            // Terminal prompt `>_`
            let s = Stroke::new(1.4_f32, color);
            painter.line_segment(
                [pos2(center.x - r * 0.7, center.y - r * 0.48), pos2(center.x - r * 0.05, center.y)],
                s,
            );
            painter.line_segment(
                [pos2(center.x - r * 0.05, center.y), pos2(center.x - r * 0.7, center.y + r * 0.48)],
                s,
            );
            painter.line_segment(
                [pos2(center.x + r * 0.12, center.y + r * 0.48), pos2(center.x + r * 0.75, center.y + r * 0.48)],
                s,
            );
        }
        2 => {
            // Clean rounded app square with dot
            let bx = Rect::from_center_size(center, vec2(r * 1.55, r * 1.55));
            painter.rect_stroke(bx, CornerRadius::same(3), Stroke::new(1.35_f32, color), StrokeKind::Inside);
            painter.circle_filled(center, 1.8, color);
        }
        _ => paint_lightning_bolt(painter, center, color),
    }
}

/// Quiet hairline keyboard shortcut keycap signature element.
pub fn paint_keycap(painter: &Painter, pos: Pos2, label: &str, pal: &GlacialPalette) -> f32 {
    let font = FontId::monospace(10.0);
    let galley = painter.layout_no_wrap(label.to_owned(), font, pal.text_secondary);
    let w = (galley.size().x + 10.0).max(18.0);
    let h = 17.0;
    let r = Rect::from_min_size(pos2(pos.x, pos.y - h * 0.5), vec2(w, h));
    painter.rect(
        r,
        CornerRadius::same(4),
        pal.glass_chip,
        Stroke::new(0.8_f32, pal.border_soft),
        StrokeKind::Inside,
    );
    painter.galley(
        pos2(r.center().x - galley.size().x * 0.5, r.center().y - galley.size().y * 0.5),
        galley,
        pal.text_secondary,
    );
    w
}

/// Distinct, recognizable vector icon per file type & extension (used cleanly in both Light & Dark themes!).
pub fn paint_file_badge(painter: &Painter, rect: Rect, kind: FileKind, ext: &str) {
    let el = ext.to_ascii_lowercase();
    let accent = kind_dot_color(kind, ext);
    let bg_tint = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 30);
    let r = rect.shrink(0.5);
    let w = r.width();
    let h = r.height();
    let s = Stroke::new(1.25_f32, accent);
    let thin = Stroke::new(0.95_f32, accent);

    // Helper: draw a folded-corner document sheet
    let draw_doc_sheet = |p: &Painter, box_r: Rect, fill: Color32, st: Stroke| {
        let f = (box_r.width() * 0.28).clamp(4.0, 7.0);
        let pts = vec![
            box_r.left_top(),
            pos2(box_r.max.x - f, box_r.min.y),
            pos2(box_r.max.x, box_r.min.y + f),
            box_r.right_bottom(),
            box_r.left_bottom(),
        ];
        p.add(Shape::convex_polygon(pts.clone(), fill, Stroke::NONE));
        p.add(Shape::closed_line(pts, st));
        p.line_segment(
            [pos2(box_r.max.x - f, box_r.min.y), pos2(box_r.max.x - f, box_r.min.y + f)],
            st,
        );
        p.line_segment(
            [pos2(box_r.max.x - f, box_r.min.y + f), pos2(box_r.max.x, box_r.min.y + f)],
            st,
        );
    };

    match el.as_str() {
        // PDF: crisp folded red document with bold stripe bar
        "pdf" => {
            let doc_r = Rect::from_center_size(r.center(), vec2(w * 0.78, h * 0.92));
            draw_doc_sheet(painter, doc_r, bg_tint, s);
            let bar = Rect::from_min_size(
                pos2(doc_r.min.x + 2.5, doc_r.center().y - 1.5),
                vec2((doc_r.width() - 5.0).max(4.0), 4.6),
            );
            painter.rect_filled(bar, CornerRadius::same(1), accent);
            return;
        }
        // Spreadsheet (Excel / CSV / ODS): emerald grid table
        "xls" | "xlsx" | "csv" | "ods" => {
            let col = Color32::from_rgb(38, 152, 98);
            let tint = Color32::from_rgba_unmultiplied(38, 152, 98, 28);
            let st = Stroke::new(1.2_f32, col);
            let tbl = Rect::from_center_size(r.center(), vec2(w * 0.86, h * 0.78));
            painter.rect(tbl, CornerRadius::same(3), tint, st, StrokeKind::Inside);
            let hy = tbl.min.y + tbl.height() * 0.34;
            painter.line_segment([pos2(tbl.min.x, hy), pos2(tbl.max.x, hy)], st);
            let my = tbl.min.y + tbl.height() * 0.67;
            painter.line_segment(
                [pos2(tbl.min.x + 1.0, my), pos2(tbl.max.x - 1.0, my)],
                Stroke::new(0.85_f32, col),
            );
            let vx = tbl.min.x + tbl.width() * 0.44;
            painter.line_segment(
                [pos2(vx, hy), pos2(vx, tbl.max.y)],
                Stroke::new(0.85_f32, col),
            );
            return;
        }
        // Presentation (PPT / PPTX / ODP): coral slide easel
        "ppt" | "pptx" | "odp" => {
            let col = Color32::from_rgb(212, 98, 56);
            let tint = Color32::from_rgba_unmultiplied(212, 98, 56, 28);
            let st = Stroke::new(1.2_f32, col);
            let slide = Rect::from_center_size(
                pos2(r.center().x, r.center().y - h * 0.06),
                vec2(w * 0.90, h * 0.62),
            );
            painter.rect(slide, CornerRadius::same(2), tint, st, StrokeKind::Inside);
            // Tiny bar chart inside slide
            let bx = slide.center().x;
            painter.line_segment(
                [pos2(bx - 3.5, slide.max.y - 2.5), pos2(bx - 3.5, slide.center().y)],
                Stroke::new(1.4_f32, col),
            );
            painter.line_segment(
                [pos2(bx, slide.max.y - 2.5), pos2(bx, slide.min.y + 3.0)],
                Stroke::new(1.4_f32, col),
            );
            painter.line_segment(
                [pos2(bx + 3.5, slide.max.y - 2.5), pos2(bx + 3.5, slide.center().y - 1.0)],
                Stroke::new(1.4_f32, col),
            );
            // Easel leg
            painter.line_segment(
                [pos2(slide.center().x, slide.max.y), pos2(slide.center().x, r.max.y - 1.0)],
                st,
            );
            return;
        }
        // Font files: crisp Aa monogram
        "ttf" | "otf" | "woff" | "woff2" => {
            let col = Color32::from_rgb(104, 112, 182);
            let box_r = Rect::from_center_size(r.center(), vec2(w * 0.88, h * 0.82));
            painter.rect(
                box_r,
                CornerRadius::same(4),
                Color32::from_rgba_unmultiplied(104, 112, 182, 26),
                Stroke::new(1.15_f32, col),
                StrokeKind::Inside,
            );
            painter.text(
                box_r.center(),
                egui::Align2::CENTER_CENTER,
                "Aa",
                medium_font((h * 0.44).clamp(8.5, 12.0)),
                col,
            );
            return;
        }
        _ => {}
    }

    match kind {
        FileKind::Folder => {
            let fcol = Color32::from_rgb(66, 134, 212);
            let ffill = Color32::from_rgba_unmultiplied(66, 134, 212, 34);
            let fs = Stroke::new(1.2_f32, fcol);
            let tab = Rect::from_min_size(
                pos2(r.min.x + 1.0, r.min.y + h * 0.14),
                vec2(w * 0.42, h * 0.22),
            );
            let body = Rect::from_min_max(
                pos2(r.min.x + 1.0, r.min.y + h * 0.28),
                pos2(r.max.x - 1.0, r.max.y - h * 0.12),
            );
            painter.rect(tab, CornerRadius::same(2), ffill, fs, StrokeKind::Inside);
            painter.rect(body, CornerRadius::same(3), ffill, fs, StrokeKind::Inside);
        }
        FileKind::Image => {
            let frame = Rect::from_center_size(r.center(), vec2(w * 0.90, h * 0.78));
            painter.rect(frame, CornerRadius::same(3), bg_tint, s, StrokeKind::Inside);
            let sun = pos2(frame.min.x + frame.width() * 0.30, frame.min.y + frame.height() * 0.32);
            painter.circle_filled(sun, (h * 0.085).max(1.4), accent);
            let p1 = pos2(frame.min.x + 2.2, frame.max.y - 2.0);
            let p2 = pos2(frame.min.x + frame.width() * 0.44, frame.min.y + frame.height() * 0.50);
            let p3 = pos2(frame.min.x + frame.width() * 0.68, frame.max.y - 2.0);
            let p4 = pos2(frame.min.x + frame.width() * 0.78, frame.min.y + frame.height() * 0.60);
            let p5 = pos2(frame.max.x - 2.2, frame.max.y - 2.0);
            painter.line_segment([p1, p2], thin);
            painter.line_segment([p2, p3], thin);
            painter.line_segment([pos2(p3.x - 1.0, frame.max.y - 3.5), p4], thin);
            painter.line_segment([p4, p5], thin);
        }
        FileKind::Video => {
            let frame = Rect::from_center_size(r.center(), vec2(w * 0.90, h * 0.76));
            painter.rect(frame, CornerRadius::same(4), bg_tint, s, StrokeKind::Inside);
            let c = frame.center();
            let ps = (h * 0.19).clamp(2.8, 5.2);
            painter.add(Shape::convex_polygon(
                vec![
                    pos2(c.x - ps * 0.55, c.y - ps),
                    pos2(c.x + ps * 1.05, c.y),
                    pos2(c.x - ps * 0.55, c.y + ps),
                ],
                accent,
                Stroke::NONE,
            ));
        }
        FileKind::Audio => {
            let box_r = Rect::from_center_size(r.center(), vec2(w * 0.86, h * 0.86));
            painter.rect(box_r, CornerRadius::same(4), bg_tint, thin, StrokeKind::Inside);
            // Clean beamed eighth-notes silhouette
            let lx = box_r.center().x - w * 0.15;
            let rx = box_r.center().x + w * 0.15;
            let top_y = box_r.min.y + box_r.height() * 0.25;
            let bot_y = box_r.max.y - box_r.height() * 0.28;
            painter.line_segment([pos2(lx, bot_y), pos2(lx, top_y + 1.0)], s);
            painter.line_segment([pos2(rx, bot_y - 1.0), pos2(rx, top_y)], s);
            painter.line_segment([pos2(lx, top_y + 1.0), pos2(rx, top_y)], Stroke::new(1.8_f32, accent));
            painter.circle_filled(pos2(lx - 1.4, bot_y), (h * 0.095).max(1.7), accent);
            painter.circle_filled(pos2(rx - 1.4, bot_y - 1.0), (h * 0.095).max(1.7), accent);
        }
        FileKind::Document => {
            let doc_r = Rect::from_center_size(r.center(), vec2(w * 0.78, h * 0.92));
            draw_doc_sheet(painter, doc_r, bg_tint, s);
            for frac in [0.44_f32, 0.62, 0.78] {
                let y = doc_r.min.y + doc_r.height() * frac;
                let xr = if frac > 0.70 { doc_r.max.x - 5.0 } else { doc_r.max.x - 3.0 };
                painter.line_segment([pos2(doc_r.min.x + 3.0, y), pos2(xr, y)], thin);
            }
        }
        FileKind::Code => {
            let box_r = Rect::from_center_size(r.center(), vec2(w * 0.90, h * 0.78));
            painter.rect(box_r, CornerRadius::same(4), bg_tint, s, StrokeKind::Inside);
            let c = box_r.center();
            let d = (w * 0.24).clamp(3.0, 6.0);
            let dy = (h * 0.16).clamp(2.2, 4.0);
            // `<`
            painter.line_segment([pos2(c.x - d * 0.55, c.y - dy), pos2(c.x - d * 1.15, c.y)], s);
            painter.line_segment([pos2(c.x - d * 1.15, c.y), pos2(c.x - d * 0.55, c.y + dy)], s);
            // `>`
            painter.line_segment([pos2(c.x + d * 0.55, c.y - dy), pos2(c.x + d * 1.15, c.y)], s);
            painter.line_segment([pos2(c.x + d * 1.15, c.y), pos2(c.x + d * 0.55, c.y + dy)], s);
            // `/`
            painter.line_segment([pos2(c.x + d * 0.20, c.y - dy * 1.1), pos2(c.x - d * 0.20, c.y + dy * 1.1)], thin);
        }
        FileKind::Archive => {
            let box_r = Rect::from_center_size(r.center(), vec2(w * 0.84, h * 0.88));
            painter.rect(box_r, CornerRadius::same(3), bg_tint, s, StrokeKind::Inside);
            // Zipper track down the middle
            let cx = box_r.center().x;
            for i in 0..3 {
                let yy = box_r.min.y + 3.0 + (i as f32) * (box_r.height() * 0.20);
                painter.line_segment([pos2(cx - 1.8, yy), pos2(cx + 1.8, yy)], thin);
            }
            let clasp = Rect::from_center_size(
                pos2(cx, box_r.max.y - box_r.height() * 0.24),
                vec2(4.2, 4.2),
            );
            painter.rect_filled(clasp, CornerRadius::same(1), accent);
        }
        FileKind::Executable => {
            let box_r = Rect::from_center_size(r.center(), vec2(w * 0.88, h * 0.84));
            painter.rect(box_r, CornerRadius::same(4), bg_tint, s, StrokeKind::Inside);
            // Top window bar + small dots
            let bar_y = box_r.min.y + box_r.height() * 0.30;
            painter.line_segment([pos2(box_r.min.x, bar_y), pos2(box_r.max.x, bar_y)], thin);
            painter.circle_filled(pos2(box_r.min.x + 3.2, box_r.min.y + 2.8), 1.0, accent);
            painter.circle_filled(pos2(box_r.min.x + 6.2, box_r.min.y + 2.8), 1.0, accent);
        }
        FileKind::Other => {
            let doc_r = Rect::from_center_size(r.center(), vec2(w * 0.76, h * 0.90));
            draw_doc_sheet(painter, doc_r, bg_tint, s);
        }
    }
}
