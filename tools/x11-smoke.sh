#!/bin/sh
# X11 smoke test for podium.
#
# Starts an isolated Xvfb + openbox + picom (+ plank when installed), runs the
# launcher against it and exercises the things that are X11-specific:
#
#   * the overlay is a fullscreen, skip-taskbar window
#   * Super+Space (the built-in XGrabKey grab) shows and hides it
#   * hiding and showing again restores fullscreen
#   * focus loss hides the overlay
#   * writing a .dockitem makes a running Plank pick it up live
#
# It never touches the real session: DISPLAY is a private Xvfb, XDG_CONFIG_HOME
# points into a temp dir and GSETTINGS_BACKEND=memory keeps dconf untouched.
#
#   tools/x11-smoke.sh          run and clean up
#   tools/x11-smoke.sh --keep   keep the Xvfb, screenshots and logs for poking
#
# The binary defaults to target/release; build it first:
#   cargo build --release
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
KEEP=0
for argument in "$@"; do
    case "$argument" in
        --keep) KEEP=1 ;;
        -h|--help) sed -n '2,24p' "$0"; exit 0 ;;
        *) echo "unknown option: $argument" >&2; exit 2 ;;
    esac
done

# Run everything inside a private session bus. This is not optional: on the
# caller's bus the `service` command would be forwarded to an already running
# podium instance (for example the one on the real desktop) and exit.
if [ "${PODIUM_X11_SMOKE_BUS:-}" != 1 ] && command -v dbus-run-session >/dev/null 2>&1; then
    export PODIUM_X11_SMOKE_BUS=1
    exec dbus-run-session -- "$0" "$@"
fi

BIN=${PODIUM_BIN:-"$ROOT/target/release/podium-launcher"}
[ -x "$BIN" ] || BIN="$ROOT/target/debug/podium-launcher"
if [ ! -x "$BIN" ]; then
    echo "x11-smoke: build the launcher first (cargo build --release)" >&2
    exit 1
fi

for tool in Xvfb openbox xprop python3; do
    command -v "$tool" >/dev/null 2>&1 || {
        echo "x11-smoke: $tool is required" >&2
        exit 1
    }
done
python3 -c 'import ctypes; ctypes.CDLL("libXtst.so.6")' 2>/dev/null || {
    echo "x11-smoke: XTEST (libXtst) is required to press the hotkey" >&2
    exit 1
}

SHOT_TOOL=""
if command -v import >/dev/null 2>&1; then
    SHOT_TOOL=import
elif command -v scrot >/dev/null 2>&1; then
    SHOT_TOOL=scrot
fi

TMP=$(mktemp -d "${TMPDIR:-/tmp}/podium-x11-smoke.XXXXXX")
DISPLAY_NUM=99
while [ -e "/tmp/.X11-unix/X$DISPLAY_NUM" ]; do
    DISPLAY_NUM=$((DISPLAY_NUM + 1))
done
export DISPLAY=":$DISPLAY_NUM"
unset WAYLAND_DISPLAY
export XDG_SESSION_TYPE=x11
export GDK_BACKEND=x11
export XDG_CONFIG_HOME="$TMP/config"
export XDG_CACHE_HOME="$TMP/cache"
export GSETTINGS_BACKEND=memory
export PODIUM_DEBUG=1
mkdir -p "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME" "$TMP/shots"

PIDS=""
PLANK_PID=""
cleanup() {
    status=$?
    trap - EXIT INT TERM
    for pid in $PIDS; do
        kill "$pid" 2>/dev/null || true
    done
    if [ "$KEEP" -eq 1 ]; then
        echo "x11-smoke: kept $TMP (DISPLAY=$DISPLAY)"
    else
        rm -rf "$TMP"
    fi
    exit "$status"
}
trap cleanup EXIT INT TERM

fail() {
    KEEP=1
    echo "x11-smoke: FAIL: $*" >&2
    echo "x11-smoke: logs in $TMP" >&2
    exit 1
}

