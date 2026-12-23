//! jojessgreet: a greetd greeter with animated cell-graphics panes.

mod app;
mod config;
mod display;
mod greetd;
mod overlay;
mod remember;
mod sessions;

use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
usage: jojessgreet [--config PATH] [--check | --lint | --xrandr-plan | --xorg-args | --mock]
       jojessgreet --merge BASE OVERRIDE

  --config PATH   config file (default /etc/jojessgreet/config.toml)
  --check         print config warnings and the session list, then exit
  --lint          check the config file only; exit 1 on any warning (e.g. not
                  exactly one login pane) or if it is missing
  --xrandr-plan   read `xrandr --query` on stdin, print xrandr arguments
                  for the [display] settings, then exit
  --xorg-args     print extra X server arguments for the config (-nocursor
                  when [display] hide_pointer is on), then exit
  --merge BASE OVERRIDE
                  print BASE (e.g. sample.config.toml) with OVERRIDE's values
                  laid over it (e.g. hosts/<hostname>.toml); exit 1 if the
                  result has any warning
  --mock          fake greetd (password 'mock'); Ctrl-C quits, and a login
                  prints the command it would have started
  -h, --help      this help";

fn main() -> ExitCode {
    let mut config_path = PathBuf::from(config::DEFAULT_PATH);
    let (mut check, mut mock, mut xrandr_plan, mut lint) = (false, false, false, false);
    let mut xorg_args = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" => match args.next() {
                Some(p) => config_path = p.into(),
                None => return usage_error("--config needs a path"),
            },
            "--check" => check = true,
            "--lint" => lint = true,
            "--mock" => mock = true,
            "--xrandr-plan" => xrandr_plan = true,
            "--xorg-args" => xorg_args = true,
            "--merge" => match (args.next(), args.next()) {
                (Some(base), Some(over)) => return merge_config(&base, &over),
                _ => return usage_error("--merge needs BASE and OVERRIDE"),
            },
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            other => return usage_error(&format!("unknown argument {other:?}")),
        }
    }

    if lint {
        return lint_config(&config_path);
    }
    let (cfg, warnings) = config::Config::load(&config_path);
    if xorg_args {
        // Fixed words only, never config text: the caller splices this
        // unquoted into the X server's command line.
        if cfg.display.hide_pointer {
            println!("-nocursor");
        }
        return ExitCode::SUCCESS;
    }
    if xrandr_plan {
        return print_xrandr_plan(&cfg, &warnings);
    }
    let mut list = sessions::discover(&sessions::data_dirs());
    list.retain(|s| !cfg.hide_sessions.contains(&s.id));
    if check {
        return print_check(&cfg, &warnings, &list);
    }

    let transport: Box<dyn greetd::Transport> = if mock {
        Box::new(greetd::Mock::default())
    } else {
        match greetd::Socket::connect() {
            Ok(s) => Box::new(s),
            Err(e) => {
                eprintln!("jojessgreet: can't reach greetd: {e} (try --mock)");
                return ExitCode::FAILURE;
            }
        }
    };
    let channels = greetd::spawn(transport);

    let edge = edge_colour(&cfg.scene);
    let app = app::App::new(cfg, warnings, list, channels, mock);
    let mut terminal = ratatui::init();
    if let Some(set) = &edge {
        send_to_terminal(set);
    }
    let outcome = app.run(&mut terminal);
    if edge.is_some() {
        // OSC 111: back to the terminal's own background.
        send_to_terminal("\x1b]111\x07");
    }
    ratatui::restore();

    match outcome {
        Ok(app::Outcome::Started(cmd)) => {
            if mock {
                println!("mock: greetd would now start {cmd:?}");
            }
            ExitCode::SUCCESS
        }
        Ok(app::Outcome::Quit) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("jojessgreet: {e}");
            ExitCode::FAILURE
        }
    }
}

/// OSC 11, making the screen's `background` the terminal's own. Cells can't
/// cover the few pixels left over when the screen isn't a whole number of
/// rows or columns; the terminal fills those itself, which showed as a grey
/// strip under a black screen. `None` when the background is the terminal's
/// already, or off truecolor (the Linux console has no such setting).
fn edge_colour(scene: &jgreet_scene::SceneConfig) -> Option<String> {
    if scene.profile() != jgreet_render::Profile::Truecolor {
        return None;
    }
    let c = jgreet_scene::parse_background(&scene.background).flatten()?;
    Some(format!("\x1b]11;#{:02x}{:02x}{:02x}\x07", c.r, c.g, c.b))
}

