# VoiceDictation 项目记忆（MEMORY.md）

| 版本 | 日期 | 状态 |
| --- | --- | --- |
| v1.0 | 2026-12-12 | 已被 v1.1 取代 |
| v1.1 | 2026-12-13 | 已被 v1.2 取代 |
| v1.2 | 2026-12-13 | 已被 v1.3 取代 |
| v1.11 | 2026-12-17 | 生效；第 4 节记录 `v0.1.0` 发布页上的安装包换成 2026-12-16 的修复版 |
| v1.10 | 2026-12-16 | 已被 v1.11 取代；第 4 节记录引导界面快捷键失效和试听无声的原因与处理 |
| v1.9 | 2026-12-16 | 已被 v1.10 取代；第 5 节记录 README 删除“与原版软件的关系”一节 |
| v1.8 | 2026-12-16 | 已被 v1.9 取代；第 5 节记录 README 改写为项目介绍文档，顶部不再放版本表 |
| v1.7 | 2026-12-16 | 已被 v1.8 取代；第 5 节记录 `v0.1.0` 由预发布改为正式发布，并写明仓库首页只列出正式发布 |
| v1.6 | 2026-12-15 | 已被 v1.7 取代；第 5 节补充发布核对结果和仍在 GitHub 上可访问的旧提交，第 4 节新增日志捕获测试的写法 |
| v1.5 | 2026-12-15 | 已被 v1.6 取代；第 4 节更新交付状态并新增三条环境经验，第 5 节补充资料移出仓库和发布记录 |
| v1.4 | 2026-12-15 | 已被 v1.5 取代 |
| v1.3 | 2026-12-15 | 已被 v1.4 取代 |

记录本项目的关键技术决策、实测事实、环境基线与坑点，避免重复踩坑。

---

