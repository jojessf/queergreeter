//! Game of Life pane. Colouring and trails follow fifo's `draw_life` (vendored in gayncmpcpp);
//! with no music to seed it, splats fall at random on a timer, R-pentominoes
//! drop now and then, and typing seeds a little extra.

mod grid;

pub use grid::Grid;

use jgreet_render::{GlyphSet, Pixels, Rgb, hsv};

use crate::rng::Rng;
use crate::{Animation, Poke};

/// Knobs. Times are seconds (time constants: ~63% of the way after that long).
mod tune {
    /// Random 3x3 splats per second per 1000 life cells.
    pub const SEED_RATE: f64 = 3.0;
    /// Chance each cell of a splat is born; ~0.5 gives lively shapes.
    pub const SPLAT_DENSITY: f64 = 0.5;
    /// An R-pentomino drops about this often.
    pub const PENTOMINO_EVERY: f64 = 6.0;
    /// Splats per keypress.
    pub const KEY_SPLATS: usize = 2;
    /// Generations per second, and a cap per frame so a stall can't fast-forward.
    pub const GENS_PER_SEC: f64 = 12.0;
    pub const MAX_STEPS: usize = 4;
    /// Cells die after this many generations so still lifes don't pile up.
    pub const MAX_AGE: u16 = 400;
    /// Trails of dead cells: fade time and starting brightness.
    pub const GHOST_DECAY: f64 = 0.5;
    pub const GHOST_BRIGHTNESS: f64 = 0.35;
    /// Hue of newborns (0..1), shift per generation of age, trail offset,
    /// slow drift per second, and the kick a failed login gives.
    pub const HUE: f64 = 0.5;
    pub const HUE_AGE: f64 = 0.004;
    pub const GHOST_HUE: f64 = 0.15;
    pub const HUE_DRIFT: f64 = 0.01;
    pub const HUE_KICK: f64 = 0.13;
    /// Generations for a newborn's whiteness to settle into full colour.
    pub const RIPEN: f64 = 8.0;
}

pub struct Life {
    grid: Grid,
    rng: Rng,
    /// Fractional generations / splats owed.
    gen_clock: f64,
    seed_clock: f64,
    since_pentomino: f64,
    hue: f64,
}

impl Life {
    pub fn new(rng: Rng) -> Self {
        Life {
            grid: Grid::default(),
            rng,
            gen_clock: 0.0,
            seed_clock: 0.0,
            since_pentomino: 0.0,
            hue: 0.0,
        }
    }

    fn random_splat(&mut self) {
        let (x, y) = (
            self.rng.below(self.grid.width),
            self.rng.below(self.grid.height),
        );
        self.grid.splat(&mut self.rng, x, y, tune::SPLAT_DENSITY);
    }

    fn random_pentomino(&mut self) {
        let (x, y) = (
            self.rng.below(self.grid.width),
            self.rng.below(self.grid.height),
        );
        self.grid.pentomino(&mut self.rng, x, y);
    }

    fn color(&self, x: usize, y: usize) -> Option<Rgb> {
        let age = self.grid.age(x, y);
        let base = tune::HUE + self.hue;
        let (h, s, v) = if age > 0 {
            let ripe = (age as f64 / tune::RIPEN).min(1.0);
            let old = age as f64 / tune::MAX_AGE as f64;
            (
                base + tune::HUE_AGE * age as f64,
                0.3 + 0.6 * ripe,
                1.0 - 0.4 * old,
            )
        } else {
            let ghost = self.grid.ghost(x, y) as f64 * tune::GHOST_BRIGHTNESS;
            if ghost < 0.03 {
                return None;
            }
            (base + tune::GHOST_HUE, 0.8, ghost)
        };
        Some(hsv(h, s, v))
    }
}

impl Animation for Life {
    fn name(&self) -> &'static str {
        "life"
    }

    /// One life cell per half terminal cell, so the matcher lands on ▀ ▄ █.
    fn resize(&mut self, cols: u16, rows: u16) {
        self.grid = Grid::new(cols as usize, rows as usize * 2);
        // Start with something on screen.
        let n = self.grid.width * self.grid.height / 60;
        for _ in 0..n {
            self.random_splat();
        }
    }

    fn step(&mut self, dt: f64) {
        if self.grid.is_empty() {
            return;
        }
        let dt = dt.clamp(0.0, 0.1);
        let cells = (self.grid.width * self.grid.height) as f64;

        self.seed_clock += tune::SEED_RATE * cells / 1000.0 * dt;
        while self.seed_clock >= 1.0 {
            self.seed_clock -= 1.0;
            self.random_splat();
        }
        self.since_pentomino += dt;
        if self.since_pentomino > tune::PENTOMINO_EVERY {
            self.since_pentomino = 0.0;
            self.random_pentomino();
        }

        self.gen_clock += dt * tune::GENS_PER_SEC;
        let steps = (self.gen_clock as usize).min(tune::MAX_STEPS);
        self.gen_clock = self.gen_clock.fract();
        for _ in 0..steps {
            self.grid.step(tune::MAX_AGE);
        }
        self.grid
            .fade_ghosts((-dt / tune::GHOST_DECAY).exp() as f32);
        self.hue = (self.hue + tune::HUE_DRIFT * dt).rem_euclid(1.0);
    }

    fn poke(&mut self, poke: Poke) {
        if self.grid.is_empty() {
            return;
        }
        match poke {
            Poke::Key => {
                for _ in 0..tune::KEY_SPLATS {
                    self.random_splat();
                }
            }
            Poke::AuthFailed => {
                self.hue = (self.hue + tune::HUE_KICK).rem_euclid(1.0);
                for _ in 0..3 {
                    self.random_pentomino();
                }
            }
            Poke::AuthOk | Poke::Cleared => {}
        }
    }

    fn draw(&self, px: &mut Pixels) {
        for y in 0..self.grid.height {
            for x in 0..self.grid.width {
                if let Some(c) = self.color(x, y) {
                    px.fill_rect(x * 2, y * 2, 2, 2, c);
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
    fn runs_and_draws() {
        let mut life = Life::new(Rng::new(7));
        life.resize(30, 10);
        assert!(life.grid.population() > 0);
        let mut px = Pixels::new(30, 10);
        for _ in 0..100 {
            life.step(1.0 / 30.0);
            life.poke(Poke::Key);
        }
        life.poke(Poke::AuthFailed);
        life.draw(&mut px);
        assert!((0..px.height()).any(|y| (0..px.width()).any(|x| !px.get(x, y).is_black())));
    }

    #[test]
    fn zero_size_is_safe() {
        let mut life = Life::new(Rng::new(7));
        life.resize(0, 0);
        life.step(0.05);
        life.poke(Poke::AuthFailed);
        life.draw(&mut Pixels::new(0, 0));
    }
}
