//! Per-host overrides: `jojessgreet --merge BASE OVERRIDE` prints BASE (the
//! sample config) with OVERRIDE's values laid over it. install.sh uses it to
//! deploy `sample.config.toml` + `hosts/<hostname>.toml`.
//!
//! The merge edits BASE as text so its comments survive:
//! - a top-level key or a `[section]` key replaces that key's line in BASE
//!   (tagged `# <override file>`), or is added at the end of that part of
//!   BASE (a missing `[section]` is appended);
//! - `[[pane]]` in OVERRIDE replaces ALL of BASE's panes.
//!
//! Values in BASE must sit on one line (they do in the sample).

use toml::{Table, Value};

/// Merges `over` (named `over_name` in comments) onto `base`.
pub fn merge(base: &str, over: &str, over_name: &str) -> Result<String, String> {
    let table: Table = over.parse().map_err(|e: toml::de::Error| {
        let first = e.to_string().lines().next().unwrap_or_default().to_string();
        format!("{over_name}: {first}")
    })?;
    let mut lines: Vec<String> = base.lines().map(str::to_string).collect();
    let tag = format!("  # {over_name}");
    for (key, value) in &table {
        match value {
            Value::Array(items) if key == "pane" => {
                replace_panes(&mut lines, items, over_name)?;
            }
            Value::Table(t) => {
                for (k, v) in t {
                    if matches!(v, Value::Table(_)) {
                        return Err(format!("{over_name}: [{key}.{k}] isn't supported"));
                    }
                    set_key(&mut lines, Some(key), k, v, &tag);
                }
            }
            v => set_key(&mut lines, None, key, v, &tag),
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    Ok(out)
}

/// What a header line opens: `Some(Some(name))` for `[name]`,
/// `Some(None)` for an array table `[[name]]` (never a merge target).
fn header(line: &str) -> Option<Option<&str>> {
    let t = line.trim();
    if t.starts_with("[[") {
        Some(None)
    } else {
        t.strip_prefix('[')
            .map(|rest| rest.split(']').next().map(str::trim))
    }
}

/// The key a `key = value` line sets, if it is one.
fn line_key(line: &str) -> Option<&str> {
    let t = line.trim_start();
    if t.starts_with('#') {
        return None;
    }
    let (k, _) = t.split_once('=')?;
    let k = k.trim();
    (!k.is_empty()
        && k.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
    .then_some(k)
}

/// The line range of `section` (None = top level, before any header),
/// excluding its header.
fn section_range(lines: &[String], section: Option<&str>) -> Option<(usize, usize)> {
    let mut start = if section.is_none() { Some(0) } else { None };
    for (i, line) in lines.iter().enumerate() {
        if let Some(h) = header(line) {
            if start.is_some() {
                return start.map(|s| (s, i));
            }
            if section.is_some() && h == section {
                start = Some(i + 1);
            }
        }
    }
    start.map(|s| (s, lines.len()))
}

fn set_key(lines: &mut Vec<String>, section: Option<&str>, key: &str, value: &Value, tag: &str) {
    let new = format!("{key} = {value}{tag}");
    let Some((start, end)) = section_range(lines, section) else {
        let name = section.unwrap_or_default();
        lines.extend([String::new(), format!("[{name}]"), new]);
        return;
    };
    if let Some(i) = (start..end).find(|&i| line_key(&lines[i]) == Some(key)) {
        lines[i] = new;
        return;
    }
    // After the section's last key line, or right after its header.
    let at = (start..end)
        .rev()
        .find(|&i| line_key(&lines[i]).is_some())
        .map_or(start, |i| i + 1);
    lines.insert(at, new);
}

fn replace_panes(lines: &mut Vec<String>, items: &[Value], over_name: &str) -> Result<(), String> {
    // Drop every [[pane]] block: its header up to the next header.
    let mut kept = Vec::with_capacity(lines.len());
    let mut in_pane = false;
    for line in lines.drain(..) {
        if header(&line).is_some() {
            in_pane = line.trim() == "[[pane]]";
        }
        if !in_pane {
            kept.push(line);
        }
    }
    while kept.last().is_some_and(|l| l.trim().is_empty()) {
        kept.pop();
    }
    *lines = kept;
    let mut wrap = Table::new();
    wrap.insert("pane".into(), Value::Array(items.to_vec()));
    let text = toml::to_string(&wrap).map_err(|e| format!("{over_name}: {e}"))?;
    lines.push(String::new());
    lines.push(format!("# --- panes from {over_name} ---"));
    lines.extend(text.lines().map(str::to_string));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    const SAMPLE: &str = include_str!("../../../sample.config.toml");

    #[test]
    fn replaces_keys_and_keeps_comments() {
        let over = "gap = 2\n[display]\nprimary = \"DisplayPort-2\"\n";
        let out = merge(SAMPLE, over, "hosts/niwaishi.toml").unwrap();
        let (cfg, w) = Config::parse(&out);
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(cfg.scene.gap, 2);
        assert_eq!(cfg.display.primary, "DisplayPort-2");
        assert!(out.contains("primary = \"DisplayPort-2\"  # hosts/niwaishi.toml"));
        assert_eq!(out.matches("primary =").count(), 1);
        // Everything else, comments included, is the sample's.
        assert_eq!(out.lines().count(), SAMPLE.lines().count());
        assert_eq!(cfg.scene.panes, Config::parse(SAMPLE).0.scene.panes);
    }

    #[test]
    fn adds_missing_keys_and_sections() {
        let base = "fps = 30\n\n[display]\n# c\nmode = \"1920x1080\"\n\n[[pane]]\nanim = \"login\"\nx = 0\ny = 0\nw = 100\nh = 100\n";
        let over = "gap = 3\n[display]\nspan = true\n";
        let out = merge(base, over, "o").unwrap();
        assert!(out.starts_with("fps = 30\ngap = 3  # o\n"), "{out}");
        assert!(
            out.contains("mode = \"1920x1080\"\nspan = true  # o\n"),
            "{out}"
        );
        let (cfg, w) = Config::parse(&out);
        assert!(
            w.is_empty() && cfg.scene.gap == 3 && cfg.display.span,
            "{w:?}"
        );
    }

    #[test]
    fn panes_replace_all_of_the_sample() {
        let over = "[[pane]]\nanim = \"login\"\nx = 10\ny = 10\nw = 80\nh = 80\n\n\
                    [[pane]]\nanim = \"fire\"\nx = 0\ny = 0\nw = 100\nh = 10\nborder = false\n";
        let out = merge(SAMPLE, over, "o").unwrap();
        let (cfg, w) = Config::parse(&out);
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(cfg.scene.panes.len(), 2);
        assert_eq!(cfg.scene.panes[1].anim, "fire");
        assert!(!cfg.scene.panes[1].border);
    }

    #[test]
    fn bad_override_is_an_error() {
        assert!(merge(SAMPLE, "gap = ", "o").is_err());
        assert!(merge(SAMPLE, "[display.x]\ny = 1\n", "o").is_err());
    }
}
