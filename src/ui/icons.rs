//! Embedded UI icons from `assets/icons/` (transparent PNGs for dark chrome).
//!
//! Ribbon groups must **shrink-wrap** — a nested `vertical` inside a horizontal bar
//! otherwise expands and steals the rest of the row (hiding later groups).
//!
//! Source PNGs are 512²; we Lanczos-downsample to [`ICON_TEX_PX`] (2× ribbon glyph)
//! before upload so GPU scaling stays crisp (≈2:1 / 1:1 with DPI) instead of 512→36.

use eframe::egui::{self, Color32, FontId, Sense, Stroke, TextStyle, TextureHandle, Vec2};
use eframe::epaint::TextShape;
use image::imageops::FilterType;
use image::RgbaImage;
use std::collections::HashMap;
use std::f32::consts::FRAC_PI_2;

/// Current font-zoom factor from style Body size vs Style::default() (matches `apply_font_zoom`).
pub fn font_zoom_factor(ui: &egui::Ui) -> f32 {
    let body = ui
        .style()
        .text_styles
        .get(&TextStyle::Body)
        .map(|f| f.size)
        .unwrap_or(14.0);
    let base = egui::Style::default()
        .text_styles
        .get(&TextStyle::Body)
        .map(|f| f.size)
        .unwrap_or(14.0);
    if base > 0.0 {
        body / base
    } else {
        1.0
    }
}

/// Hardcoded ribbon/chrome size × font zoom (floor 8px, same as `apply_font_zoom`).
pub fn zoomed_font_size(ui: &egui::Ui, base: f32) -> f32 {
    (base * font_zoom_factor(ui)).max(8.0)
}

/// Extra width per font-zoom step above default (~4px) so captions aren't clipped.
const CMD_W_EXTRA_PER_STEP: f32 = 4.0;
/// Matches [`crate::mqtt::settings::FONT_ZOOM_STEP_FACTOR`].
const FONT_ZOOM_STEP: f32 = 0.10;

/// Full ribbon command cell width at the given font-zoom factor.
pub fn cmd_cell_w(zoom: f32) -> f32 {
    let steps_up = ((zoom - 1.0).max(0.0) / FONT_ZOOM_STEP).round();
    CMD_W + steps_up * CMD_W_EXTRA_PER_STEP
}

/// Large ribbon glyph (logical px — same for New/Save/Delete/Settings/Panels).
const CMD_ICON: f32 = 36.0;
/// Painted glyph size for section-header icons (line icons read heavier than PNGs).
const SECTION_GLYPH: f32 = 30.0;
/// Slightly tighter horizontal; taller cell for caption bottom clearance.
const CMD_W: f32 = 58.0;
pub const CMD_H: f32 = 64.0;
/// Shared ribbon row outer height: command cells + group frame pad (3+3).
/// Brand, Profiles, Panels, App, Stats, and separators all use this exact height.
pub const RIBBON_ROW_H: f32 = CMD_H + 6.0;
/// Compact (collapsed ribbon) icon-only cell — two stack in [`CMD_H`].
const COMPACT_ICON: f32 = 24.0; // trial: 72/3 — was 20
pub const COMPACT_W: f32 = 32.0; // room for 24px glyph (+ was 28)
const COMPACT_H: f32 = 32.0; // was 30
/// Far-right zoom stack (+ / −): fixed width so hit targets never shift with font zoom.
pub const ZOOM_STACK_W: f32 = 40.0;
/// Icon size for stacked zoom — same weight as ribbon CMD / section icons.
const ZOOM_ICON: f32 = 36.0;
/// Dense inline action icons (Profiles, headers, payload, stickies). Fixed —
/// topic-tree rows use [`tree_row_icon_px`] so they follow the font instead.
pub const TINY_ICON: f32 = 24.0; // trial: 72/3 — was 18

/// Topic-tree row glyphs. Body line height already includes font zoom, so the
/// square grows and shrinks with the text and does not force leaf-row height.
pub fn tree_row_icon_px(ui: &egui::Ui) -> f32 {
    ui.text_style_height(&TextStyle::Body).max(8.0)
}
/// Uploaded texture edge: 2× [`CMD_ICON`] for sharp HiDPI + clean half-scale at 1×.
const ICON_TEX_PX: u32 = 72;
/// Left rail width for rotated section labels.
const SECTION_RAIL_W: f32 = 18.0;
/// Pull rotated section text left so it clears the first command on hover.
const SECTION_LABEL_NUDGE_X: f32 = 14.0;

/// Active chrome tokens (Classic in-tree; Pro palettes via sidecar).
pub use crate::ui::theme::chrome;

/// Active-token accessors — same names as the old Classic consts.
#[allow(non_snake_case)]
#[inline]
pub fn CHROME_BG() -> Color32 {
    chrome().bg
}
#[allow(non_snake_case)]
#[inline]
pub fn CHROME_SEP() -> Color32 {
    chrome().sep
}
#[allow(non_snake_case)]
#[inline]
pub fn CHROME_HOVER() -> Color32 {
    chrome().hover
}
/// Stronger hover fill for icon buttons sitting on section header bars.
#[allow(non_snake_case)]
#[inline]
pub fn CHROME_HEADER_HOVER() -> Color32 {
    chrome().header_hover
}
#[allow(non_snake_case)]
#[inline]
pub fn CHROME_HEADER_SELECTED() -> Color32 {
    chrome().header_selected
}
#[allow(non_snake_case)]
#[inline]
pub fn CHROME_ACCENT_SOFT() -> Color32 {
    chrome().accent_soft
}
/// Translucent wash for selected ribbon commands and tree rows. Opaque
/// `accent_soft` washed out the label text in every theme.
#[allow(non_snake_case)]
#[inline]
pub fn CHROME_SELECT_WASH() -> Color32 {
    if chrome_is_light() {
        // Frosted chip: strong enough to show, light enough to keep icon + text legible.
        return crate::ui::theme::with_alpha(chrome().accent_soft, 90);
    }
    crate::ui::theme::with_alpha(chrome().accent_soft, SELECT_WASH_ALPHA)
}
/// Alpha (0–255) for [`CHROME_SELECT_WASH`]; lower = more transparent.
const SELECT_WASH_ALPHA: u8 = 25;
#[allow(non_snake_case)]
#[inline]
pub fn CHROME_ACCENT_BORDER() -> Color32 {
    chrome().accent_border
}
/// Selectable list-row idle fill — clearly lifted from bg.
#[allow(non_snake_case)]
#[inline]
pub fn CHROME_ROW() -> Color32 {
    chrome().row
}
/// Quiet strip behind section icon+title rows.
#[allow(non_snake_case)]
#[inline]
pub fn CHROME_SECTION() -> Color32 {
    chrome().section
}
/// Shared accent for all section heading labels.
#[allow(non_snake_case)]
#[inline]
pub fn CHROME_HEADING() -> Color32 {
    chrome().heading
}
/// Ribbon captions + topic-path gray.
#[allow(non_snake_case)]
#[inline]
pub fn CHROME_CAPTION() -> Color32 {
    chrome().caption
}
/// Secondary chrome labels / counts.
#[allow(non_snake_case)]
#[inline]
pub fn CHROME_MUTED() -> Color32 {
    chrome().muted
}
#[allow(non_snake_case)]
#[inline]
pub fn CHROME_TEXT() -> Color32 {
    chrome().text
}
/// True when the active Pro/Classic palette is light (e.g. Latte).
#[inline]
pub fn chrome_is_light() -> bool {
    chrome().is_light
}
#[allow(non_snake_case)]
#[inline]
pub fn STATUS_BG() -> Color32 {
    chrome().status
}
/// ComboBox / egui button well fill — same as status.
#[allow(non_snake_case)]
#[inline]
pub fn CHROME_COMBO_BG() -> Color32 {
    chrome().status
}
#[allow(non_snake_case, dead_code)]
#[inline]
pub fn TINT_PROFILES() -> Color32 {
    chrome().tint_profiles
}
#[allow(non_snake_case)]
#[inline]
pub fn TINT_PANELS() -> Color32 {
    chrome().tint_panels
}
#[allow(non_snake_case)]
#[inline]
pub fn TINT_APP() -> Color32 {
    chrome().tint_app
}
/// Pro ribbon group tint.
#[allow(non_snake_case)]
#[inline]
pub fn TINT_PRO() -> Color32 {
    chrome().tint_pro
}
/// Stats ribbon group tint.
#[allow(non_snake_case)]
#[inline]
pub fn TINT_STATS() -> Color32 {
    chrome().tint_stats
}

