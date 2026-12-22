//! Cell graphics for jojessgreet: draw into a sub-pixel [`Pixels`] canvas,
//! then [`Renderer::draw`] matches every cell to the best glyph and colour
//! pair for the terminal's [`Profile`] and writes it into a ratatui buffer.
//!
//! The matching core is adapted from termimg; nothing here knows about greetd.

pub mod color;
pub mod matcher;
pub mod palette;
pub mod pixels;
pub mod profile;
pub mod symbols;

pub use color::{Oklab, Rgb, hsv};
pub use pixels::Pixels;
pub use profile::Profile;
pub use symbols::GlyphSet;

use palette::Palette;
use ratatui_core::buffer::Buffer;
use ratatui_core::layout::Rect;
use ratatui_core::style::Color;
use symbols::Symbol;

/// Turns [`Pixels`] into ratatui cells for one profile. Build once; palettes
/// are precomputed.
pub struct Renderer {
    profile: Profile,
    pal256: Palette,
    fg16: Palette,
    bg8: Palette,
}

impl Renderer {
    pub fn new(profile: Profile) -> Self {
        Renderer {
            profile,
            pal256: Palette::xterm256_stable(),
            fg16: Palette::console16(),
            bg8: Palette::console8(),
        }
    }

    pub fn profile(&self) -> Profile {
        self.profile
    }

    /// Draws `px` into `area` of `buf`, top-left aligned and clipped to both.
    /// All-black cells become blank cells with the terminal's own background.
    pub fn draw(&self, px: &Pixels, glyphs: GlyphSet, area: Rect, buf: &mut Buffer) {
        self.draw_on(px, glyphs, area, buf, Color::Reset);
    }

    /// Like [`Renderer::draw`], but black pixels show `background` (a colour
    /// from [`Renderer::background`], or `Color::Reset` for the terminal's).
    pub fn draw_on(
        &self,
        px: &Pixels,
        glyphs: GlyphSet,
        area: Rect,
        buf: &mut Buffer,
        background: Color,
    ) {
        let area = area.intersection(buf.area);
        let symbols = self.profile.glyphs(glyphs).symbols();
        let cols = area.width.min(px.cols());
        let rows = area.height.min(px.rows());
        for row in 0..rows {
            for col in 0..cols {
                let raw = px.cell(col, row);
                let Some(cell) = buf.cell_mut((area.x + col, area.y + row)) else {
                    continue;
                };
                if raw.iter().all(|c| c.is_black()) {
                    cell.reset();
                    cell.set_bg(background);
                    continue;
                }
                let lab = raw.map(Oklab::from_rgb);
                // None = black, which must end up as the terminal background.
                let (ch, fg, bg) = match self.profile {
                    Profile::Truecolor => {
                        let m = matcher::match_cell(&lab, symbols);
                        (m.ch, rgb_color(m.fg.to_rgb()), rgb_color(m.bg.to_rgb()))
                    }
                    Profile::Indexed256 => {
                        let m = matcher::match_cell(&lab, symbols);
                        (
                            m.ch,
                            indexed_color(self.pal256.nearest(m.fg)),
                            indexed_color(self.pal256.nearest(m.bg)),
                        )
                    }
                    Profile::Console16 => {
                        let (ch, f, b) =
                            matcher::match_cell_quantized(&lab, symbols, &self.fg16, &self.bg8);
                        (ch, console_color(f), console_color(b))
                    }
                };
                match (fg, bg) {
                    (None, None) => {
                        cell.reset();
                        cell.set_bg(background);
                    }
                    (Some(f), None) => {
                        cell.set_char(ch).set_fg(f).set_bg(background);
                    }
                    // Black foreground: Reset there would be the terminal's
                    // default *text* colour (white specks on edges). Use the
                    // inverse glyph instead, so black lands in the background.
                    (None, Some(b)) => match inverse(symbols, ch) {
                        Some(inv) => {
                            cell.set_char(inv).set_fg(b).set_bg(background);
                        }
                        None => {
                            let black = match background {
                                Color::Reset => self.black(),
                                c => c,
                            };
                            cell.set_char(ch).set_fg(black).set_bg(b);
                        }
                    },
                    (Some(f), Some(b)) => {
                        cell.set_char(ch).set_fg(f).set_bg(b);
                    }
                }
            }
        }
    }
}

impl Renderer {
    /// `c` as a cell background for this profile: exact in truecolor, the
    /// nearest palette entry otherwise (the console has 8 background colours).
    /// Black is an explicit black, not the terminal's default.
    pub fn background(&self, c: Rgb) -> Color {
        if c.is_black() {
            return self.black();
        }
        let lab = Oklab::from_rgb(c);
        match self.profile {
            Profile::Truecolor => Color::Rgb(c.r, c.g, c.b),
            Profile::Indexed256 => {
                indexed_color(self.pal256.nearest(lab)).unwrap_or_else(|| self.black())
            }
            Profile::Console16 => {
                console_color(self.bg8.nearest(lab)).unwrap_or_else(|| self.black())
            }
        }
    }

    /// `c` as a text or line colour for this profile: exact in truecolor,
    /// else the nearest palette entry (16 on the console).
    pub fn foreground(&self, c: Rgb) -> Color {
        if c.is_black() {
            return self.black();
        }
        let lab = Oklab::from_rgb(c);
        match self.profile {
            Profile::Truecolor => Color::Rgb(c.r, c.g, c.b),
            Profile::Indexed256 => {
                indexed_color(self.pal256.nearest(lab)).unwrap_or_else(|| self.black())
            }
            Profile::Console16 => {
                console_color(self.fg16.nearest(lab)).unwrap_or_else(|| self.black())
            }
        }
    }

