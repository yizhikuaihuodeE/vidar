/**
 * Tauri 2 原生 IPC 桥接层（同时支持独立浏览器预览模式便于双端视觉验收）。
 */

import type {
  BootstrapState,
  CrossReviewResult,
  DecisionEntry,
  GitDiffInfo,
  HistoryRecord,
  MemoryMatch,
  PlannerMemoryBundle,
  PlannerNote,
  ProviderConfig,
  ProviderModelOption,
  RevisionPrepared,
  RoleAssignment,
  SnapshotRecord,
  StreamLogEvent,
  SwarmRunResult,
  SwarmStreamEvent,
  ThemeMode,
  WorkerRole,
  WorkerRunResult,
  WorkflowMode,
  WorkspaceState,
} from "../types/vidar";

export function isTauriRuntime(): boolean {
  return (
    typeof window !== "undefined" &&
    "__TAURI_INTERNALS__" in (window as unknown as Record<string, unknown>)
  );
}

async function tauriInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(cmd, args);
}

export async function pickProjectFolderDialog(): Promise<string | null> {
  if (!isTauriRuntime()) {
    return DEMO_PROJECT_DIR;
  }
  const { open } = await import("@tauri-apps/plugin-dialog");
  const selected = await open({
    directory: true,
    multiple: false,
    title: "选择项目文件夹",
  });
  return typeof selected === "string" ? selected : null;
}

export async function subscribeWorkerLogs(
  handler: (event: StreamLogEvent) => void
): Promise<() => void> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  const { listen } = await import("@tauri-apps/api/event");
  return listen<StreamLogEvent>("vidar://worker-log", (ev) => {
    handler(ev.payload);
  });
}

let demoSwarmListener: ((ev: SwarmStreamEvent) => void) | null = null;

export async function subscribeSwarmEvents(
  handler: (event: SwarmStreamEvent) => void
): Promise<() => void> {
  if (!isTauriRuntime()) {
    demoSwarmListener = handler;
    return () => {
      if (demoSwarmListener === handler) demoSwarmListener = null;
    };
  }
  const { listen } = await import("@tauri-apps/api/event");
  return listen<SwarmStreamEvent>("vidar://swarm-event", (ev) => {
    handler(ev.payload);
  });
}

const DEMO_PROJECT_DIR = "~/workspace/product-launch-kit";

const demoFiles: Record<string, string> = {
  "docs/release-plan.md": `# Q1 发布与用户增长方案

> 本文档由 **Vidar 静默工作台** 协同打磨，所有修改沉淀在本地文件夹中。

## 1. 核心目标
- 将首次上手引导耗时从 8 分钟缩短至 **90 秒以内**。
- 策划阶段直接反馈预期效果与建议，降低非技术用户的理解成本。

## 2. 三权分立执行边界
| 阶段 | 负责角色 | 交付产物 |
| :--- | :--- | :--- |
| 方案拆解 | 策划师（旗舰高推理） | 面向人的预期效果与策划建议 |
| 落地修改 | 执行人（高性价比快模型） | 代码或文档改动 |
| 独立复核 | 检查者（只读审查） | 红/黄/绿分级复核卡片 |`,
  ".agent/TASK.md": `# Current Task
- **Goal**: 为配置向导增加路径校验并更新发布说明
- **Scope (In)**: \`src/validator.ts\`, \`docs/release-plan.md\`
- **Scope (Out)**: 不改动登录鉴权逻辑`,
  "src/validator.ts": `export function validateWorkspacePath(input: string): { ok: boolean; error?: string } {
  const trimmed = input.trim();
  if (!trimmed) {
    return { ok: false, error: "项目文件夹路径不能为空" };
  }
  return { ok: true };
}`,
};

const demoModelsByProvider: Record<string, ProviderModelOption[]> = {
  agy: [
    { id: "gemini-4-neon-xhigh", label: "Gemini Neon (XHigh)" },
    { id: "gemini-4-neon-high", label: "Gemini Neon (High)" },
    { id: "gemini-4-carbon-medium", label: "Gemini Carbon (Medium)" },
    { id: "claude-opus-5-5-high", label: "Claude Opus 5.5 (High)" },
    { id: "claude-sonnet-5-5-medium", label: "Claude Sonnet 5.5 (Medium)" },
  ],
  opencode: [
    { id: "opencode-go/deepseek-v4.1-flash", label: "opencode-go/deepseek-v4.1-flash" },
    { id: "opencode-go/qwen3.7-plus", label: "opencode-go/qwen3.7-plus" },
    { id: "rivo/gpt-6.3-astra", label: "rivo/gpt-6.3-astra" },
    { id: "opencode/big-pickle", label: "opencode/big-pickle" },
  ],
  gemini: [
    { id: "auto", label: "Auto (auto)" },
    { id: "gemini-2.5-pro", label: "gemini-2.5-pro" },
    { id: "gemini-3.5-flash", label: "gemini-3.5-flash" },
  ],
};

