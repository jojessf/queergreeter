# Panes: what can be shown, and how to add more

jojessgreet draws **panes** around (and under) the login box. Each pane runs
one **animation** that draws cell graphics: coloured unicode glyphs, no image
protocols, so it works in alacritty and (with fewer colours) on the bare Linux
console.

## What a pane can show

| Kind | Status | Notes |
|---|---|---|
| Procedural animation (`life`, `plasma`, `fire`, `matrix`, `bonsai`, `bonsai-sakura`, `rainstorm`, `thunderstorm`, `fog`, `warp`, `smoke`, `usage`, `aquarium`, `clock`, `flag`, `fox`) | ✅ | Implements `Animation`; computed every frame. |
| Pre-rendered GIF (`gif`) | ✅ | Decoded ahead of time by `jgreet-prerender`; the greeter only plays clips back (see below). |
| Still image (PNG) | 🧪 planned | Same route as GIFs. |
| Other terminal programs (cmatrix, cava, …) | 🚫 not planned | Would need a pty + terminal emulator inside the greeter, running arbitrary programs as `_greetd` on the login screen. Port the effect as an `Animation` instead. |

## Configuring panes

In `/etc/jojessgreet/config.toml` (see `sample.config.toml`):

```toml
[[pane]]
anim = "plasma"      # life | plasma | fire | matrix | bonsai | bonsai-sakura |
                     # rainstorm | thunderstorm | fog | warp | smoke | usage |
                     # aquarium | clock | flag | fox | gif | login
pulse = true         # optional: keypress ring + flash (any pane, gif too)
x = 75               # left edge, percent of screen width
y = 0                # top edge, percent of screen height
w = 25               # width, percent
h = 50               # height, percent
glyphs = "all"       # optional: console | blocks | braille | all
border = true        # optional, default true: thin box around the pane
fit = "cover"        # gif only, optional: contain (default) | cover | stretch
```

- Backgrounds: `background` at the top of the config (`terminal`, `black` or
  `"#rrggbb"`) fills the screen behind and between panes; a pane's own
  `background` (login included) colours its black pixels and blank cells.
  `terminal` leaves the terminal's own (alacritty's default is a dark grey).
  Off truecolor, colours snap to the nearest palette entry (8 on the console).
- Panes stack: they're drawn in config order and each is opaque (border
  and inside), so a later pane covers earlier ones where they overlap. The
  login box is always drawn last, on top, with a blank background. Example:
  `sample.stack.toml` (a full-screen thunderstorm with panes floating over it).
- Borders use plain box-drawing glyphs (`┌─┐│└┘`), which the console font
  has too; the animation draws inside the border.
- `gap = 1` (top level, 0 to 10): empty cells around the screen edge and
  between panes. Lay panes out edge to edge (e.g. 0/33/67%, 33/34/33 wide)
  and each pair gets exactly `gap` cells between their borders, at any
  screen size or font.
- `shared_borders = true` (top level): neighbouring panes share one border
  line, joined with `├ ┬ ┼`; `gap` is ignored. Lay panes out edge to edge. A
  `border = false` pane may cover a neighbour's line.
- `border_color`, `label_color` (top level or per pane): `#rrggbb`,
  `black` or `terminal`. Labels are the hostname, `user:` / `pass:` and the
  usage meter's text. Off truecolor they snap to the nearest palette entry.
  On a shared border line, the pane drawn last wins.
- `fit` (gif panes): `contain` shows the whole clip with blank bars,
  `cover` fills the pane and crops the edges, `stretch` fills it and loses the
  aspect. Try one with `./gif-prerender.sh <name> --fit cover`.
- `fps = 0` turns all animations off.
- The newer animations:
  - `bonsai-sakura`: a cherry tree grows in a pot, blooms, sheds petals on
    the wind (they settle and fade), then a new tree grows. Keys: a gust;
    failed login: a flurry.
  - `rainstorm`: three layers of slanted rain, gusts, splashes, a rolling
    cloud band. `thunderstorm`: the same plus forked lightning every 4-11 s
    (at least 3 s apart, at most a double flash; keys may call one).
  - `fog`: layered drifting mist, thicker low, slowly breathing; keys stir a
    swirl into it.
  - `warp`: a 3D starfield that cruises, then eases into warp (long radial
    streaks) and back every 10-20 s; keys give it a kick.
  - `smoke`: rainbow dye swirling in a fluid simulation, stirred by wandering
    emitters. Keys: a puff; failed login: a red burst.
  - `aquarium`: fish, weed and bubbles. Keys startle the fish; a failed
    login scatters them.
  - `clock`: large local time (24 hour) with the date; `seconds = true` adds seconds. `label_color` recolours it.
  - `flag`: a rippling pride flag; `flag = "trans"` (default), `"progress"`,
    `"pride"`, `"bi"`, `"pan"`, `"nonbinary"` or `"lesbian"`. Keys: a gust.
  - `fox`: a sleeping fox. Keys wake it; a failed login makes it grumpy.
  - `usage`: scrolling load graphs, stacked in the order given by
    `meter = "cpu,gpu"` (the default). Choose from `cpu`, `gpu`, `mem`, `swap`
    and `net`. `net` is bytes a second in and out of physical interfaces,
    scaled to its recent peak. `gpu` needs the driver's `gpu_busy_percent`
    (amdgpu); it and `swap` show `--` when there is nothing to read.
  - `rainstorm`, `thunderstorm` and `warp` default to braille glyphs (thin
    streaks); the rest to blocks. `glyphs = ...` overrides.
- `pulse` (any pane): `true` adds a keypress pulse: a ring spreads from the
  pane's centre (faintly over blank background) and drawn pixels flash, gone
  in under 2 s. Unset = the animation's own default (plasma pulses by itself,
  nothing else does); `false` also turns plasma's off. Preview with
  `jgreet-prerender --preview x.gif --pulse` (any key but space/q pulses).
