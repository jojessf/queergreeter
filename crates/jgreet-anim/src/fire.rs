//! Doom-style fire: a hot bottom row, and each sub-pixel takes the heat of
//! the one below it, a little cooler and nudged sideways at random, so flames
//! lick upwards. Keypresses make the flames taller for a moment; a failed
//! login turns them blue-violet for a few seconds.

use jgreet_render::{GlyphSet, Pixels, Rgb};

use crate::{Animation, Poke, Rng};

mod tune {
    /// Heat levels; the bottom row is always at MAX.
    pub const MAX: u8 = 36;
    /// Spread steps per second (the look is tied to this, not to fps).
    pub const TICKS_PER_SEC: f64 = 30.0;
    /// Flames reach about this fraction of the pane height at rest.
    pub const REACH: f64 = 0.7;
    /// A keypress flare stretches the flames by up to this fraction more.
    pub const FLARE_REACH: f64 = 0.3;
    pub const FLARE_DECAY: f64 = 0.5;
    /// How long the blue-violet tint after a failed login takes to fade.
    pub const TINT_DECAY: f64 = 2.0;
    /// Heat at or below this stays black (lets the background in).
    pub const CUTOFF: u8 = 2;
}

/// Colour stops from cool to hot: (position 0..1, colour).
const STOPS: [(f64, Rgb); 6] = [
    (0.00, Rgb::new(0, 0, 0)),
    (0.20, Rgb::new(72, 8, 8)),
    (0.45, Rgb::new(190, 40, 8)),
    (0.70, Rgb::new(224, 104, 16)),
    (0.88, Rgb::new(210, 184, 56)),
    (1.00, Rgb::new(255, 250, 230)),
];

fn lerp(a: u8, b: u8, t: f64) -> u8 {
    (a as f64 + (b as f64 - a as f64) * t)
        .round()
        .clamp(0.0, 255.0) as u8
}

fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    Rgb::new(lerp(a.r, b.r, t), lerp(a.g, b.g, t), lerp(a.b, b.b, t))
}

/// Fire colour for heat `t` (0..1).
fn ramp(t: f64) -> Rgb {
    for pair in STOPS.windows(2) {
        let ((p0, c0), (p1, c1)) = (pair[0], pair[1]);
        if t <= p1 {
            return mix(c0, c1, ((t - p0) / (p1 - p0)).clamp(0.0, 1.0));
        }
    }
    STOPS[STOPS.len() - 1].1
}

pub struct Fire {
    w: usize,
    h: usize,
    heat: Vec<u8>,
    rng: Rng,
    acc: f64,
    flare: f64,
    tint: f64,
}

impl Fire {
    pub fn new(rng: Rng) -> Self {
        Fire {
            w: 0,
            h: 0,
            heat: Vec::new(),
            rng,
            acc: 0.0,
            flare: 0.0,
            tint: 0.0,
        }
    }

    /// One spread step: every row above the bottom takes heat from below.
    fn spread(&mut self) {
        let (w, h) = (self.w, self.h);
        if w == 0 || h < 2 {
            return;
        }
        // Average cooling per row so flames reach REACH (+ flare) of the height.
        let reach = (tune::REACH + tune::FLARE_REACH * self.flare).min(1.0);
        let cool = tune::MAX as f64 / (reach * h as f64).max(1.0);
        for y in 0..h - 1 {
            for x in 0..w {
                let src = self.heat[(y + 1) * w + x];
                let drift = self.rng.below(3) as isize - 1; // -1, 0, +1
                let dx = (x as isize + drift).clamp(0, w as isize - 1) as usize;
                let mut c = cool.floor();
                if self.rng.random() < cool - c {
                    c += 1.0;
                }
                self.heat[y * w + dx] = src.saturating_sub(c as u8);
            }
        }
    }
}

impl Animation for Fire {
    fn name(&self) -> &'static str {
        "fire"
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        self.w = cols as usize * jgreet_render::pixels::SUB_X;
        self.h = rows as usize * jgreet_render::pixels::SUB_Y;
        self.heat = vec![0; self.w * self.h];
        if self.h > 0 {
            let bottom = (self.h - 1) * self.w;
            self.heat[bottom..].fill(tune::MAX);
        }
    }

    fn step(&mut self, dt: f64) {
        let dt = dt.clamp(0.0, 0.1);
        self.flare *= (-dt / tune::FLARE_DECAY).exp();
        self.tint *= (-dt / tune::TINT_DECAY).exp();
        self.acc += dt;
        let tick = 1.0 / tune::TICKS_PER_SEC;
        while self.acc >= tick {
            self.acc -= tick;
            self.spread();
        }
    }

    fn poke(&mut self, poke: Poke) {
        match poke {
            Poke::Key => self.flare = (self.flare + 0.35).min(1.0),
            Poke::AuthFailed => {
                self.flare = 1.0;
                self.tint = 1.0;
            }
            Poke::AuthOk | Poke::Cleared => {}
        }
    }

    fn draw(&self, px: &mut Pixels) {
        for y in 0..self.h {
            for x in 0..self.w {
                let v = self.heat[y * self.w + x];
                if v <= tune::CUTOFF {
                    continue;
                }
                let mut c = ramp(v as f64 / tune::MAX as f64);
                if self.tint > 0.01 {
                    // Blue-violet flame: swap red and blue, soften green.
                    let cold = Rgb::new(lerp(c.b, c.r, 0.5), (c.g as f64 * 0.6) as u8, c.r);
                    c = mix(c, cold, self.tint);
                }
                px.set(x, y, c);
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
    fn burns_and_stays_in_range() {
        let mut f = Fire::new(Rng::new(7));
        f.resize(20, 8);
        for _ in 0..60 {
            f.step(0.05);
        }
        f.poke(Poke::AuthFailed);
        f.step(0.05);
        assert!(f.heat.iter().all(|&v| v <= tune::MAX));
        // Flames above the bottom row.
        let w = f.w;
        assert!(f.heat[..(f.h - 1) * w].iter().any(|&v| v > tune::CUTOFF));
        let mut px = Pixels::new(20, 8);
        f.draw(&mut px);
        assert!((0..px.height()).any(|y| (0..px.width()).any(|x| !px.get(x, y).is_black())));
    }

    #[test]
    fn survives_tiny_and_empty() {
        for (c, r) in [(0, 0), (1, 1), (0, 5), (5, 0)] {
            let mut f = Fire::new(Rng::new(1));
            f.resize(c, r);
            f.step(0.1);
            f.poke(Poke::Key);
            f.draw(&mut Pixels::new(c, r));
        }
    }

    #[test]
    fn ramp_ends() {
        assert!(ramp(0.0).is_black());
        assert_eq!(ramp(1.0), STOPS[5].1);
    }
}
