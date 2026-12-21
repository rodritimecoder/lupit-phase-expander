//! Studio-dark tokens with an Ableton-inspired flat layout.
//!
//! Graphite device frame, deep recessed display, cyan/blue transfer curve, amber/orange
//! gain-reduction & active threshold indicators, and green level meters. Values are checked
//! for text contrast in the tests below.

use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId};
use std::sync::{Arc, LazyLock};

// ── surfaces ──────────────────────────────────────────────────────────────────────────
pub const CANVAS: Color32 = Color32::from_rgb(0x09, 0x0b, 0x0e);
pub const INK_900: Color32 = Color32::from_rgb(0x13, 0x16, 0x1b); // device frame / bezel
pub const INK_950: Color32 = Color32::from_rgb(0x0a, 0x0d, 0x12); // deep recessed display
pub const INK_800: Color32 = Color32::from_rgb(0x1d, 0x21, 0x29); // header / button fill
pub const INK_700: Color32 = Color32::from_rgb(0x23, 0x28, 0x32); // meter well / knob track
pub const INK_600: Color32 = Color32::from_rgb(0x2a, 0x30, 0x3b); // rules / display frame
pub const INK_500: Color32 = Color32::from_rgb(0x3a, 0x42, 0x50); // subtle ticks / 1:1 line
pub const RULE: Color32 = INK_600;
pub const DISPLAY_GRID: Color32 = Color32::from_rgb(0x18, 0x1e, 0x27);
pub const DISPLAY_GRID_MAJ: Color32 = Color32::from_rgb(0x22, 0x2a, 0x36);

// ── text ──────────────────────────────────────────────────────────────────────────────
pub const TEXT: Color32 = Color32::from_rgb(0xf2, 0xf5, 0xf9);
pub const TEXT_2: Color32 = Color32::from_rgb(0xbc, 0xc6, 0xd4);
pub const DIM: Color32 = Color32::from_rgb(0x93, 0x9f, 0xb0);
pub const MUTED: Color32 = Color32::from_rgb(0x88, 0x94, 0xa5);

// ── signal accents ────────────────────────────────────────────────────────────────────
pub const GREEN: Color32 = Color32::from_rgb(0x52, 0xe5, 0x8f); // level meters & active LED
pub const GREEN_DIM: Color32 = Color32::from_rgb(0x36, 0xa8, 0x6e);
pub const GREEN_DEEP: Color32 = Color32::from_rgb(0x10, 0x33, 0x20);
pub const BLUE: Color32 = Color32::from_rgb(0x63, 0xc7, 0xf5); // Ableton-style cyan/blue curve
pub const BLUE_DIM: Color32 = Color32::from_rgb(0x2b, 0x62, 0x82);
pub const AMBER: Color32 = Color32::from_rgb(0xff, 0xa7, 0x3b); // Ableton GR bar & live ball
pub const AMBER_DIM: Color32 = Color32::from_rgb(0x8a, 0x58, 0x1c);
pub const KNOB: Color32 = Color32::from_rgb(0xd9, 0xe0, 0xe9);
pub const KNOB_DOT: Color32 = Color32::from_rgb(0x7b, 0x87, 0x97);

// ── type ──────────────────────────────────────────────────────────────────────────────
pub const FS_XS: f32 = 10.0;
pub const FS_SM: f32 = 11.0;
pub const FS_MD: f32 = 12.0;
pub const FS_LG: f32 = 14.0;
pub const FS_XL: f32 = 23.0;

// ── geometry ──────────────────────────────────────────────────────────────────────────
pub const R_WIN: f32 = 6.0;
pub const R_SM: f32 = 4.0;
pub const R_TRACK: f32 = 2.0;

static BOLD: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name("fantasque-bold".into()));

pub fn sans(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, BOLD.clone())
}

/// Embeds the mono family used for values and labels; called from `NiceEguiApp::build`.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "fantasque".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/FantasqueSansMNerdFontMono-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "fantasque-bold".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/FantasqueSansMNerdFontMono-Bold.ttf"
        ))),
    );
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .insert(0, "fantasque".to_owned());
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "fantasque".to_owned());
    fonts
        .families
        .insert((*BOLD).clone(), vec!["fantasque-bold".to_owned()]);
    ctx.set_fonts(fonts);
}

/// WCAG 2.x relative luminance.
pub fn luminance(c: Color32) -> f32 {
    fn channel(v: u8) -> f32 {
        let v = v as f32 / 255.0;
        if v <= 0.039_28 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
}

/// Contrast ratio between two opaque colours, 1.0..=21.0.
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_tokens_clear_the_4_5_floor_on_the_window() {
        let pairs = [
            ("text", TEXT, 16.0),
            ("text-2", TEXT_2, 10.0),
            ("dim", DIM, 6.0),
            ("muted", MUTED, 5.0),
            ("green", GREEN, 10.0),
            ("blue", BLUE, 7.0),
        ];
        for (name, fg, floor) in pairs {
            let got = contrast(fg, INK_900);
            assert!(got >= floor, "{name} contrast {got:.2} is below {floor:.1}");
            assert!(got >= 4.5, "{name} contrast {got:.2} is below 4.5:1");
        }
    }

    #[test]
    fn dimmed_green_is_visible_on_ink() {
        assert!(contrast(GREEN_DIM, INK_900) >= 4.5);
        assert!(contrast(KNOB, INK_900) >= 7.0);
    }
}
