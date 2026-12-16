# VoiceDictation 项目开发规范（AGENTS.md）

| 版本 | 日期 | 状态 |
| --- | --- | --- |
| v1.0 | 2026-12-12 | 已被 v1.1 取代 |
| v1.1 | 2026-12-13 | 已被 v1.2 取代 |
| v1.2 | 2026-12-13 | 已被 v1.3 取代 |
| v1.11 | 2026-12-16 | 生效；第 3 节新增“快捷键钩子与原始输入登记”“试听回放与收音阈值”两条规则 |
| v1.10 | 2026-12-16 | 已被 v1.11 取代；第 4 节补充 README 不设“与原版软件的关系”一节 |
| v1.9 | 2026-12-16 | 已被 v1.10 取代；第 4 节新增 README 的定位和写法 |
| v1.8 | 2026-12-16 | 已被 v1.9 取代；第 5 节“发布核对”补充发布类型的规则 |
| v1.7 | 2026-12-15 | 已被 v1.8 取代；第 5 节新增日志捕获测试的写法和发布核对 |
| v1.6 | 2026-12-15 | 已被 v1.7 取代；第 2 节新增“对外发布的安装包用 `pnpm release:build` 生成” |
| v1.5 | 2026-12-15 | 已被 v1.6 取代；写明界面文案不逐字照搬，原版对照资料不进仓库 |
| v1.4 | 2026-12-15 | 已被 v1.5 取代 |
| v1.3 | 2026-12-15 | 已被 v1.4 取代 |

本文件定义 `voice-dictation/` 项目的专属工程约束、开发流程与质量门禁。本文件与全局 `~/.config/opencode/AGENTS.md` 共同生效，项目内细节以本文件为准。

---

## 1. 清洁室与品牌规范
- 严禁复制任何第三方商业软件的源码、编译产物、字体文件、品牌名称或图片；代码、样式与图标独立编写。
- 界面文案自行撰写，不得逐字照搬原版软件的整句（“复制”“删除”“取消”这类通用功能词除外）。需要长句时先按含义自己写，再对照原版核对含义，不照抄。
- 图标统一使用 `lucide-react` 与自绘主题化 SVG（基于 `currentColor` 或语义 CSS 变量），确保浅色/深色主题无缝同步。
- 全部用户可见文本必须同时维护简体中文（`src/i18n/zh/`）与英文（`src/i18n/en/`），不允许出现纯单语硬编码界面文案。

## 2. 技术栈与包管理约束
- **包管理器**：前端一律使用 `pnpm`，严禁混用 `npm` / `yarn` 生成多余锁文件。
- **后端构建**：Rust + Tauri v2 + MSVC 工具链；确保 `cargo check`、`cargo test`、`cargo clippy` 全部通过。
- **cargo 必须在 PATH 中**：运行 `pnpm tauri dev`、`pnpm tauri build` 之前先执行 `export PATH="$HOME/.cargo/bin:$PATH"`，否则命令立即失败并报 `failed to run 'cargo metadata' command ... program not found`。
- **对外发布的安装包用 `pnpm release:build` 生成**（`scripts/build-release.mjs`）：rustc 会把每个源文件的路径写进可执行文件（panic 信息里要用），依赖库的路径以构建机的用户目录开头（`C:\Users\<user>\.cargo\registry\...`）。这个脚本通过环境变量给 rustc 加上路径前缀替换，再扫描构建产物，发现账户名、用户目录或其他本机信息时以非零退出码结束。`pnpm tauri build` 只用于本机自用，它的产物不要发布。
- **环境变量优先，拒绝硬编码**：
  - 数据目录支持 `VOICEDICTATION_DATA_DIR` 覆盖，默认使用系统标准应用数据目录（`dirs::data_dir()` / `%APPDATA%\VoiceDictation`）。
  - 网络请求统一遵循系统/环境变量代理设置（`HTTP_PROXY` / `HTTPS_PROXY`），不硬编码本地代理地址。
  - API Key 与服务地址仅存本地用户配置，不写入仓库或默认打包任何密钥。
- **真实逻辑验证，禁止绕过**：严禁在生产代码中塞入假数据（Mock 数据仅限 `src/bridge/mock/` 且仅在纯浏览器预览/Playwright 测试环境下生效，Tauri 运行时强制走真实 Rust 命令）。

