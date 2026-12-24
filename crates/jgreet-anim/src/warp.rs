//! Space travel: a 3D starfield flying forward, perspective-projected from the
//! pane centre. At cruise the stars are dots and short streaks; every so often
//! the ship engages WARP: speed ramps up, stars stretch into long radial
//! streaks with a blue-white tint, then it eases back to cruise. A keypress
//! punches the throttle for a moment; a successful login engages warp, a
//! failed one drops out of it.
//!
//! Stars live in a box `x in [-aspect, aspect]`, `y in [-1, 1]`, `z in
//! (NEAR, 1]` and project with a focal length of half the canvas height, so at
//! `z = 1` the box exactly fills the pane (sub-pixels are about square, so x
//! and y share one scale).

use jgreet_render::{GlyphSet, Pixels, Rgb};

use crate::{Animation, Poke, Rng};

mod tune {
    /// Stars per terminal cell, and the bounds on the total.
    pub const DENSITY: f64 = 0.12;
    pub const MIN_STARS: usize = 4;
    pub const MAX_STARS: usize = 400;
    /// Depth range: stars spawn near FAR and are recycled past NEAR.
    pub const NEAR: f64 = 0.02;
    pub const FAR: f64 = 1.0;
    /// Respawned stars land in the back this fraction of the depth range.
    pub const SPAWN_DEPTH: f64 = 0.15;
    /// Forward speed in depth units per second, at cruise and at full warp.
    pub const CRUISE_SPEED: f64 = 0.14;
    pub const WARP_SPEED: f64 = 1.5;
    /// Seconds of cruise between warps (uniform in this range).
    pub const CRUISE_MIN: f64 = 9.0;
    pub const CRUISE_MAX: f64 = 18.0;
    /// Seconds spent at (or heading to) full warp.
    pub const WARP_HOLD: f64 = 4.0;
    /// Seconds to ramp from cruise to full warp (and back); eased.
    pub const RAMP: f64 = 1.6;
    /// A streak covers the distance travelled in this many seconds.
    pub const STREAK_TIME: f64 = 0.12;
    /// Longest streak, as a fraction of the canvas diagonal (and absolute cap).
    pub const MAX_STREAK_FRAC: f64 = 0.35;
    pub const MAX_STREAK_PX: f64 = 120.0;
    /// Keypress kick (depth units / s) and its cap and decay time.
    pub const KICK: f64 = 0.25;
    pub const KICK_MAX: f64 = 0.8;
    pub const KICK_DECAY: f64 = 0.6;
    /// How strongly full warp tints stars towards WARP_TINT.
    pub const TINT: f64 = 0.55;
    /// Depth brightness curve exponent, and the cutoff below which a star is
    /// not drawn (lets newborn stars fade in rather than pop).
    pub const DEPTH_GAMMA: f64 = 1.4;
    pub const MIN_BRIGHT: f64 = 0.04;
    /// Dimmest end of a streak's tail, relative to its head.
    pub const TAIL_BRIGHT: f64 = 0.15;
}

/// Star colours (picked per star): mostly white, some warm, some cool.
const STAR_COLOURS: [Rgb; 5] = [
    Rgb::new(255, 255, 255),
    Rgb::new(255, 255, 255),
    Rgb::new(255, 236, 200),
    Rgb::new(200, 220, 255),
    Rgb::new(255, 210, 230),
];
const WARP_TINT: Rgb = Rgb::new(150, 190, 255);

fn lerp(a: u8, b: u8, t: f64) -> u8 {
    (a as f64 + (b as f64 - a as f64) * t)
        .round()
        .clamp(0.0, 255.0) as u8
}

fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    Rgb::new(lerp(a.r, b.r, t), lerp(a.g, b.g, t), lerp(a.b, b.b, t))
}

