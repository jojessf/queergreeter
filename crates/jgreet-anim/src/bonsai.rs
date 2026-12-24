//! A little tree that grows in a pot, branch by branch, in the spirit of
//! cbonsai: a trunk climbs and sways, shoots split off and curl upwards,
//! and every tip ends in a cloud of leaves. Once grown it rests, fades and
//! a new tree (new shape, maybe a new season) grows. Keypresses make it grow
//! faster for a moment; a failed login turns the leaves to autumn.

use jgreet_render::{GlyphSet, Pixels, Rgb};

use crate::{Animation, Poke, Rng};

mod tune {
    /// Growth steps per second, and the extra a keypress adds while it lasts.
    pub const STEPS_PER_SEC: f64 = 5.6;
    pub const BURST: f64 = 2.0;
    pub const BURST_DECAY: f64 = 0.5;
    /// Trunk length as a fraction of the space above the pot.
    pub const TRUNK_MIN: f64 = 0.35;
    pub const TRUNK_MAX: f64 = 0.6;
    /// Chance per step that a branch of depth d sprouts a shoot: SHOOT / (d+1).
    pub const SHOOT: f64 = 0.22;
    pub const MAX_DEPTH: u8 = 3;
    pub const MAX_BRANCHES: usize = 48;
    /// Shoot angle off its parent (radians) and length vs what the parent
    /// has left.
    pub const SHOOT_ANGLE_MIN: f64 = 0.7;
    pub const SHOOT_ANGLE_MAX: f64 = 1.4;
    pub const SHOOT_LEN_MIN: f64 = 0.6;
    pub const SHOOT_LEN_MAX: f64 = 1.1;
    /// Random turn per step (radians) and pull back towards straight up
    /// (shoots feel half of it, so they spread sideways).
    pub const WOBBLE: f64 = 0.3;
    pub const UPWARD: f64 = 0.06;
    /// Leaf cloud radius at a tip, as a fraction of the pane height, and how
    /// dense it is; chance per step of a small tuft along a shoot.
    pub const LEAF_R_MIN: f64 = 0.06;
    pub const LEAF_R_MAX: f64 = 0.12;
    pub const LEAF_FILL: f64 = 0.75;
    pub const TUFT: f64 = 0.08;
    /// Seconds to admire the grown tree, then to fade it out.
    pub const HOLD: f64 = 8.0;
    pub const FADE: f64 = 1.5;
    /// Pot size as fractions of the pane.
    pub const POT_W: f64 = 0.38;
    pub const POT_H: f64 = 0.14;
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Empty,
    Wood,
    Leaf,
    Pot,
    Soil,
}

#[derive(Clone, Copy)]
enum Season {
    Spring,
    Sakura,
    Autumn,
}

struct Branch {
    x: f64,
    y: f64,
    angle: f64,
    life: u32,
    max_life: u32,
    depth: u8,
}

enum Phase {
    Growing,
    Holding(f64),
    Fading(f64),
}

pub struct Bonsai {
    w: usize,
    h: usize,
    /// What each sub-pixel is, and a per-pixel shade (0..=255) for texture.
    kind: Vec<Kind>,
    shade: Vec<u8>,
    branches: Vec<Branch>,
    pot_top: usize,
    phase: Phase,
    season: Season,
    rng: Rng,
    acc: f64,
    burst: f64,
    glyphs: GlyphSet,
}

impl Bonsai {
    pub fn new(rng: Rng, glyphs: GlyphSet) -> Self {
        Bonsai {
            w: 0,
            h: 0,
            kind: Vec::new(),
            shade: Vec::new(),
            branches: Vec::new(),
            pot_top: 0,
            phase: Phase::Growing,
            season: Season::Spring,
            rng,
            acc: 0.0,
            burst: 0.0,
            glyphs,
        }
    }

    fn put(&mut self, x: isize, y: isize, k: Kind) {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h {
            return;
        }
        let i = y as usize * self.w + x as usize;
        // Leaves never cover the pot; wood never covers leaves.
        match (self.kind[i], k) {
            (Kind::Pot | Kind::Soil, _) | (Kind::Leaf, Kind::Wood) => {}
            _ => {
                self.kind[i] = k;
                self.shade[i] = self.rng.below(256) as u8;
            }
        }
    }