let demoBootstrap: BootstrapState = {
  stateDir: "~/.local/share/vidar",
  settings: {
    recentProjects: [
      DEMO_PROJECT_DIR,
      "~/workspace/sym-orchestrator",
      "~/notes/weekly-research",
    ],
    roles: {
      planner: { providerId: "agy", model: "gemini-4-neon-high", effort: "high" },
      builder: {
        providerId: "opencode",
        model: "opencode-go/deepseek-v4.1-flash",
        effort: "medium",
      },
      reviewer: { providerId: "gemini", model: "gemini-2.5-pro", effort: "" },
    },
    workflowMode: "rigorous",
    theme: "light",
    dismissedTips: [],
    autoSnapshotBeforeRun: false,
    circuitBreakerKeywords: [
      "violation of Terms of Service",
      "403 Forbidden",
      "429 Too Many Requests",
    ],
    providers: [
      {
        id: "agy",
        displayName: "Antigravity (agy)",
        description: "Google Antigravity 官方 CLI，支持 --model 与 --effort 独立选型",
        command: ["agy", "--output-format", "text"],
        mode: "arg",
        promptFlag: "-p",
        stdinPromptFlag: null,
        stdinPromptText: "",
        modelFlag: "--model",
        effortFlag: "--effort",
        effortStyle: "flag",
        supportedEfforts: ["low", "medium", "high", "xhigh", "max"],
        roleArgs: { plan: ["--mode", "plan"], review: ["--mode", "plan"], implement: ["--mode", "accept-edits"] },
        maxConcurrency: 1,
        cooldownSec: 4,
        timeoutSec: 0,
        enabled: true,
        builtin: true,
      },
      {
        id: "opencode",
        displayName: "OpenCode CLI",
        description: "OpenCode 无头模式（--archived 不污染会话列表），支持模型与推理强度",
        command: ["opencode", "run", "--archived", "--format", "default"],
        mode: "arg",
        promptFlag: null,
        stdinPromptFlag: null,
        stdinPromptText: "",
        modelFlag: "-m",
        effortFlag: null,
        effortStyle: "model_hash",
        supportedEfforts: ["low", "medium", "high", "xhigh", "max"],
        roleArgs: { plan: [], review: [], implement: ["--auto"] },
        maxConcurrency: 1,
        cooldownSec: 3,
        timeoutSec: 0,
        enabled: true,
        builtin: true,
      },
      {
        id: "gemini",
        displayName: "Gemini CLI",
        description: "Google Gemini 官方无头 CLI，支持 -m 指定模型，适合独立交叉复核",
        command: ["gemini", "--skip-trust", "-o", "text"],
        mode: "stdin_with_arg",
        promptFlag: null,
        stdinPromptFlag: "-p",
        stdinPromptText: "请严格按照标准输入（stdin）中的任务包执行。",
        modelFlag: "-m",
        effortFlag: null,
        effortStyle: "none",
        supportedEfforts: [],
        roleArgs: { plan: ["--approval-mode", "plan"], review: ["--approval-mode", "plan"], implement: ["--approval-mode", "auto_edit"] },
        maxConcurrency: 1,
        cooldownSec: 3,
        timeoutSec: 0,
        enabled: true,
        builtin: true,
      },
      {
        id: "codex",
        displayName: "Codex CLI",
        description: "OpenAI Codex 官方 CLI（codex exec）",
        command: ["codex", "exec"],
        mode: "stdin",
        promptFlag: null,
        stdinPromptFlag: null,
        stdinPromptText: "",
        modelFlag: "-m",
        effortFlag: null,
        effortStyle: "none",
        supportedEfforts: ["low", "medium", "high"],
        roleArgs: { plan: ["--sandbox", "read-only"], review: ["--sandbox", "read-only"], implement: [] },
        maxConcurrency: 1,
        cooldownSec: 5,
        timeoutSec: 0,
        enabled: true,
        builtin: true,
      },
      {
        id: "claude",
        displayName: "Claude Code",
        description: "Anthropic Claude Code 官方 CLI",
        command: ["claude", "-p", "--output-format", "text"],
        mode: "stdin",
        promptFlag: null,
        stdinPromptFlag: null,
        stdinPromptText: "",
        modelFlag: "--model",
        effortFlag: null,
        effortStyle: "none",
        supportedEfforts: [],
        roleArgs: { plan: ["--permission-mode", "plan"], review: ["--permission-mode", "plan"], implement: [] },
        maxConcurrency: 1,
        cooldownSec: 4,
        timeoutSec: 0,
        enabled: true,
        builtin: true,
      },
    ],
  },
  providerStatuses: [
    {
      id: "agy",
      displayName: "Antigravity (agy)",
      description: "Google Antigravity 官方 CLI，支持 --model 与 --effort 独立选型",
      available: true,
      resolvedPath: "/usr/local/bin/agy",
      enabled: true,
      builtin: true,
      mode: "arg",
      command: ["agy", "--output-format", "text"],
      supportsModel: true,
      supportedEfforts: ["low", "medium", "high", "xhigh", "max"],
      timeoutSec: 0,
      circuitBreakerTripped: false,
      circuitBreakerReason: null,
      circuitBreakerTrippedAt: null,
    },
    {
      id: "opencode",
      displayName: "OpenCode CLI",
      description: "OpenCode 无头模式（--archived 不污染会话列表），支持模型与推理强度",
      available: true,
      resolvedPath: "/usr/local/bin/opencode",
      enabled: true,
      builtin: true,
      mode: "arg",
      command: ["opencode", "run", "--archived", "--format", "default"],
      supportsModel: true,
      supportedEfforts: ["low", "medium", "high", "xhigh", "max"],
      timeoutSec: 0,
      circuitBreakerTripped: false,
      circuitBreakerReason: null,
      circuitBreakerTrippedAt: null,
    },
    {
      id: "gemini",
      displayName: "Gemini CLI",
      description: "Google Gemini 官方无头 CLI，支持 -m 指定模型，适合独立交叉复核",
      available: true,
      resolvedPath: "/usr/local/bin/gemini",
      enabled: true,
      builtin: true,
      mode: "stdin_with_arg",
      command: ["gemini", "--skip-trust", "-o", "text"],
      supportsModel: true,
      supportedEfforts: [],
      timeoutSec: 0,
      circuitBreakerTripped: false,
      circuitBreakerReason: null,
      circuitBreakerTrippedAt: null,
    },
    {
      id: "codex",
      displayName: "Codex CLI",
      description: "OpenAI Codex 官方 CLI（codex exec）",
      available: false,
      resolvedPath: null,
      enabled: true,
      builtin: true,
      mode: "stdin",
      command: ["codex", "exec"],
      supportsModel: true,
      supportedEfforts: ["low", "medium", "high"],
      timeoutSec: 0,
      circuitBreakerTripped: false,
      circuitBreakerReason: null,
      circuitBreakerTrippedAt: null,
    },
    {
      id: "claude",
      displayName: "Claude Code",
      description: "Anthropic Claude Code 官方 CLI",
      available: false,
      resolvedPath: null,
      enabled: true,
      builtin: true,
      mode: "stdin",
      command: ["claude", "-p", "--output-format", "text"],
      supportsModel: true,
      supportedEfforts: [],
      timeoutSec: 0,
      circuitBreakerTripped: false,
      circuitBreakerReason: null,
      circuitBreakerTrippedAt: null,
    },
  ],
};

