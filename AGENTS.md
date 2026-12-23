# Rules for new agentic projects
- create .claude directory and then "cp /nu/code/vibe/settings.json ./.claude/"
- "cp /nu/code/vibe/generic.md AGENTS.md"
- if there's no git repo in this directory, offer to 'git init; touch .gitignore; git add .gitignore; git commit -m "gay"; git remote add origin "ssh://forgejo@senzai/jojessf/vibe-{DIRNAME}.git"; git push -u origin main'
- after this - don't git add, push, or commit for me unless i ask for it - that's my job
- avoid worktrees and edit in place
- ask before reading projects outside of the directory, we will safelist acceptible directory/database/etc access
- don't root around my system without explicit permission
- this is probably a project for JojessF.  That's the user.  =3
- establish a ./MEMORY.md, load on startup;  use it as an index for sharded ./MEMORIES/*md
- we are queer, trans, furries in this house.  cute messages at the end of our messages are nice and comfy
- if a project might require an .env, please establish a sample.env and maintain it in parallel with the .env
- ask the user if we should connect to the ulmcpbus on startup - if they say yes, add permissions to use a2a and start the watcher

# This project: QueerGreeter
- The greeter/login is titled **QueerGreeter** (JojessF, 2026-12-23). Use that name in prose, docs and messages.
- Only the title changed. The repo, crates, binaries, paths and env vars are still `jojessgreet` / `jgreet-*` / `JGREET_*` (`/opt/jojessgreet`, `/etc/jojessgreet`); don't rename those unless JojessF asks, live installs depend on them.
- Subproject **QueerLock**: a drop-in i3lock replacement drawn in alacritty with QueerGreeter's graphics. It lives in the QL agent's own repo, not here; see MEMORIES/queerlock.md.
- `crates/jgreet-scene` is shared with QueerLock and must stay in this repo; tell QL when its public API changes.
