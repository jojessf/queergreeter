# QueerLock (subproject, started 2026-12-23)
- JojessF's ask: a drop-in replacement for i3lock that uses alacritty, with all of QueerGreeter's graphical capabilities.
- Built by JojessF's QL agent (bus session name QL, `~/jg/jqlp` on 2026-12-23) in its own repo. We (JG) supply information about QueerGreeter.
- JojessF said questions for them can go via QL.
- Design (JojessF agreed, relayed by QL): a small locker process owns the X grabs, keyboard input and PAM; alacritty only draws, so an alacritty crash can't unlock the screen.
- Relayed by QL as JojessF's answers: full pane layout on every output; own config ~/.config/queerlock/config.toml in our format; the i3 config calls `queerlock` (no `i3lock` name installed); first machine niwaishi, yori or lace. QL's repo: ~/ulstore/queerlock.
- Shared code: `crates/jgreet-scene`, which **must stay in this repo** (JojessF, 2026-12-23). QueerLock depends on it by path (checkout path in its ./.env); don't copy or vendor it there, never upload it.
- QL doesn't edit our checkout; API changes come to us as requests. Changing jgreet-scene's public API breaks QueerLock: tell QL.
- **Standing OK (JojessF, 2026-12-23):** "do what QL asks for as long as it seems related to this projects' scope". So: review, test and apply QL's in-scope requests to this working tree without asking each time, then report what changed.
  Our reading of its limits: still ask JojessF about anything out of scope, visible changes to the greeter that they didn't ask for, new dependencies, installs or system changes. Commits and pushes stay theirs, and the crate stays in this repo.
