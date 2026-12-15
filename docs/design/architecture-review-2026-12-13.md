# 架构评审意见与处理记录

| 文档版本 | 日期 | 评审对象 | 状态 |
| --- | --- | --- | --- |
| v1.0 | 2026-12-13 | `docs/design/architecture.md` v1.1、5 份调研文档、`livekit-demo\agent\agent.py` 第 20–194 行、crates.io 版本、`tauri 2.13.0` / `tao 0.38.0` / `rubato 5.1.1` / `tokio-tungstenite 0.30.0` 源码 | 已全部落实到 `architecture.md` v1.2 |

P0 表示建工程前必须处理，P1 表示阶段 3/4 开始前必须处理。“处理”一列写明落在哪份文档的哪一节。编号与评审原文一致，后续实机验证按编号引用。

## 1. 内置语音识别服务

| 编号 | 级别 | 意见 | 处理 |
| --- | --- | --- | --- |
| 1 | P0 | 协议描述错误：服务是普通 WebSocket `wss://<识别服务地址>/wss16k/dotcwsasr`（`agent.py:51`），鉴权是查询参数 `userid`、`token` 加客户端生成的 `sid`（`agent.py:107`、`:113`）；没有令牌接口，不是 LiveKit 房间、WebRTC 或阿里云 NLS | 架构 §1.2、§5.1、§5.2；实现类改名 `DotcStreamAsr`；删除“获取短期令牌”步骤 |
| 2 | P0 | “免配置、免密钥”与需求 R36、`AGENTS.md` 冲突 | 架构 §1.3：地址与凭据来自本机设置或 `VOICEDICTATION_*` 环境变量，不打包凭据 |
| 3 | P0 | 结束步骤缺尾部静音：发送文本结束帧返回 `errCode -1`，最终结果在持续发送静音时才会到达（语音结束后 326–376 ms） | 架构 §5.1：`finish()` 排空延迟帧后至少发送 600 ms 静音，调用方约 3 秒超时 |
| 4 | P0 | 连接建立前采到的音频没有去处，握手耗时数百毫秒会丢首字 | 架构 §5.1：固定容量有界缓冲，至少 10 秒 |
| 5 | P1 | 下行解析规则缺失：`errCode` 是字符串，字段大小写混杂，中间结果约 24 条/秒且重复，中间结果用中文数字；`agent.py:141–146` 静默丢弃 `-1` | 架构 §5.1：显式 `serde(rename)`，`-1` 作为错误事件，去重节流，最终结果替换当前中间结果后追加，事件通道是唯一文本来源 |
| 6 | P0 | “WebSocket 走代理”的说法不成立：`tokio-tungstenite 0.30.0` 的 `connect.rs` 与 tungstenite 的 `client.rs` 没有代理代码；`agent.py:115`、`:182–187` 关闭了证书校验 | 架构 §1.3、§2：自建 HTTP CONNECT 隧道后用 `client_async_tls_with_config`；`reqwest` 与 `tokio-tungstenite` 统一 `native-tls`；证书校验始终开启 |

## 2. 钩子线程与进程模型

| 编号 | 级别 | 意见 | 处理 |
| --- | --- | --- | --- |
| 7 | P0 | 单修饰键策略未定义。放行：单独松开 Alt 会让资源管理器、Office 与经典 Win32 程序把焦点移到菜单栏，随后的 Ctrl+V 发给菜单。吞掉：右 Alt 的 Alt+Tab、Alt+F4、AltGr 失效 | 架构 §6：只在热键键单独松开时吞掉并触发；按住期间按下其他键则按组合键处理或静默取消。需实机先测 |
| 8 | P0 | “按下瞬间显示胶囊”加提示音会让每次 Alt+Tab 都开始录音并建连 | 架构 §6：按下时不显示、不发声、不建连，仅本地静默准备 |
| 9 | P0 | 钩子被系统移除时没有任何通知（微软 `LowLevelKeyboardProc` 文档：Windows 7 及以后钩子被静默移除，不会调用，应用无从得知） | 架构 §3：定时器与会话恢复时重装钩子；`hMod` 传 `GetModuleHandleW(NULL)`；钩子线程不持有任何会让主线程阻塞的东西 |
| 10 | P0 | “无界 MPSC 通道”每次发送都分配，消费者停止时队列无限增长；从非运行时线程调用 `tokio::spawn` 会 panic | 架构 §3、`AGENTS.md` §3：`crossbeam-channel` 有界通道加 `try_send`；独立消费线程用 `tokio::runtime::Handle::spawn` |
| 11 | P1 | 自己发送的 Ctrl+V 会经过自己的钩子；高回报率鼠标每秒产生数千次 `WM_MOUSEMOVE` 回调 | 架构 §3：过滤 `LLKHF_INJECTED` / `LLMHF_INJECTED`，`WM_MOUSEMOVE` 立即放行 |
| 12 | P1 | Win+L、UAC 弹窗、睡眠、钩子被移除后收不到松开事件，录音不会结束；钩子回调里的 panic 会中止进程（Rust 1.81 起）并跳过全部 `Drop`，静音无法恢复 | 架构 §3：响应 `WM_WTSSESSION_CHANGE` 与电源事件，按住期间轮询 `GetAsyncKeyState`；全局 panic 钩子卸载钩子并恢复静音；静音前把会话标识写入 `data\muted_sessions.json`，下次启动恢复 |
| 13 | P1 | 单进程在 v1 可接受，前提是补上 9–12；辅助进程只能防止主进程故障，钩子线程卡顿会拖慢全系统的键鼠输入 | 架构 §3：模块用 trait 隔离；实机测试发现睡眠恢复后热键失效或杀毒软件拦截未签名程序时再拆进程 |

