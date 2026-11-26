//! Cover art: decode, shrink for the UI, and pick a vivid colour for the ambient glow.
use crate::model::ArtImage;
use eframe::egui;
use std::sync::Arc;

pub fn decode(bytes: &[u8]) -> Option<ArtImage> {
    let img = image::load_from_memory(bytes).ok()?;
    let small = img.resize_to_fill(168, 168, image::imageops::FilterType::Triangle).to_rgba8();
    let (w, h) = small.dimensions();
    let glow = dominant_colour(small.as_raw());
    let image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], small.as_raw());
    Some(ArtImage { image: Arc::new(image), glow })
}

/// Saturation-weighted average of a sparse sample, then boosted so dull covers still give a visible glow.
fn dominant_colour(rgba: &[u8]) -> [u8; 3] {
    let (mut rs, mut gs, mut bs, mut ws) = (0f64, 0f64, 0f64, 0f64);
    for px in rgba.chunks_exact(4).step_by(7) {
        let (r, g, b) = (px[0] as f64, px[1] as f64, px[2] as f64);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let weight = 0.1 + if max == 0.0 { 0.0 } else { (max - min) / max };
        rs += r * weight;
        gs += g * weight;
        bs += b * weight;
        ws += weight;
    }
    if ws <= 0.0 {
        return [0x8B, 0x5C, 0xF6];
    }
    vivid((rs / ws) as u8, (gs / ws) as u8, (bs / ws) as u8)
}

fn vivid(r8: u8, g8: u8, b8: u8) -> [u8; 3] {
    let (r, g, b) = (r8 as f64 / 255.0, g8 as f64 / 255.0, b8 as f64 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let mut h = 0.0;
    if d > 0.0 {
        h = if max == r { ((g - b) / d) % 6.0 } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
        h *= 60.0;
        if h < 0.0 {
            h += 360.0;
        }
    }
    let s = (if max == 0.0 { 0.0 } else { d / max }).max(0.55);
    let v = max.max(0.75);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r1, g1, b1) = match (h / 60.0) as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [((r1 + m) * 255.0) as u8, ((g1 + m) * 255.0) as u8, ((b1 + m) * 255.0) as u8]
}
