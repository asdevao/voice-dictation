# 界面视觉一致性评审报告（与原版规范逐项比对）

| 文档版本 | 日期 | 状态 |
| --- | --- | --- |
| v1.0 | 2026-12-13 | 已被 v1.2 取代 |
| v1.1 | 2026-12-13 | 已被 v1.2 取代；新增第 5 节“处理状态”。第 1～4 节保留修改前的评审原文，没有改动 |
| v1.2 | 2026-12-15 | 已完成；第 1～4 节里两处逐字引用的原版整句（M-03）改为中性转述，指向原版资料文件的路径改为 `docs/local-reference/`，其余内容与 v1.1 相同 |

原版界面的逐字文案只保存在本机资料（`docs\local-reference\`，不随仓库发布），本文只写要点。

---

## 1. 结论

> 阅读提示（v1.1 追加）：下面第 1～4 节记录的是 2026-12-13 修改之前的状态。49 条偏差此后的处理情况见第 5 节。

本次逐项核对了主窗口（中英文 × 浅深色共 18 种状态及 860×600 最小尺寸）、设置窗口（6 个分页在中英文与浅深色下的 24 张截图及 540px 窄屏截图）、悬浮录音条窗口（口述、翻译实时预览、结果卡片）、语种选择器窗口（浅色与深色）以及悬浮提示窗口（输入提示与热词提示），并结合源码样式表（`src/styles/tokens.css`、各窗口 CSS/TSX、双语文案及 `src-tauri/tauri.conf.json`）与权威规范《原版视觉规格》（`docs/local-reference/original-visual-spec.md`）逐条比对。总体来看，底层色板变量（`tokens.css` 与 `original-color-tokens.md`）、录音胶囊的基础色值（`#4698FF` 与 `#B9FF7D`）、窗口数量与透明无焦点配置已经具备较好基础，但各窗口的信息架构、核心组件形态、控件规格、双语文案语义和局部排版与原版存在显著偏差，**总体视觉与交互一致度约为 55%–60%**。本次共发现 **49 条**已核实偏差，其中 **P0 严重偏差 15 条**（涵盖错误操作语义、文案与实际逻辑冲突、浮层遮挡控件、详情抽屉裁切按钮、深色模式选中对比度倒挂以及核心视觉结构缺失）、**P1 明显偏差 30 条**、**P2 细节打磨项 4 条**。

> 评审边界说明：按项目设计决策刻意移除的功能（桌面伙伴、账号登录、会员、下载手机版、历史云同步）及因产品名称更换或避开商业字体（Gilroy）产生的差异，均不计入偏差；本地化必需的新增设置页（服务配置、诊断）仅在通用视觉风格与共享组件层面核对一致度。

---

## 2. 汇总表

