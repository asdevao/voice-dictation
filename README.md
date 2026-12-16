# VoiceDictation

[![Release](https://img.shields.io/github/v/release/asdevao/voice-dictation?label=Release)](https://github.com/asdevao/voice-dictation/releases/latest) [![Platform](https://img.shields.io/badge/平台-Windows%2010%20%2F%2011-0078D6)](https://github.com/asdevao/voice-dictation/releases/latest) [![Tauri](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)](https://tauri.app/) [![React](https://img.shields.io/badge/React-19-61DAFB?logo=react&logoColor=black)](https://react.dev/)

Windows 桌面语音输入工具。按一下快捷键开始说话，再按一下结束，说出的内容经过整理后自动输入到光标所在位置；也可以说出中文，直接得到外语译文。全部数据保存在本机。

> 语音识别和文字润色要连接你自己搭建或购买的服务。本项目只包含客户端，不提供这些服务，也不附带任何服务地址和密钥。使用前请先看[需要自己准备的服务](#需要自己准备的服务)。

![主窗口](docs/images/main-window.png)

## 功能

### 语音输入

- **语音口述**：按一下快捷键开始，再按一下结束。识别结果经过润色后自动输入到光标所在位置。
- **语音翻译**：说出中文，直接输出目标语言的译文。目标语言可以从 125 种语言里搜索选择。
- **实时预览**：录音时同步显示识别出的文字，可以关闭。
- **智能润色**：整理口头表达和标点，可以选择省略句末句号。
- **自动粘贴**：结果自动填入当前输入框，在终端等程序里使用对应的粘贴快捷键。当前窗口不能输入时，改为显示结果卡片，并把内容复制到剪贴板。
- **句中停顿**：说到一半停顿一下，前后两段内容仍然合并成一条结果。
- **快捷键**：支持键盘组合键、鼠标中键和侧键，每个动作最多设置 3 组。

### 工作台

- **历史记录**：按类型筛选、搜索、查看原文和译文、复制、重试失败的记录、批量删除、导出为 Word 文档；录音可以保存到本机。
- **使用情况**：本周输入字数、使用时长、使用次数、平均速度、累计字数，以及每天的使用记录图。
- **词典**：保存专有名词和常用词。可以单个添加、编辑、删除，也可以从文本文件批量导入（每行一个词）。

### 应用

- 浅色、深色主题，或者跟随系统。
- 简体中文和 English 两种界面语言。
- 开机自动启动。关闭主窗口后程序驻留在系统托盘，可以从托盘菜单直接开始口述或翻译。
- 麦克风设备选择和试音。录音时可以静音其他程序的声音。
- 首次启动时有分步引导。
- 服务配置页可以测试连接，诊断页可以查看日志。

## 界面预览

**历史记录**

<img src="docs/images/history.png" alt="历史记录" width="780" />

**设置**

<img src="docs/images/settings.png" alt="设置" width="560" />

**录音条**：录音时屏幕上会显示一个悬浮的录音条，左边是语音口述，右边是语音翻译。

| 录音条：语音口述 | 录音条：语音翻译 |
| --- | --- |
| ![录音条：语音口述](docs/images/recorder-dictate.png) | ![录音条：语音翻译](docs/images/recorder-translate.png) |

**结果卡片**：当前窗口不能输入时，录音条上方会显示结果卡片，内容同时复制到剪贴板。

<img src="docs/images/recorder-result.png" alt="不能自动输入时显示的结果卡片" width="440" />

截图在浏览器预览模式下截取，其中的文字和记录是示例数据。

## 安装

1. 系统要求：Windows 10 或 Windows 11（x64）。程序运行需要 WebView2 运行时，这两个系统一般已经自带；缺少时安装程序会自动下载。
2. 在 [Releases](https://github.com/asdevao/voice-dictation/releases/latest) 下载 `VoiceDictation_<版本>_x64-setup.exe`。
3. 运行安装程序。程序只为当前用户安装。

安装包没有数字签名。第一次运行时如果 Windows 显示“已保护你的电脑”，点“更多信息”，再点“仍要运行”。

## 快速开始

1. 启动程序，按引导完成首次设置：选择麦克风并试音，试用一次口述和一次翻译。
2. 打开“设置 → 服务配置”，填写语音识别和大语言模型两项服务的地址与凭据，点“测试连接”确认可用。
3. 把光标放到要输入的位置，按 `右 Alt` 开始说话，再按 `右 Alt` 结束，文字会自动输入到光标所在位置。

默认快捷键：

| 动作 | 默认快捷键 | 说明 |
| --- | --- | --- |
| 口述 | `右 Alt` | 识别并润色后输入 |
| 翻译 | `右 Alt + 右 Shift` | 输出目标语言的译文 |
| 取消 | `Esc` | 放弃本次录音 |

快捷键可以在“设置 → 快捷键”里修改。程序运行期间这些快捷键在所有程序里都有效。如果其他语音输入软件使用了相同的按键，两者会冲突，需要关掉其中一个，或者修改快捷键。

## 需要自己准备的服务

### 语音识别服务

- **用途**：把语音转成文字。
- **接口要求**：WebSocket 连接。上行发送 16 kHz、单声道、16 位的 PCM 数据，每帧 40 ms（1280 字节），不带文件头。下行接收 JSON 文本，包含 `result` 和 `errCode` 两个字段。协议细节见 [`src-tauri/src/asr/dotc.rs`](src-tauri/src/asr/dotc.rs)。

### 大语言模型服务

- **用途**：润色口述内容，生成译文。
- **接口要求**：OpenAI 兼容的对话接口。

### 配置方法

在“设置 → 服务配置”里填写，或者在启动程序前设置下面的环境变量。设置页留空的字段，程序启动时会从环境变量读取：

| 环境变量 | 内容 |
| --- | --- |
| `VOICEDICTATION_ASR_URL` | 识别服务的 WebSocket 地址 |
| `VOICEDICTATION_ASR_USER_ID` | 识别服务的用户标识 |
| `VOICEDICTATION_ASR_TOKEN` | 识别服务的令牌 |
| `VOICEDICTATION_LLM_BASE_URL` | 大语言模型接口的地址 |
| `VOICEDICTATION_LLM_API_KEY` | 接口密钥 |
| `VOICEDICTATION_LLM_POLISH_MODEL` | 润色使用的模型名 |
| `VOICEDICTATION_LLM_TRANSLATE_MODEL` | 翻译使用的模型名 |

凭据只保存在本机的设置里。网络请求遵循系统的代理设置。使用时请注意：识别服务会收到你的录音，大语言模型服务会收到识别出的文字，请只用你信任的服务。

## 工作原理

```text
按下快捷键 → 预先连接识别服务 → 录音 → 流式识别 → 润色或翻译 → 输入到光标位置
```

1. 按下快捷键时，程序预先建立到识别服务的连接，缩短开始说话后的等待。
2. 录音以 16 kHz 单声道采集，边录边发送。中间结果实时显示在录音条上，最终结果按句拼接成完整内容。
3. 录音结束后，文字交给大语言模型润色或翻译。
4. 结果粘贴到开始录音时的输入位置。粘贴之前程序会备份剪贴板里原有的内容，粘贴完成后恢复。
5. 录音期间可以选择静音其他程序的声音，结束后恢复原来的状态。

## 技术栈

| 层 | 选型 |
| --- | --- |
| 桌面框架 | Tauri 2（Rust） |
| 界面 | React 19、TypeScript、Vite，图标使用 `lucide-react` |
| 本地数据 | SQLite（`rusqlite`，随程序一起编译） |
| 音频 | `cpal` 采集，`rubato` 重采样到 16 kHz，`hound` 写 WAV 文件 |
| 网络 | `tokio-tungstenite` 连接流式识别服务，`reqwest` 调用 OpenAI 兼容接口 |
| 测试 | Vitest（单元测试）、Playwright（端到端测试）、`cargo test` |

## 从源码构建

| 软件 | 版本 | 说明 |
| --- | --- | --- |
| Node.js | 24 | |
| pnpm | 12 | 版本号写在 `package.json` 的 `packageManager` 字段 |
| Rust | 1.92 以上 | 用 rustup 安装 |
| Visual Studio 2022 Build Tools | 17.14 | 安装“使用 C++ 的桌面开发”工作负载 |
| WebView2 运行时 | | 运行应用需要 |

```bash
pnpm install --frozen-lockfile
export PATH="$HOME/.cargo/bin:$PATH"   # 让 cargo 可以被找到

pnpm tauri build        # 生成可执行文件和安装包
pnpm release:build      # 对外发布时使用：另外检查产物里有没有构建机的账户信息，并打印安装包的 SHA-256
```

可执行文件在 `src-tauri/target/release/voice-dictation.exe`，安装包在 `src-tauri/target/release/bundle/nsis/`。

## 开发与测试

```bash
pnpm dev          # 在浏览器里预览界面，使用模拟数据，不能录音和粘贴
pnpm tauri dev    # 运行真实的桌面应用

pnpm typecheck    # TypeScript 类型检查
pnpm lint         # ESLint
pnpm test         # 单元测试
pnpm test:e2e     # 端到端测试
```

```bash
cd src-tauri
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

浏览器预览的地址是 `http://127.0.0.1:1420/`。地址里加 `?window=settings` 可以打开设置窗口，其他取值是 `recorder`、`language-picker`、`toast-notice`；不带参数是主窗口，主窗口可以用 `?page=history` 这样的参数直接打开某个页面。

`pnpm tauri dev` 启动的应用会注册全局快捷键、安装键盘钩子并使用麦克风，运行时需要有人在电脑前。

`scripts/run-real-machine.ps1` 用来在真机上启动调试版：它把数据目录指向一个临时文件夹，不影响正式数据。参数说明见脚本开头的注释。

## 项目结构

```text
src/                 前端（React + TypeScript）
  bridge/            前端与 Rust 之间的调用层；mock/ 是浏览器预览用的模拟实现
  windows/           各个窗口：main（工作台）、settings、recorder、language-picker、toast-notice
  i18n/              简体中文（zh/）和英文（en/）文案
src-tauri/           Rust 侧
  src/asr/           流式识别协议
  src/audio/         采集与重采样
  src/dictation.rs   一次听写的完整流程
  src/processor/     润色、翻译、标点规则
  src/net/           WebSocket 与 HTTP 客户端、代理设置
  src/win32/         快捷键钩子、剪贴板与粘贴、音频静音、窗口定位
  src/db/            历史、词典、设置、使用情况的存取
  src/commands/      提供给前端调用的命令
  src/tray.rs        系统托盘
tests/unit/          单元测试
tests/e2e/           端到端测试
docs/                设计、调研、验收记录
```

## 已知限制

- 真机验收还没有完成。全局快捷键、识别结果的准确性和自动粘贴在不同程序里的表现还在逐项验证。遇到问题请提 Issue，并附上“设置 → 诊断”里的日志。
- 只支持 Windows。
- 安装包没有数字签名。
- 不包含账号系统、在线更新和多设备同步。

## 文档

| 文档 | 内容 |
| --- | --- |
| [`docs/design/architecture.md`](docs/design/architecture.md) | 架构设计 |
| [`docs/design/ipc-contract.md`](docs/design/ipc-contract.md) | 前端与 Rust 侧的调用约定 |
| [`docs/research/`](docs/research) | 可行性评估和技术调研 |
| [`docs/verification/`](docs/verification) | 浏览器环境下的界面验收记录、真机验收计划 |
| [`docs/work-log.md`](docs/work-log.md) | 开发过程的工作记录 |
| [`AGENTS.md`](AGENTS.md)、[`MEMORY.md`](MEMORY.md) | 给 AI 编程助手用的开发规范和项目记忆 |

## 与原版软件的关系

本项目的功能范围和界面布局参考了“网易叭哥说”Windows 版 1.3.1。代码、样式和图标都是独立编写的，界面文案也是自行撰写。本项目与该软件的开发商没有关系，仓库里不包含该软件的任何资源文件。

---

文档版本 v1.2（2026-12-16）。版本的修改历史见提交记录。
