# 安装 Podium X11

Podium X11 与 Wayland 版 [podium](https://github.com/amonisachicken/podium) 是两个独立应用：
不同二进制、不同应用 ID、不同配置目录，可以同时安装、同时存在。

## 一键安装（推荐，无需 sudo）

```sh
curl -fsSL https://raw.githubusercontent.com/amonisachicken/podium-x11/main/install.sh | sh
```

脚本从最新的 GitHub Release 下载压缩包，校验 SHA-256，然后安装到当前用户：

| 内容 | 路径 |
|---|---|
| 可执行文件 | `~/.local/bin/podium-x11` |
| 应用菜单项 | `~/.local/share/applications/dev.podium.PodiumX11.desktop` |
| 图标 | `~/.local/share/icons/hicolor/*/apps/dev.podium.PodiumX11.*` |
| AppStream 元数据 | `~/.local/share/metainfo/dev.podium.PodiumX11.metainfo.xml` |
| 登录自启动 | `~/.config/autostart/dev.podium.PodiumX11.desktop`（预加载 `podium-x11 service`） |

可选参数：

```sh
# 不安装登录自启动
curl -fsSL https://raw.githubusercontent.com/amonisachicken/podium-x11/main/install.sh | sh -s -- --no-autostart

# 卸载（只删除 Podium X11 自己的文件，不影响 Wayland 版 podium）
curl -fsSL https://raw.githubusercontent.com/amonisachicken/podium-x11/main/install.sh | sh -s -- --uninstall
```

## Arch 系发行版

仓库自带 [packaging/PKGBUILD](../packaging/PKGBUILD)：

```sh
git clone https://github.com/amonisachicken/podium-x11
cd podium-x11/packaging
makepkg -si
```

包名是 `podium-x11`，与 `podium` 不冲突，两个包可以同时安装。

## 从源码构建

需要 GTK4 开发文件（4.14+）和 Rust 1.88+：

```sh
git clone https://github.com/amonisachicken/podium-x11
cd podium-x11
cargo build --release
cargo test

install -Dm755 target/release/podium-x11 ~/.local/bin/podium-x11
```

可执行文件是 `target/release/podium-x11`；X11 支持不需要任何编译特性开关。

## 运行前提

- **X11 会话**（`XDG_SESSION_TYPE=x11`，或只设置了 `DISPLAY`）。Wayland 会话请用
  [podium](https://github.com/amonisachicken/podium)。
- **合成器**：picom（或 compton）。窗口是 RGBA 的，没有合成器会整块画黑。
- 可选 **Plank**：右键菜单里的 *Keep in Dock*。

## 验证

```sh
~/.local/bin/podium-x11 doctor
desktop-file-validate ~/.local/share/applications/dev.podium.PodiumX11.desktop
```

`doctor` 会打印会话类型、覆盖策略、合成器状态、热键、壁纸和 Plank 目录。

## 升级

重新执行一键安装即可；脚本会先让旧实例退出（`podium-x11 quit`），再替换二进制。

## 同时安装 Wayland 版

两者互不影响：

| | Wayland 版 | Podium X11 |
|---|---|---|
| 可执行文件 | `podium-launcher` | `podium-x11` |
| 应用 ID / D-Bus 名 | `dev.podium.Podium` | `dev.podium.PodiumX11` |
| 配置与布局 | `~/.config/podium/` | `~/.config/podium-x11/` |
| 自启动 | `dev.podium.Podium.desktop` | `dev.podium.PodiumX11.desktop` |
| 热键 | 由合成器绑定 | 内建 `Super+Space`（可配置） |

两个自启动项都会在登录时尝试运行，但各自只在自己的会话类型里工作：Wayland 版在 X11 会话里会
直接报错退出，Podium X11 在 Wayland 会话里也一样。它们在同一个桌面里不会争夺同一个 D-Bus 名或
配置文件。
