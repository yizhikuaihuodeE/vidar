import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Brain,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Code2,
  Compass,
  Edit3,
  Flame,
  FolderOpen,
  GitBranch,
  History,
  Map as MapIcon,
  Menu,
  Monitor,
  Moon,
  Paperclip,
  Pin,
  Play,
  Plus,
  Puzzle,
  RotateCcw,
  Save,
  Send,
  Settings,
  ShieldCheck,
  SlidersHorizontal,
  Sparkles,
  Square,
  Sun,
  Terminal,
  Trash2,
  X,
} from "lucide-react";
import * as api from "./lib/api";
import type {
  BootstrapState,
  ChatMessage,
  ChatSession,
  ChatStage,
  ExperienceMode,
  GitDiffInfo,
  MemoryHubState,
  ProjectMapInfo,
  ProviderConfig,
  RoleAssignment,
  SkillDraftResult,
  SkillsHubState,
  StreamLogEvent,
  SwarmStreamEvent,
  ThemeMode,
  WorkspaceState,
} from "./types/vidar";
import { MarkdownBlock } from "./components/MarkdownBlock";
import { RoleModal } from "./components/RoleModal";
import { PreviewModal } from "./components/PreviewModal";
import { MemoryHubModal } from "./components/MemoryHubModal";
import { SkillsHubModal } from "./components/SkillsHubModal";
import { SwarmArena } from "./components/SwarmArena";
import { EmptyWorkspace } from "./components/EmptyWorkspace";

const DEFAULT_ROLES: RoleAssignment = {
  planner: { providerId: "agy", model: "", effort: "" },
  builder: { providerId: "opencode", model: "", effort: "" },
  reviewer: { providerId: "codex", model: "", effort: "" },
};

