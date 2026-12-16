# 语音听写应用（工作名 VoiceDictation）系统架构设计文档

| 版本 | 日期 | 状态 | 说明 |
| --- | --- | --- | --- |
| v1.0 | 2026-12-12 | 已被 v1.1 取代 | 初稿 |
| v1.1 | 2026-12-12 | 已被 v1.2 取代 | 修正语音识别服务描述、快捷键触发方式、设置分类；移除桌面伙伴 |
| v1.4 | 2026-12-16 | 生效 | 6 节补充：本进程登记原始输入后，窗口有焦点时收不到低级键盘钩子事件的原因与处理 |
| v1.3 | 2026-12-15 | 已被 v1.4 取代 | 1.1 节写明界面文案不逐字照搬，原版对照资料只保存在本机 |
| v1.2 | 2026-12-13 | 已被 v1.3 取代 | 落实架构评审全部 P0/P1 意见：`windows` 锁定 0.62、Tauri 声明式无焦点窗口、有界钩子通道与单修饰键规则、建连前音频缓冲与尾静音、WebSocket 代理与 TLS、剪贴板安全与修饰键等待、静音崩溃恢复、风险前置顺序 |

---

## 1. 项目定位与边界

本项目是一款独立编写、数据全部保存在本机的 Windows 桌面语音输入软件。功能范围参照对原版商业软件（网易叭哥说 v1.3.1，以下简称“原版”）的逆向调研结论（调研记录见 `docs/research/` 目录；从原版整理的功能清单与文案对照资料只保存在本机 `docs\local-reference\`，不随仓库发布），目标是在个人自用场景下做到与原版一致的功能和交互：实时语音听写、智能润色、语音翻译、全局快捷键与鼠标键触发、后台不抢焦点的悬浮录音条、自动粘贴与剪贴板恢复、历史记录、个人词典、用量统计、中英双语界面、浅色与深色主题、系统托盘、独立设置窗口。

### 1.1 独立实现原则
- 不复制原版的任何 JavaScript、Rust、CSS、字体文件、品牌名称或图片素材。原版的解包文件只用于阅读和分析；从原版整理出的对照资料（文案对照表、视觉规范、样式数值、功能清单）只保存在本机 `docs\local-reference\`，不随仓库发布，仅作为功能与含义的核对依据。
- 界面文案自行撰写并写入本项目的双语文案文件，不逐字照搬原版整句（“复制”“删除”这类通用功能词除外）；与原版品牌名相关的文案不进入本项目。
- 图标使用 `lucide-react` 的线性图标加少量自绘 SVG，颜色跟随主题变量。
- 产品名称暂用工作名 VoiceDictation（中文显示名“语音听写”），集中定义在一个常量文件里，改名时只改这一处。

### 1.2 与原版的差异（由“个人自用、数据在本机”决定）

| 原版能力 | 本项目的处理 | 原因 |
| --- | --- | --- |
| 账号登录、昵称头像 | 不做 | 本机单用户，没有账号体系 |
| 云端历史同步 | 不做 | 历史记录全部存本地 SQLite |
| 周额度、设备数量限制、计费 | 不做 | 没有服务端 |
| 软件在线更新、活动弹窗、手机版下载入口 | 不做 | 没有发布渠道 |
| 意见反馈表单 | 改为“诊断”页：连接测试、查看与导出日志 | 无人接收反馈，但排障需要日志 |
| 桌面伙伴（桌宠） | 不做 | 用户已确认去掉（调研结论：纯装饰，无独有功能） |
| 语音问答模式 | 不做 | 原版 v1.3.1 已禁用该模式 |
| 云端专业词典 | 改为本地词典；润色时把词表写入提示词 | 没有服务端 |
| 自动热词学习（服务端推荐） | 改为本机规则：比较粘贴文本与用户修改后的文本，提取新增词 | 没有服务端 |
| 识别与润色服务由原厂提供 | 语音识别复用 `livekit-demo` 项目已接入的流式识别服务；润色与翻译使用 OpenAI 兼容接口 | 用户指定复用 |

### 1.3 服务配置原则
- 不在代码仓库里写入任何地址凭据或密钥。服务地址、密钥、模型名保存在本机配置（设置页“服务配置”写入本地数据库）；当数据库字段为空时，支持读取环境变量（`VOICEDICTATION_ASR_URL`、`VOICEDICTATION_ASR_USER_ID`、`VOICEDICTATION_ASR_TOKEN`、`VOICEDICTATION_LLM_BASE_URL`、`VOICEDICTATION_LLM_API_KEY`）便于本机测试。
- 网络请求遵循环境变量与系统代理设置（`HTTP_PROXY` / `HTTPS_PROXY` / `ALL_PROXY` / `NO_PROXY` 及 WinHTTP 系统代理）。`reqwest` 原生支持环境变量代理；`tokio-tungstenite` 不自带代理逻辑，由独立网络辅助模块实现 HTTP CONNECT 隧道后再执行 TLS 握手。全部 HTTPS/WSS 连接始终开启 TLS 证书校验，严禁跳过校验。
- 所有数据（设置、历史、词典、用量、录音音频）保存在 `%APPDATA%\VoiceDictation\`，可用环境变量 `VOICEDICTATION_DATA_DIR` 覆盖。

---

## 2. 技术栈选型

版本号是 2026-12-12/13 在 crates.io 与 npm 上核对到的最新稳定版本；初始化工程时如果出现依赖兼容问题，按实测结果锁定并在本节更新。

| 层级 | 选型 | 版本 | 选择理由 | 成熟度与风险 |
| --- | --- | --- | --- | --- |
| 桌面框架 | Tauri v2（Rust 侧 `tauri`、前端 `@tauri-apps/api`、构建工具 `@tauri-apps/cli`） | 2.13.0 | 安装包小、内存占用低；原生支持多窗口、系统托盘、WebView2；Rust 后端可以直接调用 Win32 接口 | 下载量 5 千万以上；无焦点透明悬浮窗优先使用 Tauri 2.13.0 `WindowConfig` 声明式配置，实机验证结果见阶段 2/3 |
| 后端语言与工具链 | Rust（rustc 1.100.1）+ Visual Studio 2022 Build Tools（MSVC 14.44，Windows SDK 10.0.26100.0） | 已在本机安装并验证可编译运行 | 音频采集与键盘钩子没有垃圾回收停顿 | 已就绪 |
| 前端 | React 19.3.1、TypeScript、Vite、pnpm 12.16.1 | 初始化时实测锁定 | 一套前端代码按 URL 参数渲染多个窗口；组件生态完整 | `typescript`、`vite` 与插件、测试工具的兼容性在初始化时锁定 |
| 图标 | `lucide-react` 1.91.0 + 自绘 SVG | — | 线性风格统一，颜色跟随 `currentColor` | — |
| 音频采集与重采样 | `cpal` 0.18.2、`rubato` 5.1.1（`Fft` 重采样器）、`hound` 3.5.1 | 见左 | WASAPI 以设备原生采样率采集并混音为单声道，用 `rubato 5.1.1` `Fft` 重采样到 16 kHz 单声道 16 位小端；WAV 读写 | `rubato 5.1.1` 已移除 `SincFixedIn`，统一使用 `Fft` 重采样器；详参 `docs/research/2026-12-12-rust-audio-and-websocket.md` |
| 网络 | `tokio` 1.54.2、`tokio-tungstenite` 0.30.0（`native-tls`）、`reqwest` 0.13.5（`native-tls`） | 见左 | 统一 TLS 栈（`native-tls`），始终校验服务器证书；WebSocket 经自建 HTTP CONNECT 代理辅助层连接 | — |
| 本地存储与通道 | `rusqlite` 0.44.0（`bundled`）、`crossbeam-channel` 0.5 | 见左 | 单文件数据库，WAL 模式；`crossbeam-channel` 提供预分配固定容量的非阻塞有界通道 | 数据库连接不实现 `Sync`，统一在 `spawn_blocking` 或专用数据库线程内访问；首版搜索用 `LIKE`，不用无中文分词的 FTS5 |
| Windows 接口 | `windows` **0.62** | 见左 | 与 `tauri 2.13.0` / `tao 0.38.0` / `wry 0.58.2` / `cpal 0.18.2` / `tauri-plugin-opener 2.7.3` 保持同一主版本，确保 `HWND` 类型完全兼容且不重复编译 | 不可升级到 0.101，否则 `window.hwnd()` 类型冲突 |
| Tauri 插件 | `single-instance` 2.5.5、`autostart` 2.7.0、`opener` 2.7.3、`dialog` 2.9.0 | 见左 | 防止重复启动；开机自启动；打开外链；文件对话框 | — |
| 测试 | `cargo test`、Vitest 5.1.2、Playwright 1.66.0 | 见左 | Rust 单元测试；前端单元测试；浏览器环境下的界面验收 | Tauri 窗口实机验收见第 9 节 |

---

## 3. 进程与线程模型

采用单进程、专用操作系统线程分工的结构（原版是主进程加一个独立的按键监听子进程）：

| 线程 | 职责 | 约束 |
| --- | --- | --- |
| 主线程 | Tauri 事件循环、窗口与托盘管理 | 不执行阻塞或耗时操作 |
| 按键钩子线程 | 独立消息循环，承载 `WH_KEYBOARD_LL` 与 `WH_MOUSE_LL`（`hMod` 传入 `GetModuleHandleW(None)`） | 钩子回调只做轻量结构体构造与 `crossbeam_channel::bounded(256)` 的 `try_send`（零堆分配、绝不阻塞、绝不加锁、绝不做 UIA/剪贴板/窗口文本读取）；过滤 `LLKHF_INJECTED` / `LLMHF_INJECTED`；对 `WM_MOUSEMOVE` 立即放行；由看门狗定时器与 `WM_WTSSESSION_CHANGE` / `WM_POWERBROADCAST` 恢复机制重新安装钩子；锁屏或睡眠时自动停止当前录音 |
| 钩子消费线程 | 读取有界通道事件，运行快捷键状态机，并通过持有的 `tokio::runtime::Handle::spawn` 把命令交给 Tokio 运行时 | 严禁在非 Tokio 线程直接调用 `tokio::spawn` |
| 音频控制线程与 cpal 回调线程 | 音频控制线程持有 `cpal::Stream` 生命周期并处理设备失效重建（`ErrorKind::DeviceNotAvailable`）；cpal 内部 WASAPI 回调线程读取原生采样率样本并送入固定容量环形队列，由处理线程混音、重采样并切分为 40 ms（640 采样 / 1280 字节）帧 | 如需 MMCSS 优先级，仅在回调线程内部初始化一次；流失效时自动按新 `StreamConfig` 重建重采样器 |
| 粘贴与界面自动化专用线程 | 执行 UI Automation 可编辑判断、剪贴板读写与 `SendInput` | 隔离可能无限阻塞的延迟渲染剪贴板读取与 Chromium UIA 树构建，不阻塞钩子线程与主线程；串行化全部剪贴板操作 |
| Tokio 异步运行时 | 识别服务 WebSocket 会话、润色与翻译请求、数据库 `spawn_blocking` 读写、剪贴板恢复延时调度 | 高频事件（`dictation:state`）使用 `app.emit_to("recorder", ...)` 与 `app.emit_to("main", ...)` 定向推送，不向隐藏窗口广播 |

全局安装 `panic` 钩子：发生未捕获异常时主动卸载键盘鼠标钩子并恢复已静音的其他应用音频会话。静音前将受影响的会话标识写入 `%APPDATA%\VoiceDictation\data\muted_sessions.json`，恢复后清空；应用下次启动时若文件非空则自动恢复残留静音状态。按键监听模块通过 trait 隔离，如实机测试发现锁屏/杀软兼容问题可随时拆为独立辅助进程。

---

## 4. 多窗口结构

前端只构建一套页面，`index.html` 按 URL 参数 `?window=` 决定渲染哪个窗口：

| 窗口标签 | URL 参数 | 尺寸（逻辑像素） | 窗口属性 | 生命周期 |
| --- | --- | --- | --- | --- |
| `main` | 无参数 | 启动时按原版实测尺寸设定，最小尺寸见视觉规范 | 自定义无边框标题栏；左侧导航栏宽 203 像素；页面：首页、历史、使用情况、词典；首次启动引导覆盖层 | 启动时创建；带 `--autostart` 参数且开启“开机启动时不显示主窗口”时保持隐藏；点关闭按钮隐藏到托盘，不退出 |
| `settings` | `?window=settings` | 见视觉规范 | 自定义无边框标题栏；左侧分类导航；6 个分类：常规、快捷键、权限设置、服务配置、诊断、关于 | 复用同一个窗口；支持定位到指定分类；关闭时隐藏 |
| `recorder` | `?window=recorder` | 胶囊 160 × 40，带预览和结果卡时按内容扩展 | 在 `tauri.conf.json` 声明式配置：`focusable: false`、`skipTaskbar: true`、`transparent: true`、`visible: false`、`alwaysOnTop: true`、`noRedirectionBitmap: true`、`shadow: false`（避免用裸 `SetWindowLongPtrW` 与 `tao` 状态缓存冲突）；鼠标穿透由前端上报交互矩形区域、Rust 端在光标进出矩形时切换 `set_ignore_cursor_events`，不做前端轮询 | 启动时创建并隐藏；触发录音后立即显示；结束后隐藏 |
| `language-picker` | `?window=language-picker` | 最大 450 × 490 | 无边框圆角弹层；搜索、常用语言、按拼音首字母分组、字母索引条；该窗口按设计需要焦点输入搜索框，选定语种或按 Esc 关闭后隐藏并交还系统焦点 | 按需显示 |
| `toast-notice` | `?window=toast-notice` | 按内容自适应 | 同 `recorder` 的声明式无焦点透明置顶配置；承载“打字提醒”与“热词推荐”两类通知 | 按需显示 |

原版的 `desktop-pet`、`login`、`ask-result` 窗口不在本项目范围内。

---

## 5. 核心流程：从按快捷键到文字写入输入框

```
按下快捷键（键盘组合键或鼠标键）
  │  按下事件先做预热：打开麦克风采集、建立识别服务连接
  ▼