    /// An explicit black, for the rare cell with no inverse glyph.
    fn black(&self) -> Color {
        match self.profile {
            Profile::Truecolor => Color::Rgb(0, 0, 0),
            Profile::Indexed256 => Color::Indexed(16),
            Profile::Console16 => Color::Black,
        }
    }
}

/// The glyph with the opposite sub-pixel mask, if the set has one.
fn inverse(symbols: &[Symbol], ch: char) -> Option<char> {
    let mask = symbols.iter().find(|s| s.ch == ch)?.mask;
    symbols.iter().find(|s| s.mask == !mask).map(|s| s.ch)
}

/// Pure black is `None`: it becomes the terminal's default background.
fn rgb_color(c: Rgb) -> Option<Color> {
    (!c.is_black()).then_some(Color::Rgb(c.r, c.g, c.b))
}

fn indexed_color(i: u8) -> Option<Color> {
    // Index 16 is the cube's black.
    (i != 16).then_some(Color::Indexed(i))
}

/// Named colours emit the classic SGR 30-37/90-97 codes the console knows.
fn console_color(i: u8) -> Option<Color> {
    Some(match i {
        0 => return None,
        1 => Color::Red,
        2 => Color::Green,
        3 => Color::Yellow,
        4 => Color::Blue,
        5 => Color::Magenta,
        6 => Color::Cyan,
        7 => Color::Gray,
        8 => Color::DarkGray,
        9 => Color::LightRed,
        10 => Color::LightGreen,
        11 => Color::LightYellow,
        12 => Color::LightBlue,
        13 => Color::LightMagenta,
        14 => Color::LightCyan,
        _ => Color::White,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_pixels_take_the_given_background() {
        for profile in [Profile::Truecolor, Profile::Indexed256, Profile::Console16] {
            let r = Renderer::new(profile);
            let grey = r.background(Rgb::new(0x40, 0x40, 0x40));
            assert_ne!(grey, Color::Reset);
            assert_eq!(r.background(Rgb::BLACK), r.black());
            let mut px = Pixels::new(4, 2);
            px.set(0, 0, Rgb::new(255, 0, 0)); // cell 0: partly red, rest black
            let mut buf = Buffer::empty(Rect::new(0, 0, 2, 1));
            r.draw_on(&px, GlyphSet::Blocks, buf.area, &mut buf, grey);
            assert_eq!(buf[(1, 0)].bg, grey, "{profile:?}: all-black cell");
            assert_eq!(buf[(0, 0)].bg, grey, "{profile:?}: black part of a cell");
        }
    }

    #[test]
    fn draws_every_profile_at_odd_sizes_without_panicking() {
        for profile in [Profile::Truecolor, Profile::Indexed256, Profile::Console16] {
            let r = Renderer::new(profile);
            for (w, h) in [(0, 0), (1, 1), (3, 2), (80, 24)] {
                let mut px = Pixels::new(w, h);
                for y in 0..px.height() {
                    for x in 0..px.width() {
                        px.set(x, y, hsv((x + y) as f64 / 17.0, 0.8, 0.9));
                    }
                }
                // Buffer smaller and offset from the canvas on purpose.
                let mut buf = Buffer::empty(Rect::new(1, 1, 40, 10));
                for glyphs in [GlyphSet::Console, GlyphSet::Blocks, GlyphSet::All] {
                    r.draw(&px, glyphs, Rect::new(0, 0, 100, 100), &mut buf);
                }
            }
        }
    }

    #[test]
    fn black_cells_are_reset() {
        let r = Renderer::new(Profile::Truecolor);
        let px = Pixels::new(2, 1);
        let mut buf = Buffer::empty(Rect::new(0, 0, 2, 1));
        buf[(0, 0)].set_char('x');
        r.draw(&px, GlyphSet::Blocks, buf.area, &mut buf);
        assert_eq!(buf[(0, 0)].symbol(), " ");
    }

    /// Edge cells (part colour, part black) must never get a Reset
    /// foreground: that is the terminal's default text colour, i.e. white.
    #[test]
    fn edges_never_use_default_foreground() {
        for profile in [Profile::Truecolor, Profile::Indexed256, Profile::Console16] {
            let r = Renderer::new(profile);
            for glyphs in [
                GlyphSet::Console,
                GlyphSet::Blocks,
                GlyphSet::Braille,
                GlyphSet::All,
            ] {
                // Every 8-bit pattern of red on black, one per cell.
                let mut px = Pixels::new(256, 1);
                for m in 0..256usize {
                    for bit in 0..8 {
                        if m & (1 << bit) != 0 {
                            px.set(m * 2 + bit % 2, bit / 2, Rgb::new(220, 30, 30));
                        }
                    }
                }
                let mut buf = Buffer::empty(Rect::new(0, 0, 256, 1));
                r.draw(&px, glyphs, buf.area, &mut buf);
                for x in 0..256u16 {
                    let c = &buf[(x, 0)];
                    let blank = c.symbol() == " ";
                    assert!(
                        blank || c.fg != Color::Reset,
                        "{profile:?} {glyphs:?} pattern {x}: '{}' has a default foreground",
                        c.symbol()
                    );
                }
            }
        }
    }
}
