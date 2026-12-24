//! `anim = "bonsai-sakura"`: the cherry-blossom sibling of [`crate::Bonsai`].
//! A dark trunk climbs out of a glazed pot, forks into wide spreading limbs
//! (somei-yoshino style) and every tip bursts into a clump of pink-white
//! blossom, lit from the upper left. Petals come loose and drift down on a
//! wandering wind, settle on the pot or the ground and fade. Once the tree
//! has had its moment it fades and a new one grows. A keypress sends a little
//! gust through the canopy; a failed login shakes loose a flurry.
//!
//! An original take on the look of csakura (realstrawhat/csakura); no code
//! from it is used.

use jgreet_render::{GlyphSet, Pixels, Rgb};

use crate::{Animation, Poke, Rng};

mod tune {
    /// Growth steps per second.
    pub const STEPS_PER_SEC: f64 = 7.0;
    /// Trunk length as a fraction of the space above the pot.
    pub const TRUNK_MIN: f64 = 0.22;
    pub const TRUNK_MAX: f64 = 0.36;
    /// Main limbs the trunk forks into (min, extra random), their spread
    /// either side of straight up (radians) and length vs the space above
    /// the pot.
    pub const FORK_MIN: usize = 2;
    pub const FORK_EXTRA: usize = 2;
    pub const SPREAD: f64 = 1.1;
    /// How far outer limbs reach sideways, as a fraction of the pane width.
    pub const REACH: f64 = 0.3;
    pub const LIMB_MIN: f64 = 0.32;
    pub const LIMB_MAX: f64 = 0.5;
    /// Chance per step of a side limb off the upper part of the trunk.
    pub const SIDE_LIMB: f64 = 0.1;
    /// Chance per step that a limb/twig of depth d sprouts: SHOOT / d.
    pub const SHOOT: f64 = 0.2;
    pub const MAX_DEPTH: u8 = 3;
    pub const MAX_BRANCHES: usize = 64;
    pub const SHOOT_ANGLE_MIN: f64 = 0.5;
    pub const SHOOT_ANGLE_MAX: f64 = 1.1;
    pub const SHOOT_LEN_MIN: f64 = 0.5;
    pub const SHOOT_LEN_MAX: f64 = 0.9;
    /// Random turn per step and pull towards each branch's aim.
    pub const WOBBLE: f64 = 0.28;
    pub const PULL: f64 = 0.08;
    /// Blossom clump radius at a tip, as a fraction of the pane height; how
    /// many lobes make a clump and how densely they fill; chance per step of
    /// a small tuft along a limb.
    pub const BLOOM_R_MIN: f64 = 0.06;
    pub const BLOOM_R_MAX: f64 = 0.11;
    pub const LOBES: usize = 7;
    pub const BLOOM_FILL: f64 = 0.8;
    pub const TUFT: f64 = 0.14;
    /// Seconds in full bloom (shedding petals), then to fade the tree out.
    pub const HOLD: f64 = 22.0;
    pub const FADE: f64 = 2.0;
    /// Pot size as fractions of the pane.
    pub const POT_W: f64 = 0.3;
    pub const POT_H: f64 = 0.1;
    /// Petals shed per second per sub-pixel column of width, the share that
    /// drift in from above instead, and the chance a shed petal leaves a gap.
    pub const SHED: f64 = 0.05;
    pub const AMBIENT: f64 = 0.2;
    pub const THIN: f64 = 0.3;
    /// At most one petal per this many sub-pixels of pane.
    pub const PETAL_AREA: usize = 24;
    pub const MAX_PETALS: usize = 400;
    /// Fall speed (sub-pixels/s), sideways flutter and wind push.
    pub const FALL: f64 = 7.0;
    pub const FLUTTER: f64 = 4.0;
    pub const WIND_PX: f64 = 10.0;
    /// Seconds a settled petal takes to fade.
    pub const SETTLE: f64 = 4.0;
    /// Keypress gust strength (wind units), how fast it dies, petals shaken.
    pub const GUST: f64 = 1.4;
    pub const GUST_DECAY: f64 = 0.8;
    pub const GUST_PETALS: usize = 6;
    pub const FLURRY_PETALS: usize = 40;
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Empty,
    Wood,
    Bloom,
    Pot,
    Soil,
}

