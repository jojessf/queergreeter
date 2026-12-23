//! Configuration: `/etc/jojessgreet/config.toml` by default. A missing file
//! means defaults; a broken one also means defaults plus a warning the UI can
//! show, because a greeter that refuses to start locks people out.

use std::path::Path;

use jgreet_scene::{PaneConfig, SceneConfig};
use serde::Deserialize;

use crate::sessions::split_exec;

pub const DEFAULT_PATH: &str = "/etc/jojessgreet/config.toml";

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(from = "Keys")]
pub struct Config {
    /// Session id (`.desktop` file stem) or name preselected for new users.
    pub default_session: String,
    /// Session ids (`.desktop` stems) never to list.
    pub hide_sessions: Vec<String>,
    /// Prefix for X sessions; must start the client by absolute path.
    pub x_wrapper: String,
    /// Prefix for Wayland sessions; empty = run their `Exec` as is.
    pub wayland_wrapper: String,
    /// The keys shared with QueerLock: `profile`, `fps`, `cache_dir`,
    /// `gap`, `background` and the `[[pane]]`s. Remembered users/sessions
    /// live in `cache_dir` too.
    pub scene: SceneConfig,
    pub display: DisplayConfig,
}

/// The config file's keys as written; unset ones take [`Config::default`]'s
/// values. Flat, so an unknown key anywhere is an error with its line number.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Keys {
    default_session: Option<String>,
    hide_sessions: Option<Vec<String>>,
    x_wrapper: Option<String>,
    wayland_wrapper: Option<String>,
    profile: Option<String>,
    fps: Option<u32>,
    cache_dir: Option<String>,
    gap: Option<u16>,
    background: Option<String>,
    display: Option<DisplayConfig>,
    #[serde(rename = "pane")]
    panes: Option<Vec<PaneConfig>>,
}

impl From<Keys> for Config {
    fn from(k: Keys) -> Self {
        let d = Config::default();
        Config {
            default_session: k.default_session.unwrap_or(d.default_session),
            hide_sessions: k.hide_sessions.unwrap_or(d.hide_sessions),
            x_wrapper: k.x_wrapper.unwrap_or(d.x_wrapper),
            wayland_wrapper: k.wayland_wrapper.unwrap_or(d.wayland_wrapper),
            scene: SceneConfig {
                profile: k.profile.unwrap_or(d.scene.profile),
                fps: k.fps.unwrap_or(d.scene.fps),
                cache_dir: k.cache_dir.unwrap_or(d.scene.cache_dir),
                gap: k.gap.unwrap_or(d.scene.gap),
                background: k.background.unwrap_or(d.scene.background),
                panes: k.panes.unwrap_or(d.scene.panes),
            },
            display: k.display.unwrap_or(d.display),
        }
    }
}

/// Monitors, for the X11 launch path. See `display.rs`.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct DisplayConfig {
    /// Main display, by xrandr name (e.g. `eDP-1`; amdgpu's `DisplayPort-2` is the kernel's `DP-3`).
    pub primary: String,
    /// Same picture on every connected display.
    pub mirror: bool,
    /// One picture stretched across all usable displays, side by side.
    /// Wins over `mirror` when both are on.
    pub span: bool,
    /// Wanted mode; displays without it are skipped if any has it, else every
    /// display uses its preferred mode.
    pub mode: String,
    /// Hide the mouse pointer (X11 path: the X server runs with -nocursor).
    pub hide_pointer: bool,
}

impl Default for DisplayConfig {
    fn default() -> Self {
        DisplayConfig {
            primary: "eDP-1".into(),
            mirror: true,
            span: false,
            mode: "1920x1080".into(),
            hide_pointer: true,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            default_session: "i3".into(),
            // LightDM's stub: `Exec=default` only means something to LightDM.
            hide_sessions: vec!["lightdm-xsession".into()],
            x_wrapper: "startx /opt/jojessgreet/bin/jojessgreet-session".into(),
            wayland_wrapper: "/opt/jojessgreet/bin/jojessgreet-session --wayland".into(),
            scene: SceneConfig::new("/var/cache/jojessgreet"),
            display: DisplayConfig::default(),
        }
    }
}

