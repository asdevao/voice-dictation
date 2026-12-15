# 技术说明（tech.md）

| 版本 | 日期 | 说明 |
| --- | --- | --- |
| v1.0 | 2026-12-13 | 初版 |
| v1.1 | 2026-12-13 | 锁定 `windows = "0.62"`、有界钩子通道与 Tauri 声明式无焦点窗口配置 |

## 技术栈

| 层 | 选型 |
| --- | --- |
| 桌面框架 | Tauri v2（Rust 后端 + WebView2） |
| 后端 | Rust（MSVC 工具链）、tokio、cpal + rubato（`Fft`）、tokio-tungstenite（`native-tls`）、reqwest（`native-tls`）、rusqlite（bundled）、crossbeam-channel、`windows` 0.62 |
| 前端 | React 19、TypeScript（严格模式）、Vite、pnpm |
| 样式 | 手写 CSS + 语义化 CSS 变量；不使用 CSS 框架 |
| 图标 | lucide-react 与自绘 SVG |
| 测试 | cargo test、Vitest、Playwright |

完整选型理由与版本号见 `docs/design/architecture.md` 第 2 节。

## 开发环境

- Node v24.18.0、pnpm 12.16.1；bash 里调用 Rust 工具前执行 `export PATH="$HOME/.cargo/bin:$PATH"`。
- rustc 1.100.1（`stable-x86_64-pc-windows-msvc`）；Visual Studio 2022 Build Tools 17.14.46（MSVC 14.44.35207，Windows SDK 10.0.26100.0）。

## 常用命令

| 用途 | 命令 |
| --- | --- |
| 前端类型检查 | `pnpm typecheck` |
| 前端单元测试 | `pnpm test` |
| 前端构建 | `pnpm build` |
| 浏览器预览（模拟调用层） | `pnpm dev` |
| 界面验收 | `pnpm test:e2e` |
| Rust 检查 | `cd src-tauri && cargo fmt --check && cargo clippy -D warnings && cargo test` |
| 开发运行 | `pnpm tauri dev` |

## 工程约束

- 前后端接口以 `docs/design/ipc-contract.md` 为准；改动接口先改文档。
- 用户可见文字一律走 `src/i18n` 的双语文案；托盘与系统通知的文字走 `src-tauri/src/i18n.rs`。
- 服务地址、密钥、模型名只保存在本机数据库，可由环境变量 `VOICEDICTATION_*` 提供初始值；数据目录默认 `%APPDATA%\VoiceDictation\`，可用 `VOICEDICTATION_DATA_DIR` 覆盖。
- 网络请求遵循 `HTTP_PROXY` / `HTTPS_PROXY` / `NO_PROXY` 环境变量及 Windows 系统代理（`WinHttpGetIEProxyConfigForCurrentUser`），且始终开启 TLS 证书校验。
- 钩子回调里不做输入输出、不加锁；悬浮窗保持不抢焦点；粘贴前备份剪贴板并校验序列号。
- Rust 代码通过 `cargo fmt --check` 与 `cargo clippy -D warnings`；前端通过类型检查、单元测试与构建。
