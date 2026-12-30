# Vidar 静默工作台 开发契约

## 1. 目录边界（Architecture）
- `src/`：React + TypeScript 浅色纸感前端；禁止在前端直接拼装命令行或硬编码路径，全部通过 `src/lib/api.ts` 调用 Tauri Command。
- `src-tauri/src/config.rs`：本地配置与官方 CLI 自动探测（零接触任何 OAuth Token / `~/.config` 凭证）。
- `src-tauri/src/workspace.rs`：`.agent/` 懒初始化与状态读写、Git Diff/快照/回滚、项目 Markdown 文件扫描。
- `src-tauri/src/context_packer.rs`：白名单上下文拼装，强制屏蔽 `.agent/runs/`、路径穿越、二进制与敏感文件。
- `src-tauri/src/guardrails.rs`：单 Provider 串行锁（异步锁 + 跨进程文件锁）、冷却间隔与风控立即熔断（零自动重试）。
- `src-tauri/src/runner.rs`：未修改官方 CLI 流式无头调度器，原始日志落盘 `.agent/runs/`，仅返回精简摘要。
- `src-tauri/src/memory.rs`：SQLite FTS5 跨项目去噪记忆（仅索引 `DECISIONS.md` 与 `HANDOFF.md`）。

## 2. 验证命令（Verification Commands）
- Rust 单元测试与编译检查：`cargo test --manifest-path src-tauri/Cargo.toml`
- 前端类型检查与生产构建：`npm run typecheck && npm run build`
- 前端单元测试：`npm test`
- Tauri 原生应用构建：`npm run tauri build`

## 3. 模型与工具路由（Model & Tool Routing）
- UI 与交互改动交付前，必须通过浏览器完成桌面端（1440×900）与移动端（390×844）双端视觉核验。
- CLI 适配与状态机改动必须先补齐对应 Rust `cargo test` 用例并通过后再交付。

## 4. 安全与合规红线（Non-Negotiable Rules）
- **100% BYO-CLI 合规**：仅调用本机未修改官方 CLI，严禁读取/缓存/转发 OAuth Token 或构建反代网关。
- **风控立即熔断**：命中 ToS / 403 / 429 / 账号受限 / 认证失败立即持久化熔断并原样报错，严禁自动重试。
- **改动隔离**：所有文件改动严格限制在用户选定的项目文件夹内，动文件前记录非破坏性 Git 快照。
