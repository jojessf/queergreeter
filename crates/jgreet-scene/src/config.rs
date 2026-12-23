//! The settings every program with panes has in common, and their checks.
//! Bad values are replaced and reported, never fatal.

use std::path::{Path, PathBuf};
use std::time::Duration;

use jgreet_anim::RingStyle;
use serde::Deserialize;

/// Every `anim` a pane may have.
pub const ANIMS: &[&str] = &[
    "life",
    "plasma",
    "fire",
    "matrix",
    "bonsai",
    "bonsai-sakura",
    "rainstorm",
    "thunderstorm",
    "fog",
    "warp",
    "ring",
    "gif",
    "login",
];

/// The shared top-level settings. Not `Deserialize` itself: serde can't
/// combine `flatten` with `deny_unknown_fields`, and rejecting typos matters
/// more. Each program lists these keys (`profile`, `fps`, `cache_dir`, `gap`,
/// `background`, `pane`) next to its own, as optional fields, and fills one
/// of these in; see `Keys` in jojessgreet's config.rs.
///
/// Call [`SceneConfig::check`] on anything that came from a file.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneConfig {
    /// `auto`, `truecolor`, `256` or `console`.
    pub profile: String,
    /// Animation frame rate; 0 turns animations off.
    pub fps: u32,
    /// Clips live in `<cache_dir>/clips/`.
    pub cache_dir: String,
    /// Empty cells around the screen edge and between panes (at most 10).
    pub gap: u16,
    /// Screen background behind and between panes: `terminal` (the
    /// terminal's own, e.g. alacritty's grey), `black`, or `#rrggbb`.
    pub background: String,
    pub panes: Vec<PaneConfig>,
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
    /// `transparent` blends the pane over whatever is below it.
    pub background: Option<String>,
    /// For `anim = "ring"`: the two colours the ring drifts between.
    pub ring_colors: Option<[String; 2]>,
    /// For `anim = "ring"`: colour ranges, from the ring to a wave's crest;
    /// every wave takes one at random.
    pub wave_colors: Option<Vec<[String; 2]>>,
    /// For `anim = "ring"`: the waves of a keypress, each as its rough peak
    /// height in parts of the ring's radius (0.1 = 10%).
    pub waves: Option<Vec<f64>>,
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

fn colour_range(range: &[String; 2]) -> Option<(jgreet_render::Rgb, jgreet_render::Rgb)> {
    let colour = |s: &String| parse_background(s).flatten();
    Some((colour(&range[0])?, colour(&range[1])?))
}

fn yes() -> bool {
    true
}

impl PaneConfig {
    /// The login box when a config has none: the middle of a 3 x 3 grid.
    pub fn login_default() -> Self {
        PaneConfig::new("login", 33, 33, 34, 34)
    }

    /// The login box's place, as given by the one `anim = "login"` pane.
    pub fn is_login(&self) -> bool {
        self.anim == "login"
    }

    pub fn new(anim: &str, x: u16, y: u16, w: u16, h: u16) -> Self {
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
            ring_colors: None,
            wave_colors: None,
            waves: None,
        }
    }

    /// Whether what is below this pane shows through it.
    pub fn is_transparent(&self) -> bool {
        self.background.as_deref().map(str::trim) == Some("transparent")
    }

    /// The `ring_colors`, `wave_colors` and `waves` settings; `None` if one
    /// of them is no good.
    pub fn ring_style(&self) -> Option<RingStyle> {
        let mut style = RingStyle::default();
        if let Some(r) = &self.ring_colors {
            style.ring = colour_range(r)?;
        }
        if let Some(w) = &self.wave_colors {
            style.waves = w.iter().map(colour_range).collect::<Option<_>>()?;
        }
        if let Some(p) = &self.waves {
            let ok = p.len() <= 8 && p.iter().all(|p| (0.0..=1.0).contains(p));
            style.peaks = ok.then(|| p.clone())?;
        }
        Some(style)
    }

    /// This pane's background: its own setting, else the screen's.
    pub fn background_rgb(&self, screen: &str) -> Option<jgreet_render::Rgb> {
        parse_background(self.background.as_deref().unwrap_or(screen)).flatten()
    }
}