struct Branch {
    x: f64,
    y: f64,
    angle: f64,
    /// The heading this branch is pulled towards.
    aim: f64,
    life: u32,
    max_life: u32,
    depth: u8,
}

struct Petal {
    x: f64,
    y: f64,
    /// Own fall speed multiplier, tumble phase and rate.
    fall: f64,
    spin: f64,
    spin_rate: f64,
    shade: u8,
    /// Seconds since it settled; negative while still falling.
    landed: f64,
}

enum Phase {
    Growing,
    Holding(f64),
    Fading(f64),
}

const UP: f64 = -std::f64::consts::FRAC_PI_2;

pub struct BonsaiSakura {
    w: usize,
    h: usize,
    kind: Vec<Kind>,
    shade: Vec<u8>,
    /// Indices of blossom sub-pixels (may hold stale or repeated entries).
    blooms: Vec<usize>,
    branches: Vec<Branch>,
    petals: Vec<Petal>,
    pot_top: usize,
    phase: Phase,
    rng: Rng,
    acc: f64,
    shed_acc: f64,
    /// Seconds since start, the tree's prevailing wind, wind phases, gust.
    t: f64,
    base_wind: f64,
    wind_phase: (f64, f64),
    gust: f64,
    gust_dir: f64,
    /// Canopy shimmer phase.
    sway: f64,
    glyphs: GlyphSet,
}

/// Blossom colour for shade `s` (0..=255): deep rose, pink, near white.
fn blossom(s: u8) -> Rgb {
    const STOPS: [(f64, f64, f64); 3] = [
        (175.0, 62.0, 112.0),
        (240.0, 145.0, 188.0),
        (255.0, 232.0, 242.0),
    ];
    let t = s as f64 / 255.0 * 2.0;
    let (a, b, f) = if t < 1.0 {
        (STOPS[0], STOPS[1], t)
    } else {
        (STOPS[1], STOPS[2], t - 1.0)
    };
    Rgb::new(
        (a.0 + (b.0 - a.0) * f) as u8,
        (a.1 + (b.1 - a.1) * f) as u8,
        (a.2 + (b.2 - a.2) * f) as u8,
    )
}

fn scale(c: Rgb, f: f64) -> Rgb {
    let f = f.clamp(0.0, 1.0);
    Rgb::new(
        (c.r as f64 * f) as u8,
        (c.g as f64 * f) as u8,
        (c.b as f64 * f) as u8,
    )
}

impl BonsaiSakura {
    pub fn new(rng: Rng, glyphs: GlyphSet) -> Self {
        BonsaiSakura {
            w: 0,
            h: 0,
            kind: Vec::new(),
            shade: Vec::new(),
            blooms: Vec::new(),
            branches: Vec::new(),
            petals: Vec::new(),
            pot_top: 0,
            phase: Phase::Growing,
            rng,
            acc: 0.0,
            shed_acc: 0.0,
            t: 0.0,
            base_wind: 0.0,
            wind_phase: (0.0, 0.0),
            gust: 0.0,
            gust_dir: 1.0,
            sway: 0.0,
            glyphs,
        }
    }

    fn put(&mut self, x: isize, y: isize, k: Kind, shade: u8) {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h {
            return;
        }
        let i = y as usize * self.w + x as usize;
        // Blossom never covers the pot; wood never covers blossom.
        match (self.kind[i], k) {
            (Kind::Pot | Kind::Soil, _) | (Kind::Bloom, Kind::Wood) => {}
            _ => {
                if k == Kind::Bloom && self.kind[i] != Kind::Bloom {
                    self.blooms.push(i);
                }
                self.kind[i] = k;
                self.shade[i] = shade;
            }
        }
    }

