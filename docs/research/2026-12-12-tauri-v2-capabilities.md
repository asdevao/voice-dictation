# Tauri v2 能力调研

| 项目 | 内容 |
| --- | --- |
| 文档版本 | v1.0 |
| 日期 | 2026-12-12 |
| 方法 | 只读调研官方文档与源码，版本号以当日 crates.io 与 npm 为准 |

## 1. 版本与前置条件

- 稳定版：`tauri` 2.13.0（最低 Rust 1.92）、`tauri-cli` 2.13.0（最低 Rust 1.92）、`@tauri-apps/cli` 2.13.0、`@tauri-apps/api` 2.13.0。
- Windows 前置：Microsoft C++ Build Tools（勾选“使用 C++ 的桌面开发”，含 MSVC 与 Windows SDK）、WebView2 运行时；构建 MSI 需要 Windows 可选功能 VBSCRIPT。
- NSIS 与 MSI 安装包默认 `bundle.windows.webviewInstallMode` 为 `{ "type": "downloadBootstrapper", "silent": true }`，缺少 WebView2 时自动下载安装。

## 2. 脚手架

`pnpm create tauri-app`（create-tauri-app 4.7.5），依次选 TypeScript / pnpm / React / TypeScript。目录布局：根目录 `package.json`、`index.html`、`src/`；`src-tauri/` 下有 `Cargo.toml`、`build.rs`、`tauri.conf.json`、`src/main.rs`（调用 `app_lib::run()`）、`src/lib.rs`、`icons/`、`capabilities/default.json`（权限），以及生成物 `gen/schemas/`。

## 3. 全局快捷键（`tauri-plugin-global-shortcut` 2.4.1，依赖 `global-hotkey` 0.11.0）

- 按下与松开分开上报：Rust 侧 `event.state()` 返回 `ShortcutState::Pressed` 或 `ShortcutState::Released`；JS 侧 `ShortcutEvent` 为 `{ shortcut: string, id: number, state: 'Pressed' | 'Released' }`。
- 同时注册多个：Rust `register_multiple` / `on_shortcuts`；JS `register(string | string[], handler)`。
- Windows 限制（底层是 `RegisterHotKey`）：快捷键必须包含一个非修饰键，**不能单独绑定修饰键**；`F12` 保留给调试器；`MOD_WIN` 组合被系统占用；冲突时返回 `ERROR_HOTKEY_ALREADY_REGISTERED`。
- 松开事件是轮询出来的：`global-hotkey` 0.11.0 每 10 ms 调 `GetAsyncKeyState(vk)`，只跟踪主键，不跟踪修饰键。

对本项目的含义：原版默认口述快捷键是单独的右 Alt，这个插件绑不了，需要用 Win32 低级键盘钩子。

## 4. 窗口（`tauri` 2.13.0）

- 创建：`WebviewWindowBuilder::new(app, label, url)`，链式方法 `.always_on_top(true)`、`.transparent(true)`、`.decorations(false)`、`.skip_taskbar(true)`、`.visible(false)`、`.shadow(false)`、`.focused(false)`、`.focusable(false)`。注意是 `.focused(false)`；`focus()` 不带参数且自 1.2.0 起弃用。
- 运行期方法：`set_ignore_cursor_events(bool)`、`set_position(Position::Physical | Logical(..))`、`show()`、`set_always_on_top(bool)`、`cursor_position()`、`monitor_from_point(x, y)`。
- 透明窗口：在 `tauri.conf.json` 的窗口配置里写 `"transparent": true`（`app.macOSPrivateApi` 只对 macOS 有意义）。
- Windows 注意事项：加 `.no_redirection_bitmap(true)` 避免启动时白屏闪烁；`shadow(false)` 对有边框的窗口无效；无边框窗口用 `shadow(true)` 会出现 1 像素白边。

## 5. 托盘图标（Cargo feature `tray-icon`）

- `TrayIconBuilder::new()`，菜单 `Menu::with_items(app, &[&MenuItem::with_id(..), &CheckMenuItem::new(..)])`，`.show_menu_on_left_click(false)`，`.on_menu_event(..)`，`.on_tray_icon_event(..)` 匹配 `TrayIconEvent::Click { button: MouseButton::Left | Right, button_state: MouseButtonState::Up, .. }`。
- Windows 焦点问题：从托盘显示窗口时依次调用 `window.unminimize(); window.show(); window.set_focus();`（窗口不可见或最小化时 `set_focus()` 不起作用，而 `set_visible` 是异步派发的）。
- 图标：`Image::new`（RGBA）、`app.default_window_icon()`、`Image::from_bytes` / `Image::from_path`（PNG、ICO）。

## 6. 官方插件

| 插件 | 版本 | 用途 | 备注 |
| --- | --- | --- | --- |
| `single-instance` | 2.5.5 | 单实例运行 | 仅 Rust 侧 |
| `autostart` | 2.7.0 | 开机自启动 | |
| `clipboard-manager` | 2.5.0 | 读写文本、图片 | **不能用于剪贴板整体备份恢复**：Windows 上 `write_text` 会清空所有非文本格式；没有枚举任意格式、文件列表（`CF_HDROP`）、读取 HTML 的接口。需要自己写 Win32 代码 |
| `notification` | 2.8.1 | 系统通知 | |
| `store` | 2.5.1 | JSON 键值持久化 | |
| `opener` | 2.7.3 | 用系统默认程序打开链接或文件 | |
| `http` | 2.10.0 | Rust HTTP 客户端暴露给 JS | |
| `log` | 2.10.2 | 日志 | |
| `dialog` | 2.9.0 | 原生文件与消息对话框 | |
| `process` | 2.4.0 | 退出或重启进程 | |

## 7. 前后端通信

