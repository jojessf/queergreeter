//! Session discovery: `.desktop` files from `wayland-sessions/` and
//! `xsessions/` under every XDG data dir, turned into greetd commands.
//!
//! X sessions are wrapped (default `startx /opt/jojessgreet/bin/jojessgreet-session`):
//! greetd doesn't start an X server itself, and `startx` only treats its
//! argument as the client when it is an absolute path. The wrapper imports
//! the X environment into systemd/D-Bus, then runs the session's `Exec`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    X11,
    Wayland,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::X11 => "x11",
            Kind::Wayland => "wayland",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    /// File stem, e.g. `i3` for `i3.desktop`: what config and memory store.
    pub id: String,
    pub name: String,
    /// `Exec` with field codes stripped, split into arguments.
    pub exec: Vec<String>,
    pub kind: Kind,
    pub path: PathBuf,
    /// `DesktopNames` as `XDG_CURRENT_DESKTOP` wants it (`a:b`), if given.
    pub desktop: Option<String>,
}

impl Session {
    /// The command greetd should run: the session's `Exec` behind the
    /// wrapper for its kind (an empty wrapper runs `Exec` as is).
    pub fn command(&self, x_wrapper: &[String], wayland_wrapper: &[String]) -> Vec<String> {
        let wrapper = match self.kind {
            Kind::Wayland => wayland_wrapper,
            Kind::X11 => x_wrapper,
        };
        wrapper.iter().chain(&self.exec).cloned().collect()
    }

    /// Environment for greetd's StartSession.
    pub fn env(&self) -> Vec<String> {
        let mut env = vec![
            format!("XDG_SESSION_TYPE={}", self.kind.label()),
            format!("XDG_SESSION_DESKTOP={}", self.id),
        ];
        if let Some(d) = &self.desktop {
            env.push(format!("XDG_CURRENT_DESKTOP={d}"));
        }
        env
    }

    /// Menu label, e.g. `i3 · x11`.
    pub fn label(&self) -> String {
        format!("{} · {}", self.name, self.kind.label())
    }
}

/// `$XDG_DATA_DIRS`, or the spec's default.
pub fn data_dirs() -> Vec<PathBuf> {
    let raw = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    raw.split(':')
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect()
}

/// Finds sessions; earlier data dirs win for the same id and kind (XDG
/// precedence). Sorted by name, then kind. Unreadable files are skipped.
pub fn discover(dirs: &[PathBuf]) -> Vec<Session> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for base in dirs {
        for (sub, kind) in [
            ("wayland-sessions", Kind::Wayland),
            ("xsessions", Kind::X11),
        ] {
            let Ok(entries) = std::fs::read_dir(base.join(sub)) else {
                continue;
            };
            let mut paths: Vec<PathBuf> = entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x == "desktop"))
                .collect();
            paths.sort();
            for path in paths {
                let Some(id) = path.file_stem().and_then(|s| s.to_str()).map(String::from) else {
                    continue;
                };
                if seen.contains(&(id.clone(), kind)) {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(&path) else {
                    continue;
                };
                // Mark even skipped (Hidden) entries seen: a Hidden file in an
                // earlier dir is how users mask a system session.
                seen.insert((id.clone(), kind));
                if let Some(s) = parse(&text, id, kind, &path) {
                    out.push(s);
                }
            }
        }
    }
    out.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then((a.kind == Kind::Wayland).cmp(&(b.kind == Kind::Wayland)))
    });
    out
}

/// Parses the `[Desktop Entry]` group. `None` for hidden or broken entries.
fn parse(text: &str, id: String, kind: Kind, path: &Path) -> Option<Session> {
    let mut in_entry = false;
    let (mut name, mut exec, mut try_exec) = (None, None, None);
    let mut desktop = None;
    let mut hidden = false;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim().to_string();
        match key.trim() {
            "Name" => name = Some(value),
            "Exec" => exec = Some(value),
            "TryExec" => try_exec = Some(value),
            "DesktopNames" => desktop = desktop_names(&value),
            "Hidden" | "NoDisplay" => hidden |= value == "true",
            _ => {}
        }
    }
    if hidden || try_exec.is_some_and(|t| !on_path(&t)) {
        return None;
    }
    let exec = split_exec(&strip_field_codes(&exec?))?;
    if exec.is_empty() {
        return None;
    }
    Some(Session {
        name: name.unwrap_or_else(|| id.clone()),
        id,
        exec,
        kind,
        path: path.to_path_buf(),
        desktop,
    })
}

