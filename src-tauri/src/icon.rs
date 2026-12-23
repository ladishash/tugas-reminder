//! Draws the tray icon: a coloured square with the number of open tugas, or a
//! check mark when everything is done.

use std::sync::LazyLock;

use ab_glyph::{Font, FontVec, Glyph, PxScale, ScaleFont, point};

pub const SIZE: u32 = 64;
const N: f32 = SIZE as f32;

static FONT: LazyLock<Option<FontVec>> = LazyLock::new(|| {
    let fonts = std::path::Path::new(&std::env::var_os("WINDIR")?).join("Fonts");
    ["segoeuib.ttf", "arialbd.ttf"]
        .iter()
        .find_map(|f| FontVec::try_from_vec(std::fs::read(fonts.join(f)).ok()?).ok())
});

fn rgb(hex: &str) -> [f32; 3] {
    let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0x8b7bff);
    [(v >> 16 & 255) as f32, (v >> 8 & 255) as f32, (v & 255) as f32]
}

/// Distance from a point to the line a-b.
fn to_line(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

/// RGBA pixels, SIZE x SIZE.
pub fn draw(pending: usize, color: &str) -> Vec<u8> {
    let bg = rgb(color);
    let mut white = vec![0f32; (SIZE * SIZE) as usize]; // how much white is on each pixel
    if pending == 0 {
        for (i, w) in white.iter_mut().enumerate() {
            let p = ((i as u32 % SIZE) as f32 + 0.5, (i as u32 / SIZE) as f32 + 0.5);
            let d = to_line(p, (17.0, 33.0), (28.0, 44.0)).min(to_line(p, (28.0, 44.0), (47.0, 21.0)));
            *w = (4.0 - d).clamp(0.0, 1.0);
        }
    } else if let Some(font) = FONT.as_ref() {
        let text = if pending < 100 { pending.to_string() } else { "99+".into() };
        let scale = PxScale::from([58.0, 47.0, 34.0][text.len() - 1]);
        let f = font.as_scaled(scale);
        let mut x = 0.0;
        let mut glyphs: Vec<Glyph> = Vec::new();
        for c in text.chars() {
            let id = f.glyph_id(c);
            glyphs.push(id.with_scale_and_position(scale, point(x, 0.0)));
            x += f.h_advance(id);
        }
        let shapes: Vec<_> = glyphs.into_iter().filter_map(|g| font.outline_glyph(g)).collect();
        let edge = |f: fn(f32, f32) -> f32, v: &dyn Fn(&ab_glyph::Rect) -> f32| {
            shapes.iter().map(|s| v(&s.px_bounds())).reduce(f).unwrap_or(0.0)
        };
        let (l, r) = (edge(f32::min, &|b| b.min.x), edge(f32::max, &|b| b.max.x));
        let (t, b) = (edge(f32::min, &|b| b.min.y), edge(f32::max, &|b| b.max.y));
        let (ox, oy) = (((N - (r - l)) / 2.0 - l).round(), ((N - (b - t)) / 2.0 - t).round());
        for s in &shapes {
            let min = s.px_bounds().min;
            s.draw(|gx, gy, cover| {
                let (px, py) = ((min.x + ox) as i32 + gx as i32, (min.y + oy) as i32 + gy as i32);
                if (0..SIZE as i32).contains(&px) && (0..SIZE as i32).contains(&py) {
                    let w = &mut white[(py as u32 * SIZE + px as u32) as usize];
                    *w = (*w + cover).min(1.0);
                }
            });
        }
    }

    let mut out = Vec::with_capacity(white.len() * 4);
    for (i, w) in white.iter().enumerate() {
        // Rounded square from 2 to 62, corner radius 15.
        let q = |v: u32| ((v as f32 + 0.5 - N / 2.0).abs() - 15.0).max(0.0);
        let d = q(i as u32 % SIZE).hypot(q(i as u32 / SIZE)) - 15.0;
        let alpha = (0.5 - d).clamp(0.0, 1.0);
        out.extend(bg.map(|c| (c + (255.0 - c) * w).round() as u8));
        out.push((alpha * 255.0).round() as u8);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_a_shape_on_it() {
        for n in [0, 1, 7, 10, 88, 99, 100, 5000] {
            let px = draw(n, "#ff5c5c");
            assert_eq!(px.len(), (SIZE * SIZE * 4) as usize);
            let white = px.chunks(4).filter(|p| p[1] > 240 && p[3] == 255).count();
            assert!((150..2200).contains(&white), "{n}: {white} white pixels");
            assert_eq!(px[3], 0); // see-through corner
            if let Some(dir) = std::env::var_os("TUGAS_ICON_DUMP") {
                std::fs::write(std::path::Path::new(&dir).join(format!("{n}.rgba")), &px).unwrap();
            }
        }
    }
}
