//! Where panes and the login box go, and how the box's text is laid out.

use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

use crate::PaneConfig;

/// A `(label, value)` row of the login box, e.g. `pass:` and its dots.
pub type Row = (String, Vec<Span<'static>>);

/// A pane's rectangle: its percentages of the screen less `gap` cells all
/// round, then `gap` cells off its right and bottom unless it reaches the
/// screen's edge. Panes that meet edge to edge get exactly `gap` cells
/// between them, and `gap` from the screen's edges.
pub fn pane_rect(p: &PaneConfig, area: Rect, gap: u16) -> Rect {
    let inner = Rect::new(
        area.x + gap.min(area.width / 2),
        area.y + gap.min(area.height / 2),
        area.width.saturating_sub(2 * gap),
        area.height.saturating_sub(2 * gap),
    );
    let pct = |v: u16, of: u16| (v as u32 * of as u32 / 100) as u16;
    let x0 = pct(p.x, inner.width);
    let y0 = pct(p.y, inner.height);
    let mut x1 = pct(p.x + p.w, inner.width);
    let mut y1 = pct(p.y + p.h, inner.height);
    if p.x + p.w < 100 {
        x1 = x1.saturating_sub(gap).max(x0);
    }
    if p.y + p.h < 100 {
        y1 = y1.saturating_sub(gap).max(y0);
    }
    Rect::new(inner.x + x0, inner.y + y0, x1 - x0, y1 - y0)
}

/// The login box: its pane's rectangle, grown (around its centre, inside the
/// screen) to at least MIN_LOGIN_W x MIN_LOGIN_H so it stays usable.
pub fn login_rect(p: &PaneConfig, area: Rect, gap: u16) -> Rect {
    const MIN_LOGIN_W: u16 = 30;
    const MIN_LOGIN_H: u16 = 5;
    let r = pane_rect(p, area, gap);
    let (x, w) = grow(r.x, r.width, MIN_LOGIN_W, area.x, area.width);
    let (y, h) = grow(r.y, r.height, MIN_LOGIN_H, area.y, area.height);
    Rect::new(x, y, w, h)
}

/// Grows the span `pos..pos+len` to `min` (at most `size`) around its centre,
/// kept inside `start..start+size`.
fn grow(pos: u16, len: u16, min: u16, start: u16, size: u16) -> (u16, u16) {
    if len >= min || size == 0 {
        return (pos, len);
    }
    let new = min.min(size);
    let mid = pos as i32 + len as i32 / 2;
    let lo = (mid - new as i32 / 2).clamp(start as i32, (start + size - new) as i32);
    (lo as u16, new)
}

/// Narrowest the field column gets, so the block doesn't move while typing.
const FIELD_W: usize = 16;

/// The login box's text for an inner area of `w` x `h` cells: the
/// `(label, value)` rows with their colons in one column and the values
/// left-aligned after them, the block centred across (on a field column of
/// at least FIELD_W, so typing doesn't move it); then `status`, if any
/// (QueerGreeter's session picker), unlabelled and centred on its own, so it
/// re-centres when it changes; then messages, each centred on its own; the
/// lot centred down. Short boxes drop the spacer lines first, then the
/// oldest messages.
pub fn login_lines(
    w: usize,
    h: usize,
    rows: Vec<Row>,
    status: Option<Line<'static>>,
    messages: &[(String, Color)],
) -> Vec<Line<'static>> {
    let dim = Style::new().fg(Color::DarkGray);
    let label_w = rows
        .iter()
        .map(|(l, _)| l.chars().count())
        .max()
        .unwrap_or(0);
    let value_w = rows
        .iter()
        .map(|(_, v)| v.iter().map(Span::width).sum::<usize>())
        .max()
        .unwrap_or(0)
        .max(FIELD_W);
    let left = " ".repeat(w.saturating_sub(label_w + 1 + value_w) / 2);
    let roomy = h >= rows.len() + usize::from(status.is_some()) + 2 + messages.len().max(1);

    let mut out = Vec::new();
    for (label, value) in rows {
        let mut spans = vec![
            Span::raw(left.clone()),
            Span::styled(format!("{label:>label_w$} "), dim),
        ];
        spans.extend(value);
        out.push(Line::from(spans));
    }
    if let Some(status) = status {
        if roomy {
            out.push(Line::raw(""));
        }
        out.push(status.centered());
    }
    let room = h.saturating_sub(out.len() + usize::from(roomy));
    let shown = &messages[messages.len().saturating_sub(room)..];
    if roomy && !shown.is_empty() {
        out.push(Line::raw(""));
    }
    for (text, color) in shown {
        out.push(Line::styled(text.clone(), Style::new().fg(*color)).centered());
    }
    // Equal blank lines above and below (an odd one goes below).
    let top = h.saturating_sub(out.len()) / 2;
    let mut lines = vec![Line::raw(""); top];
    lines.extend(out);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::widgets::Block;

    #[test]
    fn login_box_uses_its_pane_and_grows_when_tiny() {
        let area = Rect::new(0, 0, 174, 49);
        let p = PaneConfig::login_default();
        assert_eq!(login_rect(&p, area, 1), pane_rect(&p, area, 1));
        // 2% x 2% is far too small: grown around its centre, inside the screen.
        let tiny = PaneConfig::new("login", 98, 50, 2, 2);
        let r = login_rect(&tiny, area, 1);
        assert_eq!((r.width, r.height), (30, 5));
        assert!(r.right() <= area.right() && r.bottom() <= area.bottom());
        let r = login_rect(&tiny, Rect::new(0, 0, 10, 3), 1);
        assert_eq!((r.width, r.height), (10, 3));
    }

    #[test]
    fn pane_rects_tile_without_gaps() {
        let area = Rect::new(0, 0, 241, 67);
        let l = pane_rect(&PaneConfig::new("life", 0, 0, 25, 50), area, 0);
        let r = pane_rect(&PaneConfig::new("life", 25, 0, 75, 50), area, 0);
        assert_eq!(l.right(), r.x);
        assert_eq!(l.width + r.width, 241);
        let full = pane_rect(&PaneConfig::new("life", 0, 0, 100, 100), area, 0);
        assert_eq!(full, area);
    }

    fn text(l: &Line) -> String {
        l.spans.iter().map(|s| s.content.as_ref()).collect()
    }

    fn rows(user: &str, pass: &str) -> Vec<Row> {
        vec![
            ("user:".into(), vec![Span::raw(user.to_string())]),
            ("pass:".into(), vec![Span::raw(pass.to_string())]),
        ]
    }

    fn env(name: &str) -> Option<Line<'static>> {
        Some(Line::raw(format!("◂ {name} ▸")))
    }

    #[test]
    fn login_text_is_centred_and_colon_aligned() {
        let lines = login_lines(52, 9, rows("jojess", ""), env("i3 · x11"), &[]);
        // 3 rows + 1 spacer = 4 lines in 9: 2 blank above, 3 below.
        assert_eq!(lines.len(), 6);
        assert!(lines[..2].iter().all(|l| text(l).is_empty()));
        let (u, p) = (text(&lines[2]), text(&lines[3]));
        assert!(text(&lines[4]).is_empty());
        // Colons line up; values start one column after them.
        let colon = u.find(':').unwrap();
        assert_eq!(p.find(':'), Some(colon));
        assert_eq!(&u[colon + 2..], "jojess");
        // Block = 5 label + 1 + 16 field = 22 wide in 52: 15 each side.
        assert_eq!(u.find('u'), Some(15));
        // The session picker: no label, centred on its own.
        assert_eq!(text(&lines[5]), "◂ i3 · x11 ▸");
        assert_eq!(lines[5].alignment, Some(ratatui::layout::Alignment::Center));
        // Typing (or another session) doesn't move the fields.
        let typed = login_lines(
            52,
            9,
            rows("jojessfurryqueer", "••••"),
            env("sway · wayland"),
            &[],
        );
        assert_eq!(text(&typed[2]).find(':'), Some(colon));
    }

    #[test]
    fn hostname_title_is_centred_in_the_border() {
        use ratatui::buffer::Buffer;
        use ratatui::widgets::Widget;
        let area = Rect::new(0, 0, 20, 3);
        let mut buf = Buffer::empty(area);
        Block::bordered()
            .title(Line::from(" yori ").centered())
            .render(area, &mut buf);
        let top: String = (0..20).map(|x| buf[(x, 0)].symbol().to_string()).collect();
        assert_eq!(top, "┌────── yori ──────┐");
    }

    #[test]
    fn login_messages_centre_alone_and_short_boxes_shed_lines() {
        let msgs = vec![("login failed".to_string(), Color::Red)];
        let lines = login_lines(52, 9, rows("a", ""), env("i3"), &msgs);
        let last = lines.last().unwrap();
        assert_eq!(text(last), "login failed");
        assert_eq!(last.alignment, Some(ratatui::layout::Alignment::Center));
        // 3 rows + 2 spacers + 1 message = 6 lines in 9: 1 blank above.
        assert_eq!(lines.len(), 7);
        // A 3-row box keeps the fields and the picker, no spacers or messages.
        let tight = login_lines(52, 3, rows("a", ""), env("i3"), &msgs);
        assert_eq!(tight.len(), 3);
        assert!(tight[..2].iter().all(|l| text(l).contains(':')));
        assert_eq!(text(&tight[2]), "◂ i3 ▸");
    }

    #[test]
    fn gap_is_exact_between_tiles_and_at_edges() {
        for (w, h) in [(174, 49), (174, 54), (80, 24), (241, 67)] {
            let area = Rect::new(0, 0, w, h);
            for gap in [0, 1, 3] {
                let r: Vec<Rect> = [(0, 33), (33, 34), (67, 33)]
                    .iter()
                    .map(|&(at, len)| {
                        pane_rect(&PaneConfig::new("life", at, at, len, len), area, gap)
                    })
                    .collect();
                assert_eq!((r[0].x, r[0].y), (gap, gap), "{w}x{h} gap {gap}");
                assert_eq!(r[1].x - r[0].right(), gap, "{w}x{h} gap {gap}");
                assert_eq!(r[2].x - r[1].right(), gap, "{w}x{h} gap {gap}");
                assert_eq!(r[1].y - r[0].bottom(), gap, "{w}x{h} gap {gap}");
                assert_eq!(w - r[2].right(), gap, "{w}x{h} gap {gap}");
                assert_eq!(h - r[2].bottom(), gap, "{w}x{h} gap {gap}");
            }
        }
    }

    #[test]
    fn login_lines_work_without_a_status_line() {
        let msgs = vec![("wrong password".to_string(), Color::Red)];
        let lines = login_lines(52, 9, rows("a", "••"), None, &msgs);
        // 2 rows + spacer + message = 4 lines in 9: 2 blank above.
        let got: Vec<String> = lines.iter().map(text).collect();
        assert_eq!(got.len(), 6, "{got:?}");
        assert!(got[2].contains("user:") && got[3].contains("pass:"));
        assert_eq!((got[4].as_str(), got[5].as_str()), ("", "wrong password"));
    }
}
