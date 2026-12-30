import React, { useEffect, useState, useCallback, useRef } from "react";
import {
  Play,
  Compass,
  ChevronDown,
  ChevronUp,
  Check,
  Terminal,
  Square,
  Lightbulb,
  Sparkles,
  ShieldCheck,
  X,
  Flame,
  SlidersHorizontal,
  FolderOpen,
  Code2,
  BookOpen,
  Clock,
} from "lucide-react";
import * as api from "./lib/api";
import type {
  BootstrapState,
  CrossReviewResult,
  GitDiffInfo,
  HistoryRecord,
  PlannerMemoryBundle,
  PlanProposal,
  ProviderConfig,
  RoleAssignment,
  StreamLogEvent,
  SwarmStreamEvent,
  ThemeMode,
  WorkflowMode,
  WorkspaceState,
} from "./types/vidar";
import { TopBar } from "./components/TopBar";
import { RoleModal } from "./components/RoleModal";
import { EmptyWorkspace } from "./components/EmptyWorkspace";
import { ReviewComposer } from "./components/ReviewComposer";
import { CrossReviewPanel } from "./components/CrossReviewPanel";
import { AssetDrawer } from "./components/AssetDrawer";
import { SwarmArena } from "./components/SwarmArena";
import { DeliveryReportCard, type DeliveryPayload } from "./components/DeliveryReportCard";
import { PreviewModal } from "./components/PreviewModal";

type StageStep = 1 | 2 | 3 | 4;

const DEFAULT_ROLES: RoleAssignment = {
  planner: { providerId: "agy", model: "", effort: "high" },
  builder: { providerId: "opencode", model: "", effort: "medium" },
  reviewer: { providerId: "gemini", model: "", effort: "" },
};

