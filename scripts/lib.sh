# Shared bits for the scripts/test*.sh launchers. Source, don't run.
#
# All tests run the greeter in --mock mode (no greetd, password "mock") with a
# throwaway config whose cache lives in /tmp. Environment knobs:
#   JGREET_VT       VT to use for openvt-based tests (each script has a default)
#   JGREET_PROFILE  override the colour profile: auto | truecolor | 256 | console
#                   (unset: whatever the config says)
#   JGREET_NOBUILD  set to skip `cargo build --release`
#   JGREET_CLIP_MAX clip size for ./gif renders (default 240)
#   JGREET_SAMPLE   config to base the test on (default sample.config.toml)
#
# `--config FILE` on any test script's command line means JGREET_SAMPLE=FILE:
# the test still gets a /tmp copy with its own readable cache (the real
# /var/cache/jojessgreet is readable only by the greeter user, so pointing
# the greeter straight at an installed-style config would lose its GIFs).

set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
BIN="$ROOT/target/release/jojessgreet"

die() { echo "${0##*/}: $*" >&2; exit 1; }
say() { echo "${0##*/}: $*" >&2; }

# Pull --config FILE / --config=FILE out of the script's arguments (this file
# is sourced, so `set --` rewrites the caller's "$@").
n=$#
while [ "$n" -gt 0 ]; do
    a=$1; shift; n=$((n - 1))
    case "$a" in
        --config)
            [ "$n" -gt 0 ] || { echo "${0##*/}: --config needs a FILE" >&2; exit 2; }
            JGREET_SAMPLE=$1; shift; n=$((n - 1)) ;;
        --config=*) JGREET_SAMPLE=${a#--config=} ;;
        *) set -- "$@" "$a" ;;
    esac
done
unset n a

[ "$(id -u)" -ne 0 ] || die "run as yourself, not root (it calls sudo when it needs to)"

build() {
    [ -n "${JGREET_NOBUILD:-}" ] && [ -x "$BIN" ] && return
    say "building release binary"
    (cd "$ROOT" && cargo build --release -q -p jojessgreet -p jgreet-prerender)
}

# make_config NAME: writes /tmp/jgreet-NAME.toml from sample.config.toml (or
# $JGREET_SAMPLE / --config, e.g. sample.stack.toml) with
# its cache in /tmp/jgreet-cache-NAME, renders ./gif/*.gif into that cache's
# clips/ (like install.sh does for the real cache, which only the greeter
# user can read), and prints the config path.
make_config() {
    cfg="/tmp/jgreet-$1.toml"
    src=${JGREET_SAMPLE:-sample.config.toml}
    [ -f "$src" ] || src="$ROOT/$src"   # relative to here, else to the repo
    [ -f "$src" ] || die "no such config: ${JGREET_SAMPLE:-sample.config.toml}"
    sed -e "s|^cache_dir = .*|cache_dir = \"/tmp/jgreet-cache-$1\"|" \
        ${JGREET_PROFILE:+-e "s|^profile = .*|profile = \"$JGREET_PROFILE\"|"} \
        "$src" > "$cfg"
    render_clips "/tmp/jgreet-cache-$1/clips"
    echo "$cfg"
}

# render_clips DIR: ./gif/<name>.gif -> DIR/<name>.jgclip, skipping clips
# that are already newer than their GIF.
render_clips() {
    for gif in "$ROOT"/gif/*.gif; do
        [ -f "$gif" ] || continue
        mkdir -p "$1"
        clip="$1/$(basename "$gif" .gif).jgclip"
        [ "$clip" -nt "$gif" ] && continue
        "$ROOT/target/release/jgreet-prerender" "$gif" -o "$clip" --max "${JGREET_CLIP_MAX:-240}" >&2 ||
            say "couldn't render $gif (its pane will be skipped)"
    done
}

# Current VT number, so we can switch back afterwards.
current_vt() { v=$(cat /sys/class/tty/tty0/active 2>/dev/null); v=${v#tty}; echo "${v:-7}"; }

# run_on_vt VT CMD...: run CMD on VT (switching to it), wait, switch back.
run_on_vt() {
    vt=$1; shift
    back=$(current_vt)
    say "switching to VT $vt (Ctrl-C in the greeter, or log in with 'mock', to come back)"
    rc=0
    sudo openvt -c "$vt" -s -w -- "$@" || rc=$?
    sudo chvt "$back"
    if [ "$rc" -ne 0 ]; then
        say "openvt failed (exit $rc). If VT $vt is busy, log out there or set JGREET_VT=<n>."
    fi
    return "$rc"
}

# show_log FILE: print where the log is and its last lines.
show_log() {
    [ -s "$1" ] || { say "no log output in $1"; return; }
    say "log: $1 (last lines below)"
    tail -n 15 "$1" >&2
}
