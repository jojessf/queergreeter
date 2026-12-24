//! A softly glowing ring. Every keypress sends two or three smooth waves
//! swelling out of it at random places, like a circular waveform display;
//! they fan out along the ring and sink back. Meant for a small pane with
//! `background = "transparent"`.
//!
//! It also stands in for a password box: a comet runs round the ring while a
//! password is checked, it turns red after a wrong one, and amber while caps
//! lock is on. Clearing the password drops the waves and sends a grey pulse
//! out of the ring.

use std::f64::consts::{PI, TAU};

use jgreet_render::{GlyphSet, Pixels, Rgb};

use crate::{Animation, Poke, Rng, Status};

mod tune {
    /// Ring radius, as a part of the pane's half-size (the rest is for waves).
    pub const RADIUS: f64 = 0.62;
    /// Thickness of the ring's core and reach of its glow, in sub-pixels
    /// at the least, or as a part of the radius.
    pub const CORE: (f64, f64) = (0.8, 0.045);
    pub const GLOW: (f64, f64) = (2.0, 0.16);
    /// Brightness of core and glow at rest; what a keypress adds.
    pub const CORE_LEVEL: f64 = 0.62;
    pub const GLOW_LEVEL: f64 = 0.26;
    pub const KEY_LEVEL: f64 = 0.3;
    /// Slow breathing: strength and speed (radians per second).
    pub const BREATH: f64 = 0.12;
    pub const BREATH_SPEED: f64 = 1.1;
    /// Waves: time to rise, time constant of the fall, end of life (s).
    pub const RISE: f64 = 0.12;
    pub const FALL: f64 = 0.65;
    pub const LIFE: f64 = 2.8;
    /// Half-width when born (radians, random within) and growth per second.
    pub const WIDTH: (f64, f64) = (0.3, 0.6);
    pub const FAN_OUT: f64 = 0.55;
    /// Fastest drift along the ring (radians per second).
    pub const DRIFT: f64 = 0.7;
    /// Ripples within a wave: per radian, and how fast they run.
    pub const RIPPLES: (f64, f64) = (5.0, 9.0);
    pub const RIPPLE_SPEED: f64 = 7.0;
    /// Peaks vary by this part either way.
    pub const JITTER: f64 = 0.3;
    /// Brightness of a wave's crest line and of the area under it.
    pub const CREST: f64 = 1.0;
    pub const UNDER: f64 = 0.4;
    /// Most waves at once; the oldest go first.
    pub const MAX_WAVES: usize = 30;
    /// Comet speed (radians per second) while a password is checked.
    pub const COMET_SPEED: f64 = 6.0;
    /// Time constants (s): the key flash, the red of a wrong password, and
    /// fading into and out of the checking and caps lock looks.
    pub const KEY_FADE: f64 = 0.25;
    pub const FAIL_FADE: f64 = 0.9;
    pub const BLEND: f64 = 0.12;
    /// The grey pulse of a cleared password: time constant of its fade (s),
    /// how far its ripples get (parts of the radius) and how fast (time
    /// constant, s), their thickness (parts of the radius) and brightness.
    pub const CLEAR_FADE: f64 = 0.35;
    pub const CLEAR_REACH: f64 = 0.5;
    pub const CLEAR_SPEED: f64 = 0.25;
    pub const CLEAR_WIDTH: f64 = 0.09;
    pub const CLEAR_LEVEL: f64 = 0.75;
    /// Anything dimmer (0..255) stays black, that is, see-through.
    pub const MIN: f64 = 9.0;
}

const RED: (Rgb, Rgb) = (Rgb::new(255, 20, 40), Rgb::new(255, 90, 60));
const GREY: (Rgb, Rgb) = (Rgb::new(130, 134, 142), Rgb::new(185, 189, 198));
const AMBER: (Rgb, Rgb) = (Rgb::new(255, 140, 0), Rgb::new(255, 200, 60));

/// Colours and wave heights; see [`Default`] for the built-in ones.
#[derive(Clone, Debug, PartialEq)]
pub struct RingStyle {
    /// The ring drifts between these two colours.
    pub ring: (Rgb, Rgb),
    /// Each wave takes one of these ranges, running from the first colour at
    /// the ring to the second at the crest.
    pub waves: Vec<(Rgb, Rgb)>,
    /// One wave per entry, peaking at about this part of the ring's radius.
    /// With three or more, a keypress sometimes leaves one out.
    pub peaks: Vec<f64>,
}

