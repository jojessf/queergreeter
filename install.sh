#!/bin/sh
# Install jojessgreet to /opt/jojessgreet (config: /etc/jojessgreet).
#
#   ./install.sh                 build (as you), then install with sudo, and
#                                make /etc/jojessgreet/config.toml the sample
#                                (+ hosts/<hostname>.toml); a different old
#                                one is kept as config.toml.bak-<timestamp>
#   ./install.sh --config FILE   deploy FILE instead of sample.config.toml
#                                (e.g. sample.stack.toml; host overrides
#                                still laid over it)
#   ./install.sh --dry-run       show what would happen, change nothing
#   ./install.sh --keep-config   leave /etc/jojessgreet/config.toml alone
#                                (none = the greeter's built-in defaults)
#   (--update-config and --with-config are the default now; still accepted)
#   ./install.sh --no-build      use the existing target/release binaries
#   ./install.sh --uninstall [--purge]
#                                remove /opt/jojessgreet (--purge: also the
#                                cache); /etc/jojessgreet is always kept
#
# Per-host overrides: if hosts/<hostname>.toml exists (JGREET_HOST=name picks
# another), the config deployed and compared is sample.config.toml (or the
# --config file) with that
# file's values laid over it (jojessgreet --merge), e.g. [display] primary.
#
# GIF panes: GIFs in ./gif/<name>.gif (next to this script) and
# /etc/jojessgreet/clips/<name>.gif are listed and rendered (as the greeter
# user) to /var/cache/jojessgreet/clips/<name>.jgclip, for `anim = "gif"`,
# `file = "<name>"`. Same name in both: /etc wins. JGREET_CLIP_MAX=N sets the
# size (default 240).
#
# The installed greeter reads ONLY /etc/jojessgreet/config.toml (or its
# built-in defaults if there is none), never sample.config.toml; the end of
# the run says whether /etc matches the sample.
#
# Refuses to install if the config in effect (the sample + host overrides, or
# with --keep-config /etc/jojessgreet/config.toml) has warnings, e.g. not
# exactly one pane with anim = "login".
#
# Never edits /etc/greetd: it prints the [default_session] lines to use.
# Packages per display path: docs/PACKAGES.md (keep the checks below in sync).
set -eu

PREFIX=/opt/jojessgreet
ETC=/etc/jojessgreet
CACHE=/var/cache/jojessgreet
GREETD_CONF=/etc/greetd/config.toml
MARKER="$PREFIX/.installed-by-jojessgreet"
ROOT=$(cd "$(dirname "$0")" && pwd)
BIN="$ROOT/target/release/jojessgreet"
PRERENDER="$ROOT/target/release/jgreet-prerender"

dry=; update_config=1; build=1; uninstall=; purge=; config=
while [ $# -gt 0 ]; do
    a=$1; shift
    case "$a" in
        --config)
            [ $# -gt 0 ] || { echo "install.sh: --config needs a FILE" >&2; exit 2; }
            config=$1; shift ;;
        --config=*) config=${a#--config=} ;;
        --dry-run) dry=1 ;;
        --keep-config) update_config= ;;
        --with-config | --update-config) update_config=1 ;;
        --no-build) build= ;;
        --uninstall) uninstall=1 ;;
        --purge) purge=1 ;;
        -h | --help) sed -n '2,23p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "install.sh: unknown option $a (try --help)" >&2; exit 2 ;;
    esac
done
if [ -n "$config" ]; then
    [ -z "$update_config" ] && { echo "install.sh: --config and --keep-config contradict each other" >&2; exit 2; }
    [ -f "$config" ] || { echo "install.sh: --config $config: no such file" >&2; exit 2; }
    # Absolute, since the rest of the script works from the repo root.
    config=$(cd "$(dirname "$config")" && pwd)/$(basename "$config")
fi
[ -z "$purge" ] || [ -n "$uninstall" ] || { echo "install.sh: --purge goes with --uninstall" >&2; exit 2; }

say() { echo "install.sh: $*" >&2; }
die() { say "$*"; exit 1; }
have() { command -v "$1" >/dev/null 2>&1; }

# as_root CMD...: run CMD as root (sudo unless we are root), or just print it.
as_root() {
    if [ -n "$dry" ]; then
        printf '  would run:'; printf ' %s' "$@"; echo
    elif [ "$(id -u)" -eq 0 ]; then
        "$@"
    else
        sudo "$@"
    fi
}

