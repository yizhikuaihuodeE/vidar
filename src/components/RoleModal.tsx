import React, { useState, useEffect } from "react";
import {
  X,
  Plus,
  RotateCcw,
  Trash2,
  ShieldAlert,
  CheckCircle2,
  AlertCircle,
  RefreshCw,
  ShieldCheck,
  Eye,
  EyeOff,
} from "lucide-react";
import type {
  CliMode,
  ExperienceMode,
  ProviderConfig,
  ProviderModelOption,
  ProviderStatus,
  RoleAssignment,
  RoleSlotConfig,
  ThemeMode,
} from "../types/vidar";

interface RoleModalProps {
  roles: RoleAssignment;
  providerStatuses: ProviderStatus[];
  theme: ThemeMode;
  experienceMode: ExperienceMode;
  autoRetryTransient: boolean;
  opencodeIsolatePlugins: boolean;
  autoSnapshotBeforeRun: boolean;
  onClose: () => void;
  onSavePreferences: (params: {
    roles: RoleAssignment;
    theme: ThemeMode;
    experienceMode: ExperienceMode;
    autoRetryTransient: boolean;
    opencodeIsolatePlugins: boolean;
    autoSnapshotBeforeRun: boolean;
  }) => Promise<void>;
  onFetchModels: (providerId: string, forceRefresh?: boolean) => Promise<ProviderModelOption[]>;
  onAddCustomProvider: (provider: ProviderConfig) => Promise<void>;
  onDeleteCustomProvider: (id: string) => Promise<void>;
  onResetCircuitBreaker: (id: string) => Promise<void>;
}

const EFFORT_LABELS: Record<string, string> = {
  low: "低（省额度 / 响应快）",
  medium: "中（均衡推荐）",
  high: "高（深度推理）",
  xhigh: "超高（复杂攻坚）",
};

const CUSTOM_MODEL_SENTINEL = "__vidar_custom_model__";