## 3. 库与版本

| 编号 | 级别 | 意见 | 处理 |
| --- | --- | --- | --- |
| 14 | P0 | `windows 0.101.0` 存在且是最新稳定版，但与工程不匹配：`tauri 2.13.0`、`tao 0.38.0`、`wry 0.58.2`、`webview2-com 0.39.1`、`cpal 0.18.2`、`tauri-plugin-opener 2.7.3` 都依赖 `windows ^0.62`；用 0.101 会编译第二份，且 `window.hwnd()` 返回的 0.62 `HWND` 是另一个类型 | 架构 §2、`AGENTS.md` §3：锁定 `windows = "0.62"`（实际解析 0.62.2） |
| 15 | — | 其余版本存在且为最新稳定版：`cpal 0.18.2`、`rubato 5.1.1`、`rusqlite 0.44.0`、`tokio-tungstenite 0.30.0`、`reqwest 0.13.5`、`tauri 2.13.0`（最低 Rust 1.92） | 无需处理 |
| 16 | P1 | `rubato 5.1.1` 已移除 `SincFixedIn`，按 0.16 写的代码（含参考项目）无法编译；`Resampler<T>: Send` 提供 `process`、`process_into_buffer`、`input_frames_next`、`output_frames_max`、`output_delay`，`Fft` 默认开启 | 架构 §2：使用 `Fft` 重采样器 |
| 17 | P1 | `cpal 0.18.2`：采集必须用设备原生采样率（自动转换只对输出有效）；配置可能是 44.1 kHz 或双声道，要按实际 `StreamConfig` 建重采样器并混成单声道；`AUDCLNT_E_DEVICE_INVALIDATED` 对应 `ErrorKind::DeviceNotAvailable`，在错误回调里重建；帧长用 20–40 ms | 架构 §2、§3 |
| 18 | P1 | `AvSetMmThreadCharacteristicsW` 无法从外部作用于 cpal 的回调线程 | 架构 §3：只在回调线程内部调用一次，或放弃该做法 |

## 4. 窗口与焦点

| 编号 | 级别 | 意见 | 处理 |
| --- | --- | --- | --- |
| 19 | P0 | 不要用裸 `SetWindowLongPtrW` 改窗口样式：`tauri 2.13.0` 的 `WindowConfig` 已有 `focusable`、`skipTaskbar`、`transparent`、`visible`、`alwaysOnTop`、`noRedirectionBitmap`、`shadow`；`tao 0.38.0` 自己保存标志状态，只对变化的标志生效，外部改样式可能被漏掉或覆盖 | 架构 §4：`tauri.conf.json` 声明式配置 |
| 20 | P0 | “鼠标穿透轮询”机制不对：JavaScript 轮询光标会产生连续的 IPC 调用，每次切换滞后一帧，点击会落到下层应用 | 架构 §4：前端上报交互矩形，Rust 端在光标进出矩形时切换 `set_ignore_cursor_events`；`language-picker` 按设计需要焦点，选完后隐藏并交还焦点 |
| — | — | 架构文档里“已验证”的表述在尚无代码时不成立 | 已改为“实机验证结果见阶段 2/3” |

## 5. 剪贴板、粘贴与界面自动化