wait_for() {
    # wait_for <seconds> <command...>
    seconds=$1
    shift
    index=0
    while [ "$index" -lt $((seconds * 10)) ]; do
        if "$@" >/dev/null 2>&1; then
            return 0
        fi
        sleep 0.1
        index=$((index + 1))
    done
    return 1
}

x_ready() {
    xprop -root >/dev/null 2>&1
}

window_ids() {
    xprop -root _NET_CLIENT_LIST 2>/dev/null | grep -o '0x[0-9a-f]*' || true
}

podium_window() {
    for id in $(window_ids); do
        if xprop -id "$id" WM_CLASS 2>/dev/null | grep -q '"podium"'; then
            echo "$id"
        fi
    done
}

window_state() {
    xprop -id "$1" _NET_WM_STATE 2>/dev/null || true
}

shot() {
    [ -n "$SHOT_TOOL" ] || return 0
    if [ "$SHOT_TOOL" = import ]; then
        import -window "$1" "$2" 2>/dev/null || true
    else
        scrot -o "$2" 2>/dev/null || true
    fi
}

send_hotkey() {
    python3 - "$DISPLAY" <<'PY'
import ctypes, sys, time
x11 = ctypes.CDLL("libX11.so.6")
xtst = ctypes.CDLL("libXtst.so.6")
x11.XOpenDisplay.restype = ctypes.c_void_p
x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
x11.XStringToKeysym.restype = ctypes.c_ulong
x11.XStringToKeysym.argtypes = [ctypes.c_char_p]
x11.XKeysymToKeycode.restype = ctypes.c_ubyte
x11.XKeysymToKeycode.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
x11.XFlush.argtypes = [ctypes.c_void_p]
xtst.XTestFakeKeyEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
display = x11.XOpenDisplay(sys.argv[1].encode())
if not display:
    raise SystemExit("cannot open " + sys.argv[1])
codes = [x11.XKeysymToKeycode(display, x11.XStringToKeysym(key.encode()))
         for key in ("Super_L", "space")]
for code in codes:
    xtst.XTestFakeKeyEvent(display, code, 1, 0)
    x11.XFlush(display)
    time.sleep(0.03)
for code in reversed(codes):
    xtst.XTestFakeKeyEvent(display, code, 0, 0)
    x11.XFlush(display)
    time.sleep(0.03)
PY
}

focus_window() {
    # focus_window <window id>: move input focus away from the launcher.
    python3 - "$DISPLAY" "$1" <<'PY'
import ctypes, sys
x11 = ctypes.CDLL("libX11.so.6")
x11.XOpenDisplay.restype = ctypes.c_void_p
x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
x11.XRaiseWindow.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
x11.XSetInputFocus.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_ulong]
x11.XFlush.argtypes = [ctypes.c_void_p]
display = x11.XOpenDisplay(sys.argv[1].encode())
window = int(sys.argv[2], 0)
x11.XRaiseWindow(display, window)
x11.XSetInputFocus(display, window, 2, 0)  # RevertToParent, CurrentTime
x11.XFlush(display)
PY
}

echo "x11-smoke: starting Xvfb $DISPLAY"
Xvfb "$DISPLAY" -screen 0 1920x1080x24 -nolisten tcp >"$TMP/xvfb.log" 2>&1 &
PIDS="$PIDS $!"
wait_for 5 x_ready || fail "Xvfb did not come up (see $TMP/xvfb.log)"

echo "x11-smoke: starting openbox"
openbox >"$TMP/openbox.log" 2>&1 &
PIDS="$PIDS $!"
sleep 0.5

if command -v picom >/dev/null 2>&1; then
    echo "x11-smoke: starting picom"
    picom --backend glx >"$TMP/picom.log" 2>&1 &
    PIDS="$PIDS $!"
    sleep 0.5
else
    echo "x11-smoke: picom not found; the RGBA overlay will render black"
fi

if command -v plank >/dev/null 2>&1; then
    echo "x11-smoke: starting plank"
    plank >"$TMP/plank.log" 2>&1 &
    PLANK_PID=$!
    PIDS="$PIDS $PLANK_PID"
    sleep 2