/// Retheme ComboBox / default egui button fills from active chrome.
pub fn apply_selector_widget_visuals(visuals: &mut egui::Visuals) {
    crate::ui::theme::apply_selector_widget_visuals(visuals, &chrome());
}

/// Checkbox / slider chrome from active tokens (light + dark).
pub fn apply_control_accent_visuals(visuals: &mut egui::Visuals) {
    crate::ui::theme::apply_control_accent_visuals(visuals, &chrome());
}

/// Body/Small sizes matching Profiles list painting (14 / 12 × font zoom).
pub fn apply_profiles_panel_fonts(ui: &mut egui::Ui) {
    let z = font_zoom_factor(ui);
    let body = (14.0 * z).max(8.0);
    let small = (12.0 * z).max(8.0);
    let styles = &mut ui.style_mut().text_styles;
    styles.insert(
        egui::TextStyle::Body,
        egui::FontId::proportional(body),
    );
    styles.insert(
        egui::TextStyle::Small,
        egui::FontId::proportional(small),
    );
}

/// Color Rules / Simulation panel chrome: Profiles fonts + blue checkbox/slider accents.
pub fn apply_pro_panel_chrome(ui: &mut egui::Ui) {
    apply_profiles_panel_fonts(ui);
    apply_control_accent_visuals(ui.visuals_mut());
}

pub struct IconSet {
    /// Theme-inked textures (what direct `get()` callers paint as-is).
    textures: HashMap<&'static str, TextureHandle>,
    /// White coverage masks for glyph icons — tinted per state by IconSet buttons.
    masks: HashMap<&'static str, TextureHandle>,
    /// CPU copies of the custom masks, so they can be re-inked when the theme changes.
    custom: HashMap<&'static str, RgbaImage>,
    /// Chrome tokens the inked textures were baked for (re-bake on theme change).
    baked_for: crate::ui::theme::ChromeTokens,
}

/// Semantic tone baked into a glyph icon's ink texture.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Ink,
    Accent,
    Danger,
}

impl Tone {
    fn color(self, t: &crate::ui::theme::ChromeTokens) -> Color32 {
        match self {
            Tone::Ink => crate::ui::theme::icon_ink(t),
            Tone::Accent => t.heading,
            Tone::Danger => crate::ui::theme::danger(t),
        }
    }
}

impl IconSet {
    pub fn load(ctx: &egui::Context) -> Self {
        let tokens = chrome();
        let mut textures = HashMap::new();
        let mut masks = HashMap::new();
        let font = ab_glyph::FontRef::try_from_slice(egui_phosphor::Variant::Regular.font_bytes()).ok();
        for &(name, bytes) in ICONS {
            let glyph = font.as_ref().and_then(|f| {
                glyph_for(name).and_then(|(g, tone)| rasterize_glyph(f, g).map(|m| (m, tone)))
            });
            if let Some((mask, tone)) = glyph {
                let ink = tint_mask(&mask, tone.color(&tokens));
                textures.insert(name, upload(ctx, name, &ink));
                masks.insert(name, upload(ctx, &format!("{name}#mask"), &mask));
            } else if let Some(tex) = load_png(ctx, name, bytes) {
                textures.insert(name, tex);
            }
        }
        let mut custom = HashMap::new();
        for &(name, bytes) in CUSTOM_MASKS {
            if let Ok(img) = image::load_from_memory(bytes) {
                let mask = prepare_icon_texture(&img.into_rgba8(), ICON_TEX_PX);
                let ink = tint_mask(&mask, Tone::Ink.color(&tokens));
                textures.insert(name, upload(ctx, name, &ink));
                masks.insert(name, upload(ctx, &format!("{name}#mask"), &mask));
                custom.insert(name, mask);
            }
        }
        Self {
            textures,
            masks,
            custom,
            baked_for: tokens,
        }
    }

    /// Re-ink glyph textures when the active palette changes (Classic ↔ Pro / Latte).
    /// Cheap no-op when tokens are unchanged — call once per frame.
    pub fn sync_theme(&mut self, ctx: &egui::Context) {
        let tokens = chrome();
        if tokens == self.baked_for {
            return;
        }
        self.baked_for = tokens;
        let Some(font) = ab_glyph::FontRef::try_from_slice(egui_phosphor::Variant::Regular.font_bytes()).ok() else {
            return;
        };
        for (name, tex) in self.textures.iter_mut() {
            if let Some((g, tone)) = glyph_for(name) {
                if let Some(mask) = rasterize_glyph(&font, g) {
                    let ink = tint_mask(&mask, tone.color(&tokens));
                    tex.set(to_color_image(&ink), icon_tex_opts());
                }
            }
        }
        for (name, mask) in &self.custom {
            if let Some(tex) = self.textures.get_mut(name) {
                let ink = tint_mask(mask, Tone::Ink.color(&tokens));
                tex.set(to_color_image(&ink), icon_tex_opts());
            }
        }
        ctx.request_repaint();
    }

    pub fn get(&self, name: &str) -> Option<&TextureHandle> {
        self.textures.get(name)
    }

    /// Paint icon `name` into `rect` tinted `color` (glyph mask), or the plain texture.
    pub fn paint_glyph(&self, ui: &egui::Ui, name: &str, rect: egui::Rect, color: Color32) {
        if let Some(img) = self.tinted_image(name, Some(color)) {
            img.fit_to_exact_size(rect.size()).paint_at(ui, rect);
        }
    }

    /// Theme-colored glyph for a semantic tone name: "danger" / "accent" / anything else = ink.
    pub fn glyph_color(&self, name: &str) -> Color32 {
        glyph_for(name)
            .map(|(_, tone)| tone.color(&chrome()))
            .unwrap_or_else(CHROME_TEXT)
    }

