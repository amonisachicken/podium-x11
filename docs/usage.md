# X11 覆盖层、合成器与桌面集成

Podium X11 是一个 **由窗口管理器管理的全屏窗口**，不是 Wayland 的 layer-shell 层：

- 启动时 `fullscreen()`，并在 realize 时设置 `_NET_WM_STATE_SKIP_TASKBAR` /
  `_NET_WM_STATE_SKIP_PAGER`，所以不会出现在任务栏、分页器里；
- 全屏本身就在普通窗口之上，因此会盖住 plank（和 macOS Launchpad 盖住 Dock 的行为一致）；
- **隐藏后再显示会重新 fullscreen**：窗口被 unmap 时，openbox 之类会把
  `_NET_WM_STATE_FULLSCREEN` 去掉，所以每次 show 都会补一次，否则第二次打开会退回默认尺寸；
- 失焦自动隐藏是启用的：X11 的焦点由窗口管理器给，可靠。

## 需要合成器

启动台窗口是 RGBA 的。**没有 picom（或 compton）时窗口会整块画黑**——这不是 bug，是 X11 没有
合成器时透明窗口的正常表现。请确认合成器在运行：

```sh
pgrep -a picom || picom --daemon
podium-x11 doctor     # 打印 "x11 compositor: running/none"
```

## 内建热键

Podium X11 自己用 `XGrabKey` 抓一个全局键，默认 **Super+Space**，在
`~/.config/podium-x11/settings.toml` 里改：

```toml
[hotkey]
enabled = true
key = "Super+Space"   # 也支持 Ctrl+Alt+Return、Mod4+t 这类写法
```

- 支持 `shift` / `ctrl` / `alt` / `super`（`win`、`meta`、`mod4` 同义）与常见键名（`space`、
  `return`、`escape`、`tab`、方向键、字母、数字、标点）。
- 抓取时会同时注册 Caps Lock / Num Lock 的变体，锁键不会让快捷键失效。
- 如果键已被别的程序占用（`BadAccess`），`PODIUM_DEBUG=1` 会在 stderr 打出原因，启动台继续
  正常工作，只是没有内建热键；把它改到别的组合或关掉 `enabled` 即可。
- 长按不会反复开合：按 X 服务器时间戳做 150ms auto-repeat 判定 + 300ms 去抖，并只跟踪按下事件
  （松开事件丢失也不会把热键卡死）。

更多见 [hotkey.md](hotkey.md)。

## Plank

*Keep in Dock* 写到 **Plank**：

- 启动台右键应用 → *Keep in Dock*；已固定时显示 *Already in Dock* 并置灰。
- Plank 把固定项存成 `$XDG_CONFIG_HOME/plank/dock1/launchers/*.dockitem`（keyfile 里
  `Launcher=file:///...desktop`），列表本身在 GSettings
  `net.launchpad.plank.dock.settings` 的 `dock-items` 键里。
- Plank 对 `launchers/` 目录有 `GFileMonitor`，**新建 `.dockitem` 后图标会立刻出现**，不需要重启
  dock；podium-x11 同时把名字追加进 `dock-items`，保证重启后仍然在。
- 老版本 Plank 用 `settings` keyfile 而不是 GSettings，这种情况也支持。
- `podium-x11 doctor` 的 `dock:` 行会打印 Plank 的配置目录；没装 Plank 时右键菜单里没有这一项。

## 壁纸

X11 没有壁纸标准，podium-x11 按下面的顺序找，取第一个存在的文件：

1. `PODIUM_WALLPAPER` 环境变量；
2. `~/.fehbg`（`feh --bg-scale ...` 的最后一张）；
3. `~/.config/nitrogen/bg-saved.cfg` 的 `file=`；
4. Xfce：先通过 `xfconf-query -c xfce4-desktop -l` 查询 xfconf 守护进程里的当前壁纸，
   优先级为 `monitor<名>/workspace<N>/last-image`（正确反映用户设置）→
   `monitor*/image-path` → `monitor*/last-image`。`monitor0/last-image` 可能是发行版
   默认值而不会随用户改壁纸更新，所以不能优先它。文件不存在或 `xfconf-query`
   不可用时再读 `~/.config/xfce4/xfconf/xfce-perchannel-xml/xfce4-desktop.xml`，
   同样按上述优先级解析（含空格/属性层级）。xfconfd 不一定会把当前值及时落盘，
   XML 里可能是空的 `type="empty"`，所以不能只靠 XML；
5. MATE：读取 `org.mate.background` 的 `picture-filename`（MATE 桌面设置的壁纸路径）；
   MATE 会话下优先 MATE，其它会话优先 GNOME，两者 schema 同时存在时避免读到发行版默认值；
6. GNOME / KDE 的既有配置；
7. i3 配置里的 `output ... bg ...`。

都没有时回退为纯暗色背景。

## 已知取舍

- **单显示器**：窗口开在主屏（沿用 `primary_monitor`），多屏支持仍在 roadmap 上。
- **不使用 override-redirect**：那需要 unmap → 改属性 → map 的 hack，而且焦点/输入法要额外处理；
  当前方案在 openbox/i3 这类 EWMH 窗口管理器上更稳。
- **底部 120px 返回条**仍然有效（点击它回桌面），plank 被全屏盖住，点不到它属于预期行为。
- 预渲染的暖启动在慢渲染器上会中止：单页超过 250ms 就停止预热，避免堵住主循环和热键。

## 冒烟测试

仓库里有 `tools/x11-smoke.sh`：起一个隔离的 Xvfb + openbox + picom + plank，跑 `podium-x11`，
用 XTEST 按热键、截图、检查 `_NET_WM_STATE`，不会碰你桌面上的配置和正在运行的实例：

```sh
tools/x11-smoke.sh            # 完整跑一遍
tools/x11-smoke.sh --keep     # 保留 Xvfb、截图和日志，方便手动看
```

脚本用 `XDG_CONFIG_HOME` 指向临时目录，Plank 的固定项不会写进你的 `~/.config`。

## 排障

| 现象 | 处理 |
|---|---|
| 打开后整块黑 | 没有合成器：`picom --daemon`；再 `podium-x11 doctor` 确认 `x11 compositor: running` |
| 第二次打开变成小窗口 | 确认用的是新版本（show 时会重新 fullscreen）；`PODIUM_DEBUG=1` 看有没有 `overlay: X11 fullscreen` |
| Super+Space 没反应 | 看 `PODIUM_DEBUG=1` 的 stderr 是否报 `cannot grab`；改 `[hotkey] key` 或关掉 |
| 右键没有 Keep in Dock | 没检测到 Plank：确认 `plank` 在跑、`~/.config/plank/dock1` 存在；`podium-x11 doctor` 看 `dock:` |
| 壁纸不对 | 设置 `PODIUM_WALLPAPER=/path/to/image` 覆盖 |
| 在 Wayland 会话里启动失败 | 这是设计如此：Wayland 会话请用 [podium](https://github.com/amonisachicken/podium) |