| 编号 | 窗口 | 状态 | 等级 | 我们的现状 | 原版规范（`original-visual-spec.md`） | 建议修改的位置 |
| --- | --- | --- | --- | --- | --- | --- |
| G-01 | 全局（主窗口、设置窗口） | 窗口标题栏与控制按钮 | P1 | 主窗口高 40px、设置窗口高 36px 的整行通栏 `TitleBar`（含底边分隔线与左上角标题），右上角控制按钮 30×28px、圆角 6px、`gap: 2px`，关闭按钮悬停 `#ff3650`。 | §2.1、§3.0（452–490 行）、§4.1（1308–1342 行）：无通栏标题栏；左右两栏通顶，右上角浮放 46×46px 直角按钮（无圆角、无间距，图标 `#939599`，悬停 `#17181a12`，关闭悬停 `#c42b1c`）。 | `src/components/TitleBar.tsx`、`src/components/TitleBar.css`（`.vd-titlebar`、`.vd-titlebar__control`）、`src/windows/main/Root.tsx`、`src/windows/settings/Root.tsx` |
| G-02 | 全局（窗口配置） | 主窗口最小尺寸与默认尺寸 | P1 | `main` 窗口 `width: 1040, height: 720, minWidth: 860, minHeight: 600`。 | §2.1（350–351 行）、§3.0（455 行）：页面最小尺寸 `body { min-width: 880px; min-height: 600px }`，设计宽度 1080–1100px。 | `src-tauri/tauri.conf.json`（`app.windows[0]`） |
| G-03 | 全局（色彩与字体变量） | 强调色体系偏红与 `--app-font-mono` 未定义 | P1 | `tokens.css` 新增 `--app-accent: #ff3650`（深色 `#f54960`）并用于侧栏选中竖条与图标、首页听写卡片顶边条与图标底、侧栏本周进度条、使用情况柱状图与引导进度条；`settings.css` 6 处引用 `--app-font-mono` 但 `tokens.css` 未定义；缺少 `--vd-bg-4`（深色 `#333437`）。 | §1.2（36–112 行）：`#ff3650`/`#f54960` 仅用于危险操作、错误与加急倒计时；常规界面以中性墨色（`#17181a`/`#f5f7fa`）、浅灰表面与琥珀黄（`#f6a30f`/`#ffb82e`）为主；深色存在 `--v11_color_bg_4: #333437`。 | `src/styles/tokens.css`、`src/windows/main/main.css`、`src/windows/settings/settings.css` |
| G-04 | 全局（通用控件） | 下拉选择框 | P1 | `Select.tsx` 使用浏览器原生 `<select>`（边框 `--app-border-strong`、圆角 8px），弹出菜单受系统默认样式控制，无自定义浮层与选中对勾。 | §3.3.7（987–1004 行）、§4.3.3（1409–1423 行）：全应用使用自绘组合框 `.appSelect`（圆角 9px，设置窗口 140×34px，历史页 32px 高且透明底，弹出浮层菜单含对勾图标）。 | `src/components/Select.tsx`、`src/components/Select.css` |
| G-05 | 全局（通用控件） | 开关（Switch） | P2 | `.vd-switch--md` 尺寸 `38×22px`、滑块 `18×18px`，开启后滑块固定 `#ffffff`，禁用透明度 `0.45`，无按压缩放。 | §4.3.2（1394–1407 行）：`.settingsSwitch`/`.appSwitch` 为 `36×20px`、滑块 `16×16px`、位移 `16px`，开启后滑块底色切为 `var(--app-surface-raised)`，按下 `scale(.96)`，禁用透明度 `0.62`。 | `src/components/Switch.css`（`.vd-switch--md`、`.vd-switch__thumb`） |
| G-06 | 全局（通用控件） | 键帽组件与引导大键帽 | P1 | `KeyCap.css` 仅有高 18/22/26px 的扁平圆角框，无右下角功能符号、无新手引导专用的 56×56px 物理按键样式与按下动效。 | §1.9（302–314 行）、§6.8（2245–2279 行）：全局 `kbd` 为白底 `#dedddb` 边框 `#242424` 文字；专用 `.shortcutKeycaps` 含 22×20px 小号键帽与 56×56px 物理引导键帽（含底部阴影厚度、按下高亮与鼠标按键图示）。 | `src/components/KeyCap.tsx`、`src/components/KeyCap.css` |
| G-07 | 全局（图标体系） | 侧栏图标选型、尺寸与描边 | P2 | 主窗口侧栏用 Lucide 线框图标 `Home`/`History`/`BarChart3`/`BookOpen`（17px、线宽 1.75），选中后保持线框；设置侧栏图标 18px、线宽 1.6。 | §3.1（608–620 行）、§4.1（1334 行）、§7（2302–2513 行）：主窗口 4 个导航图标为自绘 20×20px SVG（麦克风、时钟、仪表盘、带字母 A 书本），选中时切为实心填充；设置侧栏 Lucide 图标 20px、线宽 1.5。 | `src/windows/main/components/Sidebar.tsx`、`src/windows/settings/Root.tsx` |
| M-01 | 主窗口 | 整体骨架与工作区容器 | P1 | 侧栏宽 `204px`、底色 `--app-shell`（浅色 `#f5f6f7`）带右边框；右侧 `.vd-main-stage` 铺满无圆角白底（深色 `#141517`），缺少外层画布底色与圆角工作区卡片。 | §3.0（452–542 行）、§3.1（577–669 行）：网格 `203px minmax(0,1fr)`，侧栏底色 `--app-canvas`（浅色 `#f3f4f5`、深色 `#141517`），顶部内边距 `48px` 无右边框；右侧工作区装在 `border-radius: 20px` 的悬浮卡片内。 | `src/windows/main/main.css`（`.vd-main-shell`、`.vd-main-sidebar`、`.vd-main-stage`） |
| M-02 | 主窗口 | 侧栏导航样式、文案与底栏 | P1 | 导航选中项为白底卡片 + 边框 + 阴影 + 左侧 3px 红色竖条 + 红色图标；第二项中文写「历史记录」；底部独立放 `中 / EN` 切换条与整行「设置」按钮，本周字数用红蓝双色进度条。 | §3.1（577–669 行）：导航项高 38px、圆角 10px，选中仅用 `background: var(--app-control-active)`（无边框、无阴影、无红条）；第二项中文为「历史」；侧栏底部无语言切换条，本周已输入信息与 28×28px 设置图标按钮集成在底栏。 | `src/windows/main/components/Sidebar.tsx`、`src/windows/main/main.css`（`.vd-main-sidebar__*`）、`src/i18n/zh/main.ts` |
| M-03 | 主窗口 | 首页（标题行与操作语义） | P0 | 首页顶部为时段问候语「早上好 / Good morning」加副标题；模式卡片称「语音听写 / 语音翻译」，且卡片说明误写「按住或触发快捷键说话」。 | §3.2.2（693–711 行）、§3.2.3（712–737 行）及功能清单 Part 1 §B.3（121 行）：顶部标题为一句直接指导操作的提示语（按下快捷键立即开始口述，双手可以离开键盘）（`clamp(17px,2.2vw,20px)`、`#939599`）配右侧「查看演示 ?」；模式名为「口述」「翻译」；交互为短按一次开始、再次短按结束，并非按住说话。 | `src/windows/main/pages/HomePage.tsx`、`src/i18n/zh/main.ts`、`src/i18n/en/main.ts` |
| M-04 | 主窗口 | 首页（模式卡片样式） | P1 | 模式卡片带 3px 顶边红/蓝彩条、42×42px 彩色圆角图标框、行内蓝色「修改快捷键」链接与底部整宽操作按钮（「开始听写」「开始翻译」），卡片明显偏高。 | §3.2.3（712–737 行）：`.modeCard` 紧凑高度（约 110–124px）、圆角 16px，整卡直接点击触发，无顶边彩条、无卡片内修改快捷键链接、无底部全宽启动按钮，右下角展示快捷键键帽。 | `src/windows/main/pages/HomePage.tsx`、`src/windows/main/main.css`（`.vd-mode-card*`） |
| M-05 | 主窗口 | 首页（快捷工作区与今日记录） | P0 | 「快捷工作区」默认始终展开（含上下文多行输入框与最新识别结果框），且口述模式下也展示上下文框；在 1040×720 默认窗口下，「今日记录」整体被挤出首屏底部（仅露半行标题）。 | §3.2.4（738–772 行）、§3.2.5（773–805 行）：工作区支持折叠（常规空闲时不占据大块纵向空间），保证「今天」记录列表在首屏完整呈现；上下文输入框仅在非口述模式（如翻译）下显示。 | `src/windows/main/pages/HomePage.tsx`、`src/windows/main/main.css`（`.vd-workspace-card*`） |
| M-06 | 主窗口 | 首页（860×600 最小尺寸） | P1 | `@media (max-width: 960px)` 将 `.vd-home-modes` 折为单列，导致 860×600 下仅两张堆叠模式卡片即占满屏幕，工作区与今日记录完全不可见。 | §3.2.3（718 行）：最小窗口宽度（880×600）下两张模式卡片仍保持双列并排。 | `src/windows/main/main.css`（2290–2297 行 `@media (max-width: 960px)`） |
| M-07 | 主窗口 | 历史记录（详情状态） | P0 | 点击记录后在右侧展开 350px 粘性抽屉 `.vd-history-detail`。在 1040×720 截图中：1）抽屉底部「保存音频」「删除」按钮被底边裁切；2）左侧列表被挤压，导致失败条目的时间戳 `03:11 4 秒` 折到第二行。 | §3.3.6（959–986 行）：点击条目后整个内容区切入独立详情页 `.historyDetailPage`（返回按钮 + 日期时间标题 + 「复制全文」 + 正文/原文与译文分段），不采用左右分栏抽屉。 | `src/windows/main/pages/HistoryPage.tsx`、`src/windows/main/main.css`（`.vd-history-layout`、`.vd-history-detail`） |
| M-08 | 主窗口 | 历史记录（默认与窄屏/英文状态） | P1 | 1）列表行常驻复制/保存音频/删除图标与失败重试按钮；2）页头平铺保留期限下拉框、批量管理与清空记录按钮，无三点更多菜单，在英文 1040px 与 860×600 下页头按钮折行到标题下方；3）页面与筛选文案为「历史记录 / 听写」。 | §3.3.1–§3.3.4（826–944 行）：列表行悬停才出现复制按钮与三点更多菜单（含重试/保存音频/删除）；页头工具栏由分段筛选 + 搜索框 + 三点更多菜单组成（批量选择/清空历史收纳在菜单内）；本地保留期限独立成行卡片；中文为「历史 / 口述」。 | `src/windows/main/pages/HistoryPage.tsx`、`src/windows/main/main.css`（`.vd-page__header`、`.vd-history-card*`）、`src/i18n/zh/main.ts` |
| M-09 | 主窗口 | 历史记录（批量管理状态） | P1 | 在工具栏下方额外增加蓝色横条 `.vd-batch-bar`，记录行左侧使用系统原生方形蓝色复选框。 | §3.3.5（945–958 行）：直接以批量工具栏替换原筛选工具栏（含「全选筛选结果」「导出」「删除」「完成」），复选框为自绘 16×16px 圆形选中框（选中底色 `#f6a30f` 配白色对勾）。 | `src/windows/main/pages/HistoryPage.tsx`、`src/windows/main/main.css`（`.vd-batch-bar`） |
| M-10 | 主窗口 | 使用情况（默认状态） | P0 | 顶部用「最近 7 天语音输入」红色竖向柱状图替代 270° 环形仪表盘，下方排布 6 张等宽 3×2 卡片，导致 1040×720 首屏下「月度活跃热力图」几乎完全被推到视口之外。 | §3.4.1–§3.4.5（1013–1110 行）：上部为左侧 322px 宽的「本周录入字符」270° 双色圆弧 SVG 仪表盘 + 右侧 2×2 效率详情卡片与 2 张核心指标卡片组合，下方紧接按月翻页的 GitHub 风格周列打卡热力图。 | `src/windows/main/pages/UsagePage.tsx`、`src/windows/main/main.css`（`.vd-usage-*`） |
| M-11 | 主窗口 | 使用情况（英文界面） | P1 | 英文界面存在 4 处单复数语法错误：`1 active days this week`、`Current streak: 1 days`、`Longest streak: 1 days`、`1 active days in total`。 | §3.4.7（1128–1149 行）：英文天数应按单复数规则显示 `1 day` / `N days`。 | `src/i18n/en/main.ts`、`src/windows/main/pages/UsagePage.tsx` |
| M-12 | 主窗口 | 使用情况（分享成就卡弹窗） | P1 | 使用通用 `Dialog` 仅展示单一深色卡片，底部为「关闭 / 复制图片 / 下载 PNG 图片」，无多样式卡片轮播切换；入口按钮写「分享成就卡」。 | §3.4.6（1111–1127 行）：独立分享弹层，预览比例 `468 / 325`，带左右圆形切换箭头与底部圆点指示器切换 4 套卡片样式，底部提供「保存图片」「复制图片」；入口按钮为「分享给好友」。 | `src/windows/main/components/ShareCardModal.tsx`、`src/windows/main/shareCardCanvas.ts`、`src/windows/main/main.css`（`.vd-share-card*`） |
| M-13 | 主窗口 | 词典（默认与说明展开状态） | P1 | 1）单列宽卡片行，附带来源标签、创建日期与常驻编辑/删除图标；2）筛选多出「批量导入」共 4 项，页头平铺「导入 TXT」「+ 添加热词」，工具栏外露「批量删除」；3）点击 `(i)` 在页面内插入蓝色说明横幅推挤列表。 | §3.5.1–§3.5.5（1154–1250 行）：1）紧凑词条列表，无日期列，悬停浮现编辑/删除图标；2）筛选仅 3 项（全部/手动添加/自动识别），页头仅「添加新词」，TXT 导入集成在弹窗内，批量删除收纳在三点更多菜单中；3）`(i)` 悬停弹出深色浮层气泡，不推挤页面。 | `src/windows/main/pages/DictionaryPage.tsx`、`src/windows/main/main.css`（`.vd-dictionary-*`、`.vd-info-popover`、`.vd-word-list`） |
| M-14 | 主窗口 | 新手引导（整体框架与全部步骤） | P0 | 以居中弹窗卡片盖在 40px 标题栏下方并模糊透出主界面背景；顶部为 3 段横条 + `步骤 1 / 3` + 全部 3 步均有「跳过引导」；底部为通栏底栏。 | §6.5.1–§6.5.2（2084–2108 行）：独占整个主窗口的 880×600 纯色引导舞台（`--app-onboarding-stage`，浅色 `#eef0f2`、深色 `#0b0c0d`，不透出模糊主界面）；仅第 2 步起右上角出现「跳过教程」；底部居中为圆点进度与「第 N 步，共 3 步」。 | `src/windows/main/components/OnboardingOverlay.tsx`、`src/windows/main/main.css`（`.vd-onboarding-*`） |
| M-15 | 主窗口 | 新手引导（第 1 步） | P0 | 标题为「欢迎使用语音听写」，显示 3 条文字介绍 + 简易检测/试音按钮，无 10 秒录音波形与回放试听；未完成试音时「下一步 →」即为可用状态。 | §6.5.3（2109–2126 行）、§6.9（2280–2301 行）及功能清单 Part 1 §D.2（188 行）：Windows 第 1 步标题为「麦克风试音」，内嵌完整 10 秒录制波形与回放试音面板；未完成试音前主按钮为禁用的「试音后继续」，通过后启用为「继续」。 | `src/windows/main/components/OnboardingOverlay.tsx`、`src/i18n/zh/main.ts`、`src/i18n/en/main.ts` |
| M-16 | 主窗口 | 新手引导（第 2、3 步） | P0 | 第 2、3 步仅展示 26px 普通 `KeyCap` 与居中「开始练习」按钮，缺少 56×56px 物理键帽图示及按下高亮反馈，缺少底栏「修改快捷键」入口；第 3 步目标语种以徽章加链接展示而非标题同行触发器。 | §6.5.4–§6.5.5（2127–2169 行）、§6.8（2245–2279 行）及功能清单 Part 1 §D.2（189–190 行）：第 2 步标题「随便说点什么」、第 3 步标题「翻译为」+ 行内 104×32px 语种选择器；核心区展示 56×56px 物理键帽（或鼠标图示）引导用户短按全局快捷键演练；底栏含「修改快捷键」与「继续/完成」。 | `src/windows/main/components/OnboardingOverlay.tsx`、`src/windows/main/main.css`、`src/i18n/zh/main.ts` |
| S-01 | 设置窗口 | 侧栏布局与文案 | P1 | 侧栏宽 `180px`（含右分隔线），导航项高 `38px`、圆角 `8px`、`gap: 4px`，选中项为白底卡片 + 边框 + 阴影；英文第二项名为 `Shortcuts`。 | §4.1（1308–1364 行）：侧栏宽 `167px`（顶部 `54px` 留白），导航项高 `40px`、圆角 `6px`、`gap: 1px`、字号 `14px/20px`，选中仅用 `background: var(--app-control-active)`（无边框与阴影）；英文第二项名为 `Hotkeys`。 | `src/windows/settings/settings.css`（`.settings-body`、`.settings-sidebar`、`.settings-nav__item`）、`src/i18n/en/settings.ts` |
| S-02 | 设置窗口 | 保存状态浮层（常规、服务配置等） | P0 | 右下角固定浮层 `.settings-feedback`（`right: 20px; bottom: 18px`）在保存成功后显示绿色「已保存 / Saved」气泡，在浅深色、中英文多张截图中直接盖住最下方设置行的开关控件。 | §4.10（1662–1675 行）：`.settingsSaveStatus` 仅在保存中或保存失败时显示（尺寸小巧：`padding: 6px 9px; font-size: 10px`），保存成功后不常驻浮层，避免遮挡表单控件。 | `src/windows/settings/Root.tsx`、`src/windows/settings/settings.css`（`.settings-feedback`） |
| S-03 | 设置窗口 | 常规 · 深色模式（外观主题分段控件） | P0 | 深色模式下，`.settings-segmented` 轨道底色为 `--app-control`（`#232324`），选中按钮 `.settings-segmented__btn.is-active` 底色为 `--app-surface-raised`（`#202124`），选中块反而比轨道更暗，对比度微弱、难以辨认；另含多余图标与外边框。 | §4.3.1（1383–1393 行）：`.themeSegment` 为 `252×32px`（列比 `1.18fr .82fr .82fr`）、纯文字无图标、无外边框，且选中段在浅深色下均需明显高于轨道辨识度（深色宜用 `--app-control-active` `#2f2f30` 或 `--app-surface-elevated` `#292a2d`）。 | `src/windows/settings/settings.css`（`.settings-segmented`、`.settings-segmented__btn.is-active`） |
| S-04 | 设置窗口 | 通用页面版式 | P1 | 内容区 `.settings-page` 最大宽 `560px`（宽版 `680px`），内边距 `26px 32px 48px`，每页标题下方都带副标题，卡片圆角 `16px`。 | §4.2（1365–1380 行）：`.settingsPage` 最大宽 `462px`、`padding-top: 54px`，`h1`（20px/650/28px，`margin-bottom: 22px`）下方无副标题；常规卡片圆角 `20px`（快捷键/权限/关于卡片 `18px`），单行最小高 `66px`（音频行 `78px`）。 | `src/windows/settings/settings.css`（`.settings-content`、`.settings-page`、`.settings-card`）、各 tab 组件 |
| S-05 | 设置窗口 | 常规页内容组织与控件 | P1 | 1）拆分为 5 组卡片且每行均配描述文字；2）行标题多处偏离原版（「外观主题/界面语言/文本智能润色/默认翻译目标语言/识别后自动上屏/标点处理方式/实时显示流式字幕」）；3）缺「智能润色」右侧 `?` 悬停卡片；4）麦克风「去试音」改为跳转权限页而非原地弹窗；5）「新手引导」用次级按钮而非实心主按钮。 | §4.4（1458–1511 行）及功能清单 Part 1 §A.4（79 行）：常规页仅 2 张卡片（11 行常规设置 + 3 行「音频」卡片），多数行无副说明；行名为「皮肤主题/系统语言/智能润色/翻译语种/自动粘贴/标点展示/实时预览」；智能润色带 260px `?` 帮助气泡；麦克风旁为 54×32px「试音」按钮原地弹窗；新手引导为实心主按钮「重新查看」。 | `src/windows/settings/tabs/GeneralTab.tsx`、`src/windows/settings/settings.css`、`src/i18n/zh/settings.ts`、`src/i18n/en/settings.ts` |
| S-06 | 设置窗口 | 常规页（识别结果展示三选一） | P0 | 1）文案与代码逻辑及原版语义矛盾：中间选项 `value: 'dictation'` 标为「听写与翻译均显示 / Dictation & translation」，但 `recorder/Root.tsx:132` 仅在口述结果时显示；2）布局采用整行堆叠 + 3 张简笔线框缩略卡片（选中边框 1.5px `#ffb82e`）。 | §4.3.4（1424–1436 行）及功能清单 Part 1 §A.2（53–54 行）：右侧行内 `289.823px` 容器并排 3 张 `91.206×55.703px` 壁纸风格缩略图，选中外环 `3px solid #ec9e02`，文案为「不展示 / 口述结果 / 翻译结果」，对应两个独立布尔开关的组合。 | `src/windows/settings/tabs/GeneralTab.tsx`、`src/windows/settings/settings.css`（`.settings-result-cards*`）、`src/i18n/zh/settings.ts`、`src/i18n/en/settings.ts`、`src/windows/recorder/Root.tsx` |
| S-07 | 设置窗口 | 快捷键页 | P1 | 拆分为 2 张独立卡片（带 34px 图标方块与 `1/3 组` 徽章），顶部加方框提示条并新增右上角「恢复默认快捷键」按钮；快捷键槽位占满整行（高 40px）外置垃圾桶删除按钮；顶部提示语误写「按住快捷键开始说话，松开即可完成识别 / Hold a shortcut to speak, then release」。 | §4.5（1512–1546 行）：单一圆角 18px 卡片 `.shortcutSettingsCard`，顶部为无边框纯文字提示；两行左右分栏（`minmax(120px,1fr) minmax(178px,286px)`），标签为「语音润色快捷键」「翻译快捷键」；右侧槽位高 `34px`，内置 `28×32px` 的 `×` 删除按钮，下方 `min-width: 97px; height: 32px` 添加按钮。 | `src/windows/settings/tabs/ShortcutsTab.tsx`、`src/windows/settings/settings.css`（`.settings-shortcut-*`）、`src/i18n/zh/settings.ts`、`src/i18n/en/settings.ts` |
| S-08 | 设置窗口 | 权限设置页 | P1 | 扩增为 3 张卡片（麦克风状态卡含常驻「打开系统声音设置」与耗时毫秒数、内嵌 10 秒 20 柱试音面板、Windows 隐私与权限说明卡）。 | §4.6（1547–1571 行）：单一圆角 18px 卡片 `.permissionSettingsCard`，内含一行 80px 的「麦克风」行（左侧标题与状态句，右侧「检查麦克风 / 重新检测」，仅异常时显示「打开设置」），无内嵌试音面板与说明卡。 | `src/windows/settings/tabs/PermissionsTab.tsx`、`src/windows/settings/settings.css`（`.settings-perm-*`、`.settings-mictest*`） |
| S-09 | 设置窗口 | 关于页 | P1 | 包含 4 张卡片：顶部主卡片采用 68×68px 图标框 + 18px/700 标题 + 蓝色版本徽章 + 标语，下方另放本地路径卡、隐私说明卡与开源致谢卡。 | §4.9（1631–1661 行）：两张圆角 18px 卡片——`.aboutProductCard`（`padding: 18px`、42×42px 图标、16px/650 产品名，下方分隔线隔开版本行与更新行）+ `.aboutLinksCard`（两行 66px 链接行配右箭头）。 | `src/windows/settings/tabs/AboutTab.tsx`、`src/windows/settings/settings.css`（`.settings-about-*`） |
| S-10 | 设置窗口 | 540px 窄屏布局 | P1 | `settings.css:1533` 在 `@media (max-width: 560px)` 下即把侧栏折叠为 `56px` 纯图标列（540px 截图已看不到文字），且堆叠后的主题分段控件未撑满整行；`tauri.conf.json` 中设置窗口 `minWidth: 720`。 | §2.2（363 行）、§4.1（1357–1363 行）：宽度 `≤ 640px` 时侧栏缩为 `132px` 并保留文字标签，同时主题分段控件拉伸至 `width: 100%`；仅在宽度 `≤ 500px` 时收起为 `58px` 纯图标侧栏。 | `src/windows/settings/settings.css`（1507–1570 行）、`src-tauri/tauri.conf.json` |
| R-01 | 悬浮录音条 | 透明边距与动态尺寸公式 | P1 | 外容器内边距仅 `12px 16px 14px`，动态上报窗口尺寸仅外扩 `width + 32`、`height + 24`；默认窗口 `420×220`。 | §2.3（378 行）、§5.1（1715–1732 行）：外容器四周各留 `56px` 透明边距防阴影与光晕被裁切，公式 `width = ceil(max(265, noticeWidth) + 112)`、`height = ceil(noticeHeight + gap + 40 + 112)`，默认内容区 `265×134px`。 | `src/windows/recorder/recorder.css`（`.vd-window-recorder`）、`src/windows/recorder/Root.tsx`（179–189 行） |
| R-02 | 悬浮录音条 | 录音胶囊本体 | P0 | 胶囊内多出常驻半透明的圆形「停止」「取消」操作按钮和正计时器（`00:01`），翻译模式下还将语种按钮直接塞入胶囊内替代「直接说」，破坏原版 160×40px 极简胶囊形态。 | §5.2（1738 行）、§5.3（1767 行）、§5.8（1852–1861 行）及功能清单 Part 2 §B.2（62、65 行）：录音中胶囊固定 `160×40px`，内部仅含 5 根波形柱 + 「直接说 / Speak now」（14px/500，`gap: 12px`），无停止/取消按钮与常规正计时器；翻译语种条 `.translationTarget` 独立悬浮在胶囊上方或嵌入预览框顶部。 | `src/windows/recorder/RecordingCapsule.tsx`、`src/windows/recorder/recorder.css`（`.vd-capsule*`） |
| R-03 | 悬浮录音条 | 5 根波形柱动画 | P1 | `@keyframes vd-voice-wave` 仅改变 `filter: brightness(0.96 -> 1.16)`，无 `scaleY` 高度起伏；5 根柱共享同一时长且延迟为等差 `0s–0.36s`。 | §5.3（1754–1767 行）：`voiceWave` 驱动 `scaleY(0.58 -> 1.08)` 与 `opacity(0.68 -> 1)`，`voiceWaveLive` 动态叠加 `--bar-level`；5 根柱周期分别为 `[840, 720, 640, 760, 880]ms`，延迟为 `[-172, -86, 0, 86, 172]ms`。 | `src/windows/recorder/Waveform.tsx`、`src/windows/recorder/recorder.css`（`.vd-waveform*`） |
| R-04 | 悬浮录音条 | 思考中、完成与取消状态 | P1 | 思考中显示普通 `Loader2` 旋转图标 +「润色中…/翻译中…/思考中…」，缺少边框跑马灯与文字流光；胶囊文字 `13px` 色 `#e6e8ec`；完成对勾为绿色 `#5dc88a`（15px），取消多出 `X` 图标；缺人声外圈 `:before` 呼吸环。 | §5.2（1745–1750 行）、§5.4（1774–1781 行）：思考中无转圈图标，仅「思考中 / Thinking」（无省略号）配 1.8s 文字流光 + 1.35s 边框跑马灯；文字 `14px/500` 色 `#d2d3d6`；完成对勾 16px 蓝色 `#78b5ff`（文字 `#d8e9ff`）；已取消无 `X` 图标。 | `src/windows/recorder/RecordingCapsule.tsx`、`src/windows/recorder/recorder.css`、`src/i18n/*/recorder.ts` |
| R-05 | 悬浮录音条 | 结果卡片状态 | P0 | 展示结果卡片时直接隐藏下方胶囊（`showCapsule` 为 `false`），并将粘贴状态提示与「点击复制」按钮全部塞入拉宽至 352px 的结果卡片底部 `footer`。 | §5.4（1778 行）、§5.5（1798–1809 行）：上方为固定 `265×82px` 的 `.recorderResultToast`（仅头部提示文字 + 关闭按钮 + 最多 2 行正文），下方**保留 160×40px 胶囊**并整颗胶囊变为点击复制按钮（18px 双层复制图标 +「点击复制 / 复制中 / 重试复制」）。 | `src/windows/recorder/Root.tsx`、`src/windows/recorder/ResultCard.tsx`、`src/windows/recorder/RecordingCapsule.tsx`、`src/windows/recorder/recorder.css` |
| R-06 | 悬浮录音条 | 实时预览面板 | P1 | 宽达 `352px`，带蓝/绿彩色边框与背景径向光晕、顶部带「实时识别 / 实时译文」小标签、正文末尾有闪烁竖线光标，翻译模式上下双区堆叠无语种选择条；缺少 1/2/3 行高度平滑过渡与新字 12 级墨迹渐显。 | §5.7（1828–1850 行）、§5.8（1861 行）：宽 `256px`（含语种条时 `265px`），中性边框 `1px solid #3b3c40`、底色 `#0b0c0dcc`、文字 `#969799`（14px/20px），无小标签头与闪烁光标；翻译模式顶部内嵌「翻译为 + 语种按钮」；高度按 1/2/3 行在 `54/66/78px` 平滑变化并带 12 级新字渐显。 | `src/windows/recorder/LiveTranscriptPanel.tsx`、`src/windows/recorder/recorder.css`（`.vd-live-panel*`） |
| R-07 | 悬浮录音条 | 时长预警、失败与提示条 | P1 | 1）倒计时用单个圆角徽章 `59s` 与波形并排，加急边框 `#ff6b4a`；2）失败时隐藏胶囊改弹独立气泡 `FeedbackBanner`；3）快捷键结束提示未渲染 `kbd` 键帽与 21×21px 圆形关闭按钮。 | §5.4（1779–1781 行）、§5.6（1812–1826 行）、§5.9（1863–1881 行）：时长预警在胶囊内以两位独立数字格（`10.438×20px`，常规 `#2f2f30`、≤10 秒 `#f54960`）替换波形；失败状态下胶囊自身加宽至 `245px` 并按级别着色；提示条 `min-height: 60px; padding: 17px`，含 `kbd` 键帽与 21×21px 圆形关闭按钮。 | `src/windows/recorder/RecordingCapsule.tsx`、`src/windows/recorder/FeedbackBanner.tsx`、`src/windows/recorder/Root.tsx`、`src/windows/recorder/recorder.css` |
| R-08 | 悬浮录音条 | 翻译目标语种文案 | P2 | 翻译按钮写「译为 英文 / To English」，`languages.ts` 中 `en` 中文名为「英文」。 | §5.8（1859 行）及功能清单 Part 2 §G（213 行）：语种条标签为「翻译为 / Translate to」，`en` 中文界面规范化显示为「英语」。 | `src/i18n/zh/recorder.ts`、`src/i18n/en/recorder.ts`、`src/i18n/languages.ts` |
| L-01 | 语种选择器 | 整体结构与列表网格 | P0 | 顶部多出「选择目标语言」标题行与关闭按钮（加搜索框共占约 90px）；常用语言用单行药丸按钮（无本语名）；所有语言为单列长列表（一屏仅可见 6–7 项）。 | §6.1（1941–1990 行）：顶部直接为 40px 无框通栏搜索栏（占位「搜索语种」），无标题栏与关闭按钮；「常用语言」与「所有语言」分组均使用 **3 列网格**（`repeat(3, minmax(0,1fr))`，每格最小高 46px，两行显示本语名 + 中文名）。 | `src/windows/language-picker/Root.tsx`、`src/windows/language-picker/language-picker.css` |
| L-02 | 语种选择器 | 选中样式、文字主副顺序与焦点环 | P1 | 列表项中文在前（13px/500）、本语在后同行并排（12px）；选中项使用浅蓝底 + 蓝字 + 无底色蓝色对勾；搜索框带明显蓝色焦点环。 | §6.1（1959、1975、1981–1985 行）：上方 `strong` 为本语名（12px/18px/400），下方 `small` 为中文名（10px/15px/400）；选中项为中性底色 `--v11_color_label_2` + 右侧深色实心圆形背景的反色对勾（16px）；面板内按钮与输入框均隐藏焦点环。 | `src/windows/language-picker/Root.tsx`、`src/windows/language-picker/language-picker.css` |
| L-03 | 语种选择器 | 右侧首字母索引条 | P1 | 独立 24px 宽灰底带左边框侧栏，列出全部 27 个字母（无词条字母置灰），选中字母用蓝色实心方块高亮。 | §6.1（1956、1987 行）：绝对悬浮在右侧的 13px 透明索引条（`top: 159px; right: 10px`），仅列存在的分组字母（13×13px，字号 10px），悬停与当前项仅文字变为琥珀色 `var(--app-warning)`。 | `src/windows/language-picker/Root.tsx`、`src/windows/language-picker/language-picker.css`（`.vd-lang-rail*`） |
| L-04 | 语种选择器 | 面板圆角、外边距与失焦关闭 | P1 | 外层留 6px 边距，面板圆角 20px（`--app-radius-lg`）；仅监听 `Escape` 关闭，未在 `window.blur` 时关闭窗口。 | §2.4（395、399 行）、§6.1（1967、1973–1974 行）：面板填满窗口无外边距，圆角 `8px`（`--app-radius-sm`）；按 `Esc` 或窗口失焦均立即关闭。 | `src/windows/language-picker/language-picker.css`、`src/windows/language-picker/Root.tsx` |
| T-01 | 悬浮提示窗（`toast-notice`） | 浅深色主题配色 | P0 | 卡片跟随系统浅色主题渲染为白底卡片（`--app-surface-card`），深色下为不透明 `#202124`，与始终深色半透明的悬浮录音条不统一。 | §2.5（407 行）、§2.6（418 行）、§6.2（2003、2009 行）、§6.3（2033 行）：输入提示与热词提示均强制深色（`color-scheme: dark`），固定底色 `#0b0c0dcc`、边框 `1px solid #3b3c40`、圆角 `12px`。 | `src/windows/toast-notice/toast-notice.css`（`.vd-window-toast-notice`、`.vd-toast-card`） |
| T-02 | 悬浮提示窗（`toast-notice`） | 输入提示（Typing Hint） | P1 | 左侧多出 30×30px 蓝色麦克风图标方块，正文拆成「语音输入更快」标题行 +「按 右 Alt 开始说话」两行；关闭按钮为无框方形叉号。 | §6.2（2005–2013 行）：单行深色条（`min-height: 60px; padding: 17px; gap: 32px`），无图标与标题行，直接展示「按 `<kbd>` 开始说话」（键帽高 24px、圆角 8px、底 `#2f2f30`），右侧 21×21px 圆形细框关闭按钮（`.5px solid #5f5f5f`）。 | `src/windows/toast-notice/Root.tsx`、`src/windows/toast-notice/toast-notice.css` |
| T-03 | 悬浮提示窗（`toast-notice`） | 热词提示（Hot Word Toast） | P0 | 1）倒计时改为卡片底边 2.5px 绿色直线进度条，缺少 20×20px 圆形 SVG 倒计时关闭环；2）多词渲染为横向药丸并多出左侧图标框与「全部撤销」；3）多词标题写「已将 N 个词汇加入词典」，且窗口固定高 96px 不支持纵向滚动列表与底部渐隐遮罩。 | §6.3（2029–2058 行）：1）右侧 20×20px 圆形 SVG 3 秒倒计时环（轨道 `#5f5f5f`、进度 `#d2d3d6`、中心 10px 叉号，悬停暂停）；2）无图标框、无「全部撤销」；3）多词标题「已识别 (N个) 词汇，将自动加入到词典」+ 纵向滚动列表（`max-height: 128px` + 28px 底部渐隐遮罩），每行左「「词」」右纯文字「撤销」；单词宽 `328–352px` 按字数动态计算。 | `src/windows/toast-notice/Root.tsx`、`src/windows/toast-notice/toast-notice.css`、`src-tauri/tauri.conf.json`、`src/i18n/zh/toast-notice.ts` |
| T-04 | 悬浮提示窗（`toast-notice`） | 窗口内容对齐方式 | P2 | 容器采用顶部对齐（`align-items: flex-start`），未按提示类型区分贴底居中与整窗居中。 | §2.5（406 行）、§2.6（417 行）：输入提示（`island-notice`）贴底居中（`justify-content: flex-end; align-items: center`）；热词提示（`hot-word-toast`）整窗居中（`place-items: center`）。 | `src/windows/toast-notice/toast-notice.css`（`.vd-window-toast-notice`） |

