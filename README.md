# Vidar 静默工作台

> **轻量级本地多 Agent 统一大脑与透明协作桌面端（Tauri 2 + Rust）**
> 打破 `Antigravity (agy)`、`OpenCode`、`Claude Code`、`Codex CLI` 之间的孤岛壁垒——共享同一套跨端历史记忆、分层压缩画像与统一 Skills 技能库；在透明对话流中自由调度 **计划 / 执行 / 检查** 三权角色与 **`Swarm It!`** 并发蜂群。

---

## 核心特性（v0.3.0）

### 1. 告别冷启动摸黑：零 Token 项目代码地图 + 热续接上下文
- **零 Token 项目地图（`project_map.rs`）**：打开项目时纯 Rust 毫秒级扫描技术栈、关键入口文件、构建/测试命令与折叠目录树（上千资源目录自动压成一行，上限 3.2 KB），每次空白新对话自动注入，第一秒就省掉 80% 盲目摸索。
- **热续接 / 干净冷启双模式**：同任务连续微调时自动附带上一轮精炼状态摘要与涉及文件；切到全新模块时一键切回干净冷启，既不丢上下文也不滚雪球。

### 2. 防打架并发：`Swarm It!` Git Worktree 物理隔离 + 安全合并
- **Git Worktree 物理隔离（`worktree_swarm.rs`）**：对 Git 仓库，Swarm 自动在 Vidar 本地状态目录为每路并发子代理创建独立工作树与临时分支，并发施工期 100% 物理隔离、绝不互相覆盖写文件；硬约束禁止并行子代理互抢 GUI 窗口与常驻端口。
- **无冲突预检与安全合并**：全部完工后预检并安全合并回主工作区；若两路命中同一行冲突，保留主工作区现状并将完整 patch 存至 `.agent/runs/`，随后彻底清理临时工作树。

### 3. 打破壁垒：跨 Agent 记忆库与分层历史压缩（Palimpsest + Hermes 架构）
- **多端只读增量采集**：原生纯 Rust 只读扫描本机 `Antigravity`（`transcript.jsonl`）、`OpenCode`（只读 `opencode.db` SQLite）、`Claude Code`、`Codex CLI` 与 `Vidar` 历史会话（启动自动后台同步、零 PostgreSQL / 零 Python 依赖、绝不篡改原文件、绝不接触 OAuth 凭证）；内置真人口径去噪（自动剔除 `isMeta`、子代理 sidechain 与工具回显，严防历史 Prompt Injection）。
- **SQLite FTS5 + CJK Bigram 毫秒检索（L0）**：内置中英文混合双字索引，`< 15ms` 毫秒级跨端召回过往方案与排错经验，零大模型 Token 消耗。
- **双轨历史压缩（L1 / L2）**：支持**零 Token 确定性时间线摘要（L1）**与**按需脱敏 LLM 蒸馏（L2）**，沉淀出透明可随时编辑的 **`USER_PROFILE.md`**（个人技术栈与沟通习惯）与 **`PROJECT_MEMORY.md`**（项目共识与踩坑录），所有 Agent 共享生效。

### 4. 统一 Skills 中心 + Hermes 式自进化闭环
- **全端汇聚与一键打通**：自动发现 `~/.agents/skills/`、`~/.gemini/antigravity/skills/`、`~/.claude/skills/`、`~/.codex/skills/`、`~/.config/opencode/skills/` 与项目 `.agents/skills/`，一键跨 Agent 同步（Unix/macOS 优先符号链接，Windows 自动降级受管复制）。
- **Router 按需懒加载**：派发任务前仅匹配最相关的 Top 1–2 条 Skill 注入上下文，不膨胀系统提示词、保护 Prompt Cache。
- **任务后一键「沉淀为 Skill」**：复杂排错或交付完成后，直接将实战经验提炼为标准 `SKILL.md` 草稿，审阅保存后全端 Agent 即刻复用。

