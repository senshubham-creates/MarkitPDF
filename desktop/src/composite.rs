//! Paints highlights into a rendered page the way a highlighter pen works:
//! each channel is multiplied by the highlight colour, so dark text stays
//! dark and only the paper takes on the colour. (Drawing a translucent
//! rectangle on top instead would wash out the text.)

use std::hash::{Hash, Hasher};

/// A highlight in pixel coordinates of the rendered page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PixelHighlight {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub rgb: [u8; 3],
}

/// Returns a copy of `base` (RGBA, `w`×`h`) with the highlights multiplied in.
pub fn multiply(base: &[u8], w: u32, h: u32, highlights: &[PixelHighlight]) -> Vec<u8> {
    let mut out = base.to_vec();
    let (w, h) = (w as usize, h as usize);
    for hl in highlights {
        let x0 = (hl.x0.floor().max(0.0) as usize).min(w);
        let x1 = (hl.x1.ceil().max(0.0) as usize).min(w);
        let y0 = (hl.y0.floor().max(0.0) as usize).min(h);
        let y1 = (hl.y1.ceil().max(0.0) as usize).min(h);
        for y in y0..y1 {
            let row = &mut out[(y * w + x0) * 4..(y * w + x1) * 4];
            for px in row.as_chunks_mut::<4>().0 {
                for (ch, tint) in px[..3].iter_mut().zip(hl.rgb) {
                    *ch = ((*ch as u16 * tint as u16 + 127) / 255) as u8;
                }
            }
        }
    }
    out
}

/// Turns a page dark: light becomes dark and dark becomes light, while each
/// colour keeps its hue. Paper ends up a soft near-black, not pure black.
pub fn night(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let hi = px[0].max(px[1]).max(px[2]) as i32;
        let lo = px[0].min(px[1]).min(px[2]) as i32;
        for c in &mut px[..3] {
            let v = 255 - hi - lo + *c as i32;
            *c = (NIGHT as i32 + v * (232 - NIGHT as i32) / 255) as u8;
        }
    }
}

/// The grey that white paper becomes at night.
pub const NIGHT: u8 = 20;

/// A fingerprint of a set of highlights, to know when a page must be repainted.
pub fn key(highlights: &[PixelHighlight]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for hl in highlights {
        for v in [hl.x0, hl.y0, hl.x1, hl.y1] {
            v.to_bits().hash(&mut h);
        }
        hl.rgb.hash(&mut h);
    }
    highlights.len().hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_takes_colour_and_black_stays_black() {
        // 2×1 image: a white pixel and a black pixel.
        let base = [255, 255, 255, 255, 0, 0, 0, 255];
        let hl = PixelHighlight {
            x0: 0.0,
            y0: 0.0,
            x1: 2.0,
            y1: 1.0,
            rgb: [254, 240, 138],
        };
        let out = multiply(&base, 2, 1, &[hl]);
        assert_eq!(&out[..4], &[254, 240, 138, 255]);
        assert_eq!(&out[4..], &[0, 0, 0, 255]);
    }

    #[test]
    fn night_swaps_light_and_dark_and_keeps_the_hue() {
        let mut px = [255, 255, 255, 255, 0, 0, 0, 255, 255, 240, 120, 255];
        night(&mut px);
        assert_eq!(&px[..8], &[20, 20, 20, 255, 232, 232, 232, 255]);
        let [r, g, b] = [px[8], px[9], px[10]];
        assert!(r >= g && g > b && r < 140, "{r} {g} {b}");
    }

    #[test]
    fn rects_outside_the_image_are_clipped() {
        let base = vec![255u8; 4 * 4];
        let hl = PixelHighlight {
            x0: -10.0,
            y0: 1.0,
            x1: 99.0,
            y1: 99.0,
            rgb: [0, 0, 0],
        };
        let out = multiply(&base, 2, 2, &[hl]);
        assert_eq!(&out[..8], &[255; 8]); // first row untouched
        assert_eq!(&out[8..], &[0, 0, 0, 255, 0, 0, 0, 255]);
    }

    #[test]
    fn key_changes_with_colour() {
        let a = PixelHighlight {
            x0: 0.0,
            y0: 0.0,
            x1: 1.0,
            y1: 1.0,
            rgb: [1, 2, 3],
        };
        let b = PixelHighlight {
            rgb: [1, 2, 4],
            ..a
        };
        assert_ne!(key(&[a]), key(&[b]));
        assert_eq!(key(&[a]), key(&[a]));
        assert_ne!(key(&[]), key(&[a]));
    }
}