    fn wood(&mut self, x: isize, y: isize) {
        let s = self.rng.below(256) as u8;
        self.put(x, y, Kind::Wood, s);
    }

    /// Clears the tree and plants a new one: pot, soil, trunk.
    fn plant(&mut self) {
        self.kind.fill(Kind::Empty);
        self.blooms.clear();
        self.branches.clear();
        self.phase = Phase::Growing;
        self.acc = 0.0;
        self.base_wind = (self.rng.random() - 0.5) * 0.8;
        self.wind_phase = (
            self.rng.random() * std::f64::consts::TAU,
            self.rng.random() * std::f64::consts::TAU,
        );
        let (w, h) = (self.w, self.h);
        if w < 8 || h < 12 {
            self.pot_top = h;
            return; // too small for a tree; petals only
        }
        // A shallow glazed pot, wide at the top, on the bottom edge.
        let pot_h = ((h as f64 * tune::POT_H).round() as usize).max(3);
        let top_w = ((w as f64 * tune::POT_W).round() as usize).max(6);
        self.pot_top = h - pot_h;
        for row in 0..pot_h {
            let inset = row * top_w / (pot_h * 5).max(1);
            let half = (top_w / 2).saturating_sub(inset);
            for x in (w / 2).saturating_sub(half)..(w / 2 + half).min(w) {
                let i = (self.pot_top + row) * w + x;
                self.kind[i] = if row == 0 { Kind::Soil } else { Kind::Pot };
                // Glaze is lighter near the rim.
                let s = (self.rng.below(120) + (pot_h - row) * 120 / pot_h) as u8;
                self.shade[i] = s;
            }
        }
        let room = self.pot_top as f64;
        let len =
            room * (tune::TRUNK_MIN + (tune::TRUNK_MAX - tune::TRUNK_MIN) * self.rng.random());
        let life = (len as u32).max(3);
        let lean = (self.rng.random() - 0.5) * 0.3;
        let base = self.pot_top as isize - 1;
        for dx in -1..=1 {
            self.wood(w as isize / 2 + dx, base);
        }
        self.branches.push(Branch {
            x: w as f64 / 2.0,
            y: self.pot_top as f64 - 1.0,
            angle: UP + lean,
            aim: UP + lean * 0.5,
            life,
            max_life: life,
            depth: 0,
        });
    }

    /// A clump of blossom around (cx, cy): a few overlapping lobes, lit from
    /// the upper left.
    fn bloom(&mut self, cx: f64, cy: f64, size: f64) {
        let spread =
            tune::BLOOM_R_MIN + (tune::BLOOM_R_MAX - tune::BLOOM_R_MIN) * self.rng.random();
        let r = (self.h as f64 * spread * size).max(1.0);
        for lobe in 0..tune::LOBES {
            let (ox, oy, lr) = if lobe == 0 {
                (0.0, 0.0, r * 0.7)
            } else {
                let a = self.rng.random() * std::f64::consts::TAU;
                let d = r * (0.3 + 0.6 * self.rng.random());
                (
                    a.cos() * d * 1.2,
                    a.sin() * d * 0.7,
                    r * (0.25 + 0.3 * self.rng.random()),
                )
            };
            let (lx, ly) = (cx + ox, cy + oy);
            let ri = lr.ceil() as isize;
            for dy in -ri..=ri {
                for dx in -ri..=ri {
                    let d = ((dx * dx + dy * dy) as f64).sqrt();
                    if d > lr || self.rng.random() >= tune::BLOOM_FILL {
                        continue;
                    }
                    // Brighter towards the upper left of the whole clump.
                    let (px, py) = (lx + dx as f64 - cx, ly + dy as f64 - cy);
                    let light = -(px + py) / (2.0 * r);
                    let s = 120.0 + light * 110.0 + (self.rng.random() - 0.5) * 110.0;
                    self.put(
                        lx as isize + dx,
                        ly as isize + dy,
                        Kind::Bloom,
                        s.clamp(0.0, 255.0) as u8,
                    );
                }
            }
        }
    }

