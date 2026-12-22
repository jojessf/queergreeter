//! A big digital clock: hours and minutes, with the date underneath, in the
//! usage meter's little font scaled up to fill the pane.

use jgreet_render::{GlyphSet, Pixels, Rgb};

use crate::Animation;
use crate::usage::font;

/// Time of day colours, left to right: blue, pink, white, pink, blue.
const BANDS: [Rgb; 5] = [
    Rgb::new(91, 206, 250),
    Rgb::new(245, 169, 184),
    Rgb::new(255, 255, 255),
    Rgb::new(245, 169, 184),
    Rgb::new(91, 206, 250),
];
const DATE: Rgb = Rgb::new(170, 170, 190);
/// Colon blinks (on, then off) per second.
const BLINKS_PER_SEC: f64 = 1.0;

/// Local wall-clock time.
#[derive(Clone, Copy, Debug, Default)]
struct Now {
    year: i32,
    month: i32,
    day: i32,
    hour: i32,
    minute: i32,
    second: i32,
}

fn local_now() -> Option<Now> {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs() as libc::time_t;
    // SAFETY: `tm` is plain data that localtime_r fills in; both pointers are
    // to live locals, and the reentrant form shares no static buffer.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&secs, &mut tm).is_null() {
            return None;
        }
        tm
    };
    Some(Now {
        year: tm.tm_year + 1900,
        month: tm.tm_mon + 1,
        day: tm.tm_mday,
        hour: tm.tm_hour,
        minute: tm.tm_min,
        second: tm.tm_sec,
    })
}

/// Width of `s` in font pixels: 3 per glyph and 1 between.
fn width(s: &str) -> usize {
    (s.len() * 4).saturating_sub(1)
}

/// Writes `s` with each font pixel `scale` sub-pixels wide and twice as tall,
/// so it lands on cell quadrants when `y0` is even.
fn text(
    px: &mut Pixels,
    x0: usize,
    y0: usize,
    s: &str,
    scale: usize,
    colour: impl Fn(usize) -> Rgb,
) {
    for (i, ch) in s.chars().enumerate() {
        for (row, bits) in font(ch).into_iter().enumerate() {
            for col in 0..3 {
                if bits & (4 >> col) == 0 {
                    continue;
                }
                let x = x0 + (i * 4 + col) * scale;
                for dy in 0..scale * 2 {
                    for dx in 0..scale {
                        px.set(x + dx, y0 + row * scale * 2 + dy, colour(x + dx - x0));
                    }
                }
            }
        }
    }
}

#[derive(Default)]
pub struct Clock {
    now: Option<Now>,
    /// Seconds until the time is read again.
    wait: f64,
    colour: Option<Rgb>,
    seconds: bool,
    /// Seconds running, for the blink.
    t: f64,
}

impl Clock {
    /// Show seconds too: `13:53:07`.
    pub fn with_seconds(mut self, on: bool) -> Self {
        self.seconds = on;
        self
    }

    /// Lit for the first half of each blink.
    fn colon_lit(&self) -> bool {
        ((self.t * BLINKS_PER_SEC * 2.0) as u64).is_multiple_of(2)
    }

    pub fn new() -> Self {
        Clock {
            now: local_now(),
            ..Clock::default()
        }
    }
}

impl Animation for Clock {
    fn name(&self) -> &'static str {
        "clock"
    }

    fn resize(&mut self, _cols: u16, _rows: u16) {}

    fn step(&mut self, dt: f64) {
        let dt = dt.clamp(0.0, 0.1);
        self.t += dt;
        self.wait -= dt;
        if self.wait <= 0.0 {
            self.wait = 0.1;
            self.now = local_now();
        }
    }

    fn set_label_color(&mut self, colour: Rgb) {
        self.colour = Some(colour);
    }

    fn draw(&self, px: &mut Pixels) {
        let Some(t) = self.now else { return };
        let (w, h) = (px.width(), px.height());
        let colon = if self.colon_lit() { ':' } else { ' ' };
        let mut time = format!("{:02}{colon}{:02}", t.hour, t.minute);
        if self.seconds {
            time = format!("{time}{colon}{:02}", t.second);
        }
        let date = format!("{:04}-{:02}-{:02}", t.year, t.month, t.day);
        // The date is shown when the time still fits above it.
        let dated = w >= width(&date) && h >= 24;
        let room = if dated { h - 12 } else { h };
        let scale = (w / width(&time)).min(room / 10);
        if scale == 0 {
            return;
        }
        let (tw, th) = (width(&time) * scale, 10 * scale);
        let block = th + if dated { 12 } else { 0 };
        // Even, to stay on quadrant boundaries.
        let top = ((h - block) / 2) & !1;
        let bands = |x: usize| {
            self.colour
                .unwrap_or(BANDS[(x * BANDS.len() / tw).min(BANDS.len() - 1)])
        };
        text(px, (w - tw) / 2, top, &time, scale, bands);
        if dated {
            let colour = self.colour.unwrap_or(DATE);
            text(px, (w - width(&date)) / 2, top + th + 2, &date, 1, |_| {
                colour
            });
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
    fn colons_blink_once_a_second() {
        let mut c = Clock::new();
        // Two seconds at 60 steps a second, counting each time it lights up.
        let (mut was, mut blinks) = (false, 0);
        for _ in 0..120 {
            let lit = c.colon_lit();
            blinks += u32::from(lit && !was);
            was = lit;
            c.step(1.0 / 60.0);
        }
        assert_eq!(blinks, 2);
    }

    #[test]
    fn seconds_make_the_time_wider() {
        let span = |on: bool| {
            // Too short for the date, which is wider than the time.
            let mut px = Pixels::new(60, 4);
            Clock::new().with_seconds(on).draw(&mut px);
            let lit = |x: &usize| (0..px.height()).any(|y| !px.get(*x, y).is_black());
            let xs: Vec<usize> = (0..px.width()).filter(lit).collect();
            xs.last().unwrap() - xs.first().unwrap()
        };
        assert!(span(true) > span(false));
    }

    #[test]
    fn reads_a_plausible_time_and_draws_at_any_size() {
        let t = local_now().unwrap();
        assert!(t.year >= 2024 && (1..=12).contains(&t.month) && t.hour < 24);
        let mut c = Clock::new();
        for (cols, rows) in [(0, 0), (1, 1), (9, 3), (12, 8), (80, 30), (200, 2)] {
            c.step(0.1);
            c.draw(&mut Pixels::new(cols, rows));
        }
        let mut px = Pixels::new(30, 10);
        c.draw(&mut px);
        assert!((0..px.height()).any(|y| (0..px.width()).any(|x| !px.get(x, y).is_black())));
    }
}