impl SceneConfig {
    /// The defaults, with the program's own cache directory.
    pub fn new(cache_dir: impl Into<String>) -> Self {
        SceneConfig {
            profile: "auto".into(),
            fps: 30,
            cache_dir: cache_dir.into(),
            gap: 1,
            background: "terminal".into(),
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

    /// Replaces bad values and returns a warning for each. Afterwards panes
    /// lie within the screen and exactly one is the login box.
    pub fn check(&mut self) -> Vec<String> {
        let cfg = self;
        let mut warnings = Vec::new();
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
                && (p.is_login() || !p.is_transparent())
            {
                warnings.push(format!(
                    "bad pane background {:?} (terminal, black, #rrggbb or, except for login, transparent); using the screen's",
                    p.background.take().unwrap_or_default()
                ));
            }
            if p.ring_style().is_none() {
                warnings.push(
                    "bad ring settings (ring_colors = [\"#rrggbb\", \"#rrggbb\"], wave_colors = a list \
                     of those, waves = up to 8 numbers from 0 to 1); using the built-in ones"
                        .into(),
                );
                (p.ring_colors, p.wave_colors, p.waves) = (None, None, None);
            }
        }
        cfg.fps = cfg.fps.min(60);
        cfg.gap = cfg.gap.min(10);
        cfg.panes.retain(|p| {
            let ok_anim = ANIMS.contains(&p.anim.as_str());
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
        warnings
    }

    /// Where a gif pane's clip lives: absolute paths as given, names under
    /// `<cache_dir>/clips/`.
    pub fn clip_path(&self, file: &str) -> PathBuf {
        if file.starts_with('/') {
            file.into()
        } else {
            Path::new(&self.cache_dir)
                .join("clips")
                .join(format!("{file}.jgclip"))
        }
    }

    pub fn profile(&self) -> jgreet_render::Profile {
        jgreet_render::Profile::from_name(&self.profile)
            .unwrap_or_else(jgreet_render::Profile::detect)
    }

    /// The login box's pane (the default place if there is none).
    pub fn login_pane(&self) -> PaneConfig {
        self.panes
            .iter()
            .find(|p| p.is_login())
            .cloned()
            .unwrap_or_else(PaneConfig::login_default)
    }

    /// Time per frame. At least 10 a second even with animations off, so
    /// typing still shows up promptly.
    pub fn frame_time(&self) -> Duration {
        Duration::from_secs_f64(1.0 / self.fps.max(10) as f64)
    }
}

/// A clip name (letters, digits, `-`, `_`, `.`; not starting with `.`) or an
/// absolute path ending in `.jgclip` without `..` parts.
pub fn clip_ref_ok(f: &str) -> bool {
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

    /// Another program's config: the shared keys next to its own, typos
    /// rejected, its own cache directory.
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Keys {
        #[allow(dead_code)]
        ignore_empty: Option<bool>,
        gap: Option<u16>,
        #[serde(rename = "pane")]
        panes: Option<Vec<PaneConfig>>,
    }

    #[test]
    fn works_inside_another_programs_config() {
        let text = "ignore_empty = true\ngap = 99\n\
            [[pane]]\nanim = \"fire\"\nx = 90\ny = 0\nw = 50\nh = 100\n\
            [[pane]]\nanim = \"doom\"\nx = 0\ny = 0\nw = 9\nh = 9\n";
        let keys: Keys = toml::from_str(text).unwrap();
        let mut cfg = SceneConfig::new("/home/x/.cache/queerlock");
        cfg.gap = keys.gap.unwrap_or(cfg.gap);
        cfg.panes = keys.panes.unwrap_or(cfg.panes);
        let w = cfg.check();
        // The unknown animation, and the missing login pane.
        assert_eq!(w.len(), 2, "{w:?}");
        assert_eq!((cfg.gap, cfg.panes.len(), cfg.panes[0].w), (10, 2, 10));
        assert_eq!(cfg.login_pane(), PaneConfig::login_default());
        assert_eq!(
            cfg.clip_path("cat"),
            Path::new("/home/x/.cache/queerlock/clips/cat.jgclip")
        );
        assert!(toml::from_str::<Keys>("gapp = 1").is_err());
    }

    #[test]
    fn defaults_need_no_fixing() {
        let mut cfg = SceneConfig::new("/c");
        assert_eq!(cfg.check(), Vec::<String>::new());
        assert_eq!(cfg, SceneConfig::new("/c"));
    }

    /// The list of names and the animations that exist can't drift apart.
    #[test]
    fn every_listed_animation_exists() {
        let mut rng = jgreet_anim::Rng::from_time();
        for a in ANIMS.iter().filter(|a| !matches!(**a, "gif" | "login")) {
            assert!(jgreet_anim::by_name(a, &mut rng, None).is_some(), "{a}");
        }
    }

    #[test]
    fn ring_settings_and_transparency() {
        let mut cfg = SceneConfig::new("/x");
        let mut ring = PaneConfig::new("ring", 40, 40, 20, 20);
        ring.background = Some("transparent".into());
        ring.wave_colors = Some(vec![["#102030".into(), "#405060".into()]]);
        ring.waves = Some(vec![0.1]);
        cfg.panes.push(ring.clone());
        assert!(cfg.check().is_empty());
        assert_eq!(cfg.panes.last(), Some(&ring));
        let style = ring.ring_style().unwrap();
        assert_eq!((style.waves.len(), style.peaks.len()), (1, 1));
        // Bad ring settings fall back; the login box can't be transparent.
        ring.ring_colors = Some(["cyan".into(), "#00ffff".into()]);
        let mut login = PaneConfig::login_default();
        login.background = Some("transparent".into());
        cfg.panes = vec![ring, login];
        assert_eq!(cfg.check().len(), 2);
        assert_eq!(cfg.panes[0].ring_colors, None);
        assert_eq!(cfg.panes[1].background, None);
    }
}
