//! The editor's colours (spec THEME-01, THEME-02).
//!
//! GTK can't read CSS custom properties, so text tags and `snapshot_layer`
//! drawing take their colours from here: one light table and one dark table,
//! with values copied from the mockup generator
//! (`design/generator/components.py`, the `.t-light` and `.t-dark` blocks).
//! This is the only place in the app with colour values.
//!
//! The accent-coloured parts (links, wikilinks, the tag pill's tint and
//! text) follow the system accent colour from `AdwStyleManager`.

use super::highlight::Cat;
use burrow_core::markdown::CalloutKind;
use relm4::gtk::gdk::RGBA;

/// Opacity of an unresolved wikilink (R1's `.wl.unres`).
const UNRESOLVED_ALPHA: f32 = 0.62;

const fn rgb(hex: u32) -> RGBA {
    rgba(hex, 1.0)
}

const fn rgba(hex: u32, alpha: f32) -> RGBA {
    RGBA::new(
        ((hex >> 16) & 0xff) as f32 / 255.0,
        ((hex >> 8) & 0xff) as f32 / 255.0,
        (hex & 0xff) as f32 / 255.0,
        alpha,
    )
}

/// Background and title colour of one callout kind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CalloutColors {
    pub bg: RGBA,
    pub fg: RGBA,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    /// Secondary text: struck text, done tasks, quotes, list numbers.
    pub dim: RGBA,
    pub faint: RGBA,
    /// Revealed syntax markers and raw front matter (`--syn`).
    pub syntax: RGBA,
    pub code_bg: RGBA,
    /// Inline code pill (`--pill`).
    pub pill_bg: RGBA,
    pub highlight_bg: RGBA,
    pub quote_bg: RGBA,
    /// Rules and table borders (`--border`).
    pub border: RGBA,
    /// Behind images while loading, and behind placeholders (`--img-bg`).
    pub image_bg: RGBA,
    /// Links and wikilinks, and tag text: the accent as a text colour.
    pub accent_text: RGBA,
    /// Tag pill tint: the accent at low alpha.
    pub tag_bg: RGBA,
    /// The link's chip in a backlink snippet (B4's `mark`, the generator's
    /// `--mark`): the accent at low alpha, under the snippet's own text.
    pub mark_bg: RGBA,
    /// An unresolved wikilink: the accent text dimmed (ED-07, board R1's
    /// `.wl.unres` is the accent at 62% opacity), and its dashed underline.
    pub unresolved: RGBA,
    /// A search match (NAV-05, board C2's `.hit`, the generator's `--hit`):
    /// GNOME's yellow under the text, in the results and in the note.
    pub hit_bg: RGBA,
    /// Find in note's current match (ED-21): GNOME's orange, stronger than
    /// the other matches' yellow.
    pub hit_current_bg: RGBA,
    /// Code token colours, by `Cat::index` (ED-20): the mockups' keyword
    /// (`.k`, the accent) and flag (`.f`) colours, and GNOME palette
    /// colours for the rest.
    tokens: [RGBA; 7],
    /// A misspelled word's underline (ED-22): libadwaita's `@error_color`.
    pub misspelled: RGBA,
    callouts: [CalloutColors; 4],
}