    /// State-tinted icon image: glyph mask × `tint`, or the inked/PNG texture as-is.
    fn tinted_image(&self, name: &str, tint: Option<Color32>) -> Option<egui::Image<'static>> {
        if let (Some(mask), Some(c)) = (self.masks.get(name), tint) {
            return Some(egui::Image::new(mask).tint(c));
        }
        self.get(name).map(egui::Image::new)
    }

    /// Glyph tint for an IconSet button in the given state (keeps danger/accent tones).
    fn state_tint(&self, name: &str, selected: bool, hover_t: f32, enabled: bool) -> Option<Color32> {
        let t = chrome();
        let (_, tone) = glyph_for(name)?;
        let base = tone.color(&t);
        Some(if !enabled {
            crate::ui::theme::disabled(&t)
        } else if selected {
            if tone == Tone::Ink { t.heading } else { base }
        } else if tone == Tone::Ink {
            lerp_color(base, t.text, hover_t)
        } else {
            base
        })
    }

    /// Ribbon glyph tint: success green while `running`, else the normal state tint.
    fn command_tint(
        &self,
        name: &str,
        selected: bool,
        hover_t: f32,
        enabled: bool,
        running: bool,
    ) -> Option<Color32> {
        if running && enabled && self.masks.contains_key(name) {
            let t = chrome();
            let green = crate::ui::theme::success(&t);
            // Brighten slightly on hover so the button still reacts.
            let hi = if t.is_light { green } else { lerp_color(green, Color32::WHITE, 0.25) };
            return Some(lerp_color(green, hi, hover_t));
        }
        self.state_tint(name, selected, hover_t, enabled)
    }

    /// Large ribbon command: icon + caption; quiet hover/selected on dark chrome.
    pub fn command(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        label: &str,
        selected: bool,
        tip: &str,
    ) -> egui::Response {
        self.command_enabled(ui, name, label, selected, tip, true)
    }

    /// Ribbon command with optional disabled (dimmed, no click).
    pub fn command_enabled(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        label: &str,
        selected: bool,
        tip: &str,
        enabled: bool,
    ) -> egui::Response {
        self.command_state(ui, name, label, selected, tip, enabled, false)
    }

    /// Ribbon command whose glyph turns green while `running` (background work active,
    /// visible even when its panel is closed).
    pub fn command_running(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        label: &str,
        selected: bool,
        tip: &str,
        running: bool,
    ) -> egui::Response {
        self.command_state(ui, name, label, selected, tip, true, running)
    }

    #[allow(clippy::too_many_arguments)]
    fn command_state(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        label: &str,
        selected: bool,
        tip: &str,
        enabled: bool,
        running: bool,
    ) -> egui::Response {
        let cell = Vec2::new(cmd_cell_w(font_zoom_factor(ui)), CMD_H);
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(cell, sense);
        // Suppress tips while Settings/Shortcuts overlay owns the pointer.
        let response = crate::ui::hover_tip::attach(
            response,
            if enabled {
                tip.to_owned()
            } else {
                format!("{tip} (disabled)")
            },
        );

        let hover_t = hover_anim(ui, &response, enabled);
        paint_button_chip(ui, rect, selected && enabled, hover_t);

        // Caption with a few px clearance above the cell bottom (avoids section chrome collision).
        // `\n` → two-line captions (e.g. Book- / marks, Color / Rules) under the same icon.
        let caption = if !enabled {
            crate::ui::theme::disabled(&chrome())
        } else if selected {
            CHROME_HEADING()
        } else {
            lerp_color(CHROME_CAPTION(), CHROME_TEXT(), hover_t)
        };
        let font = FontId::proportional(zoomed_font_size(ui, 11.0));
        let lines: Vec<&str> = label.lines().filter(|l| !l.is_empty()).collect();
        // Two-line captions need a slightly higher icon so text doesn't collide.
        let icon_y = if lines.len() > 1 {
            rect.top() + 18.0
        } else {
            rect.top() + 22.0
        };
        let icon_center = egui::pos2(rect.center().x, icon_y);
        let tint = self.command_tint(name, selected, hover_t, enabled, running);
        if let Some(img) = self.tinted_image(name, tint) {
            // Exact square cell — no stretch; texture already pre-scaled to 2×.
            let mut img = img
                .fit_to_exact_size(Vec2::splat(CMD_ICON))
                .maintain_aspect_ratio(true);
            if !enabled && tint.is_none() {
                img = img.tint(Color32::from_rgba_unmultiplied(255, 255, 255, 90));
            }
            let img_rect = egui::Rect::from_center_size(icon_center, Vec2::splat(CMD_ICON));
            img.paint_at(ui, img_rect);
        }

        if lines.len() <= 1 {
            ui.painter().text(
                egui::pos2(rect.center().x, rect.bottom() - 10.0),
                egui::Align2::CENTER_CENTER,
                lines.first().copied().unwrap_or(label),
                font,
                caption,
            );
        } else {
            let line_step = zoomed_font_size(ui, 11.0) + 1.0;
            // Stack upward from near the cell bottom so multi-line captions stay clear of the icon.
            let base_y = rect.bottom() - 6.0;
            let n = lines.len();
            for (i, line) in lines.iter().enumerate() {
                let y = base_y - ((n - 1 - i) as f32) * line_step;
                ui.painter().text(
                    egui::pos2(rect.center().x, y),
                    egui::Align2::CENTER_CENTER,
                    *line,
                    font.clone(),
                    caption,
                );
            }
        }
        response
    }

    /// Small dense-row icon button (topic tree copy / sticky).
    pub fn tiny(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        selected: bool,
        tip: &str,
    ) -> egui::Response {
        self.tiny_with_pad(ui, name, selected, tip, 2.0, false)
    }

    /// [`Self::tiny`] at `visibility` (0–1) until hovered / selected — card actions
    /// stay quiet until the pointer is on their card.
    pub fn tiny_quiet(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        selected: bool,
        tip: &str,
        visibility: f32,
    ) -> egui::Response {
        self.paint_tiny(ui, name, selected, tip, TINY_ICON, 2.0, false, false, visibility)
    }

    /// Icon button on a blue [`CHROME_SECTION`] header — higher-contrast hover chrome.
    pub fn tiny_header(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        selected: bool,
        tip: &str,
    ) -> egui::Response {
        self.tiny_with_pad(ui, name, selected, tip, 2.0, false)
    }

    /// Topic-tree row button. Glyph and hit target are [`tree_row_icon_px`]
    /// (no extra pad) so the row stays as tall as the text.
    /// Tips use pointer anchoring so dense leaf glyphs stay readable.
    pub fn tiny_tree(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        selected: bool,
        tip: &str,
    ) -> egui::Response {
        self.tiny_tree_quiet(ui, name, selected, tip, 1.0)
    }

    /// [`Self::tiny_tree`] drawn at `visibility` (0–1) unless hovered/selected —
    /// row actions stay quiet until the pointer is on their row.
    pub fn tiny_tree_quiet(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        selected: bool,
        tip: &str,
        visibility: f32,
    ) -> egui::Response {
        self.paint_tiny(
            ui,
            name,
            selected,
            tip,
            tree_row_icon_px(ui),
            0.0,
            false,
            true,
            visibility,
        )
    }

    fn tiny_with_pad(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        selected: bool,
        tip: &str,
        pad: f32,
        on_header: bool,
    ) -> egui::Response {
        self.paint_tiny(ui, name, selected, tip, TINY_ICON, pad, on_header, false, 1.0)
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_tiny(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        selected: bool,
        tip: &str,
        icon_px: f32,
        pad: f32,
        on_header: bool,
        tip_at_pointer: bool,
        visibility: f32,
    ) -> egui::Response {
        let size = Vec2::splat(icon_px + pad * 2.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let response = if tip_at_pointer {
            crate::ui::hover_tip::attach_at_pointer(response, tip)
        } else {
            crate::ui::hover_tip::attach(response, tip)
        };
        let hover_t = hover_anim(ui, &response, true);
        let radius = crate::ui::theme::radius::CONTROL as f32;
        if selected {
            let fill = if on_header {
                CHROME_HEADER_SELECTED()
            } else {
                CHROME_SELECT_WASH()
            };
            ui.painter().rect_filled(rect, radius, fill);
        } else if hover_t > 0.0 {
            let fill = if on_header {
                CHROME_HEADER_HOVER()
            } else {
                CHROME_HOVER()
            };
            let fill = crate::ui::theme::with_alpha(fill, (255.0 * hover_t) as u8);
            ui.painter().rect_filled(rect, radius, fill);
        }
        let mut tint = self.state_tint(name, selected, hover_t, true);
        if !selected && visibility < 1.0 {
            // Light palettes need a higher floor — faint ink vanishes on cream.
            let floor = if chrome_is_light() { 1.0 } else { visibility };
            let vis = floor + (1.0 - floor) * hover_t;
            tint = tint.map(|c| crate::ui::theme::with_alpha(c, (255.0 * vis) as u8));
        }
        if let Some(img) = self.tinted_image(name, tint) {
            let img = img
                .fit_to_exact_size(Vec2::splat(icon_px))
                .maintain_aspect_ratio(true);
            img.paint_at(ui, egui::Rect::from_center_size(rect.center(), Vec2::splat(icon_px)));
        }
        response
    }

    /// Collapsed ribbon: icon-only (no caption), keeps hover tip + shortcuts.
    pub fn command_compact(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        selected: bool,
        tip: &str,
    ) -> egui::Response {
        self.command_compact_enabled(ui, name, selected, tip, true)
    }

    /// Collapsed ribbon command with optional disabled state.
    pub fn command_compact_enabled(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        selected: bool,
        tip: &str,
        enabled: bool,
    ) -> egui::Response {
        self.command_compact_state(ui, name, selected, tip, enabled, false)
    }

    /// Collapsed ribbon command whose glyph turns green while `running`.
    pub fn command_compact_running(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        selected: bool,
        tip: &str,
        running: bool,
    ) -> egui::Response {
        self.command_compact_state(ui, name, selected, tip, true, running)
    }

    fn command_compact_state(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        selected: bool,
        tip: &str,
        enabled: bool,
        running: bool,
    ) -> egui::Response {
        let cell = Vec2::new(COMPACT_W, COMPACT_H);
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(cell, sense);
        let response = crate::ui::hover_tip::attach(
            response,
            if enabled {
                tip.to_owned()
            } else {
                format!("{tip} (disabled)")
            },
        );

        let hover_t = hover_anim(ui, &response, enabled);
        paint_button_chip(ui, rect, selected && enabled, hover_t);

        let tint = self.command_tint(name, selected, hover_t, enabled, running);
        if let Some(img) = self.tinted_image(name, tint) {
            let mut img = img
                .fit_to_exact_size(Vec2::splat(COMPACT_ICON))
                .maintain_aspect_ratio(true);
            if !enabled && tint.is_none() {
                img = img.tint(Color32::from_rgba_unmultiplied(255, 255, 255, 90));
            }
            img.paint_at(
                ui,
                egui::Rect::from_center_size(rect.center(), Vec2::splat(COMPACT_ICON)),
            );
        }
        response
    }

    /// Icon-only zoom cell (no caption). Fixed size — independent of font zoom.
    /// `fallback` is painted when the PNG is missing so the control never goes blank.
    /// Glyph color matches other ribbon icons (no light-theme tint) — only the chip pad is themed.
    pub fn command_zoom_icon(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        fallback: &str,
        tip: &str,
    ) -> egui::Response {
        let cell = Vec2::new(ZOOM_STACK_W, CMD_H * 0.5);
        let (rect, response) = ui.allocate_exact_size(cell, Sense::click());
        let response = crate::ui::hover_tip::attach(response, tip.to_owned());
        let hover_t = hover_anim(ui, &response, true);
        paint_button_chip(ui, rect, false, hover_t);
        let tint = self.state_tint(name, false, hover_t, true);
        if let Some(img) = self.tinted_image(name, tint) {
            let img = img
                .fit_to_exact_size(Vec2::splat(ZOOM_ICON * 0.8))
                .maintain_aspect_ratio(true);
            img.paint_at(
                ui,
                egui::Rect::from_center_size(rect.center(), Vec2::splat(ZOOM_ICON * 0.8)),
            );
        } else {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                fallback,
                FontId::proportional(22.0),
                CHROME_TEXT(),
            );
        }
        response
    }
}

