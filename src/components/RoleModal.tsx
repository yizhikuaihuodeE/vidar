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
  Lightbulb,
} from "lucide-react";
import type {
  CliMode,
  ProviderConfig,
  ProviderModelOption,
  ProviderStatus,
  RoleAssignment,
  RoleSlotConfig,
} from "../types/vidar";

interface RoleModalProps {
  roles: RoleAssignment;
  providerStatuses: ProviderStatus[];
  autoSnapshotBeforeRun: boolean;
  showCostTip: boolean;
  onClose: () => void;
  onSavePreferences: (roles: RoleAssignment, autoSnapshotBeforeRun: boolean) => Promise<void>;
  onDismissCostTip: () => Promise<void>;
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
  max: "极限（Max）",
};

const CUSTOM_MODEL_SENTINEL = "__vidar_custom_model__";

export const RoleModal: React.FC<RoleModalProps> = ({
  roles,
  providerStatuses,
  autoSnapshotBeforeRun,
  showCostTip,
  onClose,
  onSavePreferences,
  onDismissCostTip,
  onFetchModels,
  onAddCustomProvider,
  onDeleteCustomProvider,
  onResetCircuitBreaker,
}) => {
  const [draft, setDraft] = useState<RoleAssignment>(roles);
  const [autoSnap, setAutoSnap] = useState(autoSnapshotBeforeRun);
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
      // 探测超时或失败时保留手动输入能力，绝不卡死弹窗
    } finally {
      setLoadingMap((prev) => ({ ...prev, [providerId]: false }));
    }
  };

  // 打开弹窗后在后台异步并发拉取（已使用异步 tokio + 缓存，绝不阻塞 UI 线程）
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
      await onSavePreferences(draft, autoSnap);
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

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-dialog"
        style={{ maxWidth: 780 }}
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-modal="true"
        aria-label="角色分工、模型与推理强度设置"
      >
        <div className="paper-card-header">
          <div>
            <h2 className="paper-card-title">角色分工、模型与推理强度 · BYO-CLI</h2>
            <div className="muted-text">
              为策划师、执行人与检查者自由指定本机 CLI、具体模型与推理档位；默认不限执行时长。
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
          {showCostTip && (
            <div className="tip-banner">
              <div className="row-between" style={{ alignItems: "flex-start" }}>
                <div className="row-gap" style={{ alignItems: "flex-start", flex: 1 }}>
                  <Lightbulb size={15} style={{ color: "var(--warn-fg)", marginTop: 2, flexShrink: 0 }} />
                  <div style={{ fontSize: 12.5, lineHeight: 1.55 }}>
                    <strong>按成本搭配角色更划算：</strong>
                    策划师与检查者调用频次低但决定方向，建议选<strong>旗舰模型 + 高/超高推理强度</strong>；
                    执行人负责高频改代码与写文档，优先选<strong>高性价比快模型 + 中/低推理强度</strong>。
                  </div>
                </div>
                <button type="button" className="btn btn-ghost btn-sm" onClick={onDismissCostTip}>
                  不再提示
                </button>
              </div>
            </div>
          )}

          {/* 三角色配置卡片（使用原生稳定 select，彻底规避 WebView2 datalist 卡死） */}
          <div
            style={{
              display: "grid",
              gridTemplateColumns: "repeat(auto-fit, minmax(220px, 1fr))",
              gap: 12,
            }}
          >
            {(
              [
                {
                  key: "planner" as const,
                  label: "策划师（Planner）",
                  desc: "拥有独立记忆与本机画像，反馈预期效果与建议",
                },
                {
                  key: "builder" as const,
                  label: "执行人（Builder）",
                  desc: "在项目目录内落地代码或文档修改",
                },
                {
                  key: "reviewer" as const,
                  label: "检查者（Reviewer）",
                  desc: "只读审阅改动，输出分级审查卡",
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

                  {/* 1. 选择 CLI */}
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
                      {providerStatuses.map((p) => (
                        <option key={p.id} value={p.id}>
                          {p.displayName} {p.available ? "（已就绪）" : "（未安装）"}
                        </option>
                      ))}
                    </select>
                  </div>

                  {/* 2. 稳健原生下拉模型选择器 + 可选手动输入 */}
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
                            title="异步重新探测本机可用模型"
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
                          placeholder="输入模型名（如 opencode-go/deepseek-v4.1-flash）"
                          value={slot.model}
                          onChange={(e) => updateSlot(roleMeta.key, { model: e.target.value })}
                        />
                      )}
                    </div>
                  )}

                  {/* 3. 推理强度 */}
                  {efforts.length > 0 && (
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
                        style={{ padding: "6px 8px", fontSize: 12.5 }}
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
                  )}
                </div>
              );
            })}
          </div>

          <label
            className="asset-item"
            style={{
              flexDirection: "row",
              alignItems: "center",
              justifyContent: "space-between",
              cursor: "pointer",
            }}
          >
            <div>
              <div style={{ fontSize: 13, fontWeight: 600 }}>执行前自动留存快照</div>
              <div className="muted-text" style={{ fontSize: 12 }}>
                默认关闭，避免产生冗余快照；建议仅在大改前于右侧「快照」页按需留底。
              </div>
            </div>
            <input
              type="checkbox"
              checked={autoSnap}
              onChange={(e) => setAutoSnap(e.target.checked)}
              style={{ width: 16, height: 16, accentColor: "var(--accent)" }}
            />
          </label>

          {/* 本机 CLI 探测列表 */}
          <div>
            <div className="row-between" style={{ marginBottom: 8 }}>
              <span style={{ fontSize: 13, fontWeight: 600 }}>本机官方 CLI 探测与熔断状态</span>
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => setShowCustomForm((v) => !v)}
              >
                <Plus size={13} />
                添加自定义 CLI
              </button>
            </div>

            {showCustomForm && (
              <form
                onSubmit={handleCreateCustom}
                className="asset-item"
                style={{ marginBottom: 12, background: "var(--bg-subtle)" }}
              >
                <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
                  <input
                    className="field-input"
                    placeholder="英文 ID（如 aider）"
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
                  placeholder="启动命令与固定参数（如 aider --yes）"
                  value={customCmd}
                  onChange={(e) => setCustomCmd(e.target.value)}
                />
                <div className="row-gap">
                  <select
                    className="field-input"
                    style={{ width: "auto" }}
                    value={customMode}
                    onChange={(e) => setCustomMode(e.target.value as CliMode)}
                  >
                    <option value="stdin">标准输入（stdin）传入</option>
                    <option value="arg">命令行参数（arg）传入</option>
                    <option value="stdin_with_arg">stdin + 触发标志（如 -p）</option>
                  </select>
                  {customMode !== "stdin" && (
                    <input
                      className="field-input mono-text"
                      style={{ width: 150 }}
                      placeholder="标志（如 -p）"
                      value={customPromptFlag}
                      onChange={(e) => setCustomPromptFlag(e.target.value)}
                    />
                  )}
                  <button type="submit" className="btn btn-primary btn-sm">
                    保存适配器
                  </button>
                </div>
                {formErr && (
                  <div style={{ color: "var(--danger-fg)", fontSize: 12 }}>{formErr}</div>
                )}
              </form>
            )}

            <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
              {providerStatuses.map((p) => (
                <div key={p.id} className="asset-item">
                  <div className="row-between">
                    <div className="row-gap">
                      <span style={{ fontWeight: 600, fontSize: 13 }}>{p.displayName}</span>
                      <span className="mono-text muted-text">{p.id}</span>
                      {p.circuitBreakerTripped ? (
                        <span className="badge badge-danger">
                          <ShieldAlert size={11} />
                          风控熔断中
                        </span>
                      ) : p.available ? (
                        <span className="badge badge-ok">
                          <CheckCircle2 size={11} />
                          已检测到
                        </span>
                      ) : (
                        <span className="badge badge-warn">
                          <AlertCircle size={11} />
                          未安装
                        </span>
                      )}
                    </div>

                    <div className="row-gap">
                      {p.circuitBreakerTripped && (
                        <button
                          type="button"
                          className="btn btn-sm"
                          onClick={() => onResetCircuitBreaker(p.id)}
                        >
                          <RotateCcw size={12} />
                          重置熔断
                        </button>
                      )}
                      {!p.builtin && (
                        <button
                          type="button"
                          className="btn btn-ghost btn-sm"
                          onClick={() => onDeleteCustomProvider(p.id)}
                        >
                          <Trash2 size={13} />
                        </button>
                      )}
                    </div>
                  </div>
                  <div className="muted-text" style={{ fontSize: 12 }}>
                    {p.description}
                  </div>
                  {p.resolvedPath && (
                    <div className="mono-text muted-text truncate" title={p.resolvedPath}>
                      路径：{p.resolvedPath}
                    </div>
                  )}
                  {p.circuitBreakerTripped && p.circuitBreakerReason && (
                    <div className="alert-banner" style={{ marginTop: 4, padding: "8px 10px" }}>
                      {p.circuitBreakerReason}
                    </div>
                  )}
                </div>
              ))}
            </div>
          </div>

          <div className="row-between" style={{ paddingTop: 6, borderTop: "1px solid var(--border)" }}>
            <span className="muted-text" style={{ fontSize: 12 }}>
              单 Provider 串行保护，蜂群模式优先分散至多个已就绪 CLI 并发冲锋。
            </span>
            <div className="row-gap">
              <button type="button" className="btn" onClick={onClose}>
                取消
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={handleSave}
                disabled={saving}
              >
                {saving ? "保存中…" : "保存配置"}
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};
