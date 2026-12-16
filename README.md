# VoiceDictation（Windows 语音输入工具）

**下载安装包：[VoiceDictation_0.1.0_x64-setup.exe](https://github.com/asdevao/voice-dictation/releases/download/v0.1.0/VoiceDictation_0.1.0_x64-setup.exe)**（Windows 10 / 11 x64，约 5.5 MB，只为当前用户安装，没有数字签名）。发布说明和校验值见 [v0.1.0 发布页](https://github.com/asdevao/voice-dictation/releases/tag/v0.1.0)。

| 版本 | 日期 | 状态 |
| --- | --- | --- |
| v0.8 | 2026-12-16 | 草稿；开头新增安装包下载链接，第 2 节写明 `v0.1.0` 已改为正式发布 |
| v0.7 | 2026-12-15 | 已被 v0.8 取代；第 2 节更新真机运行情况并加发布页地址，第 8 节新增发布用构建命令 |
| v0.6 | 2026-12-15 | 已被 v0.7 取代 |
| v0.5 | 2026-12-15 | 已被 v0.6 取代 |
| v0.4 | 2026-12-15 | 已被 v0.5 取代 |
| v0.3 | 2026-12-13 | 已被 v0.4 取代 |
| v0.2 | 2026-12-13 | 草稿，新增 6.3 启动脚本 |
| v0.1 | 2026-12-13 | 草稿，随开发进度更新 |

## 1. 项目说明

Windows 桌面语音输入工具，个人自用。

- **口述**：按快捷键（默认右 Alt）开始说话，再按一次结束，识别出的文字经过润色后自动粘贴到当前光标位置。
- **翻译**：按快捷键（默认右 Alt + 右 Shift）说话，译文（默认英语）自动粘贴到当前光标位置。
- 附带工作台（首页、历史记录、使用情况、词典）、设置窗口、系统托盘和中英双语界面。

功能范围和界面以“网易叭哥说”Windows 版 1.3.1 为对照。代码、样式和图标独立编写；界面文案自行撰写，不逐字照搬原版整句（“复制”“取消”这类通用功能词除外）。从原版整理的对照资料只保存在本机的 `docs\local-reference\` 目录，不随仓库发布；调研记录在 `docs/research/`。本项目只包含本机客户端：

- 语音识别和文字润色使用用户自己配置的服务（见第 9 节），配置保存在本机，仓库里没有任何服务地址或密钥；
- 不包含账号、计费、在线更新、手机版下载入口和桌宠。

## 2. 当前状态（2026-12-16）

- 设计文档、前端代码、Rust 侧代码已经写完；对照清单列出的 49 条界面偏差已全部修改（2026-12-13，见 `docs/design/ui-parity-review-2026-12-13.md` 第 5 节）。
- 浏览器环境下的检查已通过：类型检查、代码规范检查、单元测试（2026-12-15：11 个文件 119 项）、端到端测试（63 项）全部通过；截图逐张查看的记录在 `docs/verification/browser-acceptance-2026-12-13.md`。
- 安装包已发布在 GitHub 发布页：`https://github.com/asdevao/voice-dictation/releases/tag/v0.1.0`（正式版本，没有数字签名）。
- 真机运行情况（2026-12-14）：安装后的程序启动正常，主窗口、托盘和全局快捷键触发录音在真实桌面上观察到。当时选错了录音设备，**识别结果和自动粘贴还没有在真实桌面上验证过**。
- 真机验收的步骤和通过标准在 `docs/verification/real-machine-test-plan.md`，还没有逐项执行。
- 开发过程中每个批次做了什么、验证结果如何，记录在 `docs/work-log.md`。

## 3. 技术栈

| 层 | 内容 |
| --- | --- |
| 桌面框架 | Tauri 2（Rust） |
| 界面 | React 19、TypeScript、Vite、`lucide-react` 图标 |
| 本地数据 | SQLite（`rusqlite` 0.44，自带编译），数据目录见第 9 节 |
| 音频 | `cpal` 采集、`rubato` 重采样到 16 kHz、`hound` 写 WAV |
| 网络 | `tokio-tungstenite` 连流式识别服务，`reqwest` 调用 OpenAI 兼容接口 |
| 测试 | Vitest（单元测试）、Playwright（端到端测试）、`cargo test` |

## 4. 环境要求

| 软件 | 版本 | 说明 |
| --- | --- | --- |
| Node.js | 24 | 本机实测 v24.18.0 |
| pnpm | 12 | 本机实测 12.16.1（`package.json` 的 `packageManager` 字段） |
| Rust | 1.92 以上 | Tauri 2.13 的要求；本机实测 1.100.1，用 rustup 安装 |
| Visual Studio 2022 Build Tools | 17.14 | 勾选“使用 C++ 的桌面开发”工作负载 |
| WebView2 运行时 | 任意近期版本 | Windows 10 / 11 一般自带 |

在 bash 里使用 Rust 工具链前确认 `~/.cargo/bin` 在 `PATH` 中（`export PATH="$HOME/.cargo/bin:$PATH"`）。

## 5. 安装依赖

```bash
pnpm install --frozen-lockfile
```

Rust 依赖在第一次编译时由 cargo 自动下载（`src-tauri/Cargo.lock`）。

## 6. 开发

### 6.1 只在浏览器里看界面

```bash
pnpm dev
```

打开 `http://127.0.0.1:1420/`。地址带不同的参数进入不同窗口：`?window=settings`（设置）、`?window=recorder`（录音条）、`?window=language-picker`、`?window=toast-notice`，不带参数是主窗口。浏览器里没有 Tauri 运行时，数据由模拟实现提供（`src/bridge/mock/`），可以查看界面和交互，不能录音、识别和粘贴。

### 6.2 运行真实的桌面应用

Tauri 命令行工具（`@tauri-apps/cli`）已经在开发依赖里，`pnpm install` 之后可以直接运行：

```bash
export PATH="$HOME/.cargo/bin:$PATH"
pnpm tauri dev
```

`pnpm tauri dev` 会启动前端开发服务器、编译 Rust 侧并打开应用。注意：应用启动后会注册全局快捷键并安装键盘钩子，和原版“网易叭哥说”同时运行会冲突（两者默认都用右 Alt）。

### 6.3 用启动脚本运行调试版（真机验收用）

`scripts\run-real-machine.ps1` 启动已经编译好的调试版 `src-tauri\target\debug\voice-dictation.exe`，并自动完成三件事：

- 从 `C:\Users\<user>\Desktop\livekit-demo\agent\agent.py` 读取识别与润色服务的地址和凭据，只在本机运行时读取，通过环境变量传给应用，不写入本仓库；
- 把数据目录指到 `C:\Users\<user>\AppData\Local\Temp\opencode\.drafts\voice-dictation-acceptance\data`，不碰正式数据；
- `127.0.0.1:1420` 上没有网页开发服务器时，启动一个。

```powershell
# 只显示配置，不启动
powershell -ExecutionPolicy Bypass -File scripts\run-real-machine.ps1 -DryRun
# 启动
powershell -ExecutionPolicy Bypass -File scripts\run-real-machine.ps1
```

可选参数：`-DataDir`（数据目录）、`-ExePath`（要运行的可执行文件）、`-SkipDevServer`（不启动网页开发服务器，安装包安装后的版本用这个）、`-LivekitAgentDir`（`agent.py` 所在目录）。运行前先确认第 7 节的检查都通过。

## 7. 检查与测试

```bash
pnpm typecheck     # TypeScript 类型检查
pnpm lint          # ESLint
pnpm test          # Vitest 单元测试
pnpm test:e2e      # Playwright 端到端测试（脚本自己启动并关闭开发服务器）
pnpm test:e2e tests/e2e/main.spec.ts --grep "home"   # 只跑一部分

cd src-tauri
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

端到端测试只在一个开发服务器上串行运行；同一台机器上同时开两个 Vite 开发服务器会被 Vite 拦截。

本仓库是公开的。`pnpm test` 里的 `tests/unit/publicContent.test.ts` 会在文档或源码中出现下列内容时失败：带本机账户名的路径、电子邮箱、非本机回环地址的 IP、32 位十六进制字符串、Windows 账户标识、音频设备 ID、本机工具的会话标识。写文档时用 `C:\Users\<user>\`、`<已省略>` 这类占位符代替真实值。

## 8. 构建

```bash
export PATH="$HOME/.cargo/bin:$PATH"
pnpm tauri build --no-bundle   # 只生成可执行文件：src-tauri/target/release/voice-dictation.exe
pnpm tauri build               # 另外生成安装包：src-tauri/target/release/bundle/nsis/VoiceDictation_<版本>_x64-setup.exe
```

`cargo` 不在 `PATH` 里时 `pnpm tauri build` 会立即报 `failed to run 'cargo metadata' command ... program not found`，所以先执行第一行。第一次完整构建会下载 NSIS 并编译全部依赖，本机实测约 4 分钟。

对外发布的安装包用下面的命令生成。它多做两件事：把 rustc 写进可执行文件的源文件路径里的用户目录替换掉（否则构建机的账户名会出现在可执行文件里）；构建结束后扫描产物里有没有账户名和用户目录，有就报错退出。

```bash
export PATH="$HOME/.cargo/bin:$PATH"
pnpm release:build             # 生成可执行文件和安装包，并打印安装包的 SHA-256
```

## 9. 数据目录与服务配置

### 9.1 数据目录

默认在 `%APPDATA%\VoiceDictation`，下设 `data/`（`app.db` 数据库、被静音的音频会话记录）、`audio/`（录音文件）、`logs/`。环境变量 `VOICEDICTATION_DATA_DIR` 可以把数据目录改到别处（测试时建议指向临时目录，避免影响正式数据）。

### 9.2 识别与润色服务

应用需要两类服务：

1. **流式语音识别**：通过 WebSocket 发送 16 kHz 单声道 16 位 PCM，接收中间结果和最终结果；
2. **文字润色 / 翻译**：OpenAI 兼容的对话接口。

配置方式二选一：

- 在设置窗口的“服务配置”页填写，点“测试连接”确认可用；
- 启动前设置环境变量：

| 环境变量 | 内容 |
| --- | --- |
| `VOICEDICTATION_ASR_URL` | 识别服务的 WebSocket 地址 |
| `VOICEDICTATION_ASR_USER_ID` | 识别服务的用户标识 |
| `VOICEDICTATION_ASR_TOKEN` | 识别服务的令牌 |
| `VOICEDICTATION_LLM_BASE_URL` | 润色 / 翻译接口的地址 |
| `VOICEDICTATION_LLM_API_KEY` | 接口密钥 |
| `VOICEDICTATION_LLM_POLISH_MODEL` | 润色使用的模型名 |
| `VOICEDICTATION_LLM_TRANSLATE_MODEL` | 翻译使用的模型名 |

网络请求遵循系统的代理设置（`HTTP_PROXY` / `HTTPS_PROXY`）。密钥只放在本机配置或环境变量里，不写进仓库。

## 10. 目录结构

```
src/                      前端（React + TypeScript）
  bridge/                 前端与 Rust 侧之间的调用层；mock/ 是浏览器预览用的模拟实现
  windows/                各窗口：main（工作台）、settings、recorder、language-picker、toast-notice
  i18n/                   简体中文（zh/）和英文（en/）文案
  components/ hooks/ styles/ types/
src-tauri/                Rust 侧
  src/dictation.rs        一次听写的完整流程（预热、录音、识别、润色、粘贴）
  src/processor/          润色、翻译、标点规则
  src/net/                WebSocket 与 HTTP 客户端、代理
  src/win32/              快捷键钩子、剪贴板与粘贴、音频静音、窗口定位、界面自动化
  src/db/                 历史、词典、设置、使用情况的存取
  src/commands/           提供给前端调用的命令
  src/tray.rs windows.rs shutdown.rs logging.rs ...
  capabilities/           Tauri 权限声明
  tauri.conf.json
tests/unit/               单元测试
tests/e2e/                端到端测试
scripts/run-e2e.mjs       端到端测试启动脚本
scripts/run-real-machine.ps1   真机验收用的启动脚本（读取本机服务配置后启动调试版）
docs/                     设计、调研、验收、工作记录（见第 11 节）
.kiro/specs/              需求、设计、任务清单
```

## 11. 文档索引

| 文档 | 内容 |
| --- | --- |
| `AGENTS.md` | 本项目的开发规范 |
| `MEMORY.md` | 关键决策、环境基线、已知问题 |
| `.kiro/specs/windows-voice-dictation-v1/` | `requirements.md`（需求）、`design.md`、`tasks.md`（任务清单与进度） |
| `docs/design/architecture.md` | 架构设计 |
| `docs/design/ipc-contract.md` | 前端与 Rust 侧的调用约定 |
| `docs/design/ui-parity-review-2026-12-13.md` | 界面对照检查结论 |
| `docs/design/i18n/` | 翻译目标语种表（`target-languages.json`） |
| `docs/research/` | 可行性评估、各项技术调研 |
| `docs/local-reference/`（仅本机，已被 `.gitignore` 忽略，不随仓库发布） | 从原版界面整理的对照资料：视觉规范、颜色数值、文案对照表、功能清单、逆向分析、桌宠评估 |
| `docs/verification/real-machine-test-plan.md` | 真机验收计划 |
| `docs/verification/browser-acceptance-2026-12-13.md` | 浏览器环境下的界面验收记录（检查命令、截图清单、没有验证的内容） |
| `docs/work-log.md` | 工作记录 |
