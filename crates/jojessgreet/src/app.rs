//! The greeter: login state machine, input, and drawing.
//!
//! Threads: this (main) thread polls the keyboard and draws at the frame
//! rate; the greetd thread ([`crate::greetd`]) does all socket I/O. They talk
//! over channels only, so nothing is shared or locked.

use std::io;
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use jgreet_anim::{Pane, Poke, Rng};
use jgreet_render::{GlyphSet, Renderer};
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::symbols::merge::MergeStrategy;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};
use ratatui::{DefaultTerminal, Frame};
use zeroize::Zeroizing;

use crate::config::{Config, PaneConfig, parse_background};
use crate::greetd::{FromGreetd, ToGreetd};
use crate::remember::Remember;
use crate::sessions::Session;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Typing a username.
    User,
    /// Waiting for greetd.
    Waiting,
    /// Answering a prompt (usually the password).
    Answer,
    /// Session requested; exiting.
    Starting,
}

/// How the run ended.
pub enum Outcome {
    /// greetd will start this command once we exit.
    Started(Vec<String>),
    /// Quit without logging in (mock mode only).
    Quit,
}

const MAX_INPUT: usize = 256;
const MAX_MESSAGES: usize = 3;

pub struct App {
    cfg: Config,
    mock: bool,
    hostname: String,
    sessions: Vec<Session>,
    selected: usize,
    /// The user picked a session by hand, so don't swap in a remembered one.
    session_touched: bool,
    remember: Remember,
    user: String,
    answer: Zeroizing<String>,
    prompt: Option<(String, bool)>,
    messages: Vec<(String, Color)>,
    stage: Stage,
    panes: Vec<(PaneConfig, Pane)>,
    renderer: Renderer,
    to_greetd: Sender<ToGreetd>,
    from_greetd: Receiver<FromGreetd>,
}

impl App {
    pub fn new(
        cfg: Config,
        warnings: Vec<String>,
        sessions: Vec<Session>,
        channels: (Sender<ToGreetd>, Receiver<FromGreetd>),
        mock: bool,
    ) -> Self {
        let remember = Remember::new(&cfg.cache_dir);
        let renderer = Renderer::new(cfg.profile());
        let mut rng = Rng::from_time();
        let mut warnings = warnings;
        let panes = if cfg.fps == 0 {
            vec![]
        } else {
            cfg.panes
                .iter()
                .filter(|p| !p.is_login())
                .filter_map(|p| {
                    let glyphs = p.glyphs.as_deref().and_then(GlyphSet::from_name);
                    let anim: Box<dyn jgreet_anim::Animation> = if p.anim == "gif" {
                        // The only file a pane reads; a bad clip just drops the pane.
                        let path = cfg.clip_path(p.file.as_deref()?);
                        match jgreet_anim::Clip::load(&path) {
                            Ok(clip) => Box::new(jgreet_anim::ClipPlayer::new(
                                clip,
                                glyphs.unwrap_or(GlyphSet::Blocks),
                                p.fit
                                    .as_deref()
                                    .and_then(jgreet_anim::Fit::from_name)
                                    .unwrap_or_default(),
                            )),
                            Err(e) => {
                                warnings
                                    .push(format!("clip {}: {e}; pane skipped", path.display()));
                                return None;
                            }
                        }
                    } else if p.anim == "usage" {
                        let list = p.meter.as_deref().unwrap_or("");
                        Box::new(jgreet_anim::Usage::new(
                            &jgreet_anim::Meter::parse_list(list).0,
                        ))
                    } else if p.anim == "clock" {
                        Box::new(jgreet_anim::Clock::new().with_seconds(p.seconds))
                    } else if p.anim == "flag" {
                        let design = p.flag.as_deref().and_then(jgreet_anim::Design::from_name);
                        Box::new(jgreet_anim::Flag::new(design.unwrap_or_default()))
                    } else {
                        jgreet_anim::by_name(&p.anim, &mut rng, glyphs)?
                    };
                    let pane = Pane::new(anim)
                        .with_background(bg_color(&renderer, p.background_rgb(&cfg.background)));
                    let label = p.label_color.as_deref().or(cfg.label_color.as_deref());
                    let pane = match label.and_then(|c| parse_background(c).flatten()) {
                        Some(c) => pane.with_label_color(c),
                        None => pane,
                    };
                    let pane = match p.pulse {
                        Some(on) => pane.with_pulse(on),
                        None => pane,
                    };
                    Some((p.clone(), pane))
                })
                .collect()
        };
        let user = remember.last_user().unwrap_or_default();
        let remembered = (!user.is_empty())
            .then(|| remember.session_for(&user))
            .flatten();
        let selected =
            crate::sessions::pick(&sessions, remembered.as_deref(), &cfg.default_session);
        let mut app = App {
            renderer,
            hostname: hostname(),
            mock,
            sessions,
            selected,
            session_touched: false,
            remember,
            user,
            answer: Zeroizing::new(String::new()),
            prompt: None,
            messages: Vec::new(),
            stage: Stage::User,
            panes,
            to_greetd: channels.0,
            from_greetd: channels.1,
            cfg,
        };
        for w in warnings {
            app.message(w, Color::Yellow);
        }
        if app.sessions.is_empty() {
            app.message("no sessions found".into(), Color::Red);
        }
        if mock {
            app.message("mock mode: password is 'mock'".into(), Color::Cyan);
        }
        // Remembered user: go straight to the password.
        if !app.user.is_empty() {
            app.login();
        }
        app
    }