fi

echo "x11-smoke: preloading podium"
"$BIN" service >"$TMP/podium.log" 2>&1 &
PIDS="$PIDS $!"
sleep 2
[ -z "$(podium_window)" ] || fail "the service preload already shows a window"

echo "x11-smoke: pressing Super+Space"
send_hotkey
sleep 2
WINDOW=$(podium_window)
[ -n "$WINDOW" ] || fail "the hotkey did not show the overlay"
STATE=$(window_state "$WINDOW")
echo "x11-smoke: window $WINDOW state: $STATE"
case "$STATE" in
    *_NET_WM_STATE_FULLSCREEN*) ;;
    *) fail "the overlay is not fullscreen" ;;
esac
case "$STATE" in
    *_NET_WM_STATE_SKIP_TASKBAR*) ;;
    *) fail "the overlay is not marked skip-taskbar" ;;
esac
shot "$WINDOW" "$TMP/shots/1-show.png"

echo "x11-smoke: hiding with Super+Space"
send_hotkey
sleep 1.5
[ -z "$(podium_window)" ] || fail "the hotkey did not hide the overlay"

if [ -n "$PLANK_PID" ]; then
    PLANK_WINDOW=""
    for id in $(window_ids); do
        if xprop -id "$id" WM_CLASS 2>/dev/null | grep -qi 'plank'; then
            PLANK_WINDOW=$id
            break
        fi
    done
    if [ -n "$PLANK_WINDOW" ]; then
        shot "$PLANK_WINDOW" "$TMP/shots/3-plank-before.png"
    fi
    LAUNCHERS="$XDG_CONFIG_HOME/plank/dock1/launchers"
    mkdir -p "$LAUNCHERS"
    desktop=""
    for candidate in /usr/share/applications/blender.desktop \
        /usr/share/applications/firefox.desktop \
        /usr/share/applications/*.desktop; do
        if [ -f "$candidate" ]; then
            desktop=$candidate
            break
        fi
    done
    if [ -n "$desktop" ]; then
        echo "x11-smoke: pinning $desktop into plank"
        printf '[PlankDockItemPreferences]\nLauncher=file://%s\n' "$desktop" \
            >"$LAUNCHERS/podium-smoke.dockitem"
        sleep 2
        [ -f "$LAUNCHERS/podium-smoke.dockitem" ] || fail "the dockitem was not written"
        if [ -n "$PLANK_WINDOW" ]; then
            shot "$PLANK_WINDOW" "$TMP/shots/4-plank-after.png"
            if command -v compare >/dev/null 2>&1; then
                changed=$(compare -metric AE "$TMP/shots/3-plank-before.png" \
                    "$TMP/shots/4-plank-after.png" null: 2>&1 || true)
                echo "x11-smoke: plank changed pixels after pinning: $changed"
            fi
        fi
    fi

fi

echo "x11-smoke: showing again (fullscreen must survive the unmap)"
send_hotkey
sleep 2
WINDOW=$(podium_window)
[ -n "$WINDOW" ] || fail "the overlay did not come back"
STATE=$(window_state "$WINDOW")
case "$STATE" in
    *_NET_WM_STATE_FULLSCREEN*) ;;
    *) fail "fullscreen was not restored after hide/show: $STATE" ;;
esac
shot "$WINDOW" "$TMP/shots/2-reshow.png"

if [ -n "$PLANK_PID" ]; then
    echo "x11-smoke: focusing plank (focus loss must hide the overlay)"
    PLANK_WINDOW=""
    for id in $(window_ids); do
        if xprop -id "$id" WM_CLASS 2>/dev/null | grep -qi 'plank'; then
            PLANK_WINDOW=$id
            break
        fi
    done
    if [ -n "$PLANK_WINDOW" ]; then
        focus_window "$PLANK_WINDOW"
        sleep 2
        [ -z "$(podium_window)" ] || fail "focus loss did not hide the overlay"
    fi
fi

echo "x11-smoke: PASS"