/// `DesktopNames=a;b;` -> `a:b`. Names are letters, digits, `-`, `_`, `.`;
/// anything else drops the whole value (it ends up in an environment).
fn desktop_names(value: &str) -> Option<String> {
    let names: Vec<&str> = value
        .split(';')
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .collect();
    let ok = |n: &&str| {
        n.len() <= 64
            && n.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    (!names.is_empty() && names.iter().all(ok)).then(|| names.join(":"))
}

fn on_path(prog: &str) -> bool {
    if prog.contains('/') {
        return Path::new(prog).is_file();
    }
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(prog).is_file()))
}

/// Removes `%f %F %u %U %i %c %k` etc.; `%%` becomes `%`.
pub fn strip_field_codes(exec: &str) -> String {
    let mut out = String::with_capacity(exec.len());
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        if c == '%' {
            if let Some('%') = chars.next() {
                out.push('%');
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Splits an `Exec` value into arguments: whitespace separates, double quotes
/// group, and inside quotes a backslash escapes `" ` $ \`. `None` on an
/// unterminated quote.
pub fn split_exec(s: &str) -> Option<Vec<String>> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_arg = false;
    let mut quoted = false;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                in_arg = true;
            }
            '\\' if quoted => cur.push(chars.next()?),
            c if c.is_whitespace() && !quoted => {
                if in_arg {
                    args.push(std::mem::take(&mut cur));
                    in_arg = false;
                }
            }
            c => {
                cur.push(c);
                in_arg = true;
            }
        }
    }
    if quoted {
        return None;
    }
    if in_arg {
        args.push(cur);
    }
    Some(args)
}