    /// Clears the canvas and plants a new tree: pot, soil, trunk.
    fn plant(&mut self) {
        self.kind.fill(Kind::Empty);
        self.branches.clear();
        self.phase = Phase::Growing;
        self.season = match self.rng.below(3) {
            0 => Season::Spring,
            1 => Season::Sakura,
            _ => Season::Autumn,
        };
        let (w, h) = (self.w, self.h);
        if w < 8 || h < 12 {
            return; // too small to bother; draws nothing
        }
        // Pot: a trapezoid, wide at the top, along the bottom edge.
        let pot_h = ((h as f64 * tune::POT_H).round() as usize).max(3);
        let top_w = ((w as f64 * tune::POT_W).round() as usize).max(6);
        self.pot_top = h - pot_h;
        for row in 0..pot_h {
            let inset = row * top_w / (pot_h * 6).max(1);
            let half = (top_w / 2).saturating_sub(inset);
            let y = (self.pot_top + row) as isize;
            for x in (w / 2).saturating_sub(half)..(w / 2 + half).min(w) {
                let k = if row == 0 { Kind::Soil } else { Kind::Pot };
                let i = y as usize * w + x;
                self.kind[i] = k;
                self.shade[i] = self.rng.below(256) as u8;
            }
        }
        let room = self.pot_top as f64;
        let len =
            room * (tune::TRUNK_MIN + (tune::TRUNK_MAX - tune::TRUNK_MIN) * self.rng.random());
        let life = (len as u32).max(3);
        // The trunk's base sits right on the soil.
        let base = (self.pot_top - 1) as isize;
        self.put(w as isize / 2, base, Kind::Wood);
        self.put(w as isize / 2 + 1, base, Kind::Wood);
        self.branches.push(Branch {
            x: w as f64 / 2.0,
            y: self.pot_top as f64 - 1.0,
            angle: -std::f64::consts::FRAC_PI_2 + (self.rng.random() - 0.5) * 0.4,
            life,
            max_life: life,
            depth: 0,
        });
    }

    fn leaves(&mut self, cx: f64, cy: f64, scale: f64) {
        let spread = tune::LEAF_R_MIN + (tune::LEAF_R_MAX - tune::LEAF_R_MIN) * self.rng.random();
        let r = (self.h as f64 * spread * scale).max(1.0);
        let ri = r.ceil() as isize;
        for dy in -ri..=ri {
            for dx in -ri..=ri {
                let d = ((dx * dx + dy * dy) as f64).sqrt();
                if d <= r && self.rng.random() < tune::LEAF_FILL {
                    self.put(cx as isize + dx, cy as isize + dy, Kind::Leaf);
                }
            }
        }
    }

    /// One growth step for every live branch.
    fn grow(&mut self) {
        let up = -std::f64::consts::FRAC_PI_2;
        let mut i = 0;
        while i < self.branches.len() {
            let (x, y, depth, done) = {
                let b = &mut self.branches[i];
                b.angle += (self.rng.random() - 0.5) * tune::WOBBLE;
                let pull = if b.depth == 0 {
                    tune::UPWARD
                } else {
                    tune::UPWARD / 2.0
                };
                b.angle += (up - b.angle) * pull;
                b.x += b.angle.cos();
                b.y += b.angle.sin();
                b.life = b.life.saturating_sub(1);
                let gone =
                    b.x < 0.0 || b.y < 0.0 || b.x >= self.w as f64 || b.y >= self.pot_top as f64;
                (b.x, b.y, b.depth, gone || b.life == 0)
            };
            let (life, angle, max_life) = {
                let b = &self.branches[i];
                (b.life, b.angle, b.max_life)
            };
            let thick = depth == 0 && life * 2 > max_life;
            self.put(x as isize, y as isize, Kind::Wood);
            if thick {
                self.put(x as isize + 1, y as isize, Kind::Wood);
            }
            // Sprout a shoot off to one side, shorter than what's left.
            if depth < tune::MAX_DEPTH
                && life > 4
                && self.branches.len() < tune::MAX_BRANCHES
                && self.rng.random() < tune::SHOOT / (depth as f64 + 1.0)
            {
                let side = if self.rng.below(2) == 0 { -1.0 } else { 1.0 };
                let len = tune::SHOOT_LEN_MIN
                    + (tune::SHOOT_LEN_MAX - tune::SHOOT_LEN_MIN) * self.rng.random();
                let shoot = ((life as f64 * len) as u32).max(3);
                let turn = tune::SHOOT_ANGLE_MIN
                    + (tune::SHOOT_ANGLE_MAX - tune::SHOOT_ANGLE_MIN) * self.rng.random();
                self.branches.push(Branch {
                    x,
                    y,
                    angle: angle + side * turn,
                    life: shoot,
                    max_life: shoot,
                    depth: depth + 1,
                });
            }
            if depth > 0 && !done && self.rng.random() < tune::TUFT {
                self.leaves(x, y, 0.4);
            }
            if done {
                self.leaves(x, y, 1.0);
                self.branches.swap_remove(i);
            } else {
                i += 1;
            }
        }
    }

