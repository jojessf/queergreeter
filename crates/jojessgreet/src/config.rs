//! Configuration: `/etc/jojessgreet/config.toml` by default. A missing file
//! means defaults; a broken one also means defaults plus a warning the UI can
//! show, because a greeter that refuses to start locks people out.

use std::path::Path;

use serde::Deserialize;

use crate::sessions::split_exec;

pub const DEFAULT_PATH: &str = "/etc/jojessgreet/config.toml";

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Session id (`.desktop` file stem) or name preselected for new users.
    pub default_session: String,
    /// Session ids (`.desktop` stems) never to list.
    pub hide_sessions: Vec<String>,
    /// Prefix for X sessions; must start the client by absolute path.
    pub x_wrapper: String,
    /// List a built-in "Shell" session: the user's login shell on the console.
    pub console_shell: bool,
    /// `auto`, `truecolor`, `256` or `console`.
    pub profile: String,
    /// Animation frame rate; 0 turns animations off.
    pub fps: u32,
    /// Where remembered users/sessions live.
    pub cache_dir: String,
    /// Empty cells around the screen edge and between panes (at most 10).
    pub gap: u16,
    /// Neighbouring panes share one border line; `gap` is then ignored.
    pub shared_borders: bool,
    /// Pane outlines: `#rrggbb`, `black` or `terminal`. Unset = dark grey
    /// (the login box: the terminal's text colour).
    pub border_color: Option<String>,
    /// Text labels (hostname, `user:` / `pass:`, the usage meter's).
    pub label_color: Option<String>,
    /// Screen background behind and between panes: `terminal` (the
    /// terminal's own, e.g. alacritty's grey), `black`, or `#rrggbb`.
    pub background: String,
    pub display: DisplayConfig,
    #[serde(rename = "pane")]
    pub panes: Vec<PaneConfig>,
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

/// A pane, positioned in percent of the screen (0..=100). Panes stack in
/// config order (each is opaque, later on top); the login box is always
/// drawn last, on top of everything, with a blank background.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PaneConfig {
    pub anim: String,
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    /// `console`, `blocks`, `braille` or `all`; the animation's choice if unset.
    pub glyphs: Option<String>,
    /// Draw a thin border around the pane (default true).
    #[serde(default = "yes")]
    pub border: bool,
    /// For `anim = "gif"`: a clip name (`<cache_dir>/clips/<name>.jgclip`,
    /// made by jgreet-prerender at install) or an absolute .jgclip path.
    pub file: Option<String>,
    /// For `anim = "gif"`: `contain` (default), `cover` or `stretch`.
    pub fit: Option<String>,
    /// Keypress pulse (a ring from the centre plus a flash): `true` on,
    /// `false` off, unset = the animation's own default (plasma pulses by
    /// itself, nothing else does). Works on every pane, gif included.
    pub pulse: Option<bool>,
    /// What this pane's black pixels and blank cells show (`terminal`,
    /// `black` or `#rrggbb`); unset = the screen's `background`.
    pub background: Option<String>,
    /// `usage` only: comma separated graphs, see [`jgreet_anim::Meter`].
    pub meter: Option<String>,
    /// `flag` only: which flag, see [`jgreet_anim::Design`].
    pub flag: Option<String>,
    /// `clock` only: show seconds.
    #[serde(default)]
    pub seconds: bool,
    /// This pane's outline and labels; unset = the screen's.
    pub border_color: Option<String>,
    pub label_color: Option<String>,
}

/// A background setting: `Some(None)` = the terminal's own, `Some(Some(c))`
/// = that colour, `None` = not a valid setting.
pub fn parse_background(s: &str) -> Option<Option<jgreet_render::Rgb>> {
    let s = s.trim();
    match s {
        "terminal" => return Some(None),
        "black" => return Some(Some(jgreet_render::Rgb::BLACK)),
        _ => {}
    }
    let hex = s.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some(Some(jgreet_render::Rgb {
        r: byte(0)?,
        g: byte(2)?,
        b: byte(4)?,
    }))
}

