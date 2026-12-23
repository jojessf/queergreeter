//! The background and animated panes, drawn behind a login box.

use jgreet_anim::{Animation, Clip, ClipPlayer, Fit, Pane, Poke, Ring, Rng, Status};
use jgreet_render::{GlyphSet, Renderer};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::{PaneConfig, SceneConfig, login_rect, pane_rect, parse_background};

/// Everything on screen except the login box's contents.
pub struct Scene {
    cfg: SceneConfig,
    panes: Vec<(PaneConfig, Pane)>,
    renderer: Renderer,
}

/// Where the login box goes; [`Scene::draw`] has already blanked it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoginBox {
    pub rect: Rect,
    pub background: Color,
}

impl Scene {
    /// Builds the panes of a checked config ([`SceneConfig::check`]). A clip
    /// that won't load drops its pane; returns a warning for each.
    pub fn new(cfg: SceneConfig) -> (Self, Vec<String>) {
        let renderer = Renderer::new(cfg.profile());
        let mut rng = Rng::from_time();
        let mut warnings = Vec::new();
        let mut panes = Vec::new();
        if cfg.fps > 0 {
            for p in cfg.panes.iter().filter(|p| !p.is_login()) {
                match animation(&cfg, p, &mut rng) {
                    Ok(Some(anim)) => {
                        let mut pane = Pane::new(anim).with_background(bg_color(
                            &renderer,
                            p.background_rgb(&cfg.background),
                        ));
                        pane = pane.with_transparency(p.is_transparent());
                        if let Some(on) = p.pulse {
                            pane = pane.with_pulse(on);
                        }
                        panes.push((p.clone(), pane));
                    }
                    Ok(None) => {}
                    Err(w) => warnings.push(w),
                }
            }
        }
        (
            Scene {
                cfg,
                panes,
                renderer,
            },
            warnings,
        )
    }

    /// Advances every animation by `dt` seconds.
    pub fn step(&mut self, dt: f64) {
        for (_, p) in &mut self.panes {
            p.step(dt);
        }
    }

    /// Tells every pane about a keypress or a login result.
    pub fn poke(&mut self, poke: Poke) {
        for (_, p) in &mut self.panes {
            p.poke(poke);
        }
    }

    /// Tells every pane what the login is doing; call it when that changes.
    pub fn set_status(&mut self, status: Status) {
        for (_, p) in &mut self.panes {
            p.set_status(status);
        }
    }

    /// Draws the background and the panes over the whole frame, and nothing
    /// else: no login box, no blank space for one (QueerLock's `-u`).
    pub fn draw_panes(&mut self, f: &mut Frame) {
        let area = f.area();
        let border = Style::new().fg(Color::DarkGray);
        let gap = self.cfg.gap;
        let screen_bg = bg_color(
            &self.renderer,
            parse_background(&self.cfg.background).flatten(),
        );
        if screen_bg != Color::Reset {
            f.render_widget(Block::new().style(Style::new().bg(screen_bg)), area);
        }
        for (cfg, pane) in &mut self.panes {
            let mut rect = pane_rect(cfg, area, gap);
            let pane_bg = bg_color(&self.renderer, cfg.background_rgb(&self.cfg.background));
            if cfg.border && rect.width > 2 && rect.height > 2 {
                let mut block = Block::bordered().border_style(border);
                if !cfg.is_transparent() {
                    block = block.style(Style::new().bg(pane_bg));
                }
                let inner = block.inner(rect);
                f.render_widget(block, rect);
                rect = inner;
            }
            pane.render(rect, f.buffer_mut(), &self.renderer);
        }
    }

    /// Draws the background and the panes over the whole frame, blanks the
    /// login box's place on top of them and returns it. The caller draws the
    /// box, e.g. with [`LoginBox::render`].
    pub fn draw(&mut self, f: &mut Frame) -> LoginBox {
        self.draw_panes(f);
        let login = self.cfg.login_pane();
        let rect = login_rect(&login, f.area(), self.cfg.gap);
        f.render_widget(Clear, rect);
        LoginBox {
            rect,
            background: bg_color(&self.renderer, login.background_rgb(&self.cfg.background)),
        }
    }
}

impl LoginBox {
    /// Width and height inside the border, for [`crate::login_lines`].
    pub fn inner_size(&self) -> (usize, usize) {
        (
            self.rect.width.saturating_sub(2) as usize,
            self.rect.height.saturating_sub(2) as usize,
        )
    }

    /// Draws the box: a border with `title` centred in its top edge,
    /// whatever its width, around `lines`.
    pub fn render(&self, f: &mut Frame, title: &str, lines: Vec<Line<'static>>) {
        let title = Line::from(format!(" {title} ")).centered();
        f.render_widget(
            Paragraph::new(lines)
                .block(Block::bordered().title(title))
                .style(Style::new().bg(self.background)),
            self.rect,
        );
    }
}

