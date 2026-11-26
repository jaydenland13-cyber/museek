//! Eight complete visual styles (same presets as the C# version).
use crate::settings::Settings;

pub struct Look {
    pub key: &'static str,
    pub name: &'static str,
    pub blurb: &'static str,
    pub theme: &'static str,
    pub bg: &'static str,
    pub accent: &'static str,
    pub opacity: f32,
    pub radius: i32,
    pub card_radius: i32,
    pub control_radius: i32,
    pub border: i32,
    pub border_accent: bool,
    pub progress: i32,
    pub progress_round: bool,
    pub play_style: &'static str, // gradient | solid | square | outline | ghost
    pub dots: &'static str,       // color | mono
    pub glow: bool,
    pub density: &'static str,    // comfortable | compact
}

macro_rules! look {
    ($key:expr, $name:expr, $blurb:expr, $theme:expr, $bg:expr, $acc:expr, $op:expr, $r:expr, $cr:expr, $ctl:expr, $b:expr, $ba:expr, $p:expr, $pr:expr, $ps:expr, $d:expr, $g:expr, $den:expr) => {
        Look { key: $key, name: $name, blurb: $blurb, theme: $theme, bg: $bg, accent: $acc, opacity: $op, radius: $r, card_radius: $cr,
               control_radius: $ctl, border: $b, border_accent: $ba, progress: $p, progress_round: $pr, play_style: $ps, dots: $d, glow: $g, density: $den }
    };
}

pub static ALL: [Look; 8] = [
    look!("aurora",   "Aurora",       "Deep glass with a purple glow", "dark",  "#0F172A", "#8B5CF6", 0.88, 24, 12, 12, 1, false, 8, true,  "gradient", "color", true,  "comfortable"),
    look!("midnight", "Midnight Pro", "Flat, sharp and quiet",         "dark",  "#0B0B0F", "#3B82F6", 0.96, 12,  8,  8, 1, false, 4, false, "solid",    "mono",  false, "compact"),
    look!("frost",    "Frost",        "Bright, clean and airy",        "light", "#F8FAFC", "#2563EB", 0.92, 20, 14, 12, 1, false, 6, true,  "solid",    "color", false, "comfortable"),
    look!("neon",     "Neon",         "Black glass, glowing edge",     "dark",  "#07040F", "#22D3EE", 0.94, 16, 10, 10, 2, true,  6, true,  "outline",  "color", true,  "comfortable"),
    look!("ember",    "Ember",        "Warm sunset tones",             "dark",  "#1C0F13", "#F97316", 0.90, 22, 12, 12, 1, false, 8, true,  "gradient", "color", true,  "comfortable"),
    look!("emerald",  "Emerald",      "Calm and natural",              "dark",  "#04140F", "#10B981", 0.90, 18, 12, 12, 1, false, 6, true,  "solid",    "color", true,  "comfortable"),
    look!("mono",     "Mono",         "Grayscale and understated",     "dark",  "#111111", "#E5E7EB", 0.95, 10,  6,  6, 1, false, 3, false, "ghost",    "mono",  false, "compact"),
    look!("crystal",  "Crystal",      "See-through frosted glass",     "dark",  "#0F172A", "#A78BFA", 0.45, 28, 16, 14, 1, false, 6, true,  "square",   "color", true,  "comfortable"),
];

pub fn find(key: &str) -> &'static Look {
    ALL.iter().find(|l| l.key == key).unwrap_or(&ALL[0])
}

/// Writes a look into the settings. Everything stays individually adjustable afterwards.
pub fn apply(s: &mut Settings, l: &Look) {
    s.look = l.key.into();
    s.theme_mode = l.theme.into();
    s.bg_color_override = Some(l.bg.into());
    s.text_color_override = None;
    s.accent_color = l.accent.into();
    s.overlay_opacity = l.opacity;
    s.corner_radius = l.radius;
    s.card_radius = l.card_radius;
    s.control_radius = l.control_radius;
    s.border_width = l.border;
    s.border_accent = l.border_accent;
    s.progress_bar_height = l.progress;
    s.progress_round = l.progress_round;
    s.play_style = l.play_style.into();
    s.dot_style = l.dots.into();
    s.ambient_glow = l.glow;
    s.density = l.density.into();
}

/// Everything a look changes, so "Undo" can put it back.
#[derive(Clone)]
pub struct Snapshot {
    look: String, theme: String, bg: Option<String>, text: Option<String>, accent: String, opacity: f32,
    radius: i32, card: i32, control: i32, border: i32, border_accent: bool, progress: i32, round: bool,
    play: String, dots: String, glow: bool, density: String,
}

impl Snapshot {
    pub fn capture(s: &Settings) -> Self {
        Self {
            look: s.look.clone(), theme: s.theme_mode.clone(), bg: s.bg_color_override.clone(), text: s.text_color_override.clone(),
            accent: s.accent_color.clone(), opacity: s.overlay_opacity, radius: s.corner_radius, card: s.card_radius,
            control: s.control_radius, border: s.border_width, border_accent: s.border_accent, progress: s.progress_bar_height,
            round: s.progress_round, play: s.play_style.clone(), dots: s.dot_style.clone(), glow: s.ambient_glow, density: s.density.clone(),
        }
    }

    pub fn restore(self, s: &mut Settings) {
        s.look = self.look; s.theme_mode = self.theme; s.bg_color_override = self.bg; s.text_color_override = self.text;
        s.accent_color = self.accent; s.overlay_opacity = self.opacity; s.corner_radius = self.radius; s.card_radius = self.card;
        s.control_radius = self.control; s.border_width = self.border; s.border_accent = self.border_accent;
        s.progress_bar_height = self.progress; s.progress_round = self.round; s.play_style = self.play; s.dot_style = self.dots;
        s.ambient_glow = self.glow; s.density = self.density;
    }
}
