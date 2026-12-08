# Development log

Implementation notes, design decisions, debug aids and the roadmap for Podium.
User-facing documentation lives in the [README](../README.md); platform research and the
architecture rationale live in [tech-route.md](tech-route.md).

## Implementation notes

### Application discovery and parsing

- Scans `$XDG_DATA_HOME/applications`, every `$XDG_DATA_DIRS` entry, and the Flatpak/Snap export
  directories, with correct desktop-id precedence (`kde/foo.desktop` becomes `kde4-foo.desktop`,
  first root wins).
- Parses localized `Name[zh_CN]` values, escapes, list values, `Exec` field codes, and the filters
  that matter in practice (`Type`, `Hidden`, `NoDisplay`, `TryExec`, optional `OnlyShowIn`/
  `NotShowIn`).
- The layout is an `app | folder | empty` slot list with one level of folders. Pagination is derived
  (7x5 classic grid, scaled down on small displays). Reconciliation never drops the position of an
  uninstalled app and never reorders the user's arrangement.
- Persistence goes to `$XDG_CONFIG_HOME/podium/layout.json` with atomic writes and schema
  versioning. Every layout edit is saved immediately.

### Search

Search scores exact / prefix / word prefix / acronym / subsequence / substring matches and
multi-word queries. Chinese names also match through full pinyin and initials, including heteronym
readings (乐 → le/yue), so `wyyy`, `wangyiyunyinyue` or `yinyue` find 网易云音乐. Direct name matches
rank above transliterations.

### Session and overlay

- Detects niri, Hyprland, Sway, KDE, GNOME and other Wayland sessions.
- Uses `zwlr_layer_shell_v1` when available: decorationless window anchored to every edge on the
  overlay layer with exclusive keyboard focus. GNOME/Pantheon fall back to a fullscreen toplevel.
- Escape, the compositor close button and launching an app hide the overlay. On layer-shell it also
  hides when it loses focus; the fullscreen fallback stays open because the focus hand-off is
  unreliable there.
- Single instance is provided by `GtkApplication`: `podium-launcher toggle` toggles the running
  instance, `podium-launcher service` preloads the window without showing it, and
  `podium-launcher quit` stops it. There are no pid files.

### Wallpaper

Finds the session wallpaper in this order: `PODIUM_WALLPAPER`, GNOME/Pantheon gsettings, KDE's
appletsrc, then sway/i3 `bg`. It is blurred once into a texture with a `GskBlurNode` (GPU: Vulkan or
NGL) and drawn cover-cropped under a dark scrim, fading in on show. The texture is rebuilt when the
wallpaper file or the window size changes; with no wallpaper the launcher keeps its dark backdrop.
The blur overscans the image before rendering the window viewport so the edges stay opaque instead
of sampling transparent pixels.

### Grid and gestures

- A custom `GtkWidget` paints icons and labels with Gsk render nodes (cached per icon and size).
- Touchpad scrolling follows the fingers so the transition between pages is visible, then snaps at
  15% of a page (or on a flick); a mouse wheel moves one notch per page.
- Swiping past the first or last page gives a small resisted overshoot so the ends feel like they
  cannot move further.
- Page changes use LaunchNext's exponential decay (14% per 60 Hz frame, ~0.9 s from half a page).
  Page dots below the grid are clickable for jumping straight to a page.
- While dragging, holding the pointer at the window edge for 0.8 s flips a page so an icon can be
  moved across pages.
- Only the visible page is rasterized at rest; the off-screen neighbour is drawn only during page
  animations. This cut the first frame from 66 to 33 icons and the cold start from ~240 ms to
  ~180 ms on the reference machine.

### Menus, dock and return strip

- Right-clicking an application (also in search results) opens **Open**, **Show in Files**,
  **Copy Launch Command**, and **Keep in Dock** when the Pantheon dock is available. Folder menus
  offer open, rename and dissolve.
- Keep in Dock calls the dock's `io.elementary.dock.items.AddLauncher` D-Bus method, which adds the
  icon live and lets the dock persist its own `launchers` list. Writing that GSettings key directly
  is only a fallback for when the dock is not running, because the dock reads it at startup and
  never watches it. Unpinning from Podium is intentionally left out.
