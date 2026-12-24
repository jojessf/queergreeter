//! [`Rainstorm`] plus lightning. Every several seconds (irregularly) a bolt
//! forks down from the clouds as a jagged, branching path; the pane flashes
//! once, sometimes twice (a re-stroke down the same channel), then the bolt
//! and a faint afterglow fade. Strikes are kept seconds apart and flashes
//! brief, so it never strobes. A keypress occasionally calls one early; a
//! failed login always does (if the sky is ready).

use jgreet_render::{GlyphSet, Pixels};

use crate::rainstorm::{plot, scale};
use crate::{Animation, Poke, Rainstorm, Rng};

mod tune {
    use jgreet_render::Rgb;

    /// Seconds until the first strike, and between strikes after that.
    pub const FIRST: (f64, f64) = (1.0, 4.0);
    pub const BETWEEN: (f64, f64) = (4.0, 11.0);
    /// No strike, however triggered, comes sooner than this after the last.
    pub const MIN_GAP: f64 = 3.0;
    /// Chance a keypress calls a strike (when MIN_GAP has passed).
    pub const KEY_STRIKE: f64 = 0.08;
    /// Chance of a second flash, its delay (s) and strength.
    pub const DOUBLE: f64 = 0.45;
    pub const DOUBLE_DELAY: (f64, f64) = (0.12, 0.25);
    pub const DOUBLE_PEAK: (f64, f64) = (0.5, 0.8);
    /// Full-pane flash: colour at peak and how fast it fades (s).
    pub const FLASH_BG: Rgb = Rgb::new(96, 104, 138);
    pub const FLASH_DECAY: f64 = 0.07;
    /// The dim glow left in the sky after a strike: strength and fade (s).
    pub const AFTERGLOW: f64 = 0.18;
    pub const AFTERGLOW_DECAY: f64 = 0.45;
    /// The bolt itself: fade after each flash (s), how long it lingers in
    /// all, and its colours.
    pub const BOLT_DECAY: f64 = 0.18;
    pub const BOLT_LIFE: f64 = 1.4;
    pub const BOLT_CORE: Rgb = Rgb::new(245, 245, 255);
    pub const BOLT_GLOW: Rgb = Rgb::new(120, 120, 220);
    pub const BRANCH: Rgb = Rgb::new(170, 175, 240);
    /// Path shape: sub-pixels down per segment, sideways jitter per
    /// sub-pixel down, chance per segment of a fork, max fork depth, and a cap
    /// on segments per bolt.
    pub const SEG: (f64, f64) = (2.0, 6.0);
    pub const JAG: f64 = 0.9;
    pub const FORK: f64 = 0.16;
    pub const MAX_DEPTH: u8 = 2;
    pub const MAX_SEGS: usize = 300;
    /// A fork leans this much (sideways per down) off its parent and gets
    /// this fraction of the parent's remaining drop.
    pub const FORK_LEAN: (f64, f64) = (0.5, 1.3);
    pub const FORK_LEN: (f64, f64) = (0.2, 0.55);
}

struct Seg {
    a: (f64, f64),
    b: (f64, f64),
    trunk: bool,
}

pub struct Thunderstorm {
    rain: Rainstorm,
    rng: Rng,
    bolt: Vec<Seg>,
    /// Seconds since the last strike (huge before the first).
    since: f64,
    /// Flashes of the current strike: (delay after strike, peak).
    flashes: [(f64, f64); 2],
    nflash: usize,
    /// Countdown to the next scheduled strike.
    next: f64,
    strikes: u32,
}

fn range(rng: &mut Rng, (lo, hi): (f64, f64)) -> f64 {
    lo + (hi - lo) * rng.random()
}

impl Thunderstorm {
    pub fn new(mut rng: Rng, glyphs: GlyphSet) -> Self {
        let rain = Rainstorm::new(rng.fork(), glyphs);
        let next = range(&mut rng, tune::FIRST);
        Thunderstorm {
            rain,
            rng,
            bolt: Vec::new(),
            since: 1e9,
            flashes: [(0.0, 0.0); 2],
            nflash: 0,
            next,
            strikes: 0,
        }
    }

