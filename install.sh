#!/bin/sh
# Install Podium X11 from a GitHub release, user-local and without sudo.
#
#   curl -fsSL https://raw.githubusercontent.com/amonisachicken/podium-x11/main/install.sh | sh
#
# Options:
#   --no-autostart   do not preload Podium X11 at login
#   --uninstall      remove the user-local installation
#   --help
#
# Podium X11 is a separate application from the Wayland `podium`: it uses its
# own binary (`podium-x11`), application id, desktop entry and config directory
# (`~/.config/podium-x11`), so both can be installed side by side.
set -eu

REPO="amonisachicken/podium-x11"
ASSET="podium-x11-x86_64-linux.tar.gz"
RELEASE_BASE="${PODIUM_X11_RELEASE_BASE:-https://github.com/$REPO/releases/latest/download}"
BIN_DIR="${XDG_BIN_HOME:-$HOME/.local/bin}"
DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
CONFIG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
APPS="$DATA_HOME/applications"
ICONS="$DATA_HOME/icons/hicolor"
METAINFO="$DATA_HOME/metainfo"
AUTOSTART="$CONFIG_HOME/autostart"
DESKTOP="$APPS/dev.podium.PodiumX11.desktop"
AUTOSTART_FILE="$AUTOSTART/dev.podium.PodiumX11.desktop"
METAINFO_FILE="$METAINFO/dev.podium.PodiumX11.metainfo.xml"

no_autostart=0
uninstall=0

usage() {
    cat <<'USAGE'
Install Podium X11 (user-local, no sudo).

Usage:
  install.sh [--no-autostart]
  install.sh --uninstall
  install.sh --help

The default install creates:
  ~/.local/bin/podium-x11
  ~/.local/share/applications/dev.podium.PodiumX11.desktop
  ~/.local/share/icons/hicolor/*/apps/dev.podium.PodiumX11.*
  ~/.local/share/metainfo/dev.podium.PodiumX11.metainfo.xml
  ~/.config/autostart/dev.podium.PodiumX11.desktop   (preloads the launcher)

Set PODIUM_X11_RELEASE_BASE to test against another release URL.
USAGE
}

fail() {
    printf 'install.sh: %s\n' "$*" >&2
    exit 1
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --no-autostart) no_autostart=1 ;;
        --uninstall) uninstall=1 ;;
        --help|-h) usage; exit 0 ;;
        *) fail "unknown option: $1 (try --help)" ;;
    esac
    shift
done

quit_running() {
    if [ -x "$BIN_DIR/podium-x11" ]; then
        "$BIN_DIR/podium-x11" quit >/dev/null 2>&1 || true
    fi
}

remove_files() {
    rm -f "$BIN_DIR/podium-x11" "$DESKTOP" "$AUTOSTART_FILE" "$METAINFO_FILE"
    for size in 32 64 128 256 512; do
        rm -f "$ICONS/${size}x${size}/apps/dev.podium.PodiumX11.png"
    done
    rm -f "$ICONS/scalable/apps/dev.podium.PodiumX11.svg"
}

refresh_caches() {
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -f -t "$ICONS" >/dev/null 2>&1 || true
    fi
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$APPS" >/dev/null 2>&1 || true
    fi
}

if [ "$uninstall" -eq 1 ]; then
    quit_running
    remove_files
    refresh_caches
    printf 'Podium X11 removed from %s.\n' "$HOME"
    exit 0
fi

case "$(uname -s)" in
    Linux) ;;
    *) fail "Podium X11 only supports Linux (X11)" ;;
esac

case "$(uname -m)" in
    x86_64|amd64) ;;
    *) fail "no prebuilt binary for $(uname -m); build from source instead" ;;
esac

command -v curl >/dev/null 2>&1 || fail "curl is required"
command -v tar >/dev/null 2>&1 || fail "tar is required"
command -v sha256sum >/dev/null 2>&1 || fail "sha256sum is required"

tmp="$(mktemp -d "${TMPDIR:-/tmp}/podium-x11.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT INT TERM HUP

printf 'Downloading Podium X11 from %s\n' "$RELEASE_BASE"
curl -fsSL --retry 3 -o "$tmp/$ASSET" "$RELEASE_BASE/$ASSET"
curl -fsSL --retry 3 -o "$tmp/$ASSET.sha256" "$RELEASE_BASE/$ASSET.sha256"
(cd "$tmp" && sha256sum -c --status "$ASSET.sha256") || fail "checksum verification failed"
tar -xzf "$tmp/$ASSET" -C "$tmp"
[ -x "$tmp/podium-x11" ] || fail "the release archive does not contain podium-x11"

quit_running
mkdir -p "$BIN_DIR" "$APPS" "$ICONS" "$METAINFO" "$AUTOSTART"
install -m 755 "$tmp/podium-x11" "$BIN_DIR/podium-x11"

if [ -d "$tmp/hicolor" ]; then
    cp -R "$tmp/hicolor/." "$ICONS/"
fi
if [ -f "$tmp/dev.podium.PodiumX11.metainfo.xml" ]; then
    install -m 644 "$tmp/dev.podium.PodiumX11.metainfo.xml" "$METAINFO_FILE"
fi

cat > "$DESKTOP" <<DESKTOP_ENTRY
[Desktop Entry]
Type=Application
Version=1.0
Name=Podium X11
Name[zh_CN]=Podium X11 启动台
GenericName=Application Launcher
GenericName[zh_CN]=应用启动台
Comment=Launchpad-style application launcher for X11
Comment[zh_CN]=X11 下的 Launchpad 风格应用启动台
Exec="$BIN_DIR/podium-x11" toggle
Icon=dev.podium.PodiumX11
Terminal=false
Categories=Utility;GTK;
Keywords=launcher;launchpad;apps;applications;启动台;应用;
StartupNotify=false
DESKTOP_ENTRY
chmod 644 "$DESKTOP"

if [ "$no_autostart" -eq 1 ]; then
    rm -f "$AUTOSTART_FILE"
else
    cat > "$AUTOSTART_FILE" <<AUTOSTART_ENTRY
[Desktop Entry]
Type=Application
Name=Podium X11 service
Name[zh_CN]=Podium X11 后台服务
Comment=Preload the Podium X11 launcher at login
Comment[zh_CN]=登录时预加载 Podium X11 启动台
Exec="$BIN_DIR/podium-x11" service
Icon=dev.podium.PodiumX11
Terminal=false
NoDisplay=true
X-GNOME-Autostart-enabled=true
X-GNOME-Autostart-Delay=2
AUTOSTART_ENTRY
    chmod 644 "$AUTOSTART_FILE"
fi

refresh_caches

printf '\nPodium X11 installed:\n'
printf '  launcher: %s\n' "$BIN_DIR/podium-x11"
printf '  desktop:  %s\n' "$DESKTOP"
if [ "$no_autostart" -eq 1 ]; then
    printf '  autostart: disabled\n'
else
    printf '  autostart: %s\n' "$AUTOSTART_FILE"
fi
printf '\nOpen "Podium X11" from the application menu, or run:\n'
printf '  %s toggle\n' "$BIN_DIR/podium-x11"
printf 'On an X11 session podium-x11 grabs Super+Space itself (see docs/hotkey.md).\n'
printf 'It needs a compositor such as picom for the transparent overlay.\n'
