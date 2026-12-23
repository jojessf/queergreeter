//! The greeter: login state machine, input, and drawing.
//!
//! Threads: this (main) thread polls the keyboard and draws at the frame
//! rate; the greetd thread ([`crate::greetd`]) does all socket I/O. They talk
//! over channels only, so nothing is shared or locked.

use std::io;
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::time::Instant;

use jgreet_scene::{Poke, Scene, login_lines};
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::{DefaultTerminal, Frame};
use zeroize::Zeroizing;

use crate::config::Config;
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
    scene: Scene,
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
        let remember = Remember::new(&cfg.scene.cache_dir);
        let (scene, scene_warnings) = Scene::new(cfg.scene.clone());
        let user = remember.last_user().unwrap_or_default();
        let remembered = (!user.is_empty())
            .then(|| remember.session_for(&user))
            .flatten();
        let selected =
            crate::sessions::pick(&sessions, remembered.as_deref(), &cfg.default_session);
        let mut app = App {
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
            scene,
            to_greetd: channels.0,
            from_greetd: channels.1,
            cfg,
        };
        for w in warnings.into_iter().chain(scene_warnings) {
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
        let frame = self.cfg.scene.frame_time();
        let mut last = Instant::now();
        loop {
            let now = Instant::now();
            let dt = (now - last).as_secs_f64();
            last = now;
            self.scene.step(dt);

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
                    self.scene.poke(Poke::Key);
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
                    self.scene.poke(Poke::Key);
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
                self.scene.poke(Poke::AuthFailed);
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
                self.scene.poke(Poke::AuthOk);
                self.remember.save(&self.user, &session.id);
                let cmd = self.cfg.session_command(&session);
                let env = session.env();
                self.stage = Stage::Starting;
                self.prompt = Some((format!("starting {}…", session.name), false));
                self.send(ToGreetd::Start { cmd, env });
            }
            FromGreetd::Started => {
                let session = &self.sessions[self.selected];
                return Some(Outcome::Started(self.cfg.session_command(session)));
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
        let login = self.scene.draw(f);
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
        let (w, h) = login.inner_size();
        let lines = login_lines(
            w,
            h,
            vec![("user:".into(), user), (pass_label, pass)],
            Some(env),
            &self.messages,
        );
        login.render(f, &self.hostname, lines);
    }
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
    use jgreet_scene::{login_rect, pane_rect};
    use ratatui::layout::Rect;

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
        let bg = pane_rect(&cfg.scene.panes[0], area, 1);
        assert_eq!((bg.x, bg.y), (1, 1));
        assert_eq!(sym(bg.x, bg.y), "┌");
        // The middle pane's corners sit on top of the background's interior.
        let mid = pane_rect(&cfg.scene.panes[1], area, 1);
        assert_eq!(sym(mid.x, mid.y), "┌");
        assert_eq!(sym(mid.right() - 1, mid.y), "┐");
        // The login box covers the middle pane's bottom-right corner.
        let login = login_rect(&cfg.scene.panes[2], area, 1);
        assert!(login.contains((mid.right() - 1, mid.bottom() - 1).into()));
        assert_eq!(sym(login.x, login.y), "┌");
        assert_ne!(sym(mid.right() - 1, mid.bottom() - 1), "┘");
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
        let pane = pane_rect(&cfg.scene.panes[0], Rect::new(0, 0, 120, 40), 1);
        assert_eq!(buf[(pane.x, pane.y)].bg, Color::Rgb(0x10, 0x20, 0x30));
        // Inside the login box: its grey.
        let login = login_rect(&cfg.scene.panes[1], Rect::new(0, 0, 120, 40), 1);
        assert_eq!(
            buf[(login.x + 1, login.bottom() - 2)].bg,
            Color::Rgb(0x18, 0x18, 0x18)
        );
    }
}