    fn strike(&mut self) {
        self.next = range(&mut self.rng, tune::BETWEEN);
        let (w, h) = self.rain.size();
        if w == 0 || h == 0 {
            return;
        }
        self.since = 0.0;
        self.strikes += 1;
        self.flashes[0] = (0.0, 1.0);
        self.nflash = 1;
        if self.rng.random() < tune::DOUBLE {
            self.flashes[1] = (
                range(&mut self.rng, tune::DOUBLE_DELAY),
                range(&mut self.rng, tune::DOUBLE_PEAK),
            );
            self.nflash = 2;
        }
        self.bolt.clear();
        let (w, h) = (w as f64, h as f64);
        let x = w * range(&mut self.rng, (0.15, 0.85));
        let y = self.rain.cloud_h() * self.rng.random() * 0.6;
        // Lean a little with the wind.
        let lean = 0.3 * self.rain.wind() + 0.25 * (2.0 * self.rng.random() - 1.0);
        self.grow(x, y, lean, h - y, 0);
    }

    /// Grows a jagged path from (x, y) down `drop` sub-pixels, forking.
    fn grow(&mut self, mut x: f64, mut y: f64, lean: f64, drop: f64, depth: u8) {
        let h = self.rain.size().1 as f64;
        let mut left = drop;
        while left > 0.0 && y < h && self.bolt.len() < tune::MAX_SEGS {
            let dy = range(&mut self.rng, tune::SEG).min(left.max(1.0));
            let dx = lean * dy + tune::JAG * dy * (2.0 * self.rng.random() - 1.0);
            self.bolt.push(Seg {
                a: (x, y),
                b: (x + dx, y + dy),
                trunk: depth == 0,
            });
            x += dx;
            y += dy;
            left -= dy;
            if depth < tune::MAX_DEPTH && self.rng.random() < tune::FORK / (depth + 1) as f64 {
                let side = if self.rng.random() < 0.5 { -1.0 } else { 1.0 };
                let fork_lean = lean + side * range(&mut self.rng, tune::FORK_LEAN);
                let fork_drop = left * range(&mut self.rng, tune::FORK_LEN);
                self.grow(x, y, fork_lean, fork_drop, depth + 1);
            }
        }
    }

    /// Whole-pane flash level, 0..1.
    fn flash(&self) -> f64 {
        if self.since > tune::BOLT_LIFE {
            return 0.0;
        }
        let mut f = tune::AFTERGLOW * (-self.since / tune::AFTERGLOW_DECAY).exp();
        for &(at, peak) in &self.flashes[..self.nflash] {
            if self.since >= at {
                f += peak * (-(self.since - at) / tune::FLASH_DECAY).exp();
            }
        }
        f.min(1.0)
    }

    /// Bolt brightness, 0..1: bright at each flash, then fading.
    fn bolt_level(&self) -> f64 {
        if self.since > tune::BOLT_LIFE {
            return 0.0;
        }
        let fade = 1.0 - self.since / tune::BOLT_LIFE;
        let mut b: f64 = 0.25 * fade;
        for &(at, peak) in &self.flashes[..self.nflash] {
            if self.since >= at {
                b = b.max(peak.max(0.7) * (-(self.since - at) / tune::BOLT_DECAY).exp());
            }
        }
        b.min(1.0)
    }

    fn draw_bolt(&self, px: &mut Pixels, level: f64) {
        // Glow first (beside the trunk), then the cores on top.
        for glow in [true, false] {
            for s in &self.bolt {
                if glow && !s.trunk {
                    continue;
                }
                let c = match (glow, s.trunk) {
                    (true, _) => scale(tune::BOLT_GLOW, level * 0.6),
                    (false, true) => scale(tune::BOLT_CORE, level),
                    (false, false) => scale(tune::BRANCH, level * 0.8),
                };
                let (dx, dy) = (s.b.0 - s.a.0, s.b.1 - s.a.1);
                let n = dx.abs().max(dy.abs()).ceil().max(1.0) as usize;
                for i in 0..=n {
                    let t = i as f64 / n as f64;
                    let (x, y) = (s.a.0 + dx * t, s.a.1 + dy * t);
                    if glow {
                        plot(px, x - 1.0, y, c);
                        plot(px, x + 1.0, y, c);
                    } else {
                        plot(px, x, y, c);
                    }
                }
            }
        }
    }
}

