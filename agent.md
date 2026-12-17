# agent.md — flux 开发 workflow 笔记

> 给后续在 flux 上做优化的 agent / 开发者。沉淀自「视频预览 SIGSEGV 修复」与「Nemo 式剪贴板复制」两次任务。

## 1. 项目与环境

- 代码：`~/app/flux`，Rust + relm4 0.11 + gtk4 0.11（gtk-rs）+ libadwaita，edition 2021。
- 远端：`origin` = 用户 fork `RoyChong5053/flux`；`upstream` = `killown/flux`。`main` 跟踪 upstream，动手前先 `git fetch upstream && git log main..upstream/main --oneline` 确认是否落后。
- 运行环境：CachyOS、Hyprland（Wayland）、NVIDIA 专有驱动 620.85.02、GStreamer 1.28、cargo 1.96。
- 安装的二进制：`/usr/local/bin/flux-fm`（root 所有，`sudo cp` release 产物安装）。用户用 Super+E 启动（Hyprland 绑定，见 `~/.config/caelestia/hypr-vars.lua` 的 `fileExplorer = "flux-fm"`）。**每次安装后验证 Super+E 能拉起。**

## 2. 构建与安装

```bash
cd ~/app/flux
cargo check                 # 秒级，先跑它抓错
cargo build                 # debug，增量 ~30s；带完整 flux 符号，gdb 用
cargo build --release       # release，分钟级
sudo cp target/release/flux-fm /usr/local/bin/flux-fm
```

- 复现崩溃用 debug build（release 是 stripped 的）。
- flux 状态目录 `~/.local/share/flux/`（state.db、标签页恢复等）。

## 3. CLI 能力（自动化测试的关键）

flux 是单实例（IPC socket），CLI 有很多测试入口：

| 命令 | 用途 |
|---|---|
| `flux-fm --preview PATH` | 打开窗口并展开预览面板——视频预览崩溃的复现入口 |
| `flux-fm --cwd PATH` | IPC：让运行中的窗口导航到 PATH（无窗口则新开） |
| `flux-fm --selection` | 打印运行中窗口的选中项（`-0` 为 NUL 分隔） |
| `flux-fm --toggle / --show / --hide` | 窗口显隐 |
| `flux-fm --version` | 版本 |

注意：flux 启动会恢复上次的标签页，窗口标题可能不是你传的目录——测试时用 `--cwd` 或 Ctrl+L 导航。

## 4. 代码地图（本次动过的区域）

- **入口**：`src/main.rs` → `flux::cli::run()`（`src/cli/mod.rs`）。`run()` 在 GTK 初始化之前做环境修正——NVIDIA GSK renderer workaround（`apply_nvidia_gsk_renderer_workaround`）就在这里。
- **右键菜单**：配置驱动。
  - 默认模板：`src/utils/config/menu.rs` 的 `default_config` 字符串；用户配置：`~/.config/flux/menu.rs`（首次运行从模板生成，**之后不会自动更新**）。新增 builtin 要改两处。
  - 条目格式：`"图标      标签" => "scope", "command", ["toast"]`。
  - `builtin::xxx` → `src/ui/menu/context.rs` 的 match：`register_simple`（无 target）/ `register_path_action`（带 PathBuf target）；`win.xxx` → `src/app/update/helpers/input.rs` 注册（与菜单栏、快捷键共享）。
- **复制**：`src/app/update/helpers/files.rs` 的 `handle_clipboard_action`——三个 provider：
  - `text/uri-list`：file:// URI（CRLF），业界标准；
  - `text/plain`：每行一个裸路径（终端 / opencode TUI 直接粘贴可用）；
  - `x-special/gnome-copied-files`：GNOME 协议（`copy\n`/`cut\n` + URI 列表，Nemo/Nautilus 靠它识别剪切）。
