import React, { useMemo, useState } from "react";
import {
  Check,
  Edit3,
  Link2,
  Plus,
  Puzzle,
  RefreshCw,
  Save,
  Search,
  X,
} from "lucide-react";
import type { SkillDraftResult, SkillEntry, SkillsHubState } from "../types/vidar";
import { MarkdownBlock } from "./MarkdownBlock";

interface SkillsHubModalProps {
  projectDir: string | null;
  skillsHub: SkillsHubState | null;
  initialDraft: SkillDraftResult | null;
  onClose: () => void;
  onRefresh: () => Promise<void>;
  onSyncSkill: (skillPath: string, slug: string, targetAgent: string) => Promise<void>;
  onSaveSkill: (params: {
    slug: string;
    name: string;
    description: string;
    body: string;
    scope: "global" | "project";
    syncTargets: string[];
  }) => Promise<void>;
}

export const SkillsHubModal: React.FC<SkillsHubModalProps> = ({
  projectDir,
  skillsHub,
  initialDraft,
  onClose,
  onRefresh,
  onSyncSkill,
  onSaveSkill,
}) => {
  const skills = skillsHub?.skills ?? [];
  const targets = skillsHub?.agentTargets ?? [];

  const [query, setQuery] = useState("");
  const [selectedSlug, setSelectedSlug] = useState<string>(skills[0]?.slug ?? "");
  const [creating, setCreating] = useState<boolean>(!!initialDraft);
  const [editing, setEditing] = useState<boolean>(false);

  const [draftSlug, setDraftSlug] = useState(initialDraft?.slug ?? "");
  const [draftName, setDraftName] = useState(initialDraft?.name ?? "");
  const [draftDesc, setDraftDesc] = useState(initialDraft?.description ?? "");
  const [draftBody, setDraftBody] = useState(initialDraft?.content ?? "");
  const [draftScope, setDraftScope] = useState<"global" | "project">("global");
  const [draftSyncTargets, setDraftSyncTargets] = useState<string[]>(["agy", "opencode", "claude", "codex"]);

  const [busyKey, setBusyKey] = useState<string | null>(null);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return skills;
    return skills.filter(
      (s) =>
        s.name.toLowerCase().includes(q) ||
        s.slug.toLowerCase().includes(q) ||
        s.description.toLowerCase().includes(q)
    );
  }, [skills, query]);

  const activeSkill: SkillEntry | undefined =
    skills.find((s) => s.slug === selectedSlug) ?? filtered[0];

  const startCreateBlank = () => {
    setCreating(true);
    setEditing(false);
    setDraftSlug("");
    setDraftName("");
    setDraftDesc("");
    setDraftBody(
      "# 技能标题\n\n## 触发场景\n- 当处理某类架构改造、排错或部署任务时生效\n\n## 核心执行规范\n1. ...\n2. ...\n"
    );
    setDraftScope("global");
  };

  const startEditActive = () => {
    if (!activeSkill) return;
    setCreating(false);
    setEditing(true);
    setDraftSlug(activeSkill.slug);
    setDraftName(activeSkill.name);
    setDraftDesc(activeSkill.description);
    setDraftBody(activeSkill.content);
    setDraftScope(activeSkill.scope === "project" ? "project" : "global");
    setDraftSyncTargets(
      activeSkill.syncedTargets.filter((t) => t !== "universal" && t !== "project")
    );
  };

  const handleSave = async (ev: React.FormEvent) => {
    ev.preventDefault();
    if (!draftSlug.trim() || !draftBody.trim()) return;
    setBusyKey("save");
    try {
      await onSaveSkill({
        slug: draftSlug.trim(),
        name: draftName.trim() || draftSlug.trim(),
        description: draftDesc.trim(),
        body: draftBody,
        scope: draftScope,
        syncTargets: draftSyncTargets,
      });
      setSelectedSlug(draftSlug.trim().toLowerCase());
      setCreating(false);
      setEditing(false);
    } finally {
      setBusyKey(null);
    }
  };

  const handleSync = async (skill: SkillEntry, targetId: string) => {
    const key = `${skill.slug}:${targetId}`;
    setBusyKey(key);
    try {
      await onSyncSkill(skill.path, skill.slug, targetId);
    } finally {
      setBusyKey(null);
    }
  };

  const toggleDraftTarget = (id: string) => {
    setDraftSyncTargets((prev) =>
      prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]
    );
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-dialog modal-xl"
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-modal="true"
        aria-label="统一 Skills 中心"
      >
        <div className="paper-card-header">
          <div>
            <h2 className="paper-card-title row-gap">
              <Puzzle size={16} style={{ color: "var(--accent)" }} />
              统一 Skills 中心 · 跨 Agent 一键同步 & Router 懒加载
            </h2>
            <div className="muted-text" style={{ fontSize: 12 }}>
              汇聚本机 Antigravity / OpenCode / Claude Code / Codex / 项目级 Skills；派发任务时按需仅挂载最相关 1~2 条，护缓存不膨胀。
            </div>
          </div>
          <div className="row-gap">
            <button type="button" className="btn btn-sm" onClick={() => void onRefresh()}>
              <RefreshCw size={12} />
              重新扫描
            </button>
            <button type="button" className="btn btn-primary btn-sm" onClick={startCreateBlank}>
              <Plus size={12} />
              新建 Skill
            </button>
            <button type="button" className="btn btn-ghost btn-icon" onClick={onClose} aria-label="关闭">
              <X size={16} />
            </button>
          </div>
        </div>

        <div className="skills-split-body">
          {/* 左侧 Skills 列表 */}
          <div className="skills-list-col">
            <div
              style={{
                display: "flex",
                alignItems: "center",
                gap: 6,
                marginBottom: 8,
                flexWrap: "nowrap",
              }}
            >
              <Search size={13} style={{ color: "var(--ink-muted)", flexShrink: 0 }} />
              <input
                className="field-input"
                style={{ padding: "5px 8px", fontSize: 12.5, flex: 1, minWidth: 0, width: "auto" }}
                placeholder={`搜索 ${skills.length} 个技能…`}
                value={query}
                onChange={(e) => setQuery(e.target.value)}
              />
            </div>

            <div style={{ display: "flex", flexDirection: "column", gap: 6, overflowY: "auto", flex: 1 }}>
              {filtered.length === 0 ? (
                <div className="muted-text" style={{ fontSize: 12, padding: 14, textAlign: "center" }}>
                  暂未发现匹配的 Skill，点击右上角「新建 Skill」或在任务交付后点击「沉淀为 Skill」。
                </div>
              ) : (
                filtered.map((s) => (
                  <button
                    key={s.id}
                    type="button"
                    className={`skill-list-item ${!creating && activeSkill?.slug === s.slug ? "active" : ""}`}
                    onClick={() => {
                      setCreating(false);
                      setEditing(false);
                      setSelectedSlug(s.slug);
                    }}
                  >
                    <div className="row-between">
                      <strong className="truncate" style={{ fontSize: 12.5 }}>{s.name}</strong>
                      <span className={`badge ${s.scope === "project" ? "badge-accent" : ""}`}>
                        {s.scope === "project" ? "项目" : s.sourceAgent}
                      </span>
                    </div>
                    <div className="muted-text line-clamp-2" style={{ fontSize: 11.5, textAlign: "left" }}>
                      {s.description}
                    </div>
                    <div className="chip-list" style={{ marginTop: 4 }}>
                      {s.syncedTargets.map((t) => (
                        <span key={t} className="badge badge-ok" style={{ fontSize: 10 }}>
                          {t}
                        </span>
                      ))}
                    </div>
                  </button>
                ))
              )}
            </div>
          </div>

          {/* 右侧详情 / 跨端同步 / 编辑区 */}
          <div className="skills-detail-col">
            {creating || editing ? (
              <form onSubmit={handleSave} style={{ display: "flex", flexDirection: "column", gap: 10 }}>
                <div className="row-between">
                  <strong>
                    {initialDraft && creating
                      ? "从实战任务沉淀为可复用 Skill（审核后保存）"
                      : editing
                        ? `编辑 Skill：${draftSlug}`
                        : "新建跨 Agent 共享 Skill"}
                  </strong>
                  <button
                    type="button"
                    className="btn btn-ghost btn-sm"
                    onClick={() => {
                      setCreating(false);
                      setEditing(false);
                    }}
                  >
                    取消
                  </button>
                </div>

                <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr 120px", gap: 8 }}>
                  <input
                    className="field-input mono-text"
                    placeholder="英文目录标识 slug（如 rust-error-fix）"
                    value={draftSlug}
                    onChange={(e) => setDraftSlug(e.target.value)}
                    required
                  />
                  <input
                    className="field-input"
                    placeholder="显示名称"
                    value={draftName}
                    onChange={(e) => setDraftName(e.target.value)}
                  />
                  <select
                    className="field-input"
                    value={draftScope}
                    onChange={(e) => setDraftScope(e.target.value as "global" | "project")}
                  >
                    <option value="global">全局共享</option>
                    <option value="project" disabled={!projectDir}>
                      当前项目
                    </option>
                  </select>
                </div>

                <input
                  className="field-input"
                  placeholder="一句话触发条件描述（用于 Router 按需懒加载精准匹配）"
                  value={draftDesc}
                  onChange={(e) => setDraftDesc(e.target.value)}
                />

                <div>
                  <div className="muted-text" style={{ fontSize: 11.5, marginBottom: 4 }}>
                    保存后同步到以下 Agent（Unix 优先符号链接，Windows 自动降级受管复制）：
                  </div>
                  <div className="chip-list">
                    {targets
                      .filter((t) => t.agentId !== "universal")
                      .map((t) => {
                        const checked = draftSyncTargets.includes(t.agentId);
                        return (
                          <button
                            key={t.agentId}
                            type="button"
                            className={`btn btn-sm ${checked ? "btn-primary" : ""}`}
                            onClick={() => toggleDraftTarget(t.agentId)}
                          >
                            {checked && <Check size={11} />}
                            {t.agentId}
                          </button>
                        );
                      })}
                  </div>
                </div>

                <textarea
                  className="field-input mono-text"
                  style={{ minHeight: 240, lineHeight: 1.6 }}
                  value={draftBody}
                  onChange={(e) => setDraftBody(e.target.value)}
                  required
                />

                <div className="row-end">
                  <button type="submit" className="btn btn-primary" disabled={busyKey === "save"}>
                    <Save size={13} />
                    {busyKey === "save" ? "保存并同步中…" : "保存 Skill 并跨端同步"}
                  </button>
                </div>
              </form>
            ) : activeSkill ? (
              <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
                <div className="row-between">
                  <div style={{ minWidth: 0 }}>
                    <div style={{ fontSize: 15, fontWeight: 700 }}>{activeSkill.name}</div>
                    <div className="mono-text muted-text truncate" style={{ fontSize: 11.5 }}>
                      {activeSkill.path}
                    </div>
                  </div>
                  <button type="button" className="btn btn-sm" onClick={startEditActive}>
                    <Edit3 size={12} />
                    编辑内容
                  </button>
                </div>

                <div className="asset-item" style={{ gap: 8 }}>
                  <div style={{ fontSize: 12, fontWeight: 600 }}>
                    跨 Agent 一键同步（打破壁垒：写一次 Skill，所有 Agent 共享）
                  </div>
                  <div className="chip-list">
                    {targets.map((t) => {
                      const already = activeSkill.syncedTargets.includes(t.agentId);
                      const syncingThis = busyKey === `${activeSkill.slug}:${t.agentId}`;
                      return (
                        <button
                          key={t.agentId}
                          type="button"
                          className={`btn btn-sm ${already ? "btn-ok-soft" : ""}`}
                          disabled={!!busyKey}
                          onClick={() => void handleSync(activeSkill, t.agentId)}
                          title={t.skillsDir}
                        >
                          {already ? <Check size={12} /> : <Link2 size={12} />}
                          {syncingThis ? "同步中…" : already ? `${t.agentId} 已打通` : `同步到 ${t.agentId}`}
                        </button>
                      );
                    })}
                  </div>
                </div>

                <div
                  className="asset-item"
                  style={{ background: "var(--bg-canvas)", padding: 16, maxHeight: 360, overflowY: "auto" }}
                >
                  <MarkdownBlock
                    content={activeSkill.content.replace(/^---\r?\n[\s\S]*?\r?\n---\r?\n?/, "")}
                  />
                </div>
              </div>
            ) : (
              <div className="muted-text" style={{ padding: 32, textAlign: "center" }}>
                选择一个 Skill 查看详情，或新建一个跨端共享 Skill。
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
};
