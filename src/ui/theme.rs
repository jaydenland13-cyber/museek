//! Colours and shapes derived from the settings (the Rust version of the C# ApplyTheme).
use crate::settings::Settings;
use crate::util;
use eframe::egui::Color32;

#[derive(Clone)]
pub struct Theme {
    pub panel: Color32,
    pub title_bar: Color32,
    pub footer: Color32,
    pub card: Color32,
    pub card_border: Color32,
    pub fg: Color32,
    pub fg_dim: Color32,
    pub fg_faint: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub cyan: Color32,
    pub pink: Color32,
    pub light: bool,
    pub hc: bool,
    pub radius: f32,
    pub card_radius: f32,
    pub control_radius: f32,
    pub border_w: f32,
    pub border: Color32,
    pub play_style: String,
    pub dot_mono: bool,
    pub progress_h: f32,
    pub progress_round: bool,
    pub glow: bool,
    pub compact: bool,
    pub reduce_motion: bool,
    pub accent_rgb: [u8; 3],
}

fn rgba(c: [u8; 3], a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], a)
}

fn blend(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2])]
}

impl Theme {
    pub fn from(s: &Settings) -> Theme {
        let hc = s.high_contrast;
        let light = s.is_light() && !hc;
        let accent = if hc { [0xFF, 0xD4, 0x00] } else { util::parse_hex(&s.accent_color).unwrap_or([0x8B, 0x5C, 0xF6]) };
        let default_bg = if light { [0xF8, 0xFA, 0xFC] } else { [0x0F, 0x17, 0x2A] };
        let base = if hc { [0, 0, 0] } else { s.bg_color_override.as_deref().and_then(util::parse_hex).unwrap_or(default_bg) };
        let default_fg = if light { [0x0F, 0x17, 0x2A] } else { [0xF8, 0xFA, 0xFC] };
        let fg = if hc { [255, 255, 255] } else { s.text_color_override.as_deref().and_then(util::parse_hex).unwrap_or(default_fg) };
        let alpha = if hc { 1.0 } else { s.overlay_opacity.clamp(0.2, 1.0) };

        let mut t = Theme {
            panel: rgba(base, (alpha * 255.0) as u8),
            title_bar: if light { rgba([0, 0, 0], 0x14) } else { rgba(base, 0x66) },
            footer: if light { rgba([0, 0, 0], 0x1A) } else { rgba(base, 0xB3) },
            card: if light { rgba([0, 0, 0], 0x0A) } else { rgba([255, 255, 255], 0x0D) },
            card_border: if light { rgba([0, 0, 0], 0x1A) } else { rgba([255, 255, 255], 0x14) },
            fg: rgba(fg, 255),
            fg_dim: rgba(blend(fg, base, 0.20), 255),
            fg_faint: rgba(blend(fg, base, 0.42), 255),
            accent: rgba(accent, 255),
            accent_soft: rgba(accent, 0x33),
            cyan: Color32::from_rgb(0x06, 0xB6, 0xD4),
            pink: Color32::from_rgb(0xEC, 0x48, 0x99),
            light,
            hc,
            radius: s.corner_radius.max(0) as f32,
            card_radius: s.card_radius.max(0) as f32,
            control_radius: s.control_radius.max(0) as f32,
            border_w: (s.border_width.max(if hc { 2 } else { 0 })) as f32,
            border: if hc {
                Color32::WHITE
            } else if s.border_accent {
                rgba(accent, 0xCC)
            } else if light {
                rgba([0, 0, 0], 0x26)
            } else {
                rgba([255, 255, 255], 0x2E)
            },
            play_style: if hc { "solid".into() } else { s.play_style.clone() },
            dot_mono: s.dot_style == "mono" && !hc,
            progress_h: s.progress_bar_height.clamp(3, 14) as f32,
            progress_round: s.progress_round,
            glow: s.ambient_glow && !hc,
            compact: s.density == "compact",
            reduce_motion: s.reduce_motion,
            accent_rgb: accent,
        };
        if hc {
            t.card = rgba([255, 255, 255], 0x26);
            t.card_border = rgba([255, 255, 255], 0xAA);
            t.fg_dim = Color32::from_rgb(0xF2, 0xF2, 0xF2);
            t.fg_faint = Color32::from_rgb(0xD9, 0xD9, 0xD9);
            t.title_bar = Color32::from_rgb(0x10, 0x10, 0x10);
            t.footer = Color32::from_rgb(0x10, 0x10, 0x10);
        }
        t
    }

    /// Black or white, whichever is readable on the accent colour.
    pub fn on_accent(&self) -> Color32 {
        let [r, g, b] = self.accent_rgb;
        if (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32) / 255.0 > 0.62 { Color32::BLACK } else { Color32::WHITE }
    }
}