impl Animation for Thunderstorm {
    fn name(&self) -> &'static str {
        "thunderstorm"
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        self.rain.resize(cols, rows);
        self.bolt.clear();
    }

    fn step(&mut self, dt: f64) {
        let dt = dt.clamp(0.0, 0.1);
        self.rain.step(dt);
        self.since += dt;
        if self.since > tune::BOLT_LIFE {
            self.bolt.clear();
        }
        self.next -= dt;
        if self.next <= 0.0 && self.since >= tune::MIN_GAP {
            self.strike();
        }
    }

    fn poke(&mut self, poke: Poke) {
        self.rain.poke(poke);
        let chance = match poke {
            Poke::Key => tune::KEY_STRIKE,
            Poke::AuthFailed => 1.0,
            Poke::AuthOk | Poke::Cleared => 0.0,
        };
        if self.since >= tune::MIN_GAP && self.rng.random() < chance {
            self.strike();
        }
    }

    fn draw(&self, px: &mut Pixels) {
        let f = self.flash();
        if f > 0.01 {
            let c = scale(tune::FLASH_BG, f);
            px.fill_rect(0, 0, px.width(), px.height(), c);
        }
        self.rain.draw_lit(px, f);
        let b = self.bolt_level();
        if b > 0.01 {
            self.draw_bolt(px, b);
        }
    }

    fn glyphs(&self) -> GlyphSet {
        self.rain.glyphs()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strikes_soon_and_never_strobes() {
        for (c, r) in [(60, 20), (80, 25), (17, 7)] {
            let mut s = Thunderstorm::new(Rng::new(11), GlyphSet::Braille);
            s.resize(c, r);
            let dt = 1.0 / 30.0;
            let mut t = 0.0;
            let mut last: Option<f64> = None;
            let mut seen = 0;
            let mut flashed = false;
            let mut bolt_drawn = false;
            // 40 s of typing like mad: strikes still stay MIN_GAP apart.
            for _ in 0..(40.0 / dt) as usize {
                s.step(dt);
                s.poke(Poke::Key);
                t += dt;
                if s.strikes != seen {
                    assert_eq!(s.strikes, seen + 1);
                    seen = s.strikes;
                    if let Some(l) = last {
                        assert!(t - l >= tune::MIN_GAP - 1e-9, "strikes {l} and {t}");
                    }
                    last = Some(t);
                    assert!(!s.bolt.is_empty() && s.bolt.len() <= tune::MAX_SEGS);
                    assert!(s.nflash <= 2);
                    let mut px = Pixels::new(c, r);
                    s.draw(&mut px);
                    // The flash lights the whole pane, corners included.
                    flashed |= !px.get(px.width() - 1, px.height() - 1).is_black();
                    bolt_drawn |= (0..px.height())
                        .any(|y| (0..px.width()).any(|x| px.get(x, y) == tune::BOLT_CORE));
                }
            }
            assert!(seen >= 3, "{c}x{r}: only {seen} strikes in 40 s");
            assert!(flashed && bolt_drawn);
        }
    }

    #[test]
    fn first_strike_is_bounded_without_input() {
        let mut s = Thunderstorm::new(Rng::new(2), GlyphSet::Braille);
        s.resize(50, 15);
        let mut t = 0.0;
        while s.strikes == 0 {
            s.step(0.05);
            t += 0.05;
            assert!(t <= tune::FIRST.1 + 0.1, "no strike by {t}");
        }
        // And the flash dies down within a second or so.
        for _ in 0..40 {
            s.step(0.05);
        }
        assert!(s.flash() < 0.05);
        let mut px = Pixels::new(50, 15);
        s.draw(&mut px);
        assert!((0..px.height()).any(|y| (0..px.width()).any(|x| !px.get(x, y).is_black())));
    }

    #[test]
    fn survives_tiny_and_empty() {
        for (c, r) in [(0, 0), (1, 1), (0, 5), (5, 0), (1, 9), (9, 1), (2, 2)] {
            let mut s = Thunderstorm::new(Rng::new(1), GlyphSet::Braille);
            s.resize(c, r);
            for _ in 0..300 {
                s.step(0.1);
                s.poke(Poke::AuthFailed);
                s.draw(&mut Pixels::new(c, r));
            }
        }
    }
}
