//! An aquarium: little fish cruising past swaying weed and rising bubbles.
//! Typing startles the fish, a failed login sends them fleeing, and a good one
//! fills the tank with bubbles.

use jgreet_render::{GlyphSet, Pixels, Rgb};

use crate::{Animation, Poke, Rng};

mod tune {
    /// Cells of pane per fish, and the fewest and most fish.
    pub const CELLS_PER_FISH: usize = 90;
    pub const FISH: (usize, usize) = (3, 14);
    pub const MAX_BUBBLES: usize = 80;
    /// How quickly a startled fish calms down, seconds.
    pub const CALM: f64 = 0.9;
}

const WATER_TOP: Rgb = Rgb::new(10, 44, 84);
const WATER_DEEP: Rgb = Rgb::new(4, 14, 40);
const SAND: Rgb = Rgb::new(150, 122, 82);
const SAND_DARK: Rgb = Rgb::new(112, 88, 62);
const WEED: [Rgb; 2] = [Rgb::new(40, 150, 92), Rgb::new(26, 108, 84)];
const BUBBLE: Rgb = Rgb::new(176, 222, 244);
const COLOURS: [Rgb; 6] = [
    Rgb::new(255, 150, 60),
    Rgb::new(245, 169, 184),
    Rgb::new(91, 206, 250),
    Rgb::new(250, 220, 90),
    Rgb::new(180, 130, 230),
    Rgb::new(240, 240, 240),
];

/// Fish facing right: `#` body, `=` stripe, `o` eye, `<` tail.
const SMALL: [&str; 3] = ["<.###.", "<<##o#", "<.###."];
const BIG: [&str; 7] = [
    "....<<##....",
    "<<..####=#..",
    "<<<##=###=#.",
    ".<<##=###o##",
    "<<<##=###=#.",
    "<<..####=#..",
    "....<<##....",
];

#[derive(Clone, Copy)]
struct Fish {
    x: f64,
    /// Depth as a fraction of the water above the sand.
    y: f64,
    /// Sub-pixels per second; the sign is the heading.
    speed: f64,
    bob: f64,
    colour: Rgb,
    big: bool,
}

#[derive(Clone, Copy)]
struct Bubble {
    x: f64,
    y: f64,
    speed: f64,
}

pub struct Aquarium {
    w: usize,
    h: usize,
    fish: Vec<Fish>,
    bubbles: Vec<Bubble>,
    rng: Rng,
    t: f64,
    fright: f64,
}

fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let f = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * t.clamp(0.0, 1.0)) as u8;
    Rgb::new(f(a.r, b.r), f(a.g, b.g), f(a.b, b.b))
}

impl Aquarium {
    pub fn new(rng: Rng) -> Self {
        Aquarium {
            w: 0,
            h: 0,
            fish: Vec::new(),
            bubbles: Vec::new(),
            rng,
            t: 0.0,
            fright: 0.0,
        }
    }

    fn sand_height(&self) -> usize {
        (self.h / 10).max(2)
    }

    fn bubble(&mut self, x: f64, y: f64) {
        if self.bubbles.len() < tune::MAX_BUBBLES {
            let speed = 6.0 + self.rng.random() * 10.0;
            self.bubbles.push(Bubble { x, y, speed });
        }
    }

    fn draw_fish(&self, px: &mut Pixels, f: &Fish) {
        let art: &[&str] = if f.big { &BIG } else { &SMALL };
        // Art pixels are 2 x 2 sub-pixels in roomy tanks, so small fish keep
        // their shape.
        let s = if self.h >= 60 { 2 } else { 1 };
        let water = self.h.saturating_sub(self.sand_height() + art.len() * s);
        let y0 = (f.y * water as f64 + (self.t * 1.7 + f.bob).sin() * 1.5).max(0.0) as usize;
        let len = art[0].len();
        for (row, line) in art.iter().enumerate() {
            for (col, ch) in line.bytes().enumerate() {
                let colour = match ch {
                    b'#' => f.colour,
                    b'<' => mix(f.colour, WATER_DEEP, 0.25),
                    b'=' => mix(f.colour, Rgb::new(255, 255, 255), 0.6),
                    b'o' => Rgb::new(8, 8, 16),
                    _ => continue,
                };
                // Mirrored when swimming left.
                let col = if f.speed < 0.0 { len - 1 - col } else { col };
                let x = f.x.floor() as isize + (col * s) as isize;
                for dy in 0..s {
                    for dx in 0..s {
                        if let Ok(x) = usize::try_from(x + dx as isize) {
                            px.set(x, y0 + row * s + dy, colour);
                        }
                    }
                }
            }
        }
    }
}