- A pane with an unknown `anim` or `glyphs` is skipped with an on-screen
  warning; it never stops the greeter.

### Glyph sets

| Set | Glyphs | Cost | Good for |
|---|---|---|---|
| `console` | `' ' █ ▀ ▄ ▌ ▐` | 6 | the bare VT (forced there) |
| `blocks` | + quadrants `▘▝▖▗▚▞▙▟▛▜` | 16 | smooth colour; the default |
| `braille` | all 256 `⠀…⣿` | 256 | line art, fine detail |
| `all` | blocks + braille | 272 | prettiest; keep panes small |

Cost is candidates tried per cell per frame.

### Colour profiles

Chosen by `profile` in the config, or detected from `TERM` / `COLORTERM`:

| Profile | When | Colours | Glyphs |
|---|---|---|---|
| `truecolor` | alacritty, `COLORTERM=truecolor` | 24-bit | any |
| `256` | other terminals | xterm cube + greys (not the 16 theme colours) | any |
| `console` | `TERM=linux` | 16 foregrounds, 8 backgrounds | `console` only |

Pure black means "terminal background" in every profile.

## How rendering works

```
Animation::draw ──► Pixels (2×4 sub-pixels per cell)
                        │
                        ▼
              Renderer (jgreet-render)
   for each cell: try every glyph's 2×4 mask, average the colours on each
   side, score the Oklab error, keep the best (on the console, score after
   quantizing to its palette)
                        │
                        ▼
              ratatui Buffer cells (char, fg, bg)
```

Sub-pixels come out about square on a normal terminal font, so animations can
treat x and y alike.

## Writing a new animation

1. Add `crates/jgreet-anim/src/<name>.rs` implementing:

   ```rust
   pub trait Animation: Send {
       fn name(&self) -> &'static str;
       fn resize(&mut self, cols: u16, rows: u16); // pane size in cells
       fn step(&mut self, dt: f64);                // advance dt seconds
       fn poke(&mut self, _poke: Poke) {}          // Key | AuthFailed | AuthOk
       fn draw(&self, px: &mut Pixels);            // canvas cleared to black
       fn glyphs(&self) -> GlyphSet { GlyphSet::Blocks }
   }
   ```

2. Register it in `jgreet_anim::by_name` and in the config validator
   (`crates/jojessgreet/src/config.rs`, the `matches!` on `p.anim`).
3. Add a test that it survives `resize(0, 0)` and odd sizes: **a greeter must
   never panic.**

Rules:

- **No secrets.** `Poke` says *that* a key was pressed, never which.
- **No I/O, no threads, no `unwrap` on fallible things** in animations. The
  exception is `usage`, which reads a few small kernel files twice a second.
- **Clamp `dt`** (e.g. to 0.1 s) so a stalled frame doesn't fast-forward.
- Keep `tune` constants at the top with comments, like `life` and `plasma`.

## The login pane (`anim = "login"`)

Exactly one pane must be `anim = "login"`: the login box is drawn there, on
top of everything, with a blank background and always a border. If it is
smaller than 30 x 5 cells it grows around its centre (staying on screen); in
a short box the spacer lines and then older messages are dropped first.

Inside: the hostname centred in the top border; `user:` and `pass:` labels
right-aligned so the colons line up, values left-aligned after them, the
block centred on a field column at least 16 wide (typing doesn't move it).
Non-secret PAM prompts show PAM's own text as the label. Below that the
session picker (`◂ i3 · x11 ▸`), unlabelled and centred on its own, then
messages, each centred; the whole lot is centred down the box. A
config with none gets a centred one and a warning; with several, the first
wins. `jojessgreet --lint` (and so `install.sh`) treats both as errors.

## GIFs (`anim = "gif"`)

GIFs are turned into **clips** ahead of time by `jgreet-prerender`, so **no
image decoder runs on the login screen**. A clip (`.jgclip`) holds plain RGB
frames and delays at a generous size; the greeter checks it against hard
limits (1024 px a side, 1000 frames, 64 MiB), fits it into the pane as the
pane's `fit` says (`contain` by default), and matches cells live, so one clip works at any font size, path
or profile. A missing or bad clip only drops that pane, with a warning.

```sh
jgreet-prerender cat.gif -o cat.jgclip [--max 240]   # render (writes only to -o)
jgreet-prerender --preview cat.gif                   # look, as the greeter would draw it
jgreet-prerender --preview cat.jgclip --profile console --glyphs console --size 60x16
jgreet-prerender --preview cat.gif --fit cover       # contain (default) | cover | stretch
```

`./gif-prerender.sh <name> [options]` in the repo runs the preview on
`gif/<name>.gif`, building `jgreet-prerender` first if needed.

For the installed greeter: put GIFs in `./gif/<name>.gif` in the repo, or
`/etc/jojessgreet/clips/<name>.gif`; `install.sh` lists and renders each (as
the greeter user, the file piped in) to
`/var/cache/jojessgreet/clips/<name>.jgclip`. Then:

```toml
[[pane]]
anim = "gif"
file = "cat"          # or an absolute path to a .jgclip
fit = "cover"         # optional: contain (default) | cover | stretch
x = 33
y = 0
w = 34
h = 33
glyphs = "all"        # optional; "all" looks best for pictures
```

Transparent GIF pixels and pure black show the terminal background.
Sub-pixels are treated as square (true in alacritty; on the 8x8 console font
they are twice as wide as tall, so clips look squashed there).

## Credits

See [CREDITS.md](../CREDITS.md) for where each animation and the matcher come
from, and their licences.