function nowTimeStr(): string {
  const d = new Date();
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

function nowFullStr(): string {
  const d = new Date();
  const y = d.getFullYear();
  const mo = String(d.getMonth() + 1).padStart(2, "0");
  const da = String(d.getDate()).padStart(2, "0");
  return `${y}-${mo}-${da} ${nowTimeStr()}`;
}

function resolveEffectiveTheme(theme: ThemeMode): "light" | "dark" {
  if (theme === "dark" || theme === "light") return theme;
  if (typeof window !== "undefined" && window.matchMedia) {
    return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  }
  return "light";
}

function applyThemeToDom(theme: ThemeMode) {
  const effective = resolveEffectiveTheme(theme);
  document.documentElement.setAttribute("data-theme", effective);
  document.documentElement.style.colorScheme = effective;
}

function makeEmptySession(projectDir: string): ChatSession {
  const now = nowFullStr();
  return {
    id: `sess-${Date.now()}`,
    title: "新对话",
    projectDir,
    createdAt: now,
    updatedAt: now,
    activeStage: "plan",
    pinned: false,
    messages: [],
  };
}

export const App: React.FC = () => {
  const [bootstrap, setBootstrap] = useState<BootstrapState | null>(null);
  const [workspace, setWorkspace] = useState<WorkspaceState | null>(null);
  const [diffInfo, setDiffInfo] = useState<GitDiffInfo | null>(null);
  const [diffLoading, setDiffLoading] = useState(false);

  // 左侧栏：会话列表、移动端抽屉、手动路径输入
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [sessions, setSessions] = useState<ChatSession[]>([]);
  const [activeSessionId, setActiveSessionId] = useState<string>("");
  const [showPathInput, setShowPathInput] = useState(false);
  const [manualPath, setManualPath] = useState("");

  // 跨端记忆中心 & 统一 Skills 中心状态
  const [memoryHub, setMemoryHub] = useState<MemoryHubState | null>(null);
  const [skillsHub, setSkillsHub] = useState<SkillsHubState | null>(null);
  const [projectMap, setProjectMap] = useState<ProjectMapInfo | null>(null);
  const [projectMapOpen, setProjectMapOpen] = useState(false);
  const [warmContextEnabled, setWarmContextEnabled] = useState(true);
  const [memoryModalOpen, setMemoryModalOpen] = useState(false);
  const [skillsModalOpen, setSkillsModalOpen] = useState(false);
  const [skillDraft, setSkillDraft] = useState<SkillDraftResult | null>(null);
  const [roleModalOpen, setRoleModalOpen] = useState(false);

  // 按需预览弹窗（Diff / 文档）
  const [previewModal, setPreviewModal] = useState<"diff" | "doc" | null>(null);
  const [selectedDocPath, setSelectedDocPath] = useState("");
  const [selectedDocContent, setSelectedDocContent] = useState("");
  const [docLoading, setDocLoading] = useState(false);
  const [docError, setDocError] = useState<string | null>(null);

  // 主工作台阶段：[ 计划 ] [ 执行 ] [ 检查 ]（完全对应手绘原型顶部 3 个按钮）
  const [activeStage, setActiveStage] = useState<ChatStage>("plan");

  // 底部常驻对话框（发送后立即清空！）
  const [composerInput, setComposerInput] = useState("");
  const [showFilePicker, setShowFilePicker] = useState(false);
  const [fileQuery, setFileQuery] = useState("");
  const [selectedContextFiles, setSelectedContextFiles] = useState<string[]>([]);

  // Plan 直接内联编辑（解决“既不能手动改也不能二次让 agy 改”的痛点）
  const [editingPlanMsgId, setEditingPlanMsgId] = useState<string | null>(null);
  const [planEditDraft, setPlanEditDraft] = useState("");

  // 实时流式运行状态（彻底告别黑盒！）
  const [busyLabel, setBusyLabel] = useState<string | null>(null);
  const [busyStage, setBusyStage] = useState<ChatStage>("plan");
  const [elapsedSec, setElapsedSec] = useState(0);
  const [stopping, setStopping] = useState(false);
  const [liveLines, setLiveLines] = useState<string[]>([]);
  const [liveStreamCollapsed, setLiveStreamCollapsed] = useState(false);

  // Swarm It 并发状态
  const [swarmLanesCount, setSwarmLanesCount] = useState(3);
  const [swarmLanes, setSwarmLanes] = useState<SwarmStreamEvent[]>([]);
  const [swarmActive, setSwarmActive] = useState(false);

  // Git 保护与提示
  const [enablingGit, setEnablingGit] = useState(false);
  const [toast, setToast] = useState<string | null>(null);
  const toastTimer = useRef<number | null>(null);
  const chatEndRef = useRef<HTMLDivElement | null>(null);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    if (toastTimer.current) window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast(null), 4200);
  }, []);

  const theme: ThemeMode = bootstrap?.settings.theme ?? "system";
  const experienceMode: ExperienceMode = bootstrap?.settings.experienceMode ?? "developer";
  const workflowMode = bootstrap?.settings.workflowMode ?? "rigorous";
  const roles: RoleAssignment = bootstrap?.settings.roles ?? DEFAULT_ROLES;
  const autoRetryTransient = bootstrap?.settings.autoRetryTransient ?? false;
  const opencodeIsolatePlugins = bootstrap?.settings.opencodeIsolatePlugins ?? true;
  const autoSnapshotBeforeRun = bootstrap?.settings.autoSnapshotBeforeRun ?? false;
  const isBusy = !!busyLabel || swarmActive;
  const [showAllStages, setShowAllStages] = useState(false);

  // 主题跟随系统实时响应
  useEffect(() => {
    applyThemeToDom(theme);
    if (theme !== "system" || !window.matchMedia) return;
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const listener = () => applyThemeToDom("system");
    mq.addEventListener("change", listener);
    return () => mq.removeEventListener("change", listener);
  }, [theme]);

  useEffect(() => {
    if (!busyLabel && !swarmActive) {
      setElapsedSec(0);
      setStopping(false);
      return;
    }
    const id = window.setInterval(() => setElapsedSec((s) => s + 1), 1000);
    return () => window.clearInterval(id);
  }, [busyLabel, swarmActive]);

  const activeSession = useMemo(() => {
    return sessions.find((s) => s.id === activeSessionId) ?? sessions[0] ?? null;
  }, [sessions, activeSessionId]);

  useEffect(() => {
    chatEndRef.current?.scrollIntoView({ behavior: "smooth", block: "end" });
  }, [activeSession?.messages.length, liveLines.length, swarmLanes.length]);

  const refreshHubs = useCallback(async (projDir?: string, triggerSyncIfEmpty = false) => {
    try {
      let [mem, sk] = await Promise.all([
        api.getMemoryHubState(projDir),
        api.getSkillsHub(projDir),
      ]);
      if (triggerSyncIfEmpty && mem.totalMessages <= 5) {
        mem = await api.syncCrossMemory(projDir);
      }
      setMemoryHub(mem);
      setSkillsHub(sk);
    } catch {
      // ignore non-critical hub refresh errors
    }
  }, []);

  const loadWorkspaceDetails = useCallback(
    async (dir: string) => {
      const ws = await api.openWorkspace(dir);
      setWorkspace(ws);
      const firstDoc =
        ws.docFiles.find((f) => f.isMarkdown && !f.relPath.startsWith(".agent/")) ??
        ws.docFiles[0];
      setSelectedDocPath(firstDoc?.relPath ?? "");

      const loadedSessions = await api.listChatSessions(ws.projectDir);
      if (loadedSessions.length > 0) {
        setSessions(loadedSessions);
        setActiveSessionId(loadedSessions[0].id);
        setActiveStage(loadedSessions[0].activeStage || "plan");
      } else {
        const fresh = makeEmptySession(ws.projectDir);
        setSessions([fresh]);
        setActiveSessionId(fresh.id);
        setActiveStage("plan");
      }

      setDiffLoading(true);
      try {
        const [diff, pmap] = await Promise.all([
          api.getWorkspaceDiff(ws.projectDir, "HEAD"),
          api.getProjectMap(ws.projectDir, false),
        ]);
        setDiffInfo(diff);
        setProjectMap(pmap);
      } finally {
        setDiffLoading(false);
      }

      await refreshHubs(ws.projectDir, true);
    },
    [refreshHubs]
  );

  useEffect(() => {
    let mounted = true;
    (async () => {
      try {
        const boot = await api.getBootstrapState();
        if (!mounted) return;
        setBootstrap(boot);
        applyThemeToDom(boot.settings.theme);

        if (window.innerWidth <= 960) {
          setSidebarOpen(false);
        }

        // 启动时静默刷新记忆/Skills 状态，并自动打开最近项目
        if (boot.settings.recentProjects[0]) {
          await loadWorkspaceDetails(boot.settings.recentProjects[0]);
        } else {
          await refreshHubs(undefined);
        }
      } catch (e) {
        showToast(`初始化失败：${String(e)}`);
      }
    })();

    let prevWidth = window.innerWidth;
    const onResize = () => {
      const w = window.innerWidth;
      if (prevWidth > 960 && w <= 960) setSidebarOpen(false);
      if (prevWidth <= 960 && w > 960) setSidebarOpen(true);
      prevWidth = w;
    };
    window.addEventListener("resize", onResize);

    let unlistenLog: (() => void) | null = null;
    api
      .subscribeWorkerLogs((ev: StreamLogEvent) => {
        setLiveLines((prev) => {
          const prefix = ev.stream === "status" ? "› " : "";
          return [...prev.slice(-240), `${prefix}${ev.line}`];
        });
      })
      .then((fn) => {
        unlistenLog = fn;
      });

    let unlistenSwarm: (() => void) | null = null;
    api
      .subscribeSwarmEvents((ev: SwarmStreamEvent) => {
        setSwarmLanes((prev) => {
          const idx = prev.findIndex((item) => item.laneId === ev.laneId);
          if (idx >= 0) {
            const next = [...prev];
            next[idx] = ev;
            return next;
          }
          return [...prev, ev].sort((a, b) => a.laneId - b.laneId);
        });
      })
      .then((fn) => {
        unlistenSwarm = fn;
      });

    return () => {
      mounted = false;
      window.removeEventListener("resize", onResize);
      if (unlistenLog) unlistenLog();
      if (unlistenSwarm) unlistenSwarm();
    };
  }, [loadWorkspaceDetails, refreshHubs, showToast]);

  const persistSessionUpdate = useCallback(
    async (nextSession: ChatSession) => {
      setSessions((prev) => [nextSession, ...prev.filter((s) => s.id !== nextSession.id)]);
      setActiveSessionId(nextSession.id);
      try {
        const saved = await api.saveChatSession(nextSession);
        setSessions(saved);
      } catch {
        // local state already updated
      }
    },
    []
  );

  const persistPreferences = async (patch: {
    roles?: RoleAssignment;
    theme?: ThemeMode;
    experienceMode?: ExperienceMode;
    autoRetryTransient?: boolean;
    opencodeIsolatePlugins?: boolean;
    autoSnapshotBeforeRun?: boolean;
  }) => {
    const nextRoles = patch.roles ?? roles;
    const nextTheme = patch.theme ?? theme;
    const nextExp = patch.experienceMode ?? experienceMode;
    const nextRetry = patch.autoRetryTransient ?? autoRetryTransient;
    const nextIsolateOc = patch.opencodeIsolatePlugins ?? opencodeIsolatePlugins;
    const nextSnap = patch.autoSnapshotBeforeRun ?? autoSnapshotBeforeRun;
    const updated = await api.updatePreferences(
      nextRoles,
      workflowMode,
      nextTheme,
      nextSnap,
      nextExp,
      nextRetry,
      nextIsolateOc
    );
    setBootstrap(updated);
    applyThemeToDom(nextTheme);
  };

  const handleCycleTheme = async () => {
    const next: ThemeMode = theme === "system" ? "dark" : theme === "dark" ? "light" : "system";
    await persistPreferences({ theme: next });
    showToast(
      next === "system" ? "主题已切换：跟随系统" : next === "dark" ? "主题已切换：深邃暗色" : "主题已切换：暖纸浅色"
    );
  };

  const handlePickFolder = async () => {
    const picked = await api.pickProjectFolderDialog();
    if (!picked) return;
    try {
      await loadWorkspaceDetails(picked);
      setBootstrap(await api.getBootstrapState());
      setSelectedContextFiles([]);
      showToast(`已打开项目：${picked.split(/[\\/]/).filter(Boolean).pop()}`);
    } catch (e) {
      showToast(`打开项目失败：${String(e)}`);
    }
  };

  const handleOpenManualPath = async (ev: React.FormEvent) => {
    ev.preventDefault();
    if (!manualPath.trim()) return;
    try {
      await loadWorkspaceDetails(manualPath.trim());
      setBootstrap(await api.getBootstrapState());
      setShowPathInput(false);
      setManualPath("");
      showToast("已切换至指定路径项目");
    } catch (e) {
      showToast(`无法打开目录：${String(e)}`);
    }
  };

  const handleNewSession = () => {
    if (!workspace) return;
    const fresh = makeEmptySession(workspace.projectDir);
    setSessions((prev) => [fresh, ...prev]);
    setActiveSessionId(fresh.id);
    setActiveStage("plan");
    setLiveLines([]);
    setSwarmLanes([]);
    setEditingPlanMsgId(null);
  };

  const handleDeleteSession = async (sessionId: string) => {
    if (!workspace) return;
    const remaining = await api.deleteChatSession(workspace.projectDir, sessionId);
    if (remaining.length === 0) {
      const fresh = makeEmptySession(workspace.projectDir);
      setSessions([fresh]);
      setActiveSessionId(fresh.id);
    } else {
      setSessions(remaining);
      if (activeSessionId === sessionId) {
        setActiveSessionId(remaining[0].id);
      }
    }
  };

  const handleTogglePin = async (sessionId: string) => {
    if (!workspace) return;
    setSessions(await api.toggleChatSessionPin(workspace.projectDir, sessionId));
  };

  const handleStopActive = async () => {
    setStopping(true);
    await api.cancelActiveRun();
    showToast("正在终止运行中的子进程树…");
  };

  const openFilePreview = async (relPath: string) => {
    if (!workspace) return;
    setSelectedDocPath(relPath);
    setPreviewModal("doc");
    setDocLoading(true);
    setDocError(null);
    try {
      setSelectedDocContent(await api.readWorkspaceFile(workspace.projectDir, relPath));
    } catch (e) {
      setDocError(String(e));
    } finally {
      setDocLoading(false);
    }
  };

  const refreshDiffAndWorkspace = async (dir: string) => {
    const ws = await api.openWorkspace(dir);
    setWorkspace(ws);
    setDiffLoading(true);
    try {
      setDiffInfo(await api.getWorkspaceDiff(dir, "HEAD"));
    } finally {
      setDiffLoading(false);
    }
  };

  // 构建多轮对话上下文（让策划师/执行人/检查者真正支持在对话框里连续追问和修改）
  const buildConversationAwareInstruction = (
    stage: ChatStage,
    userText: string,
    sessionMessages: ChatMessage[]
  ): string => {
    const recentSameStage = sessionMessages
      .filter((m) => m.stage === stage && m.content.trim().length > 0)
      .slice(-4);
    if (recentSameStage.length === 0) return userText;
    const transcript = recentSameStage
      .map((m) => `[${m.role === "user" ? "用户" : stage}]: ${m.content.slice(0, 600)}`)
      .join("\n\n");
    return `以下是本轮对话的上下文记录，请基于用户的最新指示继续推进或修改：\n\n${transcript}\n\n---\n用户最新输入：\n${userText}`;
  };

  // 核心统一发送入口：根据顶部选中的 [ 计划 | 执行 | 检查 ] 直接对话运行
  const dispatchStageTurn = async (
    targetStage: ChatStage,
    rawText: string,
    options?: { isResume?: boolean }
  ) => {
    if (!workspace || isBusy) return;
    const cleanText = rawText.trim();
    if (!cleanText && targetStage !== "review") {
      showToast("请先在底部对话框输入你的想法或指令");
      return;
    }

    const baseSession = activeSession ?? makeEmptySession(workspace.projectDir);
    const effectiveInput =
      cleanText ||
      (targetStage === "review" ? "请对当前工作区改动执行只读独立审查，按严重程度分级反馈。" : "");

    // 发送后立刻清空输入框（修复李沐阳反馈的“发完居然没清空输入框”诡异 UI 问题！）
    setComposerInput("");
    setActiveStage(targetStage);
    setLiveLines([]);
    setLiveStreamCollapsed(false);
    setBusyStage(targetStage);

    const userMsg: ChatMessage = {
      id: `u-${Date.now()}`,
      role: "user",
      stage: targetStage,
      content: options?.isResume ? `↻ 断点续跑：${effectiveInput}` : effectiveInput,
      provider: "",
      modelUsed: "",
      durationSec: 0,
      ok: true,
      transientDisconnect: false,
      changedFiles: [],
      mountedSkills: [],
      planProposal: null,
      howToUse: "",
      runLogPath: "",
      timestamp: nowTimeStr(),
    };

    const nextTitle =
      baseSession.messages.length === 0
        ? effectiveInput.replace(/\s+/g, " ").slice(0, 28) || "新对话"
        : baseSession.title;

    const withUser: ChatSession = {
      ...baseSession,
      title: nextTitle,
      activeStage: targetStage,
      updatedAt: nowFullStr(),
      messages: [...baseSession.messages, userMsg],
    };
    await persistSessionUpdate(withUser);

    const slot =
      targetStage === "plan"
        ? roles.planner
        : targetStage === "build"
          ? roles.builder
          : roles.reviewer;

    const stageLabel =
      targetStage === "plan"
        ? `计划 · ${slot.providerId}`
        : targetStage === "build"
          ? `执行 · ${slot.providerId}`
          : `检查 · ${slot.providerId}`;
    setBusyLabel(stageLabel);

    try {
      const prompt = buildConversationAwareInstruction(
        targetStage,
        effectiveInput,
        baseSession.messages
      );

      if (targetStage === "review") {
        const rev = await api.runCrossReview({
          projectDir: workspace.projectDir,
          providerId: slot.providerId,
          model: slot.model,
          effort: slot.effort,
          baseRef: "HEAD",
          extraInstruction: effectiveInput,
        });
        const body =
          rev.reportMarkdown.trim() ||
          rev.run.outputPreview.trim() ||
          rev.run.error ||
          rev.run.summary;

        const replyMsg: ChatMessage = {
          id: `r-${Date.now()}`,
          role: "reviewer",
          stage: "review",
          content: body,
          provider: rev.run.provider,
          modelUsed: rev.run.modelUsed,
          durationSec: rev.run.durationSec,
          ok: rev.run.ok,
          transientDisconnect: rev.run.transientDisconnect,
          changedFiles: rev.run.changedFiles,
          mountedSkills: rev.run.mountedSkills,
          planProposal: null,
          howToUse: "",
          runLogPath: rev.run.runLogPath,
          timestamp: nowTimeStr(),
        };
        await persistSessionUpdate({
          ...withUser,
          updatedAt: nowFullStr(),
          messages: [...withUser.messages, replyMsg],
        });
      } else {
        const roleArg = targetStage === "plan" ? "plan" : "implement";
        // 同任务热续接摘要：压缩提取上一轮关键结论与改动文件（省去重新摸索，又不滚雪球）
        let warmSummary: string | undefined;
        if (warmContextEnabled && baseSession.messages.length > 0) {
          const prevAgent = [...baseSession.messages]
            .reverse()
            .find((m) => m.role !== "user" && m.content.trim().length > 0);
          if (prevAgent) {
            const filesStr =
              prevAgent.changedFiles.length > 0
                ? `\n- 上一轮涉及文件：${prevAgent.changedFiles.slice(0, 10).join(", ")}`
                : "";
            warmSummary = `- 上一轮阶段（${prevAgent.stage} / ${prevAgent.provider}）要点：${prevAgent.content.replace(/\s+/g, " ").slice(0, 420)}${filesStr}`;
          }
        }
        const res = await api.runWorker({
          projectDir: workspace.projectDir,
          providerId: slot.providerId,
          model: slot.model,
          effort: slot.effort,
          role: roleArg,
          instruction: prompt,
          contextFiles: selectedContextFiles,
          includeReview: targetStage === "build",
          warmHandoff: warmSummary,
        });

        let body = res.outputPreview.trim() || res.summary;
        if (!res.ok && res.error) {
          body = `> **运行未完成**：${res.error}\n\n${body}`;
        } else if (targetStage === "plan" && experienceMode === "guided" && res.planProposal) {
          const p = res.planProposal;
          const parts: string[] = [];
          if (p.expectedOutcomes.length > 0) {
            parts.push(`## 预期效果\n${p.expectedOutcomes.map((x) => `- ${x}`).join("\n")}`);
          }
          if (p.suggestions.length > 0) {
            parts.push(`## 策划建议\n${p.suggestions.map((x) => `- ${x}`).join("\n")}`);
          }
          if (p.scopeSummary) {
            parts.push(`## 涉及范围\n${p.scopeSummary}`);
          }
          if (parts.length > 0) body = parts.join("\n\n");
        }

        const replyMsg: ChatMessage = {
          id: `a-${Date.now()}`,
          role: targetStage === "plan" ? "planner" : "builder",
          stage: targetStage,
          content: body,
          provider: res.provider,
          modelUsed: res.modelUsed,
          durationSec: res.durationSec,
          ok: res.ok,
          transientDisconnect: res.transientDisconnect,
          changedFiles: res.changedFiles,
          mountedSkills: res.mountedSkills,
          planProposal: res.planProposal,
          howToUse: res.howToUse,
          runLogPath: res.runLogPath,
          timestamp: nowTimeStr(),
        };
        await persistSessionUpdate({
          ...withUser,
          updatedAt: nowFullStr(),
          messages: [...withUser.messages, replyMsg],
        });
      }

      await refreshDiffAndWorkspace(workspace.projectDir);
    } catch (e) {
      showToast(`执行失败：${String(e)}`);
    } finally {
      setBusyLabel(null);
    }
  };

  const handleRunSwarm = async (overrideGoal?: string) => {
    if (!workspace || isBusy) return;
    const goal =
      (overrideGoal ?? composerInput).trim() ||
      workspace.taskMd.trim() ||
      "按当前确认方案并行落地并完成验证";
    setComposerInput("");
    setActiveStage("build");
    setSwarmLanes([]);
    setSwarmActive(true);
    setBusyLabel(`Swarm ×${swarmLanesCount}`);

    const baseSession = activeSession ?? makeEmptySession(workspace.projectDir);
    const userMsg: ChatMessage = {
      id: `u-sw-${Date.now()}`,
      role: "user",
      stage: "build",
      content: `⚡ 启动 Swarm It!（${swarmLanesCount} 路并发执行）：${goal.slice(0, 140)}`,
      provider: "",
      modelUsed: "",
      durationSec: 0,
      ok: true,
      transientDisconnect: false,
      changedFiles: [],
      mountedSkills: [],
      planProposal: null,
      howToUse: "",
      runLogPath: "",
      timestamp: nowTimeStr(),
    };
    const withUser: ChatSession = {
      ...baseSession,
      title: baseSession.messages.length === 0 ? `Swarm: ${goal.slice(0, 22)}` : baseSession.title,
      activeStage: "build",
      updatedAt: nowFullStr(),
      messages: [...baseSession.messages, userMsg],
    };
    await persistSessionUpdate(withUser);

    try {
      const res = await api.runSwarm({
        projectDir: workspace.projectDir,
        laneCount: swarmLanesCount,
        instruction: goal,
        contextFiles: selectedContextFiles,
      });
      const body = [
        `### ${res.combinedSummary}`,
        res.isolatedWorktree
          ? "> **防冲突保障**：全部子代理已在独立 **Git Worktree** 物理隔离目录中并发施工，完工后已自动合并并清理临时分支。"
          : "> **提示**：当前目录未开启 Git 版本保护，已采用目录边界软隔离并行；开启本地版本保护即可解锁 Git Worktree 物理防冲突。",
        ...res.highlights.map((h) => `- ${h}`),
        ...(res.mergeNotes.length > 0
          ? ["\n#### 合并回执", ...res.mergeNotes.map((n) => `- ${n}`)]
          : []),
      ].join("\n");
      const replyMsg: ChatMessage = {
        id: `a-sw-${Date.now()}`,
        role: "builder",
        stage: "build",
        content: body,
        provider: `swarm ×${res.totalLanes}`,
        modelUsed: "",
        durationSec: res.totalDurationSec,
        ok: res.ok,
        transientDisconnect: false,
        changedFiles: res.changedFiles,
        mountedSkills: [],
        planProposal: null,
        howToUse: res.howToUse,
        runLogPath: res.lanes[0]?.runLogPath ?? "",
        timestamp: nowTimeStr(),
      };
      await persistSessionUpdate({
        ...withUser,
        updatedAt: nowFullStr(),
        messages: [...withUser.messages, replyMsg],
      });
      await refreshDiffAndWorkspace(workspace.projectDir);
    } catch (e) {
      showToast(`蜂群执行失败：${String(e)}`);
    } finally {
      setSwarmActive(false);
      setBusyLabel(null);
    }
  };

  const handleSaveInlinePlan = async (msgId: string) => {
    if (!workspace || !activeSession) return;
    await api.saveTaskMarkdown(workspace.projectDir, planEditDraft);
    const updatedMsgs = activeSession.messages.map((m) =>
      m.id === msgId && m.planProposal
        ? { ...m, planProposal: { ...m.planProposal, taskMarkdown: planEditDraft } }
        : m
    );
    await persistSessionUpdate({ ...activeSession, messages: updatedMsgs, updatedAt: nowFullStr() });
    setWorkspace(await api.openWorkspace(workspace.projectDir));
    setEditingPlanMsgId(null);
    showToast("已保存修改后的执行计划（TASK.md），随时可交给执行人");
  };

  const handleDistillToSkill = async () => {
    if (!activeSession) return;
    const files = Array.from(
      new Set(activeSession.messages.flatMap((m) => m.changedFiles))
    );
    const draft = await api.distillSkillDraft(
      activeSession.title,
      activeSession.messages,
      files
    );
    setSkillDraft(draft);
    setSkillsModalOpen(true);
  };

  const handleEnableGit = async () => {
    if (!workspace) return;
    setEnablingGit(true);
    try {
      const msg = await api.enableVersionProtection(workspace.projectDir);
      await refreshDiffAndWorkspace(workspace.projectDir);
      showToast(msg);
    } catch (e) {
      showToast(`开启失败：${String(e)}`);
    } finally {
      setEnablingGit(false);
    }
  };

  const handleManualSnapshot = async () => {
    if (!workspace) return;
    try {
      const snap = await api.createManualSnapshot(workspace.projectDir, "手动快照");
      await refreshDiffAndWorkspace(workspace.projectDir);
      showToast(`已留存快照：${snap.label}`);
    } catch (e) {
      showToast(String(e));
    }
  };

  const providerLabel = (slot: { providerId: string; model: string }) => {
    const modelShort = slot.model ? slot.model.split("/").pop() : "";
    return modelShort ? `${slot.providerId} · ${modelShort}` : slot.providerId;
  };

  const filteredDocFiles = useMemo(() => {
    const list = workspace?.docFiles ?? [];
    const q = fileQuery.trim().toLowerCase();
    if (!q) return list.slice(0, 40);
    return list
      .filter(
        (f) =>
          f.relPath.toLowerCase().includes(q) || f.displayTitle.toLowerCase().includes(q)
      )
      .slice(0, 40);
  }, [workspace?.docFiles, fileQuery]);

  const composerPlaceholder =
    activeStage === "plan"
      ? "① 计划对话框：描述需求，或直接对当前方案提修改意见（Enter 发送，Shift+Enter 换行）…"
      : activeStage === "build"
        ? "② 执行对话框：给执行人下达具体修改指令、补充约束，或触发 Swarm 并发…"
        : "③ 检查对话框：指定审查重点（留空直接发送将全面审查当前 Git Diff）…";

  const stageCounts = useMemo(() => {
    const msgs = activeSession?.messages ?? [];
    return {
      plan: msgs.filter((m) => m.stage === "plan" && m.role !== "user").length,
      build: msgs.filter((m) => m.stage === "build" && m.role !== "user").length,
      review: msgs.filter((m) => m.stage === "review" && m.role !== "user").length,
    };
  }, [activeSession?.messages]);

  const visibleMessages = useMemo(() => {
    const msgs = activeSession?.messages ?? [];
    if (showAllStages) return msgs;
    return msgs.filter((m) => m.stage === activeStage);
  }, [activeSession?.messages, activeStage, showAllStages]);

  const latestVisibleAgentMsgId = useMemo(() => {
    for (let i = visibleMessages.length - 1; i >= 0; i--) {
      if (visibleMessages[i].role !== "user") return visibleMessages[i].id;
    }
    return null;
  }, [visibleMessages]);

  return (
    <div className="workbench-shell">
      {/* 移动端侧栏遮罩 */}
      {sidebarOpen && (
        <div
          className="sidebar-mobile-backdrop"
          onClick={() => setSidebarOpen(false)}
          aria-hidden="true"
        />
      )}

      {/* ---------------- 左侧栏（项目 + 历史会话 + 跨端记忆 + Skills + 设置） ---------------- */}
      <aside className={`workbench-sidebar ${sidebarOpen ? "open" : "closed"}`}>
        <div className="sidebar-brand">
          <div className="brand-mark">
            <span className="brand-icon">
              V<span className="brand-dot" />
            </span>
            <div>
              <div style={{ fontSize: 14, fontWeight: 700, lineHeight: 1.2 }}>Vidar</div>
              <div className="muted-text" style={{ fontSize: 10.5 }}>
                多 Agent 统一大脑 · v0.3
              </div>
            </div>
          </div>
          <button
            type="button"
            className="btn btn-ghost btn-icon sidebar-close-mobile"
            onClick={() => setSidebarOpen(false)}
            aria-label="收起侧边栏"
          >
            <X size={15} />
          </button>
        </div>

        {/* 项目选择器 */}
        <div className="sidebar-section">
          <div className="row-gap">
            <button
              type="button"
              className="btn"
              style={{ flex: 1, justifyContent: "flex-start", minWidth: 0 }}
              onClick={() => void handlePickFolder()}
              title={workspace?.projectDir || "选择本地项目文件夹"}
            >
              <FolderOpen size={14} style={{ color: "var(--accent)", flexShrink: 0 }} />
              <span className="truncate">
                {workspace ? workspace.projectName : "选择项目文件夹…"}
              </span>
            </button>
            <button
              type="button"
              className="btn btn-ghost btn-icon"
              onClick={() => setShowPathInput((v) => !v)}
              title="手动粘贴项目路径（Linux / 快捷切换）"
              aria-label="手动输入路径"
            >
              <Edit3 size={13} />
            </button>
          </div>

          {showPathInput && (
            <form onSubmit={handleOpenManualPath} className="row-gap" style={{ marginTop: 6 }}>
              <input
                className="field-input mono-text"
                style={{ padding: "5px 8px", fontSize: 11.5 }}
                placeholder="粘贴本地目录绝对路径…"
                value={manualPath}
                onChange={(e) => setManualPath(e.target.value)}
              />
              <button type="submit" className="btn btn-primary btn-sm">
                打开
              </button>
            </form>
          )}

          {workspace && (
            <button
              type="button"
              className="btn btn-primary"
              style={{ width: "100%", marginTop: 8 }}
              onClick={handleNewSession}
            >
              <Plus size={14} />
              新建对话
            </button>
          )}
        </div>

        {/* 历史会话列表 */}
        <div className="sidebar-sessions">
          <div className="section-label" style={{ padding: "0 6px 6px" }}>
            <History size={11} style={{ verticalAlign: "-1px", marginRight: 4 }} />
            项目对话历史（{sessions.length}）
          </div>
          {sessions.length === 0 ? (
            <div className="muted-text" style={{ fontSize: 12, padding: "12px 8px" }}>
              选择项目后即可开始对话并自动留存历史。
            </div>
          ) : (
            sessions.map((s) => (
              <div
                key={s.id}
                className={`session-nav-item ${activeSession?.id === s.id ? "active" : ""}`}
              >
                <button
                  type="button"
                  className="session-nav-main"
                  onClick={() => {
                    setActiveSessionId(s.id);
                    setActiveStage(s.activeStage || "plan");
                    if (window.innerWidth <= 960) setSidebarOpen(false);
                  }}
                >
                  <div className="truncate" style={{ fontSize: 12.5, fontWeight: 500 }}>
                    {s.pinned ? "📌 " : ""}
                    {s.title}
                  </div>
                  <div className="muted-text" style={{ fontSize: 10.5 }}>
                    {s.messages.length} 条消息 · {s.updatedAt.slice(5, 16)}
                  </div>
                </button>
                <div className="session-nav-actions">
                  <button
                    type="button"
                    className="icon-tiny"
                    onClick={() => void handleTogglePin(s.id)}
                    title={s.pinned ? "取消置顶" : "置顶"}
                    aria-label="置顶会话"
                  >
                    <Pin size={11} />
                  </button>
                  <button
                    type="button"
                    className="icon-tiny"
                    onClick={() => void handleDeleteSession(s.id)}
                    title="删除会话"
                    aria-label="删除会话"
                  >
                    <Trash2 size={11} />
                  </button>
                </div>
              </div>
            ))
          )}
        </div>

        {/* 底部打破壁垒核心入口：项目地图 + 跨端记忆中心 + 统一 Skills 中心 + 设置 */}
        <div className="sidebar-footer">
          {workspace && (
            <button
              type="button"
              className="sidebar-hub-btn"
              onClick={() => setProjectMapOpen(true)}
            >
              <span className="row-gap">
                <MapIcon size={15} style={{ color: "var(--accent)" }} />
                <span>项目代码地图</span>
              </span>
              <span className="badge badge-ok">0 Token</span>
            </button>
          )}

          <button
            type="button"
            className="sidebar-hub-btn"
            onClick={() => {
              setMemoryModalOpen(true);
              if (!memoryHub || memoryHub.totalMessages <= 5) {
                void api.syncCrossMemory(workspace?.projectDir).then(setMemoryHub).catch(() => {});
              }
            }}
          >
            <span className="row-gap">
              <Brain size={15} style={{ color: "var(--accent)" }} />
              <span>跨端记忆与压缩</span>
            </span>
            <span className="badge">{memoryHub?.totalMessages ?? 0}</span>
          </button>

          <button
            type="button"
            className="sidebar-hub-btn"
            onClick={() => {
              setSkillDraft(null);
              setSkillsModalOpen(true);
            }}
          >
            <span className="row-gap">
              <Puzzle size={15} style={{ color: "var(--accent)" }} />
              <span>统一 Skills 中心</span>
            </span>
            <span className="badge">{skillsHub?.skills.length ?? 0}</span>
          </button>

          <button
            type="button"
            className="sidebar-hub-btn"
            onClick={() => setRoleModalOpen(true)}
          >
            <span className="row-gap">
              <Settings size={15} />
              <span>角色模型与偏好</span>
            </span>
            <SlidersHorizontal size={12} className="muted-text" />
          </button>
        </div>
      </aside>

      {/* ---------------- 主工作区（顶部 计划/执行/检查 + 中部透明对话流 + 底部对话框） ---------------- */}
      <main className="workbench-main">
        {/* 顶部栏：三枚核心阶段块 + 工具快捷按钮 */}
        <header className="stage-topbar">
          <div className="stage-topbar-left">
            <button
              type="button"
              className="btn btn-ghost btn-icon"
              onClick={() => setSidebarOpen((v) => !v)}
              aria-label="切换左侧边栏"
              title="切换侧边栏"
            >
              <Menu size={16} />
            </button>

            {/* 严格顺序三权阶段切换：1 计划 → 2 执行 → 3 检查 */}
            <nav className="stage-switcher" aria-label="三权阶段切换">
              {(
                [
                  {
                    id: "plan" as const,
                    step: "1",
                    label: "计划",
                    done: stageCounts.plan > 0,
                    icon: Compass,
                    meta: providerLabel(roles.planner),
                  },
                  {
                    id: "build" as const,
                    step: "2",
                    label: "执行",
                    done: stageCounts.build > 0,
                    icon: Play,
                    meta: providerLabel(roles.builder),
                  },
                  {
                    id: "review" as const,
                    step: "3",
                    label: "检查",
                    done: stageCounts.review > 0,
                    icon: ShieldCheck,
                    meta: providerLabel(roles.reviewer),
                  },
                ] as const
              ).map((st) => {
                const Icon = st.icon;
                const active = activeStage === st.id;
                return (
                  <button
                    key={st.id}
                    type="button"
                    className={`stage-pill-btn ${active ? "active" : ""}`}
                    onClick={() => {
                      setActiveStage(st.id);
                      setShowAllStages(false);
                    }}
                  >
                    {st.done ? (
                      <Check size={13} style={{ color: "var(--ok-fg)" }} />
                    ) : (
                      <Icon size={13} />
                    )}
                    <span className="stage-pill-title">
                      {st.step} {st.label}
                    </span>
                    <span className="stage-pill-meta mono-text">{st.meta}</span>
                  </button>
                );
              })}
            </nav>
          </div>

          <div className="stage-topbar-right">
            <button
              type="button"
              className="btn btn-sm hide-xs"
              onClick={() =>
                void persistPreferences({
                  experienceMode: experienceMode === "developer" ? "guided" : "developer",
                })
              }
              title="切换开发者透明模式 / 省心白话模式"
            >
              {experienceMode === "developer" ? "开发者模式" : "省心模式"}
            </button>

            {workspace && (
              <>
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => setPreviewModal("diff")}
                  title="查看工作区 Diff 与改动文件（大目录自动折叠）"
                >
                  <Code2 size={13} />
                  Diff
                  {workspace.changedFiles.length > 0 && (
                    <span className="badge badge-accent" style={{ padding: "0 5px", fontSize: 10 }}>
                      {workspace.changedFiles.length}
                    </span>
                  )}
                </button>

                {workspace.isGitRepo ? (
                  <button
                    type="button"
                    className="btn btn-sm hide-xs"
                    onClick={() => void handleManualSnapshot()}
                    title={`分支 ${workspace.gitBranch} · 手动留存一个本地恢复点`}
                  >
                    <GitBranch size={13} />
                    留快照
                  </button>
                ) : (
                  <button
                    type="button"
                    className="btn btn-sm hide-xs"
                    disabled={enablingGit}
                    onClick={() => void handleEnableGit()}
                  >
                    <ShieldCheck size={13} />
                    {enablingGit ? "开启中…" : "开启版本保护"}
                  </button>
                )}
              </>
            )}

            <button
              type="button"
              className="btn btn-ghost btn-icon"
              onClick={() => void handleCycleTheme()}
              title={`当前主题：${theme === "system" ? "跟随系统" : theme === "dark" ? "暗色" : "浅色"}（点击切换）`}
              aria-label="切换主题"
            >
              {theme === "system" ? (
                <Monitor size={15} />
              ) : theme === "dark" ? (
                <Moon size={15} />
              ) : (
                <Sun size={15} />
              )}
            </button>
          </div>
        </header>

        {/* 中部：未选项目时展示简洁空态，已选项目则进入透明对话流 */}
        {!workspace ? (
          <div className="chat-scroll-area">
            <EmptyWorkspace
              recentProjects={bootstrap?.settings.recentProjects ?? []}
              providerStatuses={bootstrap?.providerStatuses ?? []}
              onPickFolder={() => void handlePickFolder()}
              onSelectRecent={(dir) => void loadWorkspaceDetails(dir)}
              onOpenRoleModal={() => setRoleModalOpen(true)}
            />
          </div>
        ) : (
          <>
            <div className="chat-scroll-area">
              <div className="chat-feed-container">
                {/* 阶段聚焦提示条：明确当前处于 1计划 / 2执行 / 3检查，可选展开全阶段 */}
                {(activeSession?.messages.length ?? 0) > 0 && (
                  <div className="row-between" style={{ padding: "0 2px" }}>
                    <span className="muted-text" style={{ fontSize: 12 }}>
                      {showAllStages
                        ? `当前显示全部阶段（共 ${activeSession?.messages.length ?? 0} 条）`
                        : activeStage === "plan"
                          ? `当前视角：① 计划阶段（与 ${roles.planner.providerId} 打磨方案）`
                          : activeStage === "build"
                            ? `当前视角：② 执行阶段（由 ${roles.builder.providerId} 单兵或 Swarm 并发落地）`
                            : `当前视角：③ 检查阶段（由 ${roles.reviewer.providerId} 只读审查 Diff）`}
                    </span>
                    <button
                      type="button"
                      className="btn btn-ghost btn-sm"
                      style={{ height: 24, fontSize: 11.5 }}
                      onClick={() => setShowAllStages((v) => !v)}
                    >
                      {showAllStages ? "仅看当前阶段" : "查看全部阶段记录"}
                    </button>
                  </div>
                )}

                {/* 执行阶段若暂无执行记录但已有计划，提供清晰的单一启动入口 */}
                {activeStage === "build" && visibleMessages.length === 0 && !isBusy && (
                  <div className="welcome-card">
                    <div className="row-between" style={{ flexWrap: "wrap", gap: 8 }}>
                      <div>
                        <strong style={{ fontSize: 14.5 }}>② 执行阶段就绪 · {roles.builder.providerId}</strong>
                        <div className="muted-text" style={{ fontSize: 12, marginTop: 2 }}>
                          {workspace.isGitRepo
                            ? `已就绪 Git Worktree 物理隔离：Swarm ×${swarmLanesCount} 将为每个 ${roles.builder.providerId} 开独立工作树并行施工，零文件写冲突。`
                            : `可单兵执行或用 ${swarmLanesCount} 个 ${roles.builder.providerId} 拆分并发（开启本地版本保护即可解锁 Git Worktree 物理防冲突）。`}
                        </div>
                      </div>
                      <div className="row-gap">
                        <button
                          type="button"
                          className="btn btn-primary btn-sm"
                          onClick={() =>
                            void dispatchStageTurn(
                              "build",
                              "请严格按当前确认的执行计划（TASK.md）完成改动并运行测试验证。"
                            )
                          }
                        >
                          <Play size={12} />
                          单兵开始执行
                        </button>
                        <button
                          type="button"
                          className="btn btn-accent btn-sm"
                          onClick={() => void handleRunSwarm()}
                        >
                          <Flame size={12} />
                          Swarm ×{swarmLanesCount} 拆分并发
                        </button>
                      </div>
                    </div>
                  </div>
                )}

                {/* 检查阶段若暂无审查记录，提供一键开始审查入口 */}
                {activeStage === "review" && visibleMessages.length === 0 && !isBusy && (
                  <div className="welcome-card">
                    <div className="row-between" style={{ flexWrap: "wrap", gap: 8 }}>
                      <div>
                        <strong style={{ fontSize: 14.5 }}>③ 检查阶段就绪 · {roles.reviewer.providerId}</strong>
                        <div className="muted-text" style={{ fontSize: 12, marginTop: 2 }}>
                          由独立检查者只读审阅当前工作区 Git Diff，按 Blockers / Suggestions / Verified 分级汇报。
                        </div>
                      </div>
                      <button
                        type="button"
                        className="btn btn-primary btn-sm"
                        onClick={() => void dispatchStageTurn("review", "")}
                      >
                        <ShieldCheck size={12} />
                        开始独立审查
                      </button>
                    </div>
                  </div>
                )}

                {/* 空会话引导卡（简洁、无 AI 模板感） */}
                {(!activeSession || activeSession.messages.length === 0) && activeStage === "plan" && !isBusy && (
                  <div className="welcome-card">
                    <div className="row-between" style={{ flexWrap: "wrap", gap: 8 }}>
                      <div>
                        <h2 style={{ margin: 0, fontSize: 17, fontWeight: 700 }}>
                          {workspace.projectName}
                        </h2>
                        <div className="muted-text" style={{ fontSize: 12.5, marginTop: 2 }}>
                          已打通 {memoryHub?.totalMessages ?? 0} 条跨端记忆与{" "}
                          {skillsHub?.skills.length ?? 0} 个统一 Skills · 绝不修改项目根目录{" "}
                          <code className="mono-text">.gitignore</code>
                        </div>
                      </div>
                      <button
                        type="button"
                        className="btn btn-sm"
                        onClick={() => void api.openProjectInExplorer(workspace.projectDir)}
                      >
                        <FolderOpen size={13} />
                        打开文件夹
                      </button>
                    </div>
                    <div className="quick-prompts">
                      <button
                        type="button"
                        className="quick-prompt-chip"
                        onClick={() => {
                          setActiveStage("plan");
                          setComposerInput("先通读当前项目结构，帮我制定下一步重构或优化方案。");
                        }}
                      >
                        🧭 让计划师分析架构并出方案
                      </button>
                      <button
                        type="button"
                        className="quick-prompt-chip"
                        onClick={() => {
                          setActiveStage("review");
                          void dispatchStageTurn("review", "");
                        }}
                      >
                        🛡️ 立即只读检查当前 Git 改动
                      </button>
                      <button
                        type="button"
                        className="quick-prompt-chip"
                        onClick={() => setMemoryModalOpen(true)}
                      >
                        🧠 同步并检索本机所有 Agent 历史记忆
                      </button>
                    </div>
                  </div>
                )}

                {/* 对话消息流（按当前阶段聚焦，仅在最新一条助手气泡展示清晰主推进操作，告别按钮轰炸） */}
                {visibleMessages.map((msg) => {
                  const isUser = msg.role === "user";
                  const isLatestAgent = !isUser && msg.id === latestVisibleAgentMsgId;
                  const roleTitle =
                    msg.role === "user"
                      ? "你"
                      : msg.role === "planner"
                        ? "计划 · 策划师"
                        : msg.role === "builder"
                          ? "执行 · 执行人"
                          : "检查 · 检查者";

                  return (
                    <article
                      key={msg.id}
                      className={`chat-bubble ${isUser ? "chat-bubble-user" : "chat-bubble-agent"}`}
                    >
                      <div className="chat-bubble-head">
                        <div className="row-gap" style={{ flexWrap: "wrap" }}>
                          <span className={`stage-tag stage-${msg.stage}`}>{roleTitle}</span>
                          {msg.provider && (
                            <span className="mono-text muted-text" style={{ fontSize: 11.5 }}>
                              {msg.provider}
                              {msg.modelUsed ? ` · ${msg.modelUsed}` : ""}
                            </span>
                          )}
                          {msg.durationSec > 0 && (
                            <span className="muted-text" style={{ fontSize: 11 }}>
                              {msg.durationSec.toFixed(1)}s
                            </span>
                          )}
                          {msg.mountedSkills.map((sk) => (
                            <span key={sk} className="badge badge-ok" style={{ fontSize: 10.5 }}>
                              Skill: {sk}
                            </span>
                          ))}
                        </div>
                        <span className="muted-text" style={{ fontSize: 11 }}>
                          {msg.timestamp}
                        </span>
                      </div>

                      <div className="chat-bubble-body">
                        <MarkdownBlock content={msg.content} />
                      </div>

                      {/* 怎么使用指引（如果执行人提供了 How To Use） */}
                      {msg.howToUse && (
                        <div className="how-to-use-box">
                          <div style={{ fontSize: 12, fontWeight: 600, marginBottom: 4 }}>
                            怎么使用（How To Use）
                          </div>
                          <MarkdownBlock content={msg.howToUse} />
                        </div>
                      )}

                      {/* 本轮改动文件芯片（大数量自动截断防刷屏） */}
                      {msg.changedFiles.length > 0 && (
                        <div className="chat-changed-files">
                          <span className="muted-text" style={{ fontSize: 11.5 }}>
                            涉及改动（{msg.changedFiles.length}）：
                          </span>
                          {msg.changedFiles.slice(0, 8).map((f) => (
                            <button
                              key={f}
                              type="button"
                              className="badge mono-text clickable-badge"
                              onClick={() => void openFilePreview(f)}
                            >
                              {f}
                            </button>
                          ))}
                          {msg.changedFiles.length > 8 && (
                            <button
                              type="button"
                              className="badge badge-accent clickable-badge"
                              onClick={() => setPreviewModal("diff")}
                            >
                              查看全部 {msg.changedFiles.length} 个文件 →
                            </button>
                          )}
                        </div>
                      )}

                      {/* Plan 内联直接编辑区 */}
                      {editingPlanMsgId === msg.id && (
                        <div className="inline-plan-editor">
                          <div className="row-between" style={{ marginBottom: 6 }}>
                            <strong style={{ fontSize: 12 }}>
                              直接编辑执行计划（将同步写入 .agent/TASK.md）
                            </strong>
                            <button
                              type="button"
                              className="btn btn-ghost btn-sm"
                              onClick={() => setEditingPlanMsgId(null)}
                            >
                              取消
                            </button>
                          </div>
                          <textarea
                            className="field-input mono-text"
                            style={{ minHeight: 160, fontSize: 12.5 }}
                            value={planEditDraft}
                            onChange={(e) => setPlanEditDraft(e.target.value)}
                          />
                          <div className="row-end" style={{ marginTop: 8 }}>
                            <button
                              type="button"
                              className="btn btn-primary btn-sm"
                              onClick={() => void handleSaveInlinePlan(msg.id)}
                            >
                              <Save size={12} />
                              保存计划
                            </button>
                          </div>
                        </div>
                      )}

                      {/* 气泡底部上下文操作栏：仅最新一条助手回复展示主推进操作，界面清爽不重复 */}
                      {isLatestAgent && (
                        <div className="chat-bubble-actions">
                          {msg.role === "planner" && (
                            <>
                              <button
                                type="button"
                                className="btn btn-sm"
                                onClick={() => {
                                  setEditingPlanMsgId(msg.id);
                                  setPlanEditDraft(
                                    msg.planProposal?.taskMarkdown || workspace.taskMd || msg.content
                                  );
                                }}
                              >
                                <Edit3 size={12} />
                                编辑计划
                              </button>
                              <button
                                type="button"
                                className="btn btn-primary btn-sm"
                                disabled={isBusy}
                                onClick={() =>
                                  void dispatchStageTurn(
                                    "build",
                                    "请严格按刚才确认的执行计划（TASK.md）落地全部改动并运行测试验证。"
                                  )
                                }
                              >
                                <Play size={12} />
                                进入 ② 执行 ({roles.builder.providerId})
                              </button>
                              <button
                                type="button"
                                className="btn btn-accent btn-sm"
                                disabled={isBusy}
                                onClick={() => void handleRunSwarm(msg.planProposal?.taskMarkdown || msg.content)}
                              >
                                <Flame size={12} />
                                Swarm ×{swarmLanesCount} 拆分并发
                              </button>
                            </>
                          )}

                          {msg.role === "builder" && (
                            <>
                              {msg.transientDisconnect && (
                                <button
                                  type="button"
                                  className="btn btn-accent btn-sm"
                                  disabled={isBusy}
                                  onClick={() =>
                                    void dispatchStageTurn(
                                      "build",
                                      "上次运行因上游网络瞬时断流中断，请检查工作区已有改动并继续完成剩余部分。",
                                      { isResume: true }
                                    )
                                  }
                                >
                                  <RotateCcw size={12} />
                                  一键断点续跑
                                </button>
                              )}
                              <button
                                type="button"
                                className="btn btn-primary btn-sm"
                                disabled={isBusy}
                                onClick={() => void dispatchStageTurn("review", "")}
                              >
                                <ShieldCheck size={12} />
                                进入 ③ 检查 ({roles.reviewer.providerId})
                              </button>
                              <button
                                type="button"
                                className="btn btn-sm"
                                onClick={() => void handleDistillToSkill()}
                              >
                                <Puzzle size={12} />
                                沉淀为 Skill
                              </button>
                              <button
                                type="button"
                                className="btn btn-sm"
                                onClick={async () => {
                                  const okMsg = await api.acceptDelivery(workspace.projectDir, "");
                                  showToast(okMsg);
                                }}
                              >
                                <CheckCircle2 size={12} />
                                确认验收
                              </button>
                            </>
                          )}

                          {msg.role === "reviewer" && (
                            <>
                              <button
                                type="button"
                                className="btn btn-primary btn-sm"
                                disabled={isBusy}
                                onClick={() =>
                                  void dispatchStageTurn(
                                    "build",
                                    `请修复检查者指出的以下问题：\n\n${msg.content.slice(0, 2000)}`
                                  )
                                }
                              >
                                <Play size={12} />
                                回到 ② 执行修复
                              </button>
                              <button
                                type="button"
                                className="btn btn-sm"
                                onClick={async () => {
                                  const okMsg = await api.acceptDelivery(workspace.projectDir, "");
                                  showToast(okMsg);
                                }}
                              >
                                <CheckCircle2 size={12} />
                                确认验收
                              </button>
                            </>
                          )}
                        </div>
                      )}
                    </article>
                  );
                })}

                {/* Swarm 实时通道面板 */}
                {(swarmActive || swarmLanes.length > 0) && (
                  <SwarmArena
                    lanes={swarmLanes}
                    elapsedSec={elapsedSec}
                    stopping={stopping}
                    onStopAll={() => void handleStopActive()}
                  />
                )}

                {/* 实时透明流式输出气泡（彻底告别干瞪屏黑盒！） */}
                {busyLabel && !swarmActive && (
                  <article className="chat-bubble chat-bubble-agent live-stream-bubble">
                    <div className="chat-bubble-head">
                      <div className="row-gap">
                        <span className="pulse-dot" />
                        <strong style={{ fontSize: 12.5 }}>{busyLabel} · 实时输出中</strong>
                        <span className="mono-text muted-text" style={{ fontSize: 11.5 }}>
                          {elapsedSec}s
                        </span>
                      </div>
                      <div className="row-gap">
                        <button
                          type="button"
                          className="btn btn-ghost btn-sm"
                          onClick={() => setLiveStreamCollapsed((v) => !v)}
                        >
                          <Terminal size={12} />
                          {liveStreamCollapsed ? "展开流" : "折叠流"}
                          {liveStreamCollapsed ? <ChevronDown size={12} /> : <ChevronUp size={12} />}
                        </button>
                        <button
                          type="button"
                          className="btn btn-danger btn-sm"
                          disabled={stopping}
                          onClick={() => void handleStopActive()}
                        >
                          <Square size={11} />
                          {stopping ? "停止中…" : "急停"}
                        </button>
                      </div>
                    </div>

                    {!liveStreamCollapsed && (
                      <pre className="live-stream-pre mono-text">
                        {liveLines.length > 0
                          ? liveLines.join("\n")
                          : `正在等待 ${busyStage === "plan" ? "策划师" : busyStage === "build" ? "执行人" : "检查者"} 返回首行输出…`}
                      </pre>
                    )}
                  </article>
                )}

                <div ref={chatEndRef} />
              </div>
            </div>

            {/* ---------------- 底部常驻对话框（对应手绘原型底部「对话框」） ---------------- */}
            <footer className="chat-composer-dock">
              <div className="chat-composer-inner">
                {/* 已附带参考文件芯片 */}
                {selectedContextFiles.length > 0 && (
                  <div className="chip-list" style={{ marginBottom: 6 }}>
                    {selectedContextFiles.map((f) => (
                      <span key={f} className="badge mono-text row-gap">
                        {f}
                        <button
                          type="button"
                          className="icon-tiny"
                          onClick={() =>
                            setSelectedContextFiles((prev) => prev.filter((x) => x !== f))
                          }
                          aria-label={`移除 ${f}`}
                        >
                          <X size={10} />
                        </button>
                      </span>
                    ))}
                  </div>
                )}

                {showFilePicker && (
                  <div className="file-picker-popover">
                    <div className="row-between" style={{ marginBottom: 6 }}>
                      <input
                        className="field-input"
                        style={{ padding: "4px 8px", fontSize: 12 }}
                        placeholder="搜索要附带的项目文件…"
                        value={fileQuery}
                        onChange={(e) => setFileQuery(e.target.value)}
                      />
                      <button
                        type="button"
                        className="btn btn-ghost btn-sm"
                        onClick={() => setShowFilePicker(false)}
                      >
                        收起
                      </button>
                    </div>
                    <div className="chip-list" style={{ maxHeight: 120, overflowY: "auto" }}>
                      {filteredDocFiles.map((f) => {
                        const selected = selectedContextFiles.includes(f.relPath);
                        return (
                          <button
                            key={f.relPath}
                            type="button"
                            className={`btn btn-sm ${selected ? "btn-primary" : ""}`}
                            onClick={() =>
                              setSelectedContextFiles((prev) =>
                                selected
                                  ? prev.filter((x) => x !== f.relPath)
                                  : [...prev, f.relPath]
                              )
                            }
                          >
                            {selected && <Check size={11} />}
                            <span className="mono-text">{f.relPath}</span>
                          </button>
                        );
                      })}
                    </div>
                  </div>
                )}

                <div className="composer-box">
                  <textarea
                    className="composer-textarea"
                    rows={2}
                    placeholder={composerPlaceholder}
                    value={composerInput}
                    disabled={isBusy}
                    onChange={(e) => setComposerInput(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
                        e.preventDefault();
                        void dispatchStageTurn(activeStage, composerInput);
                      }
                    }}
                  />
                  <div className="composer-toolbar">
                    <div className="row-gap" style={{ flexWrap: "wrap" }}>
                      <button
                        type="button"
                        className={`btn btn-ghost btn-sm ${showFilePicker ? "active-soft" : ""}`}
                        onClick={() => setShowFilePicker((v) => !v)}
                        title="附加参考文件"
                      >
                        <Paperclip size={13} />
                        参考文件
                        {selectedContextFiles.length > 0 && ` (${selectedContextFiles.length})`}
                      </button>

                      <button
                        type="button"
                        className={`btn btn-ghost btn-sm ${warmContextEnabled ? "active-soft" : ""}`}
                        onClick={() => {
                          setWarmContextEnabled((v) => !v);
                          showToast(
                            !warmContextEnabled
                              ? "已开启「热续接」：自动附带上一轮精炼状态与项目地图，省去重复摸索"
                              : "已切换「干净冷启」：不带上一轮历史，仅附零 Token 项目地图与记忆"
                          );
                        }}
                        title="热续接：连续微调时自动附带上一轮压缩摘要；干净冷启：只带零 Token 项目地图"
                      >
                        <Sparkles size={12} />
                        {warmContextEnabled ? "热续接" : "干净冷启"}
                      </button>

                      {activeStage === "build" && (
                        <div className="row-gap">
                          <select
                            className="field-input"
                            style={{ width: "auto", padding: "3px 6px", fontSize: 11.5, height: 28 }}
                            value={swarmLanesCount}
                            onChange={(e) => setSwarmLanesCount(Number(e.target.value))}
                            aria-label="Swarm 并发通道数"
                          >
                            <option value={2}>Swarm ×2</option>
                            <option value={3}>Swarm ×3</option>
                            <option value={4}>Swarm ×4</option>
                          </select>
                          <button
                            type="button"
                            className="btn btn-accent btn-sm"
                            disabled={isBusy}
                            onClick={() => void handleRunSwarm()}
                          >
                            <Flame size={12} />
                            Swarm It!
                          </button>
                        </div>
                      )}
                    </div>

                    <div className="row-gap">
                      {isBusy ? (
                        <button
                          type="button"
                          className="btn btn-danger btn-sm"
                          disabled={stopping}
                          onClick={() => void handleStopActive()}
                        >
                          <Square size={12} />
                          停止 ({elapsedSec}s)
                        </button>
                      ) : (
                        <button
                          type="button"
                          className="btn btn-primary btn-sm"
                          onClick={() => void dispatchStageTurn(activeStage, composerInput)}
                        >
                          <Send size={12} />
                          发给
                          {activeStage === "plan"
                            ? "计划师"
                            : activeStage === "build"
                              ? "执行人"
                              : "检查者"}
                        </button>
                      )}
                    </div>
                  </div>
                </div>
              </div>
            </footer>
          </>
        )}
      </main>

      {/* ---------------- 弹窗层 ---------------- */}
      {memoryModalOpen && (
        <MemoryHubModal
          projectDir={workspace?.projectDir ?? null}
          memoryHub={memoryHub}
          providerStatuses={bootstrap?.providerStatuses ?? []}
          onClose={() => setMemoryModalOpen(false)}
          onSyncAll={async () => {
            const next = await api.syncCrossMemory(workspace?.projectDir);
            setMemoryHub(next);
            showToast(`跨端记忆同步完成：共索引 ${next.totalMessages} 条纯净对话`);
          }}
          onSearch={(q, src) => api.searchCrossMemory(q, src)}
          onSaveUserProfile={async (content) => {
            await api.saveUserProfileMd(content);
            await refreshHubs(workspace?.projectDir);
            showToast("已保存个人画像 USER_PROFILE.md（所有 Agent 共享生效）");
          }}
          onSaveProjectMemory={async (content) => {
            if (!workspace) return;
            await api.saveProjectMemoryMd(workspace.projectDir, content);
            await refreshHubs(workspace.projectDir);
            showToast("已保存项目记忆 PROJECT_MEMORY.md");
          }}
          onCompact={async (useLlm, providerId) => {
            const res = await api.compactCrossMemory({
              projectDir: workspace?.projectDir,
              providerId,
              useLlm,
            });
            await refreshHubs(workspace?.projectDir);
            showToast(res.summary);
          }}
        />
      )}

      {skillsModalOpen && (
        <SkillsHubModal
          projectDir={workspace?.projectDir ?? null}
          skillsHub={skillsHub}
          initialDraft={skillDraft}
          onClose={() => {
            setSkillsModalOpen(false);
            setSkillDraft(null);
          }}
          onRefresh={() => refreshHubs(workspace?.projectDir)}
          onSyncSkill={async (path, slug, target) => {
            const res = await api.syncSkillToTarget(path, slug, target);
            await refreshHubs(workspace?.projectDir);
            showToast(res.message);
          }}
          onSaveSkill={async (params) => {
            const [entry, syncs] = await api.saveSkillItem({
              ...params,
              projectDir: workspace?.projectDir,
            });
            await refreshHubs(workspace?.projectDir);
            showToast(
              `已保存 Skill「${entry.name}」${syncs.length > 0 ? `并同步至 ${syncs.length} 个 Agent` : ""}`
            );
          }}
        />
      )}

      {roleModalOpen && bootstrap && (
        <RoleModal
          roles={roles}
          providerStatuses={bootstrap.providerStatuses}
          theme={theme}
          experienceMode={experienceMode}
          autoRetryTransient={autoRetryTransient}
          opencodeIsolatePlugins={opencodeIsolatePlugins}
          autoSnapshotBeforeRun={autoSnapshotBeforeRun}
          onClose={() => setRoleModalOpen(false)}
          onSavePreferences={async (params) => {
            await persistPreferences(params);
            showToast("角色、模型与工作台设置已保存");
          }}
          onFetchModels={(id, force) => api.fetchProviderModels(id, force)}
          onAddCustomProvider={async (prov: ProviderConfig) => {
            setBootstrap(await api.upsertProvider(prov));
            showToast(`已添加自定义 CLI：${prov.displayName}`);
          }}
          onDeleteCustomProvider={async (id) => {
            setBootstrap(await api.deleteCustomProvider(id));
            showToast("已移除自定义 CLI");
          }}
          onResetCircuitBreaker={async (id) => {
            setBootstrap(await api.resetCircuitBreaker(id));
            showToast(`已解除 ${id} 熔断保护`);
          }}
        />
      )}

      {previewModal && workspace && (
        <PreviewModal
          mode={previewModal}
          diffInfo={diffInfo}
          diffLoading={diffLoading}
          enablingGit={enablingGit}
          docFiles={workspace.docFiles}
          selectedDocPath={selectedDocPath}
          selectedDocContent={selectedDocContent}
          docLoading={docLoading}
          docError={docError}
          onClose={() => setPreviewModal(null)}
          onChangeMode={(m) => setPreviewModal(m)}
          onEnableVersionProtection={() => void handleEnableGit()}
          onSelectDoc={(rel) => void openFilePreview(rel)}
        />
      )}

      {projectMapOpen && workspace && (
        <div className="modal-backdrop" onClick={() => setProjectMapOpen(false)}>
          <div
            className="modal-dialog"
            style={{ maxWidth: 740 }}
            onClick={(e) => e.stopPropagation()}
            role="dialog"
            aria-modal="true"
            aria-label="零 Token 项目代码地图"
          >
            <div className="paper-card-header">
              <div>
                <h2 className="paper-card-title row-gap">
                  <MapIcon size={16} style={{ color: "var(--accent)" }} />
                  零 Token 项目代码地图（自动附带至每次对话）
                </h2>
                <div className="muted-text" style={{ fontSize: 12 }}>
                  毫秒级本地扫描生成（大资源目录自动折叠），让每次新开空白对话第一秒就看懂结构与验证命令，零模型额度消耗。
                </div>
              </div>
              <div className="row-gap">
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={async () => {
                    const fresh = await api.getProjectMap(workspace.projectDir, true);
                    setProjectMap(fresh);
                    showToast("已重新扫描刷新项目代码地图");
                  }}
                >
                  <RotateCcw size={12} />
                  重新扫描
                </button>
                <button
                  type="button"
                  className="btn btn-ghost btn-icon"
                  onClick={() => setProjectMapOpen(false)}
                  aria-label="关闭"
                >
                  <X size={16} />
                </button>
              </div>
            </div>
            <div className="paper-card-body">
              <div
                className="asset-item"
                style={{ background: "var(--bg-canvas)", padding: 16, maxHeight: "62vh", overflowY: "auto" }}
              >
                <MarkdownBlock content={projectMap?.markdown || "正在扫描项目目录…"} />
              </div>
            </div>
          </div>
        </div>
      )}

      {toast && (
        <div className="toast-pill" role="status">
          <Sparkles size={13} style={{ color: "var(--accent)", flexShrink: 0 }} />
          <span>{toast}</span>
          <button
            type="button"
            className="icon-tiny"
            onClick={() => setToast(null)}
            aria-label="关闭提示"
          >
            <X size={12} />
          </button>
        </div>
      )}
    </div>
  );
};

export default App;
