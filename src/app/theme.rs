//! The colours in use, and following the system's light or dark appearance.

use super::Portreeve;
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

/// Colours for everything Portreeve draws itself.
#[derive(Clone, Copy)]
pub struct Pal {
    pub bg: Hsla,
    pub side: Hsla,
    pub card: Hsla,
    pub hover: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub faint: Hsla,
    pub accent: Hsla,
    pub accent_soft: Hsla,
    pub green: Hsla,
    pub red: Hsla,
    pub amber: Hsla,
    pub blue: Hsla,
    /// Corner radius of cards.
    pub radius: f32,
    pub glass: bool,
}

fn hex(v: u32) -> Hsla {
    rgb(v).into()
}

impl Pal {
    /// `glass` is the window's transparency, 0.0–1.0, or `None` for solid.
    pub(super) fn new(dark: bool, accent: u32, glass: Option<f32>) -> Self {
        let mut pal = Self::solid(dark, accent);
        if let Some(strength) = glass {
            // The window tint is the only layer that hides the desktop; everything
            // else is a faint pane on top of it.
            let tint = 1.0 - strength.clamp(0.0, 1.0) * 0.9;
            // Surfaces become tinted panes over the blurred desktop: a see-through
            // base, lighter panes on top, and bright hairline edges.
            let white: Hsla = hex(0xffffff);
            let black: Hsla = hex(0x000000);
            if dark {
                pal.bg = hex(0x0c0c12).opacity(tint);
                pal.side = black.opacity(0.18);
                pal.card = white.opacity(0.06);
                pal.hover = white.opacity(0.10);
                pal.border = white.opacity(0.14);
            } else {
                pal.bg = hex(0xf4f4f8).opacity(tint);
                pal.side = white.opacity(0.18);
                pal.card = white.opacity(0.45);
                pal.hover = white.opacity(0.55);
                pal.border = white.opacity(0.7);
            }
            pal.accent_soft = pal.accent.opacity(if dark { 0.26 } else { 0.18 });
            pal.radius = 18.;
            pal.glass = true;
        }
        pal
    }

    fn solid(dark: bool, accent: u32) -> Self {
        let accent = hex(accent);
        if dark {
            Pal {
                bg: hex(0x0a0a0d),
                side: hex(0x0e0e12),
                card: hex(0x131318),
                hover: hex(0x1c1c23),
                border: hex(0x23232c),
                text: hex(0xededf1),
                muted: hex(0x9494a3),
                faint: hex(0x5f5f6e),
                accent,
                accent_soft: accent.opacity(0.16),
                green: hex(0x34d399),
                red: hex(0xf87171),
                amber: hex(0xfbbf24),
                blue: hex(0x60a5fa),
                radius: 12.,
                glass: false,
            }
        } else {
            Pal {
                bg: hex(0xf6f6f8),
                side: hex(0xefeff3),
                card: hex(0xffffff),
                hover: hex(0xeaeaf0),
                border: hex(0xdfdfe6),
                text: hex(0x17171c),
                muted: hex(0x62626f),
                faint: hex(0x9a9aa8),
                accent,
                accent_soft: accent.opacity(0.12),
                green: hex(0x059669),
                red: hex(0xdc2626),
                amber: hex(0xd97706),
                blue: hex(0x2563eb),
                radius: 12.,
                glass: false,
            }
        }
    }
}

impl Portreeve {
    pub fn apply_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dark = match self.cfg.appearance.theme.to_lowercase().as_str() {
            "light" => false,
            "system" => matches!(
                window.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
            _ => true,
        };
        let glass = self.cfg.appearance.glass;
        let strength = self.cfg.appearance.glass_strength.min(100) as f32 / 100.0;
        let pal = Pal::new(dark, self.cfg.accent_rgb(), glass.then_some(strength));
        window.set_background_appearance(if glass {
            WindowBackgroundAppearance::Blurred
        } else {
            WindowBackgroundAppearance::Opaque
        });
        // Dialogs, menus and tooltips stay solid so their text is always readable.
        let solid = Pal::solid(dark, self.cfg.accent_rgb());
        self.pal = pal;
        let mode = if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        Theme::change(mode, None, cx);
        let lift = |c: Hsla, by: f32| Hsla {
            l: (c.l + by).clamp(0.0, 1.0),
            ..c
        };
        let mono = self.cfg.appearance.mono_font.clone();
        Theme::update(cx, |t| {
            t.background = pal.bg;
            t.foreground = pal.text;
            t.border = pal.border;
            t.input = pal.border;
            t.muted = pal.hover;
            t.muted_foreground = pal.muted;
            // Nearly solid even in glass mode: a hint of the backdrop, never at the text's expense.
            t.popover = solid.card.opacity(if glass { 0.93 } else { 1.0 });
            t.popover_foreground = pal.text;
            t.secondary = pal.hover;
            t.secondary_hover = lift(pal.hover, if dark { 0.04 } else { -0.04 });
            t.secondary_active = lift(pal.hover, if dark { 0.07 } else { -0.07 });
            t.secondary_foreground = pal.text;
            t.primary = pal.accent;
            t.primary_hover = lift(pal.accent, 0.05);
            t.primary_active = lift(pal.accent, -0.05);
            t.primary_foreground = hex(0xffffff);
            t.button_primary = pal.accent;
            t.button_primary_hover = lift(pal.accent, 0.05);
            t.button_primary_active = lift(pal.accent, -0.05);
            t.button_primary_foreground = hex(0xffffff);
            t.ring = pal.accent;
            t.switch = pal.border;
            t.radius = px(if glass { 10. } else { 8. });
            t.radius_lg = px(pal.radius);
            if !mono.trim().is_empty() {
                t.mono_font_family = mono.into();
            }
        });
        cx.notify();
    }
}
