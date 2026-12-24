//! Sum-of-sines plasma, after fifo's `draw_plasma` (vendored in gayncmpcpp). With no music, it
//! drifts on its own; keypresses send a ripple out from the centre (the beat
//! of the original) and a failed login also kicks the hue.
//!
//! The pulse is built in (it also speeds the shader's own time, which a
//! post-effect can't) but shares its timing with [`crate::effect::Pulse`].
//! A pane's `pulse` setting turns it off or on instead of layering the
//! generic effect over it; see [`Animation::own_pulse`].

use jgreet_render::{GlyphSet, Pixels, hsv};

use crate::{Animation, Poke};

mod tune {
    pub use crate::effect::tune::{FLASH, PULSE_DECAY, RIPPLE_SHARPNESS, RIPPLE_SPEED};
    /// Shader speed at rest, and the extra a ripple adds while it lasts.
    pub const SPEED: f64 = 0.35;
    pub const SPEED_PULSE: f64 = 1.2;
    /// Pattern density; higher is busier.
    pub const ZOOM: f64 = 3.0;
    /// Slow swirl strength and arm count.
    pub const SWIRL: f64 = 0.4;
    pub const SWIRL_ARMS: f64 = 3.0;
    /// Overall brightness, saturation, and darkest lit value.
    pub const LEVEL: f64 = 0.7;
    pub const SATURATION: f64 = 0.75;
    pub const MIN_VALUE: f64 = 0.25;
    /// Below this intensity a sub-pixel stays black (lets the background in).
    pub const CUTOFF: f64 = 0.18;
    /// Hue variation across the pattern, over time and outwards; kicks.
    pub const HUE_SPREAD: f64 = 0.5;
    pub const HUE_DRIFT: f64 = 0.03;
    pub const HUE_RADIAL: f64 = 0.15;
    pub const HUE_KICK_KEY: f64 = 0.02;
    pub const HUE_KICK_FAIL: f64 = 0.25;
}

pub struct Plasma {
    w: usize,
    h: usize,
    t: f64,
    pulse: f64,
    since_poke: f64,
    hue: f64,
    /// Built-in keypress pulse (on unless a pane's `pulse = false`).
    pulse_on: bool,
    glyphs: GlyphSet,
}

impl Plasma {
    pub fn new(glyphs: GlyphSet) -> Self {
        Plasma {
            w: 0,
            h: 0,
            t: 0.0,
            pulse: 0.0,
            since_poke: 1e9,
            hue: 0.0,
            pulse_on: true,
            glyphs,
        }
    }
}

impl Default for Plasma {
    fn default() -> Self {
        Plasma::new(GlyphSet::Blocks)
    }
}

impl Animation for Plasma {
    fn name(&self) -> &'static str {
        "plasma"
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        self.w = cols as usize * jgreet_render::pixels::SUB_X;
        self.h = rows as usize * jgreet_render::pixels::SUB_Y;
    }

    fn step(&mut self, dt: f64) {
        let dt = dt.clamp(0.0, 0.1);
        self.since_poke += dt;
        self.pulse *= (-dt / tune::PULSE_DECAY).exp();
        self.t += dt * (tune::SPEED + tune::SPEED_PULSE * self.pulse);
        self.hue = (self.hue + tune::HUE_DRIFT * dt).rem_euclid(1.0);
    }

    fn poke(&mut self, poke: Poke) {
        let kick = match poke {
            Poke::Key => tune::HUE_KICK_KEY,
            Poke::AuthFailed => tune::HUE_KICK_FAIL,
            Poke::AuthOk | Poke::Cleared => return,
        };
        if self.pulse_on {
            self.pulse = 1.0;
            self.since_poke = 0.0;
        }
        self.hue = (self.hue + kick).rem_euclid(1.0);
    }

    fn own_pulse(&mut self, on: bool) -> bool {
        self.pulse_on = on;
        if !on {
            self.pulse = 0.0;
        }
        true
    }

    fn draw(&self, px: &mut Pixels) {
        if self.w == 0 || self.h == 0 {
            return;
        }
        let (w, h) = (self.w as f64, self.h as f64);
        // Sub-pixels are about square; scale so y spans -1..1.
        let scale = h / 2.0;
        let ripple_r = self.since_poke * tune::RIPPLE_SPEED;
        let t = self.t;
        for y in 0..self.h {
            for x in 0..self.w {
                let u = (x as f64 + 0.5 - w / 2.0) / scale;
                let v = (y as f64 + 0.5 - h / 2.0) / scale;
                let r = (u * u + v * v).sqrt();
                let (zu, zv, zr) = (u * tune::ZOOM, v * tune::ZOOM, r * tune::ZOOM);
                let mut f = (zu + t).sin()
                    + (0.8 * zv - 0.7 * t).sin()
                    + (0.6 * (zu + zv) + 0.5 * t).sin()
                    + (1.5 * zr - 1.3 * t).sin();
                f += tune::SWIRL * (tune::SWIRL_ARMS * v.atan2(u) + 2.0 * zr - 2.0 * t).sin();
                let f = f / (4.0 + tune::SWIRL);

                let mut i = 0.5 + 0.5 * f;
                let d = r - ripple_r;
                i += self.pulse * (-d * d * tune::RIPPLE_SHARPNESS).exp();
                let i = (i * tune::LEVEL + tune::FLASH * self.pulse * i).clamp(0.0, 1.0);
                if i < tune::CUTOFF {
                    continue;
                }
                let hue = tune::HUE_SPREAD * f + self.hue + tune::HUE_RADIAL * r;
                let value = tune::MIN_VALUE + (1.0 - tune::MIN_VALUE) * i;
                px.set(x, y, hsv(hue, tune::SATURATION, value));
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
    fn draws_something_and_survives_zero() {
        let mut p = Plasma::default();
        p.resize(20, 8);
        p.step(0.03);
        p.poke(Poke::Key);
        p.step(0.03);
        let mut px = Pixels::new(20, 8);
        p.draw(&mut px);
        assert!((0..px.height()).any(|y| (0..px.width()).any(|x| !px.get(x, y).is_black())));

        let mut z = Plasma::default();
        z.resize(0, 0);
        z.step(0.03);
        z.draw(&mut Pixels::new(0, 0));
    }
}