- `app.emit` / `app.emit_to` + JS `listen`：JSON 字符串经 JS eval 传入，异步监听下不保证顺序，文档说明不适合低延迟、高吞吐场景。
- `Channel`（Rust `tauri::ipc::Channel`，JS `new Channel()` 作为 `invoke` 参数传入）：有序的流式通道（JSON 小于 8192 字节时直接 eval）。每秒 30～60 个小事件应当用 `Channel`。
- JS `invoke` 调用 `#[tauri::command] async fn`，返回 Promise。

## 8. Rust 侧异步

- `tauri::async_runtime` 是单例 Tokio 运行时，`#[tauri::command] async fn` 运行在它上面，`reqwest`、`tokio-tungstenite` 可以直接用。
- 音频回调线程的两个问题：在非 Tokio 线程里调用 `tokio::spawn` 会 panic（没有 reactor）；在实时音频回调里直接 `emit` 或 `Channel::send` 会分配内存、序列化、加锁。正确做法是先经无锁或非阻塞队列转给 Tokio 任务。

## 9. Windows 打包

- NSIS 输出 `-setup.exe`；MSI 输出 `.msi`（WiX v3，只能在 Windows 上构建，需要 VBSCRIPT，默认 `InstallScope="perMachine"`）。
- NSIS 的 `installMode`：`"currentUser"`（默认，装到 `%LOCALAPPDATA%`，不需要管理员）、`"perMachine"`、`"both"`。
- 简体中文：NSIS `bundle.windows.nsis.languages: ["SimpChinese"]`；WiX `bundle.windows.wix.language: "zh-CN"`。
- 附加文件：`bundle.resources`（`BaseDirectory::Resource`）；`bundle.externalBin`（文件名需要 `-$TARGET_TRIPLE.exe` 后缀）。
- 签名（可选）：`certificateThumbprint` + `digestAlgorithm` + `timestampUrl`，或 `signCommand`。
- 输出路径：`bundle/nsis/{productName}_{version}_{arch}-setup.exe`、`bundle/msi/{productName}_{version}_{arch}_{language}.msi`。

## 10. 安装工具链（winget）

- Rust：`winget install --id Rustlang.Rustup`，然后 `rustup default stable-msvc`。
- C++ 生成工具：`winget install --id Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"`。
- 本机核对（2026-12-12）：`winget search` 确认包 `Microsoft.VisualStudio.2022.BuildTools` 17.14.46、`Rustlang.Rustup` 1.29.3、`Microsoft.EdgeWebView2Runtime` 158.0.4370.61（已安装）。

## 11. 对本项目最主要的风险

- 按住说话的快捷键：`tauri-plugin-global-shortcut` 绑不了单独的修饰键，松开检测只轮询主键。需要右 Alt 这类按键时用 Win32 `WH_KEYBOARD_LL` 钩子。
- 剪贴板：`clipboard-manager` 的 `write_text` 会清空非文本格式；恢复太快会与目标程序读剪贴板的时机冲突。
- 悬浮窗抢焦点：显示预览悬浮窗时必须 `.focused(false)`（或 `WS_EX_NOACTIVATE`），否则会在粘贴前把焦点从目标输入框抢走。
- WebView2 透明窗口：缺少 `no_redirection_bitmap(true)` 或无边框窗口开着阴影，会出现白屏闪烁或 1 像素边框。
- Windows 11 的 Smart App Control 开启时会拦截未签名的程序。

## 12. 未验证

- `RegisterHotKey` 是否阻止按键在各程序里的默认行为（例如松开 Alt 触发菜单焦点）。
- 多个 winget 同时安装时出现过“在工作源中找到以下包，请使用 --source 选项指定其中一个”（退出码 253），加 `--source winget` 重试。

## 13. 主要来源

- 前置条件：https://v2.tauri.app/start/prerequisites/
- 创建项目：https://v2.tauri.app/start/create-project/ ；项目结构：https://v2.tauri.app/start/project-structure/
- 全局快捷键：https://v2.tauri.app/plugin/global-shortcut/ ；JS 事件负载 https://github.com/tauri-apps/plugins-workspace/blob/v2/plugins/global-shortcut/guest-js/index.ts ；Windows 实现 https://github.com/tauri-apps/global-hotkey/blob/global-hotkey-v0.11.0/src/platform_impl/windows/mod.rs
- `RegisterHotKey`：https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerhotkey
- 窗口构建：https://github.com/tauri-apps/tauri/blob/tauri-v2.13.0/crates/tauri/src/webview/webview_window.rs
- 配置参考：https://v2.tauri.app/reference/config/
- 托盘：https://v2.tauri.app/learn/system-tray/
- 剪贴板插件：https://github.com/tauri-apps/plugins-workspace/blob/v2/plugins/clipboard-manager/src/desktop.rs ；arboard 的 Windows 实现 https://github.com/1Password/arboard/blob/master/src/platform/windows.rs
- 前端调用：https://v2.tauri.app/develop/calling-frontend/ ；https://v2.tauri.app/develop/calling-rust/ ；Channel 实现 https://github.com/tauri-apps/tauri/blob/tauri-v2.13.0/crates/tauri/src/ipc/channel.rs
- 异步运行时：https://github.com/tauri-apps/tauri/blob/tauri-v2.13.0/crates/tauri/src/async_runtime.rs
- Windows 安装包：https://v2.tauri.app/distribute/windows-installer/ ；签名 https://v2.tauri.app/distribute/sign/windows/
- Visual Studio 命令行参数：https://learn.microsoft.com/en-us/visualstudio/install/use-command-line-parameters-to-install-visual-studio ；工作负载标识 https://learn.microsoft.com/en-us/visualstudio/install/workload-component-id-vs-build-tools?view=vs-2022