- The bottom 120 px (configurable via `[window] bottom_inset`) is an empty strip with a
  capture-phase click handler that hides the launcher.

### Search field, i18n and inline rename

- The search field is Gsk-drawn translucent chrome with a stroked magnifier and a transparent
  `GtkEntry` on top, so it looks like macOS 11–15 Launchpad instead of a themed GTK entry. Its
  styling sits in a display provider above user-theme priority, which also removes the accent focus
  ring that themes like WhiteSur draw.
- The UI follows the session locale and ships English and Simplified Chinese. `PODIUM_LANG=en|zh`
  overrides it. Menus, the inline folder rename and the default folder name are localized.
- Clicking a folder title, or choosing Rename from its context menu, opens the inline editor at the
  title line. Enter or a click outside commits; Escape cancels.

### Keyboard and drag and drop

- Arrows move the selection and flip pages at the edges; PageUp/PageDown flip pages; Enter launches;
  Escape clears the search, then closes an open folder, then hides. Typing goes straight to the
  search field. Clicking empty space closes the launcher; releasing a drag never launches the
  dragged icon.
- Pick up an icon and the other tiles make room. Drop anywhere on another icon's tile to merge both
  into a folder (the tile stays put so it cannot dodge the pointer), drop onto a folder to add to
  it, or drop in the gaps between tiles to reorder (the insertion preview appears after 150 ms of
  rest). Displaced neighbours slide with LaunchNext's 0.45 s cubic-bezier motion.
- A folder tile previews up to four applications. Its panel has a 5x3 grid, page dots and keyboard
  navigation. Dissolving returns its applications to the grid; a folder that loses its last
  application disappears. Dragging an application past the panel closes the folder and keeps it
  under the pointer, so it can be reordered or merged at the top level without letting go.

## Architecture

```
crates/
  podium-core/      pure Rust: XDG paths, desktop entries, exec parsing, scanner,
                    layout model, reconcile/resolve, persistence, search
  podium-platform/  session and compositor detection (Wayland and X11)
  podium-ui/        GTK4 grid, backdrop, search, menus
  podium/           CLI and binary
docs/
  devlog.md                this file
  tech-route.md            platform constraints and chosen architecture
  layout-format.md         why the layout is a flat JSON list
  hotkey.md                binding a key and starting Podium at login
  refresh.md               refreshing apps and icons after desktop/theme changes
```

The UI depends on the core, never the other way around. `podium-core` has no GTK dependency and its
test suite runs headless.

## Design decisions

- **Wayland first, X11 as a first-class second target.** On compositors without
  `zwlr_layer_shell_v1` (GNOME, Pantheon) Podium falls back to a plain fullscreen toplevel; on X11 it
  uses a managed fullscreen toplevel with skip-taskbar hints (see [x11.md](x11.md)). A Wayland
  session stays Wayland-native; an X11 session gets the X11 client.
- **The wallpaper is drawn, not captured.** A launcher cannot read the desktop on Wayland; a cached,
  blurred wallpaper plus a scrim is visually equivalent to Launchpad and works everywhere.
- **Only the desktop id is persisted.** Names, icons and commands are re-read on every scan, so an
  application update never needs a migration.
- **Missing applications keep their slot.** Removing them would silently destroy the user's
  arrangement; they render as greyed-out placeholders instead.
- **The bottom strip is a UI affordance, not a panel measurement.** Wayland does not expose a
  reliable workarea/panel geometry; the fixed 120 px (configurable) is a click-to-return area, not a
  claim about the desktop's panels.

## Debug aids

| Variable | Effect |
|---|---|
| `PODIUM_LANG=zh` / `PODIUM_LANG=en` | force the UI language instead of following the locale |
| `PODIUM_DEBUG=1` | print overlay mode, GSK renderer, wallpaper path, grid size, page changes and startup timings (scan → window → first frame) |
| `PODIUM_FPS=1` | draw a live FPS / frame-time overlay in the top-right corner |
| `PODIUM_WALLPAPER=/path.jpg` | use this image instead of the detected wallpaper |
| `PODIUM_NO_AUTO_HIDE=1` | keep the overlay open when it loses focus (test environments) |
| `PODIUM_SCREENSHOT=/tmp/podium.png` | render the window to a PNG after showing and exit |
| `PODIUM_OPEN_FOLDER=<index>` | open the folder at that top-level index on startup (visual checks) |

