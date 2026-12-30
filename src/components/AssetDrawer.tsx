import React, { useState } from "react";
import {
  Clock,
  Brain,
  BookMarked,
  History,
  Search,
  Plus,
  RotateCcw,
  X,
  Trash2,
  Cpu,
  RefreshCw,
  FolderClock,
  Camera,
  ShieldCheck,
  Pin,
  Eye,
  Sparkles,
  Flame,
  CheckCircle2,
} from "lucide-react";
import type {
  DecisionEntry,
  HistoryRecord,
  MemoryMatch,
  PlannerMemoryBundle,
  SnapshotRecord,
} from "../types/vidar";

interface AssetDrawerProps {
  open: boolean;
  projectLoaded: boolean;
  isGitRepo: boolean;
  history: HistoryRecord[];
  activeHistoryId: string | null;
  decisions: DecisionEntry[];
  snapshots: SnapshotRecord[];
  plannerMemory: PlannerMemoryBundle | null;
  onClose: () => void;
  onInspectHistory: (record: HistoryRecord) => void;
  onContinueOptimizeFromHistory: (record: HistoryRecord) => void;
  onToggleHistoryPin: (recordId: string) => Promise<void>;
  onDeleteHistoryRecord: (recordId: string) => Promise<void>;
  onAddDecision: (title: string, decision: string, rationale: string) => Promise<void>;
  onCreateSnapshot: (label: string) => Promise<void>;
  onRestoreSnapshot: (snapshotRef: string) => Promise<void>;
  onEnableVersionProtection: () => Promise<void>;
  onSearchMemory: (query: string) => Promise<MemoryMatch[]>;
  onAddPlannerNote: (category: string, title: string, content: string) => Promise<void>;
  onDeletePlannerNote: (noteId: string) => Promise<void>;
  onRefreshMachineProfile: () => Promise<void>;
}

const KIND_LABELS: Record<string, string> = {
  swarm: "蜂群",
  implement: "执行",
  plan: "策划",
  review: "审查",
};