impl Default for RingStyle {
    fn default() -> Self {
        RingStyle {
            ring: (Rgb::new(0, 150, 220), Rgb::new(0, 255, 240)),
            waves: vec![
                (Rgb::new(0, 140, 255), Rgb::new(60, 255, 245)),
                (Rgb::new(150, 0, 255), Rgb::new(255, 60, 220)),
            ],
            peaks: vec![0.3, 0.3, 0.45],
        }
    }
}

struct Wave {
    age: f64,
    at: f64,
    width: f64,
    drift: f64,
    /// Part of the radius.
    peak: f64,
    ripples: f64,
    phase: f64,
    colours: (Rgb, Rgb),
}

impl Wave {
    /// Height at `angle`, as a part of the radius.
    fn height(&self, angle: f64) -> f64 {
        let off = (angle - self.at + PI).rem_euclid(TAU) - PI;
        let width = self.width + tune::FAN_OUT * self.age;
        let x = off / width;
        if x.abs() > 2.6 {
            return 0.0;
        }
        let rise = (self.age / tune::RISE).min(1.0);
        let fall = (-(self.age - tune::RISE).max(0.0) / tune::FALL).exp();
        let ripple =
            0.7 + 0.3 * (off * self.ripples + self.phase - self.age * tune::RIPPLE_SPEED).cos();
        self.peak * rise * rise * (3.0 - 2.0 * rise) * fall * (-x * x).exp() * ripple
    }
}

pub struct Ring {
    w: usize,
    h: usize,
    t: f64,
    rng: Rng,
    glyphs: GlyphSet,
    style: RingStyle,
    waves: Vec<Wave>,
    status: Status,
    /// 0..1 levels.
    key: f64,
    fail: f64,
    clear: f64,
    /// Seconds since the last clear.
    since_clear: f64,
    checking: f64,
    caps: f64,
}

impl Ring {
    pub fn new(rng: Rng, glyphs: GlyphSet, style: RingStyle) -> Self {
        Ring {
            w: 0,
            h: 0,
            t: 0.0,
            rng,
            glyphs,
            style,
            waves: Vec::new(),
            status: Status::default(),
            key: 0.0,
            fail: 0.0,
            clear: 0.0,
            since_clear: 0.0,
            checking: 0.0,
            caps: 0.0,
        }
    }

    fn between(&mut self, (lo, hi): (f64, f64)) -> f64 {
        lo + (hi - lo) * self.rng.random()
    }

    fn add_waves(&mut self) {
        let mut peaks = self.style.peaks.clone();
        if peaks.len() > 2 && self.rng.random() < 0.35 {
            peaks.remove(self.rng.below(peaks.len()));
        }
        for peak in peaks {
            let Some(&colours) = self.style.waves.get(self.rng.below(self.style.waves.len()))
            else {
                return;
            };
            let wave = Wave {
                age: 0.0,
                at: self.between((0.0, TAU)),
                width: self.between(tune::WIDTH),
                drift: self.between((-tune::DRIFT, tune::DRIFT)),
                peak: peak * self.between((1.0 - tune::JITTER, 1.0 + tune::JITTER)),
                ripples: self.between(tune::RIPPLES),
                phase: self.between((0.0, TAU)),
                colours,
            };
            if self.waves.len() >= tune::MAX_WAVES {
                self.waves.remove(0);
            }
            self.waves.push(wave);
        }
    }

    /// A colour pair as it looks right now: red after a wrong password,
    /// amber under caps lock, grey just after a clear.
    fn tint(&self, c: (Rgb, Rgb)) -> ([f64; 3], [f64; 3]) {
        let one = |c: Rgb, amber: Rgb, red: Rgb, grey: Rgb| {
            let c = lerp(floats(c), floats(amber), 0.85 * self.caps);
            let c = lerp(c, floats(red), self.fail);
            lerp(c, floats(grey), self.clear)
        };
        (
            one(c.0, AMBER.0, RED.0, GREY.0),
            one(c.1, AMBER.1, RED.1, GREY.1),
        )
    }
}