/// Drops an unreadable colour setting, with a warning.
fn check_color(key: &str, value: &mut Option<String>, warnings: &mut Vec<String>) {
    if value
        .as_deref()
        .is_some_and(|v| parse_background(v).is_none())
    {
        warnings.push(format!(
            "bad {key} {:?} (terminal, black or #rrggbb); ignored",
            value.take().unwrap_or_default()
        ));
    }
}

fn yes() -> bool {
    true
}

impl PaneConfig {
    /// The login box when a config has none: the middle of a 3 x 3 grid.
    pub(crate) fn login_default() -> Self {
        PaneConfig::new("login", 33, 33, 34, 34)
    }

    /// The login box's place, as given by the one `anim = "login"` pane.
    pub fn is_login(&self) -> bool {
        self.anim == "login"
    }

    pub(crate) fn new(anim: &str, x: u16, y: u16, w: u16, h: u16) -> Self {
        PaneConfig {
            anim: anim.into(),
            x,
            y,
            w,
            h,
            glyphs: None,
            border: true,
            file: None,
            fit: None,
            pulse: None,
            background: None,
            meter: None,
            flag: None,
            seconds: false,
            border_color: None,
            label_color: None,
        }
    }

    /// This pane's background: its own setting, else the screen's.
    pub fn background_rgb(&self, screen: &str) -> Option<jgreet_render::Rgb> {
        parse_background(self.background.as_deref().unwrap_or(screen)).flatten()
    }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            default_session: "i3".into(),
            // LightDM's stub: `Exec=default` only means something to LightDM.
            hide_sessions: vec!["lightdm-xsession".into()],
            x_wrapper: "startx /usr/bin/env".into(),
            console_shell: true,
            profile: "auto".into(),
            fps: 30,
            cache_dir: "/var/cache/jojessgreet".into(),
            gap: 1,
            shared_borders: false,
            border_color: None,
            label_color: None,
            background: "terminal".into(),
            display: DisplayConfig::default(),
            // A 3 x 3 grid at 0/33/67% (33/34/33 wide and tall); `gap` spaces it.
            panes: vec![
                PaneConfig::new("life", 0, 0, 33, 33),
                PaneConfig::new("bonsai", 33, 0, 34, 33),
                PaneConfig::new("plasma", 67, 0, 33, 33),
                PaneConfig::new("fire", 0, 33, 33, 34),
                PaneConfig::login_default(),
                PaneConfig::new("matrix", 67, 33, 33, 34),
                PaneConfig::new("plasma", 0, 67, 33, 33),
                // No GIF here: a clip name would tie the binary to one
                // install's files. The sample puts a gif pane in this slot.
                PaneConfig::new("life", 33, 67, 34, 33),
                PaneConfig::new("life", 67, 67, 33, 33),
            ],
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
        if jgreet_render::Profile::from_name(&cfg.profile).is_none() && cfg.profile != "auto" {
            warnings.push(format!("unknown profile {:?}; using auto", cfg.profile));
            cfg.profile = "auto".into();
        }
        if parse_background(&cfg.background).is_none() {
            warnings.push(format!(
                "bad background {:?} (terminal, black or #rrggbb); using terminal",
                cfg.background
            ));
            cfg.background = "terminal".into();
        }
        for p in &mut cfg.panes {
            if p.background
                .as_deref()
                .is_some_and(|b| parse_background(b).is_none())
            {
                warnings.push(format!(
                    "bad pane background {:?} (terminal, black or #rrggbb); using the screen's",
                    p.background.take().unwrap_or_default()
                ));
            }
        }
        check_color("border_color", &mut cfg.border_color, &mut warnings);
        check_color("label_color", &mut cfg.label_color, &mut warnings);
        for p in &mut cfg.panes {
            check_color("pane border_color", &mut p.border_color, &mut warnings);
            check_color("pane label_color", &mut p.label_color, &mut warnings);
        }
        for p in &cfg.panes {
            let unknown = jgreet_anim::Meter::parse_list(p.meter.as_deref().unwrap_or("")).1;
            if !unknown.is_empty() {
                warnings.push(format!(
                    "unknown meter {:?} (cpu, gpu, mem, swap or net); ignored",
                    unknown.join(",")
                ));
            }
        }
        for p in &cfg.panes {
            if let Some(f) = &p.flag
                && jgreet_anim::Design::from_name(f).is_none()
            {
                warnings.push(format!(
                    "unknown flag {f:?} (trans, progress, pride, bi, pan, nonbinary or lesbian); using trans"
                ));
            }
        }
        cfg.fps = cfg.fps.min(60);
        cfg.gap = cfg.gap.min(10);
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
        cfg.panes.retain(|p| {
            let ok_anim = matches!(p.anim.as_str(), "life" | "plasma" | "fire" | "matrix" | "bonsai" | "bonsai-sakura" | "rainstorm" | "thunderstorm" | "fog" | "warp" | "smoke" | "usage" | "aquarium" | "clock" | "flag" | "fox" | "gif" | "login");
            let ok_file = p.anim != "gif" || p.file.as_deref().is_some_and(clip_ref_ok);
            let ok_glyphs = p
                .glyphs
                .as_deref()
                .is_none_or(|g| jgreet_render::GlyphSet::from_name(g).is_some());
            let ok_fit = p.fit.as_deref().is_none_or(|f| jgreet_anim::Fit::from_name(f).is_some());
            if !ok_anim {
                warnings.push(format!("unknown animation {:?}; pane skipped", p.anim));
            } else if !ok_glyphs {
                warnings.push(format!("unknown glyphs {:?}; pane skipped", p.glyphs));
            } else if !ok_fit {
                warnings.push(format!(
                    "unknown fit {:?} (contain, cover or stretch); pane skipped",
                    p.fit
                ));
            } else if !ok_file {
                warnings.push(format!(
                    "gif pane needs file = a clip name or an absolute .jgclip path (got {:?}); pane skipped",
                    p.file
                ));
            }
            ok_anim && ok_glyphs && ok_fit && ok_file
        });
        for p in &mut cfg.panes {
            p.x = p.x.min(100);
            p.y = p.y.min(100);
            p.w = p.w.min(100 - p.x);
            p.h = p.h.min(100 - p.y);
        }
        // Exactly one login pane: none -> the default one, extras dropped.
        let logins = cfg.panes.iter().filter(|p| p.anim == "login").count();
        if logins == 0 {
            warnings.push("no pane with anim = \"login\"; using a centred one".into());
            cfg.panes.push(PaneConfig::login_default());
        } else if logins > 1 {
            warnings.push(format!(
                "{logins} panes with anim = \"login\"; using the first"
            ));
            let mut seen = false;
            cfg.panes
                .retain(|p| p.anim != "login" || !std::mem::replace(&mut seen, true));
        }
        (cfg, warnings)
    }

    /// Where a gif pane's clip lives: absolute paths as given, names under
    /// `<cache_dir>/clips/`.
    pub fn clip_path(&self, file: &str) -> std::path::PathBuf {
        if file.starts_with('/') {
            file.into()
        } else {
            std::path::Path::new(&self.cache_dir)
                .join("clips")
                .join(format!("{file}.jgclip"))
        }
    }

    pub fn x_wrapper_args(&self) -> Option<Vec<String>> {
        split_exec(&self.x_wrapper)
    }

    pub fn profile(&self) -> jgreet_render::Profile {
        jgreet_render::Profile::from_name(&self.profile)
            .unwrap_or_else(jgreet_render::Profile::detect)
    }
}