/// 0→1 hover fade for an IconSet button (egui animation, ~0.12 s).
fn hover_anim(ui: &egui::Ui, response: &egui::Response, enabled: bool) -> f32 {
    ui.ctx()
        .animate_bool_with_time(response.id.with("hover_fade"), enabled && response.hovered(), 0.12)
}

/// Ribbon / compact command background: soft accent chip when selected,
/// fading hover wash otherwise. No frame at rest.
fn paint_button_chip(ui: &egui::Ui, rect: egui::Rect, selected: bool, hover_t: f32) {
    let r = crate::ui::theme::radius::CARD as f32;
    if selected {
        ui.painter().rect_filled(rect, r, CHROME_SELECT_WASH());
        ui.painter().rect_stroke(
            rect,
            r,
            Stroke::new(
                if chrome_is_light() { 1.5_f32 } else { 1.0_f32 },
                if chrome_is_light() {
                    CHROME_ACCENT_BORDER()
                } else {
                    crate::ui::theme::with_alpha(CHROME_ACCENT_BORDER(), 100)
                },
            ),
            egui::StrokeKind::Inside,
        );
    } else if hover_t > 0.0 {
        let fill = crate::ui::theme::with_alpha(CHROME_HOVER(), (255.0 * hover_t) as u8);
        ui.painter().rect_filled(rect, r, fill);
    }
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    crate::ui::theme::blend(a, b, (t.clamp(0.0, 1.0) * 255.0) as u16)
}

/// Section header row (icon + title + trailing widgets) at the top of a panel card.
/// Filled with the theme's accent wash; a hairline separates it from the body.
pub fn section_header_bar(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    let r = egui::Frame::NONE
        .fill(crate::ui::theme::header_fill(&chrome()))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin { left: 8, right: 8, top: 5, bottom: 5 })
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.horizontal(add_contents);
        });
    let rect = r.response.rect;
    ui.painter().hline(
        rect.x_range(),
        rect.bottom(),
        Stroke::new(1.0_f32, crate::ui::theme::card_stroke(&chrome())),
    );
}

