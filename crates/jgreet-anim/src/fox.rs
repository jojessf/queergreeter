//! A fox curled up asleep, breathing and dreaming. Typing wakes it for a
//! moment, a wrong password makes it grumpy, and a right one makes it happy.
//!
//! Drawn from simple shapes on a 64 x 48 canvas, scaled to fit the pane.

use jgreet_render::{GlyphSet, Pixels, Rgb};

use crate::{Animation, Poke};

const SIZE: (f64, f64) = (64.0, 48.0);

const FUR: Rgb = Rgb::new(232, 116, 40);
const FUR_DARK: Rgb = Rgb::new(176, 78, 28);
const CREAM: Rgb = Rgb::new(250, 236, 214);
const INK: Rgb = Rgb::new(44, 24, 24);
const EAR: Rgb = Rgb::new(245, 169, 184);
const CUSHION: Rgb = Rgb::new(96, 74, 150);
const DREAM: Rgb = Rgb::new(150, 200, 250);
const CROSS: Rgb = Rgb::new(240, 70, 80);

mod tune {
    /// Seconds per breath, and how far the back rises.
    pub const BREATH: f64 = 3.6;
    pub const RISE: f64 = 1.3;
    /// Seconds awake after a key, a failure and a success.
    pub const AWAKE: f64 = 2.0;
    pub const GRUMPY: f64 = 3.0;
    pub const HAPPY: f64 = 3.0;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mood {
    Asleep,
    Awake,
    Grumpy,
    Happy,
}

/// Inside the ellipse at (`cx`, `cy`) with radii `rx`, `ry`.
fn oval(x: f64, y: f64, cx: f64, cy: f64, rx: f64, ry: f64) -> bool {
    ((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2) <= 1.0
}

/// Inside the triangle `p`.
fn triangle(x: f64, y: f64, p: [(f64, f64); 3]) -> bool {
    let side = |a: (f64, f64), b: (f64, f64)| (x - b.0) * (a.1 - b.1) - (a.0 - b.0) * (y - b.1);
    let d = [side(p[0], p[1]), side(p[1], p[2]), side(p[2], p[0])];
    d.iter().all(|&v| v >= 0.0) || d.iter().all(|&v| v <= 0.0)
}

/// Within `r` of the segment from `a` to `b`.
fn stroke(x: f64, y: f64, a: (f64, f64), b: (f64, f64), r: f64) -> bool {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    (x - a.0 - t * dx).hypot(y - a.1 - t * dy) <= r
}

pub struct Fox {
    t: f64,
    mood: Mood,
    /// Seconds left before dozing off again.
    left: f64,
}

impl Default for Fox {
    fn default() -> Self {
        Fox {
            t: 0.0,
            mood: Mood::Asleep,
            left: 0.0,
        }
    }
}

impl Fox {
    pub fn new() -> Self {
        Fox::default()
    }

    /// The colour at canvas point (`x`, `y`), if anything is there.
    fn at(&self, x: f64, y: f64) -> Option<Rgb> {
        let breath = (self.t * std::f64::consts::TAU / tune::BREATH).sin() * 0.5 + 0.5;
        let rise = breath * tune::RISE;
        // Awake, the head lifts off the tail.
        let lift = if self.mood == Mood::Asleep { 0.0 } else { 4.0 };
        // Head, in front of everything.
        let (hx, hy) = (x - 22.0, y - (29.0 - lift));
        if let Some(c) = self.face(hx, hy) {
            return Some(c);
        }
        // Tail wrapped round the front, with a cream tip.
        let tail = oval(x, y, 40.0, 37.0, 18.0, 6.5) || oval(x, y, 27.0, 38.0, 12.0, 5.0);
        if tail {
            return Some(if x < 26.0 {
                CREAM
            } else if !oval(x, y - 1.6, 40.0, 37.0, 18.0, 6.5) && x > 30.0 {
                FUR_DARK
            } else {
                FUR
            });
        }
        // Back and haunch.
        if oval(x, y, 36.0, 29.0 - rise / 2.0, 20.0, 12.0 + rise) {
            let haunch = oval(x, y, 45.0, 31.0, 10.0, 9.0) && !oval(x, y, 44.0, 32.0, 9.0, 8.0);
            return Some(if haunch { FUR_DARK } else { FUR });
        }
        oval(x, y, 32.0, 41.0, 29.0, 6.0).then_some(CUSHION)
    }

    /// The head, with (0, 0) at its middle.
    fn face(&self, x: f64, y: f64) -> Option<Rgb> {
        // One ear flicks now and then while asleep.
        let flick = if self.mood == Mood::Asleep && self.t % 7.0 > 6.7 {
            2.5
        } else {
            0.0
        };
        let flat = if self.mood == Mood::Grumpy { 5.0 } else { 0.0 };
        let left = [(-12.0, -2.0), (-12.0 - flat, -17.0 + flat), (-2.0, -8.0)];
        let right = [
            (2.0, -8.0),
            (12.0 + flat + flick, -17.0 + flat),
            (12.0, -2.0),
        ];
        let head = oval(x, y, 0.0, 0.0, 13.0, 10.0)
            // Cheek tufts.
            || triangle(x, y, [(-17.0, 4.0), (-9.0, -3.0), (-7.0, 7.0)])
            || triangle(x, y, [(17.0, 4.0), (9.0, -3.0), (7.0, 7.0)]);
        if head {
            if oval(x, y, 0.0, 4.5, 2.2, 1.6) {
                return Some(INK);
            }
            if self.eyes(x.abs(), y) {
                return Some(INK);
            }
            let muzzle = oval(x, y, 0.0, 7.0, 7.0, 5.0) || (y > 2.0 && x.abs() > 8.0);
            return Some(if muzzle { CREAM } else { FUR });
        }
        for ear in [left, right] {
            if triangle(x, y, ear) {
                let mid = |i: usize| {
                    let c = (
                        (ear[0].0 + ear[1].0 + ear[2].0) / 3.0,
                        (ear[0].1 + ear[1].1 + ear[2].1) / 3.0,
                    );
                    ((ear[i].0 + c.0) / 2.0, (ear[i].1 + c.1) / 2.0)
                };
                let inner = triangle(x, y, [mid(0), mid(1), mid(2)]);
                return Some(if inner { EAR } else { FUR_DARK });
            }
        }
        None
    }

    /// Whether an eye covers the point; `x` is mirrored, so this draws one.
    fn eyes(&self, x: f64, y: f64) -> bool {
        match self.mood {
            // Closed: gentle downward curves.
            Mood::Asleep => {
                stroke(x, y, (3.5, -1.0), (5.5, 0.4), 0.8)
                    || stroke(x, y, (5.5, 0.4), (7.5, -1.0), 0.8)
            }
            Mood::Awake => oval(x, y, 5.5, -0.8, 1.7, 2.2),
            // Narrowed under a slanting brow.
            Mood::Grumpy => {
                oval(x, y, 5.5, 0.0, 1.8, 1.0) || stroke(x, y, (3.0, -1.5), (8.0, -4.0), 0.9)
            }
            // Happy arches.
            Mood::Happy => {
                stroke(x, y, (3.5, 0.0), (5.5, -2.0), 0.8)
                    || stroke(x, y, (5.5, -2.0), (7.5, 0.0), 0.8)
            }
        }
    }

    /// Floating extras: Zs when asleep, hearts when happy, a cross when cross.
    fn extra(&self, x: f64, y: f64) -> Option<Rgb> {
        match self.mood {
            Mood::Asleep => (0..3).find_map(|i| {
                let p = (self.t / 4.0 + i as f64 / 3.0).fract();
                let (cx, cy, s) = (39.0 + p * 18.0, 16.0 - p * 13.0, 1.6 + p * 1.8);
                let (a, b) = ((cx - s, cy - s), (cx + s, cy - s));
                let (c, d) = ((cx - s, cy + s), (cx + s, cy + s));
                (stroke(x, y, a, b, 0.7) || stroke(x, y, b, c, 0.7) || stroke(x, y, c, d, 0.7))
                    .then_some(DREAM)
            }),
            Mood::Happy => (0..3).find_map(|i| {
                let p = (self.t / 2.0 + i as f64 / 3.0).fract();
                let (cx, cy) = (38.0 + i as f64 * 8.0, 18.0 - p * 14.0);
                (oval(x, y, cx - 1.6, cy, 2.0, 2.0)
                    || oval(x, y, cx + 1.6, cy, 2.0, 2.0)
                    || triangle(
                        x,
                        y,
                        [(cx - 3.5, cy + 0.5), (cx + 3.5, cy + 0.5), (cx, cy + 4.5)],
                    ))
                .then_some(EAR)
            }),
            Mood::Grumpy => [((42.0, 8.0), (50.0, 16.0)), ((50.0, 8.0), (42.0, 16.0))]
                .iter()
                .any(|&(a, b)| stroke(x, y, a, b, 1.2))
                .then_some(CROSS),
            Mood::Awake => None,
        }
    }
}

impl Animation for Fox {
    fn name(&self) -> &'static str {
        "fox"
    }

    fn resize(&mut self, _cols: u16, _rows: u16) {}

    fn step(&mut self, dt: f64) {
        let dt = dt.clamp(0.0, 0.1);
        self.t += dt;
        self.left = (self.left - dt).max(0.0);
        if self.left == 0.0 {
            self.mood = Mood::Asleep;
        }
    }

    fn poke(&mut self, poke: Poke) {
        (self.mood, self.left) = match poke {
            // Typing again doesn't cheer a grumpy fox straight away.
            Poke::Key if self.mood == Mood::Grumpy => return,
            Poke::Key => (Mood::Awake, tune::AWAKE),
            Poke::AuthFailed => (Mood::Grumpy, tune::GRUMPY),
            Poke::AuthOk => (Mood::Happy, tune::HAPPY),
        };
    }

    fn draw(&self, px: &mut Pixels) {
        let (w, h) = (px.width(), px.height());
        let scale = (w as f64 / SIZE.0).min(h as f64 / SIZE.1);
        if scale <= 0.0 {
            return;
        }
        // Centred across, resting at the bottom.
        let ox = (w as f64 - SIZE.0 * scale) / 2.0;
        let oy = h as f64 - SIZE.1 * scale;
        for y in 0..h {
            for x in 0..w {
                let cx = (x as f64 + 0.5 - ox) / scale;
                let cy = (y as f64 + 0.5 - oy) / scale;
                if let Some(c) = self.at(cx, cy).or_else(|| self.extra(cx, cy)) {
                    px.set(x, y, c);
                }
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
    fn wakes_grumbles_and_dozes_off_again() {
        let mut f = Fox::new();
        f.poke(Poke::Key);
        assert_eq!(f.mood, Mood::Awake);
        f.poke(Poke::AuthFailed);
        f.poke(Poke::Key);
        assert_eq!(f.mood, Mood::Grumpy);
        for _ in 0..40 {
            f.step(0.1);
        }
        assert_eq!(f.mood, Mood::Asleep);
        for (cols, rows) in [(0, 0), (1, 1), (0, 5), (40, 15)] {
            for poke in [Poke::Key, Poke::AuthOk, Poke::AuthFailed] {
                f.poke(poke);
                f.draw(&mut Pixels::new(cols, rows));
            }
        }
    }
}
