//! A pride flag rippling in the wind. A pane's `flag` picks which one (trans
//! by default). Typing raises a gust.

use jgreet_render::{GlyphSet, Pixels, Rgb};

use crate::{Animation, Poke};

mod tune {
    /// Wave travel, radians per second.
    pub const SPEED: f64 = 3.2;
    /// Waves across the flag.
    pub const WAVES: f64 = 1.6;
    /// Ripple height as a fraction of the pane, at rest and added by a gust.
    pub const SWELL: f64 = 0.07;
    pub const GUST: f64 = 0.07;
    pub const GUST_DECAY: f64 = 0.8;
    /// How much the folds darken and lighten the cloth.
    pub const SHADE: f64 = 0.28;
}

const fn c(hex: u32) -> Rgb {
    Rgb::new((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Stripes, top to bottom.
const TRANS: &[Rgb] = &[
    c(0x5bcefa),
    c(0xf5a9b8),
    c(0xffffff),
    c(0xf5a9b8),
    c(0x5bcefa),
];
const PRIDE: &[Rgb] = &[
    c(0xe40303),
    c(0xff8c00),
    c(0xffed00),
    c(0x008026),
    c(0x2450c4),
    c(0x732982),
];
const BI: &[Rgb] = &[
    c(0xd60270),
    c(0xd60270),
    c(0x9b4f96),
    c(0x0038a8),
    c(0x0038a8),
];
const PAN: &[Rgb] = &[c(0xff218c), c(0xffd800), c(0x21b1ff)];
const NONBINARY: &[Rgb] = &[c(0xfcf434), c(0xffffff), c(0x9c59d1), c(0x2c2c2c)];
const LESBIAN: &[Rgb] = &[
    c(0xd52d00),
    c(0xff9a56),
    c(0xffffff),
    c(0xd362a4),
    c(0xa30262),
];
/// The progress flag's chevron, from the point outwards.
const CHEVRON: [Rgb; 5] = [
    c(0xffffff),
    c(0xf5a9b8),
    c(0x5bcefa),
    c(0x784f17),
    c(0x1a1a1a),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Design {
    #[default]
    Trans,
    Progress,
    Pride,
    Bi,
    Pan,
    Nonbinary,
    Lesbian,
}

impl Design {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name.trim().to_ascii_lowercase().as_str() {
            "trans" => Design::Trans,
            "progress" => Design::Progress,
            "pride" | "rainbow" => Design::Pride,
            "bi" => Design::Bi,
            "pan" => Design::Pan,
            "nonbinary" | "enby" => Design::Nonbinary,
            "lesbian" => Design::Lesbian,
            _ => return None,
        })
    }

    /// Colour at (`u`, `v`), each 0..1 across and down the cloth.
    fn colour(self, u: f64, v: f64) -> Rgb {
        let stripes = match self {
            Design::Trans => TRANS,
            Design::Progress | Design::Pride => PRIDE,
            Design::Bi => BI,
            Design::Pan => PAN,
            Design::Nonbinary => NONBINARY,
            Design::Lesbian => LESBIAN,
        };
        if self == Design::Progress {
            // Nested points: 0 at the tip of the innermost chevron.
            let d = u + (v - 0.5).abs() * 0.7;
            if d < 0.55 {
                return CHEVRON[((d - 0.15).max(0.0) / 0.08) as usize % CHEVRON.len()];
            }
        }
        stripes[((v * stripes.len() as f64) as usize).min(stripes.len() - 1)]
    }
}

pub struct Flag {
    design: Design,
    t: f64,
    gust: f64,
}

impl Flag {
    pub fn new(design: Design) -> Self {
        Flag {
            design,
            t: 0.0,
            gust: 0.0,
        }
    }
}

impl Animation for Flag {
    fn name(&self) -> &'static str {
        "flag"
    }

    fn resize(&mut self, _cols: u16, _rows: u16) {}

    fn step(&mut self, dt: f64) {
        let dt = dt.clamp(0.0, 0.1);
        // A gust also makes the ripples run faster.
        self.t += dt * tune::SPEED * (1.0 + self.gust);
        self.gust *= (-dt / tune::GUST_DECAY).exp();
    }

    fn poke(&mut self, poke: Poke) {
        if poke != Poke::AuthOk {
            self.gust = (self.gust + 0.35).min(1.0);
        }
    }

    fn draw(&self, px: &mut Pixels) {
        let (w, h) = (px.width(), px.height());
        if w < 2 || h < 2 {
            return;
        }
        let swell = (tune::SWELL + tune::GUST * self.gust) * h as f64;
        // Leave room above and below for the ripple.
        let margin = (tune::SWELL + tune::GUST) * h as f64;
        let cloth = h as f64 - 2.0 * margin;
        for x in 0..w {
            let u = x as f64 / (w - 1) as f64;
            let phase = u * tune::WAVES * std::f64::consts::TAU - self.t;
            // Still at the pole, freer towards the loose end.
            let lift = phase.sin() * swell * (0.25 + 0.75 * u);
            let light = 1.0 + phase.cos() * tune::SHADE * (0.3 + 0.7 * u);
            for y in 0..h {
                let v = (y as f64 + 0.5 - margin - lift) / cloth;
                if !(0.0..1.0).contains(&v) {
                    continue;
                }
                let c = self.design.colour(u, v);
                let lit = |a: u8| (a as f64 * light).clamp(0.0, 255.0) as u8;
                px.set(x, y, Rgb::new(lit(c.r), lit(c.g), lit(c.b)));
            }
        }
    }

    fn glyphs(&self) -> GlyphSet {
        GlyphSet::Blocks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_design_flies_at_any_size() {
        for name in [
            "trans",
            "progress",
            "pride",
            "bi",
            "pan",
            "nonbinary",
            "lesbian",
        ] {
            let mut f = Flag::new(Design::from_name(name).unwrap());
            for (cols, rows) in [(0, 0), (1, 1), (0, 4), (40, 12)] {
                f.poke(Poke::Key);
                f.step(0.1);
                f.draw(&mut Pixels::new(cols, rows));
            }
        }
        assert_eq!(Design::from_name("jolly roger"), None);
    }
}