# Greeter accounts we accept: Debian's greetd package uses _greetd (ours);
# some distros use greetd;
# upstream greetd's default is greeter. JGREET_USER=<name> overrides.
KNOWN_USERS="_greetd greetd greeter"

# The user = line of [default_session] in greetd's config, if any. Reads only.
greetd_conf_user() {
    [ -r "$GREETD_CONF" ] || return 0
    awk '
        /^\[/ { s = ($0 ~ /^\[default_session\]/) }
        s && /^[ \t]*user[ \t]*=/ { sub(/^[^=]*=[ \t]*"/, ""); sub(/".*/, ""); print; exit }
    ' "$GREETD_CONF"
}

# greeter_user: prints the account the greeter will run as, or dies.
# - JGREET_USER, if set, must exist.
# - Otherwise greetd's configured user must be one of KNOWN_USERS and exist.
# - Without a configured user: the first of KNOWN_USERS that exists.
# Root or a normal login account (uid >= 1000) is always refused.
greeter_user() {
    conf=$(greetd_conf_user)
    if [ -n "${JGREET_USER:-}" ]; then
        u=$JGREET_USER
        [ -z "$conf" ] || [ "$conf" = "$u" ] ||
            say "warning: JGREET_USER=$u but $GREETD_CONF says user = \"$conf\""
    elif [ -n "$conf" ]; then
        case " $KNOWN_USERS " in
            *" $conf "*) u=$conf ;;
            *) die "$GREETD_CONF runs the greeter as '$conf', not one of: $KNOWN_USERS. Set JGREET_USER=$conf if that's really right." ;;
        esac
    else
        u=
        for k in $KNOWN_USERS; do id "$k" >/dev/null 2>&1 && { u=$k; break; }; done
        [ -n "$u" ] || die "no greeter account found (looked for: $KNOWN_USERS). Is greetd installed properly?"
    fi
    id "$u" >/dev/null 2>&1 || die "greeter user '$u' doesn't exist (looked for: $KNOWN_USERS)"
    uid=$(id -u "$u")
    [ "$uid" -ne 0 ] || die "greeter user '$u' is root; refusing (the greeter must be unprivileged)"
    [ "$uid" -lt 1000 ] || die "greeter user '$u' (uid $uid) looks like a normal login account; refusing"
    echo "$u"
}

# --- uninstall --------------------------------------------------------------
if [ -n "$uninstall" ]; then
    [ -e "$PREFIX" ] || die "$PREFIX doesn't exist; nothing to remove"
    [ -e "$MARKER" ] || die "$PREFIX has no install marker; not removing something this script didn't make"
    if [ -r "$GREETD_CONF" ] && grep -q "$PREFIX" "$GREETD_CONF"; then
        die "$GREETD_CONF still starts jojessgreet; switch greetd to another greeter first, or you won't be able to log in"
    fi
    say "removing $PREFIX"
    as_root rm -rf "$PREFIX"
    if [ -n "$purge" ]; then
        say "removing $CACHE (remembered users and sessions)"
        as_root rm -rf "$CACHE"
    fi
    say "kept $ETC (your config); remove it yourself if you want it gone"
    exit 0
fi

# --- checks -----------------------------------------------------------------
have greetd || [ -x /usr/sbin/greetd ] || die "greetd isn't installed (apt install greetd); it's required"

user=$(greeter_user) || exit 1
group=$(id -gn "$user")
say "greeter user: $user (uid $(id -u "$user"), group $group)"

# Which display paths have their programs? (Advice only; TTY needs nothing.)
missing() { m=; for p in "$@"; do have "$p" || m="$m $p"; done; echo "${m# }"; }
x11=$(missing Xorg xinit xrandr i3 alacritty)
wl=$(missing cage alacritty Xwayland)
say "display paths:"
echo "  TTY       ready" >&2
echo "  X11       ${x11:+missing: $x11}${x11:-ready}" >&2
echo "  Wayland   ${wl:+missing: $wl}${wl:-ready}${wl:+}$(have wlr-randr || echo ' (no wlr-randr: cage spans every monitor)')" >&2
echo "  XWayland  same as Wayland" >&2
echo "  (package names: docs/PACKAGES.md)" >&2

# --- build ------------------------------------------------------------------
if [ -n "$build" ] && [ -z "$dry" ]; then
    [ "$(id -u)" -ne 0 ] || die "don't build as root: run ./install.sh as yourself (it uses sudo), or build first and pass --no-build"
    have cargo || die "cargo not found; install Rust with rustup, or pass --no-build"
    say "building release binary"
    (cd "$ROOT" && cargo build --release -q -p jojessgreet -p jgreet-prerender)