### 5. 告别黑盒：透明对话式三权工作台
- **极简布局**：左侧项目/历史会话/记忆/Skills 导航 + 主区顶部 **`计划 | 执行 | 检查`** 三权切页 + 中部实时流式对话流（全站统一 Markdown 渲染 + ANSI/CR 终端控制符清洗，告别日志框花屏） + 底部常驻对话框（发送即清空、支持多轮追问与**直接内联编辑 `TASK.md` 计划**）。
- **开发者模式 / 省心白话模式双轨切换**：开发者模式直给技术方案与实时工具流；省心模式突出预期效果、策划建议与大白话「怎么使用（How To Use）」指引。
- **`Swarm It!` 先拆任务再并发施工**：严格遵循 `1 计划 → 2 执行 → 3 检查` 顺序；执行阶段可一键将 `TASK.md` 拆分为 2–4 个低冲突独立子任务，调用你选定的执行人 CLI（如 3 个独立 `opencode --standalone` 进程）真并发干活，配实时进度面板与进程树连根急停按钮（默认不设强制超时）。
- **瞬时断流恢复与大项目友好**：识别上游瞬时网络断流（如 `No response.create frame`）并提供**一键断点续跑**（可选开启最多 2 次受控退避重试，绝不触碰风控熔断）；Diff 面板对上千个未跟踪文件按目录自动分组折叠；支持 `跟随系统 / 浅色 / 深色` 三态持久化主题。

### 6. 零侵入本地合规与进程树防孤儿守卫（BYO-CLI）
- **全局进程树急停与退出清理**：登记全部运行中的子进程 PID，无论点「急停」还是直接关闭 Vidar 窗口，均同步终结整棵子孙进程树（Windows `taskkill /T /F` + Unix `-pgid`），并对 OpenCode 全链路强制 `--standalone` 与独立插件隔离配置，彻底杜绝幽灵进程复活。
- **零项目污染**：仅在 `.agent/.gitignore` 内部写入 `*`，**绝不篡改用户项目根目录的 `.gitignore`**；跨端对话与项目记忆保存在本地应用数据目录。
- **零 API Key / 零代理 / OpenCode 纯净插件隔离**：仅通过子进程调用本机官方 CLI（原生适配 `agy`、`opencode --standalone`、`codex`、`claude` 及自定义 CLI，支持 Linux/Windows 跨平台 `agy models` 解析并自动隐藏冗余推理强度）；OpenCode 默认启用独立空插件配置目录（`OPENCODE_CONFIG_DIR`）与 `--standalone`，彻底隔离桌面端计划/护盾插件并确保急停 100% 终止后台进程。
- **运行时守卫**：同服务商串行锁、最小冷却间隔，命中 `403` / `429` / ToS 等风控词立即持久化熔断且**零自动重试**。

---

## 目录结构

```text
vidar/
├── src/                        # React 19 + TypeScript 透明对话式工作台前端（支持 system/light/dark）
│   ├── components/             # 跨端记忆中心、统一 Skills 中心、角色模型弹窗、Markdown 渲染、折叠 Diff、Swarm 面板
│   └── lib/                    # Tauri IPC 桥接与 Unified Diff 解析器
├── src-tauri/                  # 纯 Rust 原生后端（Tauri 2）
│   └── src/
│       ├── project_map.rs      # 零 Token 毫秒级项目代码地图生成与缓存（大资源目录自动折叠）
│       ├── worktree_swarm.rs   # Swarm Git Worktree 物理隔离、无冲突预检合并与自动清理
│       ├── session_ingest.rs   # 跨 Agent 只读增量采集、CJK Bigram FTS5、L1/L2 记忆压缩与会话持久化
│       ├── skills_hub.rs       # 统一 Skills 中心、跨 Agent 软链/镜像同步、Router 懒加载与自进化沉淀
│       ├── config.rs           # 本地配置、官方 CLI 探测与跨平台异步模型解析
│       ├── workspace.rs        # .agent/ 自忽略初始化、一键版本保护与按需手动快照
│       ├── context_packer.rs   # 白名单上下文拼装、双轨模式提示词与防注入历史引用隔离
│       ├── guardrails.rs       # 串行锁、冷却与风控立即熔断
│       ├── runner.rs           # tokio 异步流式执行器（ANSI/CR 清洗、瞬时断流识别、Swarm 并发）
│       └── memory.rs           # 项目决策与交付 FTS5 记忆索引
└── .github/workflows/
    └── release.yml             # 推送 v* Tag 自动构建 Windows / macOS / Linux 三端安装包
```

---

## 本地开发与构建

```bash
# 安装前端依赖
npm install

# 前端类型检查、单测与生产构建
npm run typecheck
npm test
npm run build

# Rust 后端静态检查与单元测试
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml

# 构建轻量级原生桌面可执行文件（或完整安装包）
npx tauri build --no-bundle
npm run tauri build
```

---

## 开源协议

本项目基于 [MIT License](LICENSE) 开源。