## 3. 多窗口与 Windows 底层安全规则
- **低级输入钩子线程**：`WH_KEYBOARD_LL` / `WH_MOUSE_LL` 回调绝对禁止执行 I/O、锁竞争或耗时操作，只做轻量结构体构造与固定容量有界通道（`crossbeam-channel` `try_send`，零堆分配、绝不阻塞）投递，并过滤注入事件、快速放行 `WM_MOUSEMOVE`，防止触发 Windows 钩子超时摘除。
- **无焦点悬浮窗**：`recorder` 与 `toast-notice` 窗口必须在 `tauri.conf.json` 中声明 `focusable: false`、`skipTaskbar: true`、`transparent: true`、`noRedirectionBitmap: true`，显示时绝不抢占目标输入窗口焦点；鼠标穿透通过前端上报交互矩形、Rust 端切换 `set_ignore_cursor_events` 实现。
- **剪贴板安全**：自动粘贴前必须比对前台目标窗口句柄与提权状态，等待用户松开修饰键（不合成修饰键抬起），若存在无法安全备份的剪贴板格式不调用 `EmptyClipboard`，写入时附加 `ExcludeClipboardContentFromMonitorProcessing`、`CanIncludeInClipboardHistory` 与 `CanUploadToCloudClipboard = 0`，校验剪贴板序列号后再还原。
- **Windows Crate 版本一致**：`src-tauri/Cargo.toml` 中 `windows` 锁定为 `0.62`（与 `tauri 2.13.0` / `tao` / `cpal` 一致），严禁引入 `0.101` 导致 `HWND` 类型冲突。
- **快捷键钩子与原始输入登记**：`src-tauri/src/lib.rs` 里 `tauri::Builder::default()` 之后必须保留 `.device_event_filter(tauri::DeviceEventFilter::Always)`。Tauri 默认让窗口库为本进程登记原始输入，登记之后只要键盘焦点在本程序自己的窗口上，Windows 就不调用本进程的 `WH_KEYBOARD_LL`，用户在主窗口或设置窗口里操作时快捷键全部失效（2026-12-16 用探针程序在本机复现：默认登记时钩子收到 0 次，取消登记后 4 次全收到）。本程序不读取原始输入事件，不要改回默认值，也不要在别处调用 `RegisterRawInputDevices`。
- **引导期间的快捷键**：`toggle_from_external` 只有在“引导标志为真且主窗口可见”时才把快捷键触发的听写当作引导练习；主窗口被关闭按钮隐藏后，引导标志可能仍为真，这时必须按普通快捷键处理。
- **试听回放与收音阈值**：试听回放必须经过增益节点，增益按录音峰值归一到 0.7、最大 16 倍（`src/components/micTestPlayback.ts` 的 `computePlaybackGain`），不得把录音直接连到输出端；笔记本麦克风的底噪在归一化电平 0.10–0.13（归一化电平 =（dBFS + 60）/ 60，约 −54 到 −52 dBFS），所以判断“有声音”的阈值取 0.30（约 −42 dBFS，试音，`MIC_TEST_VOICE_LEVEL`）和 0.20（约 −48 dBFS，录音中的“声音有点轻”提示，`QUIET_LEVEL`），不得改回 0.05 或 0.02。
- **ASR 多段拼接与尾静音**：实时流式语音识别建连前缓冲至少 10 秒音频，结束时排空重采样器并补发至少 600 ms 尾部静音（绝不发文本结束帧）；句中停顿 ≥ 2 秒时可能提前产出多条 `final` 片段，后端状态机必须按序累加拼接，不得用后一条覆盖前一条。

