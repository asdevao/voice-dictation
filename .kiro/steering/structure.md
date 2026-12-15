# 目录结构（structure.md）

| 版本 | 日期 | 说明 |
| --- | --- | --- |
| v1.0 | 2026-12-13 | 初版 |
| v1.2 | 2026-12-15 | 原版对照资料移到 `docs/local-reference/`（仅本机，不提交） |
| v1.1 | 2026-12-13 | 已被 v1.2 取代：同步多文件文案目录 `src/i18n/zh/`、`src/i18n/en/` 与模拟层目录 `src/bridge/mock/`、补充后端 `net/`、`export.rs`、`platform.rs` |

```text
voice-dictation/
├── AGENTS.md、MEMORY.md、README.md
├── package.json、pnpm-lock.yaml、pnpm-workspace.yaml、tsconfig.json、vite.config.ts、index.html
├── playwright.config.ts、eslint.config.js、vitest.config.ts
├── docs/
│   ├── research/      调研、可行性评估、选型实测（带日期前缀）
│   ├── design/        architecture.md、architecture-review-*.md、ipc-contract.md、ui-parity-review-*.md、
│   │                  i18n/target-languages.json（翻译目标语种表）
│   ├── local-reference/  只在本机保存的原版对照资料（已在 .gitignore 里，不提交）
│   ├── work-log.md    分批次开发、复核与命令输出记录
│   └── plans/         阶段性实施与验收计划
├── .kiro/
│   ├── steering/      product.md、tech.md、structure.md
│   └── specs/windows-voice-dictation-v1/   requirements.md、design.md、tasks.md、spec.json
├── src/                       前端
│   ├── main.tsx               按 ?window= 参数选择窗口根组件
│   ├── styles/                tokens.css、base.css、各窗口样式
│   ├── i18n/                  index.ts、languages.ts、zh/、en/
│   ├── bridge/                index.ts、tauriBridge.ts、types.ts、mock/
│   ├── types/                 ipc.ts 等与 Rust 对齐的类型
│   ├── hooks/、components/    共享部分（标题栏、按钮、开关、对话框、键帽等）
│   └── windows/
│       ├── main/              首页、历史、使用情况、词典、首次启动引导
│       ├── settings/          6 个分类页
│       ├── recorder/          悬浮录音条
│       ├── language-picker/
│       └── toast-notice/
├── tests/
│   ├── unit/                  Vitest 单元测试
│   └── e2e/                   Playwright 用例与截图基线
└── src-tauri/
    ├── Cargo.toml、tauri.conf.json、capabilities/、icons/
    └── src/
        ├── main.rs、lib.rs、error.rs、types.rs、paths.rs、logging.rs、state.rs、i18n.rs
        ├── settings.rs、platform.rs、export.rs
        ├── db/
        ├── audio/
        ├── net/
        ├── asr/
        ├── processor/
        ├── win32/
        ├── dictation.rs
        ├── tray.rs、windows.rs
        └── commands/
```

## 分层规则

- `src/windows/**` 只做界面与交互，通过 `src/bridge` 调用后端，不直接调用 Tauri 接口（窗口自身的尺寸与位置除外）。
- `src-tauri/src/commands/` 只做参数解析与错误转换，业务逻辑放在 `db`、`audio`、`asr`、`processor`、`win32`、`dictation` 模块。
- 临时文件、调试脚本、测试截图一律放在 `C:\Users\<user>\AppData\Local\Temp\opencode\.drafts\<会话id>\`，不放进本项目目录。