export const AssetDrawer: React.FC<AssetDrawerProps> = ({
  open,
  projectLoaded,
  isGitRepo,
  history,
  activeHistoryId,
  decisions,
  snapshots,
  plannerMemory,
  onClose,
  onInspectHistory,
  onContinueOptimizeFromHistory,
  onToggleHistoryPin,
  onDeleteHistoryRecord,
  onAddDecision,
  onCreateSnapshot,
  onRestoreSnapshot,
  onEnableVersionProtection,
  onSearchMemory,
  onAddPlannerNote,
  onDeletePlannerNote,
  onRefreshMachineProfile,
}) => {
  // 默认首屏展示「历程」，重开项目或过两周回来一眼就能看到以前做出的成果并接着优化
  const [tab, setTab] = useState<"history" | "planner" | "decisions" | "snapshots">("history");

  // 历程搜索过滤
  const [histQuery, setHistQuery] = useState("");

  // 策划师长期备忘表单
  const [showAddNote, setShowAddNote] = useState(false);
  const [noteCategory, setNoteCategory] = useState("个人偏好");
  const [noteTitle, setNoteTitle] = useState("");
  const [noteContent, setNoteContent] = useState("");
  const [savingNote, setSavingNote] = useState(false);
  const [refreshingProfile, setRefreshingProfile] = useState(false);

  // 跨项目 FTS5 记忆搜索（整合在策划记忆页）
  const [memQuery, setMemQuery] = useState("");
  const [matches, setMatches] = useState<MemoryMatch[]>([]);
  const [searching, setSearching] = useState(false);

  // 项目决策表单
  const [showAddDec, setShowAddDec] = useState(false);
  const [title, setTitle] = useState("");
  const [decision, setDecision] = useState("");
  const [rationale, setRationale] = useState("");
  const [savingDec, setSavingDec] = useState(false);

  // 手动快照表单
  const [snapLabel, setSnapLabel] = useState("");
  const [creatingSnap, setCreatingSnap] = useState(false);

  if (!open) return null;

  const filteredHistory = history.filter((item) => {
    const q = histQuery.trim().toLowerCase();
    if (!q) return true;
    return (
      item.title.toLowerCase().includes(q) ||
      item.summary.toLowerCase().includes(q) ||
      item.changedFiles.some((f) => f.toLowerCase().includes(q))
    );
  });

  const submitPlannerNote = async (ev: React.FormEvent) => {
    ev.preventDefault();
    if (!noteTitle.trim() || !noteContent.trim()) return;
    setSavingNote(true);
    try {
      await onAddPlannerNote(noteCategory, noteTitle.trim(), noteContent.trim());
      setNoteTitle("");
      setNoteContent("");
      setShowAddNote(false);
    } finally {
      setSavingNote(false);
    }
  };

  const submitDecision = async (ev: React.FormEvent) => {
    ev.preventDefault();
    if (!title.trim() || !decision.trim()) return;
    setSavingDec(true);
    try {
      await onAddDecision(title.trim(), decision.trim(), rationale.trim());
      setTitle("");
      setDecision("");
      setRationale("");
      setShowAddDec(false);
    } finally {
      setSavingDec(false);
    }
  };

  const submitManualSnapshot = async (ev: React.FormEvent) => {
    ev.preventDefault();
    setCreatingSnap(true);
    try {
      await onCreateSnapshot(snapLabel.trim());
      setSnapLabel("");
    } finally {
      setCreatingSnap(false);
    }
  };

  const runMemSearch = async (ev: React.FormEvent) => {
    ev.preventDefault();
    if (!memQuery.trim()) {
      setMatches([]);
      return;
    }
    setSearching(true);
    try {
      setMatches(await onSearchMemory(memQuery.trim()));
    } finally {
      setSearching(false);
    }
  };

  return (
    <aside className="asset-drawer" aria-label="任务历程与策划记忆抽屉">
      <div
        className="row-between"
        style={{
          padding: "10px 12px",
          borderBottom: "1px solid var(--border)",
          gap: 6,
        }}
      >
        <div className="segmented" style={{ flex: 1 }}>
          <button
            type="button"
            className={`segmented-item ${tab === "history" ? "active" : ""}`}
            style={{ flex: 1, justifyContent: "center", padding: "0 4px", fontSize: 11.5 }}
            onClick={() => setTab("history")}
            title="本项目历史交付与成果档案（持久化保存，不丢失）"
          >
            <Clock size={11} />
            历程
            {history.length > 0 && (
              <span style={{ opacity: 0.7, fontSize: 10.5 }}>({history.length})</span>
            )}
          </button>
          <button
            type="button"
            className={`segmented-item ${tab === "planner" ? "active" : ""}`}
            style={{ flex: 1, justifyContent: "center", padding: "0 4px", fontSize: 11.5 }}
            onClick={() => setTab("planner")}
            title="策划师专属长期记忆、本机画像与跨项目经验"
          >
            <Brain size={11} />
            策划记忆
          </button>
          <button
            type="button"
            className={`segmented-item ${tab === "decisions" ? "active" : ""}`}
            style={{ flex: 1, justifyContent: "center", padding: "0 4px", fontSize: 11.5 }}
            onClick={() => setTab("decisions")}
          >
            <BookMarked size={11} />
            决策
          </button>
          <button
            type="button"
            className={`segmented-item ${tab === "snapshots" ? "active" : ""}`}
            style={{ flex: 1, justifyContent: "center", padding: "0 4px", fontSize: 11.5 }}
            onClick={() => setTab("snapshots")}
          >
            <History size={11} />
            快照
          </button>
        </div>
        <button
          type="button"
          className="btn btn-ghost btn-icon"
          style={{ width: 26, height: 26 }}
          onClick={onClose}
          aria-label="收起抽屉"
        >
          <X size={14} />
        </button>
      </div>

      <div className="asset-drawer-scroll">
        {/* 1. 本项目持久化任务历程（彻底解决“关了再打开找不到以前做的东西”） */}
        {tab === "history" && (
          <>
            <div className="muted-text" style={{ fontSize: 11.5 }}>
              永久记录本项目做过的每次成果（存于 <code className="mono-text">.agent/history.json</code>）。
              随时点<strong>回看</strong>翻成品，或点<strong>继续优化</strong>开启干净返工。
            </div>

            {history.length > 3 && (
              <input
                className="field-input"
                style={{ padding: "6px 9px", fontSize: 12 }}
                placeholder="搜索历史目标、总结或文件…"
                value={histQuery}
                onChange={(e) => setHistQuery(e.target.value)}
              />
            )}

            {filteredHistory.length === 0 ? (
              <div className="muted-text" style={{ padding: "24px 8px", textAlign: "center" }}>
                {projectLoaded
                  ? history.length === 0
                    ? "本项目尚无执行记录。完成一次策划或交付后，成品卡片会自动沉淀在这里，重启不丢。"
                    : "没有匹配的历史记录。"
                  : "打开一个项目文件夹即可查看该项目的全部历史成果。"}
              </div>
            ) : (
              filteredHistory.map((item) => {
                const isSelected = activeHistoryId === item.id;
                return (
                  <div
                    key={item.id}
                    className={`asset-item history-card ${item.pinned ? "pinned" : ""} ${
                      isSelected ? "selected" : ""
                    }`}
                  >
                    <div className="row-between">
                      <div className="row-gap" style={{ gap: 5 }}>
                        <span
                          className={`badge ${
                            item.kind === "swarm"
                              ? "badge-warn"
                              : item.accepted
                                ? "badge-ok"
                                : "badge-neutral"
                          }`}
                          style={{ fontSize: 10.5, padding: "1px 6px" }}
                        >
                          {item.kind === "swarm" && <Flame size={10} />}
                          {item.accepted && <CheckCircle2 size={10} />}
                          {KIND_LABELS[item.kind] ?? item.kind}
                          {item.accepted ? " · 已验收" : ""}
                        </span>
                        <span className="muted-text" style={{ fontSize: 11 }}>
                          {item.timestamp}
                        </span>
                      </div>
                      <div className="row-gap" style={{ gap: 2 }}>
                        <button
                          type="button"
                          className="btn btn-ghost"
                          style={{
                            width: 22,
                            height: 22,
                            padding: 0,
                            color: item.pinned ? "var(--accent)" : "var(--ink-muted)",
                          }}
                          onClick={() => void onToggleHistoryPin(item.id)}
                          title={item.pinned ? "取消置顶" : "星标置顶重要成品"}
                          aria-label={item.pinned ? "取消置顶" : "置顶记录"}
                        >
                          <Pin size={11} />
                        </button>
                        <button
                          type="button"
                          className="btn btn-ghost"
                          style={{ width: 22, height: 22, padding: 0, color: "var(--ink-muted)" }}
                          onClick={() => void onDeleteHistoryRecord(item.id)}
                          title="删除该条试验记录"
                          aria-label="删除历史记录"
                        >
                          <Trash2 size={11} />
                        </button>
                      </div>
                    </div>

                    <div
                      style={{
                        fontWeight: 600,
                        fontSize: 12.5,
                        color: "var(--ink-primary)",
                        lineHeight: 1.4,
                      }}
                    >
                      {item.title}
                    </div>
                    <div
                      className="muted-text"
                      style={{
                        fontSize: 11.5,
                        lineHeight: 1.45,
                        display: "-webkit-box",
                        WebkitLineClamp: 2,
                        WebkitBoxOrient: "vertical",
                        overflow: "hidden",
                      }}
                    >
                      {item.summary}
                    </div>

                    {item.changedFiles.length > 0 && (
                      <div className="muted-text" style={{ fontSize: 11 }}>
                        涉及 {item.changedFiles.length} 个文件 · {item.provider}
                      </div>
                    )}

                    <div className="row-gap" style={{ paddingTop: 4 }}>
                      <button
                        type="button"
                        className="btn btn-sm"
                        style={{ flex: 1, height: 26, fontSize: 11.5 }}
                        onClick={() => onInspectHistory(item)}
                      >
                        <Eye size={11} />
                        回看成果
                      </button>
                      <button
                        type="button"
                        className="btn btn-primary btn-sm"
                        style={{ flex: 1, height: 26, fontSize: 11.5 }}
                        onClick={() => onContinueOptimizeFromHistory(item)}
                      >
                        <Sparkles size={11} />
                        继续优化
                      </button>
                    </div>
                  </div>
                );
              })
            )}
          </>
        )}

        {/* 2. 策划师独立记忆库 + 本机环境画像 + 跨项目 FTS5 检索 */}
        {tab === "planner" && (
          <>
            <div className="muted-text" style={{ fontSize: 11.5 }}>
              以下信息<strong>仅自动提供给策划师</strong>，帮它了解你的电脑环境、长期习惯与跨项目历史经验。
            </div>

            <div className="asset-item">
              <div className="row-between">
                <span className="row-gap" style={{ fontSize: 12.5, fontWeight: 600 }}>
                  <Cpu size={13} style={{ color: "var(--accent)" }} />
                  本机环境画像
                </span>
                <button
                  type="button"
                  className="btn btn-ghost"
                  style={{ height: 22, padding: "0 5px", fontSize: 11 }}
                  disabled={refreshingProfile}
                  onClick={async () => {
                    setRefreshingProfile(true);
                    try {
                      await onRefreshMachineProfile();
                    } finally {
                      setRefreshingProfile(false);
                    }
                  }}
                >
                  <RefreshCw size={11} />
                  {refreshingProfile ? "探测中" : "刷新"}
                </button>
              </div>
              {plannerMemory ? (
                <>
                  <div className="mono-text muted-text" style={{ fontSize: 11.5 }}>
                    系统：{plannerMemory.machineProfile.os} / {plannerMemory.machineProfile.arch}
                  </div>
                  {plannerMemory.machineProfile.runtimes.length > 0 && (
                    <div className="chip-list">
                      {plannerMemory.machineProfile.runtimes.map((rt) => (
                        <span key={rt} className="badge badge-neutral" style={{ fontSize: 11 }}>
                          {rt}
                        </span>
                      ))}
                    </div>
                  )}
                  {plannerMemory.machineProfile.availableClis.length > 0 && (
                    <div className="muted-text" style={{ fontSize: 11.5 }}>
                      就绪 CLI：{plannerMemory.machineProfile.availableClis.join(" · ")}
                    </div>
                  )}
                </>
              ) : (
                <div className="muted-text" style={{ fontSize: 12 }}>
                  正在探测本机环境…
                </div>
              )}
            </div>

            <div className="row-between" style={{ marginTop: 4 }}>
              <span style={{ fontSize: 12.5, fontWeight: 600 }}>策划师长期记忆</span>
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => setShowAddNote((v) => !v)}
              >
                <Plus size={12} />
                记住偏好
              </button>
            </div>

            {showAddNote && (
              <form
                onSubmit={submitPlannerNote}
                className="asset-item"
                style={{ background: "var(--bg-subtle)" }}
              >
                <select
                  className="field-input"
                  style={{ padding: "6px 8px", fontSize: 12 }}
                  value={noteCategory}
                  onChange={(e) => setNoteCategory(e.target.value)}
                >
                  <option value="个人偏好">个人偏好</option>
                  <option value="表达偏好">表达偏好</option>
                  <option value="技术习惯">技术习惯</option>
                  <option value="避坑经验">避坑经验</option>
                </select>
                <input
                  className="field-input"
                  style={{ padding: "6px 8px", fontSize: 12.5 }}
                  placeholder="标题（如：写作风格偏好）"
                  value={noteTitle}
                  onChange={(e) => setNoteTitle(e.target.value)}
                />
                <textarea
                  className="field-textarea"
                  style={{ minHeight: 58, padding: "6px 8px", fontSize: 12.5 }}
                  placeholder="希望策划师长期记住的习惯、背景或要求…"
                  value={noteContent}
                  onChange={(e) => setNoteContent(e.target.value)}
                />
                <button type="submit" className="btn btn-primary btn-sm" disabled={savingNote}>
                  {savingNote ? "保存中…" : "存入策划记忆库"}
                </button>
              </form>
            )}

            {(plannerMemory?.notes ?? []).map((n) => (
              <div key={n.id} className="asset-item">
                <div className="row-between">
                  <span className="badge badge-neutral" style={{ fontSize: 11 }}>
                    {n.category}
                  </span>
                  <button
                    type="button"
                    className="btn btn-ghost"
                    style={{ width: 22, height: 22, padding: 0 }}
                    onClick={() => void onDeletePlannerNote(n.id)}
                    title="移除该条策划记忆"
                  >
                    <Trash2 size={11} />
                  </button>
                </div>
                <div style={{ fontWeight: 600, fontSize: 12.5 }}>{n.title}</div>
                <div className="muted-text" style={{ fontSize: 12, lineHeight: 1.5 }}>
                  {n.content}
                </div>
              </div>
            ))}

            {/* 跨项目历史经验 FTS5 检索 */}
            <div className="row-gap" style={{ fontSize: 12.5, fontWeight: 600, marginTop: 6 }}>
              <Search size={13} style={{ color: "var(--accent)" }} />
              跨项目经验检索
            </div>
            <form onSubmit={runMemSearch} className="row-gap">
              <input
                className="field-input"
                style={{ flex: 1, padding: "6px 9px", fontSize: 12 }}
                placeholder="搜其他项目做过的决定或成果…"
                value={memQuery}
                onChange={(e) => setMemQuery(e.target.value)}
              />
              <button type="submit" className="btn btn-sm" disabled={searching}>
                检索
              </button>
            </form>
            {matches.map((m) => (
              <div key={`${m.projectDir}-${m.docType}-${m.entryId}`} className="asset-item">
                <div className="row-between">
                  <span className="badge badge-neutral">{m.projectName}</span>
                  <span className="muted-text" style={{ fontSize: 11 }}>
                    {m.docType === "decision" ? "决策" : "交付"}
                  </span>
                </div>
                <div style={{ fontWeight: 600, fontSize: 12.5 }}>{m.title}</div>
                <div className="muted-text" style={{ fontSize: 12 }}>
                  {m.body}
                </div>
              </div>
            ))}

            {(plannerMemory?.projectHistory ?? []).length > 0 && (
              <>
                <div className="row-gap" style={{ fontSize: 12.5, fontWeight: 600, marginTop: 4 }}>
                  <FolderClock size={13} style={{ color: "var(--ink-secondary)" }} />
                  历史项目全景
                </div>
                {(plannerMemory?.projectHistory ?? []).map((h) => (
                  <div key={h.projectDir} className="asset-item">
                    <div className="row-between">
                      <span style={{ fontWeight: 600, fontSize: 12.5 }}>{h.projectName}</span>
                      <span className="muted-text" style={{ fontSize: 11 }}>
                        {h.decisionCount} 条决策
                      </span>
                    </div>
                    <div className="muted-text" style={{ fontSize: 11.5, lineHeight: 1.45 }}>
                      {h.latestSummary}
                    </div>
                  </div>
                ))}
              </>
            )}
          </>
        )}

        {/* 3. 本项目已拍板决策 */}
        {tab === "decisions" && (
          <>
            <div className="row-between">
              <span className="muted-text" style={{ fontSize: 12 }}>
                本项目已拍板约定（DECISIONS.md）
              </span>
              {projectLoaded && (
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => setShowAddDec((v) => !v)}
                >
                  <Plus size={12} />
                  新增
                </button>
              )}
            </div>

            {showAddDec && (
              <form
                onSubmit={submitDecision}
                className="asset-item"
                style={{ background: "var(--bg-subtle)" }}
              >
                <input
                  className="field-input"
                  style={{ padding: "7px 9px" }}
                  placeholder="标题（如 命名风格约定）"
                  value={title}
                  onChange={(e) => setTitle(e.target.value)}
                />
                <textarea
                  className="field-textarea"
                  style={{ minHeight: 62, padding: "7px 9px" }}
                  placeholder="具体约定内容"
                  value={decision}
                  onChange={(e) => setDecision(e.target.value)}
                />
                <input
                  className="field-input"
                  style={{ padding: "7px 9px" }}
                  placeholder="原因（可选）"
                  value={rationale}
                  onChange={(e) => setRationale(e.target.value)}
                />
                <button type="submit" className="btn btn-primary btn-sm" disabled={savingDec}>
                  {savingDec ? "写入中…" : "写入决策并同步记忆库"}
                </button>
              </form>
            )}

            {decisions.length === 0 ? (
              <div className="muted-text" style={{ padding: "18px 6px", textAlign: "center" }}>
                暂无项目约定。记录于此后，每轮执行人与检查者都会自动遵守。
              </div>
            ) : (
              decisions.map((d) => (
                <div key={d.id} className="asset-item">
                  <div className="row-between">
                    <span className="badge badge-neutral mono-text">{d.id}</span>
                    <span className="muted-text" style={{ fontSize: 11 }}>
                      {d.date}
                    </span>
                  </div>
                  <div style={{ fontWeight: 600, fontSize: 13 }}>{d.title}</div>
                  <div className="muted-text" style={{ fontSize: 12.5, lineHeight: 1.5 }}>
                    {d.body}
                  </div>
                </div>
              ))
            )}
          </>
        )}

        {/* 4. 按需手动快照与安全回滚 */}
        {tab === "snapshots" && (
          <>
            <div className="muted-text" style={{ fontSize: 12 }}>
              默认不会每次执行都刷屏留快照，仅在你觉得需要留底时手动点一下即可。
            </div>

            {projectLoaded && !isGitRepo ? (
              <div className="asset-item" style={{ gap: 8 }}>
                <div style={{ fontSize: 12.5, fontWeight: 600 }}>需先开启本地版本保护</div>
                <div className="muted-text" style={{ fontSize: 12 }}>
                  开启后即可随时手动留底并在改偏时一键撤回。
                </div>
                <button
                  type="button"
                  className="btn btn-primary btn-sm"
                  onClick={() => void onEnableVersionProtection()}
                >
                  <ShieldCheck size={12} />
                  一键开启本地版本保护
                </button>
              </div>
            ) : (
              projectLoaded && (
                <form onSubmit={submitManualSnapshot} className="row-gap">
                  <input
                    className="field-input"
                    style={{ flex: 1, padding: "6px 9px", fontSize: 12.5 }}
                    placeholder="快照备注（可选，如 大改前留底）"
                    value={snapLabel}
                    onChange={(e) => setSnapLabel(e.target.value)}
                  />
                  <button type="submit" className="btn btn-sm" disabled={creatingSnap}>
                    <Camera size={12} />
                    {creatingSnap ? "保存中" : "留存快照"}
                  </button>
                </form>
              )
            )}

            {snapshots.length === 0 ? (
              <div className="muted-text" style={{ padding: "18px 6px", textAlign: "center" }}>
                当前暂无手动留存的快照。
              </div>
            ) : (
              snapshots.map((s) => (
                <div key={s.id} className="asset-item">
                  <div className="row-between">
                    <span style={{ fontWeight: 600, fontSize: 12.5 }}>{s.label}</span>
                    <span className="mono-text muted-text">{s.snapshotRef}</span>
                  </div>
                  <div className="row-between">
                    <span className="muted-text" style={{ fontSize: 11.5 }}>
                      {s.createdAt}
                    </span>
                    <button
                      type="button"
                      className="btn btn-sm"
                      onClick={() => void onRestoreSnapshot(s.snapshotRef)}
                    >
                      <RotateCcw size={11} />
                      回滚
                    </button>
                  </div>
                </div>
              ))
            )}
          </>
        )}
      </div>
    </aside>
  );
};