    fn colour(&self, k: Kind, shade: u8) -> Option<Rgb> {
        let s = shade as f64 / 255.0;
        let pick = |a: (f64, f64, f64), b: (f64, f64, f64)| {
            Rgb::new(
                (a.0 + (b.0 - a.0) * s) as u8,
                (a.1 + (b.1 - a.1) * s) as u8,
                (a.2 + (b.2 - a.2) * s) as u8,
            )
        };
        Some(match k {
            Kind::Empty => return None,
            Kind::Wood => pick((90.0, 55.0, 30.0), (130.0, 85.0, 50.0)),
            Kind::Soil => pick((55.0, 35.0, 22.0), (80.0, 52.0, 32.0)),
            Kind::Pot => pick((150.0, 75.0, 50.0), (185.0, 100.0, 70.0)),
            Kind::Leaf => match self.season {
                Season::Spring => pick((50.0, 150.0, 55.0), (120.0, 215.0, 90.0)),
                Season::Sakura => pick((225.0, 130.0, 180.0), (255.0, 190.0, 220.0)),
                Season::Autumn => pick((210.0, 90.0, 30.0), (250.0, 170.0, 60.0)),
            },
        })
    }
}

impl Animation for Bonsai {
    fn name(&self) -> &'static str {
        "bonsai"
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        self.w = cols as usize * jgreet_render::pixels::SUB_X;
        self.h = rows as usize * jgreet_render::pixels::SUB_Y;
        self.kind = vec![Kind::Empty; self.w * self.h];
        self.shade = vec![0; self.w * self.h];
        self.plant();
    }

    fn step(&mut self, dt: f64) {
        let dt = dt.clamp(0.0, 0.1);
        self.burst *= (-dt / tune::BURST_DECAY).exp();
        match self.phase {
            Phase::Growing => {
                self.acc += dt * tune::STEPS_PER_SEC * (1.0 + tune::BURST * self.burst);
                // Bounded work per frame, whatever the rate.
                let mut n = 0;
                while self.acc >= 1.0 && n < 64 {
                    self.acc -= 1.0;
                    n += 1;
                    self.grow();
                }
                if self.branches.is_empty() {
                    self.acc = 0.0;
                    self.phase = Phase::Holding(0.0);
                }
            }
            Phase::Holding(t) => {
                let t = t + dt;
                self.phase = if t >= tune::HOLD {
                    Phase::Fading(0.0)
                } else {
                    Phase::Holding(t)
                };
            }
            Phase::Fading(t) => {
                let t = t + dt;
                if t >= tune::FADE {
                    self.plant();
                } else {
                    self.phase = Phase::Fading(t);
                }
            }
        }
    }

    fn poke(&mut self, poke: Poke) {
        match poke {
            Poke::Key => self.burst = 1.0,
            Poke::AuthFailed => self.season = Season::Autumn,
            Poke::AuthOk | Poke::Cleared => {}
        }
    }

    fn draw(&self, px: &mut Pixels) {
        let fade = match self.phase {
            Phase::Fading(t) => (1.0 - t / tune::FADE).clamp(0.0, 1.0),
            _ => 1.0,
        };
        for y in 0..self.h {
            for x in 0..self.w {
                let i = y * self.w + x;
                let Some(c) = self.colour(self.kind[i], self.shade[i]) else {
                    continue;
                };
                // The pot stays; the tree fades.
                let f = if matches!(self.kind[i], Kind::Pot | Kind::Soil) {
                    1.0
                } else {
                    fade
                };
                let c = Rgb::new(
                    (c.r as f64 * f) as u8,
                    (c.g as f64 * f) as u8,
                    (c.b as f64 * f) as u8,
                );
                if !c.is_black() {
                    px.set(x, y, c);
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
    fn grows_a_tree_then_starts_over() {
        let mut b = Bonsai::new(Rng::new(11), GlyphSet::Blocks);
        b.resize(34, 9);
        for _ in 0..400 {
            b.step(0.05);
        }
        // Wood and leaves appeared at some point, pot is there.
        assert!(b.kind.contains(&Kind::Pot));
        let mut saw_leaf = b.kind.contains(&Kind::Leaf);
        let mut restarted = false;
        for _ in 0..600 {
            b.step(0.05);
            saw_leaf |= b.kind.contains(&Kind::Leaf);
            restarted |= matches!(b.phase, Phase::Growing) && !b.kind.contains(&Kind::Leaf);
        }
        assert!(saw_leaf, "no leaves ever grew");
        assert!(restarted, "never replanted");
        b.poke(Poke::AuthFailed);
        let mut px = Pixels::new(34, 9);
        b.draw(&mut px);
        assert!((0..px.height()).any(|y| (0..px.width()).any(|x| !px.get(x, y).is_black())));
        assert!(b.branches.len() <= tune::MAX_BRANCHES);
    }

    #[test]
    fn survives_tiny_and_empty() {
        for (c, r) in [(0, 0), (1, 1), (3, 2), (0, 9), (34, 0)] {
            let mut b = Bonsai::new(Rng::new(2), GlyphSet::Blocks);
            b.resize(c, r);
            for _ in 0..50 {
                b.step(0.1);
            }
            b.poke(Poke::Key);
            b.draw(&mut Pixels::new(c, r));
        }
    }
}