## 4. 目录、临时文件与文档管理
- 所有一次性临时文件、调试脚本、临时截图与测试日志必须写入 `C:\Users\<user>\AppData\Local\Temp\opencode\.drafts/<会话id>/`，禁止在 `voice-dictation/` 内新建隐藏临时目录。
- 调研结论、架构决策与实施计划落盘在 `docs/` 下对应子目录，并标明版本号与更新日期。
- **README 的定位**：`README.md` 是给仓库访客看的项目介绍，顺序是简介、功能、界面预览、安装、快速开始、需要自己准备的服务、工作原理、技术栈、从源码构建、开发与测试、项目结构、已知限制、文档。README 不设“与原版软件的关系”一节。顶部不放版本表、工作进度和内部处理记录，文末只保留一行文档版本；版本历史和工作进度写进 `MEMORY.md` 和 `docs/work-log.md`。截图放在 `docs/images/`，用浏览器预览模式重新截取，截图里只出现示例数据，截完要逐张查看。
- **仓库是公开的**：提交到仓库的任何文件里都不得写入密钥、令牌、账号 ID、自己或单位内部服务的主机名与端口、带本机账户名的路径、设备 ID、音频设备的产品名称、本机工具的会话标识、本机安装的其他软件名称。需要提到时用占位符：`C:\Users\<user>\...`、`<已省略>`、`<识别服务地址>`。`tests/unit/publicContent.test.ts` 会检查其中可以自动识别的几类（随 `pnpm test` 运行），其余内容在提交前自查。
- **原版对照资料不进仓库**：从原版软件整理出的资料（文案对照表、视觉规范、样式数值、功能清单、逆向分析）只放在 `docs\local-reference\`，该目录已在 `.gitignore` 里，不得用 `git add -f` 加入；`tests/unit/publicContent.test.ts` 会检查它没有被跟踪。文档里引用这些资料时写本机路径即可。
- 删除文件必须优先请示并使用 `send2trash`，禁止随意强制杀进程。
- **子代理的文件访问范围**：只读子代理（`explorer`、`observer`）只能读取工作区 `C:\Users\<user>\Desktop` 之内的文件，会话临时目录它们读不到（返回 `Permission denied: external_directory`）。需要子代理查看的截图先生成到 `docs/verification/screenshots/<日期>/`，查看结束后作为验收证据保留或用 `send2trash` 清理。

## 5. 测试与交付验收要求
- **后端**：`cargo test` 必须覆盖 SQLite 迁移与 CRUD、热词替换/标点规则、热键解析与冲突判断、ASR 多段拼接逻辑。
- **前端**：`pnpm typecheck`、`pnpm test`、`pnpm build` 全部通过，零 TypeScript 错误。
- **端到端验收**：
  - Playwright 在浅色/深色双主题与中/英双语言下验证全部页面及悬浮窗渲染无错位、无控制台报错。
  - 在本机 Windows 真实构建运行 Tauri 应用，验证麦克风枚举、全局热键触发、无焦点悬浮胶囊弹出、实时流式语音识别与向真实编辑器自动粘贴闭环。
- **交付前复跑**：各批次交付后，orchestrator 在最终提交上重新运行 `pnpm typecheck`、`pnpm lint`、`pnpm test`、`node scripts/run-e2e.mjs`；Rust 源文件在上一次检查之后有改动时，重新运行 `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`。把命令、退出码和结果写进 `docs/verification/` 下的验收记录。
- **验收记录如实写边界**：浏览器里用模拟桥接层得到的结论只说明界面和交互；录音、识别连接、全局快捷键、粘贴、托盘、系统通知这些 Rust 侧行为没有在真实桌面上跑过之前，一律写“未验证”。
- **日志捕获测试的写法**：用 `tracing::subscriber::with_default` 在线程上临时装订阅器来捕获日志时，同一次测试里所有会发出事件的操作都必须在装了订阅器的线程上执行（统一走 `src-tauri/src/settings.rs` 的 `with_scoped_subscriber`）。tracing-core 0.1.30 到 0.1.37 有一个缺陷：没有订阅器的线程第一次登记某个日志调用点时，会把“不记录”缓存到整个进程，之后别的测试在同一调用点发出的日志就收不到，表现为单独运行通过、并行运行时失败。上游问题见 tokio-rs/tracing 的 #3611、#2874、#2400。
- **发布核对**：创建发布之后，从公开的下载地址把安装包下载回来比对 SHA-256，并通过 GitHub 接口确认分支、标签、`main` 上的提交数量、发布状态和附件摘要；带原始内容的本地备份分支不得推送。发布默认标记为正式发布，因为仓库首页只列出正式发布，预发布版本在首页看不到；没有完成的验收项写进发布说明。核对首页是否显示发布时，要用浏览器渲染后的页面，因为首页右侧这一栏的内容由脚本填充，页面源码里没有。