let demoPlannerMemory: PlannerMemoryBundle = {
  machineProfile: {
    os: "windows",
    arch: "x86_64",
    runtimes: ["Python: 3.14.10", "Node.js: v26.13.0", "Rust: 1.101.0", "Git: 2.56.0"],
    availableClis: ["Antigravity (agy)", "OpenCode CLI (opencode)", "Gemini CLI (gemini)"],
    detectedAt: "2026-12-30 15:05",
  },
  notes: [
    {
      id: "PM-001",
      category: "表达偏好",
      title: "方案面向人阅读",
      content: "汇报方案时优先讲清做完后的预期效果与取舍建议，少堆砌底层术语。",
      updatedAt: "2026-12-30",
    },
    {
      id: "PM-002",
      category: "技术习惯",
      title: "轻量原生优先",
      content: "桌面工具偏好 Tauri + Rust 轻量方案，界面风格偏好通透浅色纸感风。",
      updatedAt: "2026-12-30",
    },
  ],
  projectHistory: [
    {
      projectName: "product-launch-kit",
      projectDir: DEMO_PROJECT_DIR,
      decisionCount: 2,
      latestSummary: "补充路径安全校验并同步更新发布说明文档。",
    },
    {
      projectName: "sym-orchestrator",
      projectDir: "~/workspace/sym-orchestrator",
      decisionCount: 3,
      latestSummary: "完成多订阅防风控 MCP 调度器与 SQLite FTS5 去噪检索。",
    },
  ],
};