---

## 3. 按窗口分节的详细说明

### 3.1 全局设计常量、窗口配置与通用控件

1. **色彩变量与品牌氛围（G-03）**
   - `src/styles/tokens.css` 的底层色板（`--vd-bg-1` 至 `--vd-toast`）与 `docs/local-reference/original-color-tokens.md` 的浅深色值基本一致（仅缺 `--vd-bg-4`，原版深色 `#333437`）。
   - 核心偏差在于强调色的使用范围：我们在 `tokens.css:93` 定义了 `--app-accent: var(--vd-brand-accent)`（浅色 `#ff3650`、深色 `#f54960`），并广泛将其涂在主窗口侧栏激活竖条、激活图标、首页听写模式卡片顶边与图标底、侧栏本周进度条、使用情况柱状图、引导步骤进度条上。对照原版规范 §1.2（36–112 行），`#ff3650`/`#f54960` 是危险色（`--app-danger`），原版常规主界面以克制的黑白灰（`#17181a` / `#f3f4f5` / `#ffffff`）配合局部琥珀黄（`#f6a30f` / `#ffb82e`）和温和蓝/绿区分状态。
   - 此外，`src/windows/settings/settings.css` 有 6 处（第 875、998、1243、1301、1317、1424 行）引用 `font-family: var(--app-font-mono)`，但 `tokens.css` 与 `base.css` 中均未声明该变量，实际在 `light-zh-about.png` 和 `light-zh-diagnostics.png` 中路径与日志时间戳均回退为无衬线字体。