    fn push_branch(&mut self, x: f64, y: f64, angle: f64, aim: f64, life: u32, depth: u8) {
        if self.branches.len() < tune::MAX_BRANCHES {
            self.branches.push(Branch {
                x,
                y,
                angle,
                aim,
                life,
                max_life: life,
                depth,
            });
        }
    }

    /// The trunk splits into spreading limbs.
    fn fork(&mut self, x: f64, y: f64) {
        let n = tune::FORK_MIN + self.rng.below(tune::FORK_EXTRA + 1);
        let room = self.pot_top as f64;
        for k in 0..n {
            let f = if n > 1 {
                k as f64 / (n - 1) as f64 * 2.0 - 1.0
            } else {
                0.0
            };
            let aim = UP + f * tune::SPREAD + (self.rng.random() - 0.5) * 0.3;
            // Middle limbs reach up; outer ones stretch out to fill a wide
            // pane, as far as the height allows.
            let up =
                room * (tune::LIMB_MIN + (tune::LIMB_MAX - tune::LIMB_MIN) * self.rng.random());
            let out = (self.w as f64 * tune::REACH).min(room * 1.1) * f.abs();
            let len = up.max(out) * (0.85 + 0.15 * self.rng.random());
            self.push_branch(x, y, aim, aim, (len as u32).max(3), 1);
        }
    }

    /// One growth step for every live branch.
    fn grow(&mut self) {
        let mut i = 0;
        while i < self.branches.len() {
            let (x, y, angle, life, max_life, depth, gone) = {
                let b = &mut self.branches[i];
                b.angle += (self.rng.random() - 0.5) * tune::WOBBLE;
                b.angle += (b.aim - b.angle) * tune::PULL;
                b.x += b.angle.cos();
                b.y += b.angle.sin();
                b.life = b.life.saturating_sub(1);
                let gone =
                    b.x < 0.0 || b.y < 0.0 || b.x >= self.w as f64 || b.y >= self.pot_top as f64;
                (b.x, b.y, b.angle, b.life, b.max_life, b.depth, gone)
            };
            let done = gone || life == 0;
            let (xi, yi) = (x as isize, y as isize);
            // Thick at the base, tapering: trunk 3 -> 2, limbs 2 -> 1.
            let width = match depth {
                0 => 2 + usize::from(life * 3 > max_life * 2),
                1 => 1 + usize::from(life * 2 > max_life),
                _ => 1,
            };
            for dx in 0..width as isize {
                self.wood(xi + dx - (width as isize - 1) / 2, yi);
            }
            match depth {
                0 => {
                    if done {
                        self.fork(x, y);
                    } else if life * 2 < max_life && self.rng.random() < tune::SIDE_LIMB {
                        let side = if self.rng.below(2) == 0 { -1.0 } else { 1.0 };
                        let aim = UP + side * tune::SPREAD * (1.0 + 0.2 * self.rng.random());
                        let len = self.pot_top as f64 * tune::LIMB_MIN * 0.8;
                        self.push_branch(x, y, aim, aim, (len as u32).max(3), 1);
                    }
                }
                _ => {
                    if depth < tune::MAX_DEPTH
                        && life > 3
                        && self.rng.random() < tune::SHOOT / depth as f64
                    {
                        let side = if self.rng.below(2) == 0 { -1.0 } else { 1.0 };
                        let len = tune::SHOOT_LEN_MIN
                            + (tune::SHOOT_LEN_MAX - tune::SHOOT_LEN_MIN) * self.rng.random();
                        let turn = tune::SHOOT_ANGLE_MIN
                            + (tune::SHOOT_ANGLE_MAX - tune::SHOOT_ANGLE_MIN) * self.rng.random();
                        let a = angle + side * turn;
                        // Twigs keep their heading but lean a little skywards.
                        let aim = a + (UP - a) * 0.3;
                        let shoot = ((life as f64 * len) as u32).max(3);
                        self.push_branch(x, y, a, aim, shoot, depth + 1);
                    }
                    if !done && life * 2 < max_life && self.rng.random() < tune::TUFT {
                        self.bloom(x, y, 0.45);
                    }
                    if done {
                        let size = if depth == 1 { 1.2 } else { 0.8 };
                        self.bloom(x, y, size);
                    }
                }
            }
            if done {
                self.branches.swap_remove(i);
            } else {
                i += 1;
            }
        }
    }