/// A clip name (letters, digits, `-`, `_`, `.`; not starting with `.`) or an
/// absolute path ending in `.jgclip` without `..` parts.
fn clip_ref_ok(f: &str) -> bool {
    if f.starts_with('/') {
        return f.ends_with(".jgclip") && !f.split('/').any(|c| c == "..");
    }
    !f.is_empty()
        && f.len() <= 64
        && !f.starts_with('.')
        && f.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(cfg.panes.len(), 9);
    }

    #[test]
    fn stack_config_parses_cleanly() {
        let (cfg, warnings) = Config::parse(include_str!("../../../sample.stack.toml"));
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(cfg.panes[0].anim, "thunderstorm");
        assert_eq!(cfg.panes.iter().filter(|p| p.is_login()).count(), 1);
    }

    #[test]
    fn showcase_config_parses_cleanly() {
        let text = include_str!("../../../sample.showcase.toml");
        let (cfg, warnings) = Config::parse(text);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(cfg.panes.len(), 9);
        assert_eq!(cfg.panes.iter().filter(|p| p.is_login()).count(), 1);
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
        assert!(cfg.panes[0].border);
        assert!(!cfg.panes[1].border);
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
            cfg.panes[0].background_rgb(&cfg.background),
            Some(Rgb {
                r: 0x18,
                g: 0x18,
                b: 0x18
            })
        );
        let (cfg, w) = Config::parse(&format!("background = \"nope\"\n{LOGIN}"));
        assert_eq!((w.len(), cfg.background.as_str()), (1, "terminal"));
        let (cfg, w) = Config::parse(
            "[[pane]]\nanim = \"login\"\nx = 40\ny = 40\nw = 20\nh = 20\nbackground = \"grey\"\n",
        );
        assert_eq!(w.len(), 1, "{w:?}");
        assert_eq!(cfg.panes[0].background, None);
    }

    #[test]
    fn pane_pulse_is_an_optional_bool() {
        let pane = |extra: &str| {
            format!("{LOGIN}[[pane]]\nanim = \"life\"\nx = 0\ny = 0\nw = 10\nh = 10\n{extra}\n")
        };
        let (cfg, w) = Config::parse(&pane(""));
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(cfg.panes[1].pulse, None);
        for (text, want) in [("pulse = true", true), ("pulse = false", false)] {
            let (cfg, w) = Config::parse(&pane(text));
            assert!(w.is_empty(), "{w:?}");
            assert_eq!(cfg.panes[1].pulse, Some(want));
        }
        for bad in ["pulse = \"yes\"", "pulse = 1"] {
            let (cfg, w) = Config::parse(&pane(bad));
            assert_eq!(w.len(), 1, "{bad}: {w:?}");
            assert_eq!(cfg, Config::default());
        }
    }

    #[test]
    fn sample_panes_match_built_in_defaults() {
        // Same layout, except that the sample's gif panes are something else
        // in the defaults (no clip names compiled in).
        let (cfg, _) = Config::parse(include_str!("../../../sample.config.toml"));
        let defaults = Config::default().panes;
        assert_eq!(cfg.panes.len(), defaults.len());
        for (s, d) in cfg.panes.iter().zip(&defaults) {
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
            assert!(w.is_empty() && cfg.panes.len() == 2, "{ok}: {w:?}");
        }
        for bad in [
            "",
            "file = \"../etc\"",
            "file = \"a/b\"",
            "file = \"/x/../y.jgclip\"",
            "file = \"/etc/shadow\"",
        ] {
            let (cfg, w) = Config::parse(&pane(bad));
            assert!(cfg.panes.len() == 1 && w.len() == 1, "{bad}: {w:?}");
        }
        let cfg = Config::default();
        assert_eq!(
            cfg.clip_path("cat"),
            std::path::Path::new("/var/cache/jojessgreet/clips/cat.jgclip")
        );
    }

    #[test]
    fn exactly_one_login_pane() {
        let pane = |a: &str| format!("[[pane]]\nanim = \"{a}\"\nx = 0\ny = 0\nw = 10\nh = 10\n");
        let (cfg, w) = Config::parse(&pane("life"));
        assert_eq!(w.len(), 1, "{w:?}");
        assert_eq!(cfg.panes.iter().filter(|p| p.is_login()).count(), 1);
        let (cfg, w) = Config::parse(&(pane("login") + &pane("login") + &pane("fire")));
        assert_eq!(w.len(), 1, "{w:?}");
        assert_eq!(cfg.panes.iter().filter(|p| p.is_login()).count(), 1);
        assert_eq!(cfg.panes.len(), 2);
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
        assert_eq!(cfg.x_wrapper, "startx /usr/bin/env");
        assert_eq!(cfg.profile, "auto");
        assert_eq!(cfg.fps, 60);
        assert_eq!(cfg.panes.len(), 2);
        assert_eq!((cfg.panes[0].w, cfg.panes[0].h), (10, 100));
    }
}
