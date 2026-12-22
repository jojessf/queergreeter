//! Fluid smoke: wandering emitters push velocity and rainbow dye into a small
//! "stable fluids" solver with vorticity confinement, so the dye curls and
//! swirls as it fades. A keypress releases a little puff; a failed login
//! bursts red from the middle. Ported from JojessF's `pretty.sh`.
//!
//! The fluid grid is one point per cell across and two down; each point covers
//! a 2 x 2 block of sub-pixels.

use jgreet_render::{GlyphSet, Pixels, Rgb};

use crate::{Animation, Poke, Rng};

mod tune {
    /// Simulation steps per second (the look is tied to this, not to fps).
    pub const TICKS_PER_SEC: f64 = 30.0;
    /// Wandering emitters alive at once, not counting puffs and bursts.
    pub const EMITTERS: usize = 6;
    /// Hard limit including puffs and bursts, so held keys stay cheap.
    pub const MAX_EMITTERS: usize = 10;
    /// Jacobi/Gauss-Seidel sweeps of the pressure solve.
    pub const PRESSURE_SWEEPS: usize = 20;
    /// Vorticity confinement strength: higher keeps the curls tighter.
    pub const SWIRL: f64 = 1.2;
    /// Dye kept per step.
    pub const FADE: f64 = 0.992;
    /// Emitter radius as a fraction of the grid width (at least 2 points).
    pub const RADIUS: f64 = 0.04;
    /// Dye added per step at an emitter's centre.
    pub const INK: f64 = 0.6;
    /// Hue turns per emission.
    pub const HUE_STEP: f64 = 0.004;
    /// Dye dimmer than this (0-255) stays black (lets the background in).
    pub const CUTOFF: u8 = 6;
}

/// How a field behaves at the walls.
#[derive(Clone, Copy, PartialEq)]
enum Wall {
    /// Copy the neighbour (dye, pressure, divergence).
    Same,
    /// Horizontal velocity: reflected by the left and right walls.
    FlipX,
    /// Vertical velocity: reflected by the top and bottom walls.
    FlipY,
}

fn walls(o: &mut [f64], w: usize, h: usize, wall: Wall) {
    let m = if wall == Wall::FlipY { -1.0 } else { 1.0 };
    let n = if wall == Wall::FlipX { -1.0 } else { 1.0 };
    for x in 0..w {
        o[x] = m * o[x + w];
        o[(h - 1) * w + x] = m * o[(h - 2) * w + x];
    }
    for y in 0..h {
        o[y * w] = n * o[y * w + 1];
        o[y * w + w - 1] = n * o[y * w + w - 2];
    }
}

/// Carries `src` along the flow (`vx`, `vy`) into `out`.
#[allow(clippy::too_many_arguments)]
fn advect(out: &mut [f64], src: &[f64], vx: &[f64], vy: &[f64], w: usize, h: usize, wall: Wall) {
    let (max_x, max_y) = (w as f64 - 1.001, h as f64 - 1.001);
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let k = y * w + x;
            let fx = (x as f64 - vx[k]).clamp(0.001, max_x);
            let fy = (y as f64 - vy[k]).clamp(0.001, max_y);
            let (ix, iy) = (fx as usize, fy as usize);
            let (tx, ty) = (fx - ix as f64, fy - iy as f64);
            let q = iy * w + ix;
            out[k] = (1.0 - ty) * ((1.0 - tx) * src[q] + tx * src[q + 1])
                + ty * ((1.0 - tx) * src[q + w] + tx * src[q + w + 1]);
        }
    }
    walls(out, w, h, wall);
}

/// Full-brightness RGB (0..1) for hue `h` (0..1).
fn hue(h: f64) -> [f64; 3] {
    [0.0, 4.0, 2.0].map(|off| (((h * 6.0 + off) % 6.0 - 3.0).abs() - 1.0).clamp(0.0, 1.0))
}

#[derive(Clone, Copy)]
struct Emitter {
    x: f64,
    y: f64,
    angle: f64,
    /// Radians per second.
    turn: f64,
    /// Grid points per second.
    speed: f64,
    /// Seconds left.
    life: f64,
    /// Fixed colour; `None` follows the rainbow.
    colour: Option<[f64; 3]>,
}

pub struct Smoke {
    w: usize,
    h: usize,
    /// Velocity.
    u: Vec<f64>,
    v: Vec<f64>,
    /// Red, green and blue dye.
    dye: [Vec<f64>; 3],
    /// Scratch fields.
    a: Vec<f64>,
    b: Vec<f64>,
    emitters: Vec<Emitter>,
    rng: Rng,
    acc: f64,
    next: f64,
    hue: f64,
}

