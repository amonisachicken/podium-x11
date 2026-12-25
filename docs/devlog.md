# 开发日志

## 与上游 podium 的关系

Podium X11 派生自 Wayland 版 [podium](https://github.com/amonisachicken/podium)，但**独立维护**：
自己的二进制（`podium-x11`）、应用 ID（`dev.podium.PodiumX11`）、D-Bus 名、桌面项、配置目录
（`~/.config/podium-x11`）和发布包。两份代码不保证同步，也不共享运行状态。

与上游相比，这一份删掉了 Wayland 专用路径（layer-shell、合成器探测、Pantheon dock、
Wayland 壁纸源），会话检测只接受 X11——在 Wayland 会话启动会明确报错并提示改用 podium。

## X11 实现要点

- **覆盖层**：普通全屏窗口 + `_NET_WM_STATE_SKIP_TASKBAR/SKIP_PAGER`（realize 时通过
  `gdk4-x11` 的 `X11Surface` 设置）。窗口被 unmap 后窗口管理器会丢掉 `FULLSCREEN` 状态，所以
  **每次 show 都要重新 `fullscreen()`**，否则第二次打开会退回默认尺寸。
- **热键**：独立 X 连接上的线程做 `XGrabKey`，主循环 15ms 轮询。去重必须用 **X 服务器事件时间戳**
  （`KeyPressEvent.time`）而不是处理时间：线程被调度延迟时，排队的两枚按键会在同一瞬间被处理，
  用 `Instant::now()` 会把第二枚误判成 auto-repeat。只跟踪 press（不依赖 release），松开事件丢失
  也不会永久卡住；150ms 内视为 auto-repeat，300ms 去抖。
- **暖启动预算**：隐藏后逐页预渲染，在软件渲染下单页要 1.1s，期间热键和定时器全被堵住。单页超过
  250ms 就停止预热并标记已预热，弱 GPU/软渲染下不会把打开延迟变成秒级。
- **Plank**：Plank 对 `launchers/` 目录有 `GFileMonitor`，新建 `.dockitem` 会立即加图标
  （`ApplicationDockItemProvider.handle_items_dir_changed`），之后 Plank 自己回写 `dock-items`；
  podium-x11 写文件并追加 GSettings 键，兼容老版本的 `settings` keyfile。
- **没有 picom 时窗口全黑**：RGBA 窗口在无合成器时没人合成，`doctor` 会明确报出来。

## Xfce 壁纸探测（2026-12-24）

- 旧实现只解析 `~/.config/xfce4/xfconf/xfce-perchannel-xml/xfce4-desktop.xml`；
  xfconfd 在会话里可能长时间不把值刷到该 XML（`last-image` 显示为 `type="empty"`），
  于是会回退到 GNOME 的 gsettings，拿到发行版的 `desktop-background.xml` 而不是真正的壁纸。
- 现在先调用 `xfconf-query -c xfce4-desktop -l` 找当前壁纸，再用 `xfconf-query -p`
  读值并检查文件存在；XML 解析只作回退。查询结果缓存 5 秒，避免 2 秒轮询时反复启动进程。
- **2026-12-24 追加修复**：Xfce 4.20 把当前壁纸放在
  `monitor<名字>/workspace<N>/last-image`（本机 `monitorLVDS-1/workspace0/last-image`），
  而 `monitor0/last-image`/`monitor1/last-image` 可能是发行版默认值、不随用户设置更新。
  因此属性优先级改为 workspace 级 `last-image` → `image-path` → `last-image`；
  XML 回退也解析完整层级后按同一优先级选择，避免读到旧的默认壁纸。

## MATE 壁纸探测（2026-12-26）

- MATE 把壁纸存在 `org.mate.background` 的 `picture-filename` 中。此前探测链里没有 MATE，
  在 MATE 会话中会回退到 GNOME 的 `org.gnome.desktop.background`，读到 Debian 的
  `/usr/share/images/desktop-base/desktop-background.xml` 而不是用户壁纸。
- 现在按桌面环境选择：MATE 会话先读 MATE schema，其它会话先读 GNOME；值支持普通路径和
  `file://` URI，并在文件存在时才采用，否则回退到另一套 schema。

## 调试变量

| 变量 | 作用 |
|---|---|
| `PODIUM_DEBUG=1` | 扫描/布局/窗口/热键/渲染器/壁纸等阶段耗时和事件打到 stderr |
| `PODIUM_SCREENSHOT=/path.png` | 显示约 1.2s 后把窗口渲染成 PNG 并退出 |
| `PODIUM_FPS=1` | 右上角画 FPS/帧时间浮层 |
| `PODIUM_WALLPAPER=/path` | 覆盖壁纸探测 |
| `PODIUM_LANG=en` / `zh` | 强制界面语言 |
| `PODIUM_NO_AUTO_HIDE=1` | 关闭失焦自动隐藏 |
| `PODIUM_OPEN_FOLDER=<id>` | 启动时直接打开某个文件夹（调试用） |

## 测试

- `cargo test`：core 的扫描/布局/搜索/持久化、UI 的壁纸解析、Plank 写入、热键解析与去重逻辑。
- `tools/x11-smoke.sh`：隔离的 Xvfb + openbox + picom + plank，验证热键显隐、hide/show 后的
  全屏恢复、失焦隐藏、Plank 实时加图标。
- `cargo build --release --features ...` 已无特性开关；X11 是唯一目标。

## Roadmap

1. 多显示器：在指针所在屏打开（目前只用主屏）。
2. override-redirect 覆盖层实验（避免任务栏/ALT-TAB 参与，但焦点与输入法成本高）。
3. AUR 发布与 Flatpak/deb/rpm 打包。