/// Section title — bright neutral text; the accent lives on the icon only.
pub fn section_title(ui: &mut egui::Ui, text: &str) {
    let size = zoomed_font_size(ui, 16.0);
    ui.label(
        egui::RichText::new(text)
            .size(size)
            .color(CHROME_TEXT()),
    );
}

/// Labelled icon button for section headers (Import / Export / Record…).
/// Secondary role: default dark chrome, shared with every other button.
/// Use [`primary_button`] for the single main action on a screen.
pub fn text_icon_button(
    ui: &mut egui::Ui,
    icons: &IconSet,
    name: &str,
    label: &str,
    tip: &str,
) -> egui::Response {
    let text = egui::RichText::new(label).strong();
    let btn = if let Some(tex) = icons.get(name) {
        egui::Button::image_and_text(
            egui::Image::new(tex).fit_to_exact_size(egui::vec2(TINY_ICON, TINY_ICON)),
            text,
        )
    } else {
        egui::Button::new(text)
    };
    ui.add(btn.min_size(Vec2::new(0.0, 24.0)))
    .on_hover_text(tip)
}

/// Muted ⓘ glyph after a section title; the panel's help text lives in its hover tip
/// instead of a permanent sentence under the header.
pub fn section_help(ui: &mut egui::Ui, text: &str) {
    let size = zoomed_font_size(ui, 14.0);
    let resp = ui.add(
        egui::Label::new(
            egui::RichText::new(egui_phosphor::regular::INFO)
                .family(egui::FontFamily::Name(crate::ui::theme::ICON_FAMILY.into()))
                .size(size)
                .color(CHROME_MUTED()),
        )
        .sense(Sense::hover())
        .selectable(false),
    );
    let resp = crate::ui::hover_tip::attach_help(resp, text.to_owned());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Help);
    }
}

/// Section-header icon, tinted with the palette accent.
pub fn section_icon(ui: &mut egui::Ui, icons: &IconSet, name: &str) {
    let px = SECTION_GLYPH;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(px), Sense::hover());
    icons.paint_glyph(ui, name, rect, CHROME_HEADING());
}

/// Rounded panel card: raised fill, faint 1px outline, [`radius::CARD`] corners.
pub fn panel_card<R>(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let t = chrome();
    egui::Frame::NONE
        .fill(crate::ui::theme::card_fill(&t))
        .stroke(Stroke::new(1.0_f32, crate::ui::theme::card_stroke(&t)))
        .corner_radius(crate::ui::theme::radius::CARD)
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add_contents(ui)
        })
        .inner
}

/// Rounded status pill — tinted wash, colored dot, label. `pulse` (0–1) breathes
/// the dot for in-progress states. Returns the chip rect.
pub fn paint_status_chip(
    painter: &egui::Painter,
    left_center: egui::Pos2,
    label: &str,
    color: Color32,
    font: FontId,
    pulse: Option<f32>,
    filled: bool,
) -> egui::Rect {
    // `filled` adds a tinted wash behind the pill (green = connected). When off,
    // the pill is outline-only. Label stays in the normal text ink for contrast;
    // the status colour lives in the dot and the outline.
    let galley = painter.layout_no_wrap(label.to_owned(), font, CHROME_TEXT());
    let h = galley.size().y + 4.0;
    let dot_r = 3.5_f32;
    let pad = 7.0_f32;
    let w = pad + dot_r * 2.0 + 5.0 + galley.size().x + pad;
    let rect = egui::Rect::from_min_size(
        egui::pos2(left_center.x, left_center.y - h * 0.5),
        Vec2::new(w, h),
    );
    // Subtle tinted fill so the state colour reads at a glance (green = connected).
    if filled {
        painter.rect_filled(rect, h * 0.5, crate::ui::theme::with_alpha(color, 38));
    }
    painter.rect_stroke(
        rect,
        h * 0.5,
        Stroke::new(1.0_f32, color),
        egui::StrokeKind::Inside,
    );
    let dot_c = egui::pos2(rect.left() + pad + dot_r, rect.center().y);
    if let Some(p) = pulse {
        let halo = crate::ui::theme::with_alpha(color, (90.0 * (1.0 - p)) as u8);
        painter.circle_filled(dot_c, dot_r + 4.0 * p, halo);
    }
    painter.circle_filled(dot_c, dot_r, color);
    painter.galley(
        egui::pos2(dot_c.x + dot_r + 5.0, rect.center().y - galley.size().y * 0.5),
        galley,
        color,
    );
    rect
}

/// Layout version of [`paint_status_chip`]: allocates the pill in the current row.
pub fn status_chip(ui: &mut egui::Ui, label: &str, color: Color32, pulse: Option<f32>) -> egui::Response {
    let font = FontId::proportional(zoomed_font_size(ui, 12.0));
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font.clone(), color);
    let size = Vec2::new(7.0 + 7.0 + 5.0 + galley.size().x + 7.0, galley.size().y + 4.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    paint_status_chip(ui.painter(), rect.left_center(), label, color, font, pulse, true);
    resp
}

/// Small rounded count badge (e.g. `#12`) in muted ink. Returns its rect.
pub fn paint_count_badge(
    painter: &egui::Painter,
    left_center: egui::Pos2,
    text: &str,
    font: FontId,
) -> egui::Rect {
    let t = chrome();
    let ink = crate::ui::theme::blend(t.muted, t.bg, 50);
    let galley = painter.layout_no_wrap(text.to_owned(), font, ink);
    let h = galley.size().y + 2.0;
    let w = galley.size().x + 10.0;
    let rect = egui::Rect::from_min_size(
        egui::pos2(left_center.x, left_center.y - h * 0.5),
        Vec2::new(w, h),
    );
    painter.rect_filled(rect, h * 0.5, crate::ui::theme::with_alpha(t.sep, 70));
    painter.galley(
        egui::pos2(rect.left() + 5.0, rect.center().y - galley.size().y * 0.5),
        galley,
        ink,
    );
    rect
}

/// 0–1 sawtooth breathing value for "in progress" indicators; keeps repainting.
pub fn pulse_phase(ui: &egui::Ui) -> f32 {
    let t = ui.input(|i| i.time) as f32;
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
    (t * 0.9).fract()
}

/// Tiny inline image at [`TINY_ICON`] (24px) — decorative, not a button.
pub fn tiny_image(ui: &mut egui::Ui, icons: &IconSet, name: &str) {
    if let Some(tex) = icons.get(name) {
        ui.add(
            egui::Image::new(tex)
                .fit_to_exact_size(Vec2::splat(TINY_ICON))
                .sense(Sense::hover()),
        );
    }
}

/// Paint a 2×3 grip (drag handle) centered in `rect`.
pub fn paint_drag_grip(ui: &mut egui::Ui, rect: egui::Rect) {
    let color = CHROME_MUTED();
    let r = 1.2_f32;
    let cx = rect.center().x;
    let cy = rect.center().y;
    let dx = 3.0_f32;
    let dy = 3.5_f32;
    for col in [-1.0_f32, 1.0] {
        for row in [-1.0_f32, 0.0, 1.0] {
            ui.painter()
                .circle_filled(egui::pos2(cx + col * dx, cy + row * dy), r, color);
        }
    }
}