## 1. 开发机环境基线（2026-12-12 实测）
- **操作系统**：Windows（win32 x86_64）
- **Node.js / pnpm**：`node v24.18.0`、`pnpm 12.16.1`
- **Rust 工具链**：`rustc 1.100.1`、`cargo 1.100.1`（位于 `~/.cargo/bin`，在 bash shell 中需确保 `export PATH="$HOME/.cargo/bin:$PATH"`）
- **C++ 构建工具**：Visual Studio 2022 Build Tools `17.14.46`，MSVC `14.44.35207`（`Hostx64/x64/cl.exe`），Windows 11 SDK `10.0.26100.0`；已通过 `rustc` 编译并运行真实可执行文件验证链路可用。
- **工作区路径**：`C:\Users\<user>\Desktop\voice-dictation\`

## 2. 关键调研与实测结论
1. **实时流式语音识别（`dotcwsasr` WebSocket 服务）实测结论**（详参 `docs/research/2026-12-12-livekit-demo-service-reuse.md`）：
   - 该服务为纯 WebSocket 通道（查询参数携带 `userid`、`token`、`sid`），不是 LiveKit 房间也不是动态令牌接口；上行原始 16 kHz Mono s16le PCM 二进制帧（每 40 ms / 1280 字节一帧），下行 JSON 文本帧（`errCode` 为字符串 `"3"` 中间 / `"0"` 最终 / `"-1"` 错误）。
   - 结束识别必须补发至少 600 ms 尾部静音（发送文本结束帧会返回 `-1`）；建连前必须做至少 10 秒有界缓冲防丢首字。
   - 中文 / 中英混合语音端到端最终结果延迟约 300–400 ms，每句伴随高频中间结果（约 24 条/秒，含重复，且中间结果是中文数字、最终结果是阿拉伯数字）。
   - **重要行为**：句中停顿 ≤ 1.0 秒合并为 1 条 `final`；停顿达到 **2.0 秒** 后继续说话会拆分为 **2 条 `final`**。客户端必须按序拼接单次录音中的全部 `final` 片段。
   - **风险与凭据规则**：属于第三方无文档服务，无可用性保障；仓库绝不内置任何测试密钥或凭据，地址与凭据存本机配置或通过 `VOICEDICTATION_*` 环境变量传入；架构上解耦为可插拔 `AsrProvider`（首版实现 `DotcStreamAsr`）。
2. **多窗口、热键与剪贴板安全结论**（详参 `docs/design/architecture.md` v1.2）：
   - `windows` crate 必须锁定 `0.62`（与 `tauri 2.13.0` / `tao` / `cpal` 同主版本，防止 `HWND` 类型不兼容）；`rubato 5.1.1` 使用 `Fft` 重采样器（已移除 `SincFixedIn`）。
   - 悬浮录音胶囊在 `tauri.conf.json` 声明 `focusable: false`、`skipTaskbar: true`、`transparent: true`、`noRedirectionBitmap: true`；鼠标穿透由前端上报交互矩形、Rust 端切换 `set_ignore_cursor_events`。
   - 钩子回调仅向固定容量有界通道 `try_send`，过滤注入事件并快速放行 `WM_MOUSEMOVE`；单修饰键仅在单独松开时触发并注入菜单掩码键。
   - 自动粘贴前检查目标窗口句柄与管理员提权状态，等待用户松开修饰键（不合成抬起），遇到不可还原剪贴板格式不调 `EmptyClipboard`，写入时附带 3 项剪贴板历史/云同步排除标记，延迟 250 ms～2 s 校验序列号后再还原。
3. **双语文案覆盖基线**（详参 `docs/local-reference/original-strings-report.md`）：
   - 参考产品存在首次引导页、语种选择器、错误边界与窗口无障碍标签未英文翻译的遗漏；本项目从第一天起全部双语 100% 同步。
   - 125 个翻译目标语种及 8 个常用置顶语种已沉淀在 `docs/design/i18n/target-languages.json`。
4. **品牌与范围决策**：
   - 代码、样式与图标完全独立实现；界面文案自行撰写，长句不与原版逐字相同（通用功能词除外）；从原版整理的参考资料不进公开仓库（只在本机 `docs\local-reference\`，2026-12-15 移出）。用户已确认不做桌面伙伴（桌宠），首版聚焦核心听写/翻译/润色/热键/悬浮胶囊/历史/词典/用量/设置完整闭环。

## 3. 已完成文档资产索引

**仓库内（随公开仓库发布）**
- `docs/research/2026-12-12-livekit-demo-service-reuse.md`
- `docs/research/2026-12-12-tauri-v2-capabilities.md`
- `docs/research/2026-12-12-rust-audio-and-websocket.md`
- `docs/research/2026-12-12-windows-input-clipboard-uia.md`
- `docs/research/2026-12-12-feasibility-evaluation.md`
- `docs/design/architecture.md`
- `docs/design/i18n/target-languages.json`

**仅本机（`docs\local-reference\`，已被忽略，不进公开仓库；2026-12-15 从仓库移出）**
- `2026-12-12-bageshuo-windows-v1.3.1-reverse-engineering-report.md`
- `2026-12-12-bageshuo-feature-inventory-part1.md`、`2026-12-12-bageshuo-feature-inventory-part2.md`
- `2026-12-12-desktop-pet-assessment.md`
- `original-strings-report.md`，以及同目录的文案对照表（`original-strings.*.json`、`original-inline-strings.md`）、`original-visual-spec.md`、`original-color-tokens.md`

## 4. 交付状态与环境经验（2026-12-13 实测）

**交付状态**
- 提交 `0813186`（前端）和 `d64bbfb`（Rust 侧功能）之后，对照检查列出的 49 条界面偏差全部修改（`docs/design/ui-parity-review-2026-12-13.md` 第 5 节）。
- 最终状态检查（13:26–13:27）：`pnpm typecheck`、`pnpm lint` 退出码 0；单元测试 10 个文件 116 项通过；端到端测试 63 项通过。Rust 侧沿用 R2b 批次的检查：`cargo clippy --all-targets -- -D warnings` 0 条警告，`cargo test` 304 项通过（08:19:36 之后 Rust 源文件没有改动）。
- Release 构建（13:14–13:18）退出码 0、0 条警告：`src-tauri\target\release\voice-dictation.exe`（22,385,152 字节），安装包 `src-tauri\target\release\bundle\nsis\VoiceDictation_0.1.0_x64-setup.exe`（5,484,054 字节）。
- 2026-12-14 10:02 用静默安装后的程序启动过一次：主窗口和托盘正常出现，全局快捷键三次触发录音。当时选中的录音设备是“立体声混音”，录到的是静音，识别会话以 `final wait timed out` 结束，所以**识别结果和自动粘贴没有在真机上验证过**；`docs/verification/real-machine-test-plan.md` 还没有逐项执行。
- 浏览器环境的验收记录：`docs/verification/browser-acceptance-2026-12-13.md`。
- 等用户决定：系统通知进入操作中心之后的按钮点击、应用关闭后点通知唤起，需要写注册表项（任务表 6.6）。

**环境经验**
- `pnpm tauri build` 找不到 `cargo` 时立即失败（`failed to run 'cargo metadata' command to get workspace directory ... program not found`），原因是 `~/.cargo/bin` 不在 pnpm 进程的 PATH 里。
- Release 首次构建需要联网下载 NSIS 3.13 和 `nsis_tauri_utils` 0.6.1（GitHub）；本机不挂代理可以下载，完整构建 4 分 13 秒。
- Playwright 默认查找的 `chromium_headless_shell-1259` 没有安装，`chromium.launch()` 不指定可执行文件会失败；本机可用的是 `%LOCALAPPDATA%\ms-playwright\chromium-1228\chrome-win64\chrome.exe`（项目的 `playwright.config.ts` 会自动找最新的 `chromium-*` 目录）。
- 只读子代理（`explorer`、`observer`）读不了会话临时目录（`Permission denied: external_directory`）；`zai-vision.analyze_image` 可能 50 秒无响应。图片审查直接用 `read` 工具查看，或者先把图片放进工作区再交给子代理。
- Context7 返回 `Monthly quota exceeded` 之后，同一个问题不要重试，改用 `webfetch` 读取官方文档。
- Vite 8 的文件监听会去读 `src-tauri\target`，出现 `EBUSY` 报错；`vite.config.ts` 里用 `server.watch.ignored: ['**/src-tauri/**']` 排除。同一项目同时只能有一个开发服务器， orchestrator 用 `node scripts/run-e2e.mjs --hold` 保持一个共享的开发服务器，各批次的测试脚本会复用它。
- `pnpm tauri build` 生成的可执行文件里带有构建机的用户目录：rustc 把每个源文件的路径写进 panic 信息，依赖库的源文件来自用户目录下的 cargo 缓存，本机实测账户名出现 888 次。对外发布的安装包用 `pnpm release:build` 生成，它会设置路径前缀替换并扫描产物。rustc 参数一变，依赖库全部重新编译：本机第一次 4 分 25 秒，之后每次约 1 分 20 秒。安装包是压缩文件，脚本会先用 7-Zip 解开再扫描，解开的副本放在 `src-tauri/target/release/bundle/nsis-unpacked/`。
- git 的 `credential fill` 能取到 Git 凭据管理器里保存的 GitHub 令牌（不打印），可以在没有安装 `gh` 的机器上调用 GitHub 接口创建发布并上传文件。
- 用 `tracing::subscriber::with_default` 在线程上临时装订阅器来捕获日志的单元测试，同一次测试里所有会发出事件的操作都必须在装了订阅器的线程上执行（`src-tauri\src\settings.rs` 的 `with_scoped_subscriber`）。tracing-core 0.1.30 到 0.1.37 有一个缺陷：没有订阅器的线程第一次登记某个日志调用点时，会把“不记录”缓存到整个进程，之后别的测试在同一调用点发出的日志就收不到。表现是单独运行通过、并行运行时失败。上游问题：tokio-rs/tracing #3611、#2874、#2400。

## 5. 公开仓库（2026-12-15 决定）

- 用户于 2026-12-15 决定把仓库公开。规则见 `AGENTS.md` 第 4 节；自动检查是 `tests/unit/publicContent.test.ts`。
- 2026-12-15 对整个工作区做了一次脱敏：供应商凭据取值改为 `<已省略>`；本机账户名改为 `<user>`；识别服务地址改为 `<识别服务地址>`；工作记录里的电脑名、安全软件名称、音频设备 ID 改为文字描述或占位符。脱敏前的完整文档只留在本机。
- 供应商的公开域名、签名流程说明、文件哈希与 REA 证据编号保留在逆向报告里，它们不是凭据。
- 公开的历史是压缩后的新提交；带原始内容的旧历史只留在本地备份分支，不推送。提交作者邮箱使用 GitHub 提供的不透露个人邮箱的地址（noreply）。
- 仓库地址：`https://github.com/asdevao/voice-dictation`（公开），通过 HTTPS 推送，凭据由 Git 凭据管理器提供；本机没有安装 `gh`。本地分支 `private-history` 保存脱敏前的历史，只留在本机。
- 2026-12-15 独立复核之后做了第二次修订（会话标识、音频设备名称、权限配置、回环端口与路径、内嵌配置位置），`docs\work-log.md` 有记录。
- 2026-12-15 用户决定：原版软件的资料移出仓库（10 个文件移到 `docs\local-reference\`，公开历史重写），与原版逐字相同的长句全部改写。历史重写之后推送用 `--force-with-lease`；本地 `pre-push` 钩子拒绝推送带旧提交的分支。
- 首次发布 `v0.1.0`：安装包和 `SHA256SUMS.txt` 在 `https://github.com/asdevao/voice-dictation/releases/tag/v0.1.0`。2026-12-15 17:43 核对：从公开地址下载的安装包 SHA-256 与本地一致；17:43 核对时 `main` 上只有 1 个提交（`83d1a9a`，不含任何旧历史；发布之后新增的提交都是普通提交）；分支只有 `main`，标签只有 `v0.1.0`。
- 2026-12-17 按用户要求把 `v0.1.0` 发布页上的安装包换成 2026-12-16 修复版的构建（代码版本仍是 0.1.0，所以没有新建 v0.1.1）。安装包 5,487,814 字节，SHA-256 `28789964ad9522fc6322cf4ef5883a97264bc77e6aa4405f5781f4b1c4f8bdb0`，`SHA256SUMS.txt` 同步替换，发布说明里加了一行说明。不登录账号下载核对过，大小和 SHA-256 与本地一致；仓库首页右侧仍显示该发布（Latest）。过程在 `docs\work-log.md` 的 2026-12-17 一节。
- 2026-12-16 按用户要求把 `v0.1.0` 由预发布改为正式发布：名称改为 `VoiceDictation v0.1.0`，发布说明保留“真机验收还没有完成”。原因：GitHub 仓库首页右侧只列出最新的正式发布，预发布版本不会显示在首页，只能从标签或发布页进入。以后发布默认用正式发布，没有完成的验收项写进发布说明；已用浏览器渲染确认首页右侧显示该发布。依据是 GitHub 文档“Get the latest release”一节（<https://docs.github.com/en/rest/releases/releases#get-the-latest-release>）：最新发布指最近的非预发布、非草稿发布。
- 2026-12-16 按用户要求把 `README.md` 改写为 v1.0（当天按 GitHub 的实际渲染结果修订为 v1.1：功能表和服务表改成列表）。用户的原话是“不太像一个仓库的文档。一点也不专业”“版本这种就别放在上面了专注功能”。改法：去掉顶部的版本表，只在文末留一行文档版本；按简介、功能、界面预览、安装、快速开始、需要自己准备的服务、工作原理、技术栈、构建、开发、项目结构、已知限制、文档的顺序重写；新增 5 张截图在 `docs/images/`。以后的 README 修改都按这个写法，规则写在 `AGENTS.md` 第 4 节。用户随后要求（m03704）不要写“与原版软件的关系”这一节，README v1.3 已经删除，以后的 README 也不再写这一节。
- README 截图的截取方法：用 `node scripts/run-e2e.mjs --hold` 起开发服务器，再用 Playwright 脚本打开浏览器预览地址；录音条的图用 `?window=recorder&autostart=dictate&scenario=paste-fallback&live=1&demo=controls`，截图前把 `.vd-recorder-demo-bar` 设为不显示，再用 PIL 裁掉空白边。
- 仍在 GitHub 上可访问的旧提交：被替换掉的 3 个旧公开提交按完整提交号仍能取到（GitHub 回收之前一直如此），里面有当时还在仓库里的原版资料文件；它们不含凭据、账户名和本机信息。彻底清除需要删除仓库后重建并重新发布，或者请 GitHub 支持清理，等用户决定。本机文档里不写这几个提交的完整编号。
- 2026-12-16 用户反馈引导界面里按 Alt 不生效、试听没有声音。排查结论（过程在 `docs\work-log.md` 当天一节）：
  - 原因一：Tauri 默认让窗口库为本进程登记原始输入，登记后只要键盘焦点在本程序自己的窗口上，Windows 就不调用本进程的低级键盘钩子。用探针程序在本机复现（默认登记：钩子收到 0 次；取消登记：4 次全收到）。处理是 `src-tauri/src/lib.rs` 的 `.device_event_filter(tauri::DeviceEventFilter::Always)`，规则在 `AGENTS.md` 第 3 节。
  - 原因二：试音判断“有声音”的阈值太低（0.05，约 −57 dBFS），低于笔记本麦克风的底噪（约 −52 dBFS），静音也算有声音；回放又按录音原样输出，而录音峰值只有 −21 到 −30 dBFS，所以听不到。处理：阈值改为 0.30，回放按峰值归一（最大 16 倍）。
  - 原因三：引导标志只在引导打开时置真，主窗口被关闭按钮隐藏后标志仍为真，后端现在另外要求主窗口可见。
  - 引导第 1 步试音没有收到声音时，“跳过教程”按钮现在会出现。
  - 修复版已装到本机（2026-12-16 11:55）。带说话和试听的真机验证需要用户参与；2026-12-17 按用户要求把 `v0.1.0` 发布页上的安装包换成了这一版（见本节后面的发布记录）。