    fn wind(&self) -> f64 {
        let (p1, p2) = self.wind_phase;
        self.base_wind
            + 0.45 * (self.t * 0.23 + p1).sin()
            + 0.25 * (self.t * 0.71 + p2).sin()
            + self.gust * self.gust_dir
    }

    fn max_petals(&self) -> usize {
        (self.w * self.h / tune::PETAL_AREA).min(tune::MAX_PETALS)
    }

    /// Lets one petal go: from the canopy if there is one (sometimes leaving
    /// a gap), else drifting in from above the pane.
    fn shed(&mut self, from_tree: bool) {
        if self.w == 0 || self.h == 0 || self.petals.len() >= self.max_petals() {
            return;
        }
        let mut src = None;
        if from_tree {
            for _ in 0..4 {
                if self.blooms.is_empty() {
                    break;
                }
                let j = self.rng.below(self.blooms.len());
                let i = self.blooms[j];
                if self.kind[i] == Kind::Bloom {
                    src = Some(i);
                    break;
                }
                self.blooms.swap_remove(j);
            }
        }
        let (x, y, shade) = match src {
            Some(i) => {
                let shade = self.shade[i];
                if self.rng.random() < tune::THIN {
                    self.kind[i] = Kind::Empty;
                }
                ((i % self.w) as f64, (i / self.w) as f64, shade)
            }
            None => (
                self.rng.random() * self.w as f64,
                -1.0,
                (90 + self.rng.below(166)) as u8,
            ),
        };
        let petal = Petal {
            x,
            y,
            fall: 0.7 + 0.6 * self.rng.random(),
            spin: self.rng.random() * std::f64::consts::TAU,
            spin_rate: 2.0 + 3.0 * self.rng.random(),
            shade,
            landed: -1.0,
        };
        self.petals.push(petal);
    }

    fn solid(&self, x: f64, y: f64) -> bool {
        if x < 0.0 || y < 0.0 {
            return false;
        }
        let (x, y) = (x as usize, y as usize);
        x < self.w && y < self.h && matches!(self.kind[y * self.w + x], Kind::Pot | Kind::Soil)
    }

    fn move_petals(&mut self, dt: f64) {
        let wind = self.wind() * tune::WIND_PX;
        let floor = self.h as f64 - 1.0;
        let edge = self.w as f64 + 2.0;
        let mut petals = std::mem::take(&mut self.petals);
        petals.retain_mut(|p| {
            if p.landed >= 0.0 {
                p.landed += dt;
                return p.landed < tune::SETTLE;
            }
            p.spin += p.spin_rate * dt;
            // Tumbling edge-on falls faster than drifting face-down.
            let vy = tune::FALL * p.fall * (0.6 + 0.4 * p.spin.sin().abs());
            let vx = wind * (1.4 - p.fall * 0.5) + tune::FLUTTER * p.spin.cos();
            p.x += vx * dt;
            p.y += vy * dt;
            if p.x < -2.0 || p.x > edge {
                return false;
            }
            if p.y >= floor {
                p.y = floor;
                p.landed = 0.0;
            } else if self.solid(p.x, p.y + 1.0) || self.solid(p.x, p.y) {
                p.landed = 0.0;
            }
            true
        });
        self.petals = petals;
    }
}

