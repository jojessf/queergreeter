//! Per-cell symbol matching. Adapted from termimg (`src/render.rs`).
//!
//! For each candidate glyph, split the cell's 8 sub-pixels by the glyph's mask,
//! take the mean colour of each side, and score the squared Oklab error of
//! drawing the cell with those two colours. The lowest error wins.

use crate::color::Oklab;
use crate::palette::Palette;
use crate::symbols::Symbol;

/// A matched cell with free (unquantized) colours.
#[derive(Clone, Copy, Debug)]
pub struct Matched {
    pub ch: char,
    pub fg: Oklab,
    pub bg: Oklab,
}

/// Mean foreground/background colours under `mask`.
fn means(px: &[Oklab; 8], mask: u8) -> (Oklab, Oklab) {
    let (mut fg, mut bg) = (Oklab::ZERO, Oklab::ZERO);
    let (mut nf, mut nb) = (0u32, 0u32);
    for (i, &p) in px.iter().enumerate() {
        if mask & (1 << i) != 0 {
            fg = fg + p;
            nf += 1;
        } else {
            bg = bg + p;
            nb += 1;
        }
    }
    let fg_mean = if nf > 0 {
        fg.scale(1.0 / nf as f32)
    } else {
        Oklab::ZERO
    };
    let bg_mean = if nb > 0 {
        bg.scale(1.0 / nb as f32)
    } else {
        Oklab::ZERO
    };
    // Keep the unused colour sane when a partition is one-sided.
    match (nf, nb) {
        (0, _) => (bg_mean, bg_mean),
        (_, 0) => (fg_mean, fg_mean),
        _ => (fg_mean, bg_mean),
    }
}

fn error(px: &[Oklab; 8], mask: u8, fg: Oklab, bg: Oklab) -> f32 {
    px.iter()
        .enumerate()
        .map(|(i, &p)| p.dist2(if mask & (1 << i) != 0 { fg } else { bg }))
        .sum()
}

/// Lowest-error symbol with free colours (truecolour, or 256 quantized after).
///
/// With both colours at their side's mean, the squared error is the sum of
/// the sub-pixels' squared lengths (the same for every mask) less
/// |sum|² / count for each side. So the best mask is the one with the largest
/// such score, and each mask's sums are one addition of two small tables.
pub fn match_cell(px: &[Oklab; 8], symbols: &[Symbol]) -> Matched {
    /// Scores closer than this are rounding noise: the earlier symbol wins.
    const NOISE: f32 = 1e-6;
    let mut low = [Oklab::ZERO; 16];
    let mut high = [Oklab::ZERO; 16];
    for m in 1..16usize {
        let bit = m.trailing_zeros() as usize;
        low[m] = low[m & (m - 1)] + px[bit];
        high[m] = high[m & (m - 1)] + px[bit + 4];
    }
    let len2 = |c: Oklab| c.l * c.l + c.a * c.a + c.b * c.b;
    let mut best = 0;
    let mut best_score = f32::MIN;
    for (i, s) in symbols.iter().enumerate() {
        let (l, h) = ((s.mask & 15) as usize, (s.mask >> 4) as usize);
        let n = s.mask.count_ones() as usize;
        let score =
            len2(low[l] + high[h]) * PART[n] + len2(low[15 - l] + high[15 - h]) * PART[8 - n];
        if score > best_score + NOISE {
            best_score = score;
            best = i;
        }
    }
    let Some(s) = symbols.get(best) else {
        return Matched {
            ch: ' ',
            fg: Oklab::ZERO,
            bg: Oklab::ZERO,
        };
    };
    let (fg, bg) = means(px, s.mask);
    Matched { ch: s.ch, fg, bg }
}

/// 1 / n, and 0 for an empty side.
const PART: [f32; 9] = [
    0.0,
    1.0,
    1.0 / 2.0,
    1.0 / 3.0,
    1.0 / 4.0,
    1.0 / 5.0,
    1.0 / 6.0,
    1.0 / 7.0,
    1.0 / 8.0,
];

/// Lowest-error symbol when colours must come from small palettes: the error
/// is scored *after* quantizing, so a glyph that only looks good with colours
/// the palette lacks loses. Worth it for the 16-colour console, where the
/// symbol set is tiny anyway.
pub fn match_cell_quantized(
    px: &[Oklab; 8],
    symbols: &[Symbol],
    fg_pal: &Palette,
    bg_pal: &Palette,
) -> (char, u8, u8) {
    let mut best = (' ', 0u8, 0u8);
    let mut best_err = f32::MAX;
    for s in symbols {
        let (fg, bg) = means(px, s.mask);
        let (fi, bi) = (fg_pal.nearest(fg), bg_pal.nearest(bg));
        let err = error(px, s.mask, fg_pal.lab_of(fi), bg_pal.lab_of(bi));
        if err < best_err {
            best_err = err;
            best = (s.ch, fi, bi);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Rgb;
    use crate::symbols::GlyphSet;

    fn cell(top: Rgb, bottom: Rgb) -> [Oklab; 8] {
        let (t, b) = (Oklab::from_rgb(top), Oklab::from_rgb(bottom));
        [t, t, t, t, b, b, b, b]
    }

    #[test]
    fn half_block_for_split_cell() {
        let px = cell(Rgb::new(255, 255, 255), Rgb::BLACK);
        let m = match_cell(&px, GlyphSet::Blocks.symbols());
        // ▀ with white fg, or ▄ with white bg: both are exact.
        assert!(m.ch == '▀' || m.ch == '▄', "{}", m.ch);
    }

    #[test]
    fn console_quantized_uses_dark_backgrounds() {
        let white = Rgb::new(255, 255, 255);
        let px = cell(white, white);
        let (ch, fg, bg) = match_cell_quantized(
            &px,
            GlyphSet::Console.symbols(),
            &Palette::console16(),
            &Palette::console8(),
        );
        assert!(bg < 8);
        // Bright white is only reachable as a foreground, so expect █ in 15.
        assert_eq!((ch, fg), ('█', 15));
    }

    /// The shortcut must pick a glyph as good as trying every one the long way.
    #[test]
    fn match_cell_is_as_good_as_an_exhaustive_search() {
        let mut x = 0x2545_f491u32;
        let mut next = move || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x
        };
        for round in 0..400 {
            // From two flat colours up to eight unrelated ones.
            let colours: [Oklab; 8] = std::array::from_fn(|_| {
                let v = next().to_le_bytes();
                Oklab::from_rgb(Rgb::new(v[0], v[1], v[2]))
            });
            let kinds = 2 + round % 7;
            let px: [Oklab; 8] = std::array::from_fn(|_| colours[next() as usize % kinds]);
            for set in [
                GlyphSet::Console,
                GlyphSet::Blocks,
                GlyphSet::Braille,
                GlyphSet::All,
            ] {
                let cost = |mask: u8| {
                    let (fg, bg) = means(&px, mask);
                    error(&px, mask, fg, bg)
                };
                let least = set
                    .symbols()
                    .iter()
                    .map(|s| cost(s.mask))
                    .fold(f32::MAX, f32::min);
                let m = match_cell(&px, set.symbols());
                let mask = set.symbols().iter().find(|s| s.ch == m.ch).unwrap().mask;
                assert!(
                    cost(mask) <= least + 1e-5,
                    "{set:?}: {} vs {least}",
                    cost(mask)
                );
            }
        }
    }
}