export const RoleModal: React.FC<RoleModalProps> = ({
  roles,
  providerStatuses,
  theme,
  experienceMode,
  autoRetryTransient,
  opencodeIsolatePlugins,
  autoSnapshotBeforeRun,
  onClose,
  onSavePreferences,
  onFetchModels,
  onAddCustomProvider,
  onDeleteCustomProvider,
  onResetCircuitBreaker,
}) => {
  const [draft, setDraft] = useState<RoleAssignment>(roles);
  const [themeDraft, setThemeDraft] = useState<ThemeMode>(theme);
  const [expDraft, setExpDraft] = useState<ExperienceMode>(experienceMode);
  const [retryDraft, setRetryDraft] = useState<boolean>(autoRetryTransient);
  const [isolateOcDraft, setIsolateOcDraft] = useState<boolean>(opencodeIsolatePlugins);
  const [autoSnap, setAutoSnap] = useState(autoSnapshotBeforeRun);
  const [showUnavailable, setShowUnavailable] = useState(false);
  const [saving, setSaving] = useState(false);

  const [modelsCache, setModelsCache] = useState<Record<string, ProviderModelOption[]>>({});
  const [loadingMap, setLoadingMap] = useState<Record<string, boolean>>({});
  const [customModelMode, setCustomModelMode] = useState<Record<string, boolean>>({});

  const [showCustomForm, setShowCustomForm] = useState(false);
  const [customId, setCustomId] = useState("");
  const [customName, setCustomName] = useState("");
  const [customCmd, setCustomCmd] = useState("");
  const [customMode, setCustomMode] = useState<CliMode>("stdin");
  const [customPromptFlag, setCustomPromptFlag] = useState("");
  const [formErr, setFormErr] = useState<string | null>(null);

  const loadModelsFor = async (providerId: string, forceRefresh = false) => {
    setLoadingMap((prev) => ({ ...prev, [providerId]: true }));
    try {
      const list = await onFetchModels(providerId, forceRefresh);
      setModelsCache((prev) => ({ ...prev, [providerId]: list }));
    } catch {
      // 探测失败保留手动输入能力，绝不阻塞弹窗
    } finally {
      setLoadingMap((prev) => ({ ...prev, [providerId]: false }));
    }
  };

  useEffect(() => {
    const uniqueIds = Array.from(
      new Set([roles.planner.providerId, roles.builder.providerId, roles.reviewer.providerId])
    );
    uniqueIds.forEach((id) => {
      const st = providerStatuses.find((p) => p.id === id);
      if (st?.available && st.supportsModel) {
        void loadModelsFor(id, false);
      }
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const updateSlot = (key: keyof RoleAssignment, patch: Partial<RoleSlotConfig>) => {
    setDraft((prev) => ({
      ...prev,
      [key]: { ...prev[key], ...patch },
    }));
  };

  const handleSave = async () => {
    setSaving(true);
    try {
      await onSavePreferences({
        roles: draft,
        theme: themeDraft,
        experienceMode: expDraft,
        autoRetryTransient: retryDraft,
        opencodeIsolatePlugins: isolateOcDraft,
        autoSnapshotBeforeRun: autoSnap,
      });
      onClose();
    } finally {
      setSaving(false);
    }
  };

  const handleCreateCustom = async (ev: React.FormEvent) => {
    ev.preventDefault();
    setFormErr(null);
    const id = customId.trim().toLowerCase().replace(/[^a-z0-9-_]/g, "");
    const parts = customCmd
      .trim()
      .split(/\s+/)
      .filter(Boolean);
    if (!id || parts.length === 0) {
      setFormErr("请填写合法的英文 ID 与启动命令（如 my-cli --headless）。");
      return;
    }
    try {
      await onAddCustomProvider({
        id,
        displayName: customName.trim() || id,
        description: "用户自定义本地无头 CLI Agent",
        command: parts,
        mode: customMode,
        promptFlag: customMode === "arg" && customPromptFlag.trim() ? customPromptFlag.trim() : null,
        stdinPromptFlag:
          customMode === "stdin_with_arg" && customPromptFlag.trim()
            ? customPromptFlag.trim()
            : null,
        stdinPromptText: customMode === "stdin_with_arg" ? "请按标准输入中的任务包执行。" : "",
        modelFlag: "--model",
        effortFlag: null,
        effortStyle: "none",
        supportedEfforts: [],
        roleArgs: { plan: [], implement: [], review: [] },
        maxConcurrency: 1,
        cooldownSec: 3,
        timeoutSec: 0,
        enabled: true,
        builtin: false,
      });
      setCustomId("");
      setCustomName("");
      setCustomCmd("");
      setCustomPromptFlag("");
      setShowCustomForm(false);
    } catch (e) {
      setFormErr(String(e));
    }
  };

  const visibleStatuses = showUnavailable
    ? providerStatuses
    : providerStatuses.filter(
        (p) =>
          p.available ||
          !p.builtin ||
          p.id === draft.planner.providerId ||
          p.id === draft.builder.providerId ||
          p.id === draft.reviewer.providerId
      );

  const hiddenCount = providerStatuses.length - visibleStatuses.length;

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-dialog"
        style={{ maxWidth: 820 }}
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-modal="true"
        aria-label="角色分工、模型与工作台设置"
      >
        <div className="paper-card-header">
          <div>
            <h2 className="paper-card-title">角色分工、模型与工作台偏好</h2>
            <div className="muted-text" style={{ fontSize: 12 }}>
              纯本地拉起你本机的官方 CLI，不接触任何 API Key 或 OAuth 凭证，不修改项目根目录 .gitignore。
            </div>
          </div>
          <button
            type="button"
            className="btn btn-ghost btn-icon"
            onClick={onClose}
            aria-label="关闭弹窗"
          >
            <X size={16} />
          </button>
        </div>

        <div className="paper-card-body" style={{ display: "flex", flexDirection: "column", gap: 16 }}>
          {/* 本地合规安全声明条 */}
          <div className="asset-item" style={{ background: "var(--ok-bg)", borderColor: "var(--ok-border)" }}>
            <div className="row-gap" style={{ color: "var(--ok-fg)", fontSize: 12.5, fontWeight: 600 }}>
              <ShieldCheck size={15} />
              本地 BYO-CLI 零凭证安全承诺：不索取 API Key · 不搭中转代理 · 只读采集会话 · 命中风控立即熔断
            </div>
          </div>

          {/* 1. 三角色配置卡片 */}
          <div
            style={{
              display: "grid",
              gridTemplateColumns: "repeat(auto-fit, minmax(225px, 1fr))",
              gap: 12,
            }}
          >
            {(
              [
                {
                  key: "planner" as const,
                  label: "计划（策划师 · Planner）",
                  desc: "架构设计、任务拆解与方案多轮讨论",
                },
                {
                  key: "builder" as const,
                  label: "执行（执行人 · Builder）",
                  desc: "在项目目录内透明落地代码或文档修改",
                },
                {
                  key: "reviewer" as const,
                  label: "检查（检查者 · Reviewer）",
                  desc: "只读审阅改动 Diff，输出分级审查意见",
                },
              ] as const
            ).map((roleMeta) => {
              const slot = draft[roleMeta.key];
              const pStatus = providerStatuses.find((p) => p.id === slot.providerId);
              const modelList = modelsCache[slot.providerId] ?? [];
              const isLoading = !!loadingMap[slot.providerId];
              const efforts = pStatus?.supportedEfforts ?? [];

              const modelInList =
                slot.model === "" || modelList.some((opt) => opt.id === slot.model);
              const isManualInput = !!customModelMode[roleMeta.key] || !modelInList;
              const selectValue = isManualInput ? CUSTOM_MODEL_SENTINEL : slot.model;

              return (
                <div key={roleMeta.key} className="asset-item" style={{ gap: 8 }}>
                  <div>
                    <div style={{ fontSize: 13, fontWeight: 600, color: "var(--ink-primary)" }}>
                      {roleMeta.label}
                    </div>
                    <div className="muted-text" style={{ fontSize: 11.5 }}>
                      {roleMeta.desc}
                    </div>
                  </div>

                  <div>
                    <label
                      htmlFor={`role-${roleMeta.key}`}
                      className="muted-text"
                      style={{ fontSize: 11, display: "block", marginBottom: 3 }}
                    >
                      调用 CLI
                    </label>
                    <select
                      id={`role-${roleMeta.key}`}
                      className="field-input"
                      style={{ padding: "6px 8px", fontSize: 12.5 }}
                      value={slot.providerId}
                      onChange={(e) => {
                        const nextId = e.target.value;
                        updateSlot(roleMeta.key, { providerId: nextId, model: "", effort: "" });
                        setCustomModelMode((prev) => ({ ...prev, [roleMeta.key]: false }));
                        const st = providerStatuses.find((p) => p.id === nextId);
                        if (st?.available && st.supportsModel && !modelsCache[nextId]) {
                          void loadModelsFor(nextId, false);
                        }
                      }}
                    >
                      {visibleStatuses.map((p) => (
                        <option key={p.id} value={p.id}>
                          {p.displayName} {p.available ? "（已就绪）" : "（未安装）"}
                        </option>
                      ))}
                    </select>
                  </div>

                  {pStatus?.supportsModel && (
                    <div>
                      <div className="row-between" style={{ marginBottom: 3 }}>
                        <label
                          htmlFor={`model-${roleMeta.key}`}
                          className="muted-text"
                          style={{ fontSize: 11 }}
                        >
                          指定模型
                        </label>
                        {pStatus.available && (
                          <button
                            type="button"
                            className="btn btn-ghost"
                            style={{ height: 20, padding: "0 4px", fontSize: 11 }}
                            disabled={isLoading}
                            onClick={() => void loadModelsFor(slot.providerId, true)}
                          >
                            <RefreshCw size={10} />
                            {isLoading ? "探测中…" : "刷新模型"}
                          </button>
                        )}
                      </div>

                      <select
                        id={`model-${roleMeta.key}`}
                        className="field-input"
                        style={{ padding: "6px 8px", fontSize: 12 }}
                        value={selectValue}
                        onChange={(e) => {
                          const val = e.target.value;
                          if (val === CUSTOM_MODEL_SENTINEL) {
                            setCustomModelMode((prev) => ({ ...prev, [roleMeta.key]: true }));
                          } else {
                            setCustomModelMode((prev) => ({ ...prev, [roleMeta.key]: false }));
                            updateSlot(roleMeta.key, { model: val });
                          }
                        }}
                      >
                        <option value="">
                          {isLoading ? "跟随默认（后台加载列表中…）" : "跟随 CLI 默认模型"}
                        </option>
                        {modelList.map((opt) => (
                          <option key={opt.id} value={opt.id}>
                            {opt.label}
                          </option>
                        ))}
                        <option value={CUSTOM_MODEL_SENTINEL}>手动输入自定义模型 ID…</option>
                      </select>

                      {isManualInput && (
                        <input
                          className="field-input mono-text"
                          style={{ padding: "6px 8px", fontSize: 11.5, marginTop: 6 }}
                          placeholder="输入模型 ID（如 gemini-4-neon-high）"
                          value={slot.model}
                          onChange={(e) => updateSlot(roleMeta.key, { model: e.target.value })}
                        />
                      )}
                    </div>
                  )}

                  {/* 仅对支持独立推理强度参数的 CLI 显示，agy 等模型名内置强度的 CLI 自动隐藏 */}
                  {efforts.length > 0 ? (
                    <div>
                      <label
                        htmlFor={`effort-${roleMeta.key}`}
                        className="muted-text"
                        style={{ fontSize: 11, display: "block", marginBottom: 3 }}
                      >
                        推理强度
                      </label>
                      <select
                        id={`effort-${roleMeta.key}`}
                        className="field-input"
                        style={{ padding: "6px 8px", fontSize: 12 }}
                        value={slot.effort}
                        onChange={(e) => updateSlot(roleMeta.key, { effort: e.target.value })}
                      >
                        <option value="">默认（跟随模型）</option>
                        {efforts.map((ef) => (
                          <option key={ef} value={ef}>
                            {EFFORT_LABELS[ef] ?? ef}
                          </option>
                        ))}
                      </select>
                    </div>
                  ) : (
                    <div className="muted-text" style={{ fontSize: 11 }}>
                      {slot.providerId === "agy"
                        ? "说明：agy 模型 ID 已自带思考强度（如 -high/-xhigh），无需重复选档。"
                        : "该 CLI 暂无需单独配置推理强度。"}
                    </div>
                  )}
                </div>
              );
            })}
          </div>

          {/* 2. 体验模式、主题与断流保护设置 */}
          <div
            style={{
              display: "grid",
              gridTemplateColumns: "repeat(auto-fit, minmax(240px, 1fr))",
              gap: 10,
            }}
          >
            <div className="asset-item" style={{ gap: 6 }}>
              <div style={{ fontSize: 12.5, fontWeight: 600 }}>界面主题（持久记忆）</div>
              <div className="segmented" style={{ alignSelf: "flex-start" }}>
                {(
                  [
                    { id: "system", label: "跟随系统" },
                    { id: "light", label: "暖纸浅色" },
                    { id: "dark", label: "深邃暗色" },
                  ] as const
                ).map((item) => (
                  <button
                    key={item.id}
                    type="button"
                    className={themeDraft === item.id ? "active" : ""}
                    onClick={() => setThemeDraft(item.id)}
                  >
                    {item.label}
                  </button>
                ))}
              </div>
            </div>

            <div className="asset-item" style={{ gap: 6 }}>
              <div style={{ fontSize: 12.5, fontWeight: 600 }}>沟通表达风格</div>
              <div className="segmented" style={{ alignSelf: "flex-start" }}>
                <button
                  type="button"
                  className={expDraft === "developer" ? "active" : ""}
                  onClick={() => setExpDraft("developer")}
                >
                  开发者模式
                </button>
                <button
                  type="button"
                  className={expDraft === "guided" ? "active" : ""}
                  onClick={() => setExpDraft("guided")}
                >
                  省心白话模式
                </button>
              </div>
              <div className="muted-text" style={{ fontSize: 11 }}>
                {expDraft === "developer"
                  ? "直接输出技术方案、可编辑 TASK.md、默认展开实时流。"
                  : "突出通俗预期效果、策划建议与使用步骤，减少底层术语。"}
              </div>
            </div>
          </div>

          <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
            <label className="asset-item row-between" style={{ cursor: "pointer", flexDirection: "row" }}>
              <div>
                <div style={{ fontSize: 12.5, fontWeight: 600 }}>
                  OpenCode 纯净沙箱隔离模式（强烈推荐 · 默认开启）
                </div>
                <div className="muted-text" style={{ fontSize: 11.5 }}>
                  使用 --standalone 与独立空插件配置目录启动 OpenCode：100% 屏蔽你桌面端的计划锁/护盾插件与重型 MCP，且点击急停可瞬间彻底终止后台进程。
                </div>
              </div>
              <input
                type="checkbox"
                checked={isolateOcDraft}
                onChange={(e) => setIsolateOcDraft(e.target.checked)}
                style={{ width: 16, height: 16, accentColor: "var(--accent)", flexShrink: 0 }}
              />
            </label>

            <label className="asset-item row-between" style={{ cursor: "pointer", flexDirection: "row" }}>
              <div>
                <div style={{ fontSize: 12.5, fontWeight: 600 }}>
                  瞬时网络断流温和重试（如 OpenCode 的 No response.create frame）
                </div>
                <div className="muted-text" style={{ fontSize: 11.5 }}>
                  关闭时仅提示「一键断点续跑」；开启后仅针对网络断流退避重试最多 2 次，遇到 403/429/ToS 风控词绝不重试。
                </div>
              </div>
              <input
                type="checkbox"
                checked={retryDraft}
                onChange={(e) => setRetryDraft(e.target.checked)}
                style={{ width: 16, height: 16, accentColor: "var(--accent)", flexShrink: 0 }}
              />
            </label>

            <label className="asset-item row-between" style={{ cursor: "pointer", flexDirection: "row" }}>
              <div>
                <div style={{ fontSize: 12.5, fontWeight: 600 }}>每次执行改动前自动留存快照</div>
                <div className="muted-text" style={{ fontSize: 11.5 }}>
                  默认关闭以避免冗余快照，你随时可在顶部工具栏手动留快照。
                </div>
              </div>
              <input
                type="checkbox"
                checked={autoSnap}
                onChange={(e) => setAutoSnap(e.target.checked)}
                style={{ width: 16, height: 16, accentColor: "var(--accent)", flexShrink: 0 }}
              />
            </label>
          </div>

          {/* 3. 本机已探测 CLI 清单 */}
          <div>
            <div className="row-between" style={{ marginBottom: 8 }}>
              <span className="section-label">本机官方 CLI 状态与熔断器</span>
              <div className="row-gap">
                {hiddenCount > 0 && (
                  <button
                    type="button"
                    className="btn btn-ghost btn-sm"
                    onClick={() => setShowUnavailable((v) => !v)}
                  >
                    {showUnavailable ? <EyeOff size={12} /> : <Eye size={12} />}
                    {showUnavailable ? "隐藏未安装 CLI" : `展开未安装 (${hiddenCount})`}
                  </button>
                )}
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => setShowCustomForm((v) => !v)}
                >
                  <Plus size={13} />
                  添加自定义 CLI
                </button>
              </div>
            </div>

            {showCustomForm && (
              <form
                onSubmit={handleCreateCustom}
                className="asset-item"
                style={{ marginBottom: 10, gap: 8 }}
              >
                <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
                  <input
                    className="field-input"
                    placeholder="唯一 ID（如 aider）"
                    value={customId}
                    onChange={(e) => setCustomId(e.target.value)}
                  />
                  <input
                    className="field-input"
                    placeholder="显示名称（如 Aider CLI）"
                    value={customName}
                    onChange={(e) => setCustomName(e.target.value)}
                  />
                </div>
                <input
                  className="field-input mono-text"
                  placeholder="启动命令（如 aider --yes --message-file）"
                  value={customCmd}
                  onChange={(e) => setCustomCmd(e.target.value)}
                />
                <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
                  <select
                    className="field-input"
                    value={customMode}
                    onChange={(e) => setCustomMode(e.target.value as CliMode)}
                  >
                    <option value="stdin">标准输入传入 Prompt (stdin)</option>
                    <option value="arg">命令行参数传入 Prompt (arg)</option>
                    <option value="stdin_with_arg">stdin + 引导参数 (stdin_with_arg)</option>
                  </select>
                  <input
                    className="field-input mono-text"
                    placeholder="Prompt 标志（可选，如 -p）"
                    value={customPromptFlag}
                    onChange={(e) => setCustomPromptFlag(e.target.value)}
                  />
                </div>
                {formErr && <div className="alert-banner">{formErr}</div>}
                <div className="row-end">
                  <button
                    type="button"
                    className="btn btn-ghost btn-sm"
                    onClick={() => setShowCustomForm(false)}
                  >
                    取消
                  </button>
                  <button type="submit" className="btn btn-primary btn-sm">
                    保存适配器
                  </button>
                </div>
              </form>
            )}

            <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
              {visibleStatuses.map((p) => (
                <div key={p.id} className="asset-item">
                  <div className="row-between">
                    <div className="row-gap" style={{ minWidth: 0 }}>
                      {p.circuitBreakerTripped ? (
                        <ShieldAlert size={14} style={{ color: "var(--danger-fg)", flexShrink: 0 }} />
                      ) : p.available ? (
                        <CheckCircle2 size={14} style={{ color: "var(--ok-fg)", flexShrink: 0 }} />
                      ) : (
                        <AlertCircle size={14} style={{ color: "var(--ink-muted)", flexShrink: 0 }} />
                      )}
                      <strong style={{ fontSize: 13 }}>{p.displayName}</strong>
                      <span className="mono-text muted-text" style={{ fontSize: 11.5 }}>
                        {p.command.join(" ")}
                      </span>
                    </div>
                    <div className="row-gap">
                      {p.circuitBreakerTripped && (
                        <button
                          type="button"
                          className="btn btn-danger btn-sm"
                          onClick={() => void onResetCircuitBreaker(p.id)}
                        >
                          <RotateCcw size={12} />
                          手动解除熔断
                        </button>
                      )}
                      {!p.builtin && (
                        <button
                          type="button"
                          className="btn btn-ghost btn-sm"
                          onClick={() => void onDeleteCustomProvider(p.id)}
                          aria-label={`删除 ${p.displayName}`}
                        >
                          <Trash2 size={12} />
                        </button>
                      )}
                    </div>
                  </div>
                  {p.circuitBreakerTripped && p.circuitBreakerReason && (
                    <div className="alert-banner" style={{ fontSize: 12 }}>
                      {p.circuitBreakerReason}
                    </div>
                  )}
                </div>
              ))}
            </div>
          </div>

          <div className="row-end" style={{ paddingTop: 4 }}>
            <button type="button" className="btn btn-ghost" onClick={onClose}>
              取消
            </button>
            <button
              type="button"
              className="btn btn-primary"
              disabled={saving}
              onClick={handleSave}
            >
              {saving ? "保存中…" : "保存配置"}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