fn scale(c: Rgb, s: f64) -> Rgb {
    let f = |v: u8| (v as f64 * s).round().clamp(0.0, 255.0) as u8;
    Rgb::new(f(c.r), f(c.g), f(c.b))
}

fn smoothstep(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

struct Star {
    x: f64,
    y: f64,
    z: f64,
    colour: u8,
}

pub struct Warp {
    rng: Rng,
    glyphs: GlyphSet,
    /// Canvas size in sub-pixels.
    w: usize,
    h: usize,
    stars: Vec<Star>,
    /// Linear warp ramp 0..1 (eased with smoothstep when used).
    ramp: f64,
    /// Whether we are heading into warp (true) or back to cruise.
    engaged: bool,
    /// Seconds until the next phase change.
    timer: f64,
    /// Extra speed from keypresses.
    kick: f64,
}

impl Warp {
    pub fn new(rng: Rng, glyphs: GlyphSet) -> Self {
        let mut w = Warp {
            rng,
            glyphs,
            w: 0,
            h: 0,
            stars: Vec::new(),
            ramp: 0.0,
            engaged: false,
            timer: 0.0,
            kick: 0.0,
        };
        w.timer = w.cruise_time();
        w
    }

    fn cruise_time(&mut self) -> f64 {
        tune::CRUISE_MIN + (tune::CRUISE_MAX - tune::CRUISE_MIN) * self.rng.random()
    }

    /// Eased warp level, 0 = cruise, 1 = full warp.
    fn level(&self) -> f64 {
        smoothstep(self.ramp)
    }

    fn speed(&self) -> f64 {
        tune::CRUISE_SPEED + (tune::WARP_SPEED - tune::CRUISE_SPEED) * self.level() + self.kick
    }

    fn aspect(&self) -> f64 {
        if self.h == 0 {
            1.0
        } else {
            self.w as f64 / self.h as f64
        }
    }

    fn focal(&self) -> f64 {
        self.h as f64 / 2.0
    }

    fn spawn(&mut self, z: f64) -> Star {
        let a = self.aspect();
        Star {
            x: (self.rng.random() * 2.0 - 1.0) * a,
            y: self.rng.random() * 2.0 - 1.0,
            z,
            colour: self.rng.below(STAR_COLOURS.len()) as u8,
        }
    }

    /// Projected position in sub-pixels relative to the canvas origin.
    fn project(&self, x: f64, y: f64, z: f64) -> (f64, f64) {
        let f = self.focal();
        (
            self.w as f64 / 2.0 + x / z * f,
            self.h as f64 / 2.0 + y / z * f,
        )
    }

    fn on_canvas(&self, (sx, sy): (f64, f64)) -> bool {
        sx >= -1.0 && sy >= -1.0 && sx <= self.w as f64 + 1.0 && sy <= self.h as f64 + 1.0
    }

    /// Draws a line from tail to head, brightening towards the head; length
    /// clipped to `max_len` sub-pixels by pulling the tail in.
    fn streak(px: &mut Pixels, tail: (f64, f64), head: (f64, f64), c: Rgb, max_len: f64) {
        let (mut dx, mut dy) = (head.0 - tail.0, head.1 - tail.1);
        let len = (dx * dx + dy * dy).sqrt();
        if !len.is_finite() {
            return;
        }
        if len > max_len && len > 0.0 {
            let k = max_len / len;
            dx *= k;
            dy *= k;
        }
        let n = dx.abs().max(dy.abs()).ceil().max(1.0) as usize;
        for i in 0..=n {
            let t = i as f64 / n as f64;
            let (x, y) = (head.0 - dx * (1.0 - t), head.1 - dy * (1.0 - t));
            if x < 0.0 || y < 0.0 {
                continue;
            }
            let b = tune::TAIL_BRIGHT + (1.0 - tune::TAIL_BRIGHT) * t;
            px.set(x as usize, y as usize, scale(c, b));
        }
    }
}

impl Animation for Warp {
    fn name(&self) -> &'static str {
        "warp"
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        self.w = cols as usize * jgreet_render::pixels::SUB_X;
        self.h = rows as usize * jgreet_render::pixels::SUB_Y;
        let cells = cols as usize * rows as usize;
        let n = if cells == 0 {
            0
        } else {
            ((cells as f64 * tune::DENSITY).round() as usize)
                .clamp(tune::MIN_STARS, tune::MAX_STARS)
        };
        self.stars.clear();
        for _ in 0..n {
            let z = tune::NEAR + (tune::FAR - tune::NEAR) * self.rng.random();
            let s = self.spawn(z);
            self.stars.push(s);
        }
    }

    fn step(&mut self, dt: f64) {
        let dt = if dt.is_finite() {
            dt.clamp(0.0, 0.1)
        } else {
            0.0
        };

        // Phase machine: cruise -> engage -> hold -> disengage -> cruise.
        self.timer -= dt;
        if self.timer <= 0.0 {
            self.engaged = !self.engaged;
            self.timer = if self.engaged {
                tune::RAMP + tune::WARP_HOLD
            } else {
                self.cruise_time()
            };
        }
        let dir = if self.engaged { 1.0 } else { -1.0 };
        self.ramp = (self.ramp + dir * dt / tune::RAMP).clamp(0.0, 1.0);
        self.kick *= (-dt / tune::KICK_DECAY).exp();

        if self.w == 0 || self.h == 0 {
            return;
        }
        let dz = self.speed() * dt;
        for i in 0..self.stars.len() {
            let s = &self.stars[i];
            let z = s.z - dz;
            let gone = z < tune::NEAR || !self.on_canvas(self.project(s.x, s.y, z));
            if gone {
                let z = tune::FAR - tune::SPAWN_DEPTH * self.rng.random();
                self.stars[i] = self.spawn(z);
            } else {
                self.stars[i].z = z;
            }
        }
    }

    fn poke(&mut self, poke: Poke) {
        match poke {
            Poke::Key => self.kick = (self.kick + tune::KICK).min(tune::KICK_MAX),
            Poke::Cleared => {}
            Poke::AuthOk => {
                if !self.engaged {
                    self.engaged = true;
                    self.timer = tune::RAMP + tune::WARP_HOLD;
                }
            }
            Poke::AuthFailed => {
                if self.engaged {
                    self.engaged = false;
                    self.timer = self.cruise_time();
                }
                self.kick = 0.0;
            }
        }
    }

    fn draw(&self, px: &mut Pixels) {
        if self.w == 0 || self.h == 0 {
            return;
        }
        let level = self.level();
        let trail = self.speed() * tune::STREAK_TIME;
        let diag = ((self.w * self.w + self.h * self.h) as f64).sqrt();
        let max_len = (diag * tune::MAX_STREAK_FRAC).clamp(1.0, tune::MAX_STREAK_PX);
        for s in &self.stars {
            let depth = ((tune::FAR - s.z) / (tune::FAR - tune::NEAR)).clamp(0.0, 1.0);
            let b = depth.powf(tune::DEPTH_GAMMA) * (1.0 + 0.3 * level);
            if b < tune::MIN_BRIGHT {
                continue;
            }
            let base = STAR_COLOURS[s.colour as usize % STAR_COLOURS.len()];
            let c = scale(mix(base, WARP_TINT, tune::TINT * level), b.min(1.0));
            let head = self.project(s.x, s.y, s.z);
            let tail = self.project(s.x, s.y, s.z + trail);
            Self::streak(px, tail, head, c, max_len);
        }
    }

    fn glyphs(&self) -> GlyphSet {
        self.glyphs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(px: &Pixels) -> usize {
        (0..px.height())
            .flat_map(|y| (0..px.width()).map(move |x| (x, y)))
            .filter(|&(x, y)| !px.get(x, y).is_black())
            .count()
    }

    #[test]
    fn survives_odd_sizes() {
        for (c, r) in [
            (0, 0),
            (1, 1),
            (0, 5),
            (5, 0),
            (1, 7),
            (3, 1),
            (80, 25),
            (250, 70),
        ] {
            let mut w = Warp::new(Rng::new(5), GlyphSet::Braille);
            w.resize(c, r);
            for i in 0..400 {
                w.step(if i % 50 == 0 { 0.5 } else { 1.0 / 30.0 });
                if i % 7 == 0 {
                    w.poke(Poke::Key);
                }
                w.draw(&mut Pixels::new(c, r));
            }
            w.poke(Poke::AuthOk);
            w.poke(Poke::AuthFailed);
            w.step(f64::NAN);
            w.step(-1.0);
            w.draw(&mut Pixels::new(c, r));
            assert!(w.stars.len() <= tune::MAX_STARS);
        }
    }

    #[test]
    fn draws_stars() {
        let mut w = Warp::new(Rng::new(11), GlyphSet::Braille);
        w.resize(60, 20);
        for _ in 0..90 {
            w.step(1.0 / 30.0);
        }
        let mut px = Pixels::new(60, 20);
        w.draw(&mut px);
        assert!(lit(&px) > 0);
    }

    #[test]
    fn reaches_warp_and_comes_back() {
        let mut w = Warp::new(Rng::new(3), GlyphSet::Braille);
        w.resize(60, 20);
        let mut peak = 0.0f64;
        let mut t = 0.0;
        while t < tune::CRUISE_MAX + tune::RAMP + 1.0 {
            w.step(1.0 / 30.0);
            peak = peak.max(w.level());
            t += 1.0 / 30.0;
        }
        assert!(peak > 0.99, "warp level peaked at {peak}");
        // And then it drops back to cruise.
        for _ in 0..(30.0 * (tune::WARP_HOLD + 2.0 * tune::RAMP + 1.0)) as usize {
            w.step(1.0 / 30.0);
        }
        assert!(w.level() < 0.01);
    }

    #[test]
    fn warp_streaks_are_longer() {
        let mut w = Warp::new(Rng::new(9), GlyphSet::Braille);
        w.resize(60, 20);
        w.step(0.03);
        let mut cruise = Pixels::new(60, 20);
        w.draw(&mut cruise);
        w.ramp = 1.0;
        let mut warp = Pixels::new(60, 20);
        w.draw(&mut warp);
        assert!(lit(&warp) > lit(&cruise));
    }

    #[test]
    fn ramp_is_smooth() {
        let mut w = Warp::new(Rng::new(1), GlyphSet::Braille);
        w.resize(40, 12);
        let mut prev = w.level();
        for _ in 0..30 * 60 {
            w.step(1.0 / 30.0);
            let l = w.level();
            assert!((l - prev).abs() < 0.05, "jump {prev} -> {l}");
            prev = l;
        }
    }

    #[test]
    fn deterministic() {
        let run = || {
            let mut w = Warp::new(Rng::new(42), GlyphSet::Braille);
            w.resize(30, 10);
            for _ in 0..200 {
                w.step(1.0 / 30.0);
            }
            let mut px = Pixels::new(30, 10);
            w.draw(&mut px);
            (0..px.height())
                .flat_map(|y| (0..px.width()).map(move |x| (x, y)))
                .map(|(x, y)| px.get(x, y))
                .collect::<Vec<_>>()
        };
        assert_eq!(run(), run());
    }

    #[test]
    fn poke_kicks_speed() {
        let mut w = Warp::new(Rng::new(2), GlyphSet::Braille);
        w.resize(20, 8);
        let s0 = w.speed();
        w.poke(Poke::Key);
        assert!(w.speed() > s0);
        for _ in 0..100 {
            w.poke(Poke::Key);
        }
        assert!(w.speed() <= tune::WARP_SPEED + tune::KICK_MAX);
    }
}