/// Only cosmetic, so a failed write is ignored.
fn send_to_terminal(s: &str) {
    use std::io::Write;
    let mut out = std::io::stdout();
    let _ = out.write_all(s.as_bytes()).and_then(|()| out.flush());
}

fn print_xrandr_plan(cfg: &config::Config, warnings: &[String]) -> ExitCode {
    for w in warnings {
        eprintln!("jojessgreet: warning: {w}");
    }
    let mut query = String::new();
    if let Err(e) = std::io::Read::read_to_string(&mut std::io::stdin(), &mut query) {
        eprintln!("jojessgreet: can't read xrandr output: {e}");
        return ExitCode::FAILURE;
    }
    let d = &cfg.display;
    let plan = display::plan(
        &display::parse_xrandr(&query),
        &d.primary,
        d.mirror,
        d.span,
        &d.mode,
    );
    for (name, role) in &plan {
        eprintln!("jojessgreet: {name}: {role:?}");
    }
    let args = display::xrandr_args(&plan);
    if args.is_empty() {
        eprintln!("jojessgreet: no connected displays in xrandr output");
        return ExitCode::FAILURE;
    }
    // One per line: output names and modes never contain whitespace.
    for a in args {
        println!("{a}");
    }
    ExitCode::SUCCESS
}

fn usage_error(msg: &str) -> ExitCode {
    eprintln!("jojessgreet: {msg}\n\n{USAGE}");
    ExitCode::from(2)
}

/// --lint: strict, for install.sh. The greeter itself always carries on.
fn merge_config(base: &str, over: &str) -> ExitCode {
    let read = |p: &str| std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"));
    let merged = read(base)
        .and_then(|b| Ok((b, read(over)?)))
        .and_then(|(b, o)| overlay::merge(&b, &o, over));
    let text = match merged {
        Ok(t) => t,
        Err(e) => {
            eprintln!("jojessgreet: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = toml::from_str::<config::Config>(&text) {
        eprintln!("jojessgreet: {base} + {over}:\n{e}");
        return ExitCode::FAILURE;
    }
    let (_, warnings) = config::Config::parse(&text);
    if !warnings.is_empty() {
        for w in &warnings {
            eprintln!("jojessgreet: {base} + {over}: {w}");
        }
        return ExitCode::FAILURE;
    }
    print!("{text}");
    ExitCode::SUCCESS
}

fn lint_config(path: &std::path::Path) -> ExitCode {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            println!("{}: {e}", path.display());
            return ExitCode::FAILURE;
        }
    };
    let (cfg, warnings) = config::Config::parse(&text);
    for w in &warnings {
        println!("{}: {w}", path.display());
    }
    if warnings.is_empty() {
        let n = cfg.scene.panes.len();
        println!("{}: ok ({n} panes, one of them login)", path.display());
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn print_check(cfg: &config::Config, warnings: &[String], list: &[sessions::Session]) -> ExitCode {
    for w in warnings {
        println!("warning: {w}");
    }
    println!("profile: {:?} ({})", cfg.scene.profile(), cfg.scene.profile);
    println!("panes: {}", cfg.scene.panes.len());
    let selected = sessions::pick(list, None, &cfg.default_session);
    println!("sessions ({}):", list.len());
    for (i, s) in list.iter().enumerate() {
        let mark = if i == selected { '*' } else { ' ' };
        println!("{mark} {:<28} {:?}", s.label(), cfg.session_command(s));
    }
    if list.is_empty() {
        println!("  (none found: check XDG_DATA_DIRS)");
    }
    if warnings.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_colour_follows_the_background_on_truecolor_only() {
        let mut scene = jgreet_scene::SceneConfig::new("/nonexistent");
        scene.profile = "truecolor".into();
        assert_eq!(edge_colour(&scene), None); // "terminal"
        scene.background = "black".into();
        assert_eq!(edge_colour(&scene).as_deref(), Some("\x1b]11;#000000\x07"));
        scene.background = "#18a0ff".into();
        assert_eq!(edge_colour(&scene).as_deref(), Some("\x1b]11;#18a0ff\x07"));
        for p in ["256", "console"] {
            scene.profile = p.into();
            assert_eq!(edge_colour(&scene), None, "{p}");
        }
    }
}
