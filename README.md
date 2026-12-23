# jojessgreet

A SLOP [greetd](https://sr.ht/~kennylevinsen/greetd/) greeter with animated
cell-graphics panes: Game of Life, plasma, fire, matrix rain, bonsai and
sakura trees, storms, fog, a warp starfield and GIF clips drawn in coloured
unicode blocks and braille around a login box, termimg-style. Runs on the
bare Linux console, in X11, or under Wayland (cage).

GPL-3.0-or-later ([LICENSE](LICENSE)); the built `jojessgreet` binary links
the GPL-3.0-only `greetd_ipc` crate. Borrowed code and ideas:
[CREDITS.md](CREDITS.md); dependency licences: [THIRD-PARTY.md](THIRD-PARTY.md).

**Dependencies:** greetd, plus per display path (TTY / X11 / Wayland /
XWayland): see **[docs/PACKAGES.md](docs/PACKAGES.md)**, or run
`./checkforpackages.sh` to see what this machine is missing.

**Docs:** [docs/PANES.md](docs/PANES.md) · [TODO.md](TODO.md) ·
[sample.config.toml](sample.config.toml) ·
[sample.showcase.toml](sample.showcase.toml) (the newer anims; try it with
`JGREET_SAMPLE=sample.showcase.toml scripts/testinterm.sh`) ·
[sample.stack.toml](sample.stack.toml) (stacked panes over a full-screen storm)


![gay photo of screens](res/20261221_024720.jpg)
```
 ┌────────────┐ ┌──────────────┐ ┌────────────┐
 │ ▀▄█ ▄▀ ▄   │ │   bonsai     │ │ ░▒▓█▓▒░▒▓  │
 │  ▄▀▀ █▄    │ │              │ │ ▓█▓▒░░▒▓█  │
 └────────────┘ └──────────────┘ └────────────┘
 ┌────────────┐ ┌── niwaishi ──┐ ┌────────────┐
 │  gif       │ │ user: jojess │ │  gif       │
 │            │ │ pass: ••••▏  │ │            │
 │            │ │ ◂ i3 · x11 ▸ │ │            │
 └────────────┘ └──────────────┘ └────────────┘
 ┌────────────┐ ┌──────────────┐ ┌────────────┐
 │ ░▒▓█▓▒░▒▓  │ │  gif         │ │ ▀▄█ ▄▀ ▄   │
 └────────────┘ └──────────────┘ └────────────┘
   3x3 grid, login box in the middle (sketch; real layout in sample.config.toml)
```

## Status

- Works end to end in `--mock` mode (fake greetd) in a terminal, on the
  bare console, under X11 and under cage/Xwayland.
- **Runs under real greetd:** the X11 path (`jojessgreet-x11`) boots and
  logs into i3 on niwaishi. TTY and Wayland are tested in mock mode only.
- `./install.sh` installs to `/opt/jojessgreet` (try `--dry-run` first);
  it never edits `/etc/greetd`, it prints the lines to use.

## Features

- **Panes:** configurable rectangles (percent of the screen), each running an
  animation (`life`, `plasma`, `fire`, `matrix`, `bonsai`,
  `bonsai-sakura`, `rainstorm`, `thunderstorm`, `fog`, `warp`) or a GIF clip
  (`fit = contain | cover | stretch`), with optional borders, spaced by `gap`
  cells. One pane is the login box; others may sit under it.
- **Login box:** hostname centred in the top border; `user:` / `pass:`
  labels right-aligned so the colons line up, values left-aligned, the block
  centred on a fixed-width field so typing doesn't move it; the session
  picker and messages each centred on their own line; all centred down.
- **Cell graphics:** animations draw into a 2×4 sub-pixel canvas; each cell
  gets the best glyph and colour pair (Oklab matching, from termimg).
- **Colour profiles:** 24-bit (alacritty), 256, and the Linux console
  (16 colours, block glyphs only), detected from `TERM`/`COLORTERM`.
- **Sessions:** X11 and Wayland `.desktop` files from the XDG data dirs,
  sorted, X sessions started as `startx jojessgreet-session <Exec>` (which
  hands DISPLAY/XAUTHORITY/XDG_* to systemd --user and D-Bus, so portals and
  GTK apps don't stall), `XDG_CURRENT_DESKTOP` from `DesktopNames`, default
  `i3`, last user and last session per user remembered. Wayland sessions run
  as `jojessgreet-session --wayland <Exec>`, which imports `WAYLAND_DISPLAY`
  once the compositor's socket appears.
- **Logins:** multi-step PAM (info/error messages acknowledged), passwords
  wiped from memory after sending and never logged, greetd on its own thread
  so animations never freeze.
- **Monitors (X11):** mirror to every display at 1080p (default), primary
  only, or span across displays, from `[display]` in the config; primary
  per machine via `hosts/<hostname>.toml`.
- **Never locks you out:** a broken config falls back to defaults with an
  on-screen warning; the greeter must not panic.

## Layout

```
crates/
  jgreet-render/   cell graphics: Oklab, palettes, glyph sets, matcher
  jgreet-anim/     Animation trait, panes, pulse effect, life, plasma, fire, matrix,
                   bonsai, bonsai-sakura, rain/thunderstorm, fog, warp, clip player
  jgreet-scene/    pane config and checks, layout, drawing, login box layout; shared
                   with QueerLock (a separate repo) by path
  jgreet-prerender/  GIF -> .jgclip, plus a terminal preview
  jojessgreet/     the greeter: own config, sessions, greetd, remember, UI, display
contrib/           launchers greetd runs (jojessgreet-x11, jojessgreet-cage),
                   x11-session.sh + i3-greeter.conf (kiosk i3), cage-session.sh,
                   alacritty.toml
install.sh         install to /opt/jojessgreet
gif-prerender.sh   preview a GIF as a pane would show it
checkforpackages.sh  which packages this machine needs, per display path
gif/               GIFs for gif panes (install.sh renders them)
scripts/           test launchers (mock mode)
docs/              PANES.md, PACKAGES.md
hosts/             per-host overrides laid over the sample (hosts/<hostname>.toml)
sample.config.toml commented config; install as /etc/jojessgreet/config.toml
sample.showcase.toml  sakura, storms, fog, warp and pulse, no GIFs
sample.stack.toml  panes stacked over a full-screen thunderstorm, tiny login
```

## Build

```sh
cargo build --release          # target/release/jojessgreet
cargo test --workspace
```

Needs a stable Rust toolchain (`rustup default stable`, as your user; don't
build with sudo).

## Install

```sh
./install.sh --dry-run        # what it would do
./install.sh                  # build as you, install with sudo
./install.sh --keep-config    # leave /etc/jojessgreet/config.toml as it is
                              # (--update-config / --with-config: same as default)
./install.sh --config FILE    # deploy FILE (e.g. sample.stack.toml) instead of the sample
./install.sh --uninstall      # remove /opt/jojessgreet (config kept)
```

The installed greeter reads **only `/etc/jojessgreet/config.toml`** (or its
built-in defaults when there is none), never `sample.config.toml`; only the
test scripts use the sample. `install.sh` ends by saying whether `/etc`
matches the sample. By default it replaces `/etc/jojessgreet/config.toml`
with the sample (plus host overrides, below) after linting it; an old one that
differs is kept as `config.toml.bak-<timestamp>`.

Per-host overrides: **`hosts/<hostname>.toml`** holds only what differs on that
machine (e.g. `[display] primary = "eDP-1"` on yori, `"DisplayPort-2"` on
niwaishi). `install.sh` lays it over the sample before checking, staging or
comparing; the sample's comments stay and overridden lines are tagged. See
`hosts/README.md`; preview with `jojessgreet --merge sample.config.toml hosts/<host>.toml`.

GIF panes: drop GIFs in **`./gif/<name>.gif`** (or `/etc/jojessgreet/clips/`;
same name in both, `/etc` wins). Each install lists the GIFs it finds and
renders them, as the greeter user, to `/var/cache/jojessgreet/clips/<name>.jgclip`.
Use one with `anim = "gif"`, `file = "<name>"`. `JGREET_CLIP_MAX=N` sets the
clip size (default 240 px). Preview first:
`./gif-prerender.sh <name> [--fit cover]` (or any path to a GIF).

Then point greetd at one of these in `/etc/greetd/config.toml`
(`[default_session]`, `user = "_greetd"`):

| Path | command |
|---|---|
| TTY | `/opt/jojessgreet/bin/jojessgreet` |
| X11 | `/opt/jojessgreet/bin/jojessgreet-x11` |
| Wayland | `/opt/jojessgreet/bin/jojessgreet-cage` |
| XWayland | `/opt/jojessgreet/bin/jojessgreet-cage --xwayland` |

## Switching to greetd (from LightDM, GDM, SDDM, ...)

On Debian, only one display manager runs at boot; greetd's package hooks
into the same "default display manager" choice the others use.

1. `sudo apt install greetd`, then `./install.sh` (above).
2. In `/etc/greetd/config.toml`, under `[default_session]`, set `command` to
   one of the jojessgreet commands and keep `user = "_greetd"`. Keep the old
   command line there, commented out.
3. Pick greetd as the display manager:
   ```sh
   sudo dpkg-reconfigure greetd      # choose "greetd" in the list
   ```
   (Any display manager's `dpkg-reconfigure` asks the same question.) This
   updates `/etc/X11/default-display-manager` and `display-manager.service`.
4. Reboot. (`sudo systemctl restart display-manager` also works, but it
   ends your current desktop session.)

**Going back:** `sudo dpkg-reconfigure lightdm` (or `gdm3`, `sddm`, ...) and
choose it, then reboot. **If the greeter doesn't come up:** switch to a text
console with Ctrl+Alt+F2, log in, put the old `command` back in
`/etc/greetd/config.toml`, and `sudo systemctl restart greetd`.

Not Debian: `sudo systemctl disable lightdm && sudo systemctl enable greetd`.

## Try it

All test scripts run the greeter in mock mode (password `mock`) with a
throwaway config in `/tmp`. Run them as yourself; they use sudo where needed
and switch back to your VT afterwards.

| Script | What |
|---|---|
| `scripts/testinterm.sh` | in the current terminal |
| `scripts/testtty.sh` | bare console on VT 5 |
| `scripts/testx11.sh` | own X server + kiosk i3 + alacritty on VT 3, mirrored |
| `scripts/testwayland.sh [--xwayland]` | cage + alacritty on VT 4, one monitor |

Knobs: `JGREET_VT=N`, `JGREET_PROFILE=console|256|truecolor`,
`JGREET_NOBUILD=1`; more in each script's header.

Keys: type a username, Enter, password, Enter. ←/→ (or F2/F3) change
session, Esc goes back, Ctrl-C quits (mock only).

Other useful commands:

```sh
jojessgreet --check                     # config warnings, sessions, exact commands
jojessgreet --lint --config FILE        # strict: exit 1 on any config warning
jojessgreet --merge sample.config.toml hosts/yori.toml   # config install.sh would deploy
xrandr --query | jojessgreet --xrandr-plan   # monitor plan from [display]
cargo run --release -p jgreet-anim --example panes   # animations only
cargo run --release -p jgreet-anim --example panes -- truecolor warp fog   # chosen ones
jgreet-prerender --preview some.gif     # how a GIF pane will look
```

## Configuration

`/etc/jojessgreet/config.toml`; every key is optional. See
[sample.config.toml](sample.config.toml) for all of them:

```toml
default_session = "i3"
hide_sessions = ["lightdm-xsession"]
x_wrapper = "startx /opt/jojessgreet/bin/jojessgreet-session"
wayland_wrapper = "/opt/jojessgreet/bin/jojessgreet-session --wayland"   # "" = none
profile = "auto"          # auto | truecolor | 256 | console
fps = 30                  # 0 = animations off
cache_dir = "/var/cache/jojessgreet"
gap = 1                   # empty cells around and between panes

[display]                 # X11 path
primary = "eDP-1"         # xrandr name (amdgpu: DisplayPort-2 = kernel DP-3)
mirror = true
span = false
mode = "1920x1080"

[[pane]]                  # x, y, w, h: percent of the screen
anim = "life"             # life plasma fire matrix bonsai bonsai-sakura rainstorm
                          # thunderstorm fog warp | gif | login; pulse = true: key pulse
x = 0
y = 0
w = 33
h = 33
glyphs = "blocks"         # optional: console | blocks | braille | all
border = true             # optional

[[pane]]
anim = "gif"
file = "jojessaria"       # <cache_dir>/clips/jojessaria.jgclip
fit = "contain"           # optional: contain | cover | stretch
x = 0
y = 33
w = 33
h = 34

[[pane]]                  # exactly ONE login pane: the login box goes here
anim = "login"
x = 33
y = 33
w = 34
h = 34
```

The sample lays out nine tiles edge to edge on a 3×3 grid (x/y at 0, 33,
67%; 33, 34, 33% wide and tall), `gap` cells apart, with the login box in the
middle. `jojessgreet --lint --config
FILE` checks a config strictly (install.sh refuses one with warnings).

## Display paths

All are launched by greetd; greetd is required (it does PAM, logind
sessions, VT ownership and privilege drop).

- **TTY:** `jojessgreet` straight on greetd's VT.
- **X11:** `xinit contrib/x11-session.sh`: xrandr from `[display]`, a kiosk i3
  (no bar, no key bindings), alacritty running the greeter. Mirrors displays.
  alacritty's font is 10pt (`contrib/alacritty.toml`, about 240×67 cells at
  1080p); the script exports `WINIT_X11_SCALE_FACTOR=1` so it isn't scaled by
  the monitor's DPI and looks the same on a laptop panel and a desktop.
- **Wayland / XWayland:** cage + alacritty; one monitor (cage can't mirror),
  picked with `wlr-randr`.

Packages per path: [docs/PACKAGES.md](docs/PACKAGES.md).

## Docs

- [docs/PANES.md](docs/PANES.md): what panes can show, glyph sets, colour
  profiles, how to write an animation.
- [docs/PACKAGES.md](docs/PACKAGES.md): required/recommended packages.
- [TODO.md](TODO.md): install, launch modes, graphics plans.

## Credits

Borrowed code (termimg, fifo via gayncmpcpp) and ideas (greetd, tuigreet, disgreet,
cbonsai, the Doom fire): [CREDITS.md](CREDITS.md). Crate licences:
[THIRD-PARTY.md](THIRD-PARTY.md), regenerated with `scripts/third-party.sh`.
