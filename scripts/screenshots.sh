#!/usr/bin/env bash
# Regenerate the README screenshots in docs/screenshots/.
#
# Builds a throwaway demo store with scripts/demo-store.sh, opens rite-ui on it
# once per shot with its own settings, captures the window and saves it as
# WebP. Your rite store and ~/.config/rite-ui are never touched.
#
# Needs: the niri compositor (window capture), rite, python3, ImageMagick.
# Usage: scripts/screenshots.sh [--debug]
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
OUT=$ROOT/docs/screenshots
PROFILE=release
[[ ${1:-} == --debug ]] && PROFILE=debug
WIDTH=1440
HEIGHT=900
SETTLE=3 # seconds to let the window lay out and load after it appears

for tool in niri rite magick python3; do
    command -v "$tool" >/dev/null || { echo "screenshots: $tool not found" >&2; exit 1; }
done

WORK=$(mktemp -d)
# A fixed, short path, because the sidebar shows it under the app name.
DEMO=/tmp/rite-ui-demo
OWN_DEMO=
APP_PID=
cleanup() {
    [[ -n $APP_PID ]] && kill "$APP_PID" 2>/dev/null || true
    rm -rf "$WORK"
    [[ -n $OWN_DEMO ]] && rm -rf "$DEMO"
    return 0
}
trap cleanup EXIT

echo "building ($PROFILE)…"
if [[ $PROFILE == release ]]; then
    cargo build --release --quiet --manifest-path "$ROOT/Cargo.toml"
else
    cargo build --quiet --manifest-path "$ROOT/Cargo.toml"
fi
BIN=$ROOT/target/$PROFILE/rite-ui

# Build the store last, just before the shots: its claims expire.
echo "making the demo store…"
[[ -e $DEMO ]] && { echo "screenshots: remove $DEMO first" >&2; exit 1; }
OWN_DEMO=1
"$ROOT/scripts/demo-store.sh" "$DEMO" >/dev/null
BASE=$DEMO/config/rite-ui/settings.json

window_id() {
    niri msg -j windows | python3 -c "
import json, sys
pid = int(sys.argv[1])
ids = [w['id'] for w in json.load(sys.stdin) if w.get('pid') == pid]
print(ids[0] if ids else '')" "$APP_PID"
}

# shot NAME SETTINGS_JSON [VAR=value...] [-- rite-ui args...]
# SETTINGS_JSON is merged over the demo store's settings.
shot() {
    local name=$1 settings=$2
    shift 2
    local envs=()
    while [[ $# -gt 0 && $1 != -- ]]; do envs+=("$1"); shift; done
    [[ ${1:-} == -- ]] && shift

    local cfg=$WORK/config-$name
    mkdir -p "$cfg/rite-ui"
    python3 -c "
import json, sys
s = json.load(open(sys.argv[1]))
s.update(json.loads(sys.argv[2]))
json.dump(s, open(sys.argv[3], 'w'), indent=2)" "$BASE" "$settings" "$cfg/rite-ui/settings.json"

    env RITE_DATA_DIR="$DEMO/data" XDG_CONFIG_HOME="$cfg" USER=alex RITE_UI_QUIET=1 \
        ${envs[@]+"${envs[@]}"} "$BIN" "$@" >"$WORK/$name.log" 2>&1 &
    APP_PID=$!

    local id=''
    for _ in $(seq 100); do
        id=$(window_id)
        [[ -n $id ]] && break
        kill -0 "$APP_PID" 2>/dev/null || { cat "$WORK/$name.log" >&2; exit 1; }
        sleep 0.1
    done
    [[ -n $id ]] || { echo "screenshots: no window for $name" >&2; exit 1; }

    # Float the window so it gets the same size on any monitor and layout.
    if ! niri msg -j windows | python3 -c "
import json, sys
sys.exit(0 if any(w['id'] == int(sys.argv[1]) and w.get('is_floating') for w in json.load(sys.stdin)) else 1)" "$id"; then
        niri msg action toggle-window-floating --id "$id"
    fi
    niri msg action set-window-width --id "$id" "$WIDTH"
    niri msg action set-window-height --id "$id" "$HEIGHT"
    sleep "$SETTLE"

    niri msg action screenshot-window --id "$id" --show-pointer false --path "$WORK/$name.png" >/dev/null
    for _ in $(seq 50); do [[ -s $WORK/$name.png ]] && break; sleep 0.1; done
    kill "$APP_PID" 2>/dev/null || true
    wait "$APP_PID" 2>/dev/null || true
    APP_PID=

    mkdir -p "$OUT"
    magick "$WORK/$name.png" -quality 90 -define webp:method=6 "$OUT/$name.webp"
    echo "  $OUT/$name.webp ($(du -h "$OUT/$name.webp" | cut -f1))"
}

echo "capturing…"
shot main '{"channel": "backend", "show_panel": true}' -- --dark
shot light '{"channel": "general", "show_panel": true}' RITE_UI_OPEN=search:limiter -- --light
shot agent '{"channel": "backend", "show_panel": true}' RITE_UI_OPEN=agent:atlas-lead/1/amber-fox -- --dark