/// Estimated width of a full (icon+caption) ribbon group with `n` commands.
pub fn estimate_group_full_w(n_cmds: usize, zoom: f32) -> f32 {
    // Frame pad 4×2 + rail 18 + gap 4 + n×cmd_w + (n−1)×1.
    let n = n_cmds.max(1) as f32;
    let cw = cmd_cell_w(zoom);
    8.0 + SECTION_RAIL_W + 4.0 + n * cw + (n - 1.0) * 1.0
}

/// Estimated width of a collapsed 2-high icon grid with `n` commands.
pub fn estimate_group_compact_w(n_cmds: usize) -> f32 {
    let cols = n_cmds.div_ceil(2).max(1) as f32;
    8.0 + SECTION_RAIL_W + 4.0 + cols * COMPACT_W + (cols - 1.0) * 2.0
}

/// Width reserved for the far-right zoom +/− stack (no section rail).
pub fn estimate_zoom_stack_w() -> f32 {
    ZOOM_STACK_W
}

/// Ribbon separator footprint (spaces + 1px rule).
pub fn estimate_separator_w() -> f32 {
    4.0 + 1.0 + 4.0
}

/// Lay out `n` compact buttons in columns of two inside a **full [`CMD_H`]** band.
///
/// The allocated block is always `CMD_H` tall (same as expanded ribbon groups).
/// Icons sit at the top and bottom of that band — the tinted panel does not shrink.
pub fn ribbon_compact_columns(ui: &mut egui::Ui, n: usize, mut add_btn: impl FnMut(usize, &mut egui::Ui)) {
    let cols = n.div_ceil(2).max(1);
    let gap_x = 2.0;
    let block_w = cols as f32 * COMPACT_W + (cols.saturating_sub(1) as f32) * gap_x;
    // Exact full ribbon body height — matches Profiles/Panels/App when expanded.
    let (block, _) = ui.allocate_exact_size(Vec2::new(block_w, CMD_H), Sense::hover());

    for col in 0..cols {
        let i0 = col * 2;
        let x = block.left() + col as f32 * (COMPACT_W + gap_x);
        // Top row — pinned to the top of the shared band.
        if i0 < n {
            let top = egui::Rect::from_min_size(egui::pos2(x, block.top()), Vec2::new(COMPACT_W, COMPACT_H));
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(top)
                    .layout(egui::Layout::top_down(egui::Align::Center)),
            );
            add_btn(i0, &mut child);
        }
        // Bottom row — pinned to the bottom of the same CMD_H band.
        if i0 + 1 < n {
            let bot = egui::Rect::from_min_size(
                egui::pos2(x, block.bottom() - COMPACT_H),
                Vec2::new(COMPACT_W, COMPACT_H),
            );
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(bot)
                    .layout(egui::Layout::top_down(egui::Align::Center)),
            );
            add_btn(i0 + 1, &mut child);
        }
    }
}

/// Content-sized ribbon group: tinted panel + 90° section label on the left rail.
/// Outer height is always [`RIBBON_ROW_H`] (CMD_H + 3+3 pad) — same as brand / separators.
/// Shrink-wraps width so later groups are not clipped to 0.
pub fn ribbon_group(
    ui: &mut egui::Ui,
    caption: &str,
    tint: Color32,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    // Groups read as quiet cards; the per-group hue survives only as a faint wash
    // so Profiles / Pro / App / Stats stay distinguishable without shouting.
    let t = chrome();
    let fill = crate::ui::theme::blend(crate::ui::theme::card_fill(&t), tint, 40);
    egui::Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, crate::ui::theme::card_stroke(&t)))
        .corner_radius(crate::ui::theme::radius::CARD)
        .inner_margin(egui::Margin::symmetric(4, 3))
        .show(ui, |ui| {
            // Exact body height — no drift from compact vs full content.
            ui.set_min_height(CMD_H);
            ui.set_max_height(CMD_H);
            ui.set_height(CMD_H);
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_height(CMD_H);
                ui.spacing_mut().item_spacing.x = 4.0;
                let rail = Vec2::new(SECTION_RAIL_W, CMD_H);
                let (rail_rect, _) = ui.allocate_exact_size(rail, Sense::hover());
                paint_rotated_section_label(ui, rail_rect, caption);
                ui.spacing_mut().item_spacing.x = 1.0;
                add_contents(ui);
            });
            ui.shrink_width_to_current();
        });
}

/// Paint `caption` rotated −90° (reads upward) centered in `rect`.
fn paint_rotated_section_label(ui: &mut egui::Ui, rect: egui::Rect, caption: &str) {
    let galley = ui.fonts_mut(|f| {
        f.layout_no_wrap(
            caption.to_owned(),
            FontId::proportional(zoomed_font_size(ui, 11.0)),
            CHROME_MUTED(),
        )
    });
    // Pivot near rail center; rotate CCW so text runs bottom→top. Nudge left so
    // the glyph clears the first command cell on hover.
    let pos = egui::pos2(
        rect.center().x + galley.size().y * 0.5 - SECTION_LABEL_NUDGE_X,
        rect.center().y + galley.size().x * 0.5,
    );
    // Faux bold: no bold face is bundled, so paint the same run twice, offset by
    // half a pixel across the strokes, to thicken it.
    for dx in [0.0_f32, 0.5] {
        ui.painter().add(
            TextShape::new(pos + egui::vec2(dx, 0.0), galley.clone(), CHROME_MUTED())
                .with_angle(-FRAC_PI_2),
        );
    }
}

/// 1px vertical rule between groups — same outer height as [`ribbon_group`].
pub fn ribbon_separator(ui: &mut egui::Ui) {
    // Cards already separate groups — keep the footprint, skip the hard 1px rule.
    ui.add_space(4.0);
    let _ = ui.allocate_exact_size(Vec2::new(1.0, RIBBON_ROW_H), Sense::hover());
    ui.add_space(4.0);
}

fn icon_tex_opts() -> egui::TextureOptions {
    egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear))
}

fn to_color_image(img: &RgbaImage) -> egui::ColorImage {
    let size = [img.width() as usize, img.height() as usize];
    egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw())
}

fn upload(ctx: &egui::Context, id: &str, img: &RgbaImage) -> TextureHandle {
    ctx.load_texture(id, to_color_image(img), icon_tex_opts())
}

/// Glyph edge in the texture as a fraction of [`GLYPH_TEX_PX`] — leaves the
/// same optical padding the old PNG artwork had, so call-site sizes still fit.
const GLYPH_FILL: f32 = 0.74;
/// Glyph textures: 96² so 36px ribbon icons stay crisp at 2× scale.
const GLYPH_TEX_PX: u32 = 96;

