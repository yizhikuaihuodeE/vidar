import React, { useEffect, useState } from "react";
import {
  Brain,
  Database,
  RefreshCw,
  Save,
  Search,
  Sparkles,
  X,
  FileText,
  Layers,
} from "lucide-react";
import type { CrossAgentMemoryHit, MemoryHubState, ProviderStatus } from "../types/vidar";
import { MarkdownBlock } from "./MarkdownBlock";

interface MemoryHubModalProps {
  projectDir: string | null;
  memoryHub: MemoryHubState | null;
  providerStatuses: ProviderStatus[];
  onClose: () => void;
  onSyncAll: () => Promise<void>;
  onSearch: (query: string, source: string) => Promise<CrossAgentMemoryHit[]>;
  onSaveUserProfile: (content: string) => Promise<void>;
  onSaveProjectMemory: (content: string) => Promise<void>;
  onCompact: (useLlm: boolean, providerId?: string) => Promise<void>;
}

type HubTab = "search" | "profile" | "project";

export const MemoryHubModal: React.FC<MemoryHubModalProps> = ({
  projectDir,
  memoryHub,
  providerStatuses,
  onClose,
  onSyncAll,
  onSearch,
  onSaveUserProfile,
  onSaveProjectMemory,
  onCompact,
}) => {
  const [tab, setTab] = useState<HubTab>("search");
  const [syncing, setSyncing] = useState(false);
  const [compacting, setCompacting] = useState(false);
  const [compactProvider, setCompactProvider] = useState<string>(
    providerStatuses.find((p) => p.available)?.id ?? "agy"
  );

  const [query, setQuery] = useState("");
  const [sourceFilter, setSourceFilter] = useState("all");
  const [hits, setHits] = useState<CrossAgentMemoryHit[]>([]);
  const [searching, setSearching] = useState(false);

  const [profileDraft, setProfileDraft] = useState(memoryHub?.userProfileMd ?? "");
  const [projectDraft, setProjectDraft] = useState(memoryHub?.projectMemoryMd ?? "");
  const [editPreviewMode, setEditPreviewMode] = useState<"edit" | "preview">("edit");
  const [savingDoc, setSavingDoc] = useState(false);

  useEffect(() => {
    setProfileDraft(memoryHub?.userProfileMd ?? "");
    setProjectDraft(memoryHub?.projectMemoryMd ?? "");
  }, [memoryHub?.userProfileMd, memoryHub?.projectMemoryMd]);

  const handleSync = async () => {
    setSyncing(true);
    try {
      await onSyncAll();
    } finally {
      setSyncing(false);
    }
  };

  const handleRunSearch = async (ev?: React.FormEvent) => {
    if (ev) ev.preventDefault();
    if (!query.trim()) {
      setHits([]);
      return;
    }
    setSearching(true);
    try {
      setHits(await onSearch(query, sourceFilter));
    } finally {
      setSearching(false);
    }
  };

  const handleRunCompact = async (useLlm: boolean) => {
    setCompacting(true);
    try {
      await onCompact(useLlm, compactProvider);
    } finally {
      setCompacting(false);
    }
  };

  const handleSaveActiveDoc = async () => {
    setSavingDoc(true);
    try {
      if (tab === "profile") {
        await onSaveUserProfile(profileDraft);
      } else if (tab === "project" && projectDir) {
        await onSaveProjectMemory(projectDraft);
      }
    } finally {
      setSavingDoc(false);
    }
  };

  const readyProviders = providerStatuses.filter((p) => p.available);

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-dialog modal-xl"
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-modal="true"
        aria-label="跨 Agent 记忆与历史压缩中心"
      >
        <div className="paper-card-header">
          <div>
            <h2 className="paper-card-title row-gap">
              <Brain size={16} style={{ color: "var(--accent)" }} />
              跨 Agent 记忆与历史压缩中心（Palimpsest + Hermes）
            </h2>
            <div className="muted-text" style={{ fontSize: 12 }}>
              只读增量扫描本机 Antigravity / OpenCode / Claude Code / Codex / Vidar 会话，CJK Bigram FTS5 毫秒检索，零凭证接触。
            </div>
          </div>
          <div className="row-gap">
            <button
              type="button"
              className="btn btn-sm"
              disabled={syncing}
              onClick={handleSync}
            >
              <RefreshCw size={12} />
              {syncing ? "扫描同步中…" : "一键同步全部 Agent"}
            </button>
            <button type="button" className="btn btn-ghost btn-icon" onClick={onClose} aria-label="关闭">
              <X size={16} />
            </button>
          </div>
        </div>

        <div className="paper-card-body" style={{ display: "flex", flexDirection: "column", gap: 14 }}>
          {/* 各 Agent 只读采集覆盖卡片 */}
          <div className="hub-stats-grid">
            {(memoryHub?.stats ?? []).map((st) => (
              <div key={st.source} className="hub-stat-card">
                <div className="row-between">
                  <span style={{ fontSize: 12, fontWeight: 600 }}>{st.label}</span>
                  <span className="badge">{st.sessionsCount} 会话</span>
                </div>
                <div style={{ fontSize: 18, fontWeight: 700, marginTop: 4 }}>
                  {st.messagesCount}
                  <span className="muted-text" style={{ fontSize: 11, fontWeight: 400, marginLeft: 4 }}>
                    条纯净记录
                  </span>
                </div>
              </div>
            ))}
          </div>

          {/* 顶部页签与一键历史压缩条 */}
          <div className="row-between" style={{ flexWrap: "wrap", gap: 10 }}>
            <div className="segmented">
              <button
                type="button"
                className={tab === "search" ? "active" : ""}
                onClick={() => setTab("search")}
              >
                <Search size={12} />
                全端检索与摘要 (L0/L1)
              </button>
              <button
                type="button"
                className={tab === "profile" ? "active" : ""}
                onClick={() => setTab("profile")}
              >
                <FileText size={12} />
                个人画像 USER_PROFILE
              </button>
              <button
                type="button"
                className={tab === "project" ? "active" : ""}
                onClick={() => setTab("project")}
              >
                <Layers size={12} />
                项目记忆 PROJECT_MEMORY
              </button>
            </div>

            <div className="row-gap" style={{ flexWrap: "wrap" }}>
              <button
                type="button"
                className="btn btn-sm"
                disabled={compacting}
                onClick={() => void handleRunCompact(false)}
                title="不调用任何大模型，零 Token 生成确定性事实摘要"
              >
                <Database size={12} />
                零 Token 确定性压缩
              </button>
              {readyProviders.length > 0 && (
                <div className="row-gap">
                  <select
                    className="field-input"
                    style={{ width: "auto", padding: "4px 8px", fontSize: 12 }}
                    value={compactProvider}
                    onChange={(e) => setCompactProvider(e.target.value)}
                    aria-label="选择用于蒸馏压缩的 CLI"
                  >
                    {readyProviders.map((p) => (
                      <option key={p.id} value={p.id}>
                        {p.displayName}
                      </option>
                    ))}
                  </select>
                  <button
                    type="button"
                    className="btn btn-accent btn-sm"
                    disabled={compacting}
                    onClick={() => void handleRunCompact(true)}
                  >
                    <Sparkles size={12} />
                    {compacting ? "脱敏蒸馏中…" : "LLM 蒸馏压缩记忆"}
                  </button>
                </div>
              )}
            </div>
          </div>

          {tab === "search" && (
            <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
              <form className="row-gap" onSubmit={handleRunSearch}>
                <select
                  className="field-input"
                  style={{ width: 150, padding: "7px 8px", fontSize: 12.5 }}
                  value={sourceFilter}
                  onChange={(e) => setSourceFilter(e.target.value)}
                >
                  <option value="all">全部 Agent 来源</option>
                  <option value="antigravity">Antigravity</option>
                  <option value="opencode">OpenCode</option>
                  <option value="claude_code">Claude Code</option>
                  <option value="codex">Codex CLI</option>
                  <option value="vidar">Vidar 本地会话</option>
                </select>
                <input
                  className="field-input"
                  style={{ flex: 1 }}
                  placeholder="毫秒级中英混合检索（例如：暗色模式、agy models、断流、路径校验…）"
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                />
                <button type="submit" className="btn btn-primary" disabled={searching}>
                  <Search size={13} />
                  {searching ? "检索中…" : "检索"}
                </button>
              </form>

              {hits.length > 0 && (
                <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                  <div className="muted-text" style={{ fontSize: 12 }}>
                    命中 {hits.length} 条跨端历史原话（自动剔除系统注入与工具噪音）：
                  </div>
                  {hits.map((h) => (
                    <div key={h.id} className="asset-item" style={{ gap: 6 }}>
                      <div className="row-between">
                        <div className="row-gap">
                          <span className="badge badge-accent">{h.source}</span>
                          <span className="badge">{h.role === "user" ? "真人原话" : "Agent 结论"}</span>
                          <span className="mono-text muted-text" style={{ fontSize: 11.5 }}>
                            {h.projectName}
                          </span>
                        </div>
                        <span className="muted-text" style={{ fontSize: 11 }}>{h.timestamp}</span>
                      </div>
                      <MarkdownBlock content={h.content} />
                    </div>
                  ))}
                </div>
              )}

              <div>
                <div className="section-label" style={{ marginBottom: 8 }}>
                  L1 确定性时间线摘要（零幻觉 · 零 Token · 最近同步：{memoryHub?.lastSyncedAt || "未同步"}）
                </div>
                {(memoryHub?.digests ?? []).length === 0 ? (
                  <div className="asset-item muted-text" style={{ textAlign: "center", padding: 20 }}>
                    暂无已采集的跨端对话记录。点击右上角「一键同步全部 Agent」即可只读建立本地 CJK FTS5 索引。
                  </div>
                ) : (
                  <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(280px, 1fr))", gap: 10 }}>
                    {(memoryHub?.digests ?? []).map((d) => (
                      <div key={d.bucket} className="asset-item" style={{ gap: 6 }}>
                        <div className="row-between">
                          <strong style={{ fontSize: 12.5 }}>{d.bucket}</strong>
                          <span className="badge">{d.totalMessages} 条</span>
                        </div>
                        <div className="chip-list">
                          {d.sources.map((s) => (
                            <span key={s} className="badge badge-accent">{s}</span>
                          ))}
                        </div>
                        <ul className="plain-list">
                          {d.highlights.map((h, i) => (
                            <li key={i}>{h}</li>
                          ))}
                        </ul>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </div>
          )}

          {(tab === "profile" || tab === "project") && (
            <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
              <div className="row-between">
                <div className="muted-text" style={{ fontSize: 12 }}>
                  {tab === "profile"
                    ? "所有 Agent 共享的个人技术栈、习惯与表达偏好（透明可编辑，不再暗中注入硬编码提示词）。"
                    : projectDir
                      ? `当前项目跨 Agent 共享记忆（保存在 Vidar 本地状态目录，绝不污染项目 Git）。`
                      : "请先打开一个项目文件夹后再编辑项目记忆。"}
                </div>
                <div className="row-gap">
                  <div className="segmented">
                    <button
                      type="button"
                      className={editPreviewMode === "edit" ? "active" : ""}
                      onClick={() => setEditPreviewMode("edit")}
                    >
                      编辑
                    </button>
                    <button
                      type="button"
                      className={editPreviewMode === "preview" ? "active" : ""}
                      onClick={() => setEditPreviewMode("preview")}
                    >
                      预览
                    </button>
                  </div>
                  <button
                    type="button"
                    className="btn btn-primary btn-sm"
                    disabled={savingDoc || (tab === "project" && !projectDir)}
                    onClick={() => void handleSaveActiveDoc()}
                  >
                    <Save size={12} />
                    {savingDoc ? "保存中…" : "保存修改"}
                  </button>
                </div>
              </div>

              {editPreviewMode === "edit" ? (
                <textarea
                  className="field-input mono-text"
                  style={{ minHeight: 280, lineHeight: 1.65 }}
                  value={tab === "profile" ? profileDraft : projectDraft}
                  onChange={(e) =>
                    tab === "profile"
                      ? setProfileDraft(e.target.value)
                      : setProjectDraft(e.target.value)
                  }
                />
              ) : (
                <div
                  className="asset-item"
                  style={{ minHeight: 280, background: "var(--bg-canvas)", padding: 16 }}
                >
                  <MarkdownBlock content={tab === "profile" ? profileDraft : projectDraft} />
                </div>
              )}
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
