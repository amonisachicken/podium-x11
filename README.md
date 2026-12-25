# Podium X11

<img src="assets/podium-x11-256.png" width="96" align="right" alt="Podium X11 icon">

Podium X11 is a macOS Launchpad-style (pre-Tahoe) application launcher for **X11** desktops, written
in Rust with GTK4. It is the X11-only sibling of the Wayland launcher
[podium](https://github.com/amonisachicken/podium): the two are separate applications with separate
binaries, application ids, desktop entries and configuration directories, so they can be installed
and used side by side without interfering with each other.

![podium-x11 showing the first page of the grid](docs/screenshot.png)

![an open folder](docs/screenshot-folder.png)

![renaming a folder inline](docs/screenshot-rename.png)

> **Status: feature-complete for daily use on X11.** The launcher runs as a managed fullscreen
> overlay with search (including Chinese pinyin), folders, drag and drop, cross-page dragging, a
> GPU-blurred wallpaper, a frosted-glass folder panel, an X11 wallpaper/Plank integration layer and
> a built-in global hotkey.

## Features

- **Launchpad-style grid**: seven columns per page, page dots, smooth spring paging and a live
  search field.
- **Search that understands Chinese**: full pinyin and initials, including heteronym readings, so
  `wyyy`, `wangyiyunyinyue` or `yinyue` find 网易云音乐.
- **Folders**: click a folder to open it, drag icons in or out, and rename the folder inline by
  clicking its title.
- **Drag and drop**: reorder icons, drop onto another icon to create a folder, and drag across pages
  by holding at the screen edge.
- **Keyboard support**: arrows, PageUp/PageDown, Enter, Escape and type-to-search.
- **Real desktop wallpaper**: feh (`~/.fehbg`), nitrogen, Xfce, MATE, GNOME, KDE and i3 layouts are
  discovered and blurred behind the grid, with a frosted-glass folder panel.
- **X11 native**: a managed fullscreen toplevel with `skip-taskbar`/`skip-pager` hints, re-applied
  fullscreen on every show, and an optional built-in `XGrabKey` hotkey (Super+Space by default).
  See [docs/usage.md](docs/usage.md).
- **Plank integration**: *Keep in Dock* writes a `.dockitem`, and a running Plank picks the icon up
  live.
- **Application menu**: Open, Show in Files, Copy Launch Command, and Keep in Dock.
- **English and Simplified Chinese** UI, following the session locale.
- **Bottom return strip**: a 120 px empty strip at the bottom; click it to return to the desktop.
- **Single instance**: `podium-x11 toggle` shows or hides the running launcher;
  `podium-x11 service` preloads it at login.

## Requirements

- An X11 session (`XDG_SESSION_TYPE=x11` or just `DISPLAY`).
- GTK 4.14 or newer, and Rust 1.88+ when building from source.
- A compositing manager such as **picom**: the overlay window is RGBA, and without a compositor it
  renders black. `podium-x11 doctor` reports whether one is running.
- Optional: **Plank** for the *Keep in Dock* menu entry.

Podium X11 refuses to start on Wayland; use the Wayland [podium](https://github.com/amonisachicken/podium)
there instead.

## Install

One command, user-local, no sudo:

```sh
curl -fsSL https://raw.githubusercontent.com/amonisachicken/podium-x11/main/install.sh | sh
```

This installs `~/.local/bin/podium-x11`, an application-menu entry, icons, AppStream metadata and an
autostart preload. Pass `--no-autostart` to skip the preload, or `--uninstall` to remove it:

```sh
curl -fsSL https://raw.githubusercontent.com/amonisachicken/podium-x11/main/install.sh | sh -s -- --uninstall
```

Arch-based distributions can install the AUR package `podium-x11` (the Wayland launcher is
`podium-launcher`; both can be installed side by side):

```sh
paru -S podium-x11        # or yay -S podium-x11
```

Or build the local package from [packaging/PKGBUILD](packaging/PKGBUILD):

```sh
cd packaging && makepkg -si
```

See [packaging/README.md](packaging/README.md) for the AUR release flow.

See [docs/install.md](docs/install.md) for the installed file layout and source builds.

## Build from source

Requires GTK4 development files (4.14 or newer) and Rust 1.88+:

```sh
# Arch / CachyOS
sudo pacman -S --needed base-devel gtk4

# Debian / Ubuntu
sudo apt install build-essential libgtk-4-dev

cargo build --release
cargo test
```

The binary is `target/release/podium-x11`.

## Usage

```sh
podium-x11 toggle    # show or hide the launcher (starts it if needed)
podium-x11 service   # preload without showing (for autostart)
podium-x11 quit      # stop the running instance
podium-x11 scan      # list discovered applications
podium-x11 doctor    # print session, paths, compositor, hotkey and dock state
podium-x11 layout    # print resolved pages
```

On X11 the launcher grabs **Super+Space** itself; press it to open, Escape or press it again to
close. Click the empty strip at the bottom to return to the desktop. Change or disable the key under
`[hotkey]` in the settings file; see [docs/hotkey.md](docs/hotkey.md).

After changing a `.desktop` file or an icon image, see [docs/refresh.md](docs/refresh.md) for when a
rescan is enough and when the launcher needs a restart.

## Configuration

Settings live in `$XDG_CONFIG_HOME/podium-x11/settings.toml` (usually
`~/.config/podium-x11/settings.toml`). The file is created on first run with a comment above every
key; every key is optional and out-of-range values are clamped. Restart the launcher after editing.

```toml
[scroll]
units_per_page = 3000.0   # scroll units per page during a touchpad gesture
snap_threshold = 0.05     # release past this fraction of a page snaps over
flick_velocity = 0.05

[animation]
page_convergence = 0.14   # fraction of the remaining distance per 60 Hz frame
icon_slide_ms = 450       # neighbours sliding to their new cell
folder_zoom_ms = 240      # folder open/close zoom

[edge]
overshoot = 0.03          # give past the first/last page (page fractions)
resistance = 0.08         # resistance while pushing past the edge
bounce_ms = 480           # wheel bounce at the edges

[drag]
move_threshold = 6.0      # below this a press is a click
insert_delay_ms = 150     # stable hover before neighbours make room
edge_flip_ms = 800        # hold time at the edge before flipping a page

[search]
width = 420
height = 40
radius = 16.0

[wallpaper]
blur_radius = 64.0
scrim_alpha = 0.55

[window]
bottom_inset = 120        # empty click-to-return strip at the bottom (logical px)

[hotkey]
enabled = true            # grab a global shortcut (X11)
key = "Super+Space"       # e.g. "Ctrl+Alt+Return"
```

## Documentation

- [X11 overlay, compositor, hotkey, Plank and wallpaper](docs/usage.md)
- [Global hotkey and autostart](docs/hotkey.md)
- [Installation and source builds](docs/install.md)
- [Refreshing applications and icons](docs/refresh.md)
- [Development notes and the X11 pitfalls](docs/devlog.md)
- [Layout file format](docs/layout-format.md)

## Relationship to podium

Podium X11 is derived from the Wayland launcher
[podium](https://github.com/amonisachicken/podium) (same author, same MIT/Apache-2.0 licensing). It is
maintained as its own repository and release: do not expect the two trees to stay in sync. The
Wayland application is installed as `podium-launcher` with the application id `dev.podium.Podium` and
configuration in `~/.config/podium`; Podium X11 uses `podium-x11`, `dev.podium.PodiumX11` and
`~/.config/podium-x11`.