impl Smoke {
    pub fn new(mut rng: Rng) -> Self {
        let hue = rng.random();
        Smoke {
            w: 0,
            h: 0,
            u: Vec::new(),
            v: Vec::new(),
            dye: Default::default(),
            a: Vec::new(),
            b: Vec::new(),
            emitters: Vec::new(),
            rng,
            acc: 0.0,
            next: 0.0,
            hue,
        }
    }

    /// Too small to have an interior to simulate.
    fn tiny(&self) -> bool {
        self.w < 4 || self.h < 4
    }

    /// A random number in `from .. from + span`.
    fn between(&mut self, from: f64, span: f64) -> f64 {
        from + self.rng.random() * span
    }

    fn wanderer(&mut self) -> Emitter {
        let (w, h) = (self.w as f64, self.h as f64);
        Emitter {
            x: self.between(0.0, w),
            y: self.between(0.0, h),
            angle: self.between(0.0, std::f64::consts::TAU),
            turn: self.between(-2.0, 4.0),
            speed: self.between(0.1, 1.1) * w,
            life: self.between(0.2, 2.3),
            colour: None,
        }
    }

    /// Adds velocity (`du`, `dv`) and dye around (`cx`, `cy`).
    fn splat(&mut self, cx: f64, cy: f64, du: f64, dv: f64, colour: Option<[f64; 3]>) {
        let s = (self.w as f64 * tune::RADIUS).max(2.0);
        let reach = 2.0 * s + 1.0;
        self.hue = (self.hue + tune::HUE_STEP).fract();
        let colour = colour.unwrap_or_else(|| hue(self.hue));
        let span = |c: f64, n: usize| {
            let lo = (c - reach).max(0.0) as usize;
            let hi = ((c + reach).max(0.0) as usize + 1).min(n);
            lo..hi
        };
        for y in span(cy, self.h) {
            for x in span(cx, self.w) {
                let (dx, dy) = (x as f64 - cx, y as f64 - cy);
                let g = (-(dx * dx + dy * dy) / (s * s)).exp();
                let k = y * self.w + x;
                self.u[k] += du * g;
                self.v[k] += dv * g;
                for (d, c) in self.dye.iter_mut().zip(colour) {
                    d[k] += c * g * tune::INK;
                }
            }
        }
    }

    fn emit(&mut self, dt: f64) {
        self.next -= dt;
        if self.next < 0.0 {
            self.next = self.between(0.4, 3.2);
            if self.emitters.len() < tune::EMITTERS {
                let e = self.wanderer();
                self.emitters.push(e);
            }
        }
        let mut live = std::mem::take(&mut self.emitters);
        live.retain_mut(|e| {
            let (mx, my) = (e.angle.cos() * e.speed * dt, e.angle.sin() * e.speed * dt);
            self.splat(e.x, e.y, mx * 2.0, my * 2.0, e.colour);
            e.x += mx;
            e.y += my;
            e.angle += e.turn * dt;
            e.life -= dt;
            e.life >= 0.0
                && (0.0..self.w as f64).contains(&e.x)
                && (0.0..self.h as f64).contains(&e.y)
        });
        self.emitters = live;
    }

    /// Vorticity confinement: push the flow back into its own curls.
    fn swirl(&mut self) {
        let (w, h) = (self.w, self.h);
        let curl = &mut self.a;
        curl.fill(0.0);
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let k = y * w + x;
                curl[k] = 0.5 * (self.v[k + 1] - self.v[k - 1] - self.u[k + w] + self.u[k - w]);
            }
        }
        for y in 2..h - 2 {
            for x in 2..w - 2 {
                let k = y * w + x;
                let gx = 0.5 * (curl[k + 1].abs() - curl[k - 1].abs());
                let gy = 0.5 * (curl[k + w].abs() - curl[k - w].abs());
                let len = gx.hypot(gy) + 1e-5;
                self.u[k] += gy / len * curl[k] * tune::SWIRL;
                self.v[k] -= gx / len * curl[k] * tune::SWIRL;
            }
        }
    }

    /// Removes the divergence from the velocity (pressure projection).
    fn project(&mut self) {
        let (w, h) = (self.w, self.h);
        let (div, p) = (&mut self.a, &mut self.b);
        p.fill(0.0);
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let k = y * w + x;
                div[k] = -0.5 * (self.u[k + 1] - self.u[k - 1] + self.v[k + w] - self.v[k - w]);
            }
        }
        walls(div, w, h, Wall::Same);
        for _ in 0..tune::PRESSURE_SWEEPS {
            for y in 1..h - 1 {
                for x in 1..w - 1 {
                    let k = y * w + x;
                    p[k] = (div[k] + p[k - 1] + p[k + 1] + p[k - w] + p[k + w]) * 0.25;
                }
            }
            walls(p, w, h, Wall::Same);
        }
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let k = y * w + x;
                self.u[k] -= 0.5 * (p[k + 1] - p[k - 1]);
                self.v[k] -= 0.5 * (p[k + w] - p[k - w]);
            }
        }
        walls(&mut self.u, w, h, Wall::FlipX);
        walls(&mut self.v, w, h, Wall::FlipY);
    }

    fn tick(&mut self) {
        let (w, h) = (self.w, self.h);
        self.emit(1.0 / tune::TICKS_PER_SEC);
        self.swirl();
        self.project();
        // The velocity carries itself.
        self.a.copy_from_slice(&self.u);
        self.b.copy_from_slice(&self.v);
        advect(&mut self.u, &self.a, &self.a, &self.b, w, h, Wall::FlipX);
        advect(&mut self.v, &self.b, &self.a, &self.b, w, h, Wall::FlipY);
        self.project();
        for d in &mut self.dye {
            advect(&mut self.a, d, &self.u, &self.v, w, h, Wall::Same);
            for (to, from) in d.iter_mut().zip(&self.a) {
                *to = from * tune::FADE;
            }
        }
    }
}