impl Animation for Ring {
    fn name(&self) -> &'static str {
        "ring"
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        self.w = cols as usize * jgreet_render::pixels::SUB_X;
        self.h = rows as usize * jgreet_render::pixels::SUB_Y;
    }

    fn step(&mut self, dt: f64) {
        let dt = dt.clamp(0.0, 0.1);
        self.t += dt;
        self.key *= (-dt / tune::KEY_FADE).exp();
        self.fail *= (-dt / tune::FAIL_FADE).exp();
        self.clear *= (-dt / tune::CLEAR_FADE).exp();
        self.since_clear += dt;
        let ease = 1.0 - (-dt / tune::BLEND).exp();
        let goal = |on: bool| if on { 1.0 } else { 0.0 };
        self.checking += (goal(self.status.checking) - self.checking) * ease;
        self.caps += (goal(self.status.caps) - self.caps) * ease;
        for w in &mut self.waves {
            w.age += dt;
            w.at += w.drift * dt;
        }
        self.waves.retain(|w| w.age < tune::LIFE);
    }

    fn poke(&mut self, poke: Poke) {
        match poke {
            Poke::Key => {
                self.key = 1.0;
                self.add_waves();
            }
            Poke::AuthFailed => self.fail = 1.0,
            Poke::Cleared => {
                self.waves.clear();
                self.key = 0.0;
                self.fail = 0.0;
                self.clear = 1.0;
                self.since_clear = 0.0;
            }
            Poke::AuthOk => {}
        }
    }

    fn set_status(&mut self, status: Status) {
        self.status = status;
    }

    fn draw(&self, px: &mut Pixels) {
        let (w, h) = (self.w as f64, self.h as f64);
        let radius = w.min(h) / 2.0 * tune::RADIUS;
        if radius < 1.0 {
            return;
        }
        let size = |(least, part): (f64, f64)| least.max(part * radius);
        let (core, glow) = (size(tune::CORE), size(tune::GLOW));
        let breath = 1.0 + tune::BREATH * (self.t * tune::BREATH_SPEED).sin();
        let lift = tune::KEY_LEVEL * self.key.max(self.fail);
        let ring = self.tint(self.style.ring);
        let ripple =
            radius * tune::CLEAR_REACH * (1.0 - (-self.since_clear / tune::CLEAR_SPEED).exp());
        let ripple_width = (radius * tune::CLEAR_WIDTH).max(1.0);
        let waves: Vec<_> = self
            .waves
            .iter()
            .map(|w| (w, self.tint(w.colours)))
            .collect();
        for y in 0..self.h {
            let v = y as f64 + 0.5 - h / 2.0;
            for x in 0..self.w {
                let u = x as f64 + 0.5 - w / 2.0;
                let d = (u * u + v * v).sqrt() - radius;
                let angle = v.atan2(u);
                let mut sum = [0.0; 3];
                let mut total = 0.0;

                let shape = (tune::CORE_LEVEL + lift) * (-(d / core).powi(2)).exp()
                    + (tune::GLOW_LEVEL + lift) * (-d.abs() / glow).exp();
                // The comet: bright head, a tail fading over the full circle.
                let behind = (self.t * tune::COMET_SPEED - angle).rem_euclid(TAU) / TAU;
                let comet = 0.25 + 1.75 * (1.0 - behind).powi(3);
                let level = shape * breath * (1.0 + (comet - 1.0) * self.checking);
                let mix = 0.5 + 0.5 * (angle + self.t * 0.4).sin();
                add(&mut sum, lerp(ring.0, ring.1, mix), level);
                total += level;

                if self.clear > 0.01 {
                    // One ripple outwards and one inwards.
                    let off = (d.abs() - ripple) / ripple_width;
                    let level = tune::CLEAR_LEVEL * self.clear * (-off * off).exp();
                    add(&mut sum, floats(GREY.1), level);
                    total += level;
                }

                for (wave, colours) in &waves {
                    let top = wave.height(angle) * radius;
                    if d < -1.0 || top < 0.15 || d > top + 1.5 {
                        continue;
                    }
                    // Soft edges, so heights between whole sub-pixels show.
                    let crest = (-(d - top).powi(2) / 0.7).exp() * (top / 1.2).min(1.0);
                    let under = (top - d + 0.5).clamp(0.0, 1.0) * (d + 1.0).clamp(0.0, 1.0);
                    let level = tune::CREST * crest + tune::UNDER * under;
                    let up = (d / top).clamp(0.0, 1.0);
                    add(&mut sum, lerp(colours.0, colours.1, up), level);
                    total += level;
                }

                // Overlaps mix their colours; only the brightness adds up, or a few
                // quick keys would turn everything white.
                if total > 1.0 {
                    sum = sum.map(|c| c / total);
                }
                if sum.iter().any(|c| *c >= tune::MIN) {
                    let c = sum.map(|c| c.round().clamp(0.0, 255.0) as u8);
                    px.set(x, y, Rgb::new(c[0], c[1], c[2]));
                }
            }
        }
    }

    fn glyphs(&self) -> GlyphSet {
        self.glyphs
    }
}