fi
for b in "$BIN" "$PRERENDER"; do
    [ -x "$b" ] || [ -n "$dry" ] || die "$b missing; build it first"
done

# The config to deploy: the sample (or --config), plus this host's overrides.
SAMPLE=${config:-$ROOT/sample.config.toml}
case "$SAMPLE" in
    "$ROOT"/*) sample_name=${SAMPLE#"$ROOT"/} ;;
    *) sample_name=$SAMPLE ;;
esac
host=${JGREET_HOST:-$(uname -n)}; host=${host%%.*}
HOSTCONF="$ROOT/hosts/$host.toml"
want=$SAMPLE; want_name=$sample_name
if [ -e "$HOSTCONF" ]; then
    if [ -x "$BIN" ]; then
        merged=$(mktemp "${TMPDIR:-/tmp}/jojessgreet-config.XXXXXX")
        trap 'rm -f "$merged"' EXIT
        "$BIN" --merge "$SAMPLE" "$HOSTCONF" > "$merged" ||
            die "fix hosts/$host.toml first (merging it onto the sample failed)"
        want=$merged; want_name="$sample_name + hosts/$host.toml"
        say "host $host: config is $want_name"
    else
        say "not built yet, so hosts/$host.toml wasn't merged or checked"
    fi
else
    say "host $host: no hosts/$host.toml, config is $sample_name as is"
fi

# The config that will be in effect must be valid, with exactly one
# anim = "login" pane (the greeter would limp on with a default; install
# refuses). No config file at all = built-in defaults, which are fine.
lint=
if [ -n "$update_config" ]; then
    lint=$want
elif [ -e "$ETC/config.toml" ]; then
    lint="$ETC/config.toml"
fi
if [ -n "$lint" ]; then
    if [ -x "$BIN" ]; then
        "$BIN" --lint --config "$lint" >&2 ||
            die "fix $lint first (exactly one pane must have anim = \"login\")"
    else
        say "not built yet, so $lint wasn't checked"
    fi
fi

# --- install ----------------------------------------------------------------
say "installing to $PREFIX"
as_root install -d -m 755 "$PREFIX" "$PREFIX/bin" "$PREFIX/share" "$PREFIX/share/doc"
as_root install -m 755 "$BIN" "$PRERENDER" "$ROOT/contrib/jojessgreet-x11" "$ROOT/contrib/jojessgreet-cage" \
    "$ROOT/contrib/jojessgreet-session" "$PREFIX/bin/"
as_root install -m 755 "$ROOT/contrib/x11-session.sh" "$ROOT/contrib/cage-session.sh" "$PREFIX/share/"
as_root install -m 644 "$ROOT/contrib/i3-greeter.conf" "$ROOT/contrib/alacritty.toml" \
    "$ROOT"/sample*.toml "$PREFIX/share/"
as_root install -m 644 "$ROOT/README.md" "$ROOT/docs/PACKAGES.md" "$ROOT/docs/PANES.md" "$PREFIX/share/doc/"
as_root touch "$MARKER"

say "cache $CACHE (owner $user, 0750)"
as_root install -d -m 750 -o "$user" -g "$group" "$CACHE"

as_root install -d -m 755 "$ETC"
if [ -n "$update_config" ]; then
    if [ -e "$ETC/config.toml" ] && cmp -s "$want" "$ETC/config.toml"; then
        say "$ETC/config.toml already matches $want_name"
    else
        if [ -e "$ETC/config.toml" ]; then
            backup="$ETC/config.toml.bak-$(date +%Y%m%d-%H%M%S)"
            say "backing up $ETC/config.toml -> $backup"
            as_root cp -p "$ETC/config.toml" "$backup"
        fi
        say "staging $want_name as $ETC/config.toml"
        as_root install -m 644 "$want" "$ETC/config.toml"
    fi
elif [ -e "$ETC/config.toml" ]; then
    say "keeping your $ETC/config.toml (--keep-config)"
    if ! grep -q '^[[:space:]]*x_wrapper[[:space:]]*=.*jojessgreet-session' "$ETC/config.toml"; then
        say "note: its x_wrapper doesn't use $PREFIX/bin/jojessgreet-session, so X"
        echo "  sessions won't get DISPLAY etc. in systemd --user / D-Bus (slow GTK" >&2
        echo "  apps, failed xdg-desktop-portal-gtk). Fix: in $ETC/config.toml set" >&2
        echo "    x_wrapper = \"startx $PREFIX/bin/jojessgreet-session\"" >&2
    fi
else
    say "no $ETC/config.toml: built-in defaults apply. Start one with:"
    echo "  sudo install -m 644 $PREFIX/share/sample.config.toml $ETC/config.toml" >&2
fi

# GIF clips: rendered as the greeter user, so the decoder never runs as root
# and only writes into the greeter's own cache.
as_greeter() {
    if [ -n "$dry" ]; then
        printf '  would run as %s:' "$user"; printf ' %s' "$@"; echo
    elif [ "$(id -u)" -eq 0 ]; then
        runuser -u "$user" -- "$@"
    else
        sudo -u "$user" -- "$@"
    fi
}
# Found GIFs, /etc last so it wins a name clash. Each is read here (as you,
# or root) and piped in, so the greeter user needn't read the repo.
gifs=
for gif in "$ROOT"/gif/*.gif "$ETC"/clips/*.gif; do
    [ -f "$gif" ] && gifs="$gifs$gif
"
done
if [ -z "$gifs" ]; then
    say "no GIFs found (looked in $ROOT/gif and $ETC/clips)"
else
    say "GIFs found:"
    printf '%s' "$gifs" | sed 's/^/  /' >&2
    as_root install -d -m 750 -o "$user" -g "$group" "$CACHE/clips"
    printf '%s' "$gifs" | while IFS= read -r gif; do
        name=$(basename "$gif" .gif)
        case "$name" in
            .* | *[!A-Za-z0-9._-]*) say "skipping $gif: name must be letters, digits, . _ -"; continue ;;
        esac
        if [ -n "$dry" ]; then
            echo "  would render $gif -> $CACHE/clips/$name.jgclip (as $user)"
        elif [ ! -r "$gif" ]; then
            say "can't read $gif; skipped"
        else
            as_greeter "$PREFIX/bin/jgreet-prerender" - -o "$CACHE/clips/$name.jgclip" \
                --max "${JGREET_CLIP_MAX:-240}" < "$gif" || say "couldn't render $gif"
        fi
    done
fi

if [ -z "$dry" ]; then
    say "check (config, sessions, commands):"
    "$PREFIX/bin/jojessgreet" --check --config "$ETC/config.toml" >&2 || say "check failed"
fi

# --- greetd -----------------------------------------------------------------
[ -n "$dry" ] && say "dry run: nothing was changed"
cat >&2 <<EOF

install.sh: ${dry:+(after a real run) }To use it, set ONE command in $GREETD_CONF
(not edited by this script; keep user = "$user"):

  [default_session]
  # pick ONE (in order: TTY 16-colour, X11 mirrored, Wayland one monitor, XWayland)
  command = "$PREFIX/bin/jojessgreet"
  command = "$PREFIX/bin/jojessgreet-x11"
  command = "$PREFIX/bin/jojessgreet-cage"
  command = "$PREFIX/bin/jojessgreet-cage --xwayland"

Keep your current command line commented out next to it, so you can switch
back from a TTY if the greeter doesn't come up. Then: sudo systemctl restart greetd

Coming from LightDM/GDM/SDDM? Make greetd the display manager with
  sudo dpkg-reconfigure greetd      (choose "greetd"), then reboot.
See "Switching to greetd" in README.md for going back and recovery.
EOF
if [ -r "$GREETD_CONF" ]; then
    say "current: $(grep -E '^[[:space:]]*command[[:space:]]*=' "$GREETD_CONF" | head -n 1)"
fi

# Last word: which config the greeter will read, and how to update it.
# (sample.config.toml here is never read by the installed greeter.)
echo >&2
if [ -n "$update_config" ]; then
    if [ -n "$dry" ]; then
        say "config: would make $ETC/config.toml $want_name."
    else
        say "config: $ETC/config.toml is now $want_name."
    fi
elif [ -e "$ETC/config.toml" ] && cmp -s "$want" "$ETC/config.toml"; then
    say "config: $ETC/config.toml matches $want_name."
elif [ -e "$ETC/config.toml" ]; then
    say "config: the greeter reads $ETC/config.toml, which DIFFERS from"
    echo "  $want_name. Edits to those don't reach the login screen." >&2
    echo "  To use it there:  ./install.sh${config:+ --config $sample_name}   (without --keep-config; backs up the old one)" >&2
    echo "  To see the difference:    diff $ETC/config.toml $want" >&2
else
    say "config: no $ETC/config.toml, so the greeter uses its BUILT-IN defaults,"
    echo "  not $want_name. To use it:  ./install.sh${config:+ --config $sample_name}   (without --keep-config)" >&2
fi