impl Animation for Smoke {
    fn name(&self) -> &'static str {
        "smoke"
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        self.w = cols as usize;
        self.h = rows as usize * 2;
        let field = vec![0.0; self.w * self.h];
        self.u = field.clone();
        self.v = field.clone();
        self.dye = [field.clone(), field.clone(), field.clone()];
        self.a = field.clone();
        self.b = field;
        self.emitters.clear();
        self.next = 0.0;
    }

    fn step(&mut self, dt: f64) {
        if self.tiny() {
            return;
        }
        self.acc += dt.clamp(0.0, 0.1);
        let tick = 1.0 / tune::TICKS_PER_SEC;
        while self.acc >= tick {
            self.acc -= tick;
            self.tick();
        }
    }

    fn poke(&mut self, poke: Poke) {
        if self.tiny() {
            return;
        }
        match poke {
            Poke::Key => {
                if self.emitters.len() < tune::MAX_EMITTERS {
                    let mut e = self.wanderer();
                    e.life = 0.2;
                    self.emitters.push(e);
                }
            }
            Poke::AuthFailed => {
                self.emitters.clear();
                let (w, h) = (self.w as f64, self.h as f64);
                for i in 0..6 {
                    self.emitters.push(Emitter {
                        x: w / 2.0,
                        y: h / 2.0,
                        angle: i as f64 * std::f64::consts::TAU / 6.0,
                        turn: 1.5,
                        speed: w * 0.6,
                        life: 0.5,
                        colour: Some([1.0, 0.05, 0.1]),
                    });
                }
            }
            Poke::AuthOk => {}
        }
    }

    fn draw(&self, px: &mut Pixels) {
        for y in 0..self.h {
            for x in 0..self.w {
                let k = y * self.w + x;
                let [r, g, b] = [0, 1, 2].map(|i| (self.dye[i][k].clamp(0.0, 1.0) * 255.0) as u8);
                if r.max(g).max(b) < tune::CUTOFF {
                    continue;
                }
                let c = Rgb::new(r, g, b);
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    px.set(x * 2 + dx, y * 2 + dy, c);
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

    fn lit(s: &Smoke, cols: u16, rows: u16) -> bool {
        let mut px = Pixels::new(cols, rows);
        s.draw(&mut px);
        (0..px.height()).any(|y| (0..px.width()).any(|x| !px.get(x, y).is_black()))
    }

    #[test]
    fn swirls_and_stays_finite() {
        let mut s = Smoke::new(Rng::new(7));
        s.resize(30, 10);
        for i in 0..200 {
            if i % 5 == 0 {
                s.poke(Poke::Key);
            }
            s.step(0.05);
        }
        assert!(s.emitters.len() <= tune::MAX_EMITTERS);
        s.poke(Poke::AuthFailed);
        s.step(0.05);
        assert!(lit(&s, 30, 10));
        for field in [&s.u, &s.v].into_iter().chain(&s.dye) {
            assert!(field.iter().all(|x| x.is_finite()));
        }
    }

    #[test]
    fn survives_tiny_and_empty() {
        for (c, r) in [(0, 0), (1, 1), (0, 5), (5, 0), (4, 2), (3, 9)] {
            let mut s = Smoke::new(Rng::new(1));
            s.resize(c, r);
            s.poke(Poke::Key);
            s.poke(Poke::AuthFailed);
            s.step(0.1);
            s.draw(&mut Pixels::new(c, r));
        }
    }
}
