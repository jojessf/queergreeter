//! Digital rain: streams fall down cell columns, a bright head and a fading
//! green trail. Each cell shows a random sub-pixel pattern that flickers, so
//! with braille (the default) the trails read as tumbling glyphs; the console
//! profile falls back to block shapes. Keypresses speed the rain up for a
//! moment; a failed login turns it red for a few seconds.

use jgreet_render::{GlyphSet, Pixels, Rgb};

use crate::{Animation, Poke, Rng};

mod tune {
    /// Streams per cell column (on average) at once.
    pub const DENSITY: f64 = 0.7;
    /// Fall speed range, cells per second.
    pub const SPEED_MIN: f64 = 4.0;
    pub const SPEED_MAX: f64 = 14.0;
    /// Trail length range as a fraction of the pane height (at least 3 cells).
    pub const LEN_MIN: f64 = 0.25;
    pub const LEN_MAX: f64 = 0.8;
    /// Chance per second that a cell's pattern changes.
    pub const FLICKER: f64 = 3.0;
    /// Keypress speed-up (fraction) and how fast it fades.
    pub const FLARE: f64 = 0.6;
    pub const FLARE_DECAY: f64 = 0.4;
    /// How long the red after a failed login takes to fade.
    pub const TINT_DECAY: f64 = 2.0;
}

struct Drop {
    col: usize,
    /// Head position in cells (may be above the pane while waiting).
    y: f64,
    speed: f64,
    len: usize,
}

pub struct Matrix {
    cols: usize,
    rows: usize,
    drops: Vec<Drop>,
    /// One 8-bit sub-pixel pattern per cell (bit i = x i % 2, y i / 2).
    masks: Vec<u8>,
    rng: Rng,
    flare: f64,
    tint: f64,
    glyphs: GlyphSet,
}

impl Matrix {
    pub fn new(rng: Rng, glyphs: GlyphSet) -> Self {
        Matrix {
            cols: 0,
            rows: 0,
            drops: Vec::new(),
            masks: Vec::new(),
            rng,
            flare: 0.0,
            tint: 0.0,
            glyphs,
        }
    }

    /// A random pattern with at least three lit sub-pixels.
    fn mask(rng: &mut Rng) -> u8 {
        let mut m = rng.below(256) as u8;
        while m.count_ones() < 3 {
            m |= 1 << rng.below(8);
        }
        m
    }

    /// A fresh stream in a random column, starting above the pane.
    fn spawn(&mut self, anywhere: bool) -> Drop {
        let rows = self.rows as f64;
        let len = (rows * (tune::LEN_MIN + (tune::LEN_MAX - tune::LEN_MIN) * self.rng.random()))
            .round()
            .max(3.0) as usize;
        let y = if anywhere {
            self.rng.random() * (rows + len as f64)
        } else {
            -self.rng.random() * rows
        };
        Drop {
            col: self.rng.below(self.cols.max(1)),
            y,
            speed: tune::SPEED_MIN + (tune::SPEED_MAX - tune::SPEED_MIN) * self.rng.random(),
            len,
        }
    }
}

impl Animation for Matrix {
    fn name(&self) -> &'static str {
        "matrix"
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        self.cols = cols as usize;
        self.rows = rows as usize;
        self.masks = (0..self.cols * self.rows)
            .map(|_| Matrix::mask(&mut self.rng))
            .collect();
        self.drops.clear();
        if self.cols == 0 || self.rows == 0 {
            return;
        }
        let n = ((self.cols as f64 * tune::DENSITY).round() as usize).max(1);
        // Start mid-fall, so the pane isn't empty for the first seconds.
        self.drops = (0..n).map(|_| self.spawn(true)).collect();
    }

    fn step(&mut self, dt: f64) {
        let dt = dt.clamp(0.0, 0.1);
        self.flare *= (-dt / tune::FLARE_DECAY).exp();
        self.tint *= (-dt / tune::TINT_DECAY).exp();
        if self.cols == 0 || self.rows == 0 {
            return;
        }
        let boost = 1.0 + tune::FLARE * self.flare;
        for i in 0..self.drops.len() {
            self.drops[i].y += self.drops[i].speed * boost * dt;
            if self.drops[i].y - self.drops[i].len as f64 > self.rows as f64 {
                self.drops[i] = self.spawn(false);
            }
        }
        let p = tune::FLICKER * dt;
        for m in &mut self.masks {
            if self.rng.random() < p {
                *m = Matrix::mask(&mut self.rng);
            }
        }
    }

    fn poke(&mut self, poke: Poke) {
        match poke {
            Poke::Key => self.flare = 1.0,
            Poke::AuthFailed => {
                self.flare = 1.0;
                self.tint = 1.0;
            }
            Poke::AuthOk | Poke::Cleared => {}
        }
    }

    fn draw(&self, px: &mut Pixels) {
        let t = self.tint;
        for d in &self.drops {
            let head = d.y.floor() as isize;
            for k in 0..d.len {
                let row = head - k as isize;
                if row < 0 || row as usize >= self.rows {
                    continue;
                }
                let b = 1.0 - k as f64 / d.len as f64; // 1 at the head
                let (r, g, bl) = if k == 0 {
                    (190.0, 255.0, 190.0)
                } else {
                    (20.0 * b, 60.0 + 180.0 * b, 30.0 * b)
                };
                // Failed login: swap green for red.
                let c = Rgb::new(
                    (r + (g - r) * t) as u8,
                    (g + (r * 0.4 - g) * t) as u8,
                    (bl * (1.0 - t) + r * 0.3 * t) as u8,
                );
                let mask = self.masks[row as usize * self.cols + d.col];
                for bit in 0..8 {
                    if mask & (1 << bit) != 0 {
                        px.set(d.col * 2 + bit % 2, row as usize * 4 + bit / 2, c);
                    }
                }
            }
        }
    }

    fn glyphs(&self) -> GlyphSet {
        self.glyphs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rains_and_survives_tiny() {
        let mut m = Matrix::new(Rng::new(3), GlyphSet::Braille);
        m.resize(20, 10);
        for _ in 0..50 {
            m.step(0.05);
        }
        m.poke(Poke::AuthFailed);
        m.step(0.05);
        let mut px = Pixels::new(20, 10);
        m.draw(&mut px);
        assert!((0..px.height()).any(|y| (0..px.width()).any(|x| !px.get(x, y).is_black())));
        assert!(m.masks.iter().all(|k| k.count_ones() >= 3));

        for (c, r) in [(0, 0), (1, 1), (0, 4), (4, 0)] {
            let mut z = Matrix::new(Rng::new(1), GlyphSet::Braille);
            z.resize(c, r);
            z.step(0.1);
            z.poke(Poke::Key);
            z.draw(&mut Pixels::new(c, r));
        }
    }
}