    pub fn run(mut self, terminal: &mut DefaultTerminal) -> io::Result<Outcome> {
        let frame = Duration::from_secs_f64(1.0 / self.cfg.fps.max(10) as f64);
        let mut last = Instant::now();
        loop {
            let now = Instant::now();
            let dt = (now - last).as_secs_f64();
            last = now;
            for (_, p) in &mut self.panes {
                p.step(dt);
            }

            loop {
                match self.from_greetd.try_recv() {
                    Ok(msg) => {
                        if let Some(outcome) = self.on_greetd(msg) {
                            return Ok(outcome);
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        return Err(io::Error::other("greetd thread stopped"));
                    }
                }
            }

            terminal.draw(|f| self.draw(f))?;

            let deadline = now + frame;
            while let Some(left) = deadline.checked_duration_since(Instant::now()) {
                if !event::poll(left)? {
                    break;
                }
                if let Event::Key(k) = event::read()?
                    && k.kind != KeyEventKind::Release
                    && let Some(outcome) = self.on_key(k)
                {
                    return Ok(outcome);
                }
            }
        }
    }

    fn message(&mut self, text: String, color: Color) {
        self.messages.push((text, color));
        if self.messages.len() > MAX_MESSAGES {
            self.messages.remove(0);
        }
    }

    fn poke(&mut self, poke: Poke) {
        for (_, p) in &mut self.panes {
            p.poke(poke);
        }
    }

    fn send(&mut self, msg: ToGreetd) {
        if self.to_greetd.send(msg).is_err() {
            self.message("lost the greetd thread".into(), Color::Red);
        }
    }

    fn login(&mut self) {
        if !self.session_touched
            && let Some(id) = self.remember.session_for(&self.user)
        {
            self.selected =
                crate::sessions::pick(&self.sessions, Some(&id), &self.cfg.default_session);
        }
        self.stage = Stage::Waiting;
        let user = self.user.clone();
        self.send(ToGreetd::Login(user));
    }

    fn cancel_to_user(&mut self) {
        if matches!(self.stage, Stage::Answer | Stage::Waiting) {
            self.send(ToGreetd::Cancel);
        }
        self.answer = Zeroizing::new(String::new());
        self.prompt = None;
        self.stage = Stage::User;
    }

    fn cycle_session(&mut self, step: isize) {
        let n = self.sessions.len() as isize;
        if n > 0 {
            self.selected = (self.selected as isize + step).rem_euclid(n) as usize;
            self.session_touched = true;
        }
    }

    fn on_key(&mut self, k: KeyEvent) -> Option<Outcome> {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        if self.mock && ctrl && k.code == KeyCode::Char('c') {
            return Some(Outcome::Quit);
        }
        if self.stage == Stage::Starting {
            return None;
        }
        match k.code {
            KeyCode::Left | KeyCode::F(3) => {
                self.cycle_session(-1);
                return None;
            }
            KeyCode::Right | KeyCode::F(2) => {
                self.cycle_session(1);
                return None;
            }
            KeyCode::Esc => {
                self.cancel_to_user();
                return None;
            }
            _ => {}
        }
        match self.stage {
            Stage::User => match k.code {
                KeyCode::Enter if !self.user.trim().is_empty() => {
                    self.user = self.user.trim().to_string();
                    self.login();
                }
                KeyCode::Backspace => {
                    self.user.pop();
                }
                KeyCode::Char('u') if ctrl => self.user.clear(),
                KeyCode::Char(c) if !ctrl && self.user.len() < MAX_INPUT => {
                    self.user.push(c);
                    self.poke(Poke::Key);
                }
                _ => {}
            },
            Stage::Answer => match k.code {
                KeyCode::Enter => {
                    let answer = std::mem::replace(&mut self.answer, Zeroizing::new(String::new()));
                    self.stage = Stage::Waiting;
                    self.send(ToGreetd::Answer(answer));
                }
                KeyCode::Backspace => {
                    self.answer.pop();
                }
                KeyCode::Char('u') if ctrl => self.answer.clear(),
                KeyCode::Char(c) if !ctrl && self.answer.len() < MAX_INPUT => {
                    self.answer.push(c);
                    self.poke(Poke::Key);
                }
                _ => {}
            },
            Stage::Waiting | Stage::Starting => {}
        }
        None
    }

    fn on_greetd(&mut self, msg: FromGreetd) -> Option<Outcome> {
        match msg {
            FromGreetd::Prompt { text, secret } => {
                self.prompt = Some((text, secret));
                self.stage = Stage::Answer;
            }
            FromGreetd::Info(t) => self.message(t, Color::Cyan),
            FromGreetd::PamError(t) => self.message(t, Color::Red),
            FromGreetd::AuthFailed(t) => {
                self.message(format!("login failed: {t}"), Color::Red);
                self.poke(Poke::AuthFailed);
                self.prompt = None;
                // Ask again for the same user.
                self.login();
            }
            FromGreetd::LoggedIn => {
                let Some(session) = self.sessions.get(self.selected).cloned() else {
                    self.message("no session to start".into(), Color::Red);
                    self.cancel_to_user();
                    return None;
                };
                self.poke(Poke::AuthOk);
                self.remember.save(&self.user, &session.id);
                let wrapper = self.cfg.x_wrapper_args().unwrap_or_default();
                let cmd = session.command(&wrapper);
                let env = vec![
                    format!("XDG_SESSION_TYPE={}", session.kind.session_type()),
                    format!("XDG_SESSION_DESKTOP={}", session.id),
                ];
                self.stage = Stage::Starting;
                self.prompt = Some((format!("starting {}…", session.name), false));
                self.send(ToGreetd::Start { cmd, env });
            }
            FromGreetd::Started => {
                let session = &self.sessions[self.selected];
                let wrapper = self.cfg.x_wrapper_args().unwrap_or_default();
                return Some(Outcome::Started(session.command(&wrapper)));
            }
            FromGreetd::Failed(t) => {
                self.message(t, Color::Red);
                self.answer = Zeroizing::new(String::new());
                self.prompt = None;
                self.stage = Stage::User;
            }
        }
        None
    }

    fn draw(&mut self, f: &mut Frame) {
        let area = f.area();
        let border = Style::new().fg(Color::DarkGray);
        let gap = self.cfg.gap;
        let shared = self.cfg.shared_borders;
        let merge = if shared {
            MergeStrategy::Exact
        } else {
            MergeStrategy::Replace
        };
        let screen_bg = bg_color(
            &self.renderer,
            parse_background(&self.cfg.background).flatten(),
        );
        if screen_bg != Color::Reset {
            f.render_widget(Block::new().style(Style::new().bg(screen_bg)), area);
        }
        for (cfg, pane) in &mut self.panes {
            let mut rect = if shared {
                shared_rect(cfg, area)
            } else {
                pane_rect(cfg, area, gap)
            };
            let pane_bg = bg_color(&self.renderer, cfg.background_rgb(&self.cfg.background));
            if cfg.border && rect.width > 2 && rect.height > 2 {
                let block = Block::bordered()
                    .merge_borders(merge)
                    .border_style(
                        fg_color(&self.renderer, &cfg.border_color, &self.cfg.border_color)
                            .map_or(border, |c| Style::new().fg(c)),
                    )
                    .style(Style::new().bg(pane_bg));
                let inner = block.inner(rect);
                f.render_widget(block, rect);
                rect = inner;
            }
            pane.render(rect, f.buffer_mut(), &self.renderer);
        }

        let login = self
            .cfg
            .panes
            .iter()
            .find(|p| p.is_login())
            .cloned()
            .unwrap_or_else(PaneConfig::login_default);
        let login_bg = bg_color(&self.renderer, login.background_rgb(&self.cfg.background));
        let rect = if shared {
            grow_login(shared_rect(&login, area), area)
        } else {
            login_rect(&login, area, gap)
        };
        // Sharing borders: leave the lines already there so ours join them.
        let border_fg = fg_color(&self.renderer, &login.border_color, &self.cfg.border_color)
            .unwrap_or(Color::Reset);
        let label_fg = fg_color(&self.renderer, &login.label_color, &self.cfg.label_color);
        f.render_widget(
            Clear,
            if shared {
                Block::bordered().inner(rect)
            } else {
                rect
            },
        );
        let dim = Style::new().fg(Color::DarkGray);
        let bold = Style::new().add_modifier(Modifier::BOLD);
        let cursor = |on: bool| Span::raw(if on { "▏" } else { "" });
        let user = vec![
            Span::styled(self.user.clone(), bold),
            cursor(self.stage == Stage::User),
        ];
        let (pass_label, pass) = match &self.prompt {
            // Our label for hidden input; any other PAM prompt as PAM words it.
            Some((text, secret)) => {
                let shown = if *secret {
                    "•".repeat(self.answer.chars().count())
                } else {
                    self.answer.to_string()
                };
                let label = if *secret {
                    "pass:".into()
                } else {
                    text.trim().to_string()
                };
                (
                    label,
                    vec![Span::raw(shown), cursor(self.stage == Stage::Answer)],
                )
            }
            None if self.stage == Stage::Waiting => ("pass:".into(), vec![Span::styled("…", dim)]),
            None => ("pass:".into(), vec![]),
        };
        let session = self
            .sessions
            .get(self.selected)
            .map_or("(none)".to_string(), |s| s.label());
        let env = Line::from(vec![
            Span::raw("◂ "),
            Span::styled(session, bold),
            Span::raw(" ▸"),
        ]);
        let lines = login_lines(
            rect.width.saturating_sub(2) as usize,
            rect.height.saturating_sub(2) as usize,
            [("user:".into(), user), (pass_label, pass)],
            env,
            &self.messages,
            label_fg.unwrap_or(Color::DarkGray),
        );
        // Hostname centred in the top border, whatever the box's width.
        let title = Line::from(format!(" {} ", self.hostname))
            .style(Style::new().fg(label_fg.unwrap_or(Color::Reset)))
            .centered();
        f.render_widget(
            Paragraph::new(lines)
                .block(
                    Block::bordered()
                        .merge_borders(merge)
                        // Not the panes' grey, even on a shared line.
                        .border_style(Style::new().fg(border_fg))
                        .title(title),
                )
                .style(Style::new().bg(login_bg)),
            rect,
        );
    }
}

/// A background setting as a cell colour; `None` = the terminal's own.
fn bg_color(renderer: &Renderer, rgb: Option<jgreet_render::Rgb>) -> Color {
    rgb.map_or(Color::Reset, |c| renderer.background(c))
}

/// A border or label setting (the pane's, else the screen's) as a text
/// colour; `None` when neither is set.
fn fg_color(renderer: &Renderer, pane: &Option<String>, screen: &Option<String>) -> Option<Color> {
    let rgb = parse_background(pane.as_deref().or(screen.as_deref())?)?;
    Some(rgb.map_or(Color::Reset, |c| renderer.foreground(c)))
}

/// A pane's rectangle: its percentages of the screen less `gap` cells all
/// round, then `gap` cells off its right and bottom unless it reaches the
/// screen's edge. Panes that meet edge to edge get exactly `gap` cells
/// between them, and `gap` from the screen's edges.
fn pane_rect(p: &PaneConfig, area: Rect, gap: u16) -> Rect {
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

/// A pane's rectangle with `shared_borders`: no gaps, and a bordered pane
/// reaches one cell into its right and lower neighbours, so both draw their
/// border on the same line.
fn shared_rect(p: &PaneConfig, area: Rect) -> Rect {
    let mut r = pane_rect(p, area, 0);
    if p.border {
        if p.x + p.w < 100 && r.right() < area.right() {
            r.width += 1;
        }
        if p.y + p.h < 100 && r.bottom() < area.bottom() {
            r.height += 1;
        }
    }
    r
}

/// The login box: its pane's rectangle, grown (around its centre, inside the
/// screen) to at least MIN_LOGIN_W x MIN_LOGIN_H so it stays usable.
fn login_rect(p: &PaneConfig, area: Rect, gap: u16) -> Rect {
    grow_login(pane_rect(p, area, gap), area)
}

/// Grows `r` to the login box's minimum size.
fn grow_login(r: Rect, area: Rect) -> Rect {
    const MIN_LOGIN_W: u16 = 30;
    const MIN_LOGIN_H: u16 = 5;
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

/// The login box's text for an inner area of `w` x `h` cells: the two
/// `(label, value)` rows with their colons in one column and the values
/// left-aligned after them, the block centred across (on a field column of
/// at least FIELD_W, so typing doesn't move it); then the session picker
/// `env`, unlabelled and centred on its own, so it re-centres for each
/// session; then messages, each centred on its own; the lot centred down.
/// Short boxes drop the spacer lines first, then the oldest messages.
fn login_lines(
    w: usize,
    h: usize,
    rows: [(String, Vec<Span<'static>>); 2],
    env: Line<'static>,
    messages: &[(String, Color)],
    label_color: Color,
) -> Vec<Line<'static>> {
    let label_style = Style::new().fg(label_color);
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
    let roomy = h >= 5 + messages.len().max(1);

    let mut out = Vec::new();
    for (label, value) in rows {
        let mut spans = vec![
            Span::raw(left.clone()),
            Span::styled(format!("{label:>label_w$} "), label_style),
        ];
        spans.extend(value);
        out.push(Line::from(spans));
    }
    if roomy {
        out.push(Line::raw(""));
    }
    out.push(env.centered());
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

fn hostname() -> String {
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .and_then(|s| s.lines().next().map(|l| l.trim().to_string()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "jojessgreet".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Panes stack in config order: each is opaque (border and inside), so a
    /// later pane hides whatever earlier panes drew there, and the login box
    /// goes on top of everything.
    #[test]
    fn later_panes_stack_on_top_and_login_is_topmost() {
        let toml = "gap = 1\ncache_dir = \"/nonexistent\"\n\
            [[pane]]\nanim = \"plasma\"\nx = 0\ny = 0\nw = 100\nh = 100\n\
            [[pane]]\nanim = \"plasma\"\nx = 20\ny = 20\nw = 40\nh = 40\n\
            [[pane]]\nanim = \"login\"\nx = 50\ny = 50\nw = 10\nh = 10\n";
        let (cfg, warnings) = Config::parse(toml);
        assert!(warnings.is_empty(), "{warnings:?}");
        let (tx, _rx) = std::sync::mpsc::channel();
        let (_tx2, rx2) = std::sync::mpsc::channel();
        let mut app = App::new(cfg.clone(), vec![], vec![], (tx, rx2), true);
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 40)).unwrap();
        term.draw(|f| app.draw(f)).unwrap();
        let buf = term.backend().buffer();
        let area = Rect::new(0, 0, 120, 40);
        let sym = |x, y| buf[(x, y)].symbol().to_string();

        // The background pane's border runs round the screen, 1 cell in.
        let bg = pane_rect(&cfg.panes[0], area, 1);
        assert_eq!((bg.x, bg.y), (1, 1));
        assert_eq!(sym(bg.x, bg.y), "┌");
        // The middle pane's corners sit on top of the background's interior.
        let mid = pane_rect(&cfg.panes[1], area, 1);
        assert_eq!(sym(mid.x, mid.y), "┌");
        assert_eq!(sym(mid.right() - 1, mid.y), "┐");
        // The login box covers the middle pane's bottom-right corner.
        let login = login_rect(&cfg.panes[2], area, 1);
        assert!(login.contains((mid.right() - 1, mid.bottom() - 1).into()));
        assert_eq!(sym(login.x, login.y), "┌");
        assert_ne!(sym(mid.right() - 1, mid.bottom() - 1), "┘");
    }

    #[test]
    fn shared_borders_are_single_lines_with_junctions() {
        let toml = "shared_borders = true\ngap = 3\ncache_dir = \"/nonexistent\"\n\
            [[pane]]\nanim = \"plasma\"\nx = 0\ny = 0\nw = 50\nh = 50\n\
            [[pane]]\nanim = \"plasma\"\nx = 50\ny = 0\nw = 50\nh = 50\n\
            [[pane]]\nanim = \"plasma\"\nx = 0\ny = 50\nw = 50\nh = 50\n\
            [[pane]]\nanim = \"login\"\nx = 50\ny = 50\nw = 50\nh = 50\n";
        let (cfg, warnings) = Config::parse(toml);
        assert!(warnings.is_empty(), "{warnings:?}");
        let (tx, _rx) = std::sync::mpsc::channel();
        let (_tx2, rx2) = std::sync::mpsc::channel();
        let mut app = App::new(cfg, vec![], vec![], (tx, rx2), true);
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 40)).unwrap();
        term.draw(|f| app.draw(f)).unwrap();
        let buf = term.backend().buffer();
        let sym = |x, y| buf[(x, y)].symbol().to_string();
        // No gap, whatever `gap` says.
        assert_eq!(sym(0, 0), "┌");
        assert_eq!(sym(119, 39), "┘");
        // One line between neighbours, joined where they meet.
        assert_eq!(sym(60, 0), "┬");
        assert_eq!(sym(60, 5), "│");
        assert_ne!(sym(59, 5), "│");
        assert_ne!(sym(61, 5), "│");
        assert_eq!(sym(0, 20), "├");
        assert_eq!(sym(60, 20), "┼");
        assert_eq!(sym(119, 20), "┤");
        assert_eq!(sym(60, 39), "┴");
    }

    #[test]
    fn border_and_label_colours_apply() {
        let toml = "profile = \"truecolor\"\ncache_dir = \"/nonexistent\"\n\
            border_color = \"#ff0000\"\nlabel_color = \"#00ff00\"\n\
            [[pane]]\nanim = \"plasma\"\nx = 0\ny = 0\nw = 30\nh = 30\n\
            border_color = \"#0000ff\"\n\
            [[pane]]\nanim = \"login\"\nx = 40\ny = 40\nw = 50\nh = 50\n";
        let (cfg, warnings) = Config::parse(toml);
        assert!(warnings.is_empty(), "{warnings:?}");
        let (tx, _rx) = std::sync::mpsc::channel();
        let (_tx2, rx2) = std::sync::mpsc::channel();
        let mut app = App::new(cfg.clone(), vec![], vec![], (tx, rx2), true);
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 40)).unwrap();
        term.draw(|f| app.draw(f)).unwrap();
        let buf = term.backend().buffer();
        let area = Rect::new(0, 0, 120, 40);
        let pane = pane_rect(&cfg.panes[0], area, 1);
        assert_eq!(buf[(pane.x, pane.y)].fg, Color::Rgb(0, 0, 255));
        let login = login_rect(&cfg.panes[1], area, 1);
        assert_eq!(buf[(login.x, login.y)].fg, Color::Rgb(255, 0, 0));
        // The hostname in the top border and the field labels.
        let green = |y: u16| {
            (login.x..login.right()).any(|x| buf[(x, y)].fg == Color::Rgb(0, 255, 0))
        };
        assert!(green(login.y));
        assert!((login.y + 1..login.bottom() - 1).any(green));
        let (_, warnings) = Config::parse("border_color = \"pink\"");
        assert!(warnings.iter().any(|w| w.contains("border_color")));
    }

    #[test]
    fn screen_pane_and_login_backgrounds_are_painted() {
        let toml = "background = \"black\"\nprofile = \"truecolor\"\ncache_dir = \"/nonexistent\"\n\
            [[pane]]\nanim = \"plasma\"\nx = 0\ny = 0\nw = 30\nh = 30\nbackground = \"#102030\"\n\
            [[pane]]\nanim = \"login\"\nx = 50\ny = 50\nw = 10\nh = 10\nbackground = \"#181818\"\n";
        let (cfg, warnings) = Config::parse(toml);
        assert!(warnings.is_empty(), "{warnings:?}");
        let (tx, _rx) = std::sync::mpsc::channel();
        let (_tx2, rx2) = std::sync::mpsc::channel();
        let mut app = App::new(cfg.clone(), vec![], vec![], (tx, rx2), true);
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 40)).unwrap();
        term.draw(|f| app.draw(f)).unwrap();
        let buf = term.backend().buffer();
        // Screen edge (outside every pane): black.
        assert_eq!(buf[(0, 39)].bg, Color::Rgb(0, 0, 0));
        // The pane's border cell takes the pane's colour.
        let pane = pane_rect(&cfg.panes[0], Rect::new(0, 0, 120, 40), 1);
        assert_eq!(buf[(pane.x, pane.y)].bg, Color::Rgb(0x10, 0x20, 0x30));
        // Inside the login box: its grey.
        let login = login_rect(&cfg.panes[1], Rect::new(0, 0, 120, 40), 1);
        assert_eq!(
            buf[(login.x + 1, login.bottom() - 2)].bg,
            Color::Rgb(0x18, 0x18, 0x18)
        );
    }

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

    fn rows(user: &str, pass: &str) -> [(String, Vec<Span<'static>>); 2] {
        [
            ("user:".into(), vec![Span::raw(user.to_string())]),
            ("pass:".into(), vec![Span::raw(pass.to_string())]),
        ]
    }

    fn env(name: &str) -> Line<'static> {
        Line::raw(format!("◂ {name} ▸"))
    }

    #[test]
    fn login_text_is_centred_and_colon_aligned() {
        let lines = login_lines(52, 9, rows("jojess", ""), env("i3 · x11"), &[], Color::DarkGray);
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
            Color::DarkGray,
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
        let lines = login_lines(52, 9, rows("a", ""), env("i3"), &msgs, Color::DarkGray);
        let last = lines.last().unwrap();
        assert_eq!(text(last), "login failed");
        assert_eq!(last.alignment, Some(ratatui::layout::Alignment::Center));
        // 3 rows + 2 spacers + 1 message = 6 lines in 9: 1 blank above.
        assert_eq!(lines.len(), 7);
        // A 3-row box keeps the fields and the picker, no spacers or messages.
        let tight = login_lines(52, 3, rows("a", ""), env("i3"), &msgs, Color::DarkGray);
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
}