impl Animation for Aquarium {
    fn name(&self) -> &'static str {
        "aquarium"
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        self.w = cols as usize * jgreet_render::pixels::SUB_X;
        self.h = rows as usize * jgreet_render::pixels::SUB_Y;
        self.bubbles.clear();
        let n = (cols as usize * rows as usize / tune::CELLS_PER_FISH)
            .clamp(tune::FISH.0, tune::FISH.1);
        self.fish = (0..n)
            .map(|i| {
                let way = if self.rng.below(2) == 0 { -1.0 } else { 1.0 };
                Fish {
                    x: self.rng.random() * self.w as f64,
                    y: self.rng.random(),
                    speed: way * (4.0 + self.rng.random() * 9.0),
                    bob: self.rng.random() * 6.3,
                    colour: COLOURS[i % COLOURS.len()],
                    big: i % 3 == 0 && self.w >= 40 && self.h >= 32,
                }
            })
            .collect();
    }

    fn step(&mut self, dt: f64) {
        let dt = dt.clamp(0.0, 0.1);
        if self.w == 0 || self.h == 0 {
            return;
        }
        self.t += dt;
        self.fright *= (-dt / tune::CALM).exp();
        let (w, fright) = (self.w as f64, self.fright);
        for f in &mut self.fish {
            f.x += f.speed * (1.0 + 4.0 * fright) * dt;
            // Off one side: come back in from the other.
            if f.x > w + 4.0 {
                f.x = -24.0;
                f.y = self.rng.random();
            } else if f.x < -28.0 {
                f.x = w;
                f.y = self.rng.random();
            }
        }
        if self.rng.random() < dt * 2.5 {
            let x = self.rng.random() * w;
            self.bubble(x, self.h as f64);
        }
        for b in &mut self.bubbles {
            b.y -= b.speed * dt;
            b.x += (self.t * 4.0 + b.y * 0.2).sin() * 2.0 * dt;
        }
        self.bubbles.retain(|b| b.y >= 0.0);
    }

    fn poke(&mut self, poke: Poke) {
        if self.w == 0 || self.h == 0 {
            return;
        }
        match poke {
            Poke::Key => {
                self.fright = (self.fright + 0.25).min(0.8);
                let x = self.rng.random() * self.w as f64;
                self.bubble(x, self.h as f64 - 1.0);
            }
            Poke::AuthFailed => {
                self.fright = 1.5;
                // Turn tail and flee from the middle.
                let mid = self.w as f64 / 2.0;
                for f in &mut self.fish {
                    f.speed = f.speed.abs() * if f.x < mid { -1.0 } else { 1.0 };
                }
            }
            Poke::AuthOk => {
                for _ in 0..50 {
                    let x = self.rng.random() * self.w as f64;
                    let y = self.h as f64 - self.rng.random() * self.h as f64 * 0.5;
                    self.bubble(x, y);
                }
            }
        }
    }

    fn draw(&self, px: &mut Pixels) {
        let (w, h) = (self.w, self.h);
        if w == 0 || h == 0 {
            return;
        }
        let sand = self.sand_height();
        for y in 0..h {
            let water = mix(WATER_TOP, WATER_DEEP, y as f64 / h as f64);
            for x in 0..w {
                // Sand with a gently uneven top and a few darker grains.
                let top = sand as f64 * (0.75 + 0.25 * (x as f64 * 0.21).sin());
                let c = if (h - y) as f64 <= top {
                    if (x / 2 * 7 + y / 2 * 13) % 11 == 0 {
                        SAND_DARK
                    } else {
                        SAND
                    }
                } else {
                    water
                };
                px.set(x, y, c);
            }
        }
        // A clump of weed every so often, each blade swaying more at the tip.
        for i in 0..w / 9 {
            let root = i * 9 + (i * 5) % 7;
            let tall = h * (20 + (i * 37) % 35) / 100;
            for up in 0..tall {
                let sway = (self.t * 1.3 + i as f64 + up as f64 * 0.12).sin()
                    * 3.0
                    * (up as f64 / tall as f64);
                let x = (root as f64 + sway).max(0.0) as usize;
                let y = h.saturating_sub(sand / 2 + up + 1);
                px.set(x, y, WEED[i % 2]);
                px.set(x + 1, y, WEED[i % 2]);
            }
        }
        for f in &self.fish {
            self.draw_fish(px, f);
        }
        for b in &self.bubbles {
            let (x, y) = (b.x.max(0.0) as usize, b.y.max(0.0) as usize);
            px.set(x, y, BUBBLE);
            px.set(x, y + 1, BUBBLE);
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
    fn swims_and_survives_any_size() {
        for (cols, rows) in [(0, 0), (1, 1), (0, 9), (5, 2), (60, 24)] {
            let mut a = Aquarium::new(Rng::new(4));
            a.resize(cols, rows);
            for i in 0..200 {
                a.poke([Poke::Key, Poke::AuthFailed, Poke::AuthOk][i % 3]);
                a.step(0.1);
                a.draw(&mut Pixels::new(cols, rows));
            }
            assert!(a.bubbles.len() <= tune::MAX_BUBBLES);
        }
    }
}