export const App: React.FC = () => {
  const [bootstrap, setBootstrap] = useState<BootstrapState | null>(null);
  const [workspace, setWorkspace] = useState<WorkspaceState | null>(null);
  const [plannerMemory, setPlannerMemory] = useState<PlannerMemoryBundle | null>(null);
  const [diffInfo, setDiffInfo] = useState<GitDiffInfo | null>(null);
  const [diffLoading, setDiffLoading] = useState(false);
  const [enablingGit, setEnablingGit] = useState(false);
  const [hideGitGuideThisSession, setHideGitGuideThisSession] = useState(false);

  const [drawerOpen, setDrawerOpen] = useState(true);
  const [roleModalOpen, setRoleModalOpen] = useState(false);
  const [stageStep, setStageStep] = useState<StageStep>(1);

  // 按需预览弹窗（彻底取代底部冗余大卡片，平时不占屏）
  const [previewModal, setPreviewModal] = useState<"diff" | "doc" | null>(null);
  const [selectedDocPath, setSelectedDocPath] = useState("");
  const [selectedDocContent, setSelectedDocContent] = useState("");
  const [docLoading, setDocLoading] = useState(false);
  const [docError, setDocError] = useState<string | null>(null);

  // 任务输入、策划提案与默认折叠的可选参考文件
  const [goalInput, setGoalInput] = useState("");
  const [taskDraft, setTaskDraft] = useState("");
  const [planProposal, setPlanProposal] = useState<PlanProposal | null>(null);
  const [showFilePicker, setShowFilePicker] = useState(false);
  const [fileQuery, setFileQuery] = useState("");
  const [selectedContextFiles, setSelectedContextFiles] = useState<string[]>([]);

  // Swarm It 并发配置与实时通道状态
  const [swarmLanesCount, setSwarmLanesCount] = useState<number>(3);
  const [swarmLanes, setSwarmLanes] = useState<SwarmStreamEvent[]>([]);
  const [swarmActive, setSwarmActive] = useState(false);
  const [swarmBurstAnim, setSwarmBurstAnim] = useState(false);

  // 交付成果汇报卡（核心防重跑：执行完成立刻展示交付结果与明确下一步）
  const [delivery, setDelivery] = useState<DeliveryPayload | null>(null);
  const [activeHistoryId, setActiveHistoryId] = useState<string | null>(null);

  // 批注与交叉审查
  const [reviewItems, setReviewItems] = useState<string[]>([]);
  const [keepItems, setKeepItems] = useState<string[]>([]);
  const [crossReview, setCrossReview] = useState<CrossReviewResult | null>(null);

  // 执行中状态、实时计时与流式日志
  const [busyLabel, setBusyLabel] = useState<string | null>(null);
  const [elapsedSec, setElapsedSec] = useState(0);
  const [stopping, setStopping] = useState(false);
  const [liveLogs, setLiveLogs] = useState<string[]>([]);
  const [logsExpanded, setLogsExpanded] = useState(false);
  const [toast, setToast] = useState<string | null>(null);
  const toastTimer = useRef<number | null>(null);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    if (toastTimer.current) {
      window.clearTimeout(toastTimer.current);
    }
    toastTimer.current = window.setTimeout(() => setToast(null), 4200);
  }, []);

  useEffect(() => {
    if (!busyLabel && !swarmActive) {
      setElapsedSec(0);
      setStopping(false);
      return;
    }
    const id = window.setInterval(() => setElapsedSec((s) => s + 1), 1000);
    return () => window.clearInterval(id);
  }, [busyLabel, swarmActive]);

  const refreshPlannerMem = useCallback(async (forceProfile = false) => {
    try {
      setPlannerMemory(await api.getPlannerMemory(forceProfile));
    } catch {
      // ignore non-critical profile error
    }
  }, []);

  const loadWorkspaceDetails = useCallback(async (dir: string) => {
    const ws = await api.openWorkspace(dir);
    setWorkspace(ws);
    setTaskDraft(ws.taskMd);
    setHideGitGuideThisSession(false);

    const firstDoc =
      ws.docFiles.find((f) => f.isMarkdown && !f.relPath.startsWith(".agent/")) ?? ws.docFiles[0];
    if (firstDoc) {
      setSelectedDocPath(firstDoc.relPath);
    } else {
      setSelectedDocPath("");
      setSelectedDocContent("");
    }

    setDiffLoading(true);
    try {
      setDiffInfo(await api.getWorkspaceDiff(dir, "HEAD"));
    } finally {
      setDiffLoading(false);
    }
  }, []);

  useEffect(() => {
    let active = true;
    (async () => {
      try {
        const boot = await api.getBootstrapState();
        if (!active) return;
        setBootstrap(boot);
        document.documentElement.setAttribute("data-theme", boot.settings.theme);
        await refreshPlannerMem(false);

        if (window.innerWidth <= 1024) {
          setDrawerOpen(false);
        }

        if (!api.isTauriRuntime() && boot.settings.recentProjects[0]) {
          await loadWorkspaceDetails(boot.settings.recentProjects[0]);
        }
      } catch (e) {
        showToast(`初始化失败：${String(e)}`);
      }
    })();

    let prevWidth = window.innerWidth;
    const onResize = () => {
      const w = window.innerWidth;
      if (prevWidth > 1024 && w <= 1024) {
        setDrawerOpen(false);
      }
      prevWidth = w;
    };
    window.addEventListener("resize", onResize);

    let unlistenLog: (() => void) | null = null;
    api
      .subscribeWorkerLogs((ev: StreamLogEvent) => {
        setLiveLogs((prev) => [...prev.slice(-120), `[${ev.stream}] ${ev.line}`]);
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
      active = false;
      window.removeEventListener("resize", onResize);
      if (unlistenLog) unlistenLog();
      if (unlistenSwarm) unlistenSwarm();
    };
  }, [loadWorkspaceDetails, refreshPlannerMem, showToast]);

  const theme: ThemeMode = bootstrap?.settings.theme === "dark" ? "dark" : "light";
  const workflowMode: WorkflowMode = bootstrap?.settings.workflowMode ?? "rigorous";
  const roles: RoleAssignment = bootstrap?.settings.roles ?? DEFAULT_ROLES;
  const autoSnapshotBeforeRun = bootstrap?.settings.autoSnapshotBeforeRun ?? false;
  const dismissedTips = bootstrap?.settings.dismissedTips ?? [];
  const showCostTip = !dismissedTips.includes("role_cost_tip");
  const isBusy = !!busyLabel || swarmActive;

  const persistPrefs = async (
    nextRoles: RoleAssignment,
    nextMode: WorkflowMode,
    nextTheme: ThemeMode,
    nextAutoSnap?: boolean
  ) => {
    const updated = await api.updatePreferences(nextRoles, nextMode, nextTheme, nextAutoSnap);
    setBootstrap(updated);
    document.documentElement.setAttribute("data-theme", nextTheme);
  };

  const handleDismissCostTip = async () => {
    setBootstrap(await api.dismissTip("role_cost_tip"));
  };

  const handlePickFolder = async () => {
    const picked = await api.pickProjectFolderDialog();
    if (!picked) return;
    try {
      await loadWorkspaceDetails(picked);
      setBootstrap(await api.getBootstrapState());
      await refreshPlannerMem(false);
      setDelivery(null);
      setActiveHistoryId(null);
      setPlanProposal(null);
      setCrossReview(null);
      setSelectedContextFiles([]);
      setStageStep(1);
      showToast(`已切换至项目：${picked.split(/[\\/]/).filter(Boolean).pop()}`);
    } catch (e) {
      showToast(`打开项目失败：${String(e)}`);
    }
  };

  const handleRefresh = async () => {
    if (!workspace) return;
    await loadWorkspaceDetails(workspace.projectDir);
    setBootstrap(await api.getBootstrapState());
    await refreshPlannerMem(false);
    showToast("已刷新工作区状态");
  };

  const handleEnableVersionProtection = async () => {
    if (!workspace) return;
    setEnablingGit(true);
    try {
      const msg = await api.enableVersionProtection(workspace.projectDir);
      await loadWorkspaceDetails(workspace.projectDir);
      showToast(msg);
    } catch (e) {
      showToast(`开启失败：${String(e)}`);
    } finally {
      setEnablingGit(false);
    }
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

  const openDiffPreview = async () => {
    if (!workspace) return;
    setPreviewModal("diff");
    setDiffLoading(true);
    try {
      setDiffInfo(await api.getWorkspaceDiff(workspace.projectDir, "HEAD"));
    } finally {
      setDiffLoading(false);
    }
  };

  const toggleContextFile = (relPath: string) => {
    setSelectedContextFiles((prev) =>
      prev.includes(relPath) ? prev.filter((p) => p !== relPath) : [...prev, relPath]
    );
  };

  const handleCancelActive = async () => {
    setStopping(true);
    try {
      await api.cancelActiveRun();
      showToast("正在急停所有执行中的任务…");
    } catch {
      setStopping(false);
    }
  };

  const handleRunPlanner = async () => {
    if (!workspace || !goalInput.trim()) {
      showToast("请先输入你的想法或目标");
      return;
    }
    const slot = roles.planner;
    setBusyLabel(
      `策划师（${slot.providerId}${slot.effort ? ` · ${slot.effort}` : ""}）正在结合本机画像与长期记忆梳理预期效果与建议…`
    );
    setLiveLogs([]);
    try {
      const res = await api.runWorker({
        projectDir: workspace.projectDir,
        providerId: slot.providerId,
        model: slot.model,
        effort: slot.effort,
        role: "plan",
        instruction: goalInput.trim(),
        contextFiles: selectedContextFiles,
        includeReview: false,
      });
      if (res.ok && res.planProposal) {
        setPlanProposal(res.planProposal);
        if (res.planProposal.taskMarkdown) {
          setTaskDraft(res.planProposal.taskMarkdown);
        }
        setActiveHistoryId(res.runId);
        await loadWorkspaceDetails(workspace.projectDir);
        showToast("策划提案已就绪，并已存入右侧任务历程");
      } else if (res.cancelled) {
        showToast("已停止策划任务");
      } else {
        showToast(res.error || "策划阶段未完成");
      }
      setBootstrap(await api.getBootstrapState());
    } finally {
      setBusyLabel(null);
    }
  };

  const handleRunBuilder = async (instructionOverride?: string, includeReview = false) => {
    if (!workspace) return;
    const text = (instructionOverride ?? goalInput).trim();
    if (!text && !taskDraft.trim()) {
      showToast("请先输入目标指令或让策划师起草方案");
      return;
    }
    const slot = roles.builder;
    setDelivery(null);
    setBusyLabel(
      `执行人（${slot.providerId}${slot.effort ? ` · ${slot.effort}` : ""}）正在项目目录中施工…`
    );
    setLiveLogs([]);
    try {
      if (workflowMode === "rigorous" && taskDraft.trim()) {
        await api.saveTaskMarkdown(workspace.projectDir, taskDraft);
      }
      const res = await api.runWorker({
        projectDir: workspace.projectDir,
        providerId: slot.providerId,
        model: slot.model,
        effort: slot.effort,
        role: "implement",
        instruction: text || "请严格依据 .agent/TASK.md 与 .agent/DECISIONS.md 完成本轮交付。",
        contextFiles: selectedContextFiles,
        includeReview,
      });
      await loadWorkspaceDetails(workspace.projectDir);
      setBootstrap(await api.getBootstrapState());
      await refreshPlannerMem(false);

      // 核心修复：执行完立刻切到清晰的「交付成果汇报卡」，绝不让用户迷茫误点重跑！
      setActiveHistoryId(res.runId);
      setDelivery({
        historyId: res.runId,
        kind: "single",
        accepted: false,
        ok: res.ok,
        cancelled: res.cancelled,
        title: "本轮交付已完成",
        meta: `${res.provider}${res.modelUsed ? ` · ${res.modelUsed}` : ""} · 耗时 ${res.durationSec}s`,
        goal: text,
        summary: res.summary,
        howToUse: res.howToUse,
        highlights: [],
        changedFiles: res.changedFiles,
        snapshotRef: res.snapshotRef,
        error: res.error,
        singleRun: res,
      });
      setStageStep(2);
      showToast(
        res.ok
          ? `交付完成（耗时 ${res.durationSec}s），请查看下方成果汇报`
          : res.cancelled
            ? "已手动停止执行任务"
            : res.error || "执行未成功"
      );
    } finally {
      setBusyLabel(null);
    }
  };

  const handleSwarmIt = async () => {
    if (!workspace) return;
    const text = goalInput.trim() || taskDraft.trim();
    if (!text) {
      showToast("请先输入本轮目标，再点击 Swarm It 发动蜂群！");
      return;
    }

    // 暴力视觉反馈：触发短暂冲击波脉冲并立刻展开暗炭炽焰蜂群竞技场
    setSwarmBurstAnim(true);
    window.setTimeout(() => setSwarmBurstAnim(false), 550);

    setDelivery(null);
    setSwarmLanes([]);
    setSwarmActive(true);
    setStageStep(2);

    try {
      if (workflowMode === "rigorous" && taskDraft.trim()) {
        await api.saveTaskMarkdown(workspace.projectDir, taskDraft);
      }
      const res = await api.runSwarm({
        projectDir: workspace.projectDir,
        laneCount: swarmLanesCount,
        instruction: text,
        contextFiles: selectedContextFiles,
      });
      await loadWorkspaceDetails(workspace.projectDir);
      setBootstrap(await api.getBootstrapState());
      await refreshPlannerMem(false);

      setActiveHistoryId(res.swarmId);
      setDelivery({
        historyId: res.swarmId,
        kind: "swarm",
        accepted: false,
        ok: res.ok,
        cancelled: res.cancelled,
        title: `蜂群 ×${res.totalLanes} 协同交付完成`,
        meta: `成功 ${res.succeededLanes}/${res.totalLanes} 路 · 总耗时 ${res.totalDurationSec}s`,
        goal: text,
        summary: res.combinedSummary,
        howToUse: res.howToUse,
        highlights: res.highlights,
        changedFiles: res.changedFiles,
        snapshotRef: null,
        error: res.ok || res.cancelled ? null : res.combinedSummary,
        swarmRun: res,
      });
      showToast(res.combinedSummary);
    } catch (e) {
      showToast(`蜂群启动失败：${String(e)}`);
    } finally {
      setSwarmActive(false);
    }
  };

  const handleAcceptDelivery = async () => {
    if (!workspace) return;
    try {
      const msg = await api.acceptDelivery(
        workspace.projectDir,
        delivery?.summary ?? "",
        delivery?.historyId ?? activeHistoryId ?? undefined
      );
      setDelivery((prev) =>
        prev
          ? { ...prev, accepted: true }
          : {
              kind: "single",
              accepted: true,
              ok: true,
              cancelled: false,
              title: "已确认满意结项",
              meta: "用户验收通过",
              summary: "你已确认对当前项目成果非常满意，本轮交付正式结项。",
              highlights: [],
              changedFiles: workspace.changedFiles,
              snapshotRef: null,
              error: null,
            }
      );
      setReviewItems([]);
      setStageStep(2);
      await loadWorkspaceDetails(workspace.projectDir);
      await refreshPlannerMem(false);
      showToast(msg);
    } catch (e) {
      showToast(`验收归档失败：${String(e)}`);
    }
  };

  const handleInspectHistory = (rec: HistoryRecord) => {
    setActiveHistoryId(rec.id);
    if (rec.kind === "plan" && rec.planProposal) {
      setGoalInput(rec.goal);
      setPlanProposal(rec.planProposal);
      setDelivery(null);
      setStageStep(1);
      showToast(`已载入历史策划提案：${rec.title}`);
      return;
    }
    setDelivery({
      historyId: rec.id,
      kind: rec.kind === "swarm" ? "swarm" : "single",
      accepted: rec.accepted,
      ok: rec.ok,
      cancelled: rec.cancelled,
      title: rec.kind === "swarm" ? "历史蜂群交付成果" : rec.kind === "review" ? "历史交叉审查记录" : "历史交付成果",
      meta: `${rec.timestamp} · ${rec.provider}${rec.durationSec ? ` · ${rec.durationSec}s` : ""}`,
      goal: rec.goal,
      summary: rec.summary,
      howToUse: rec.howToUse,
      highlights: rec.highlights,
      changedFiles: rec.changedFiles,
      snapshotRef: rec.snapshotRef,
      error: rec.error,
    });
    setStageStep(2);
    if (window.innerWidth <= 1024) {
      setDrawerOpen(false);
    }
  };

  const handleContinueOptimizeFromHistory = (rec: HistoryRecord) => {
    setActiveHistoryId(rec.id);
    if (rec.changedFiles.length > 0) {
      setSelectedContextFiles(rec.changedFiles);
    }
    if (workflowMode === "rigorous") {
      setGoalInput(rec.goal || rec.title);
      setStageStep(3);
      showToast(`已关联「${rec.title}」，请在下方填写新优化意见，将新开干净上下文执行`);
    } else {
      setDelivery(null);
      setGoalInput(`基于此前成果「${rec.title}」继续优化：`);
      showToast(`已带入「${rec.title}」及涉及文件，请补充优化方向`);
    }
    if (window.innerWidth <= 1024) {
      setDrawerOpen(false);
    }
  };

  const handleStartNewTask = () => {
    setDelivery(null);
    setActiveHistoryId(null);
    setPlanProposal(null);
    setCrossReview(null);
    setGoalInput("");
    setReviewItems([]);
    setStageStep(1);
  };

  const handleRunCleanRevision = async () => {
    if (!workspace || reviewItems.length === 0) return;
    try {
      const prepared = await api.prepareRevision(workspace.projectDir, reviewItems, keepItems, []);
      showToast(`已写入修改单 #${prepared.roundNumber}，正在派发空白上下文工人…`);
      await handleRunBuilder(
        "请严格逐条完成 .agent/REVIEW.md 中的待修改清单，严禁改动「已确认保留」部分。",
        true
      );
      setReviewItems([]);
    } catch (e) {
      showToast(`干净返工启动失败：${String(e)}`);
    }
  };

  const handleRunCrossReview = async (extraInstruction: string) => {
    if (!workspace) return;
    const slot = roles.reviewer;
    setBusyLabel(
      `检查者（${slot.providerId}${slot.effort ? ` · ${slot.effort}` : ""}）正在只读复核改动…`
    );
    setLiveLogs([]);
    try {
      const res = await api.runCrossReview({
        projectDir: workspace.projectDir,
        providerId: slot.providerId,
        model: slot.model,
        effort: slot.effort,
        baseRef: "HEAD",
        extraInstruction,
      });
      setCrossReview(res);
      setBootstrap(await api.getBootstrapState());
      if (res.run.cancelled) {
        showToast("已停止审查任务");
      } else {
        showToast(res.run.ok ? "独立交叉审查完成" : res.run.error || "交叉审查失败");
      }
    } finally {
      setBusyLabel(null);
    }
  };

  const handlePromoteFinding = (text: string) => {
    setReviewItems((prev) => (prev.includes(text) ? prev : [...prev, text]));
    setStageStep(3);
    showToast("已加入本轮修改清单");
  };

  const handleRestoreSnapshot = async (snapshotRef: string) => {
    if (!workspace) return;
    try {
      const msg = await api.restoreSnapshot(workspace.projectDir, snapshotRef);
      await loadWorkspaceDetails(workspace.projectDir);
      showToast(msg);
    } catch (e) {
      showToast(`回滚失败：${String(e)}`);
    }
  };

  const providerStatuses = bootstrap?.providerStatuses ?? [];
  const recentProjects = bootstrap?.settings.recentProjects ?? [];

  const filteredDocFiles = (workspace?.docFiles ?? [])
    .filter((f) => !f.relPath.startsWith(".agent/"))
    .filter((f) => {
      const q = fileQuery.trim().toLowerCase();
      if (!q) return true;
      return (
        f.displayTitle.toLowerCase().includes(q) ||
        f.relPath.toLowerCase().includes(q)
      );
    });

  // 当刚交付完成且用户停留在「执行改动」阶段（或直达模式）时，主舞台直接突出展示交付汇报卡，避免重复误点执行
  const showDeliveryAsPrimary =
    !!delivery && !isBusy && (workflowMode === "quick" || stageStep === 2);

  return (
    <div className="app-shell">
      <TopBar
        workspace={workspace}
        recentProjects={recentProjects}
        roles={roles}
        providerStatuses={providerStatuses}
        workflowMode={workflowMode}
        theme={theme}
        drawerOpen={drawerOpen}
        onPickFolder={handlePickFolder}
        onSelectRecent={(dir) => loadWorkspaceDetails(dir)}
        onRefreshWorkspace={handleRefresh}
        onChangeWorkflowMode={(mode) => persistPrefs(roles, mode, theme)}
        onOpenRoleModal={() => setRoleModalOpen(true)}
        onToggleDrawer={() => setDrawerOpen((v) => !v)}
        onToggleTheme={() => persistPrefs(roles, workflowMode, theme === "light" ? "dark" : "light")}
      />

      <div className="workspace-body">
        <main className="main-scroll">
          {!workspace ? (
            <EmptyWorkspace
              recentProjects={recentProjects}
              providerStatuses={providerStatuses}
              onPickFolder={handlePickFolder}
              onSelectRecent={(dir) => loadWorkspaceDetails(dir)}
              onOpenRoleModal={() => setRoleModalOpen(true)}
            />
          ) : (
            <div className="stage-container">
              {/* 可关闭的按成本选模型小贴士 */}
              {showCostTip && (
                <div className="tip-banner">
                  <div className="row-between" style={{ alignItems: "center" }}>
                    <div className="row-gap" style={{ flex: 1 }}>
                      <Lightbulb size={15} style={{ color: "var(--warn-fg)", flexShrink: 0 }} />
                      <span style={{ fontSize: 12.5 }}>
                        <strong>小贴士：</strong>
                        可按成本搭配角色——<strong>策划师 / 检查者</strong>选旗舰高推理模型把关方向，
                        <strong>执行人</strong>选高性价比快模型高频施工。
                      </span>
                    </div>
                    <div className="row-gap">
                      <button
                        type="button"
                        className="btn btn-sm"
                        onClick={() => setRoleModalOpen(true)}
                      >
                        选模型与强度
                      </button>
                      <button
                        type="button"
                        className="btn btn-ghost btn-icon"
                        style={{ width: 26, height: 26 }}
                        onClick={handleDismissCostTip}
                        title="关闭且不再提示"
                        aria-label="关闭成本搭配提示"
                      >
                        <X size={13} />
                      </button>
                    </div>
                  </div>
                </div>
              )}

              {/* 非 Git 普通文件夹通俗提示与一键开启版本保护 */}
              {!workspace.isGitRepo && !hideGitGuideThisSession && (
                <div className="paper-card" style={{ borderColor: "var(--accent-border)" }}>
                  <div className="paper-card-body row-between">
                    <div style={{ flex: 1, minWidth: 220 }}>
                      <div className="row-gap" style={{ fontWeight: 600, fontSize: 13.5, marginBottom: 4 }}>
                        <ShieldCheck size={15} style={{ color: "var(--accent)" }} />
                        建议为该文件夹开启「本地版本保护」
                      </div>
                      <div className="muted-text" style={{ fontSize: 12.5 }}>
                        不懂 Git 也没关系——开启后每次修改都能清晰看到改动对比，改偏了也能随时回退。全部保存在本地，绝不上传。
                      </div>
                    </div>
                    <div className="row-gap">
                      <button
                        type="button"
                        className="btn btn-primary btn-sm"
                        disabled={enablingGit}
                        onClick={handleEnableVersionProtection}
                      >
                        {enablingGit ? "开启中…" : "一键开启本地版本保护"}
                      </button>
                      <button
                        type="button"
                        className="btn btn-ghost btn-sm"
                        onClick={() => setHideGitGuideThisSession(true)}
                      >
                        暂不需要
                      </button>
                    </div>
                  </div>
                </div>
              )}

              {/* 三权分立 4 步引导 */}
              {workflowMode === "rigorous" && (
                <nav className="stepper" aria-label="三权分立工作阶段">
                  {(
                    [
                      {
                        num: 1 as StageStep,
                        label: "策划方案",
                        sub: `${roles.planner.providerId}${roles.planner.effort ? ` · ${roles.planner.effort}` : ""}`,
                      },
                      {
                        num: 2 as StageStep,
                        label: delivery ? "交付结果" : "执行改动",
                        sub: delivery
                          ? delivery.accepted
                            ? "已验收结项"
                            : "待查看交付汇报"
                          : `${roles.builder.providerId} / Swarm`,
                      },
                      { num: 3 as StageStep, label: "满意或返工", sub: "无需修改 / 干净返工" },
                      {
                        num: 4 as StageStep,
                        label: "交叉审查",
                        sub: `${roles.reviewer.providerId}${roles.reviewer.effort ? ` · ${roles.reviewer.effort}` : ""}`,
                      },
                    ] as const
                  ).map((step) => (
                    <button
                      key={step.num}
                      type="button"
                      className={`step-tab ${stageStep === step.num ? "active" : ""}`}
                      onClick={() => setStageStep(step.num)}
                    >
                      <span className="step-num">{step.num}</span>
                      <span className="step-meta">
                        <span className="step-label">{step.label}</span>
                        <span className="step-sub">{step.sub}</span>
                      </span>
                    </button>
                  ))}
                </nav>
              )}

              {/* Swarm It 暗炭炽焰并发竞技场（点击 Swarm It 立刻展开） */}
              {swarmActive && swarmLanes.length > 0 && (
                <SwarmArena
                  lanes={swarmLanes}
                  elapsedSec={elapsedSec}
                  stopping={stopping}
                  onStopAll={handleCancelActive}
                />
              )}

              {/* 实时单路执行进度条（带不限时计时与手动停止） */}
              {busyLabel && (
                <div className="stream-bar" role="status" aria-live="polite">
                  <div className="stream-bar-head">
                    <span className="row-gap">
                      <span className="pulse-dot" />
                      <span>{busyLabel}</span>
                      <span className="muted-text mono-text" style={{ fontSize: 11.5 }}>
                        已运行 {elapsedSec}s
                      </span>
                    </span>
                    <div className="row-gap">
                      <button
                        type="button"
                        className="btn btn-ghost btn-sm"
                        onClick={() => setLogsExpanded((v) => !v)}
                      >
                        <Terminal size={12} />
                        {logsExpanded ? "收起过程" : `过程日志 (${liveLogs.length})`}
                        {logsExpanded ? <ChevronUp size={13} /> : <ChevronDown size={13} />}
                      </button>
                      <button
                        type="button"
                        className="btn btn-danger-outline btn-sm"
                        disabled={stopping}
                        onClick={handleCancelActive}
                      >
                        <Square size={11} />
                        {stopping ? "正在停止…" : "停止任务"}
                      </button>
                    </div>
                  </div>
                  {logsExpanded && (
                    <div className="stream-log-box">
                      {liveLogs.length > 0 ? liveLogs.join("\n") : "等待模型思考与输出…"}
                    </div>
                  )}
                </div>
              )}

              {/* 交付成果汇报卡：执行完立刻居于视觉中心，避免重复误点烧 Token */}
              {showDeliveryAsPrimary && delivery ? (
                <DeliveryReportCard
                  delivery={delivery}
                  docFiles={workspace.docFiles}
                  isGitRepo={workspace.isGitRepo}
                  busy={isBusy}
                  onAccept={handleAcceptDelivery}
                  onGoRevision={() => setStageStep(3)}
                  onGoCrossReview={() => setStageStep(4)}
                  onOpenFolder={() => void api.openProjectInExplorer(workspace.projectDir)}
                  onPreviewDiff={() => void openDiffPreview()}
                  onPreviewFile={(rel) => void openFilePreview(rel)}
                  onRestoreSnapshot={handleRestoreSnapshot}
                  onStartNewTask={handleStartNewTask}
                />
              ) : (
                /* 主任务输入 / 批注 / 审查卡片 */
                <section className="paper-card">
                  <div className="paper-card-header">
                    <h2 className="paper-card-title">
                      {workflowMode === "quick"
                        ? `直达执行 · ${roles.builder.providerId}`
                        : stageStep === 1
                          ? `1. 说出目标，听策划师讲效果与建议`
                          : stageStep === 2
                            ? `2. 执行改动 · 单兵或 Swarm 蜂群并发`
                            : stageStep === 3
                              ? "3. 满意结项或提出修改意见"
                              : `4. 独立交叉审查 · ${roles.reviewer.providerId}`}
                    </h2>
                    <div className="row-gap">
                      {!drawerOpen && workspace.history.length > 0 && (
                        <button
                          type="button"
                          className="btn btn-ghost btn-sm"
                          onClick={() => setDrawerOpen(true)}
                        >
                          <Clock size={12} />
                          历史历程 ({workspace.history.length})
                        </button>
                      )}
                      <button
                        type="button"
                        className="btn btn-ghost btn-sm"
                        onClick={() => void api.openProjectInExplorer(workspace.projectDir)}
                        title={workspace.projectDir}
                      >
                        <FolderOpen size={12} />
                        打开目录
                      </button>
                      {workspace.changedFiles.length > 0 && (
                        <button
                          type="button"
                          className="btn btn-ghost btn-sm"
                          onClick={() => void openDiffPreview()}
                        >
                          <Code2 size={12} />
                          查看改动 ({workspace.changedFiles.length})
                        </button>
                      )}
                      {workspace.docFiles.length > 0 && (
                        <button
                          type="button"
                          className="btn btn-ghost btn-sm"
                          onClick={() =>
                            void openFilePreview(
                              selectedDocPath ||
                                workspace.docFiles.find((f) => !f.relPath.startsWith(".agent/"))
                                  ?.relPath ||
                                workspace.docFiles[0].relPath
                            )
                          }
                        >
                          <BookOpen size={12} />
                          阅览文档
                        </button>
                      )}
                    </div>
                  </div>

                  <div className="paper-card-body">
                    {workflowMode === "rigorous" && stageStep === 3 ? (
                      <ReviewComposer
                        builderName={roles.builder.providerId}
                        reviewItems={reviewItems}
                        keepItems={keepItems}
                        busy={isBusy}
                        onChangeReviewItems={setReviewItems}
                        onChangeKeepItems={setKeepItems}
                        onRunCleanRevision={handleRunCleanRevision}
                        onAcceptNoChanges={handleAcceptDelivery}
                      />
                    ) : workflowMode === "rigorous" && stageStep === 4 ? (
                      <CrossReviewPanel
                        reviewerName={roles.reviewer.providerId}
                        reviewResult={crossReview}
                        busy={isBusy}
                        onRunCrossReview={handleRunCrossReview}
                        onPromoteToRevision={handlePromoteFinding}
                      />
                    ) : (
                      <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
                        <textarea
                          className="field-textarea"
                          placeholder={
                            workflowMode === "quick"
                              ? "直接说你想改什么，可以单兵执行，也可以点 Swarm It 多代理并发冲锋…"
                              : stageStep === 1
                                ? "用大白话描述目标，策划师会结合本机环境与你的长期记忆，直接反馈「预期效果」和「实用建议」…"
                                : "补充本轮执行要求（若已通过策划，将自动按后台任务书施工）…"
                          }
                          value={goalInput}
                          onChange={(e) => setGoalInput(e.target.value)}
                        />

                        {/* 默认折叠的参考文件选择器（中文说明 + 搜索，告别满屏英文芯片） */}
                        {workspace.docFiles.length > 0 && (
                          <div>
                            <button
                              type="button"
                              className="btn btn-ghost btn-sm"
                              style={{ paddingLeft: 2, color: "var(--ink-secondary)" }}
                              onClick={() => setShowFilePicker((v) => !v)}
                            >
                              <SlidersHorizontal size={12} />
                              <span>
                                高级：手动指定参考文件（可选
                                {selectedContextFiles.length > 0
                                  ? ` · 已选 ${selectedContextFiles.length} 个`
                                  : "，默认自动识别"}
                                ）
                              </span>
                              {showFilePicker ? <ChevronUp size={13} /> : <ChevronDown size={13} />}
                            </button>

                            {showFilePicker && (
                              <div
                                className="asset-item"
                                style={{ marginTop: 8, background: "var(--bg-subtle)", gap: 8 }}
                              >
                                <input
                                  className="field-input"
                                  style={{ padding: "6px 10px", fontSize: 12.5 }}
                                  placeholder="按中文标题或文件名筛选…"
                                  value={fileQuery}
                                  onChange={(e) => setFileQuery(e.target.value)}
                                />
                                <div className="file-picker-list">
                                  {filteredDocFiles.slice(0, 14).map((f) => {
                                    const selected = selectedContextFiles.includes(f.relPath);
                                    return (
                                      <button
                                        key={f.relPath}
                                        type="button"
                                        className={`file-picker-row ${selected ? "selected" : ""}`}
                                        onClick={() => toggleContextFile(f.relPath)}
                                      >
                                        <span className="row-gap" style={{ minWidth: 0 }}>
                                          <span className={`file-check ${selected ? "checked" : ""}`}>
                                            {selected && <Check size={10} />}
                                          </span>
                                          <span style={{ fontWeight: 500, fontSize: 12.5 }} className="truncate">
                                            {f.displayTitle}
                                          </span>
                                        </span>
                                        <span className="mono-text muted-text truncate" style={{ fontSize: 11, maxWidth: "44%" }}>
                                          {f.relPath}
                                        </span>
                                      </button>
                                    );
                                  })}
                                  {filteredDocFiles.length === 0 && (
                                    <div className="muted-text" style={{ padding: 8, fontSize: 12 }}>
                                      没有匹配的文件
                                    </div>
                                  )}
                                </div>
                              </div>
                            )}
                          </div>
                        )}

                        {/* 主操作栏：策划 / 单兵执行 / 暴力感 Swarm It 并发蜂群 */}
                        <div className="row-between" style={{ paddingTop: 4 }}>
                          <span className="muted-text" style={{ fontSize: 12 }}>
                            改动仅限当前项目目录 · 不限时运行，可随时急停
                          </span>
                          <div className="row-gap">
                            {workflowMode === "rigorous" && stageStep === 1 && (
                              <button
                                type="button"
                                className="btn btn-primary"
                                disabled={isBusy}
                                onClick={handleRunPlanner}
                              >
                                <Compass size={14} />
                                先听策划师讲效果与建议
                              </button>
                            )}

                            <button
                              type="button"
                              className="btn"
                              disabled={isBusy}
                              onClick={() => handleRunBuilder(undefined, false)}
                            >
                              <Play size={13} />
                              单兵执行 ({roles.builder.providerId})
                            </button>

                            {/* Swarm It 暴力并发按钮组 */}
                            <div className="swarm-trigger-group">
                              <select
                                className="swarm-count-select"
                                value={swarmLanesCount}
                                onChange={(e) => setSwarmLanesCount(Number(e.target.value))}
                                disabled={isBusy}
                                aria-label="选择蜂群并发子代理数量"
                                title="选择同时出动的子代理数量"
                              >
                                <option value={2}>×2</option>
                                <option value={3}>×3</option>
                                <option value={4}>×4</option>
                              </select>
                              <button
                                type="button"
                                className={`swarm-it-btn ${swarmBurstAnim ? "burst" : ""}`}
                                disabled={isBusy}
                                onClick={handleSwarmIt}
                                title="发动多子代理蜂群并发施工（自动分散调用本机已就绪 CLI）"
                              >
                                <Flame size={14} />
                                <span>Swarm It!</span>
                              </button>
                            </div>
                          </div>
                        </div>

                        {/* 策划提案卡：只呈现预期效果与建议，直接点单兵开工或 Swarm It */}
                        {workflowMode === "rigorous" && stageStep === 1 && planProposal && (
                          <div className="proposal-card">
                            <div className="row-between" style={{ marginBottom: 10 }}>
                              <span className="row-gap" style={{ fontWeight: 600, fontSize: 14 }}>
                                <Sparkles size={15} style={{ color: "var(--accent)" }} />
                                策划提案 · 做完后的预期效果与建议
                              </span>
                              <div className="row-gap">
                                <button
                                  type="button"
                                  className="btn btn-primary btn-sm"
                                  disabled={isBusy}
                                  onClick={() => handleRunBuilder(undefined, false)}
                                >
                                  <Play size={12} />
                                  满意，单兵开工
                                </button>
                                <button
                                  type="button"
                                  className="swarm-it-btn swarm-it-btn-sm"
                                  disabled={isBusy}
                                  onClick={handleSwarmIt}
                                >
                                  <Flame size={12} />
                                  Swarm It ×{swarmLanesCount}
                                </button>
                              </div>
                            </div>

                            {planProposal.expectedOutcomes.length > 0 && (
                              <div style={{ marginBottom: 12 }}>
                                <div
                                  style={{
                                    fontSize: 12.5,
                                    fontWeight: 600,
                                    color: "var(--ok-fg)",
                                    marginBottom: 6,
                                  }}
                                >
                                  做完后你会看到的效果
                                </div>
                                <ul style={{ margin: 0, paddingLeft: 18, fontSize: 13.5, lineHeight: 1.7 }}>
                                  {planProposal.expectedOutcomes.map((item, idx) => (
                                    <li key={`o-${idx}`}>{item}</li>
                                  ))}
                                </ul>
                              </div>
                            )}

                            {planProposal.suggestions.length > 0 && (
                              <div style={{ marginBottom: 10 }}>
                                <div
                                  style={{
                                    fontSize: 12.5,
                                    fontWeight: 600,
                                    color: "var(--warn-fg)",
                                    marginBottom: 6,
                                  }}
                                >
                                  策划师的几点建议
                                </div>
                                <ul style={{ margin: 0, paddingLeft: 18, fontSize: 13.5, lineHeight: 1.7 }}>
                                  {planProposal.suggestions.map((item, idx) => (
                                    <li key={`s-${idx}`}>{item}</li>
                                  ))}
                                </ul>
                              </div>
                            )}

                            {planProposal.scopeSummary && (
                              <div
                                className="muted-text"
                                style={{
                                  fontSize: 12.5,
                                  paddingTop: 6,
                                  borderTop: "1px solid var(--border)",
                                }}
                              >
                                <strong>涉及范围：</strong>
                                {planProposal.scopeSummary}
                              </div>
                            )}
                          </div>
                        )}
                      </div>
                    )}
                  </div>
                </section>
              )}
            </div>
          )}
        </main>

        <AssetDrawer
          open={drawerOpen}
          projectLoaded={!!workspace}
          isGitRepo={workspace?.isGitRepo ?? false}
          history={workspace?.history ?? []}
          activeHistoryId={activeHistoryId}
          decisions={workspace?.decisions ?? []}
          snapshots={workspace?.snapshots ?? []}
          plannerMemory={plannerMemory}
          onClose={() => setDrawerOpen(false)}
          onInspectHistory={handleInspectHistory}
          onContinueOptimizeFromHistory={handleContinueOptimizeFromHistory}
          onToggleHistoryPin={async (recordId) => {
            if (!workspace) return;
            const next = await api.toggleHistoryPin(workspace.projectDir, recordId);
            setWorkspace((prev) => (prev ? { ...prev, history: next } : prev));
          }}
          onDeleteHistoryRecord={async (recordId) => {
            if (!workspace) return;
            const next = await api.deleteHistoryRecord(workspace.projectDir, recordId);
            setWorkspace((prev) => (prev ? { ...prev, history: next } : prev));
            if (activeHistoryId === recordId) {
              setActiveHistoryId(null);
            }
            showToast("已删除该条历史记录");
          }}
          onAddDecision={async (title, decision, rationale) => {
            if (!workspace) return;
            await api.recordWorkspaceDecision(workspace.projectDir, title, decision, rationale);
            await loadWorkspaceDetails(workspace.projectDir);
            await refreshPlannerMem(false);
            showToast(`已记录约定「${title}」并同步记忆库`);
          }}
          onCreateSnapshot={async (label) => {
            if (!workspace) return;
            try {
              const snap = await api.createManualSnapshot(workspace.projectDir, label);
              await loadWorkspaceDetails(workspace.projectDir);
              showToast(`已留存手动快照：${snap.label}`);
            } catch (e) {
              showToast(String(e));
            }
          }}
          onRestoreSnapshot={handleRestoreSnapshot}
          onEnableVersionProtection={handleEnableVersionProtection}
          onSearchMemory={(q) => api.recallMemory(q)}
          onAddPlannerNote={async (category, title, content) => {
            await api.addPlannerNote(category, title, content);
            await refreshPlannerMem(false);
            showToast(`策划师已记住「${title}」`);
          }}
          onDeletePlannerNote={async (noteId) => {
            await api.deletePlannerNote(noteId);
            await refreshPlannerMem(false);
            showToast("已移除该条策划记忆");
          }}
          onRefreshMachineProfile={async () => {
            await refreshPlannerMem(true);
            showToast("已重新探测本机环境画像");
          }}
        />
      </div>

      {roleModalOpen && (
        <RoleModal
          roles={roles}
          providerStatuses={providerStatuses}
          autoSnapshotBeforeRun={autoSnapshotBeforeRun}
          showCostTip={showCostTip}
          onClose={() => setRoleModalOpen(false)}
          onSavePreferences={async (nextRoles, nextAutoSnap) => {
            await persistPrefs(nextRoles, workflowMode, theme, nextAutoSnap);
            showToast("已保存角色、模型与推理强度配置");
          }}
          onDismissCostTip={handleDismissCostTip}
          onFetchModels={(id, force) => api.fetchProviderModels(id, force)}
          onAddCustomProvider={async (provider: ProviderConfig) => {
            const updated = await api.upsertProvider(provider);
            setBootstrap(updated);
            showToast(`已添加自定义 CLI：${provider.displayName}`);
          }}
          onDeleteCustomProvider={async (id: string) => {
            const updated = await api.deleteCustomProvider(id);
            setBootstrap(updated);
            showToast(`已移除适配器：${id}`);
          }}
          onResetCircuitBreaker={async (id: string) => {
            const updated = await api.resetCircuitBreaker(id);
            setBootstrap(updated);
            showToast(`已重置 ${id} 熔断状态`);
          }}
        />
      )}

      {previewModal && workspace && (
        <PreviewModal
          mode={previewModal}
          diffInfo={diffInfo}
          diffLoading={diffLoading}
          enablingGit={enablingGit}
          docFiles={workspace.docFiles.filter((f) => !f.relPath.startsWith(".agent/"))}
          selectedDocPath={selectedDocPath}
          selectedDocContent={selectedDocContent}
          docLoading={docLoading}
          docError={docError}
          onChangeMode={async (m) => {
            setPreviewModal(m);
            if (m === "diff") {
              setDiffLoading(true);
              try {
                setDiffInfo(await api.getWorkspaceDiff(workspace.projectDir, "HEAD"));
              } finally {
                setDiffLoading(false);
              }
            } else if (!selectedDocContent && selectedDocPath) {
              await openFilePreview(selectedDocPath);
            }
          }}
          onSelectDoc={(rel) => void openFilePreview(rel)}
          onEnableVersionProtection={handleEnableVersionProtection}
          onClose={() => setPreviewModal(null)}
        />
      )}

      {toast && (
        <div className="toast" role="status">
          {toast}
        </div>
      )}
    </div>
  );
};

export default App;
