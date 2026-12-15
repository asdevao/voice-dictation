# 浏览器环境界面验收记录（2026-12-13）

| 文档版本 | 日期 | 验收对象 | 结论 |
| --- | --- | --- | --- |
| v1.0 | 2026-12-13 | 提交 `0813186` 的全部前端代码；Rust 代码沿用 R2b 批次的检查结果 | 通过。没有发现阻断问题；两处与主题有关的观感现象记录在第 5 节；需要真机的部分没有验证 |
| v1.1 | 2026-12-15 | 内容与 v1.0 相同，只把本机会话标识改写为 `<会话id>` | 通过 |

## 1. 范围与边界

- 运行环境：Chromium 无头浏览器加项目自带的模拟桥接层（`src/bridge/mock`），不是 Tauri 运行时。设置、历史记录、识别结果都来自模拟数据。
- 不在本次验收内的内容：Rust 侧的全部运行时行为（录音、识别服务连接、全局快捷键、粘贴、静音、托盘、系统通知、窗口定位与鼠标穿透），以及真实 WebView2 的渲染差异。这些写在 `docs/verification/real-machine-test-plan.md` 里。
- 比对基准：`docs/local-reference/original-visual-spec.md`。本机没有原版应用的运行截图，“与原版一致”只能对照规范文档和从原版样式表整理出的数值（`docs/local-reference/original-color-tokens.md`）。

## 2. 自动化检查

### 2.1 前端（最终状态，2026-12-13 13:26:21–13:27:49，工作目录为项目根目录）

| 命令 | 退出码 | 结果 |
| --- | --- | --- |
| `pnpm typecheck` | 0 | 无错误输出 |
| `pnpm lint` | 0 | 无错误输出 |
| `pnpm test` | 0 | 10 个测试文件，116 项通过 |
| `node scripts/run-e2e.mjs` | 0 | 63 项通过，用时 58.3 秒 |

日志文件在会话临时目录 `C:\Users\<user>\AppData\Local\Temp\opencode\.drafts\<会话id>\verify\` 下：`final-typecheck.log`、`final-lint.log`、`final-unit.log`、`final-e2e.log`。该目录会被系统清理工具回收，需要长期保留时请另行复制。

### 2.2 Rust

Rust 源文件在 2026-12-13 08:19:36 之后没有改动（此后只改过 `src-tauri/tauri.conf.json` 的打包相关字段），所以沿用 R2b 批次在同一时刻的检查结果：

| 命令（在 `src-tauri` 下） | 退出码 | 结果 |
| --- | --- | --- |
| `cargo fmt --check` | 0 | 无差异 |
| `cargo clippy --all-targets -- -D warnings` | 0 | 0 条警告 |
| `cargo test` | 0 | 304 项通过，0 项失败 |
| `cargo build` | 0 | 生成 `target\debug\voice-dictation.exe` |

日志在同一目录的 `r2b-fmt.log`、`r2b-clippy.log`、`r2b-test.log`、`r2b-build.log`。

### 2.3 Release 构建

- 时间：2026-12-13 13:14–13:18:52，`pnpm tauri build` 退出码 0，日志里 `warning` 行数 0，`Finished release profile [optimized] target(s) in 4m 13s`。
- 产物：`src-tauri\target\release\voice-dictation.exe`（22,385,152 字节）；安装包 `src-tauri\target\release\bundle\nsis\VoiceDictation_0.1.0_x64-setup.exe`（5,484,054 字节）。
- 构建时的工作区是提交 `0813186` 加上尚未提交的打包配置（`package.json`、`pnpm-lock.yaml`、`src-tauri/tauri.conf.json`、`vite.config.ts`），没有其他改动。
- 运行 `pnpm tauri build` 之前需要让 `cargo` 在 PATH 里：`export PATH="$HOME/.cargo/bin:$PATH"`，否则立即报 `failed to run 'cargo metadata' command to get workspace directory: ... program not found`。
- 安装包和两个可执行文件都没有运行过。

## 3. 截图复核

orchestrator 在最终代码上逐张查看了下面的截图（截图由各实现批次在浏览器里生成，拼图文件在会话临时目录）。

| 窗口 | 查看内容 | 结果 |
| --- | --- | --- |
| 主窗口 | 首页、历史各 4 个状态；880×600 下 4 个状态；使用情况、词典、新手引导三步的批次拼图。中英文、浅深色 | 没有发现布局错位、截断、重叠、未翻译文案 |
| 设置窗口（820 宽） | 常规（上、中、下三段）、快捷键、权限设置、服务配置、诊断、关于 | 同上。英文下长设备名在下拉框里用省略号截断，属于预期 |
| 设置窗口（500 宽，只剩图标的侧栏） | 常规、服务配置、快捷键 | 字段改为标签在上、输入框在下，没有横向溢出 |
| 录音条 | 24 个状态的拼图两张（浅色中文、深色英文）：连接中、录音、声音轻、思考中、完成、取消、失败、没听清、实时预览、粘贴回退、时长预警、各种提示条、翻译模式 | 与规范描述的状态一致 |
| 语种选择器 | 浅色：常用语言三列、按首字母分组的全部语言、搜索结果 | 正常 |
| 悬浮提示窗 | 浅色：打字提示、单个与多个热词提示、撤销按钮 | 正常 |
| 诊断页新增卡片 | 「系统通知」卡片与「发送测试通知」按钮 | 正常 |

逐条偏差的处理情况见 `docs/design/ui-parity-review-2026-12-13.md` 第 5 节。

## 4. 两项专项测量

两项都是在 13:20 之后对“拼图上看不清楚”的地方做的实测，脚本和输出在同一临时目录的 `verify\live-layout.cjs`、`verify\live-layout\`、`verify\nav-active.cjs`、`verify\nav-active\`。

1. 翻译模式的实时预览面板。拼图上看起来“文字被语种按钮盖住”，实测没有重叠：面板 265×110，语种栏在面板内距上边 9 像素、高 24，预览区在语种栏下方、高 60。一段 185 个字符的文本在预览区里总高 120，预览区滚到了后 3 行，所以开头 3 行看不见。这与原版“跟随最新文字”的行为相同。控制台报错 0 条。
2. 设置窗口导航的选中项。在 4 种组合（浅色、深色 × 中文、英文）和 2 种宽度（820、500）下，选中项都带有 `is-active`，控制台报错 0 条。数值见第 5 节第 1 项。

## 5. 记录在案的现象

这两处的取值与原版样式表里的变量一致，所以没有改动。原版运行时这两处的实际观感没有截图可比对，真机验收时如果发现原版另有底色或边框，再调整。

1. 浅色主题下，设置窗口导航选中项的背景色几乎看不出来。`src/windows/settings/settings.css:87-90` 用 `var(--app-control-active)` 作背景，浅色下是 `#f4f5f7`，侧栏底色是 `#f3f4f5`；深色下是 `#2f2f30` 对 `#141517`，能看出来。浅色下选中状态靠文字颜色区分（`#17181a` 对未选中的 `#626469`）。
2. 深色主题下，快捷键页的「添加另一个」和权限页的「重新检测」看起来像纯文字。`src/windows/settings/settings.css:1114-1139` 的边框色是 `var(--app-border)`（深色 `#232426`），背景是 `var(--app-surface-raised)`（深色 `#202124`），两者与卡片底色接近；浅色下边框可见。