2. **窗口标题栏与窗口最小尺寸（G-01、G-02）**
   - 原版在 Windows 端（`original-visual-spec.md` §2.0、§3.0、§4.1）顶部没有独立通栏标题栏，左侧边栏与右侧内容区直达窗口顶边（侧栏顶部通过 `padding-top: 48px` / `54px` 与 `data-tauri-drag-region` 承载拖动），右上角直接浮放 `46×46px` 直角 Windows 控制按钮（`gap: 0`，关闭悬停 `#c42b1c`）。我们目前使用独立的 `TitleBar`（主窗口 40px、设置窗口 36px，带底部边框与圆角 30×28px 按钮），既额外消耗了顶部 36–40px 有效垂直空间（加重了 720px 与 600px 高度下的内容溢出），也让桌面窗口外观偏离原版的一体化侧栏造型。
   - `src-tauri/tauri.conf.json` 中 `main` 窗口 `minWidth: 860` 比原版 `body { min-width: 880px }`（§2.1 第 350 行）窄 20px，默认宽度 `1040` 也略小于原版 `1080–1100` 的设计区间。

3. **通用控件与图标（G-04、G-05、G-06、G-07）**
   - **下拉选择框**：`src/components/Select.tsx` 采用原生 `<select>`，在深色主题下系统级下拉面板样式不受应用 CSS 控制，也缺少原版 `.appSelect` 的自定义圆角菜单与选中对勾。
   - **开关**：`Switch.css` 的 `.vd-switch--md` 为 `38×22px`（滑块 18px、纯白），原版为 `36×20px`（滑块 16px，开启后滑块底色切为 `var(--app-surface-raised)`）。
   - **键帽**：`KeyCap.css` 缺少原版 §6.8 的 56×56px 物理键帽（带立体底边阴影、按下反馈）以及鼠标按键图示，导致新手引导第 2、3 步无法还原原版核心视觉焦点。
   - **图标**：主窗口侧栏使用了 17px 常规线框 Lucide 图标，未采用原版 4 枚 20×20px 自绘主题 SVG（首页麦克风、历史时钟、使用情况仪表盘、词典书本 A，选中切为实心）。