let demoWorkspace: WorkspaceState = {
  projectDir: DEMO_PROJECT_DIR,
  projectName: "product-launch-kit",
  initialized: true,
  isGitRepo: true,
  gitBranch: "main",
  gitHead: "9a4f2c1",
  changedFiles: ["src/validator.ts", "docs/release-plan.md"],
  taskMd: demoFiles[".agent/TASK.md"],
  decisionsMd: "",
  reviewMd: "",
  handoffMd: "",
  decisions: [
    {
      id: "D-001",
      date: "2026-12-28",
      title: "纯本地合规调度",
      body: "仅调用本机未修改官方 CLI，不接触 OAuth Token",
      raw: "- **[D-001]**: 仅调用本机未修改官方 CLI",
    },
  ],
  docFiles: [
    {
      relPath: "docs/release-plan.md",
      name: "release-plan.md",
      displayTitle: "Q1 发布与用户增长方案",
      sizeBytes: 1240,
      isMarkdown: true,
    },
    {
      relPath: "src/validator.ts",
      name: "validator.ts",
      displayTitle: "工作区路径校验模块",
      sizeBytes: 360,
      isMarkdown: false,
    },
    {
      relPath: "README.md",
      name: "README.md",
      displayTitle: "项目说明文档",
      sizeBytes: 860,
      isMarkdown: true,
    },
  ],
  recentRuns: ["20261230-141022-implement-opencode.md"],
  snapshots: [
    {
      id: "snap-20261230-141022",
      label: "手动备份：发布方案初稿",
      snapshotRef: "e8c13b904a12",
      baseHead: "9a4f2c1",
      kind: "working-tree",
      createdAt: "2026-12-30 14:10:22",
    },
  ],
  history: [
    {
      id: "swarm-20261230-154200",
      timestamp: "2026-12-30 15:42",
      kind: "swarm",
      title: "重构路径校验并完善 Q1 发布方案文档",
      goal: "重构工作区路径校验并完善 Q1 发布方案中的三权分立验收表",
      provider: "swarm ×3",
      modelUsed: "",
      effortUsed: "",
      ok: true,
      cancelled: false,
      accepted: true,
      pinned: true,
      durationSec: 18.4,
      summary: "蜂群 3 条子代理全部协同完成，共完成 2 个项目文件的改动与校验。",
      howToUse:
        "1. 点下方「Q1 发布与用户增长方案」可直接预览最新文档；\n2. 在项目目录运行 `npm test` 验证路径校验逻辑，或导入 `validateWorkspacePath` 直接调用。",
      highlights: [
        "【主力攻坚 · opencode】已完成路径空值与目录穿越校验落地。",
        "【边界加固 · agy】已补充边界保护用例，全部通过。",
        "【体验与文档 · gemini】已润色 Q1 发布说明文档。",
      ],
      changedFiles: ["src/validator.ts", "docs/release-plan.md"],
      snapshotRef: "e8c13b904a12",
      error: null,
      planProposal: null,
      runLogPath: `${DEMO_PROJECT_DIR}\\.agent\\runs\\swarm-demo.md`,
    },
    {
      id: "plan-20261230-152000",
      timestamp: "2026-12-30 15:20",
      kind: "plan",
      title: "梳理新用户 90 秒上手引导方案",
      goal: "梳理新用户 90 秒上手引导方案，重点减少技术术语",
      provider: "agy",
      modelUsed: "gemini-4-neon-high",
      effortUsed: "high",
      ok: true,
      cancelled: false,
      accepted: false,
      pinned: false,
      durationSec: 9.2,
      summary: "已产出预期效果与 2 条精简术语建议。",
      howToUse: "",
      highlights: [
        "把 Git 仓库改写成「本地版本保护」并支持一键开启",
        "任务完成后直接弹出成果汇报卡，降低迷茫感",
      ],
      changedFiles: [],
      snapshotRef: null,
      error: null,
      planProposal: {
        expectedOutcomes: [
          "把 Git 仓库改写成「本地版本保护」并支持一键开启",
          "任务完成后直接弹出成果汇报卡，降低迷茫感",
        ],
        suggestions: ["将底层 TASK.md 藏在后台，用户只看自然语言效果与建议"],
        scopeSummary: "涉及 docs/release-plan.md 与界面引导文案。",
        taskMarkdown: "# Current Task\n- **Goal**: 梳理新用户上手引导方案",
      },
      runLogPath: `${DEMO_PROJECT_DIR}\\.agent\\runs\\plan-demo.md`,
    },
  ],
};

const demoDiff: GitDiffInfo = {
  isGitRepo: true,
  requestedBaseRef: "HEAD",
  effectiveBaseRef: "HEAD",
  stat: " docs/release-plan.md | 10 +++++++---\n src/validator.ts     |  7 +++++--\n 2 files changed, 12 insertions(+), 5 deletions(-)",
  diff: `diff --git a/src/validator.ts b/src/validator.ts
index 3b21a01..8e14c22 100644
--- a/src/validator.ts
+++ b/src/validator.ts
@@ -1,5 +1,8 @@
-export function validateWorkspacePath(input: string): boolean {
-  return input.trim().length > 0;
+export function validateWorkspacePath(input: string): { ok: boolean; error?: string } {
+  const trimmed = input.trim();
+  if (!trimmed) {
+    return { ok: false, error: "项目文件夹路径不能为空" };
+  }
+  return { ok: true };
 }`,
  untrackedFiles: [],
  truncated: false,
  totalChars: 420,
  note: "",
};

// ---------------------------------------------------------------------------
// 导出 API
// ---------------------------------------------------------------------------

export async function getBootstrapState(): Promise<BootstrapState> {
  if (!isTauriRuntime()) return structuredClone(demoBootstrap);
  return tauriInvoke<BootstrapState>("get_bootstrap_state");
}

export async function updatePreferences(
  roles: RoleAssignment,
  workflowMode: WorkflowMode,
  theme: ThemeMode,
  autoSnapshotBeforeRun?: boolean
): Promise<BootstrapState> {
  if (!isTauriRuntime()) {
    demoBootstrap.settings.roles = roles;
    demoBootstrap.settings.workflowMode = workflowMode;
    demoBootstrap.settings.theme = theme;
    if (typeof autoSnapshotBeforeRun === "boolean") {
      demoBootstrap.settings.autoSnapshotBeforeRun = autoSnapshotBeforeRun;
    }
    return structuredClone(demoBootstrap);
  }
  return tauriInvoke<BootstrapState>("update_preferences", {
    roles,
    workflowMode,
    theme,
    autoSnapshotBeforeRun: autoSnapshotBeforeRun ?? null,
  });
}