再次按下同一快捷键前处于录音状态
  │  录音条显示“直接说”与 5 柱波形；开启实时预览时显示中间结果
  │  开启“语音输入时静音”时静音其他应用的音频会话
  ▼
结束方式（任一）：再次按下快捷键；按 Esc（取消）；到达 10 分钟上限；从托盘菜单停止
  │  停止采集 → 向识别服务补发约 500 毫秒静音 → 等待最后一条最终结果
  │  恢复被静音的音频会话
  ▼
得到识别原文 → 后处理
  │  口述模式：可选的大模型润色（去口头语、处理改口），再按“标点展示”设置处理句末标点
  │  翻译模式：调用大模型翻译成目标语种
  │  润色或翻译失败时保留识别原文，并在历史记录里标记失败、允许重试
  ▼
输出
  ├─ 写入历史记录表，更新当日用量
  ├─ 开启自动粘贴：备份剪贴板 → 写入文本 → 释放修饰键 → 发送 Ctrl+V → 确认已插入 → 恢复剪贴板
  │    目标位置不可编辑或粘贴未被处理：文字留在剪贴板，录音条显示结果卡与“手动粘贴”提示
  └─ 未开启自动粘贴：只显示结果卡（复制按钮）
```

### 5.1 流式语音识别服务（复用 `livekit-demo` 已接入的服务）

实测结论记录在 `docs/research/2026-12-12-livekit-demo-service-reuse.md`，实现时必须遵守：

- 上行是不带帧头的原始 PCM 二进制帧（16 kHz、单声道、16 位有符号小端），每 40 毫秒一帧（1280 字节）。
- **建连前音频缓冲**：TCP + TLS 握手耗时数百毫秒，音频采集启动后将 PCM 帧先写入固定容量有界队列（至少 10 秒 / 320 KB），WebSocket 建连成功后立即按序补发，防止首字丢失；队列满时返回明确错误并结束会话。
- 下行是 JSON 文本帧，反序列化必须使用显式 `serde(rename = ...)` 与默认值处理大小写混杂字段：`result`、`errCode`（字符串）、`sid`、`Begin`、`End`、`spkid`、`lanid`。`errCode` 为 `"3"` 是中间结果，`"0"` 是一句的最终结果，`"-1"` 必须作为 `AsrEvent::Error` 处理，不得静默丢弃。
- **结束与尾部静音**：`AsrSession::finish()` 先排空重采样器 `output_delay()` 延迟帧与尾块，再按 40 毫秒一帧持续发送至少 600 毫秒全零静音帧，等待最后一条最终结果（由调用方施加约 3 秒超时）；绝不发送文本结束信号（服务端会返回 `errCode: "-1"`）。
- `AsrEvent` 通道是最终结果的唯一来源，`finish()` 只负责排空与尾静音，不额外返回重复文本，防止片段被重复计数。
- 中间结果每秒约 24 条且内容会重复，需在后端去重并节流后再推前端；中间结果里的数字是中文数字，最终结果才是阿拉伯数字；每收到一条最终结果时先替换当前中间结果再追加到已定稿列表。
- 句中停顿达到 2 秒会被拆成多条最终结果，一次录音内收到的所有最终结果必须按顺序拼接，预览文本为“已拼接的最终结果 + 当前中间结果”。
- 录音中连接断开时进入“正在重连”：保留最后一条最终结果之后的音频，重新建连后先快速补发这段音频再继续实时发送；重连失败则报“网络连接失败”并保留已识别内容。
- 该服务是第三方主机上的无文档服务，界面上标注“可用性无保障”，并提供填写自定义识别服务地址、用户标识与令牌的输入框。

### 5.2 识别服务抽象

```rust
#[async_trait]
pub trait AsrSession: Send {
    async fn send_audio(&mut self, pcm_16k_mono_i16: &[i16]) -> Result<(), AsrError>;
    async fn finish(&mut self) -> Result<(), AsrError>;
    async fn abort(&mut self);
}

