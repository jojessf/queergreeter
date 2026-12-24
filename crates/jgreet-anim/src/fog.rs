//! Drifting fog: a few banks of mist (value-noise fBm, domain-warped so the
//! edges curl) slide sideways at different speeds for parallax. Fog is
//! thicker low in the pane and thins out towards the top, and its overall
//! density breathes slowly. A keypress stirs a soft swirl into it that clears
//! a little hole as it turns; a failed login rolls a thicker bank in, and a
//! good login lifts it.
//!
//! The field is evaluated on a coarse grid (one sample per 2 x 2 sub-pixels)
//! in `step` and bilinearly interpolated in `draw`. Thin fog is drawn as an
//! ordered-dither stipple rather than as very dark greys, so it still reads
//! on the 16-colour console, where anything darker than dark grey is black.

use jgreet_render::pixels::{SUB_X, SUB_Y};
use jgreet_render::{GlyphSet, Pixels, Rgb};

use crate::{Animation, Poke, Rng};

mod tune {
    /// Sub-pixels per noise unit for the base layer (bigger = broader banks).
    pub const FEATURE: f32 = 26.0;
    /// Per layer, far to near: noise scale (relative to FEATURE), drift in
    /// noise units per second (sideways, a touch vertical), weight, and the
    /// height (0 top .. 1 bottom) where the layer sits thickest.
    pub const LAYERS: [(f32, f32, f32, f32, f32); 3] = [
        (1.6, 0.030, 0.004, 0.35, 0.25),
        (1.0, 0.060, -0.006, 0.40, 0.60),
        (0.6, 0.110, 0.003, 0.45, 0.95),
    ];
    /// How far each layer's thickest band spreads vertically (pane heights).
    pub const BAND: f32 = 0.65;
    /// fBm octaves per layer (cost scales with this) and their falloff.
    pub const OCTAVES: usize = 2;
    pub const GAIN: f32 = 0.45;
    /// Noise values below .0 are clear air, above .1 full fog (smoothstep).
    pub const SHAPE: (f32, f32) = (0.28, 0.78);
    /// Domain warp: strength (noise units) and how fast the warp field moves.
    pub const WARP: f32 = 0.9;
    pub const WARP_SCALE: f32 = 0.45;
    pub const WARP_DRIFT: (f32, f32) = (0.035, -0.025);
    /// Density multiplier at the very top of the pane (1 at the bottom), and
    /// the curve between them (bigger = clears more of the top).
    pub const TOP: f32 = 0.45;
    pub const HEIGHT_GAMMA: f32 = 1.4;
    /// Overall level, and the slow breathing on top of it: two sines.
    pub const LEVEL: f32 = 1.5;
    pub const BREATH: (f32, f64) = (0.12, 11.0);
    pub const BREATH2: (f32, f64) = (0.07, 29.0);
    /// Below CUTOFF a sub-pixel stays black; the DITHER range above it is
    /// stippled (ordered dither) so thin fog thins out instead of darkening.
    pub const CUTOFF: f32 = 0.20;
    pub const DITHER: f32 = 0.22;
    /// Brightness (0..255) of the thinnest and thickest lit fog. MIN stays
    /// near the console's dark grey so stipple survives 16 colours.
    pub const MIN_LUM: f32 = 72.0;
    pub const MAX_LUM: f32 = 190.0;
    /// Where (0..1 of thickness) thin fog steps up to thick, and how sharply.
    pub const STEP_AT: f32 = 0.55;
    pub const STEP_SHARP: f32 = 3.0;
    /// Cool blue-grey and warmer neutral grey; a slow noise mixes them.
    pub const COOL: [f32; 3] = [0.90, 0.95, 1.05];
    pub const WARM: [f32; 3] = [1.00, 0.99, 0.95];
    /// Keypress swirl: radius (pane heights), spin (radians at the centre),
    /// how much it clears, and how long it lasts.
    pub const STIR_RADIUS: f32 = 0.28;
    pub const STIR_SPIN: f32 = 2.2;
    pub const STIR_PART: f32 = 0.55;
    pub const STIR_LIFE: f64 = 3.5;
    pub const MAX_STIRS: usize = 4;
    /// Failed login: density surge and its fade; good login: lift and fade.
    pub const SURGE: f32 = 0.35;
    pub const SURGE_DECAY: f64 = 2.5;
    pub const LIFT: f32 = 0.6;
    pub const LIFT_DECAY: f64 = 3.0;
    /// Noise lattice period; all drift offsets wrap at this so long uptimes
    /// keep f32 precision without visible jumps.
    pub const PERIOD: f64 = 256.0;
}