fn floats(c: Rgb) -> [f64; 3] {
    [c.r as f64, c.g as f64, c.b as f64]
}

fn lerp(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

fn add(sum: &mut [f64; 3], c: [f64; 3], level: f64) {
    for (s, c) in sum.iter_mut().zip(c) {
        *s += c * level;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring() -> (Ring, Pixels) {
        let mut r = Ring::new(Rng::new(7), GlyphSet::All, RingStyle::default());
        let px = Pixels::new(48, 13);
        r.resize(48, 13);
        (r, px)
    }

    fn picture(r: &Ring, px: &mut Pixels) -> Vec<Rgb> {
        px.clear(Rgb::BLACK);
        r.draw(px);
        (0..px.height())
            .flat_map(|y| (0..px.width()).map(move |x| (x, y)))
            .map(|(x, y)| px.get(x, y))
            .collect()
    }

    #[test]
    fn cyan_ring_with_see_through_middle_and_corners() {
        let (r, mut px) = ring();
        picture(&r, &mut px);
        assert!(px.get(48, 26).is_black());
        assert!(px.get(0, 0).is_black());
        let on = px.get(48 + 16, 26);
        assert!(on.g > 80 && on.b > 80 && on.r < 60, "{on:?}");
    }

    #[test]
    fn a_key_adds_two_or_three_waves_that_end() {
        let (mut r, mut px) = ring();
        let lit = |p: &[Rgb]| p.iter().filter(|c| !c.is_black()).count();
        let rest = lit(&picture(&r, &mut px));
        let mut seen = [false; 4];
        for _ in 0..40 {
            r.waves.clear();
            r.poke(Poke::Key);
            seen[r.waves.len()] = true;
        }
        assert_eq!(seen, [false, false, true, true]);
        for _ in 0..5 {
            r.step(0.03);
        }
        assert!(lit(&picture(&r, &mut px)) > rest);
        for _ in 0..100 {
            r.poke(Poke::Key);
        }
        assert!(r.waves.len() <= tune::MAX_WAVES);
        for _ in 0..100 {
            r.step(0.05);
        }
        assert!(r.waves.is_empty());
    }

    #[test]
    fn clearing_drops_the_waves_and_pulses_grey() {
        let (mut r, mut px) = ring();
        let settle = |r: &mut Ring| (0..60).for_each(|_| r.step(0.1));
        let before = picture(&r, &mut px);
        r.poke(Poke::Key);
        r.step(0.1);
        r.poke(Poke::Cleared);
        assert!(r.waves.is_empty());
        r.step(0.03);
        picture(&r, &mut px);
        let c = px.get(48 + 16, 26);
        assert!(c.r > 90 && c.r.abs_diff(c.b) < 40, "{c:?}");
        settle(&mut r);
        let after = picture(&r, &mut px);
        let lit = |p: &[Rgb]| p.iter().filter(|c| !c.is_black()).count();
        assert!(lit(&before).abs_diff(lit(&after)) < 200);
        let c = px.get(48 + 16, 26);
        assert!(c.b > 80 && c.r < 60, "{c:?}");
    }

    #[test]
    fn status_shows_and_clears() {
        let (mut r, mut px) = ring();
        let settle = |r: &mut Ring| (0..60).for_each(|_| r.step(0.1));
        let at = |r: &Ring, px: &mut Pixels| {
            picture(r, px);
            px.get(48 + 16, 26)
        };
        r.poke(Poke::AuthFailed);
        let c = at(&r, &mut px);
        assert!(c.r > 150 && c.b < 90, "{c:?}");
        settle(&mut r);
        r.set_status(Status {
            caps: true,
            checking: false,
        });
        settle(&mut r);
        let c = at(&r, &mut px);
        assert!(c.r > c.b, "{c:?}");
        r.set_status(Status::default());
        settle(&mut r);
        let c = at(&r, &mut px);
        assert!(c.b > c.r, "{c:?}");
    }

    #[test]
    fn empty_style_and_odd_sizes_are_fine() {
        let style = RingStyle {
            waves: vec![],
            peaks: vec![0.1],
            ..RingStyle::default()
        };
        let mut r = Ring::new(Rng::new(1), GlyphSet::Blocks, style);
        for (c, rows) in [(0, 0), (1, 1), (3, 40), (40, 2)] {
            r.resize(c, rows);
            r.poke(Poke::Key);
            r.step(0.03);
            r.draw(&mut Pixels::new(c, rows));
        }
    }
}