/// `Ok(None)`: no such animation, which `check` has already reported.
fn animation(
    cfg: &SceneConfig,
    p: &PaneConfig,
    rng: &mut Rng,
) -> Result<Option<Box<dyn Animation>>, String> {
    let glyphs = p.glyphs.as_deref().and_then(GlyphSet::from_name);
    if p.anim == "ring" {
        return Ok(Some(Box::new(Ring::new(
            rng.fork(),
            glyphs.unwrap_or(GlyphSet::Blocks),
            p.ring_style().unwrap_or_default(),
        ))));
    }
    if p.anim != "gif" {
        return Ok(jgreet_anim::by_name(&p.anim, rng, glyphs));
    }
    let Some(file) = p.file.as_deref() else {
        return Ok(None);
    };
    // The only file a pane reads; a bad clip just drops the pane.
    let path = cfg.clip_path(file);
    let clip =
        Clip::load(&path).map_err(|e| format!("clip {}: {e}; pane skipped", path.display()))?;
    let fit = p
        .fit
        .as_deref()
        .and_then(Fit::from_name)
        .unwrap_or_default();
    let glyphs = glyphs.unwrap_or(GlyphSet::Blocks);
    Ok(Some(Box::new(ClipPlayer::new(clip, glyphs, fit))))
}

/// A background setting as a cell colour; `None` = the terminal's own.
pub fn bg_color(renderer: &Renderer, rgb: Option<jgreet_render::Rgb>) -> Color {
    rgb.map_or(Color::Reset, |c| renderer.background(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_clip_drops_its_pane_with_a_warning() {
        let mut cfg = SceneConfig::new("/nonexistent");
        let mut gif = PaneConfig::new("gif", 0, 0, 50, 50);
        gif.file = Some("cat".into());
        cfg.panes = vec![
            gif,
            PaneConfig::new("fire", 50, 0, 50, 50),
            PaneConfig::login_default(),
        ];
        assert!(cfg.check().is_empty());
        let (scene, w) = Scene::new(cfg);
        assert_eq!((scene.panes.len(), w.len()), (1, 1), "{w:?}");
        assert!(w[0].contains("/nonexistent/clips/cat.jgclip"), "{w:?}");
    }

    #[test]
    fn draws_panes_and_hands_back_a_blank_login_box() {
        let mut cfg = SceneConfig::new("/nonexistent");
        cfg.panes = vec![
            PaneConfig::new("plasma", 0, 0, 100, 100),
            PaneConfig::login_default(),
        ];
        let (mut scene, w) = Scene::new(cfg.clone());
        assert!(w.is_empty(), "{w:?}");
        scene.step(0.1);
        scene.poke(Poke::Key);
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 40)).unwrap();
        let mut login = None;
        term.draw(|f| login = Some(scene.draw(f))).unwrap();
        let login = login.unwrap();
        let area = Rect::new(0, 0, 120, 40);
        assert_eq!(login.rect, login_rect(&cfg.panes[1], area, cfg.gap));
        let buf = term.backend().buffer();
        assert_eq!(buf[(1, 1)].symbol(), "┌");
        for pos in login.rect.positions() {
            assert_eq!(buf[pos].symbol(), " ", "{pos:?}");
        }
        term.draw(|f| scene.draw(f).render(f, "yori", vec!["hi".into()]))
            .unwrap();
        let buf = term.backend().buffer();
        assert_eq!(buf[(login.rect.x, login.rect.y)].symbol(), "┌");
        assert_eq!(buf[(login.rect.x + 1, login.rect.y + 1)].symbol(), "h");
    }

    #[test]
    fn draw_panes_leaves_no_hole_for_the_login_box() {
        let mut cfg = SceneConfig::new("/nonexistent");
        // The second pane's top-left corner lies inside the login box.
        cfg.panes = vec![
            PaneConfig::new("plasma", 0, 0, 100, 100),
            PaneConfig::new("plasma", 40, 40, 20, 20),
            PaneConfig::login_default(),
        ];
        let area = Rect::new(0, 0, 120, 40);
        let corner = pane_rect(&cfg.panes[1], area, cfg.gap);
        assert!(login_rect(&cfg.panes[2], area, cfg.gap).contains(corner.as_position()));
        let (mut scene, _) = Scene::new(cfg);
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 40)).unwrap();
        term.draw(|f| scene.draw_panes(f)).unwrap();
        assert_eq!(term.backend().buffer()[corner.as_position()].symbol(), "┌");
        term.draw(|f| _ = scene.draw(f)).unwrap();
        assert_eq!(term.backend().buffer()[corner.as_position()].symbol(), " ");
    }

    #[test]
    fn zero_fps_means_no_panes() {
        let mut cfg = SceneConfig::new("/c");
        cfg.fps = 0;
        assert!(Scene::new(cfg).0.panes.is_empty());
    }
}