- **粘贴**：`src/ui/clipboard/handler.rs` 按 MIME 分发 → `uri_list.rs::paste_uri_list`：
  - 解析 `text/plain`：legacy 格式（首行 `copy`/`cut` + URI 行；第二行须含 `://` 才算 marker，避免误伤名为 `copy` 的文件）或每行一个裸路径（`gio::File::for_path` 转 URI）；
  - 下游 `PerformPaste { files: Vec<String>, is_cut }` 期望 **URI 字符串**（`resolve_gio_files` 用 `gio::File::for_uri`）；
  - cut 检测：gdk4 读不了任意 MIME（`read_value_async` 只认已注册 GType），退回内部 `item.is_cut` 标志（`handle_copy_or_cut` 设置，下次复制/剪切或移动成功后清除）。
- **Copy Path**：`src/app/update/file_ops/clipboard.rs` 的 `handle_copy_path`（Ctrl+Shift+C 同源；canonicalize + 含空格路径 shell 引号 + 空格连接）→ `CopyPathReady` → `set_text`。菜单项 `builtin::copy_path` 复用它。
- **创建符号/硬链接**：`src/app/update/file_ops/link.rs` 自带 tokenizer（处理单双引号、`file://` 前缀、空格/换行分隔）——与 Copy Path 格式兼容，改剪贴板格式时无需动它。
- **视频预览**（两条路径，都是 `gtk::Video`）：预览面板 `src/ui/panels/preview/apply.rs`（media_video 页）；网格自动播放 `src/app/update/view/video_preview.rs` + `src/ui/components/setup.rs`（面板打开时自动播放停用）。配置项：`src/utils/config/defaults.rs` 的 `autoplay_video_previews`、`header_show_preview`。

## 5. 案例：视频预览 SIGSEGV 的定位过程

1. `/var/lib/systemd/coredump/` 下 3 个 coredump；`coredumpctl dump` 报 "No match found" → **直接 zstd 解压该目录文件**（1.7GB，用完删）。
2. backtrace：`libnvidia-glcore ← libgtk-4 (gsk_renderer_render)`——Arch 的 gtk4 无调试符号，只有 flux 自身帧可读。
3. 复现：`target/debug/flux-fm --preview /tmp/opencode/flux-test`（只含一个 mp4）→ **打开即崩，无需任何交互**；空文件夹 / 纯图片文件夹 → 不崩 → 问题在视频渲染路径。
4. 环境变量矩阵（各跑 3 次，摄于 2026-12-17 的驱动"中毒态"期间）：

   | 配置 | 结果 |
   |---|---|
   | 默认（GTK 4.16+ 在 Wayland 用 Vulkan renderer） | 3/3 崩溃 |
   | `GSK_RENDERER=ngl` | "存活"但窗口半空白（网格不渲染）→ 假阴性 |
   | `GSK_RENDERER=gl` | UI 完整渲染、视频预览出画面、不崩 |
   | `GSK_RENDERER=cairo` | "存活"（软件渲染）→ 假阴性 |
   | `GDK_GL=gles` / `GST_GL_API=gles2` | 仍崩（无用） |

5. 结论与修复：启动时检测 `/proc/driver/nvidia/version`（专有驱动才创建；**别用 /sys/class/drm vendor=0x10de 检测**，NOVA 也是 0x10de），用户未设 `GSK_RENDERER` 时固定为 `gl`。途中踩了两个坑：
   - **GTK 4.24 把 GL renderer 从 `ngl` 改名为 `gl`**（启动 warning 明说 "renamed to gl"）；传旧名 `ngl` 得到的是半空白窗口——这就是用户现场遇到的"半空白"回归的根因。
   - **退出码只证明"没崩"，不证明"渲染正确"**：矩阵里 ngl 与 cairo 都"存活"，截图才发现内容没渲染。渲染类结论必须截图验证（`hyprctl clients` 取 geometry + `grim -g`）。