impl Palette {
    /// The palette for a light or dark style. `accent` is
    /// `AdwStyleManager::accent_color_rgba()`, and `accent_text` is the
    /// accent's standalone (text) variant for this style.
    pub fn new(dark: bool, accent: RGBA, accent_text: RGBA) -> Self {
        let tag_alpha = if dark { 0.30 } else { 0.14 };
        let tag_bg = RGBA::new(accent.red(), accent.green(), accent.blue(), tag_alpha);
        let mark_alpha = if dark { 0.38 } else { 0.16 };
        let mark_bg = RGBA::new(accent.red(), accent.green(), accent.blue(), mark_alpha);
        let unresolved = RGBA::new(
            accent_text.red(),
            accent_text.green(),
            accent_text.blue(),
            UNRESOLVED_ALPHA,
        );
        if dark {
            Self {
                dark,
                dim: rgb(0xa2a2a8),
                faint: rgb(0x7c7c82),
                syntax: rgb(0x9a9aa0),
                code_bg: rgba(0xffffff, 0.06),
                pill_bg: rgba(0xffffff, 0.10),
                highlight_bg: rgb(0x625723),
                quote_bg: rgba(0xffffff, 0.05),
                border: rgba(0xffffff, 0.10),
                image_bg: rgb(0x2a2a2e),
                accent_text,
                tag_bg,
                mark_bg,
                unresolved,
                // GNOME's yellow 3 (`@yellow_3`) at 45%.
                hit_bg: rgba(0xf6d32d, 0.45),
                // GNOME's orange 3 (`@orange_3`) at 55%.
                hit_current_bg: rgba(0xff7800, 0.55),
                // Comment, string, number, keyword, type, function, special.
                tokens: [
                    rgb(0x9a9aa0),
                    rgb(0x8ff0a4),
                    rgb(0xffa348),
                    accent_text,
                    rgb(0x93ddc2),
                    rgb(0xdc8add),
                    rgb(0xff8a80),
                ],
                // `@error_color` in the dark style.
                misspelled: rgb(0xff7b63),
                callouts: [
                    CalloutColors {
                        bg: rgba(0x3584e4, 0.17),
                        fg: rgb(0xa8cdf5),
                    },
                    CalloutColors {
                        bg: rgba(0x2ec27e, 0.15),
                        fg: rgb(0x8ff0a4),
                    },
                    CalloutColors {
                        bg: rgba(0xe5a50a, 0.15),
                        fg: rgb(0xf8e45c),
                    },
                    CalloutColors {
                        bg: rgba(0xe01b24, 0.18),
                        fg: rgb(0xff8a80),
                    },
                ],
            }
        } else {
            Self {
                dark,
                dim: rgb(0x62626a),
                faint: rgb(0x8b8b91),
                syntax: rgb(0x77767b),
                code_bg: rgb(0xf0f0f2),
                pill_bg: rgba(0x000006, 0.07),
                highlight_bg: rgb(0xfbef9d),
                quote_bg: rgb(0xf4f4f5),
                border: rgba(0x000006, 0.09),
                image_bg: rgb(0xf4f4f5),
                accent_text,
                tag_bg,
                mark_bg,
                unresolved,
                // GNOME's yellow 2 (`@yellow_2`) at 75%.
                hit_bg: rgba(0xf8e45c, 0.75),
                // GNOME's orange 2 (`@orange_2`) at 85%.
                hit_current_bg: rgba(0xffa348, 0.85),
                tokens: [
                    // GNOME's dark 3 (`@dark_3`): 4.5:1 on the code background.
                    rgb(0x5e5c64),
                    rgb(0x1b6b42),
                    rgb(0xb04200),
                    accent_text,
                    rgb(0x1c7084),
                    // GNOME's purple 4 (`@purple_4`): the mockup's `.f`
                    // (#a347ba) is 4.4:1, under AA.
                    rgb(0x813d9c),
                    rgb(0xa51d2d),
                ],
                // `@error_color` in the light style.
                misspelled: rgb(0xc01c28),
                callouts: [
                    CalloutColors {
                        bg: rgb(0xe6effb),
                        fg: rgb(0x0457ad),
                    },
                    CalloutColors {
                        bg: rgb(0xe0f5e9),
                        fg: rgb(0x1b6b42),
                    },
                    CalloutColors {
                        bg: rgb(0xfdf3d8),
                        fg: rgb(0x7a4d00),
                    },
                    CalloutColors {
                        bg: rgb(0xfce8e8),
                        fg: rgb(0xa51d2d),
                    },
                ],
            }
        }
    }

    /// The colour of code tokens of `cat` (ED-20).
    pub fn token(&self, cat: Cat) -> RGBA {
        self.tokens[cat.index()]
    }

    pub fn callout(&self, kind: CalloutKind) -> CalloutColors {
        self.callouts[match kind {
            CalloutKind::Note => 0,
            CalloutKind::Tip => 1,
            CalloutKind::Warning => 2,
            CalloutKind::Danger => 3,
        }]
    }
}