impl Animation for BonsaiSakura {
    fn name(&self) -> &'static str {
        "bonsai-sakura"
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        self.w = cols as usize * jgreet_render::pixels::SUB_X;
        self.h = rows as usize * jgreet_render::pixels::SUB_Y;
        self.kind = vec![Kind::Empty; self.w * self.h];
        self.shade = vec![0; self.w * self.h];
        self.petals.clear();
        self.plant();
    }

    fn step(&mut self, dt: f64) {
        let dt = dt.clamp(0.0, 0.1);
        self.t += dt;
        self.gust *= (-dt / tune::GUST_DECAY).exp();
        self.sway += dt * (0.8 + self.wind().abs());
        match self.phase {
            Phase::Growing => {
                self.acc += dt * tune::STEPS_PER_SEC;
                let mut n = 0;
                while self.acc >= 1.0 && n < 16 {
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
        // Shedding: busier in a gust, none once the tree is fading.
        let rate = tune::SHED * self.w as f64 * (1.0 + self.gust);
        self.shed_acc += dt * rate;
        let mut n = 0;
        while self.shed_acc >= 1.0 && n < 8 {
            self.shed_acc -= 1.0;
            n += 1;
            let ambient = self.rng.random() < tune::AMBIENT;
            let tree = !ambient && !matches!(self.phase, Phase::Fading(_));
            if tree && self.blooms.is_empty() {
                continue; // nothing in bloom yet; keep the sky quiet
            }
            self.shed(tree);
        }
        self.shed_acc = self.shed_acc.min(1.0);
        self.move_petals(dt);
    }

    fn poke(&mut self, poke: Poke) {
        let petals = match poke {
            Poke::Key => tune::GUST_PETALS,
            Poke::AuthFailed => tune::FLURRY_PETALS,
            Poke::AuthOk | Poke::Cleared => return,
        };
        if self.gust < 0.3 {
            self.gust_dir = if self.wind() < 0.0 { -1.0 } else { 1.0 };
        }
        self.gust = (self.gust + tune::GUST).min(tune::GUST * 2.0);
        for _ in 0..petals {
            self.shed(true);
        }
    }

    fn draw(&self, px: &mut Pixels) {
        let fade = match self.phase {
            Phase::Fading(t) => 1.0 - t / tune::FADE,
            _ => 1.0,
        };
        for y in 0..self.h.min(px.height()) {
            for x in 0..self.w.min(px.width()) {
                let i = y * self.w + x;
                let s = self.shade[i] as f64 / 255.0;
                let mix = |a: (f64, f64, f64), b: (f64, f64, f64)| {
                    Rgb::new(
                        (a.0 + (b.0 - a.0) * s) as u8,
                        (a.1 + (b.1 - a.1) * s) as u8,
                        (a.2 + (b.2 - a.2) * s) as u8,
                    )
                };
                let c = match self.kind[i] {
                    Kind::Empty => continue,
                    Kind::Wood => scale(mix((48.0, 32.0, 34.0), (88.0, 60.0, 56.0)), fade),
                    Kind::Bloom => {
                        let shimmer =
                            0.9 + 0.1 * (x as f64 * 0.3 + y as f64 * 0.17 + self.sway).sin();
                        scale(blossom(self.shade[i]), fade * shimmer)
                    }
                    Kind::Soil => mix((44.0, 32.0, 26.0), (66.0, 48.0, 36.0)),
                    Kind::Pot => mix((38.0, 48.0, 88.0), (82.0, 98.0, 150.0)),
                };
                if !c.is_black() {
                    px.set(x, y, c);
                }
            }
        }
        for p in &self.petals {
            if p.x < 0.0 || p.y < 0.0 {
                continue;
            }
            let f = if p.landed >= 0.0 {
                0.85 * (1.0 - p.landed / tune::SETTLE)
            } else {
                1.0
            };
            let c = scale(blossom(p.shade), f);
            if c.is_black() {
                continue;
            }
            let (x, y) = (p.x as usize, p.y as usize);
            px.set(x, y, c);
            // Face-on, a petal shows a little wider.
            if p.landed < 0.0 && p.spin.sin().abs() < 0.35 {
                px.set(x + 1, y, scale(c, 0.6));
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

    fn lit(px: &Pixels) -> usize {
        (0..px.height())
            .flat_map(|y| (0..px.width()).map(move |x| (x, y)))
            .filter(|&(x, y)| !px.get(x, y).is_black())
            .count()
    }

    #[test]
    fn blooms_sheds_and_starts_over() {
        let mut s = BonsaiSakura::new(Rng::new(7), GlyphSet::Blocks);
        s.resize(60, 20);
        let mut saw_bloom = false;
        let mut saw_landed = false;
        let mut replanted = false;
        let mut max_petals = 0;
        for i in 0..30 * 60 {
            s.step(1.0 / 30.0);
            if i % 90 == 0 {
                s.poke(Poke::Key);
            }
            let blooming = s.kind.contains(&Kind::Bloom);
            if saw_bloom && matches!(s.phase, Phase::Growing) && !blooming {
                replanted = true;
            }
            saw_bloom |= blooming;
            saw_landed |= s.petals.iter().any(|p| p.landed >= 0.0);
            max_petals = max_petals.max(s.petals.len());
        }
        assert!(saw_bloom, "never bloomed");
        assert!(saw_landed, "no petal ever settled");
        assert!(replanted, "never replanted");
        assert!(max_petals > 0 && max_petals <= s.max_petals());
        assert!(s.branches.len() <= tune::MAX_BRANCHES);
        let mut px = Pixels::new(60, 20);
        s.draw(&mut px);
        assert!(lit(&px) > 0);
    }

    #[test]
    fn draws_a_pink_tree_after_a_while() {
        let mut s = BonsaiSakura::new(Rng::new(3), GlyphSet::Blocks);
        s.resize(50, 15);
        for _ in 0..30 * 12 {
            s.step(1.0 / 30.0);
        }
        let mut px = Pixels::new(50, 15);
        s.draw(&mut px);
        let pink = (0..px.height())
            .flat_map(|y| (0..px.width()).map(move |x| (x, y)))
            .map(|(x, y)| px.get(x, y))
            .filter(|c| c.r > 150 && c.r > c.g + 30)
            .count();
        assert!(pink > 20, "only {pink} pink sub-pixels");
    }

    #[test]
    fn deterministic() {
        let run = || {
            let mut s = BonsaiSakura::new(Rng::new(42), GlyphSet::Blocks);
            s.resize(40, 16);
            for i in 0..300 {
                s.step(0.033);
                if i == 100 {
                    s.poke(Poke::AuthFailed);
                }
            }
            let mut px = Pixels::new(40, 16);
            s.draw(&mut px);
            (0..px.height())
                .flat_map(|y| (0..px.width()).map(move |x| (x, y)))
                .map(|(x, y)| px.get(x, y))
                .collect::<Vec<_>>()
        };
        assert!(run() == run());
    }

    #[test]
    fn survives_tiny_and_empty() {
        for (c, r) in [(0, 0), (1, 1), (3, 2), (0, 9), (34, 0), (8, 3), (80, 25)] {
            let mut s = BonsaiSakura::new(Rng::new(2), GlyphSet::Blocks);
            s.resize(c, r);
            for i in 0..400 {
                s.step(0.1);
                if i % 50 == 0 {
                    s.poke(Poke::Key);
                    s.poke(Poke::AuthFailed);
                    s.poke(Poke::AuthOk);
                }
                if i % 100 == 0 {
                    s.draw(&mut Pixels::new(c, r));
                }
            }
            // A canvas of a different size than the animation thinks.
            s.draw(&mut Pixels::new(c / 2, r + 1));
            s.draw(&mut Pixels::new(c, r));
        }
    }
}