---

### 3.2 主窗口（`main`）

对照截图：`lane-f2/screens/{zh|en}-{light|dark}-*.png`（涵盖 18 种状态与 860×600 最小尺寸）。

1. **整体骨架与侧栏（M-01、M-02）**
   - 在 `zh-light-home.png` 与 `zh-dark-home.png` 中，右侧内容区铺满整个右半窗口，四周没有原版 §3.0（491–542 行）的 `--app-canvas` 留白与 `border-radius: 20px` 悬浮工作区白卡片（深色 `#202124` 卡片）；侧栏宽 `204px`（原版 `203px`），浅色底色为 `#f5f6f7` 而非原版 `#f3f4f5` 且多出右侧边框。
   - 侧栏导航激活项用了白底卡片 + 边框 + 投影 + 3px 红条 + 红色图标，明显重于原版纯粹的 `--app-control-active` 底色块。第二项导航中文为「历史记录」，原版为简洁的「历史」。侧栏底部多出独立 `中 / EN` 切换条，将原版位于设置 → 常规的语言切换前置到了侧栏。

2. **首页与 860×600 最小窗口（M-03、M-04、M-05、M-06）**
   - **文案与语义（P0）**：`zh-light-home.png`、`en-light-home.png` 顶部写「早上好 / Good morning」，原版 §3.2.2（693–711 行）顶部是直接指导操作的提示句（意思是用快捷键立即开始，不必再敲键盘）。两张模式卡片不仅名称不同（「语音听写 / 语音翻译」vs 原版「口述 / 翻译」），描述文字还写成「按住或触发快捷键说话」，与原版「短按一次开始、再次短按结束」的核心触发方式（功能清单 Part 1 §B.3 第 121 行）不符。
   - **首屏空间被挤占（P0）**：由于两张模式卡片高大（含顶部 3px 彩条、42px 图标框、快捷键行、底部全宽按钮），加上下方「快捷工作区」默认始终展开（含大块多行文本框与最新结果框，且在口述模式下也展示上下文框），在 `1040×720` 下「今日记录」整体被推到首屏底边之外，仅在底缘露出半行文字。
   - **860×600 最小尺寸（P1）**：`src/windows/main/main.css:2290` 在 `max-width: 960px` 就把 `.vd-home-modes` 折为单列，导致 `zh-light-home-min-860x600.png` 中仅两张竖排模式卡片就几乎塞满整个 600px 高度，快捷工作区仅露顶边，今日记录完全不可见。