#[async_trait]
pub trait AsrProvider: Send + Sync {
    fn id(&self) -> &'static str;
    async fn connect(
        &self,
        events: tokio::sync::mpsc::UnboundedSender<AsrEvent>,
    ) -> Result<Box<dyn AsrSession>, AsrError>;
}

pub enum AsrEvent {
    Interim { text: String },
    Final { text: String, begin_ms: u64, end_ms: u64 },
    Error { code: String, message: String },
    Closed { reason: String },
}
```

首版只实现一个 `DotcStreamAsr`（上面的流式服务），接口留给以后接入云厂商识别服务。

### 5.3 润色与翻译

- 统一走 OpenAI 兼容的 `/chat/completions`；`base_url`、`api_key`、`model` 在设置页“服务配置”填写。
- 润色提示词采用分条规则加一个改口示例（实测 6 个改口样本全部通过）；提示词集中在一个文件，配套样本测试。
- 个人词典的词表写入提示词，要求优先使用词典里的写法。
- 未配置大模型时：口述模式只输出识别原文（经本地标点处理），翻译模式提示先完成服务配置。

---

## 6. 全局快捷键

与原版一致的行为，并补充 Windows 低级钩子的防误触规则：

- **触发方式只有短按切换**：按一次开始，再按一次结束。没有“按住说话”。正在处理上一条识别结果或粘贴期间拒绝新的录音触发，避免并发会话互相覆盖剪贴板。
- **单修饰键防冲突规则（以默认 `RightAlt` 为例）**：
  - 按下 `RightAlt` 时**不吞掉按下事件**，也不立即弹出胶囊、播放提示音或建立网络识别连接（仅允许后台静默准备本地音频缓冲），避免 `Alt+Tab`、`Alt+F4` 或 `RightAlt+RightShift` 被误判或破坏。
  - 若在 `RightAlt` 松开前按下了任何其他键（含 `RightShift` 组成翻译组合键、或 `Tab` / `F4` 等系统快捷键，或未绑定的鼠标键），则按组合键匹配或静默取消单键触发。
  - 若 `RightAlt` 单独松开（期间无其他键介入），先注入菜单掩码键（避免激活资源管理器/Office 等经典窗口菜单栏），再触发切换开始/停止录音。
  - 若绑定的是多键组合（如 `RightAlt+RightShift`），任意顺序同时按下两键并在松开时均按该组合键触发；`AltGr` 组合不拦截。
- 每个动作可绑定 1～3 组快捷键；一组最多 3 个键；支持左右区分的修饰键（默认听写 `RightAlt`、翻译 `RightAlt+RightShift`）、鼠标中键与侧键。
- 校验：禁止单独的字母数字（必须带 Ctrl、Alt、Shift 或 Win）；禁止 Fn；禁止系统保留组合键（`Ctrl+C/V/X/A/S/Z/Y`、`Alt+Tab`、`Alt+F4`、`Ctrl+Shift+Tab/Esc`、`Ctrl+Alt+Del`、`Win+*`、单独的 `Ctrl`/`Shift`/`Alt`/`LeftAlt`/`Win` 等）；不同动作之间不能重复。
- 录音状态下按 Esc 取消录音，录音条显示“已取消”。
- 进入设置页的快捷键录入状态时暂停录音触发，按 Esc 退出录入。

实现：`WH_KEYBOARD_LL` 与 `WH_MOUSE_LL`（Tauri 的 global-shortcut 插件不能绑定单独的修饰键，所以不用它）。

**钩子收不到按键的一种情况（2026-12-16 在本机实测）**：Tauri 默认让窗口库为本进程登记原始输入（`RegisterRawInputDevices`，只带 `RIDEV_DEVNOTIFY`，目的是把设备事件转给网页）。登记之后，只要键盘焦点在本进程自己的窗口上，Windows 就不再调用本进程安装的 `WH_KEYBOARD_LL`。表现是用户正在主窗口或设置窗口里操作时按快捷键没有反应，焦点切到别的程序后恢复正常，引导页第 2 步（要求用户在本程序窗口里按快捷键）因此永远走不下去。处理：`src-tauri/src/lib.rs` 在 `tauri::Builder::default()` 之后设置 `.device_event_filter(tauri::DeviceEventFilter::Always)`，窗口库不再登记原始输入。本程序没有读取原始输入事件的地方，这样设置没有其他影响。背景问题：tauri-apps/wry 第 1761 号。

引导期间的快捷键：主窗口里打开新手引导时，前端把引导标志置为真，由快捷键触发的听写按引导练习处理（不显示录音条、不粘贴）。主窗口的关闭按钮只是隐藏窗口，标志可能仍为真，所以后端另外要求主窗口可见；主窗口隐藏时按普通快捷键处理。

---

## 7. 本地数据模型

数据库文件：`%APPDATA%\VoiceDictation\data\app.db`。

```sql
CREATE TABLE history (
    id TEXT PRIMARY KEY,
    created_at INTEGER NOT NULL,              -- Unix 毫秒
    mode TEXT NOT NULL,                       -- dictate | translate
    source_text TEXT NOT NULL DEFAULT '',     -- 识别原文
    result_text TEXT NOT NULL DEFAULT '',     -- 最终输出（润色后或译文）
    target_language TEXT,
    context_text TEXT,                        -- 首页工作台里填写的上下文
    app_name TEXT,
    duration_ms INTEGER NOT NULL DEFAULT 0,
    char_count INTEGER NOT NULL DEFAULT 0,
    polish_applied INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL,                     -- success | failed | cancelled
    failure_code TEXT,
    failure_retryable INTEGER NOT NULL DEFAULT 0,
    audio_file TEXT,                          -- 录音文件相对路径，可为空
    audio_save_failed INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX history_created ON history(created_at DESC);
CREATE INDEX history_mode_created ON history(mode, created_at DESC);

CREATE TABLE hot_word (
    id TEXT PRIMARY KEY,
    word TEXT NOT NULL UNIQUE COLLATE NOCASE,
    source TEXT NOT NULL,                     -- manual | import | auto
    created_at INTEGER NOT NULL
);

CREATE TABLE setting (key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at INTEGER NOT NULL);

CREATE TABLE daily_usage (
    date TEXT NOT NULL,                       -- 本地日期 YYYY-MM-DD
    mode TEXT NOT NULL,
    session_count INTEGER NOT NULL DEFAULT 0,
    char_count INTEGER NOT NULL DEFAULT 0,
    duration_ms INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (date, mode)
);
```

- 写入 `history` 记录与更新 `daily_usage` 必须在同一 SQLite 事务内完成；首版历史与词典搜索使用 `LIKE`，不使用无中文分词的 FTS5。
- 历史保留期限（永久、24 小时、7 天、1 个月、不保存新记录）由启动时与每次写入后的清理任务执行，同时删除对应录音文件。

---

## 8. 剪贴板与自动粘贴

全部剪贴板与界面自动化操作在专用粘贴线程内串行执行，避免阻塞主线程或钩子线程，也避免并发会话覆盖剪贴板：

1. 触发录音时仅记录目标顶层窗口句柄（`GetAncestor(GetForegroundWindow(), GA_ROOT)`）与 `GetGUIThreadInfo` 信息，不在按键路径调用 UI Automation。
2. 识别完成后，比对当前前台顶层窗口句柄与记录的目标句柄：若用户已切换窗口，则不抢回焦点、不发送粘贴，仅保留结果卡或走仅复制流程。
3. 检测目标进程是否处于管理员提权状态（`OpenProcessToken` + `TokenElevation`）：普通权限进程无法向提权窗口注入按键（UIPI 阻止且无错误返回），检测到提权目标时直接走“仅复制”流程并提示。
4. 在粘贴专用线程内带超时调用 UI Automation 判断焦点控件是否可编辑（超时默认放行粘贴）；明确不可编辑时走“仅复制”流程。
5. **不强行合成修饰键抬起事件**：通过 `GetAsyncKeyState` 轮询检查左右 Shift、Ctrl、Alt、Win 共 8 个键是否已松开（最长等待约 1 秒）；若仍被按住，避免误触发 `Ctrl+Shift+V` 或“选择性粘贴”，直接走“仅复制”流程并提示。
6. **剪贴板安全备份与防破坏**：枚举剪贴板格式并判断是否均可安全备份（跳过超 20 MB 或无法还原的 OLE / GDI 句柄 / 延迟渲染私有格式）。若存在无法安全备份的格式，**不调用 `EmptyClipboard`** 破坏原剪贴板：短文本（≤ 100 字符）尝试 `SendInput` + `KEYEVENTF_UNICODE` 直接输入，较长文本则显示结果卡由用户手动复制。
7. 写入结果文本时同时附加 `ExcludeClipboardContentFromMonitorProcessing`、`CanIncludeInClipboardHistory` 与 `CanUploadToCloudClipboard = 0`，避免进入 Win+V 剪贴板历史或同步到云剪贴板。
8. 终端类程序（WindowsTerminal、cmd、PowerShell、mintty）默认改发 `Ctrl+Shift+V`（可在设置关闭），其他程序发送 `Ctrl+V`。
9. 粘贴后等待至少 250 ms（针对 Office、Electron、远程桌面等慢读取程序支持更长窗口，最长约 2 秒）并检查剪贴板序列号（`GetClipboardSequenceNumber`）：仅在序列号未变化时恢复原剪贴板备份；若检测到用户在此期间复制了新内容，则不覆盖并提示。

---

## 9. 目录结构与测试策略

### 9.1 目录结构

```text
voice-dictation/
├── AGENTS.md、MEMORY.md、README.md
├── package.json、pnpm-lock.yaml、tsconfig.json、vite.config.ts、index.html
├── docs/                    调研、设计、视觉规范、文案对照
├── .kiro/                   steering 与 specs
├── src/                     前端（React + TypeScript）
│   ├── main.tsx             按 ?window= 参数选择窗口根组件
│   ├── styles/              主题变量、基础样式、各窗口样式
│   ├── i18n/                双语文案引擎与 zh / en 文案、语种数据
│   ├── bridge/              前后端调用封装；浏览器预览用的模拟实现
│   ├── types/               与 Rust 对齐的数据类型
│   ├── utils/               快捷键、格式化、导出、分享图
│   ├── hooks/、components/  共享部分
│   └── windows/             main、settings、recorder、language-picker、toast-notice
└── src-tauri/
    ├── Cargo.toml、tauri.conf.json、capabilities/、icons/
    └── src/
        ├── main.rs、lib.rs、error.rs、state.rs
        ├── settings.rs      设置结构与持久化
        ├── db/              SQLite 建表与增删改查
        ├── audio/           采集、重采样、提示音、静音其他音频
        ├── asr/             识别服务抽象与流式识别实现
        ├── processor/       后处理：本地规则、大模型润色与翻译
        ├── win32/           按键钩子、前台窗口、剪贴板、粘贴、窗口样式
        ├── dictation.rs     听写状态机（一次录音的完整过程）
        ├── tray.rs、windows.rs
        └── commands/        按领域拆分的 Tauri 命令
```

### 9.2 测试策略

| 层次 | 内容 | 工具 |
| --- | --- | --- |
| Rust 单元测试 | 设置读写、数据库增删改查与保留期限清理、快捷键规范化与冲突判断、识别结果多段拼接、后处理规则、提示词样本 | `cargo test` |
| 前端单元测试 | 双语文案完整性（中英文键集合一致）、快捷键展示格式、用量聚合、语种分组 | Vitest |
| 界面验收 | 浏览器环境加载前端并启用模拟的前后端调用层，在浅色、深色与中文、英文组合下检查全部页面与悬浮窗：无控制台报错、截图与视觉规范比对 | Playwright + 截图检查 |
| 实机验收 | 构建并运行 Tauri 应用：麦克风列表、试音、快捷键触发、悬浮录音条不抢焦点、真实识别与润色、写入记事本与浏览器 | 人工操作配合日志与截图 |

---

## 10. 风险与应对

| 风险 | 等级 | 应对 |
| --- | --- | --- |
| 流式识别服务是第三方无文档服务，可能失效或限流 | 高 | 识别服务做成可替换接口；设置页提供自定义地址；失败时提示明确并保留已识别内容 |
| 大模型默认 4B 模型润色质量一般 | 中 | 模型可配置；提示词集中管理并带样本测试 |
| 低级键盘钩子回调超时导致钩子被系统移除 | 中 | 钩子线程只做通道投递；记录钩子被移除的事件并自动重新安装 |
| WebView2 透明悬浮窗抢焦点或出现底色 | 中 | 窗口创建时透明且不可见；显示前设置 `WS_EX_NOACTIVATE`；在阶段 3 最先验证 |
| 不同软件对粘贴按键与剪贴板恢复的兼容性差异 | 中 | 修饰键释放、可配置的终端适配、剪贴板序列号检查、失败时回退为仅复制 |
| 向管理员权限窗口发送按键被系统阻止 | 低 | 检测后走仅复制流程并提示 |

## 11. 实施顺序（风险前置）

1. **工程框架**：Tauri v2 + React + Vite + TypeScript 工程，多窗口入口与声明式无焦点窗口配置，主题变量，双语文案框架，自定义标题栏，系统托盘；`cargo check`、`pnpm build`、`pnpm tauri dev` 通过。
2. **核心链路与高风险原生能力验证（真实模块先行）**：在铺开次要页面前，先以正式生产模块打通最小可用闭环（快捷键 → 声明式无焦点悬浮胶囊 → 真实麦克风 cpal + rubato 5.1.1 Fft + `dotcwsasr` 流式识别与尾静音 → 剪贴板安全备份/自动粘贴/恢复 → SQLite 写入历史与每日用量），并实机验证单修饰键菜单掩码、锁屏/静音崩溃恢复与鼠标穿透区域切换。
3. **完整业务页面与交互**：首页、历史、词典、使用情况与热力图/分享图、6 分类独立设置窗口、125 语种选择器弹窗（可与阶段 2 后端并行开发，浏览器端通过模拟调用层同步验证）。
4. **润色、翻译与容错完善**：OpenAI 兼容大模型润色与翻译、词典注入提示词、标点模式、断线续传与重连补发、失败保留与重试、HTTP CONNECT WebSocket 代理。
5. **引导与辅助功能**：首次启动 3 步引导、打字提醒、自动热词学习推荐、诊断页（连接测试与日志导出）。
6. **整体验收**：全部 `cargo test` / Vitest 单元测试、Playwright 浅色/深色与中/英文界面验收、本机 Windows 真实编辑器端到端验收、Release 构建与 NSIS 安装包。