/// Rasterize one Phosphor glyph into a centered white coverage mask.
fn rasterize_glyph(font: &ab_glyph::FontRef<'_>, glyph: &str) -> Option<RgbaImage> {
    use ab_glyph::{Font, PxScale};
    let ch = glyph.chars().next()?;
    let side = GLYPH_TEX_PX;
    let scale = PxScale::from(side as f32 * GLYPH_FILL / 0.9);
    let g = font
        .glyph_id(ch)
        .with_scale_and_position(scale, ab_glyph::point(0.0, 0.0));
    let outline = font.outline_glyph(g)?;
    let b = outline.px_bounds();
    let ox = ((side as f32 - b.width()) * 0.5).round() as i32;
    let oy = ((side as f32 - b.height()) * 0.5).round() as i32;
    let mut out = RgbaImage::new(side, side);
    outline.draw(|x, y, c| {
        let px = x as i32 + ox;
        let py = y as i32 + oy;
        if px >= 0 && py >= 0 && (px as u32) < side && (py as u32) < side {
            let a = (c.clamp(0.0, 1.0) * 255.0) as u8;
            out.put_pixel(px as u32, py as u32, image::Rgba([255, 255, 255, a]));
        }
    });
    Some(out)
}

/// Mask (white × coverage) → solid `color` × coverage.
fn tint_mask(mask: &RgbaImage, color: Color32) -> RgbaImage {
    let mut out = mask.clone();
    for p in out.pixels_mut() {
        let a = p.0[3];
        *p = image::Rgba([color.r(), color.g(), color.b(), a]);
    }
    out
}

/// Phosphor glyph + tone for each legacy icon name (PNG stays as fallback).
fn glyph_for(name: &str) -> Option<(&'static str, Tone)> {
    use egui_phosphor::regular as ph;
    use Tone::*;
    Some(match name {
        "access_key" => (ph::KEY, Ink),
        "add_blue" => (ph::PLUS_CIRCLE, Accent),
        "alerts" => (ph::BELL, Ink),
        "bookmarks" => (ph::BOOKMARK_SIMPLE, Ink),
        "broker_server" => (ph::HARD_DRIVES, Ink),
        "certificates" => (ph::CERTIFICATE, Ink),
        "clipboard_checklist" => (ph::LIST_CHECKS, Ink),
        "close_red" => (ph::X_CIRCLE, Danger),
        "cloud_broker" => (ph::CLOUD, Ink),
        "color_rules" => (ph::PALETTE, Ink),
        "configuration_sliders" => (ph::SLIDERS_HORIZONTAL, Ink),
        "connect" => (ph::PLUGS_CONNECTED, Ink),
        "connection_status" => (ph::WIFI_HIGH, Ink),
        "dashboard" => (ph::SQUARES_FOUR, Ink),
        "data_table" => (ph::TABLE, Ink),
        "delete" => (ph::TRASH, Ink),
        "delete_red" => (ph::TRASH, Danger),
        "disconnect" => (ph::PLUGS, Ink),
        "event_log" => (ph::SCROLL, Ink),
        "event_logs" => (ph::LIST_BULLETS, Ink),
        "export" => (ph::EXPORT, Ink),
        "export_download" => (ph::DOWNLOAD_SIMPLE, Ink),
        "import" => (ph::TRAY_ARROW_DOWN, Ink),
        "incoming_messages" => (ph::ENVELOPE_SIMPLE_OPEN, Ink),
        "json_payload" => (ph::BRACKETS_CURLY, Ink),
        "last_will_security" => (ph::SHIELD_WARNING, Ink),
        "line_graph" => (ph::CHART_LINE, Ink),
        "message_history" => (ph::CLOCK_COUNTER_CLOCKWISE, Ink),
        "metric_gauge" => (ph::GAUGE, Ink),
        "node_graph" => (ph::GRAPH, Ink),
        "panel_docked" => (ph::SIDEBAR, Ink),
        "panel_undock" => (ph::ARROW_SQUARE_OUT, Ink),
        "pause" => (ph::PAUSE, Ink),
        "play" => (ph::PLAY, Ink),
        "playback" => (ph::PLAY_CIRCLE, Ink),
        "profile" => (ph::USER_CIRCLE, Ink),
        "profile_add" => (ph::USER_PLUS, Ink),
        "profile_duplicate" => (ph::COPY, Ink),
        "profile_edit" => (ph::PENCIL_SIMPLE, Ink),
        "publish_message" => (ph::PAPER_PLANE_TILT, Ink),
        "qos_levels" => (ph::STACK, Ink),
        "reconnect" => (ph::ARROWS_CLOCKWISE, Ink),
        "record" => (ph::RECORD, Ink),
        "record_red" => (ph::RECORD, Danger),
        "refresh" => (ph::ARROW_CLOCKWISE, Ink),
        "retained_message" => (ph::ARCHIVE, Ink),
        "save" => (ph::FLOPPY_DISK, Ink),
        "search" => (ph::MAGNIFYING_GLASS, Ink),
        "server_settings" => (ph::GEAR, Ink),
        "split_view" => (ph::SQUARE_SPLIT_HORIZONTAL, Ink),
        "stethoscope" => (ph::STETHOSCOPE, Ink),
        "sticky_topic" => (ph::PUSH_PIN, Ink),
        "subscribe_topic" => (ph::BELL_SIMPLE_RINGING, Ink),
        "terminal" => (ph::TERMINAL_WINDOW, Ink),
        "tls_security" => (ph::LOCK, Ink),
        "topic_filter" => (ph::FUNNEL, Ink),
        "topic_tags" => (ph::TAG, Ink),
        "topic_tree" => (ph::TREE_STRUCTURE, Ink),
        "topic_wildcards" => (ph::ASTERISK, Ink),
        "traffic" => (ph::PULSE, Ink),
        "unsubscribe_topic" => (ph::BELL_SLASH, Ink),
        "user_credentials" => (ph::IDENTIFICATION_CARD, Ink),
        "zoom_in" => (ph::MAGNIFYING_GLASS_PLUS, Ink),
        "zoom_out" => (ph::MAGNIFYING_GLASS_MINUS, Ink),
        _ => return None,
    })
}