/// The palette for the current style and accent (needs GTK initialised).
pub fn current() -> Palette {
    let sm = relm4::adw::StyleManager::default();
    let dark = sm.is_dark();
    Palette::new(
        dark,
        sm.accent_color_rgba(),
        sm.accent_color().to_standalone_rgba(dark),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLUE: RGBA = rgb(0x3584e4);
    const BLUE_TEXT: RGBA = rgb(0x0461be);

    #[test]
    fn hex_values_convert_exactly() {
        let c = rgb(0xfdf3d8);
        assert_eq!(
            (c.red(), c.green(), c.blue(), c.alpha()),
            (253.0 / 255.0, 243.0 / 255.0, 216.0 / 255.0, 1.0)
        );
    }

    #[test]
    fn light_values_match_the_mockup_generator() {
        let p = Palette::new(false, BLUE, BLUE_TEXT);
        assert_eq!(p.code_bg, rgb(0xf0f0f2));
        assert_eq!(p.quote_bg, rgb(0xf4f4f5));
        assert_eq!(p.callout(CalloutKind::Warning).bg, rgb(0xfdf3d8));
        assert_eq!(p.callout(CalloutKind::Warning).fg, rgb(0x7a4d00));
        // Sampled from the highlighted word on board R1.
        assert_eq!(p.highlight_bg, rgb(0xfbef9d));
        // C2's search match (`--hit`).
        assert_eq!(p.hit_bg, rgba(0xf8e45c, 0.75));
        assert_eq!(p.hit_current_bg, rgba(0xffa348, 0.85));
        assert_eq!(p.misspelled, rgb(0xc01c28));
    }

    #[test]
    fn dark_values_match_the_mockup_generator() {
        let p = Palette::new(true, BLUE, rgb(0x81d0ff));
        assert_eq!(p.code_bg, rgba(0xffffff, 0.06));
        assert_eq!(p.callout(CalloutKind::Danger).bg, rgba(0xe01b24, 0.18));
        assert_eq!(p.callout(CalloutKind::Tip).fg, rgb(0x8ff0a4));
        // Sampled from the highlighted word on board R2.
        assert_eq!(p.highlight_bg, rgb(0x625723));
        assert_eq!(p.hit_bg, rgba(0xf6d32d, 0.45));
        assert_eq!(p.hit_current_bg, rgba(0xff7800, 0.55));
        assert_eq!(p.misspelled, rgb(0xff7b63));
    }

    #[test]
    fn code_token_colours_follow_the_mockups() {
        let light = Palette::new(false, BLUE, BLUE_TEXT);
        // The generator's `.k` (the accent text); `.f` darkened to `@purple_4`
        // for AA contrast.
        assert_eq!(light.token(Cat::Keyword), BLUE_TEXT);
        assert_eq!(light.token(Cat::Function), rgb(0x813d9c));
        let dark = Palette::new(true, BLUE, rgb(0x81d0ff));
        assert_eq!(dark.token(Cat::Keyword), rgb(0x81d0ff));
        assert_eq!(dark.token(Cat::Function), rgb(0xdc8add));
    }

    /// WCAG contrast ratio of two opaque colours.
    fn contrast(a: RGBA, b: RGBA) -> f32 {
        let lin = |c: f32| {
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let l = |c: RGBA| 0.2126 * lin(c.red()) + 0.7152 * lin(c.green()) + 0.0722 * lin(c.blue());
        let (x, y) = (l(a) + 0.05, l(b) + 0.05);
        x.max(y) / x.min(y)
    }

    #[test]
    fn light_code_tokens_are_readable_on_the_code_background() {
        let p = Palette::new(false, BLUE, BLUE_TEXT);
        for c in crate::editor::highlight::CATS {
            let ratio = contrast(p.token(c), p.code_bg);
            assert!(ratio >= 4.5, "{c:?}: {ratio:.2}:1");
        }
    }

    #[test]
    fn accent_colours_follow_the_accent() {
        let green = rgb(0x3a944a);
        let p = Palette::new(false, green, rgb(0x15772e));
        assert_eq!(p.accent_text, rgb(0x15772e));
        assert_eq!(p.tag_bg, rgba(0x3a944a, 0.14));
        assert_eq!(Palette::new(true, green, green).tag_bg.alpha(), 0.30);
        // B4's link chip (`--mark`).
        assert_eq!(p.mark_bg, rgba(0x3a944a, 0.16));
        assert_eq!(Palette::new(true, green, green).mark_bg.alpha(), 0.38);
    }
}