/// Index of the session to preselect: the remembered one if it still exists,
/// else the configured default (by id, then by name), else the first.
pub fn pick(sessions: &[Session], remembered: Option<&str>, default: &str) -> usize {
    let by_id = |id: &str| sessions.iter().position(|s| s.id == id);
    remembered
        .and_then(by_id)
        .or_else(|| by_id(default))
        .or_else(|| {
            sessions
                .iter()
                .position(|s| s.name.eq_ignore_ascii_case(default))
        })
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, sub: &str, file: &str, body: &str) {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
        std::fs::write(dir.join(sub).join(file), body).unwrap();
    }

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("jgreet-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn field_codes_and_splitting() {
        assert_eq!(strip_field_codes("foo %U --x=100%% %f"), "foo  --x=100% ");
        assert_eq!(
            split_exec(r#"sh -c "echo \"hi there\"" end"#).unwrap(),
            ["sh", "-c", r#"echo "hi there""#, "end"]
        );
        assert_eq!(split_exec("  a   b ").unwrap(), ["a", "b"]);
        assert_eq!(split_exec(r#"a """#).unwrap(), ["a", ""]);
        assert!(split_exec(r#"a "b"#).is_none());
    }

    #[test]
    fn desktop_names_become_xdg_current_desktop() {
        assert_eq!(desktop_names("i3"), Some("i3".into()));
        assert_eq!(desktop_names("GNOME;Unity; "), Some("GNOME:Unity".into()));
        assert_eq!(desktop_names(";;"), None);
        assert_eq!(desktop_names("ok;bad name"), None);
        assert_eq!(desktop_names("x$(boom)"), None);
        let p = Path::new("/x/i3.desktop");
        let s = parse(
            "[Desktop Entry]\nName=i3\nExec=i3\nDesktopNames=i3\n",
            "i3".into(),
            Kind::X11,
            p,
        )
        .unwrap();
        assert_eq!(
            s.env(),
            [
                "XDG_SESSION_TYPE=x11",
                "XDG_SESSION_DESKTOP=i3",
                "XDG_CURRENT_DESKTOP=i3"
            ]
        );
        let s = parse(
            "[Desktop Entry]\nName=Foo\nExec=foo\n",
            "foo".into(),
            Kind::Wayland,
            p,
        )
        .unwrap();
        assert_eq!(
            s.env(),
            ["XDG_SESSION_TYPE=wayland", "XDG_SESSION_DESKTOP=foo"]
        );
    }

    #[test]
    fn discovers_sorts_wraps_and_picks() {
        let d = tmpdir("discover");
        write(
            &d,
            "xsessions",
            "i3.desktop",
            "[Desktop Entry]\nName=i3\nExec=i3\nType=Application\n",
        );
        write(
            &d,
            "xsessions",
            "xfce.desktop",
            "[Desktop Entry]\nName=Xfce Session\nExec=startxfce4\n",
        );
        write(
            &d,
            "xsessions",
            "gone.desktop",
            "[Desktop Entry]\nName=Gone\nExec=x\nHidden=true\n",
        );
        write(
            &d,
            "xsessions",
            "notry.desktop",
            "[Desktop Entry]\nName=NoTry\nExec=x\nTryExec=/nonexistent/bin\n",
        );
        write(
            &d,
            "wayland-sessions",
            "i3-startx.desktop",
            "[Desktop Entry]\nName=i3 (X11)\nExec=startx /usr/bin/i3\n",
        );
        write(
            &d,
            "wayland-sessions",
            "sway.desktop",
            "# c\n[Other]\nName=Bad\n[Desktop Entry]\nName=Sway\nExec=sway %F\n",
        );
        write(&d, "wayland-sessions", "readme.txt", "not a session");

        let s = discover(&[d.clone(), d.join("missing")]);
        let names: Vec<_> = s.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["i3", "i3 (X11)", "Sway", "Xfce Session"]);

        let wrapper: Vec<String> = vec!["startx".into(), "/usr/bin/env".into()];
        assert_eq!(
            s[0].command(&wrapper, &[]),
            ["startx", "/usr/bin/env", "i3"]
        );
        assert_eq!(s[2].command(&wrapper, &[]), ["sway"]);
        let wl: Vec<String> = vec!["/w".into(), "--wayland".into()];
        assert_eq!(s[2].command(&wrapper, &wl), ["/w", "--wayland", "sway"]);
        assert_eq!(s[0].label(), "i3 · x11");

        assert_eq!(pick(&s, None, "i3"), 0);
        assert_eq!(pick(&s, Some("sway"), "i3"), 2);
        assert_eq!(pick(&s, Some("deleted"), "Xfce Session"), 3);
        assert_eq!(pick(&s, None, "nothing"), 0);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn earlier_dirs_win_and_can_mask() {
        let (a, b) = (tmpdir("a"), tmpdir("b"));
        write(
            &a,
            "xsessions",
            "i3.desktop",
            "[Desktop Entry]\nName=My i3\nExec=i3 -V\n",
        );
        write(
            &b,
            "xsessions",
            "i3.desktop",
            "[Desktop Entry]\nName=i3\nExec=i3\n",
        );
        write(
            &a,
            "xsessions",
            "xfce.desktop",
            "[Desktop Entry]\nName=x\nExec=x\nHidden=true\n",
        );
        write(
            &b,
            "xsessions",
            "xfce.desktop",
            "[Desktop Entry]\nName=Xfce\nExec=startxfce4\n",
        );
        let s = discover(&[a.clone(), b.clone()]);
        assert_eq!(s.len(), 1);
        assert_eq!(
            (s[0].name.as_str(), s[0].exec.clone()),
            ("My i3", vec!["i3".into(), "-V".into()])
        );
        let _ = std::fs::remove_dir_all(&a);
        let _ = std::fs::remove_dir_all(&b);
    }
}