| 编号 | 级别 | 意见 | 处理 |
| --- | --- | --- | --- |
| 21 | P0 | 合成修饰键抬起事件会造成错误快捷键：单独松开 Alt 激活菜单栏；按着 Shift 时 Ctrl+V 变成 Ctrl+Shift+V；按着 Alt 时打开 Office 的“选择性粘贴” | 架构 §8 第 5 步：用 `GetAsyncKeyState` 检查左右 Shift、Ctrl、Alt、Win 共 8 个键，最多等约 1 秒，仍按着则只复制；绝不合成抬起 |
| 22 | P0 | 目标有效性描述含糊：结果在松键后 0.3–3 秒才到，用户可能已切换窗口 | 架构 §8 第 2 步：粘贴时比对前台顶层窗口句柄，不同则不注入、不抢回焦点 |
| 23 | P0 | 固定 250 ms 后恢复太早：Office、Electron 应用、远程桌面窗口会晚读剪贴板，粘贴出用户原来的内容 | 架构 §8 第 9 步：至少 250 ms、最长约 2 秒，确认粘贴成功可提前结束，允许按应用配置；补充粘贴后的确认 |
| 24 | P0 | 备份时跳过某些格式仍然会破坏原剪贴板：OLE 私有格式与 GDI 句柄格式无法还原，`EmptyClipboard` 会取消来源程序的复制状态 | 架构 §8 第 6 步：存在无法安全备份的格式时不碰剪贴板；不超过 100 字符的文本用 `SendInput` + `KEYEVENTF_UNICODE` 输入，否则显示结果卡 |
| 25 | P0 | 会话重叠没有处理：前一次还在恢复剪贴板时开始第二次听写，会备份第一次的结果并永久保留 | 架构 §6、§8：剪贴板操作全部串行；处理中拒绝新的录音触发 |
| 26 | P1 | 可能无限阻塞的调用必须离开钩子线程与界面线程：延迟渲染格式上的 `GetClipboardData` 会同步调用所有者；Chromium 上首次使用 UI Automation 会构建无障碍树并让浏览器保持开启无障碍 | 架构 §3、§8：专用粘贴线程；按键时只记录窗口句柄与 `GetGUIThreadInfo`；结果就绪后再带超时判断是否可编辑，超时默认粘贴；加 `CanUploadToCloudClipboard = 0`；粘贴前检查目标是否提权（系统界面权限隔离的阻止既不体现在返回值也不体现在 `GetLastError`） |

## 6. 存储

| 编号 | 级别 | 意见 | 处理 |
| --- | --- | --- | --- |
| 27 | P1 | `rusqlite::Connection` 是 `Send` 不是 `Sync`，在异步命令里跨 `.await` 持有互斥锁无法编译；`daily_usage` 要与历史插入同一事务 | 架构 §2、§7：只在 `spawn_blocking` 内访问 |
| 28 | P2 | FTS5 默认分词器不切分中文，表结构里也没有 FTS 表 | 架构 §2、§7：首版用 `LIKE` |

## 7. 工作顺序

| 编号 | 级别 | 意见 | 处理 |
| --- | --- | --- | --- |
| 29 | P0 | 原顺序把全部不确定项排在两个阶段的界面工作之后。应在骨架之后立刻插入技术验证阶段，用保留下来的正式模块做 6 项验证：① 真实麦克风 → cpal → rubato → `dotcwsasr`（证书校验开启），测建连、中间结果、最终结果的延迟与设备切换出错路径；② 在记事本、资源管理器、Chrome、VS Code、微信里测右 Alt，覆盖第 7 项与按住期间的 Alt+Tab；③ 按第 19 项配置显示、移动、改变胶囊尺寸，记事本保持焦点，用 `EVENT_SYSTEM_FOREGROUND` 钩子断言焦点从未转移；④ 在记事本、Word、Excel、Chrome、微信、Windows Terminal、VS Code、提权程序里测备份、粘贴、恢复，含中文输入法组字中的情况；⑤ 静音后录音中途结束进程，确认下次启动恢复；⑥ 观察 Defender 对未签名程序的反应 | 架构 §11：已改为风险前置顺序；最小可用闭环为“快捷键 → 胶囊 → 流式文字 → 粘贴 → 历史记录”，用量热力图、分享卡、125 语种选择器、完整设置页排在其后 |

## 8. 文档不一致（评审时发现）

| 项目 | 处理 |
| --- | --- |
| 桌面伙伴窗口与“用户已确认去掉”冲突 | 架构 §1.2 明确不做，§4 只列出 5 个窗口 |
| 表名 `daily_usage_stats` 与 `daily_usage` 不一致 | 以 §7 的 `daily_usage` 为准，实现已用该名 |
| `polish_status` 没有对应列 | 以 `status` 列为准 |
| 事件名 `history:updated` 与 `history:changed` 不一致 | 以 `ipc-contract.md` 为准（没有该事件，历史页主动重新拉取） |
| 阈值 280 ms 与 250 ms 不一致 | 已随 §6 改写删除 |
| `recorder:level` 与中间结果应使用 `tauri::ipc::Channel`，因为 `emit` 会发给全部窗口 | 架构 §3 改为 `emit_to` 定向推送；是否换成 `Channel` 在阶段 3 实测事件频率后决定 |
| “按应用切换风格”在 6 个设置分类里没有对应页面 | 首版不做按应用风格 |

## 9. 评审方声明未验证的事项

- create-tauri-app 模板是否设置 `panic = "abort"`（需查看生成的 `Cargo.toml`：当前 `src-tauri\Cargo.toml` 没有该设置）。
- 被钩子吞掉的事件是否仍会更新 `GetAsyncKeyState`（影响第 7 项）。
- `dotcwsasr` 服务端是否接受任意凭据（探针脚本用的是占位值，结果未记录）。
- WebView2 在 `WS_EX_NOACTIVATE` 窗口内的行为，以及运行时切换鼠标穿透的效果。
- Windows 10/11 上界面自动化调用是否支持超时。
- 只读了 `tao` 的 `apply_diff` 前半部分，无激活与穿透标志的确切处理是按函数名推断的。

以上事项全部列入阶段 1.5（核心链路实机验证）逐项确认。