3. **历史记录页（M-07、M-08、M-09）**
   - **详情抽屉布局破损（P0）**：在 `zh-light-history-detail.png` 与 `zh-dark-history-detail.png`（1040×720）中，右侧 350px 粘性抽屉 `.vd-history-detail` 纵向空间不足，底部的「保存音频」「删除」按钮被窗口底边裁切掉一半；同时左侧列表可用宽度被大幅压缩，导致失败记录行的时间戳 `03:11 4 秒` 被迫换行到标签下方。原版 §3.3.6（959–986 行）采用整页切换的 `.historyDetailPage`，从根本上不存在分栏挤压与按钮裁切问题。
   - **工具栏与列表行（P1）**：原版把「批量选择」「清空历史」收在三点更多菜单中，每条记录也仅在悬停时显示复制与三点菜单；我们将全部操作平铺在页头与每行右侧，导致在 `en-dark-history-batch.png`（1040px）与 `zh-light-history-min-860x600.png`、`en-light-history-min-860x600.png` 中，页头右侧按钮组被迫整体折行到标题下方。
   - **批量模式（P1）**：`zh-light-history-batch.png` 在工具栏下方多出一条蓝色横幅并使用原生方形复选框，原版 §3.3.5 直接替换筛选工具栏并使用 16×16px 琥珀黄（`#f6a30f`）圆形勾选框。

4. **使用情况页与分享成就卡（M-10、M-11、M-12）**
   - **核心图表与版式（P0）**：在 `zh-light-usage.png`、`zh-dark-usage.png`、`en-dark-usage.png` 中，顶部是占满全宽的「最近 7 天语音输入」红色柱状图，下方是 6 张等大 3×2 卡片，下方「月度活跃热力图」在 `1040×720` 下几乎完全被推至视口之外（仅露最上方半行标题）。原版 §3.4（1013–1110 行）是左上 322px 宽的 270° 双色圆弧 SVG 仪表盘 + 右侧紧凑 2×2 效率卡与 2 张核心指标卡，下方首屏内即可看到周列打卡热力图。
   - **英文单复数错误（P1）**：在 `en-dark-usage.png` 与 `en-light-usage-min-860x600.png` 中，数值为 1 时直接拼接复数 `days`，出现 `1 active days this week`、`1 days`（出现 2 处）、`1 active days in total` 共 4 处语法错误。
   - **分享弹窗（P1）**：`zh-light-usage-share-card.png`、`zh-dark-usage-share-card.png` 仅在常规白色/深色对话框内展示单张固定样式卡片，缺少原版 §3.4.6 的 4 套样式轮播箭头、底部圆点指示器及 `468 / 325` 画幅。

5. **词典页（M-13）**
   - 在 `zh-light-dictionary.png`、`en-dark-dictionary.png` 中，词条以单列宽卡片排布并附带创建日期与常驻编辑/删除按钮，来源筛选多出「批量导入」共 4 项（原版仅全部 / 手动添加 / 自动识别），页头平铺「导入 TXT」「+ 添加热词」，工具栏外露「批量删除」。
   - 在 `zh-light-dictionary-info.png` 中，点击标题旁 `(i)` 图标会在页面流中插入整块蓝色横幅 `.vd-info-popover` 把下方工具栏和列表整体往下推挤，而原版 §3.5.2（1188–1195 行）为悬停浮层深色说明气泡，不改动页面布局。在 `en-light-dictionary-min-860x600.png` 中，页头按钮同样因宽度不足折行到副标题下方。

6. **新手引导（M-14、M-15、M-16）**
   - 核对 `zh-light-onboarding-step1.png`、`step1-checked`、`step2-recording`、`step2-done`、`step3`、`zh-dark-onboarding-step1.png`、`en-light-onboarding-step3.png` 及 `zh-light-onboarding-step1-min-860x600.png`：
     - **舞台架构（P0）**：原版 §6.5.1 是独占整个主窗口的 880×600 纯色舞台（浅色 `#eef0f2`、深色 `#0b0c0d`），我们做成了盖在 40px 标题栏下方、背景模糊透出主界面的弹窗卡片（在 860×600 最小尺寸下卡片几乎顶满上下边缘）。顶部 3 段横条 + 全程显示「跳过引导」与原版底部圆点进度 + 第 2 步起右上角「跳过教程」差异明显。
     - **第 1 步门禁与试音能力（P0）**：原版 Windows 第 1 步聚焦「麦克风试音」（内嵌 10 秒录制波形、音量条、收音判定与回放试听），未完成试音时底部主按钮为禁用状态的「试音后继续」；我们第 1 步是「欢迎使用语音听写」文字列表 + 简单检测按钮，且未试音即可直接点击「下一步 →」。
     - **第 2、3 步键帽与入口（P0）**：原版第 2 步（「随便说点什么」）与第 3 步（「翻译为」+ 行内语种选择器）以居中 56×56px 物理键帽演示为核心，引导用户真实按下全局快捷键练习，并在底栏提供「修改快捷键」入口；我们仅放了 26px 普通 `KeyCap` + 手动点击的「开始练习听写/翻译」按钮，既无 56×56px 物理键帽，也无「修改快捷键」按钮。

---

### 3.3 设置窗口（`settings`）

对照截图：`lane-f3/{light|dark}-{zh|en}-{general,shortcuts,permissions,services,diagnostics,about}.png` 与 `narrow-540-light-zh-general.png`（共 25 张）。

1. **浮层遮挡控件与深色主题对比度倒挂（S-02、S-03，均为 P0）**
   - **右下角「已保存 / Saved」遮挡开关**：在 `light-zh-general.png`、`dark-zh-general.png`、`dark-en-general.png`、`light-zh-services.png`、`dark-en-services.png` 共 5 组典型截图中，固定定位在 `right: 20px; bottom: 18px` 的 `.settings-feedback` 浮层直接覆盖了页面最下方设置行的开关控件（「实时显示流式字幕 / Live streaming preview」和「启用 AI 文本润色 / Enable AI polish」），严重影响可见性与点击操作。原版 §4.10（1662–1675 行）明确只在保存中或出错时显示极小状态标签（10px 字号），保存成功不常驻显示。
   - **深色模式主题分段控件明度倒挂**：在 `dark-zh-general.png` 与 `dark-en-general.png` 中，`.settings-segmented` 轨道底色为 `--app-control`（`#232324`），而选中项 `.settings-segmented__btn.is-active` 取 `--app-surface-raised`（`#202124`），结果选中项比外层轨道反而更黑，在视觉上呈现凹陷且几乎与轨道融为一体。深色模式下选中项应采用明度高于轨道的底色（如 `#2f2f30` 或 `#333437`），并按原版 §4.3.1 去掉多余图标与外边框。

