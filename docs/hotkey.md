# 全局唤起与自启动

podium-x11 在 X11 上**自己抓键盘**：默认 `Super+Space`，通过 `XGrabKey` 实现，不需要在窗口管理器
里另绑快捷键。快捷键、启用开关都在 `~/.config/podium-x11/settings.toml` 的 `[hotkey]` 里：

```toml
[hotkey]
enabled = true
key = "Super+Space"
```

- 支持 `shift` / `ctrl` / `alt` / `super`（`win`、`meta`、`mod4` 同义）和常见键名（`space`、
  `return`、`escape`、`tab`、方向键、字母、数字、标点）。
- 抓取会同时注册 Caps Lock / Num Lock 变体。
- 如果组合已被别的程序占用，`PODIUM_DEBUG=1` 会在 stderr 打出 `cannot grab ...`；启动台仍可
  用下面的命令方式打开。
- 改完配置要重启实例：`podium-x11 quit`，再 `podium-x11 toggle`。

## 三种进程状态

| 命令 | 行为 |
|---|---|
| `podium-x11 service` | 预加载：创建窗口但不显示，进程常驻。放进登录自启动，第一次按快捷键就没有冷启动延迟 |
| `podium-x11 toggle` | 显示 / 隐藏（转发给已运行的实例；没有实例时会自己启动） |
| `podium-x11 quit` | 让运行中的实例退出 |

单实例由 `GtkApplication`（D-Bus 名 `dev.podium.PodiumX11`）保证，不需要 pid 文件或锁。

> 如果按 [install.md](install.md) 做用户级安装，`~/.local/bin` 可能不在 `PATH` 里；命令请写绝对
> 路径，例如 `/home/你的用户名/.local/bin/podium-x11 toggle`；系统包安装时用 `/usr/bin/podium-x11`。

## 自启动

安装脚本会写一条 XDG autostart 项：

```
~/.config/autostart/dev.podium.PodiumX11.desktop
```

openbox 会通过 `openbox-xdg-autostart` 执行它（其它桌面环境同样支持 XDG autostart）。如果你的
会话没有跑 XDG autostart，可以把下面这行加到 `~/.config/openbox/autostart`：

```sh
pgrep -x podium-x11 >/dev/null || /home/你的用户名/.local/bin/podium-x11 service &
```

systemd 用户服务也可以：

```ini
# ~/.config/systemd/user/podium-x11.service
[Unit]
Description=Podium X11 launcher
PartOf=graphical-session.target
After=graphical-session.target

[Service]
ExecStart=%h/.local/bin/podium-x11 service
Restart=on-failure

[Install]
WantedBy=graphical-session.target
```

```sh
systemctl --user daemon-reload
systemctl --user enable --now podium-x11.service
```

## 不使用内建热键

把 `[hotkey] enabled = false`，然后在窗口管理器里绑定 `podium-x11 toggle` 即可。例如 openbox
`~/.config/openbox/rc.xml`：

```xml
<keybind key="W-space">
  <action name="Execute">
    <command>podium-x11 toggle</command>
  </action>
</keybind>
```

## 验证

```sh
PODIUM_DEBUG=1 podium-x11 service &   # 后台
PODIUM_DEBUG=1 podium-x11 toggle      # 显示
podium-x11 toggle                     # 隐藏
podium-x11 quit                       # 退出
```

`PODIUM_DEBUG=1` 会把热键抓取、事件和显隐事件打到 stderr。
