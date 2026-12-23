//! What QueerGreeter and QueerLock share: the pane settings and their checks
//! ([`SceneConfig`]), the layout, drawing the background and animated panes
//! ([`Scene`]), and the login box's text layout ([`login_lines`]).
//!
//! Nothing here knows about greetd, PAM, sessions or monitors, and nothing
//! here ever needs a password: callers pass in the text to show.
//!
//! ```no_run
//! # fn f(terminal: &mut ratatui::DefaultTerminal) -> std::io::Result<()> {
//! let mut cfg = jgreet_scene::SceneConfig::new("/home/me/.cache/queerlock");
//! let mut warnings = cfg.check();
//! let (mut scene, more) = jgreet_scene::Scene::new(cfg);
//! warnings.extend(more);
//! scene.step(1.0 / 30.0);
//! terminal.draw(|f| {
//!     let login = scene.draw(f);
//!     login.render(f, "niwaishi", vec!["hello".into()]);
//! })?;
//! # Ok(()) }
//! ```

mod config;
mod layout;
mod scene;

pub use config::{ANIMS, PaneConfig, SceneConfig, clip_ref_ok, parse_background};
pub use jgreet_anim::{Poke, Status};
pub use layout::{Row, login_lines, login_rect, pane_rect};
pub use scene::{LoginBox, Scene, bg_color};