2. **识别结果展示三选一语义矛盾（S-06，P0）**
   - 在 `src/i18n/zh/settings.ts:66` 与 `src/i18n/en/settings.ts:86` 中，中间卡片（`value: 'dictation'`）文案写为「听写与翻译均显示 / Dictation & translation」，但 `src/windows/recorder/Root.tsx:132-133` 的实际判断逻辑是 `settings.resultDisplay === 'dictation' && state.result.kind === 'dictation'`（即仅听写时显示、翻译时不显示），造成界面文案与程序行为直接矛盾。
   - 对照原版 §4.3.4（1424–1436 行）与功能清单 Part 1 §A.2（53–54 行），原版在右侧行内 `289.823px` 容器中并排展示 3 张 `91.206×55.703px` 桌面壁纸风格缩略图（选中外环 `3px solid #ec9e02`），文案分别为「不展示 / 口述结果 / 翻译结果」。

3. **侧栏、通用版式与各分页差异（S-01、S-04、S-05、S-07、S-08、S-09）**
   - **侧栏与内容宽度**：原版侧栏 `167px`（激活项纯底色块，英文第二项 `Hotkeys`）、右侧单页最大宽 `462px` 且无页面副标题、常规卡片圆角 `20px`；我们侧栏 `180px`（激活项白底卡片加边框阴影，英文 `Shortcuts`）、右侧最大宽 `560px`/`680px` 且每页均带副标题、卡片圆角 `16px`。
   - **常规页**：我们拆成 5 个小节卡片并给每行附加灰色说明文字，视觉节奏比原版（仅 2 张卡片、多数行无副说明）明显拉长；缺少「智能润色」右侧 `?` 帮助气泡；麦克风行跳转到权限页，未在原地弹出试音弹窗；「新手引导」未用实心主按钮「重新查看」。
   - **快捷键页**：在 `light-zh-shortcuts.png`、`dark-en-shortcuts.png` 中，拆成 2 张带图标方块和 `1/3 组` 徽章的卡片，快捷键槽位满宽 40px 外配垃圾桶图标，且页头副标题仍写「按住快捷键开始说话，松开即可完成识别 / Hold a shortcut to speak, then release」，与原版短按切换交互及单一紧凑双栏卡片（§4.5）不符。
   - **权限设置页**：在 `light-zh-permissions.png`、`dark-en-permissions.png` 中，除麦克风状态卡外（其中「打开系统声音设置」在正常状态下也常驻显示，原版仅异常时显示），还额外内嵌了完整的 10 秒实时试音卡片与 Windows 隐私说明卡片，远重于原版单一 80px 行卡片（§4.6）。
   - **关于页**：在 `light-zh-about.png`、`dark-en-about.png` 中，顶部使用 68×68px 大图标框与蓝色版本徽章，下方共 4 张卡片（含数据路径、隐私说明、开源致谢），与原版 `.aboutProductCard`（42×42px 图标）+ `.aboutLinksCard` 两卡结构（§4.9）不同。

4. **540px 窄屏布局（S-10）**
   - 在 `narrow-540-light-zh-general.png`（宽 540px）中，因为 `src/windows/settings/settings.css:1533` 将折叠断点设在了 `@media (max-width: 560px)`，侧栏在 540px 时已经折叠为 56px 纯图标列，文字标签完全不可见；同时堆叠到下方的「外观主题」分段控件未拉伸至全宽。原版 §4.1（1357–1363 行）在 501–640px 区间保持 132px 带文字侧栏并将主题分段控件撑满整行，仅在 ≤500px 才切换为 58px 纯图标侧栏。

---

### 3.4 悬浮录音条窗口（`recorder`）

对照截图：`lane-f1/shot-recorder-dictate.png`、`shot-recorder-translate-live.png`、`shot-recorder-result-card.png`。

1. **胶囊形态偏离原版极简设计（R-02，P0）**
   - 对比 `shot-recorder-dictate.png`、`shot-recorder-translate-live.png` 与原版 §5.2–§5.3（1734–1767 行）：
     - 我们的胶囊加入了默认半透明（`opacity: 0.42`）的圆形「停止（方块）」与「取消（×）」按钮、录音后出现的 `00:01` 正计时器，并且在翻译模式下把「译为 英文 ∨」胶囊按钮直接塞进了主胶囊内部替代「直接说」，导致胶囊不再保持 `160×40px` 固定极简宽度，内部视觉元素拥挤。
     - 原版口述与翻译录音状态下胶囊严格固定 `160×40px`，内部仅居中显示 5 根波形柱 + 「直接说 / Speak now」（14px/500，间距 12px）；无停止/取消按钮、无常规正计时器；翻译目标语种栏 `.translationTarget` 独立悬浮在胶囊上方（开启实时预览时嵌在预览框顶部）。

2. **结果卡片隐藏了下方复制胶囊（R-05，P0）**
   - 在 `shot-recorder-result-card.png` 中，进入结果展示状态后下方胶囊消失，结果卡片自身被拉宽至最大 352px 并新增底部 `footer` 放置黄色粘贴状态警告与胶囊形「点击复制」按钮。
   - 原版 §5.4（1778 行）与 §5.5（1798–1809 行）明确由两部分上下叠加构成：上方是固定 `265×82px` 的紧凑结果卡（仅头部提示语 + 关闭 `×` + 最多 2 行正文），下方**保留 160×40px 胶囊**并整颗胶囊变为点击复制按钮（18px 双层复制图标 +「点击复制 / 复制中 / 重试复制」）。

3. **动效、预览面板、边距与特殊状态（R-01、R-03、R-04、R-06、R-07、R-08）**
   - **透明边距（R-01）**：外容器内边距 `12px 16px 14px` 远小于原版四周 `56px`，实际 Windows 透明窗口下容易裁切胶囊外发光与阴影。
   - **波形动画（R-03）**：`recorder.css:364` 的 `@keyframes vd-voice-wave` 只做亮度变化，缺少原版 5 根柱各自独立周期（`840/720/640/760/880ms`）与非对称延迟（`-172` 到 `+172ms`）的 `scaleY` 呼吸起伏。
   - **思考中与完成状态（R-04）**：思考中缺少 1.35s 边框跑马灯与 1.8s 文字流光渐变，且用了 `Loader2` 转圈与「润色中… / 翻译中…」等分叉文案（原版统一「思考中 / Thinking」无省略号）；已完成对勾为绿色 `#5dc88a`（原版蓝色 `#78b5ff`）。
   - **实时预览框（R-06）**：在 `shot-recorder-dictate.png` 和 `shot-recorder-translate-live.png` 中，`.vd-live-panel` 宽达 `352px`、带蓝/绿彩色边框与顶部大写标签「实时识别 / 实时译文」及末尾闪烁竖线光标，翻译模式上下两段同时展示原文和译文；原版 §5.7 为 `256px`（带语种条 `265px`）中性边框 `#3b3c40` 卡片，无小标签和闪烁光标，按 1/2/3 行在 `54/66/78px` 平滑展开并伴随 12 级新字渐显。
   - **时长预警、失败与提示条（R-07）**：倒计时未采用原版两位独立数字格（`10.438×20px`）替换波形；失败状态隐藏胶囊改弹 `FeedbackBanner`（原版直接将胶囊加宽至 `245px` 按级别变色）；结束提示未渲染 `kbd` 键帽与 21×21px 圆形关闭按钮。
   - **文案细节（R-08）**：翻译目标语种写「译为 英文 / To English」，原版为「翻译为 英语 / Translate to English」。

---

### 3.5 语种选择器窗口（`language-picker`）

对照截图：`lane-f1/shot-language-picker-light.png`、`shot-language-picker-dark.png`。

1. **结构与 3 列网格缺失（L-01，P0）**
   - 截图可见顶部多出「选择目标语言」标题行与关闭按钮，下方再放独立圆角边框搜索框，头部总高约 90px；「常用语言」采用单行药丸按钮（仅显示中文名）；「所有语言」采用单列长列表，在 490px 窗口高度内仅能同时看到约 6–7 个语种，浏览效率显著低于原版。
   - 原版 §6.1（1941–1990 行）顶部就是高度 40px 的无边框通栏搜索栏（无标题栏和关闭按钮），「常用语言」（6 项）和「所有语言」各拼音分组全部采用 **3 列等宽网格**（`repeat(3, minmax(0,1fr))`，每格最小高 46px），同屏信息密度接近我们的 3 倍。

2. **主副文字顺序、选中风格、字母索引与失焦关闭（L-02、L-03、L-04，P1）**
   - 我们每行先写中文再写本语（同行并排），选中用蓝色浅底 + 蓝色对勾，搜索框带明显蓝色焦点环；原版每格上方为 12px 本语名、下方为 10px 中文名，选中为中性底色 `--v11_color_label_2` 配深色实心圆形反色对勾，面板内显式隐藏焦点环。
   - 我们的右侧字母索引是 24px 宽的灰底带左边框独立侧栏，列出 27 个字母并用蓝色实心方块标出当前字母；原版是 13px 宽透明悬浮索引条，仅列出存在的分组字母，选中项仅文字高亮为琥珀色 `var(--app-warning)`。
   - 我们的面板有 6px 外留白和 20px 圆角，且 `Root.tsx` 未监听 `window.blur` 自动关闭；原版面板撑满窗口、圆角 8px（`--app-radius-sm`），失焦即关闭。