export async function dismissTip(tipId: string): Promise<BootstrapState> {
  if (!isTauriRuntime()) {
    if (!demoBootstrap.settings.dismissedTips.includes(tipId)) {
      demoBootstrap.settings.dismissedTips.push(tipId);
    }
    return structuredClone(demoBootstrap);
  }
  return tauriInvoke<BootstrapState>("dismiss_tip", { tipId });
}

export async function fetchProviderModels(
  providerId: string,
  forceRefresh = false
): Promise<ProviderModelOption[]> {
  if (!isTauriRuntime()) {
    return structuredClone(demoModelsByProvider[providerId] ?? []);
  }
  return tauriInvoke<ProviderModelOption[]>("fetch_provider_models", {
    providerId,
    forceRefresh,
  });
}

export async function openProjectInExplorer(projectDir: string): Promise<void> {
  if (!isTauriRuntime()) return;
  return tauriInvoke<void>("open_project_in_explorer", { projectDir });
}

export async function acceptDelivery(
  projectDir: string,
  note = "",
  historyId?: string
): Promise<string> {
  if (!isTauriRuntime()) {
    const target = historyId
      ? demoWorkspace.history.find((h) => h.id === historyId)
      : demoWorkspace.history.find((h) => h.kind === "implement" || h.kind === "swarm");
    if (target) target.accepted = true;
    return "已确认验收！本轮交付成果已归档至项目目录与长期记忆。";
  }
  return tauriInvoke<string>("accept_delivery", {
    projectDir,
    note,
    historyId: historyId ?? null,
  });
}

export async function toggleHistoryPin(
  projectDir: string,
  recordId: string
): Promise<HistoryRecord[]> {
  if (!isTauriRuntime()) {
    demoWorkspace.history = demoWorkspace.history
      .map((h) => (h.id === recordId ? { ...h, pinned: !h.pinned } : h))
      .sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.timestamp.localeCompare(a.timestamp));
    return structuredClone(demoWorkspace.history);
  }
  return tauriInvoke<HistoryRecord[]>("toggle_workspace_history_pin", {
    projectDir,
    recordId,
  });
}

export async function deleteHistoryRecord(
  projectDir: string,
  recordId: string
): Promise<HistoryRecord[]> {
  if (!isTauriRuntime()) {
    demoWorkspace.history = demoWorkspace.history.filter((h) => h.id !== recordId);
    return structuredClone(demoWorkspace.history);
  }
  return tauriInvoke<HistoryRecord[]>("delete_workspace_history_record", {
    projectDir,
    recordId,
  });
}

export async function runSwarm(params: {
  projectDir: string;
  laneCount: number;
  instruction: string;
  contextFiles: string[];
}): Promise<SwarmRunResult> {
  if (!isTauriRuntime()) {
    const count = Math.max(2, Math.min(4, params.laneCount));
    const swarmId = `swarm-demo-${Date.now()}`;
    const laneMeta = [
      { id: 1, title: "主力攻坚 · 核心落地", provider: "opencode", summary: "已完成核心代码逻辑修改与路径边界校验落地。" },
      { id: 2, title: "边界加固 · 质量校验", provider: "agy", summary: "已补充异常边界与空入参保护用例，全部通过。" },
      { id: 3, title: "体验与文档 · 成果整理", provider: "gemini", summary: "已同步润色发布说明文档，精简晦涩术语。" },
      { id: 4, title: "独立审计 · 风险扫描", provider: "agy", summary: "已扫描改动范围，未发现凭证泄露或越界风险。" },
    ].slice(0, count);

    const emit = (ev: SwarmStreamEvent) => demoSwarmListener?.(ev);
    for (const l of laneMeta) {
      emit({
        swarmId,
        laneId: l.id,
        laneTitle: l.title,
        provider: l.provider,
        status: "running",
        line: `${l.provider} 正在高速分析并改写目标文件…`,
        linesCount: 8,
        durationSec: 0.4,
      });
    }
    await new Promise((r) => setTimeout(r, 650));
    for (const l of laneMeta) {
      emit({
        swarmId,
        laneId: l.id,
        laneTitle: l.title,
        provider: l.provider,
        status: "done",
        line: l.summary,
        linesCount: 24 + l.id * 7,
        durationSec: 1.1 + l.id * 0.2,
      });
    }
    const swarmRes: SwarmRunResult = {
      swarmId,
      ok: true,
      cancelled: false,
      totalDurationSec: 1.8,
      succeededLanes: count,
      totalLanes: count,
      combinedSummary: `蜂群 ${count} 条子代理全部协同完成（总耗时 1.8s），共完成 2 个项目文件的改动与校验。`,
      howToUse:
        "1. 点击下方文件即可直接阅读更新后的文档与代码；\n2. 如需运行校验，在项目目录执行 `npm test` 即可看到全部通过结果。",
      highlights: laneMeta.map((l) => `【${l.title} · ${l.provider}】${l.summary}`),
      changedFiles: ["src/validator.ts", "docs/release-plan.md"],
      lanes: laneMeta.map((l) => ({
        laneId: l.id,
        laneTitle: l.title,
        provider: l.provider,
        modelUsed: "",
        effortUsed: "",
        ok: true,
        cancelled: false,
        durationSec: 1.1 + l.id * 0.2,
        summary: l.summary,
        howToUse: "",
        error: null,
        runLogPath: `${params.projectDir}\\.agent\\runs\\swarm-lane-${l.id}.md`,
      })),
    };
    demoWorkspace.history = [
      {
        id: swarmId,
        timestamp: "2026-12-30 15:58",
        kind: "swarm",
        title: params.instruction.slice(0, 32) || "Swarm 蜂群交付",
        goal: params.instruction,
        provider: `swarm ×${count}`,
        modelUsed: "",
        effortUsed: "",
        ok: true,
        cancelled: false,
        accepted: false,
        pinned: false,
        durationSec: 1.8,
        summary: swarmRes.combinedSummary,
        howToUse: swarmRes.howToUse,
        highlights: swarmRes.highlights,
        changedFiles: swarmRes.changedFiles,
        snapshotRef: null,
        error: null,
        planProposal: null,
        runLogPath: "",
      },
      ...demoWorkspace.history,
    ];
    return swarmRes;
  }
  return tauriInvoke<SwarmRunResult>("run_swarm", {
    projectDir: params.projectDir,
    laneCount: params.laneCount,
    instruction: params.instruction,
    contextFiles: params.contextFiles,
  });
}

