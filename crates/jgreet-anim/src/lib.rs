//! Animations for jojessgreet's panes. Each [`Animation`] draws into a
//! sub-pixel canvas; a [`Pane`] owns one animation plus its canvas and renders
//! it into a ratatui buffer through a [`jgreet_render::Renderer`].
//!
//! Animations are decoration: they never see keystroke contents, only that a
//! key was pressed ([`Poke`]).

pub mod bonsai;
pub mod clip;
pub mod effect;
pub mod fire;
pub mod fog;
pub mod life;
pub mod matrix;
pub mod plasma;
pub mod rainstorm;
pub mod ring;
pub mod rng;
pub mod sakura;
pub mod thunderstorm;
pub mod warp;

use jgreet_render::{GlyphSet, Pixels, Renderer, Rgb};
use ratatui_core::buffer::Buffer;
use ratatui_core::layout::Rect;
use ratatui_core::style::Color;

pub use bonsai::Bonsai;
pub use clip::{Clip, ClipPlayer, Fit};
pub use fire::Fire;
pub use fog::Fog;
pub use life::Life;
pub use matrix::Matrix;
pub use plasma::Plasma;
pub use rainstorm::Rainstorm;
pub use ring::{Ring, RingStyle};
pub use rng::Rng;
pub use sakura::BonsaiSakura;
pub use thunderstorm::Thunderstorm;
pub use warp::Warp;

/// Something happened that an animation may react to. Carries no data: an
/// animation must never learn what was typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Poke {
    Key,
    AuthFailed,
    AuthOk,
    /// What was typed so far has been thrown away.
    Cleared,
}

/// What the login is doing right now, for animations that show it. As with
/// [`Poke`], never anything about what was typed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// A password is being checked.
    pub checking: bool,
    /// Caps lock is on.
    pub caps: bool,
}

pub trait Animation: Send {
    fn name(&self) -> &'static str;
    /// Called with the pane's size in cells whenever it changes (and first).
    fn resize(&mut self, cols: u16, rows: u16);
    /// Advance by `dt` seconds.
    fn step(&mut self, dt: f64);
    fn poke(&mut self, _poke: Poke) {}
    /// Called when the login's state changes; most animations ignore it.
    fn set_status(&mut self, _status: Status) {}
    /// For animations with a keypress pulse of their own (plasma): turn it
    /// on or off and return true, so [`Pane::with_pulse`] doesn't layer the
    /// generic [`effect::Pulse`] over it. Others keep the default (false).
    fn own_pulse(&mut self, _on: bool) -> bool {
        false
    }
    /// Draw into a canvas already cleared to black (black = background).
    fn draw(&self, px: &mut Pixels);
    /// Preferred glyphs; the renderer's profile may narrow them.
    fn glyphs(&self) -> GlyphSet {
        GlyphSet::Blocks
    }
}

/// Builds an animation from its config name.
pub fn by_name(name: &str, rng: &mut Rng, glyphs: Option<GlyphSet>) -> Option<Box<dyn Animation>> {
    Some(match name {
        "life" => Box::new(Life::new(rng.fork())),
        "fire" => Box::new(Fire::new(rng.fork())),
        "bonsai" => Box::new(Bonsai::new(rng.fork(), glyphs.unwrap_or(GlyphSet::Blocks))),
        "matrix" => Box::new(Matrix::new(rng.fork(), glyphs.unwrap_or(GlyphSet::Braille))),
        "plasma" => Box::new(Plasma::new(glyphs.unwrap_or(GlyphSet::Blocks))),
        "bonsai-sakura" => Box::new(BonsaiSakura::new(
            rng.fork(),
            glyphs.unwrap_or(GlyphSet::Blocks),
        )),
        // Thin streaks: braille unless the config says otherwise.
        "rainstorm" => Box::new(Rainstorm::new(
            rng.fork(),
            glyphs.unwrap_or(GlyphSet::Braille),
        )),
        "thunderstorm" => Box::new(Thunderstorm::new(
            rng.fork(),
            glyphs.unwrap_or(GlyphSet::Braille),
        )),
        "fog" => Box::new(Fog::new(rng.fork(), glyphs.unwrap_or(GlyphSet::Blocks))),
        "warp" => Box::new(Warp::new(rng.fork(), glyphs.unwrap_or(GlyphSet::Braille))),
        "ring" => Box::new(Ring::new(
            rng.fork(),
            glyphs.unwrap_or(GlyphSet::Blocks),
            RingStyle::default(),
        )),
        _ => return None,
    })
}

/// An animation, its canvas, and any effects layered over it.
pub struct Pane {
    anim: Box<dyn Animation>,
    px: Pixels,
    sized: bool,
    pulse: Option<effect::Pulse>,
    background: Color,
    transparent: bool,
}

impl Pane {
    pub fn new(anim: Box<dyn Animation>) -> Self {
        Pane {
            anim,
            px: Pixels::default(),
            sized: false,
            pulse: None,
            background: Color::Reset,
            transparent: false,
        }
    }

    /// What black pixels show: a colour from [`Renderer::background`], or
    /// `Color::Reset` (the default) for the terminal's own background.
    pub fn with_background(mut self, background: Color) -> Self {
        self.background = background;
        self
    }