/// Coarse grid spacing in sub-pixels.
const GRID: usize = 2;

/// 4x4 Bayer matrix, as thresholds in 0..1.
const BAYER: [[f32; 4]; 4] = [
    [0.0 / 16.0, 8.0 / 16.0, 2.0 / 16.0, 10.0 / 16.0],
    [12.0 / 16.0, 4.0 / 16.0, 14.0 / 16.0, 6.0 / 16.0],
    [3.0 / 16.0, 11.0 / 16.0, 1.0 / 16.0, 9.0 / 16.0],
    [15.0 / 16.0, 7.0 / 16.0, 13.0 / 16.0, 5.0 / 16.0],
];

/// Hash-based 2D value noise, periodic in `tune::PERIOD`.
#[derive(Clone, Copy)]
struct Noise {
    seed: u32,
}

impl Noise {
    fn hash(&self, ix: i32, iy: i32) -> f32 {
        let p = tune::PERIOD as i32;
        let (x, y) = (ix.rem_euclid(p) as u32, iy.rem_euclid(p) as u32);
        let mut h = self.seed ^ x.wrapping_mul(0x8da6_b343) ^ y.wrapping_mul(0xd816_3841);
        h ^= h >> 15;
        h = h.wrapping_mul(0x2c1b_3c6d);
        h ^= h >> 12;
        h = h.wrapping_mul(0x297a_2d39);
        h ^= h >> 15;
        (h >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Smooth value noise in 0..1.
    fn at(&self, x: f32, y: f32) -> f32 {
        let (fx, fy) = (x.floor(), y.floor());
        let (ix, iy) = (fx as i32, fy as i32);
        let (tx, ty) = (x - fx, y - fy);
        let (sx, sy) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
        let a = self.hash(ix, iy);
        let b = self.hash(ix.wrapping_add(1), iy);
        let c = self.hash(ix, iy.wrapping_add(1));
        let d = self.hash(ix.wrapping_add(1), iy.wrapping_add(1));
        let top = a + (b - a) * sx;
        let bot = c + (d - c) * sx;
        top + (bot - top) * sy
    }

    /// A few octaves, normalised to 0..1.
    fn fbm(&self, x: f32, y: f32) -> f32 {
        let (mut sum, mut amp, mut norm, mut f) = (0.0, 1.0, 0.0, 1.0);
        for _ in 0..tune::OCTAVES {
            sum += amp * self.at(x * f, y * f);
            norm += amp;
            amp *= tune::GAIN;
            f *= 2.0;
        }
        sum / norm
    }
}

struct Stir {
    /// Centre as a fraction of the pane.
    fx: f32,
    fy: f32,
    age: f64,
    /// Spin direction.
    dir: f32,
}

pub struct Fog {
    rng: Rng,
    glyphs: GlyphSet,
    w: usize,
    h: usize,
    gw: usize,
    gh: usize,
    /// Coarse density and tint samples, gw x gh.
    dens: Vec<f32>,
    tint: Vec<f32>,
    t: f64,
    layers: [Noise; 3],
    warp: [Noise; 2],
    hue: Noise,
    /// Per-layer drift offsets (wrapped), and the warp's.
    offs: [(f64, f64); 3],
    warp_off: (f64, f64),
    stirs: Vec<Stir>,
    surge: f64,
    lift: f64,
}

impl Fog {
    pub fn new(mut rng: Rng, glyphs: GlyphSet) -> Self {
        let mut seed = || Noise {
            seed: (rng.random() * u32::MAX as f64) as u32,
        };
        let layers = [seed(), seed(), seed()];
        let warp = [seed(), seed()];
        let hue = seed();
        let mut start = || (rng.random() * tune::PERIOD, rng.random() * tune::PERIOD);
        let offs = [start(), start(), start()];
        let warp_off = start();
        Fog {
            rng,
            glyphs,
            w: 0,
            h: 0,
            gw: 0,
            gh: 0,
            dens: Vec::new(),
            tint: Vec::new(),
            t: 0.0,
            layers,
            warp,
            hue,
            offs,
            warp_off,
            stirs: Vec::new(),
            surge: 0.0,
            lift: 0.0,
        }
    }

    fn breath(&self) -> f32 {
        use std::f64::consts::TAU;
        let (a1, p1) = tune::BREATH;
        let (a2, p2) = tune::BREATH2;
        1.0 + a1 * (TAU * self.t / p1).sin() as f32 + a2 * (TAU * self.t / p2).sin() as f32
    }

    /// Recomputes the coarse density/tint grid for the current time.
    fn sample(&mut self) {
        let n = self.gw * self.gh;
        self.dens.resize(n, 0.0);
        self.tint.resize(n, 0.0);
        if n == 0 || self.h == 0 {
            return;
        }
        let (w, h) = (self.w as f32, self.h as f32);
        let level = tune::LEVEL
            * self.breath()
            * (1.0 + tune::SURGE * self.surge as f32)
            * (1.0 - tune::LIFT * self.lift as f32);
        let stirs: Vec<(f32, f32, f32, f32)> = self
            .stirs
            .iter()
            .map(|s| {
                let life = (s.age / tune::STIR_LIFE).clamp(0.0, 1.0) as f32;
                // Ease in quickly, fade out slowly.
                let env = (life * 8.0).min(1.0) * (1.0 - life) * (1.0 - life);
                // The swirl keeps turning a bit as it fades.
                let spin = s.dir * tune::STIR_SPIN * env * (0.4 + life);
                (s.fx * w, s.fy * h, spin, tune::STIR_PART * env)
            })
            .collect();
        let r = (tune::STIR_RADIUS * h).max(1.0);
        let inv_r2 = 1.0 / (r * r);
        let wo = (self.warp_off.0 as f32, self.warp_off.1 as f32);
        let offs = self.offs.map(|(x, y)| (x as f32, y as f32));
        for gy in 0..self.gh {
            let py = (gy * GRID) as f32;
            let fy = (py / h).min(1.0);
            let height = tune::TOP + (1.0 - tune::TOP) * fy.powf(tune::HEIGHT_GAMMA);
            for gx in 0..self.gw {
                let (mut x, mut y) = ((gx * GRID) as f32, py);
                let mut part = 0.0f32;
                for &(cx, cy, spin, p) in &stirs {
                    let (dx, dy) = (x - cx, y - cy);
                    let fall = (-(dx * dx + dy * dy) * inv_r2).exp();
                    if fall < 0.01 {
                        continue;
                    }
                    let (s, c) = (spin * fall).sin_cos();
                    x = cx + dx * c - dy * s;
                    y = cy + dx * s + dy * c;
                    part = part.max(p * fall);
                }
                let (u, v) = (x / tune::FEATURE, y / tune::FEATURE);
                let (wu, wv) = (u * tune::WARP_SCALE + wo.0, v * tune::WARP_SCALE + wo.1);
                let qx = self.warp[0].at(wu, wv) * 2.0 - 1.0;
                let qy = self.warp[1].at(wu, wv) * 2.0 - 1.0;
                let mut d = 0.0;
                for (i, &(scale, _, _, weight, centre)) in tune::LAYERS.iter().enumerate() {
                    let band = (fy - centre) / tune::BAND;
                    let bw = (1.0 - band * band).max(0.0);
                    if bw <= 0.0 {
                        continue;
                    }
                    let lu = u * scale + tune::WARP * qx + offs[i].0;
                    let lv = v * scale + tune::WARP * qy + offs[i].1;
                    // Shape: push mid values apart so banks have edges.
                    let f = self.layers[i].fbm(lu, lv);
                    let f = ((f - tune::SHAPE.0) / (tune::SHAPE.1 - tune::SHAPE.0)).clamp(0.0, 1.0);
                    let f = f * f * (3.0 - 2.0 * f);
                    d += weight * bw * f;
                }
                let i = gy * self.gw + gx;
                self.dens[i] = (d * height * level * (1.0 - part)).clamp(0.0, 1.0);
                self.tint[i] = self.hue.at(u * 0.3 + wo.1, v * 0.3 + qx * 0.5);
            }
        }
    }
}

fn wrap(x: f64) -> f64 {
    x.rem_euclid(tune::PERIOD)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Bilinear lookup in a gw x gh grid at grid coordinates (x, y).
fn bilinear(g: &[f32], gw: usize, gh: usize, x: f32, y: f32) -> f32 {
    let (x0, y0) = (x as usize, y as usize);
    let (x0, y0) = (x0.min(gw - 1), y0.min(gh - 1));
    let (x1, y1) = ((x0 + 1).min(gw - 1), (y0 + 1).min(gh - 1));
    let (tx, ty) = (
        (x - x0 as f32).clamp(0.0, 1.0),
        (y - y0 as f32).clamp(0.0, 1.0),
    );
    let top = lerp(g[y0 * gw + x0], g[y0 * gw + x1], tx);
    let bot = lerp(g[y1 * gw + x0], g[y1 * gw + x1], tx);
    lerp(top, bot, ty)
}

impl Animation for Fog {
    fn name(&self) -> &'static str {
        "fog"
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        self.w = cols as usize * SUB_X;
        self.h = rows as usize * SUB_Y;
        if self.w == 0 || self.h == 0 {
            self.gw = 0;
            self.gh = 0;
        } else {
            self.gw = self.w.div_ceil(GRID) + 1;
            self.gh = self.h.div_ceil(GRID) + 1;
        }
        self.sample();
    }

    fn step(&mut self, dt: f64) {
        let dt = dt.clamp(0.0, 0.1);
        self.t = (self.t + dt) % (tune::BREATH.1 * tune::BREATH2.1 * 1000.0);
        for (off, &(_, dx, dy, _, _)) in self.offs.iter_mut().zip(tune::LAYERS.iter()) {
            off.0 = wrap(off.0 - dx as f64 * dt);
            off.1 = wrap(off.1 - dy as f64 * dt);
        }
        self.warp_off.0 = wrap(self.warp_off.0 + tune::WARP_DRIFT.0 as f64 * dt);
        self.warp_off.1 = wrap(self.warp_off.1 + tune::WARP_DRIFT.1 as f64 * dt);
        for s in &mut self.stirs {
            s.age += dt;
        }
        self.stirs.retain(|s| s.age < tune::STIR_LIFE);
        self.surge *= (-dt / tune::SURGE_DECAY).exp();
        self.lift *= (-dt / tune::LIFT_DECAY).exp();
        self.sample();
    }

    fn poke(&mut self, poke: Poke) {
        match poke {
            Poke::Key => {
                if self.stirs.len() >= tune::MAX_STIRS {
                    self.stirs.remove(0);
                }
                let fx = 0.15 + 0.7 * self.rng.random() as f32;
                let fy = 0.35 + 0.55 * self.rng.random() as f32;
                let dir = if self.rng.random() < 0.5 { -1.0 } else { 1.0 };
                self.stirs.push(Stir {
                    fx,
                    fy,
                    age: 0.0,
                    dir,
                });
            }
            Poke::AuthFailed => self.surge = 1.0,
            Poke::AuthOk => self.lift = 1.0,
            Poke::Cleared => {}
        }
    }

    fn draw(&self, px: &mut Pixels) {
        let (gw, gh) = (self.gw, self.gh);
        if gw == 0 || gh == 0 || self.dens.len() != gw * gh {
            return;
        }
        let w = self.w.min(px.width());
        let h = self.h.min(px.height());
        let inv = 1.0 / GRID as f32;
        for y in 0..h {
            let gy = y as f32 * inv;
            let brow = &BAYER[y & 3];
            for x in 0..w {
                let gx = x as f32 * inv;
                let d = bilinear(&self.dens, gw, gh, gx, gy);
                let thresh = tune::CUTOFF + tune::DITHER * brow[x & 3];
                if d <= thresh {
                    continue;
                }
                let k = ((d - tune::CUTOFF) / (1.0 - tune::CUTOFF)).clamp(0.0, 1.0);
                // Thin and thick fog get distinct tones with a quick (but smooth)
                // step between them: mid greys land on cyan/brown on the
                // 16-colour console, so spend as little area there as we can.
                let k = k.sqrt();
                let s = ((k - tune::STEP_AT) * tune::STEP_SHARP + 0.5).clamp(0.0, 1.0);
                let s = s * s * (3.0 - 2.0 * s);
                let lum = lerp(tune::MIN_LUM, tune::MAX_LUM, 0.3 * k + 0.7 * s);
                let t = bilinear(&self.tint, gw, gh, gx, gy);
                let c = |i: usize| {
                    (lum * lerp(tune::COOL[i], tune::WARM[i], t))
                        .round()
                        .clamp(0.0, 255.0) as u8
                };
                px.set(x, y, Rgb::new(c(0), c(1), c(2)));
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

    fn snapshot(px: &Pixels) -> Vec<Rgb> {
        (0..px.height())
            .flat_map(|y| (0..px.width()).map(move |x| (x, y)))
            .map(|(x, y)| px.get(x, y))
            .collect()
    }

    #[test]
    fn noise_in_range_and_periodic() {
        let n = Noise { seed: 1234 };
        for i in 0..500 {
            let (x, y) = (i as f32 * 0.37 - 90.0, i as f32 * 0.91 - 200.0);
            let v = n.at(x, y);
            assert!((0.0..=1.0).contains(&v));
            let p = tune::PERIOD as f32;
            assert!((n.at(x + p, y) - v).abs() < 1e-3);
            assert!((0.0..=1.0).contains(&n.fbm(x, y)));
        }
    }

    #[test]
    fn draws_fog_that_drifts() {
        let mut f = Fog::new(Rng::new(5), GlyphSet::Blocks);
        f.resize(40, 12);
        let mut px = Pixels::new(40, 12);
        f.draw(&mut px);
        let first = snapshot(&px);
        assert!(lit(&px) > 0, "nothing drawn");
        for _ in 0..90 {
            f.step(1.0 / 30.0);
        }
        let mut px2 = Pixels::new(40, 12);
        f.draw(&mut px2);
        assert!(lit(&px2) > 0);
        assert_ne!(first, snapshot(&px2), "fog did not move");
        // Greys, not colours: channels stay close together.
        for c in snapshot(&px2) {
            let (lo, hi) = (c.r.min(c.g).min(c.b), c.r.max(c.g).max(c.b));
            assert!(hi - lo < 40, "{c:?}");
        }
    }

    #[test]
    fn thicker_low_than_high() {
        let mut f = Fog::new(Rng::new(9), GlyphSet::Blocks);
        f.resize(60, 20);
        let (mut top, mut bot) = (0.0, 0.0);
        for _ in 0..40 {
            for _ in 0..15 {
                f.step(0.1);
            }
            let n = f.gw * f.gh;
            let half = f.gh / 2 * f.gw;
            top += f.dens[..half].iter().sum::<f32>();
            bot += f.dens[half..n].iter().sum::<f32>();
        }
        assert!(bot > top, "top {top} bottom {bot}");
    }

    #[test]
    fn deterministic_per_seed() {
        let run = |seed| {
            let mut f = Fog::new(Rng::new(seed), GlyphSet::Blocks);
            f.resize(16, 6);
            for _ in 0..10 {
                f.step(0.05);
            }
            let mut px = Pixels::new(16, 6);
            f.draw(&mut px);
            snapshot(&px)
        };
        assert_eq!(run(3), run(3));
    }

    #[test]
    fn pokes_and_odd_sizes_survive() {
        for (c, r) in [(0, 0), (1, 1), (0, 5), (5, 0), (3, 7), (1, 30), (81, 25)] {
            let mut f = Fog::new(Rng::new(2), GlyphSet::Braille);
            f.resize(c, r);
            for i in 0..200 {
                if i % 7 == 0 {
                    f.poke(Poke::Key);
                }
                if i == 50 {
                    f.poke(Poke::AuthFailed);
                }
                if i == 120 {
                    f.poke(Poke::AuthOk);
                }
                f.step(if i % 50 == 0 { 5.0 } else { 0.033 });
            }
            assert!(f.stirs.len() <= tune::MAX_STIRS);
            assert!(f.dens.iter().all(|d| (0.0..=1.0).contains(d)));
            f.draw(&mut Pixels::new(c, r));
            // A canvas of a different size than the animation's is clipped.
            f.draw(&mut Pixels::new(c / 2, r + 3));
        }
    }

    #[test]
    fn stir_changes_the_field() {
        let mut a = Fog::new(Rng::new(4), GlyphSet::Blocks);
        let mut b = Fog::new(Rng::new(4), GlyphSet::Blocks);
        a.resize(30, 10);
        b.resize(30, 10);
        b.poke(Poke::Key);
        for _ in 0..20 {
            a.step(0.05);
            b.step(0.05);
        }
        assert_ne!(a.dens, b.dens);
    }
}