6. 崩溃存在"驱动中毒态"成分：2026-12-17 重启后 Vulkan renderer 也不崩视频了（45s×3 全 exit 124），用户报告一切正常。coredump 列表里同窗口 llama-server 与 quickshell（同为 GPU 程序）连续 SIGSEGV，提示当时是 GPU/驱动状态被污染；中毒态下 gl 是唯一渲染完整的 renderer。因此 pin `gl` 是**保险**（避开 Vulkan 路径与坏状态下的渲染故障），不是对确定性缺陷的根治；commit message 里不要写死结论。

通用教训：
- **渲染/驱动类崩溃先跑环境变量矩阵**，但每个格子都要截图，别只看退出码。
- GTK renderer 名字随版本变（4.24：ngl→gl）；写死值前看启动 warning 或 `GSK_RENDERER=help`。
- 遇到"解释不通"的崩溃，先 `coredumpctl list` 看同时间窗其他 GPU 程序是否也崩；考虑驱动状态污染，reboot 对照后再下结论。
- 用 `--preview` 这类"确定性复现入口"替代手动 UI 操作。
- 先跑对照组（空文件夹 / 图片文件夹）缩小路径。

## 6. UI 自动化（ydotool）注意事项

**铁律：用户在工作时不要做任何抢焦点/弹窗口的自动化**（2026-12-17 用户两次明确要求）。优先顺序：
1. 无 GUI 验证（`cargo check`、代码审查、`flux-fm --selection` 等 CLI）；
2. 需要 GUI 时先征求同意，且说明预计借用时长；
3. 完全无扰方案：`Xvfb :99` + `GDK_BACKEND=x11` + `xdotool` 无头跑（用 `XDG_CACHE_HOME/XDG_DATA_HOME/XDG_CONFIG_HOME` 隔离 IPC socket 与配置，避免劫持用户实例的 socket）；注意无头环境里 python 读剪贴板也要 `GDK_BACKEND=x11`，否则继承的 `WAYLAND_DISPLAY` 会让 GTK 去连 Wayland 失败。

- 启动 daemon（前台运行会阻塞命令链，必须 detach）：
  ```bash
  sudo setsid ydotoold </dev/null >/dev/null 2>&1 &
  ```
  socket 在 `/tmp/.ydotool_socket`（root 所有），客户端要 `sudo env YDOTOOL_SOCKET=/tmp/.ydotool_socket ydotool ...`。
- **zsh 里不要把整条 `sudo env ... ydotool` 命令存进变量再展开**（会被当成单个命令名报 no such file），每次写全命令。
- 已验证键码：Ctrl=29、Super=125、E=18、L=33、Enter=28；`key 29:1 33:1 33:0 29:0` = Ctrl+L。
- 窗口操作：`hyprctl clients -j`（class/title/pid/at/size/address）、`hyprctl dispatch focuswindow address:0x...`、`hyprctl activewindow -j`。
- 截图：`grim -g "x,y WxH" out.png`（geometry 取 hyprctl 的 at/size）。
- flux 窗口 class 为 `flux-fm`。

## 7. Git 约定

- 提交风格（跟随仓库）：Conventional Commits + scope，英文 subject，如 `fix(preview): ...`、`feat(clipboard): ...`；body 解释 why。
- 一事一提交：崩溃修复与复制功能分开；agent.md 文档单独提交。
- WIP 放单独分支（命名如 `wip/<topic>`），不混入 main；合入后删除分支。
- 推送：`git push origin main`（以及 wip 分支）。

## 8. 其他

- i18n：gettext，`po/` 只有 ja_JP 与 pt_BR；新字符串用英文 msgid + `tr()`，无需加翻译。
- 可选依赖检查在 `src/utils/deps.rs`（PATH 里缺工具时 toast 提示）。
- 菜单配置里存在用户自定义 shell 条目（用户自有 `Tools > Copy Path` = `echo -n %p | wl-copy`）；新增同名 builtin 时两者并存，由用户决定去留。
- 测试资产：`/tmp/opencode/flux-test/sample.mp4`（ffmpeg testsrc 生成）；`/tmp/opencode/` 下的大文件（coredump 等）用完即删。