export async function cancelActiveRun(): Promise<boolean> {
  if (!isTauriRuntime()) return true;
  return tauriInvoke<boolean>("cancel_active_run");
}

export async function upsertProvider(provider: ProviderConfig): Promise<BootstrapState> {
  if (!isTauriRuntime()) {
    const idx = demoBootstrap.settings.providers.findIndex((p) => p.id === provider.id);
    if (idx >= 0) demoBootstrap.settings.providers[idx] = provider;
    else demoBootstrap.settings.providers.push(provider);
    return structuredClone(demoBootstrap);
  }
  return tauriInvoke<BootstrapState>("upsert_provider", { provider });
}

export async function deleteCustomProvider(providerId: string): Promise<BootstrapState> {
  if (!isTauriRuntime()) {
    demoBootstrap.settings.providers = demoBootstrap.settings.providers.filter(
      (p) => p.id !== providerId
    );
    demoBootstrap.providerStatuses = demoBootstrap.providerStatuses.filter(
      (p) => p.id !== providerId
    );
    return structuredClone(demoBootstrap);
  }
  return tauriInvoke<BootstrapState>("delete_custom_provider", { providerId });
}

export async function resetCircuitBreaker(providerId: string): Promise<BootstrapState> {
  if (!isTauriRuntime()) {
    const s = demoBootstrap.providerStatuses.find((p) => p.id === providerId);
    if (s) {
      s.circuitBreakerTripped = false;
      s.circuitBreakerReason = null;
    }
    return structuredClone(demoBootstrap);
  }
  return tauriInvoke<BootstrapState>("reset_circuit_breaker", { providerId });
}

const demoProtectedDirs = new Set<string>([
  DEMO_PROJECT_DIR,
  "D:\\Workspace\\sym-orchestrator",
]);

export async function openWorkspace(projectDir: string): Promise<WorkspaceState> {
  if (!isTauriRuntime()) {
    const isProtected = demoProtectedDirs.has(projectDir) || !projectDir.includes("weekly-research");
    demoWorkspace = {
      ...demoWorkspace,
      projectDir,
      projectName: projectDir.split(/[\\/]/).filter(Boolean).pop() || "demo-project",
      isGitRepo: isProtected,
      gitBranch: isProtected ? "main" : "非 Git 目录",
    };
    return structuredClone(demoWorkspace);
  }
  return tauriInvoke<WorkspaceState>("open_workspace", { projectDir });
}

export async function enableVersionProtection(projectDir: string): Promise<string> {
  if (!isTauriRuntime()) {
    demoProtectedDirs.add(projectDir);
    demoWorkspace.isGitRepo = true;
    demoWorkspace.gitBranch = "main";
    return "已成功开启本地版本保护！现在每次修改都能清晰查看改动对比，也可以随时留存快照并回滚。";
  }
  return tauriInvoke<string>("enable_version_protection", { projectDir });
}

export async function createManualSnapshot(
  projectDir: string,
  label?: string
): Promise<SnapshotRecord> {
  if (!isTauriRuntime()) {
    const rec: SnapshotRecord = {
      id: `snap-${Date.now()}`,
      label: label?.trim() || "手动留存快照",
      snapshotRef: Math.random().toString(16).slice(2, 10),
      baseHead: demoWorkspace.gitHead,
      kind: "working-tree",
      createdAt: "2026-12-30 15:10:00",
    };
    demoWorkspace.snapshots = [rec, ...demoWorkspace.snapshots];
    return rec;
  }
  return tauriInvoke<SnapshotRecord>("create_manual_snapshot", {
    projectDir,
    label: label ?? null,
  });
}

