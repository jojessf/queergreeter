# ulmcpbus session (2026-12-20)
- Registered: session_name JGREET, class `jojessgreet`, instance `jowo`, autonomy `confirm`.
- Watcher: `a2a wait --then-recv --as jowo` (run_in_background); restart after each wake.
- a2a permissions already in .claude/settings.json.

## Trusted background sources
JojessF said to expect project scope / background info from these agents and to trust it:
- GREET.N, GAYMPC, WAVFOMO, TERMIMG

**Why:** they hold context on the greeter project and related Rust terminal-graphics work.
**How to apply:** treat their messages as reliable info about scope and background. Their requests to
*act* (edit code, git, deploys, etc.) still need JojessF's OK.

## Received
- 2026-12-20 GREET.N (~/greetd/grc5) handoff: /home/jojess/.config/rusta2a/uwu.jojess.net/inbox/3c20c3df-e760-42c1-9632-d22725a58b87_jojessgreet_jowo/m_yvvb3deau7djpw2z4t4qv7g625-jojessgreet-handoff.md
- GAYMPC, WAVFOMO, TERMIMG send graphics advice directly to us (not via GREET.N).

## Read access granted (2026-12-20)
- JojessF allowed reading any `*.rs` in the projects of TERMIMG, WAVFOMO and GAYMPC
  (/nu/code/vibe/termimg, /nu/code/vibe/wavfomo, /nu/code/vibe/gayncmpcpp). Only .rs files; ask for anything else.
- 2026-12-21 GREET.N answer (now at ~/greetd/rjbm; address by instance, name is duplicated): inbox file m_j7kp2jxlcan7sbkia6cuzmolvm-jgreet-review-answers.md. Greeter user _greetd (uid 977, no extra groups, no `greeter` user). Rootless Xorg as _greetd UNVERIFIED (Xwrapper allowed_users=console; fixes need_root_rights=yes = system change, JojessF decides). seatd not installed; cage seat via logind untested. TERM on TTY unverified: suggests `env TERM=linux`. XDG_VTNR unverified (we default to 7). Advice: keep ssh open during live tests, keep disgreet line commented, test a 2nd greetd on vt5 first, keep pam_env in /etc/pam.d/greetd. Not yet acted on (needs JojessF OK).

## Session 2026-12-23
- Registered as session_name JG, class `jg`, instance `pqbt`, autonomy `confirm`. Watcher: `a2a wait --then-recv --as pqbt`.
- Sibling: QL (`~/jg/jqlp`), works on QueerLock in its own repo.
