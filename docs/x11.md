# X11 会话：覆盖层、picom、Plank 与内建热键

podium 原本只支持 Wayland。X11 支持是**同一个二进制**里的一条运行时分枝：`XDG_SESSION_TYPE`
（或 `DISPLAY`）决定窗口策略，Wayland 的行为不变。

## 覆盖层怎么做

X11 没有 `zwlr_layer_shell_v1`，也没有可靠的 override-redirect 焦点，所以 podium 在 X11 上是一个
**由窗口管理器管理的全屏窗口**：

- 启动时 `fullscreen()`，并设置 `_NET_WM_STATE_SKIP_TASKBAR` / `_NET_WM_STATE_SKIP_PAGER`，所以
  它不会出现在任务栏、分页器里；
- 全屏本身就在普通窗口之上，因此会盖住 plank（和 macOS Launchpad 盖住 Dock 的行为一致）；
- **隐藏后再显示必须重新 fullscreen**：窗口被 unmap 时，openbox 之类会把
  `_NET_WM_STATE_FULLSCREEN` 去掉，所以每次 show 都会补一次，否则第二次打开会退回默认尺寸；
- 失焦自动隐藏只在 layer-shell 和 X11 下启用：X11 的焦点由窗口管理器给，可靠；Wayland 的
  全屏兜底模式会误判焦点抖动，所以那里仍只靠 Esc / 快捷键关闭。

### 需要合成器

podium 的窗口是 RGBA 的。**没有 picom（或 compton）时窗口会整块画黑**——这不是 bug，是 X11 没有
合成器时透明窗口的正常表现。请确认合成器在运行：

```sh
pgrep -a picom || picom --daemon
podium-launcher doctor     # 会打印 "x11 compositor: running/none"
```

## 内建热键（X11 专用）

Wayland 下快捷键仍由合成器/桌面绑定（见 [hotkey.md](hotkey.md)）。X11 上 podium 自己用
`XGrabKey` 抓一个全局键，默认 **Super+Space**，在 `settings.toml` 里改：

```toml
[hotkey]
enabled = true
key = "Super+Space"   # 也支持 Ctrl+Alt+Return、Mod4+t 这类写法
```

- 支持 `shift` / `ctrl` / `alt` / `super`（`win`、`meta`、`mod4` 同义）与常见键名（`space`、
  `return`、`escape`、`tab`、方向键、字母、数字、标点）。
- 抓取时会同时注册 Caps Lock / Num Lock 的变体，锁键不会让快捷键失效。
- 如果键已被别的程序占用（`BadAccess`），`PODIUM_DEBUG=1` 会在 stderr 打出原因，podium 继续
  正常工作，只是没有内建热键；把它改到别的组合或关掉 `enabled` 即可。
- 长按不会反复开合：按下/松开成对处理，另有 300ms 的重复保护。

## Plank

X11 上 "Keep in Dock" 写到 **Plank**：

- 启动台右键应用 → *Keep in Dock*；已固定时显示 *Already in Dock* 并置灰。
- Plank 把固定项存成 `$XDG_CONFIG_HOME/plank/dock1/launchers/*.dockitem`（keyfile 里
  `Launcher=file:///...desktop`），列表本身在 GSettings
  `net.launchpad.plank.dock.settings` 的 `dock-items` 键里。
- Plank 对 `launchers/` 目录有 `GFileMonitor`，**新建 `.dockitem` 后图标会立刻出现**，不需要重启
  dock；podium 同时把名字追加进 `dock-items`，保证重启后仍然在。
- 老版本 Plank 用 `settings` keyfile 而不是 GSettings，这种情况也支持。
- 检测顺序：X11 会话里优先 Plank，其它会话用 elementary/Pantheon 的 `io.elementary.dock`。
  `podium-launcher doctor` 的 `dock:` 行会打印实际后端和目录。

## 壁纸

X11 没有壁纸标准，podium 按下面的顺序找，取第一个存在的文件：

1. `PODIUM_WALLPAPER` 环境变量；
2. `~/.fehbg`（`feh --bg-scale ...` 的最后一张，本仓库作者用的就是这套）；
3. `~/.config/nitrogen/bg-saved.cfg` 的 `file=`；
4. `~/.config/xfce4/xfconf/xfce-perchannel-xml/xfce4-desktop.xml` 的 `last-image`；
5. GNOME / KDE / sway·i3 的既有探测（X11 上排在最后，避免读到过期的 GNOME 配置）。

都没有时回退为纯暗色背景。

## 已知取舍

- **单显示器**：窗口开在主屏（沿用 Wayland 路径的 `primary_monitor`），多屏支持仍在 roadmap 上。
- **不使用 override-redirect**：那需要 unmap → 改属性 → map 的 hack，而且焦点/输入法要额外处理；
  当前方案在 openbox/i3 这类 EWMH 窗口管理器上更稳。
- **底部 120px 返回条**仍然有效（点击它回桌面），plank 被全屏盖住，点不到它属于预期行为。
- 启动时间：X11 与 Wayland 共用同一套 GTK 渲染，实测（本机 Xvfb + llvmpipe）冷启动首帧 ~450ms；
  真实 GPU 与 Wayland 一致（约 180ms）。

## 冒烟测试

仓库里有 `tools/x11-smoke.sh`：起一个隔离的 Xvfb + openbox + picom + plank，跑 `podium-launcher`，
用 XTEST 按热键、截图、检查 `_NET_WM_STATE`，不会碰你桌面上的配置和正在运行的实例：

```sh
tools/x11-smoke.sh            # 完整跑一遍
tools/x11-smoke.sh --keep     # 保留 Xvfb 和截图，方便手动看
```

脚本用 `XDG_CONFIG_HOME` 指向临时目录，Plank 的固定项不会写进你的 `~/.config`。

## 排障

| 现象 | 处理 |
|---|---|
| 打开后整块黑 | 没有合成器：`picom --daemon`；再 `podium-launcher doctor` 确认 `x11 compositor: running` |
| 第二次打开变成小窗口 | 确认用的是新版本（show 时会重新 fullscreen）；`PODIUM_DEBUG=1` 看有没有 `overlay mode: X11` |
| Super+Space 没反应 | 看 `PODIUM_DEBUG=1` 的 stderr 是否报 `cannot grab`；改 `[hotkey] key` 或关掉 |
| 右键没有 Keep in Dock | 没检测到 Plank：确认 `plank` 在跑、`~/.config/plank/dock1` 存在；`podium-launcher doctor` 看 `dock:` |
| 壁纸不对 | 设置 `PODIUM_WALLPAPER=/path/to/image` 覆盖 |