    /// Blend over whatever is already in the buffer; black is see-through.
    pub fn with_transparency(mut self, on: bool) -> Self {
        self.transparent = on;
        self
    }

    /// Keypress pulse on or off. An animation with its own pulse (plasma)
    /// just switches that; anything else gets [`effect::Pulse`] applied over
    /// its drawing when `on`. Without this call, a pane keeps the
    /// animation's default (plasma pulses, the rest don't).
    pub fn with_pulse(mut self, on: bool) -> Self {
        let own = self.anim.own_pulse(on);
        self.pulse = (on && !own).then(effect::Pulse::new);
        self
    }

    pub fn name(&self) -> &'static str {
        self.anim.name()
    }

    pub fn step(&mut self, dt: f64) {
        if self.sized {
            self.anim.step(dt);
            if let Some(p) = &mut self.pulse {
                p.step(dt);
            }
        }
    }

    pub fn poke(&mut self, poke: Poke) {
        if self.sized {
            self.anim.poke(poke);
            if let Some(p) = &mut self.pulse {
                p.poke(poke);
            }
        }
    }

    pub fn set_status(&mut self, status: Status) {
        self.anim.set_status(status);
    }

    pub fn render(&mut self, area: Rect, buf: &mut Buffer, renderer: &Renderer) {
        if !self.sized || (self.px.cols(), self.px.rows()) != (area.width, area.height) {
            self.px.resize(area.width, area.height);
            self.anim.resize(area.width, area.height);
            self.sized = true;
        }
        self.px.clear(Rgb::BLACK);
        self.anim.draw(&mut self.px);
        if let Some(p) = &self.pulse {
            p.apply(&mut self.px);
        }
        if self.transparent {
            renderer.draw_over(&self.px, self.anim.glyphs(), area, buf);
        } else {
            renderer.draw_on(&self.px, self.anim.glyphs(), area, buf, self.background);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jgreet_render::Profile;

    /// Every name `by_name` knows.
    const ALL: [&str; 11] = [
        "ring",
        "life",
        "fire",
        "bonsai",
        "matrix",
        "plasma",
        "bonsai-sakura",
        "rainstorm",
        "thunderstorm",
        "fog",
        "warp",
    ];

    #[test]
    fn panes_render_and_resize() {
        let r = Renderer::new(Profile::Truecolor);
        let mut rng = Rng::new(3);
        for name in ALL {
            let mut pane = Pane::new(by_name(name, &mut rng, None).unwrap());
            for area in [
                Rect::new(0, 0, 10, 5),
                Rect::new(2, 1, 0, 0),
                Rect::new(5, 5, 30, 12),
            ] {
                let mut buf = Buffer::empty(Rect::new(0, 0, 40, 20));
                pane.step(0.03);
                pane.poke(Poke::Key);
                pane.render(area, &mut buf, &r);
            }
        }
        assert!(by_name("nope", &mut rng, None).is_none());
    }

    #[test]
    fn pulse_panes_render_at_any_size() {
        let r = Renderer::new(Profile::Truecolor);
        let mut rng = Rng::new(5);
        for name in ALL {
            for on in [true, false] {
                let mut pane = Pane::new(by_name(name, &mut rng, None).unwrap()).with_pulse(on);
                for area in [
                    Rect::new(0, 0, 0, 0),
                    Rect::new(1, 1, 1, 1),
                    Rect::new(0, 0, 12, 6),
                ] {
                    let mut buf = Buffer::empty(Rect::new(0, 0, 20, 10));
                    pane.render(area, &mut buf, &r);
                    pane.poke(Poke::Key);
                    pane.step(0.03);
                    pane.render(area, &mut buf, &r);
                }
            }
        }
    }

    #[test]
    fn pulse_effect_only_where_needed() {
        let mut rng = Rng::new(1);
        let life = || Pane::new(Box::new(Life::new(Rng::new(2))));
        assert!(life().pulse.is_none());
        assert!(life().with_pulse(true).pulse.is_some());
        assert!(life().with_pulse(false).pulse.is_none());
        // Plasma pulses by itself; never twice.
        let plasma = by_name("plasma", &mut rng, None).unwrap();
        assert!(Pane::new(plasma).with_pulse(true).pulse.is_none());
    }

    #[test]
    fn pulse_lights_an_empty_pane() {
        // A gif-less, all-black animation: only the ring can light it.
        struct Blank;
        impl Animation for Blank {
            fn name(&self) -> &'static str {
                "blank"
            }
            fn resize(&mut self, _: u16, _: u16) {}
            fn step(&mut self, _: f64) {}
            fn draw(&self, _: &mut Pixels) {}
        }
        let r = Renderer::new(Profile::Truecolor);
        let area = Rect::new(0, 0, 20, 8);
        let mut pane = Pane::new(Box::new(Blank)).with_pulse(true);
        let mut buf = Buffer::empty(area);
        pane.render(area, &mut buf, &r);
        assert!(pane.px.cell(10, 4).iter().all(|c| c.is_black()));
        pane.poke(Poke::Key);
        pane.step(0.1);
        pane.render(area, &mut buf, &r);
        let lit = (0..pane.px.height())
            .any(|y| (0..pane.px.width()).any(|x| !pane.px.get(x, y).is_black()));
        assert!(lit);
    }
}