## 6. 没有验证的内容

以下各项都需要 Tauri 运行时和真实硬件，对应任务表里的 1.10、1V.1～1V.6、6.3，操作步骤在 `docs/verification/real-machine-test-plan.md`。

- 应用启动、主窗口与托盘显示（`pnpm tauri dev` 和安装包两种方式）。
- 真实麦克风到识别服务的整条链路和延迟。
- 右 Alt 等快捷键在记事本、资源管理器、Chrome、VS Code、微信里的行为。
- 录音条不抢焦点、鼠标穿透。
- 剪贴板备份、粘贴、恢复，包括提权窗口和中文输入法。
- 录音时静音其他音频，以及进程被结束后静音能否恢复。
- Windows Defender 对未签名程序（带全局键盘钩子、会发送按键输入）的反应。
- 系统通知：横幅在屏期间点击「打开设置」是否打开设置窗口并切到常规页；`IMMNotificationClient::OnDefaultDeviceChanged` 是否在切换默认麦克风时触发。
- 打字提示与自动热词学习在不同软件里通过 UI Automation 读取控件的兼容性。
- 开机自启动的注册表写入与 `--autostart` 启动时不显示主窗口。
- 全局键盘钩子被系统移除后的自动重新安装（`HookLivenessWatchdog`）。

## 7. 实现批次交代的待确认项

来自主窗口批次（F5）和 Rust 第二批次（R2b）的最终汇报：

1. 新手引导的练习步骤里，真实按下全局快捷键会开始一次普通听写，引导浮层按收到的听写状态显示。是否正确只在模拟环境里跑过。
2. 新手引导第 1 步的继续按钮要等试音检测到声音才可用；房间很安静或麦克风被系统拦住时停留在第 1 步，只有找不到麦克风或设备列表读取失败时才出现「跳过教程」。
3. 使用情况页在 1040×720 下，热力图卡片下方有一条空白。原版如何填充这段高度没有确认。
4. 新手引导第 3 步练习结束后，原文前面仍然画着光标。原版是否隐藏没有确认。
5. 分享卡片的图片生成和复制依赖真实 WebView 的 canvas 与剪贴板，单元测试只覆盖了失败分支。
6. 系统通知的按钮只在横幅还显示在屏幕上时有效（进程内回调）。通知进了操作中心之后再点按钮，或者应用关闭后点通知唤起，需要写注册表（COM 激活器或 `voicedictation://` 地址协议二选一）；未安装的便携版要以应用名称显示通知，还需要写 `HKCU\Software\Classes\AppUserModelId\com.voicedictation.app`。写这些注册表项需要用户同意，目前没有做。
7. 主窗口文案里 13 个没有代码引用的键已在提交 `0813186` 删除（清单见工作日志）；批次汇报里另外 2 个（`main.dictionary.importFailReason.emptyWord`、`.wordTooLong`）是按前缀动态引用的，保留。
