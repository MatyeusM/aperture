//! Colour maths in Oklch.
//!
//! egui interpolates colours in gamma-encoded sRGB, which muddies
//! hover/press transitions between palette colours. Mixing in Oklch
//! (perceptual lightness + chroma + hue, shortest-arc hue) keeps those
//! transitions clean. Alpha mixes linearly.
//!
//! Conversions follow Björn Ottosson's Oklab definitions:
//! linear sRGB → LMS (cube-root) → Oklab → Oklch polar form.

use eframe::egui::Color32;

/// A colour in Oklch: `l` perceptual lightness (0..1-ish), `c` chroma,
/// `h` hue in radians, `a` alpha (0..1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklch {
    pub l: f32,
    pub c: f32,
    pub h: f32,
    pub a: f32,
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

// The Oklab matrices are published constants; their full f32
// precision is the point.
#[allow(clippy::excessive_precision)]
impl Oklch {
    pub fn from_color32(color: Color32) -> Self {
        let a = color.a();
        let (lr, lg, lb) = (
            srgb_to_linear(color.r() as f32 / 255.0),
            srgb_to_linear(color.g() as f32 / 255.0),
            srgb_to_linear(color.b() as f32 / 255.0),
        );
        let l = 0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb;
        let m = 0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb;
        let s = 0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb;
        let (l, m, s) = (l.cbrt(), m.cbrt(), s.cbrt());
        let lab_l = 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s;
        let lab_a = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s;
        let lab_b = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
        let c = (lab_a * lab_a + lab_b * lab_b).sqrt();
        let h = lab_b.atan2(lab_a);
        Self {
            l: lab_l,
            c,
            h,
            a: a as f32 / 255.0,
        }
    }

    pub fn to_color32(self) -> Color32 {
        let (lab_a, lab_b) = (self.c * self.h.cos(), self.c * self.h.sin());
        let l_ = self.l + 0.3963377774 * lab_a + 0.2158037573 * lab_b;
        let m_ = self.l - 0.1055613458 * lab_a - 0.0638541728 * lab_b;
        let s_ = self.l - 0.0894841775 * lab_a - 1.2914855480 * lab_b;
        let (l3, m3, s3) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
        let lr = 4.0767416621 * l3 - 3.3077115913 * m3 + 0.2309699292 * s3;
        let lg = -1.2684380046 * l3 + 2.6097574011 * m3 - 0.3413193965 * s3;
        let lb = -0.0041960863 * l3 - 0.7034186147 * m3 + 1.7076147010 * s3;
        let to_byte = |c: f32| (linear_to_srgb(c) * 255.0).round().clamp(0.0, 255.0) as u8;
        Color32::from_rgba_unmultiplied(
            to_byte(lr),
            to_byte(lg),
            to_byte(lb),
            (self.a.clamp(0.0, 1.0) * 255.0).round() as u8,
        )
    }

    /// Lightness-shifted copy (the Oklch equivalent of Qt's
    /// `lighter()`/`darker()`): `> 1.0` lightens, `< 1.0` darkens.
    pub fn scaled_lightness(self, factor: f32) -> Self {
        Self {
            l: (self.l * factor).clamp(0.0, 1.0),
            ..self
        }
    }
}

/// Mix two colours in Oklch at `t` (0 = `a`, 1 = `b`). Hue takes the
/// shortest arc; a near-achromatic endpoint borrows the other's hue so
/// greys don't spin the hue wheel.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    if t == 0.0 {
        return a;
    }
    if t == 1.0 {
        return b;
    }
    let (ca, cb) = (Oklch::from_color32(a), Oklch::from_color32(b));
    let mut dh = cb.h - ca.h;
    // Shortest arc.
    while dh > std::f32::consts::PI {
        dh -= 2.0 * std::f32::consts::PI;
    }
    while dh < -std::f32::consts::PI {
        dh += 2.0 * std::f32::consts::PI;
    }
    let h = if ca.c < 0.004 {
        cb.h
    } else if cb.c < 0.004 {
        ca.h
    } else {
        ca.h + dh * t
    };
    Oklch {
        l: ca.l + (cb.l - ca.l) * t,
        c: ca.c + (cb.c - ca.c) * t,
        h,
        a: ca.a + (cb.a - ca.a) * t,
    }
    .to_color32()
}

/// `color` with its alpha replaced (unmultiplied, as egui colours are).
pub fn with_alpha(color: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

/// Lighten (`factor > 1`) or darken (`factor < 1`) in Oklch lightness.
pub fn shade(color: Color32, factor: f32) -> Color32 {
    Oklch::from_color32(color)
        .scaled_lightness(factor)
        .to_color32()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb(r: u8, g: u8, b: u8) -> Color32 {
        Color32::from_rgb(r, g, b)
    }

    #[test]
    fn endpoints_are_exact() {
        let a = rgb(0x2B, 0xFD, 0xF4);
        let b = rgb(0x13, 0x16, 0x1D);
        assert_eq!(mix(a, b, 0.0), a);
        assert_eq!(mix(a, b, 1.0), b);
    }

    #[test]
    fn round_trip_is_close() {
        for color in [
            rgb(0, 0, 0),
            rgb(255, 255, 255),
            rgb(0x2B, 0xFD, 0xF4),
            rgb(0xFF, 0x6B, 0x81),
            rgb(0x12, 0x34, 0x56),
            rgb(0xDA, 0xDE, 0xE8),
        ] {
            let back = Oklch::from_color32(color).to_color32();
            for (got, want) in [
                (back.r(), color.r()),
                (back.g(), color.g()),
                (back.b(), color.b()),
            ] {
                assert!(
                    (got as i32 - want as i32).abs() <= 1,
                    "{color:?} round-tripped to {back:?}"
                );
            }
        }
    }

    #[test]
    fn grey_mix_stays_grey() {
        let mid = mix(rgb(0, 0, 0), rgb(255, 255, 255), 0.5);
        assert!((mid.r() as i32 - mid.g() as i32).abs() <= 1);
        assert!((mid.g() as i32 - mid.b() as i32).abs() <= 1);
    }

    #[test]
    fn hue_takes_shortest_arc() {
        // Magenta-ish to red: shortest path stays in the red/magenta arc
        // instead of swinging through green/blue.
        let mid = mix(rgb(255, 0, 128), rgb(255, 0, 0), 0.5);
        assert!(mid.r() > 200, "mid {mid:?} should stay red-dominant");
        assert!(mid.b() < 160, "mid {mid:?} should not swing blue");
    }

    #[test]
    fn alpha_mixes_and_shade_moves_lightness() {
        let clear = Color32::TRANSPARENT;
        let solid = rgb(255, 0, 0);
        let half = mix(clear, solid, 0.5);
        assert_eq!(half.a(), 128);

        let base = rgb(0x40, 0x40, 0x40);
        let lighter = shade(base, 1.5);
        let darker = shade(base, 0.5);
        assert!(lighter.r() > base.r());
        assert!(darker.r() < base.r());
    }
}
