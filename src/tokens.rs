//! The `glitch-console` design pack, as code.
//!
//! Every value here is sampled 1-to-1 from
//! `~/src/my-agent-skills/multimodal/design-pack/looks/glitch-console/tokens.css`. Nothing in
//! the editor may invent a colour, a type size, a radius or an easing; if a value is missing,
//! it belongs in this file first.
//!
//! The pack's rule that shapes this plugin most: a terminal has six primitives (window, line,
//! chip, rule, meter, sprite) and **no slider**. The two floors are therefore stepped cell
//! ladders with a big mono readout, not rotary knobs.

use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId};
use std::sync::{Arc, LazyLock};

// ── ink: sampled dark terminal surfaces ────────────────────────────────────────────────
pub const INK_950: Color32 = Color32::from_rgb(0x0a, 0x0b, 0x10);
pub const INK_900: Color32 = Color32::from_rgb(0x0e, 0x11, 0x18);
pub const INK_800: Color32 = Color32::from_rgb(0x12, 0x13, 0x1c);
pub const INK_700: Color32 = Color32::from_rgb(0x18, 0x1a, 0x26);
pub const INK_600: Color32 = Color32::from_rgb(0x22, 0x24, 0x33);
pub const INK_500: Color32 = Color32::from_rgb(0x2b, 0x2e, 0x40);
pub const RULE: Color32 = Color32::from_rgb(0x3a, 0x3b, 0x48);

// ── paper: cream chrome ───────────────────────────────────────────────────────────────
pub const PAPER: Color32 = Color32::from_rgb(0xfe, 0xf2, 0xda);
pub const PAPER_2: Color32 = Color32::from_rgb(0xf3, 0xe4, 0xc3);

// ── text ──────────────────────────────────────────────────────────────────────────────
pub const TEXT: Color32 = Color32::from_rgb(0xe5, 0xe4, 0xeb);
pub const TEXT_2: Color32 = Color32::from_rgb(0xb4, 0xb4, 0xc0);
pub const DIM: Color32 = Color32::from_rgb(0x8c, 0x8c, 0x98);

// ── accents ───────────────────────────────────────────────────────────────────────────
pub const CORAL: Color32 = Color32::from_rgb(0xe1, 0x7c, 0x51);
pub const BLUE: Color32 = Color32::from_rgb(0x62, 0xa5, 0xea);
pub const PINK: Color32 = Color32::from_rgb(0xdd, 0x6b, 0x95);
pub const MINT: Color32 = Color32::from_rgb(0x6f, 0xcb, 0xbf);
pub const YELLOW: Color32 = Color32::from_rgb(0xf2, 0xc9, 0x4c);
pub const VIOLET: Color32 = Color32::from_rgb(0x78, 0x48, 0xf6);
pub const DOT_PINK: Color32 = Color32::from_rgb(0xfb, 0x42, 0x74);
pub const DOT_YELLOW: Color32 = Color32::from_rgb(0xf6, 0xd3, 0x54);
pub const DOT_MINT: Color32 = Color32::from_rgb(0x6f, 0xcb, 0xbf);

// ── type: FantasqueSansM Nerd Font Mono, 10px floor ───────────────────────────────────
pub const FS_2XS: f32 = 10.0;
pub const FS_XS: f32 = 12.0;
pub const FS_SM: f32 = 14.0;
pub const FS_MD: f32 = 16.0;
pub const FS_LG: f32 = 18.0;
pub const FS_XL: f32 = 22.0;

// ── space: a 4px ladder ───────────────────────────────────────────────────────────────
pub const S_1: f32 = 2.0;
pub const S_2: f32 = 4.0;
pub const S_3: f32 = 6.0;
pub const S_4: f32 = 8.0;
pub const S_5: f32 = 12.0;
pub const S_6: f32 = 16.0;
pub const S_7: f32 = 24.0;

// ── geometry: pixel art has square corners ────────────────────────────────────────────
pub const R_0: f32 = 0.0;
pub const B_1: f32 = 1.0;
pub const B_2: f32 = 2.0;
pub const SHADOW: f32 = 8.0;

// ── motion: stepped at 30 fps, never eased ────────────────────────────────────────────
pub const SNAP_MS: u64 = 33;

static BOLD: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name("fantasque-bold".into()));

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, BOLD.clone())
}

/// Embeds the two TTFs the look ships with so the plugin renders the same on a machine that
/// has no Fantasque installed. Called from `NiceEguiApp::build`.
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

    /// The measured pairs in the pack's style sheet. If a token drifts, this fails.
    #[test]
    fn measured_contrast_pairs_hold() {
        let pairs = [
            ("on-accent on paper", INK_800, PAPER, 16.67),
            ("text on ink-800", TEXT, INK_800, 14.64),
            ("yellow on ink-800", YELLOW, INK_800, 11.65),
            ("mint on ink-800", MINT, INK_800, 9.66),
            ("blue on ink-800", BLUE, INK_800, 7.12),
            ("coral on ink-800", CORAL, INK_800, 6.34),
            ("pink on ink-800", PINK, INK_800, 5.82),
            ("dim on ink-700", DIM, INK_700, 5.20),
        ];
        for (name, fg, bg, expected) in pairs {
            let got = contrast(fg, bg);
            assert!(
                (got - expected).abs() < 0.02,
                "{name}: expected {expected}, measured {got}"
            );
            assert!(got >= 4.5, "{name} is below the 4.5:1 body-text floor");
        }
    }

    /// The pack explicitly forbids coral on paper. Keep the trap covered.
    #[test]
    fn coral_on_paper_is_rejected() {
        assert!(contrast(CORAL, PAPER) < 3.0);
    }

    #[test]
    fn every_glyph_colour_is_legible_on_the_screen() {
        for (name, c) in [
            ("text", TEXT),
            ("text-2", TEXT_2),
            ("dim", DIM),
            ("coral", CORAL),
            ("blue", BLUE),
            ("mint", MINT),
            ("yellow", YELLOW),
            ("pink", PINK),
        ] {
            assert!(
                contrast(c, INK_800) >= 4.5,
                "{name} on the screen body is {:.2}:1",
                contrast(c, INK_800)
            );
        }
    }
}
