# ORIX 剪贴板 1.2.1

Windows x64 · Rust · Win32 · GPUI Kit

双击 ORIX.exe 后，右键托盘里的 ORIX 图标可打开 **设置**。旧版仍在运行时，新版会询问是否切换。1.1 的历史库由 1.2 直接读取。若从 1.0 升级，请先固定需要保留的旧版条目。

## 设置

| 选项 | 行为 |
|---|---|
| 接管系统 Win + V | 默认开启。关闭后，Win + V 打开 Windows 剪贴板 |
| ORIX 快捷键 | 默认 Ctrl + Alt + V，始终用于打开 ORIX。点击后按组合键录入，支持 Ctrl、Alt、Win，可配合 Shift 和字母、数字、F1–F24、空格或 Insert。系统保留键或冲突组合键会拒绝保存 |
| 开机自启动 | 默认关闭。开启后 Windows 登录时启动当前 EXE。若移动了 EXE，在新位置打开程序后重新开关一次 |
| 主题 | 亮色、暗色、跟随系统，应用到剪贴板和设置卡片 |
| 媒体缩略图 | 支持关闭，可显示文件名和类型图标 |
| 点选后直接粘贴 | 默认开启。关闭后，点选只更新当前剪贴板 |
| 软件版本和检查更新 | 显示当前版本。检查更新会比对 GitHub 最新稳定版，发现新版后可打开发布页下载 |

设置卡片可按住标题或顶部空白拖动，卡片位置单独记忆。屏幕空间不足时，设置内容可用滚轮或滚动条浏览。

设置保存在当前 Windows 用户的注册表。开机自启动由同一用户的 Run 项控制。

## 剪贴板

- 滚动接近底部时自动预取 24 条历史摘要并追加到同一列表。首次打开加载最新记录，可一直向下滚动。普通记录和固定项均无应用设置的条数上限。
- 单击卡片粘贴到先前的输入窗口。右键或点三个点可固定、取消固定或删除。点击外部非输入区域、按 Esc 或再次按快捷键可收起。
- 顶部可拖动。关闭再呼出时保留本次运行的位置。托盘右键可恢复跟随光标。默认 280 × 453 逻辑像素，宽高比约为 0.618。
- 图片和视频文件使用系统 Shell 或后台解码生成缩略图。多选文件只预览首个，视频取决于系统解码器。文件路径变化后需重新复制。
- 退出托盘程序后系统 Win + V 恢复。权限不同的窗口可能需要手动 Ctrl + V。自绘输入框可能受应用鼠标指针形态影响。

历史库位于 `%LOCALAPPDATA%\ORIX\history.db`，内容和摘要使用当前用户 DPAPI 加密。启用 Windows 剪贴板历史时，系统可独立保留副本。文本单条上限 4 MiB、截图或图片 48 MiB。文件记录保存路径，受可用空间和文件存在状态限制。磁盘空间不足会提示写入失败。

## 构建和测试

安装 Rust x64 MSVC、Visual Studio C++ 构建工具和 Windows SDK。在项目根目录执行 `powershell -NoProfile -ExecutionPolicy Bypass -File .\build.ps1 --locked`，产物为 `target\release\orix.exe`。依赖 Windows SQLite、D3D11 和 Visual C++ x64 运行库，EXE 未签名。界面使用 Microsoft Fluent UI System Icons 1.1.348，许可证见 assets/LICENSE.txt。

`build.ps1 -TestHistory` 运行历史存储测试，使用已缓存的 Rust 依赖。源码包的 bench/v12 附带界面和资源测试。性能对照采用 --preview 隔离模式。


## 更新和发布

在设置中点击“检查更新”。发现更高版本时，点“查看更新”进入 GitHub Releases。退出正在运行的 ORIX 后，将新 EXE 替换到原路径，历史和设置会保留。

从 [GitHub Releases](https://github.com/FOCOFFICIAL/ORIX/releases) 下载 Windows x64 版。正式版本标签采用 v主版本.次版本.修订号，并与 Cargo.toml 相同。后续推送正式版本标签时，GitHub Actions 会构建 EXE、打包 ZIP、生成 SHA-256 校验文件，并发布到 Releases。检查更新只接受带有已上传 ORIX.exe 的稳定版本。