fn load_png(ctx: &egui::Context, id: &str, bytes: &[u8]) -> Option<TextureHandle> {
    let raw = image::load_from_memory(bytes).ok()?.into_rgba8();
    let image = prepare_icon_texture(&raw, ICON_TEX_PX);
    let size = [image.width() as usize, image.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    // LINEAR on a 72px atlas + mipmaps: crisp at ribbon size, clean when used tiny.
    let opts = egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
    Some(ctx.load_texture(id, color, opts))
}

/// Downsample source icon to a square `target` edge without stretching.
/// Integer Triangle halvings while possible (512→256→128→64), then Lanczos3 to `target`.
fn prepare_icon_texture(src: &RgbaImage, target: u32) -> RgbaImage {
    let (w, h) = src.dimensions();
    if w == 0 || h == 0 || target == 0 {
        return src.clone();
    }
    let square = fit_to_square(src);
    let side = square.width();
    if side == target {
        return square;
    }
    if side < target {
        return pad_to_size(&square, target);
    }

    let mut img = square;
    while img.width() >= target * 2 && img.width() % 2 == 0 {
        let next = img.width() / 2;
        img = image::imageops::resize(&img, next, next, FilterType::Triangle);
    }
    if img.width() == target {
        img
    } else {
        image::imageops::resize(&img, target, target, FilterType::Lanczos3)
    }
}

/// Center `src` on a transparent square whose side is max(w, h).
fn fit_to_square(src: &RgbaImage) -> RgbaImage {
    let (w, h) = src.dimensions();
    if w == h {
        return src.clone();
    }
    let side = w.max(h);
    let mut out = RgbaImage::new(side, side);
    let ox = (side - w) / 2;
    let oy = (side - h) / 2;
    for y in 0..h {
        for x in 0..w {
            out.put_pixel(ox + x, oy + y, *src.get_pixel(x, y));
        }
    }
    out
}

fn pad_to_size(src: &RgbaImage, target: u32) -> RgbaImage {
    let (w, h) = src.dimensions();
    if w == target && h == target {
        return src.clone();
    }
    let mut out = RgbaImage::new(target, target);
    let ox = (target.saturating_sub(w)) / 2;
    let oy = (target.saturating_sub(h)) / 2;
    for y in 0..h.min(target) {
        for x in 0..w.min(target) {
            out.put_pixel(ox + x, oy + y, *src.get_pixel(x, y));
        }
    }
    out
}

/// Icons Phosphor has no glyph for: white-on-transparent masks, inked / tinted like glyphs.
const CUSTOM_MASKS: &[(&str, &[u8])] = &[("sparkplug", include_bytes!("../../assets/icons/sparkplug.png"))];

const ICONS: &[(&str, &[u8])] = &[
    ("access_key", include_bytes!("../../assets/icons/access_key.png")),
    ("add_blue", include_bytes!("../../assets/icons/add_blue.png")),
    ("alerts", include_bytes!("../../assets/icons/alerts.png")),
    ("bookmarks", include_bytes!("../../assets/icons/bookmarks.png")),
    ("broker_server", include_bytes!("../../assets/icons/broker_server.png")),
    ("certificates", include_bytes!("../../assets/icons/certificates.png")),
    ("clipboard_checklist", include_bytes!("../../assets/icons/clipboard_checklist.png")),
    ("close_red", include_bytes!("../../assets/icons/close_red.png")),
    ("cloud_broker", include_bytes!("../../assets/icons/cloud_broker.png")),
    ("color_rules", include_bytes!("../../assets/icons/color_rules.png")),
    ("configuration_sliders", include_bytes!("../../assets/icons/configuration_sliders.png")),
    ("connect", include_bytes!("../../assets/icons/connect.png")),
    ("connection_status", include_bytes!("../../assets/icons/connection_status.png")),
    ("dashboard", include_bytes!("../../assets/icons/dashboard.png")),
    ("data_table", include_bytes!("../../assets/icons/data_table.png")),
    ("delete", include_bytes!("../../assets/icons/delete.png")),
    ("delete_red", include_bytes!("../../assets/icons/delete_red.png")),
    ("disconnect", include_bytes!("../../assets/icons/disconnect.png")),
    ("event_log", include_bytes!("../../assets/icons/event_log.png")),
    ("event_logs", include_bytes!("../../assets/icons/event_logs.png")),
    ("export", include_bytes!("../../assets/icons/export.png")),
    ("export_download", include_bytes!("../../assets/icons/export_download.png")),
    ("import", include_bytes!("../../assets/icons/import.png")),
    ("incoming_messages", include_bytes!("../../assets/icons/incoming_messages.png")),
    ("json_payload", include_bytes!("../../assets/icons/json_payload.png")),
    ("last_will_security", include_bytes!("../../assets/icons/last_will_security.png")),
    ("line_graph", include_bytes!("../../assets/icons/line_graph.png")),
    ("message_history", include_bytes!("../../assets/icons/message_history.png")),
    ("metric_gauge", include_bytes!("../../assets/icons/metric_gauge.png")),
    ("node_graph", include_bytes!("../../assets/icons/node_graph.png")),
    ("panel_docked", include_bytes!("../../assets/icons/panel_docked.png")),
    ("panel_undock", include_bytes!("../../assets/icons/panel_undock.png")),
    ("pause", include_bytes!("../../assets/icons/pause.png")),
    ("play", include_bytes!("../../assets/icons/play.png")),
    ("playback", include_bytes!("../../assets/icons/playback.png")),
    ("profile", include_bytes!("../../assets/icons/profile.png")),
    ("profile_add", include_bytes!("../../assets/icons/profile_add.png")),
    ("profile_duplicate", include_bytes!("../../assets/icons/profile_duplicate.png")),
    ("profile_edit", include_bytes!("../../assets/icons/profile_edit.png")),
    ("publish_message", include_bytes!("../../assets/icons/publish_message.png")),
    ("qos_levels", include_bytes!("../../assets/icons/qos_levels.png")),
    ("reconnect", include_bytes!("../../assets/icons/reconnect.png")),
    ("record", include_bytes!("../../assets/icons/record.png")),
    ("record_red", include_bytes!("../../assets/icons/record_red.png")),
    ("refresh", include_bytes!("../../assets/icons/refresh.png")),
    ("retained_message", include_bytes!("../../assets/icons/retained_message.png")),
    ("save", include_bytes!("../../assets/icons/save.png")),
    ("search", include_bytes!("../../assets/icons/search.png")),
    (
        "server_settings",
        include_bytes!("../../assets/icons/server_settings.png"),
    ),
    (
        "split_view",
        include_bytes!("../../assets/icons/split_view.png"),
    ),
    (
        "stethoscope",
        include_bytes!("../../assets/icons/stethoscope.png"),
    ),
    (
        "sticky_topic",
        include_bytes!("../../assets/icons/sticky_topic.png"),
    ),
    (
        "subscribe_topic",
        include_bytes!("../../assets/icons/subscribe_topic.png"),
    ),
    (
        "terminal",
        include_bytes!("../../assets/icons/terminal.png"),
    ),
    (
        "tls_security",
        include_bytes!("../../assets/icons/tls_security.png"),
    ),
    (
        "topic_filter",
        include_bytes!("../../assets/icons/topic_filter.png"),
    ),
    (
        "topic_tags",
        include_bytes!("../../assets/icons/topic_tags.png"),
    ),
    (
        "topic_tree",
        include_bytes!("../../assets/icons/topic_tree.png"),
    ),
    (
        "topic_wildcards",
        include_bytes!("../../assets/icons/topic_wildcards.png"),
    ),
    ("traffic", include_bytes!("../../assets/icons/traffic.png")),
    ("unsubscribe_topic", include_bytes!("../../assets/icons/unsubscribe_topic.png")),
    ("user_credentials", include_bytes!("../../assets/icons/user_credentials.png")),
    ("zoom_in", include_bytes!("../../assets/icons/zoom_in.png")),
    ("zoom_out", include_bytes!("../../assets/icons/zoom_out.png"))
];

/// Primary-role button: accent tint for the one main action on a screen
/// (Publish, Connect). Everything else uses the default secondary look.
pub fn primary_button<'a>(text: impl Into<egui::WidgetText>) -> egui::Button<'a> {
    egui::Button::new(text)
        .fill(CHROME_ACCENT_SOFT())
        .stroke(Stroke::new(1.0_f32, CHROME_ACCENT_BORDER()))
}