impl Config {
    /// Loads `path`. Returns the config and any warnings to show.
    pub fn load(path: &Path) -> (Config, Vec<String>) {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Config::default(), vec![]),
            Err(e) => (
                Config::default(),
                vec![format!(
                    "can't read {}: {e}; using defaults",
                    path.display()
                )],
            ),
        }
    }

    pub fn parse(text: &str) -> (Config, Vec<String>) {
        let cfg: Config = match toml::from_str(text) {
            Ok(c) => c,
            Err(e) => {
                let first = e.to_string().lines().next().unwrap_or_default().to_string();
                return (
                    Config::default(),
                    vec![format!("config error: {first}; using defaults")],
                );
            }
        };
        let mut warnings = Vec::new();
        let mut cfg = cfg;
        if cfg.x_wrapper_args().is_none_or(|a| a.is_empty()) {
            warnings.push(format!("bad x_wrapper {:?}; using default", cfg.x_wrapper));
            cfg.x_wrapper = Config::default().x_wrapper;
        }
        if split_exec(&cfg.wayland_wrapper).is_none() {
            warnings.push(format!(
                "bad wayland_wrapper {:?}; using default",
                cfg.wayland_wrapper
            ));
            cfg.wayland_wrapper = Config::default().wayland_wrapper;
        }
        let ok_mode = cfg.display.mode.split_once('x').is_some_and(|(w, h)| {
            w.parse::<u16>().is_ok_and(|w| w > 0) && h.parse::<u16>().is_ok_and(|h| h > 0)
        });
        if !ok_mode {
            warnings.push(format!(
                "bad display.mode {:?}; using 1920x1080",
                cfg.display.mode
            ));
            cfg.display.mode = DisplayConfig::default().mode;
        }
        warnings.extend(cfg.scene.check());
        (cfg, warnings)
    }

    pub fn x_wrapper_args(&self) -> Option<Vec<String>> {
        split_exec(&self.x_wrapper)
    }

    /// The command greetd should run for `s`, behind the configured wrapper.
    pub fn session_command(&self, s: &crate::sessions::Session) -> Vec<String> {
        s.command(
            &self.x_wrapper_args().unwrap_or_default(),
            &split_exec(&self.wayland_wrapper).unwrap_or_default(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jgreet_scene::parse_background;

    #[test]
    fn empty_is_default() {
        assert_eq!(Config::parse(""), (Config::default(), vec![]));
    }

    #[test]
    fn sample_config_parses_cleanly() {
        let text = include_str!("../../../sample.config.toml");
        let (cfg, warnings) = Config::parse(text);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(cfg.default_session, "i3");
        assert_eq!(cfg.scene.panes.iter().filter(|p| p.is_login()).count(), 1);
    }

    #[test]
    fn stack_config_parses_cleanly() {
        let (cfg, warnings) = Config::parse(include_str!("../../../sample.stack.toml"));
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(cfg.scene.panes[0].anim, "thunderstorm");
        assert_eq!(cfg.scene.panes.iter().filter(|p| p.is_login()).count(), 1);
    }

    #[test]
    fn showcase_config_parses_cleanly() {
        let text = include_str!("../../../sample.showcase.toml");
        let (cfg, warnings) = Config::parse(text);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(cfg.scene.panes.len(), 9);
        assert_eq!(cfg.scene.panes.iter().filter(|p| p.is_login()).count(), 1);
    }

    /// A login pane, so test configs don't warn about missing one.
    const LOGIN: &str = "[[pane]]\nanim = \"login\"\nx = 40\ny = 40\nw = 20\nh = 20\n";

    #[test]
    fn pane_border_defaults_on_and_can_be_disabled() {
        let (cfg, w) = Config::parse(&format!(
            "[[pane]]\nanim = \"life\"\nx = 0\ny = 0\nw = 10\nh = 10\n\
             [[pane]]\nanim = \"plasma\"\nx = 0\ny = 0\nw = 10\nh = 10\nborder = false\n{LOGIN}",
        ));
        assert!(w.is_empty(), "{w:?}");
        assert!(cfg.scene.panes[0].border);
        assert!(!cfg.scene.panes[1].border);
    }

    #[test]
    fn backgrounds_parse_and_bad_ones_warn() {
        use jgreet_render::Rgb;
        assert_eq!(parse_background("terminal"), Some(None));
        assert_eq!(parse_background("black"), Some(Some(Rgb::BLACK)));
        assert_eq!(
            parse_background("#18181a"),
            Some(Some(Rgb {
                r: 0x18,
                g: 0x18,
                b: 0x1a
            }))
        );
        for bad in ["", "grey", "#123", "#12345g", "181818"] {
            assert_eq!(parse_background(bad), None, "{bad:?}");
        }
        let (cfg, w) = Config::parse(
            "background = \"black\"\n[[pane]]\nanim = \"login\"\nx = 40\ny = 40\nw = 20\nh = 20\nbackground = \"#181818\"\n",
        );
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(
            cfg.scene.panes[0].background_rgb(&cfg.scene.background),
            Some(Rgb {
                r: 0x18,
                g: 0x18,
                b: 0x18
            })
        );
        let (cfg, w) = Config::parse(&format!("background = \"nope\"\n{LOGIN}"));
        assert_eq!((w.len(), cfg.scene.background.as_str()), (1, "terminal"));
        let (cfg, w) = Config::parse(
            "[[pane]]\nanim = \"login\"\nx = 40\ny = 40\nw = 20\nh = 20\nbackground = \"grey\"\n",
        );
        assert_eq!(w.len(), 1, "{w:?}");
        assert_eq!(cfg.scene.panes[0].background, None);
    }

    #[test]
    fn pane_pulse_is_an_optional_bool() {
        let pane = |extra: &str| {
            format!("{LOGIN}[[pane]]\nanim = \"life\"\nx = 0\ny = 0\nw = 10\nh = 10\n{extra}\n")
        };
        let (cfg, w) = Config::parse(&pane(""));
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(cfg.scene.panes[1].pulse, None);
        for (text, want) in [("pulse = true", true), ("pulse = false", false)] {
            let (cfg, w) = Config::parse(&pane(text));
            assert!(w.is_empty(), "{w:?}");
            assert_eq!(cfg.scene.panes[1].pulse, Some(want));
        }
        for bad in ["pulse = \"yes\"", "pulse = 1"] {
            let (cfg, w) = Config::parse(&pane(bad));
            assert_eq!(w.len(), 1, "{bad}: {w:?}");
            assert_eq!(cfg, Config::default());
        }
    }

    #[test]
    fn sample_panes_match_built_in_defaults() {
        // The built-in 3 x 3 grid is sample.ninegird.toml's layout, except
        // that its gif panes are something else in the defaults (no clip
        // names compiled in).
        let (cfg, w) = Config::parse(include_str!("../../../sample.ninegird.toml"));
        assert!(w.is_empty(), "{w:?}");
        let defaults = Config::default().scene.panes;
        assert_eq!(cfg.scene.panes.len(), defaults.len());
        for (s, d) in cfg.scene.panes.iter().zip(&defaults) {
            assert_eq!((s.x, s.y, s.w, s.h), (d.x, d.y, d.w, d.h));
            if s.anim != "gif" {
                assert_eq!(s, d);
            }
        }
        assert!(defaults.iter().all(|p| p.file.is_none()));
    }

    #[test]
    fn gif_panes_need_a_safe_file() {
        let pane = |file: &str| {
            format!("{LOGIN}[[pane]]\nanim = \"gif\"\nx = 0\ny = 0\nw = 10\nh = 10\n{file}\n")
        };
        for ok in ["file = \"cat\"", "file = \"/tmp/x.jgclip\""] {
            let (cfg, w) = Config::parse(&pane(ok));
            assert!(w.is_empty() && cfg.scene.panes.len() == 2, "{ok}: {w:?}");
        }
        for bad in [
            "",
            "file = \"../etc\"",
            "file = \"a/b\"",
            "file = \"/x/../y.jgclip\"",
            "file = \"/etc/shadow\"",
        ] {
            let (cfg, w) = Config::parse(&pane(bad));
            assert!(cfg.scene.panes.len() == 1 && w.len() == 1, "{bad}: {w:?}");
        }
        let cfg = Config::default();
        assert_eq!(
            cfg.scene.clip_path("cat"),
            std::path::Path::new("/var/cache/jojessgreet/clips/cat.jgclip")
        );
    }

    #[test]
    fn exactly_one_login_pane() {
        let pane = |a: &str| format!("[[pane]]\nanim = \"{a}\"\nx = 0\ny = 0\nw = 10\nh = 10\n");
        let (cfg, w) = Config::parse(&pane("life"));
        assert_eq!(w.len(), 1, "{w:?}");
        assert_eq!(cfg.scene.panes.iter().filter(|p| p.is_login()).count(), 1);
        let (cfg, w) = Config::parse(&(pane("login") + &pane("login") + &pane("fire")));
        assert_eq!(w.len(), 1, "{w:?}");
        assert_eq!(cfg.scene.panes.iter().filter(|p| p.is_login()).count(), 1);
        assert_eq!(cfg.scene.panes.len(), 2);
        let (_, w) = Config::parse(&(pane("login") + &pane("fire")));
        assert!(w.is_empty(), "{w:?}");
    }

    #[test]
    fn broken_config_falls_back_with_warning() {
        let (cfg, w) = Config::parse("default_session = [");
        assert_eq!(cfg, Config::default());
        assert_eq!(w.len(), 1);
        let (_, w) = Config::parse("typo_key = 1");
        assert_eq!(w.len(), 1);
    }

    #[test]
    fn bad_values_are_fixed_up() {
        let (cfg, w) = Config::parse(
            r#"
            x_wrapper = "startx \"unterminated"
            profile = "hdr"
            fps = 500
            [[pane]]
            anim = "life"
            x = 90
            y = 0
            w = 50
            h = 200
            [[pane]]
            anim = "doom"
            x = 0
            y = 0
            w = 10
            h = 10
            [[pane]]
            anim = "login"
            x = 40
            y = 40
            w = 20
            h = 20
            "#,
        );
        assert_eq!(w.len(), 3, "{w:?}");
        assert_eq!(cfg.x_wrapper, Config::default().x_wrapper);
        assert_eq!(cfg.scene.profile, "auto");
        assert_eq!(cfg.scene.fps, 60);
        assert_eq!(cfg.scene.panes.len(), 2);
        assert_eq!((cfg.scene.panes[0].w, cfg.scene.panes[0].h), (10, 100));
    }
}
