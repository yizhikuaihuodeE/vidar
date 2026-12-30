# Vidar 静默工作台

> **轻量级本地多 Agent 三权分立协作桌面端（Tauri 2 + Rust）**
> 选好项目文件夹，自由为 **策划师 / 执行人 / 检查者** 指定本机官方 CLI、模型与推理强度；既可单兵精准施工，也可一键 **`Swarm It!`** 多子代理并发冲锋。所有改动与项目历程都沉淀在本地目录，告别臃肿聊天记录与上下文降智。

---

## 核心特性

### 1. 三权分立 + 自选模型与推理强度（按成本自由搭配）
- **独立角色分工**：
  - **策划师（Planner）**：聚焦产品与使用视角，直接向你反馈**「预期效果 + 策划建议 + 涉及范围」**（底层任务书静默同步给执行人，不打扰视线）。
  - **执行人（Builder）**：在选定项目目录内落地代码或文档改动，交付时居中呈现**「做了什么 + 怎么使用 + 改动文件」**成果汇报卡。
  - **检查者（Reviewer）**：只读审阅改动，输出红/黄/绿三级审查卡片，任意阻塞项一键转入下一轮干净修改单。
- **异步模型与推理档位自选**：支持实时异步探测并缓存本机 `agy`、`opencode`、`gemini` 可用模型，支持 `agy --model/--effort` 与 `opencode -m provider/model#variant` 精细调档，自由兼顾旗舰质量与性价比成本。

### 2. `Swarm It!` 多子代理并发蜂群模式
- 一键发动 **2–4 路子代理并发施工**（核心落地、边界加固、成果整理、独立审计），优先自动分散调度本机多个已就绪官方 CLI，提速的同时天然避开单账号高频风控；
- 内置暗炭炽焰多通道实时进度面板与**「全部急停」**进程树清理按钮；默认不设强制超时，安心等待大任务完成。

### 3. 策划师独立记忆库 + 项目持久化任务历程
- **策划师专属长期记忆**：自动维护非敏感的**本机环境画像**（OS/架构、Python/Node/Rust/Git 与就绪 CLI）、用户自定义长期偏好备忘，以及跨项目 SQLite FTS5 经验检索——仅注入给策划师，执行人始终保持专注隔离。
- **项目级持久化历程（`.agent/history.json`）**：永久记录本项目的每次策划、执行、蜂群交付与验收结项；随时**「回看成果」**翻旧成品，或一键**「继续优化」**开启全新干净轮次（既不断档，又不带入历史报错降智）；支持星标置顶与删除无用试验记录。

### 4. 为非技术用户设计的友好体验
- **一键开启本地版本保护**：遇到普通非 Git 文件夹时，用通俗语言引导并一键初始化本地版本保护，立刻解锁改动对比与按需手动快照回滚（默认关闭自动快照刷屏）。
- **默认简洁不臃肿**：参考文件默认折叠且自动提取中文标题说明；按需弹出**「改动对比 / 文档预览」**窗口，主界面保持 Apple / Notion 风格的通透浅色纸感（支持一键切换深色模式）。

### 5. 100% BYO-CLI 合规与防风控红线
- 仅通过本地子进程调用**未修改的官方 CLI**（原生支持 `agy`、`opencode --archived`、`gemini`、`codex`、`claude`，支持界面内自由添加自定义 CLI）；
- **零凭证接触**：绝不读取 OAuth Token，绝不构建 Raw Model Proxy 反代网关；
- **内置运行时守卫**：单 Provider 串行锁（Tokio 异步锁 + `fs2` 跨进程文件锁）、可配置冷却间隔，命中 ToS / `403` / `429` / 认证失败时**立即持久化熔断并原样报错，绝不自动重试**。

---

## 目录结构

```text
vidar/
├── src/                        # React 19 + TypeScript 浅色纸感前端（支持暗色切换）
│   ├── components/             # 顶栏、角色与模型弹窗、Swarm 竞技场、交付汇报卡、按需预览、历程/记忆抽屉
│   └── lib/                    # Tauri IPC 桥接与 Unified Diff 解析器
├── src-tauri/                  # 纯 Rust 原生后端（Tauri 2）
│   └── src/
│       ├── config.rs           # 本地配置、5 大官方 CLI 探测与异步模型列表拉取
│       ├── workspace.rs        # .agent/ 懒初始化、任务历程持久化、一键本地版本保护、手动快照回滚
│       ├── planner_memory.rs   # 策划师独立记忆库、非敏感本机画像与历史项目概览
│       ├── context_packer.rs   # 严格白名单上下文拼装与敏感文件拦截
│       ├── guardrails.rs       # 单 Provider 串行锁、冷却与风控立即熔断
│       ├── runner.rs           # tokio 流式单兵与 Swarm 并发执行器（Windows 无黑框 + 进程树急停）
│       └── memory.rs           # SQLite FTS5 跨项目去噪记忆（中英文混合检索）
└── .github/workflows/
    └── release.yml             # 推送 v* Tag 自动构建 Windows / macOS / Linux 三端安装包
```

---

## 本地开发与构建

### 前置依赖
- Rust（stable）+ 平台 C/C++ 编译链（Windows 需 MSVC Build Tools）
- Node.js 20+

### 常用命令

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

# 启动原生桌面端开发模式
npm run tauri dev

# 构建轻量级原生桌面可执行文件（或完整安装包）
npx tauri build --no-bundle
npm run tauri build
```

---

## 开源协议

本项目基于 [MIT License](LICENSE) 开源。