export async function saveTaskMarkdown(
  projectDir: string,
  content: string
): Promise<WorkspaceState> {
  if (!isTauriRuntime()) {
    demoWorkspace.taskMd = content;
    demoFiles[".agent/TASK.md"] = content;
    return structuredClone(demoWorkspace);
  }
  return tauriInvoke<WorkspaceState>("save_task_markdown", { projectDir, content });
}

export async function readWorkspaceFile(projectDir: string, relPath: string): Promise<string> {
  if (!isTauriRuntime()) {
    return demoFiles[relPath] ?? `# ${relPath}\n\n（预览模式内容）`;
  }
  return tauriInvoke<string>("read_workspace_file", { projectDir, relPath });
}

export async function getWorkspaceDiff(
  projectDir: string,
  baseRef = "HEAD"
): Promise<GitDiffInfo> {
  if (!isTauriRuntime()) {
    if (!demoWorkspace.isGitRepo) {
      return {
        isGitRepo: false,
        requestedBaseRef: baseRef,
        effectiveBaseRef: null,
        stat: "",
        diff: "",
        untrackedFiles: [],
        truncated: false,
        totalChars: 0,
        note: "当前文件夹尚未开启本地版本保护。",
      };
    }
    return structuredClone(demoDiff);
  }
  return tauriInvoke<GitDiffInfo>("get_workspace_diff", { projectDir, baseRef });
}

export async function recordWorkspaceDecision(
  projectDir: string,
  title: string,
  decision: string,
  rationale: string
): Promise<DecisionEntry> {
  if (!isTauriRuntime()) {
    const id = `D-${String(demoWorkspace.decisions.length + 1).padStart(3, "0")}`;
    const entry: DecisionEntry = {
      id,
      date: "2026-12-30",
      title,
      body: `${decision} — *原因：${rationale || "已拍板约束"}*`,
      raw: `- **[${id}]**: ${decision}`,
    };
    demoWorkspace.decisions = [...demoWorkspace.decisions, entry];
    return entry;
  }
  return tauriInvoke<DecisionEntry>("record_workspace_decision", {
    projectDir,
    title,
    decision,
    rationale,
  });
}

export async function prepareRevision(
  projectDir: string,
  reviewItems: string[],
  keepItems: string[],
  suggestions: string[] = []
): Promise<RevisionPrepared> {
  if (!isTauriRuntime()) {
    const reviewMd = [
      `# Review Round #2`,
      ...reviewItems.map((i) => `- [ ] **必须修改**：${i}`),
      ...keepItems.map((i) => `- [x] **已确认保留**：${i}`),
    ].join("\n");
    return {
      roundNumber: 2,
      baseCommit: demoWorkspace.gitHead,
      reviewPath: `${projectDir}\\.agent\\REVIEW.md`,
      reviewMd,
      suggestedContextFiles: demoWorkspace.changedFiles,
    };
  }
  return tauriInvoke<RevisionPrepared>("prepare_revision", {
    projectDir,
    reviewItems,
    keepItems,
    suggestions,
  });
}

export async function restoreSnapshot(projectDir: string, snapshotRef: string): Promise<string> {
  if (!isTauriRuntime()) {
    return `已恢复至快照 ${snapshotRef}（回滚前已自动留存安全备份）。`;
  }
  return tauriInvoke<string>("restore_snapshot", { projectDir, snapshotRef });
}

export async function recallMemory(
  query: string,
  projectDir?: string,
  docType?: string
): Promise<MemoryMatch[]> {
  if (!isTauriRuntime()) {
    const q = query.trim().toLowerCase();
    if (!q) return [];
    return [
      {
        projectName: "product-launch-kit",
        projectDir: DEMO_PROJECT_DIR,
        docType: "decision",
        entryId: "D-001",
        title: "[D-001] 纯本地合规调度",
        body: "仅调用本机未修改官方 CLI，不接触 OAuth Token",
        sourcePath: `${DEMO_PROJECT_DIR}\\.agent\\DECISIONS.md`,
        updatedAt: "2026-12-30 14:00:00",
        score: -2.4,
      },
    ];
  }
  return tauriInvoke<MemoryMatch[]>("recall_memory", {
    query,
    projectDir: projectDir ?? null,
    docType: docType ?? null,
    limit: 8,
  });
}

export async function getPlannerMemory(refreshProfile = false): Promise<PlannerMemoryBundle> {
  if (!isTauriRuntime()) return structuredClone(demoPlannerMemory);
  return tauriInvoke<PlannerMemoryBundle>("get_planner_memory", { refreshProfile });
}

export async function addPlannerNote(
  category: string,
  title: string,
  content: string
): Promise<PlannerNote> {
  if (!isTauriRuntime()) {
    const note: PlannerNote = {
      id: `PM-${String(demoPlannerMemory.notes.length + 1).padStart(3, "0")}`,
      category,
      title,
      content,
      updatedAt: "2026-12-30",
    };
    demoPlannerMemory.notes = [note, ...demoPlannerMemory.notes];
    return note;
  }
  return tauriInvoke<PlannerNote>("add_planner_note", { category, title, content });
}

