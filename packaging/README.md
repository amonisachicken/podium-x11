# AUR 打包（X11 版）

AUR 上的包名是 **`podium-x11`**，与 Wayland 版的 **`podium-launcher`** 成对，文件与配置互不冲突：

```sh
paru -S podium-launcher podium-x11   # 或 yay -S ...
```

- `podium-x11`：X11 版，内建 `Super+Space`、Plank 集成。
- `podium-launcher`：Wayland 版（AUR 的 `podium` 名字被另一个无关项目占用，所以用二进制名）。

## 发布新版本

1. 改 `PKGBUILD` 里的 `pkgver`（与 GitHub tag `v<版本>` 对齐）。
2. 更新校验和并重新生成元数据：

   ```sh
   ./update-aur.sh
   ```

3. 本地构建验证：

   ```sh
   makepkg -si
   ```

4. 推送到 AUR（首次需要把 `~/.ssh/id_ed25519.pub` 加到
   [AUR 账号的 SSH Public Key](https://aur.archlinux.org/account/)）：

   ```sh
   git clone ssh://aur@aur.archlinux.org/podium-x11.git
   cd podium-x11
   cp /path/to/podium-x11/packaging/{PKGBUILD,.SRCINFO} .
   git add PKGBUILD .SRCINFO
   git commit -m "upgpkg: podium-x11 <版本>-1"
   git push
   ```

   也可以直接运行：

   ```sh
   ./update-aur.sh /path/to/aur/podium-x11
   ```

## 说明

- 源码来自 GitHub tag 归档：`https://github.com/amonisachicken/podium-x11/archive/v<版本>.tar.gz`。
  如果 GitHub 重新生成归档导致校验和变化，重新运行 `./update-aur.sh` 即可。
- 预编译产物仍在 GitHub Release（`podium-x11-x86_64-linux.tar.gz`）；AUR 包从源码构建，二者内容等价。