For development, run commands through cargo:

```sh
cargo run -p podium -- toggle
cargo run -p podium -- service
cargo run -p podium -- scan --verbose
cargo run -p podium -- doctor
```

If an old instance is already running, `cargo run` toggles that instance instead of starting a
fresh one; run `pkill -x podium-launcher` (and `pkill -x podium` for the old symlink) after a rebuild
to be sure you are looking at fresh code.

## Roadmap

1. ~~Layer-shell overlay + `podium-launcher toggle` + single instance~~ (done; `GlobalShortcuts`
   portal registration still pending, compositor keybinds work today).
2. ~~Custom paged grid widget (Gsk render nodes, spring page snapping, search)~~ (done).
3. ~~Folders and drag & drop~~ (done, including rename/delete, in-folder reordering, dragging out and
   cross-page drag in the main grid).
4. ~~Wallpaper blur + folder glass backdrop~~ (done: GPU `GskBlurNode` for the wallpaper, the same
   texture behind a rounded clip for the folder panel).
5. ~~Settings file~~ (done: `settings.toml` with every tuned constant and readable comments).
6. ~~Pinyin search~~ (done), ~~application menu + Chinese i18n~~ (done), ~~GitHub release + curl
   installer~~ (done), ~~Pantheon dock experiment~~ (archived in
   [archive/pantheon-dock.md](archive/pantheon-dock.md)).
7. Multi-monitor support (deferred), AUR registration (paused), Flatpak and deb/rpm packaging.
8. ~~X11 support (openbox + picom + Plank)~~ (done; see below and [x11.md](x11.md)).

## X11 port (2026-12)

同一个二进制现在也支持 X11。平台差异全部收在 `podium-platform` 的会话探测、`podium-ui` 的
`x11`/`hotkey`/`plank` 三个模块和一条 `OverlayMode::X11` 分支里；`podium-core`、网格渲染、动画、
拖拽、搜索、i18n 都没有改动。

实测（Xvfb 1920x1080 + openbox + picom + plank，llvmpipe）踩到并修掉的问题：

- **全屏状态会在 hide 后丢失**：窗口被 unmap 时 openbox 会把 `_NET_WM_STATE_FULLSCREEN` 去掉，
  第二次 `toggle` 会退回 `default_width/height`。修法是每次 show 后补一次 `fullscreen()`，并在
  realize 时设置 `skip-taskbar`/`skip-pager`（`gdk4_x11` 的 `X11Surface` 直接提供）。
- **热键不能按“处理时间”去重**：线程被调度延迟时，排队的两枚按键会在同一瞬间被处理，用
  `Instant::now()` 会把第二枚误判成 auto-repeat。改用 X 服务器事件时间戳（`KeyPressEvent.time`，
  毫秒、会回绕）做 150ms 重复判定 + 300ms 去抖；同时只跟踪 press，不依赖 release，松开事件丢失
  也不会把热键卡死。
- **暖启动会卡住主循环**：隐藏后逐页预渲染，在软件渲染下单页要 1.1s，期间热键和定时器都被堵住。
  加了一条“单页超过 250ms 就停止预热”的预算，弱 GPU/软件渲染下不会再把打开延迟变成秒级。
- **Plank 不需要重启**：Plank 对 `launchers/` 目录有 `GFileMonitor`，新建 `.dockitem` 会立即加图标
  （`ApplicationDockItemProvider.handle_items_dir_changed`），之后 Plank 自己回写 `dock-items`；
  podium 只需要写文件并追加 GSettings 键。
- **没有 picom 时窗口全黑**：RGBA 窗口在无合成器时没人合成，文档和 `doctor` 都明确要求 picom。

See [tech-route.md](tech-route.md) for the reasoning behind these choices.