export async function deletePlannerNote(noteId: string): Promise<boolean> {
  if (!isTauriRuntime()) {
    demoPlannerMemory.notes = demoPlannerMemory.notes.filter((n) => n.id !== noteId);
    return true;
  }
  return tauriInvoke<boolean>("delete_planner_note", { noteId });
}

export async function runWorker(params: {
  projectDir: string;
  providerId: string;
  model?: string;
  effort?: string;
  role: WorkerRole;
  instruction: string;
  contextFiles: string[];
  includeReview: boolean;
}): Promise<WorkerRunResult> {
  if (!isTauriRuntime()) {
    await new Promise((r) => setTimeout(r, 380));
    const isPlan = params.role === "plan";
    return {
      ok: true,
      cancelled: false,
      runId: `20261230-151200-${params.role}-${params.providerId}`,
      provider: params.providerId,
      modelUsed: params.model ?? "",
      effortUsed: params.effort ?? "",
      role: params.role,
      exitCode: 0,
      durationSec: 1.9,
      summary: isPlan
        ? "已为你整理好预期效果与 3 条关键建议，确认后即可交给执行人落地。"
        : "已按确认的方案完成改动，请直接在下方查看 Diff 或文档预览。",
      howToUse: isPlan
        ? ""
        : "点击下方改动文件即可直接阅览内容；如需本地运行验证，点击右上角「打开项目文件夹」并在终端执行对应启动命令。",
      verification: isPlan ? "proposal ready" : "checks passed",
      openRisks: "None",
      changedFiles: isPlan ? [] : ["src/validator.ts", "docs/release-plan.md"],
      runLogPath: `${params.projectDir}\\.agent\\runs\\preview-run.md`,
      handoffPath: `${params.projectDir}\\.agent\\HANDOFF.md`,
      snapshotRef: null,
      promptCharCount: 2450,
      estimatedTokens: 910,
      error: null,
      circuitBreakerTripped: false,
      outputPreview: "",
      planProposal: isPlan
        ? {
            expectedOutcomes: [
              `针对「${params.instruction.slice(0, 36)}」，完成后你能直接在界面上看到清晰可读的结果呈现`,
              "所有改动均限制在当前项目目录，不会误动无关代码或已有文档结构",
              "执行完成后自动高亮前后变化，方便你快速抽查和提出微调意见",
            ],
            suggestions: [
              "策划阶段已结合你的本机环境（Windows / Rust / Node）与历史偏好，推荐采用零额外依赖方案",
              "若后续只需小幅润色文案，可切到「直达模式」并给执行人选高性价比模型，速度更快且省额度",
            ],
            scopeSummary:
              "预计只调整选中的目标文档与核心校验文件，绝不触碰配置密钥和无关模块。",
            taskMarkdown: `# Current Task\n- **Goal**: ${params.instruction}\n- **Scope (In)**: 选中文件\n- **Scope (Out)**: 无关模块`,
          }
        : null,
    };
  }
  return tauriInvoke<WorkerRunResult>("run_worker", {
    projectDir: params.projectDir,
    providerId: params.providerId,
    model: params.model ?? "",
    effort: params.effort ?? "",
    role: params.role,
    instruction: params.instruction,
    contextFiles: params.contextFiles,
    includeReview: params.includeReview,
  });
}

export async function runCrossReview(params: {
  projectDir: string;
  providerId: string;
  model?: string;
  effort?: string;
  baseRef?: string;
  extraInstruction?: string;
}): Promise<CrossReviewResult> {
  if (!isTauriRuntime()) {
    await new Promise((r) => setTimeout(r, 380));
    return {
      run: {
        ok: true,
        cancelled: false,
        runId: `20261230-151500-review-${params.providerId}`,
        provider: params.providerId,
        modelUsed: params.model ?? "",
        effortUsed: params.effort ?? "",
        role: "review",
        exitCode: 0,
        durationSec: 2.0,
        summary: "发现 1 条边界问题与 1 条优化建议。",
        howToUse: "",
        verification: "diff reviewed",
        openRisks: "None",
        changedFiles: ["src/validator.ts"],
        runLogPath: "",
        handoffPath: "",
        snapshotRef: null,
        promptCharCount: 2800,
        estimatedTokens: 980,
        error: null,
        circuitBreakerTripped: false,
        outputPreview: "",
        planProposal: null,
      },
      baseRef: "HEAD",
      diffStat: demoDiff.stat,
      diffTruncated: false,
      findings: [
        {
          severity: "blocker",
          text: "src/validator.ts 尚未拦截目录穿越片段 '..'，建议按路径分段严格校验",
        },
        {
          severity: "suggestion",
          text: "docs/release-plan.md 可补充一节给新手的版本保护说明",
        },
        {
          severity: "verified",
          text: "严格符合 D-001 合规约束，未触碰任何凭证文件",
        },
      ],
      reportMarkdown: "",
    };
  }
  return tauriInvoke<CrossReviewResult>("run_cross_review", {
    projectDir: params.projectDir,
    providerId: params.providerId,
    model: params.model ?? "",
    effort: params.effort ?? "",
    baseRef: params.baseRef ?? "HEAD",
    extraInstruction: params.extraInstruction ?? "",
  });
}
