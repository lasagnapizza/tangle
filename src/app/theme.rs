//! The brand in the app: its colours, its fonts and egui's style. `BRAND.md`
//! says what each colour is for.

use egui::epaint::text::VariationCoords;
use egui::{Color32, CornerRadius, FontData, FontFamily, FontId, FontTweak, Stroke, TextStyle};
use std::sync::Arc;

// Surfaces, darkest first.
/// Wells and inputs.
pub(super) const DEEP: Color32 = Color32::from_rgb(0x0F, 0x11, 0x23);
/// The canvas.
pub(super) const NIGHT: Color32 = Color32::from_rgb(0x15, 0x17, 0x2B);
/// What floats over the board: pills, menus, dialogs.
pub(super) const PANEL: Color32 = Color32::from_rgb(0x1D, 0x20, 0x40);
/// Card headers.
pub(super) const CARD: Color32 = Color32::from_rgb(0x23, 0x27, 0x4A);
/// A row under the pointer.
pub(super) const HOVER: Color32 = Color32::from_rgb(0x24, 0x28, 0x50);
/// The row that is picked, and buttons.
pub(super) const ROW: Color32 = Color32::from_rgb(0x2A, 0x2E, 0x58);
/// Borders. Decoration only: it is too quiet to find a control by.
pub(super) const EDGE: Color32 = Color32::from_rgb(0x34, 0x39, 0x68);
/// The dotted grid.
pub(super) const DOT: Color32 = Color32::from_rgb(0x2B, 0x2F, 0x58);

// Text and lines.
pub(super) const CHALK: Color32 = Color32::from_rgb(0xF6, 0xF1, 0xE7);
/// Longer text, and labels that are not the one in use.
pub(super) const SOFT: Color32 = Color32::from_rgb(0xD9, 0xD6, 0xEA);
/// Quiet text.
pub(super) const DIM: Color32 = Color32::from_rgb(0xA9, 0xAD, 0xCB);
/// A button that does nothing right now.
pub(super) const FAINT: Color32 = Color32::from_rgb(0x50, 0x55, 0x8C);
/// A thread you are not on, and an outline that has to be found.
pub(super) const LOOSE: Color32 = Color32::from_rgb(0x6F, 0x74, 0xA8);

/// The brand: the thread you are on, focus, the main button.
pub(super) const THREAD: Color32 = Color32::from_rgb(0xFF, 0x5A, 0x4A);
/// Thread, lit: a link that is picked, a card pointed at from the outline.
pub(super) const THREAD_LIT: Color32 = Color32::from_rgb(0xFF, 0x9A, 0x8E);
/// Text that is selected in a field.
const SELECTION: Color32 = Color32::from_rgb(0x7B, 0x38, 0x47);

/// Frozen pages: their border and snowflake.
pub(super) const ICE: Color32 = Color32::from_rgb(0x9B, 0xDC, 0xF5);
/// Delete, with Chalk text.
pub(super) const EMBER: Color32 = Color32::from_rgb(0xC9, 0x2D, 0x42);

/// A page with nothing to show yet, and the words on it.
pub(super) const PAPER: Color32 = Color32::from_rgb(0xF8, 0xF6, 0xEF);
pub(super) const PAPER_INK: Color32 = Color32::from_rgb(0x6E, 0x6D, 0x80);

/// Yarn: the colours a note can have. A note is one of these, solid, with `NOTE_INK` on it.
pub(super) const NOTE_COLORS: [(&str, Color32); 6] = [
    ("Sun", Color32::from_rgb(0xFF, 0xC9, 0x4A)),
    ("Mint", Color32::from_rgb(0x4F, 0xD8, 0xB0)),
    ("Sky", Color32::from_rgb(0x62, 0xB8, 0xFF)),
    ("Pink", Color32::from_rgb(0xFF, 0x8F, 0xC0)),
    ("Lilac", Color32::from_rgb(0xB8, 0xA4, 0xFF)),
    ("Fog", Color32::from_rgb(0xA9, 0xAD, 0xCB)),
];
pub(super) const NOTE_INK: Color32 = NIGHT;

/// Corners: cards, and the panels that float over the canvas.
pub(super) const CARD_RADIUS: f32 = 13.0;
pub(super) const PANEL_RADIUS: f32 = 14.0;

static FREDOKA: &[u8] = include_bytes!("../../assets/fonts/Fredoka.ttf");
static NUNITO: &[u8] = include_bytes!("../../assets/fonts/Nunito.ttf");

/// Small titles and labels: Nunito, heavy.
pub(super) fn strong() -> FontFamily {
    FontFamily::Name("strong".into())
}

/// Headings from 16 pixels up: Fredoka.
pub(super) fn display() -> FontFamily {
    FontFamily::Name("display".into())
}

/// The name, as in the logo: Fredoka, bold.
pub(super) fn wordmark() -> FontFamily {
    FontFamily::Name("wordmark".into())
}