---

### 3.6 悬浮提示窗口（`toast-notice`）

对照截图：`lane-f1/shot-toast-typing-light.png`、`shot-toast-hotword-dark.png`。

1. **浅色主题渲染为白底（T-01，P0）**
   - 在 `shot-toast-typing-light.png` 中，输入提示卡片随浅色主题变成白底卡片（`--app-surface-card: #ffffff`）；在 `shot-toast-hotword-dark.png` 中，底色是不透明 `#202124`。原版 §6.2–§6.3 将两类悬浮提示窗统一强制为深色半透明（`color-scheme: dark; background: #0b0c0dcc; border: 1px solid #3b3c40; border-radius: 12px`），与暗色录音条保持统一悬浮视觉语言。

2. **热词提示缺少环形倒计时与纵向滚动列表（T-03，P0）**
   - 在 `shot-toast-hotword-dark.png` 中，卡片底边放了一条 2.5px 绿色直线进度条，多词横向排成带蓝色「撤销」按钮的药丸并多出左侧绿色书本图标和顶部蓝色「全部撤销」，标题写「已将 2 个词汇加入词典」，窗口固定高度 96px 无法容纳纵向多词滚动列表。
   - 原版 §6.3（2029–2058 行）的核心识别元素是右上角 `20×20px` 圆形 SVG 3 秒倒计时关闭环（轨道 `#5f5f5f`、进度 `#d2d3d6`、悬停暂停、中心 10px 叉号），无左侧图标框、无「全部撤销」与底边绿条；多词标题为「已识别 (N个) 词汇，将自动加入到词典」，下方为最大高 128px 的纵向滚动列表（带底部 28px 渐隐遮罩），每行左「「词」」右纯文字「撤销」。

3. **输入提示结构与对齐方式（T-02、T-04）**
   - 输入提示在 `shot-toast-typing-light.png` 中多出 30×30px 蓝色图标方块与「语音输入更快」标题行，关闭按钮为无框叉号；原版 §6.2 是极简单行深色条（`min-height: 60px; padding: 17px`），直接排布「按 `<kbd>` 开始说话」+ 右侧 21×21px 圆形细框关闭按钮（`.5px solid #5f5f5f`）。
   - 容器对齐方式目前统一为顶部对齐（`align-items: flex-start`），未按原版区分输入提示贴底居中、热词提示整窗居中。

---

## 4. 无法比对的项及原因

以下项目受原版逆向规范第 8 节（`original-visual-spec.md` 第 2514–2561 行）的信息边界、截图方式限制或产品范围取舍影响，无法进行逐像素比对：

| 类别 | 具体项目 | 无法比对的原因 |
| --- | --- | --- |
| 原版未确定的窗口数值（§8.1） | `main`、`settings`、`language-picker`、`island-notice`、`hot-word-toast` 在原版 Rust 二进制中的精确默认宽/高、最小/最大尺寸及初始屏幕坐标。 | 原版规范仅扫描可执行文件字符串，二进制中的数值常量未读出（仅能依据样式断点如 `main` 最小 880×600、浏览器预览面板 450×490 等线索比对）。 |
| 原版未确定的悬浮定位规则（§8.1、§8.4） | 录音浮窗、灵动岛输入提示、热词提示在不同显示器与缩放比例（DPI）下的精确屏幕锚点坐标与偏移像素。 | 原版规范标注为未确认，仅从日志字段推断录音浮窗参考目标窗口中心与工作区。 |
| 原版未确定的页面细节（§8.2） | 首页模式卡片底层渐变是否在实际运行中被覆盖；使用情况热力图最大可回翻月数；分享卡片 4 套模板内部逐元素精确版式；麦克风试音弹窗阴影后半段数值；新手引导键帽内功能键小标字号。 | 原版规范 §8.2 明确标注上述细节未在实际运行中实测或导出时截断。 |
| 字体版权替换（§8.3） | 原版内嵌的商业授权字体 `Gilroy`（4 个字重 `.otf`）。 | 禁止复用商业字体；本项目已改用系统无衬线字体栈，字形细微差异不计为偏差。 |
| 本次未采集静态截图的交互瞬时状态 | 录音条思考中（流光动画）、重连中、时长最后 60 秒/10 秒倒计时、失败状态、声音偏轻提示、录音结束快捷键提示；主窗口权限缺失横幅、历史与词典空状态、词典新增/编辑/导入弹窗；设置页快捷键录入中状态、系统试音运行中状态；单词热词提示（本次仅有双词热词提示截图）。 | 本次截图集未覆盖上述瞬时或弹窗状态；针对这些状态，本报告已通过直接核对 TSX/CSS 源码与原版规范给出了可验证的结构和样式偏差（如 R-04、R-07、T-03），实际动态帧渲染待真机运行补充目视核验。 |
| 有意移除或本地化新增的功能模块 | 移除项：桌面伙伴（`desktop-pet`）、登录/账户页与登录门禁、会员标识、侧栏活动横幅与下载手机版二维码、历史云同步、版本检查更新弹窗与意见反馈页。新增项：设置窗口「服务配置」与「诊断」分页、常规页本地专用项（历史保留策略镜像、终端粘贴方式、基础打字速度基准等）。 | 属于产品定位调整（个人本地版、无账号与云端服务），不构成视觉一致性偏差；新增分页仅按通用窗口版式、字体、浮层遮挡等全局规则进行核查。 |

---

## 5. 处理状态（v1.1 追加，2026-12-13）

第 1～4 节的 49 条偏差按窗口分给几个实现批次处理，每个批次完成后重新截图自查。下表的“orchestrator 复核”是 orchestrator 在提交 `0813186` 上查看各窗口拼图截图得到的结论；逐条的像素数值由实现批次自查，orchestrator 没有逐条复测。检查命令和截图清单见 `docs/verification/browser-acceptance-2026-12-13.md`。

| 条目 | 实现批次 | 批次自查结论 | orchestrator 复核 |
| --- | --- | --- | --- |
| G-01、G-03、G-04、G-05、G-06（标题栏按钮、设计变量、下拉框、开关、键帽） | 共享控件批次（`src/styles`、`src/components`） | 已修改 | 主窗口、设置窗口截图里这些控件外观正常。G-01 按评审条目的 46×46 实现，视觉规范 §3.0 写的是 52×46，两份文档的出入没有消除 |
| G-02（主窗口最小尺寸与默认尺寸） | Rust 批次（`src-tauri/tauri.conf.json`，`minWidth` 880） | 已修改 | 没有复测，需要 Tauri 运行时 |
| G-07（侧栏图标） | 主窗口部分由 F5，设置窗口部分由 F6 | 已修改 | 两处图标正常 |
| M-01～M-16（主窗口） | F5 | 16 条全部完成，自查两轮 | 首页、历史、使用情况、词典、新手引导的截图没有发现布局错位、截断、重叠、未翻译文案 |
| S-01～S-10（设置窗口） | F6 | 10 条全部完成 | 820 宽的 6 个分页和 500 宽的 3 个分页截图没有发现问题；两处与主题有关的观感现象见下 |
| R-01～R-08、L-01～L-04、T-01～T-04（录音条、语种选择器、悬浮提示窗） | F7 | 16 条全部完成 | 录音条 24 个状态、语种选择器、悬浮提示窗与规范描述一致 |

- P0 的 15 条（M-03、M-05、M-07、M-10、M-14、M-15、M-16、S-02、S-03、S-06、R-02、R-05、L-01、T-01、T-03）全部已修改。
- P1 的 30 条和 P2 的 4 条同样全部已修改，没有“不修”的条目。
- 实现批次为了让界面符合规范而删掉的两处：快捷键页的「恢复默认快捷键」按钮（规范 §4.5 里原版没有这个按钮，S-07）；关于页的软件更新一行（没有对应的桥接命令，S-09）。

保留的两处现象（取值与原版样式表的变量一致，没有改动；原版运行时的实际观感没有截图可比对）：

1. 浅色主题下设置窗口导航选中项的背景色几乎看不出来（`src/windows/settings/settings.css:87-90`，背景 `#f4f5f7`，侧栏底色 `#f3f4f5`），选中状态靠文字颜色区分。
2. 深色主题下「添加另一个」和「重新检测」按钮的边框色（`#232426`）与背景（`#202124`）接近，看起来像纯文字（`src/windows/settings/settings.css:1114-1139`）。

第 4 节列出的无法比对的项保持不变，留到真机验收时对照。