/// `a` tinted toward `b` by `t`.
pub(super) fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// The brand's colours and fonts, set on egui.
pub(super) fn setup_style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.window_stroke = Stroke::new(1.5, EDGE);
    v.extreme_bg_color = DEEP;
    v.faint_bg_color = HOVER;
    v.selection.bg_fill = SELECTION;
    // egui writes a picked item in this colour on the fill above, so it is Chalk, not Thread.
    v.selection.stroke = Stroke::new(1.5, CHALK);
    v.hyperlink_color = THREAD;
    v.text_cursor.stroke = Stroke::new(2.0, THREAD);
    v.window_corner_radius = CornerRadius::same(20);
    v.menu_corner_radius = CornerRadius::same(12);

    let round = CornerRadius::same(10);
    v.widgets.noninteractive.fg_stroke.color = SOFT;
    v.widgets.noninteractive.bg_fill = PANEL;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, EDGE);
    v.widgets.noninteractive.corner_radius = round;
    for (w, fill) in [
        (&mut v.widgets.inactive, ROW),
        (&mut v.widgets.hovered, EDGE),
        (&mut v.widgets.active, mix(EDGE, LOOSE, 0.35)),
        (&mut v.widgets.open, EDGE),
    ] {
        w.weak_bg_fill = fill;
        w.bg_fill = fill;
        w.fg_stroke.color = CHALK;
        w.corner_radius = round;
    }
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, LOOSE);
    v.widgets.active.bg_stroke = Stroke::new(1.0, THREAD);
    ctx.set_visuals(v);

    ctx.global_style_mut(|s| {
        s.spacing.button_padding = egui::vec2(11.0, 5.0);
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.window_margin = egui::Margin::same(16);
        s.spacing.menu_margin = egui::Margin::same(8);
        s.text_styles.insert(TextStyle::Body, FontId::proportional(13.5));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(13.5));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(11.0));
        s.text_styles.insert(TextStyle::Heading, FontId::new(18.0, display()));
    });

    ctx.set_fonts(fonts());
}

/// Fredoka and Nunito ship in the binary, one file each: a weight is a setting
/// on the same file. A system font, when one is found, covers the letters they lack.
fn fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    let weight = |bytes: &'static [u8], wght: f32| {
        Arc::new(FontData::from_static(bytes).tweak(FontTweak { coords: VariationCoords::new([(b"wght", wght)]), ..Default::default() }))
    };
    fonts.font_data.insert("nunito".into(), weight(NUNITO, 600.0));
    fonts.font_data.insert("nunito-heavy".into(), weight(NUNITO, 800.0));
    fonts.font_data.insert("fredoka".into(), weight(FREDOKA, 600.0));
    fonts.font_data.insert("fredoka-bold".into(), weight(FREDOKA, 700.0));

    let system = [
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "C:\\Windows\\Fonts\\segoeui.ttf",
    ]
    .iter()
    .find_map(|p| std::fs::read(p).ok());
    let mut rest = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if let Some(data) = system {
        fonts.font_data.insert("system".into(), Arc::new(FontData::from_owned(data)));
        rest.insert(0, "system".into());
    }
    let family = |first: &[&str]| first.iter().map(|n| n.to_string()).chain(rest.iter().cloned()).collect::<Vec<_>>();
    fonts.families.insert(FontFamily::Proportional, family(&["nunito"]));
    fonts.families.insert(strong(), family(&["nunito-heavy"]));
    fonts.families.insert(display(), family(&["fredoka", "nunito-heavy"]));
    fonts.families.insert(wordmark(), family(&["fredoka-bold", "nunito-heavy"]));
    fonts
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How well `a` reads on `b`, as WCAG measures it: 4.5 and up is fine for text.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let light = |c: Color32| {
            let f = |v: u8| {
                let v = v as f32 / 255.0;
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
        };
        let (hi, lo) = (light(a).max(light(b)), light(a).min(light(b)));
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn text_reads_on_every_surface() {
        for surface in [DEEP, NIGHT, PANEL, CARD, HOVER, ROW] {
            for text in [CHALK, SOFT, DIM] {
                assert!(contrast(text, surface) >= 4.5, "{text:?} on {surface:?}: {}", contrast(text, surface));
            }
        }
    }

    #[test]
    fn a_note_reads_in_every_colour() {
        for (name, color) in NOTE_COLORS {
            assert!(contrast(NOTE_INK, color) >= 4.5, "{name}: {}", contrast(NOTE_INK, color));
        }
    }

    #[test]
    fn buttons_read() {
        assert!(contrast(NIGHT, THREAD) >= 4.5);
        assert!(contrast(CHALK, EMBER) >= 4.5);
        assert!(contrast(PAPER_INK, PAPER) >= 4.5);
        assert!(contrast(CHALK, SELECTION) >= 4.5);
    }

    /// What has to be found by its outline or its line alone is at least 3 to 1 on the canvas.
    #[test]
    fn threads_and_outlines_show_on_the_canvas() {
        for line in [LOOSE, THREAD, THREAD_LIT, ICE] {
            for surface in [NIGHT, PANEL] {
                assert!(contrast(line, surface) >= 3.0, "{line:?} on {surface:?}: {}", contrast(line, surface));
            }
        }
    }

    /// egui writes a picked item (a search engine in Settings) in the selection's
    /// stroke colour on the selection's fill.
    #[test]
    fn a_picked_item_reads_on_its_highlight() {
        let ctx = egui::Context::default();
        setup_style(&ctx);
        let v = ctx.global_style().visuals.clone();
        assert!(contrast(v.selection.stroke.color, v.selection.bg_fill) >= 4.5, "{}", contrast(v.selection.stroke.color, v.selection.bg_fill));
    }

    #[test]
    fn every_weight_is_a_setting_on_a_shipped_font() {
        let f = fonts();
        for (family, first) in [(FontFamily::Proportional, "nunito"), (strong(), "nunito-heavy"), (display(), "fredoka"), (wordmark(), "fredoka-bold")] {
            assert_eq!(f.families[&family][0], first);
            assert!(f.font_data.contains_key(first));
        }
        for bytes in [FREDOKA, NUNITO] {
            let axes = FontData::from_static(bytes).variation_axes();
            assert!(axes.iter().any(|a| a.tag.to_be_bytes() == *b"wght" && a.range.min <= 600.0 && a.range.max >= 700.0), "{axes:?}");
        }
    }
}
