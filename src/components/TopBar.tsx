import React, { useState, useRef, useEffect } from "react";
import {
  FolderOpen,
  GitBranch,
  Zap,
  ShieldCheck,
  PanelRight,
  Sun,
  Moon,
  ChevronDown,
  RefreshCw,
  ShieldAlert,
} from "lucide-react";
import type {
  ProviderStatus,
  RoleAssignment,
  RoleSlotConfig,
  ThemeMode,
  WorkflowMode,
  WorkspaceState,
} from "../types/vidar";

interface TopBarProps {
  workspace: WorkspaceState | null;
  recentProjects: string[];
  roles: RoleAssignment;
  providerStatuses: ProviderStatus[];
  workflowMode: WorkflowMode;
  theme: ThemeMode;
  drawerOpen: boolean;
  onPickFolder: () => void;
  onSelectRecent: (dir: string) => void;
  onRefreshWorkspace: () => void;
  onChangeWorkflowMode: (mode: WorkflowMode) => void;
  onOpenRoleModal: () => void;
  onToggleDrawer: () => void;
  onToggleTheme: () => void;
}

const SHORT_EFFORT_ZH: Record<string, string> = {
  low: "低",
  medium: "中",
  high: "高",
  xhigh: "超高",
  max: "极",
};

function formatSlotShort(slot: RoleSlotConfig): string {
  if (!slot.effort) return slot.providerId;
  const short = SHORT_EFFORT_ZH[slot.effort] ?? slot.effort;
  return `${slot.providerId}·${short}`;
}

function formatSlotTooltip(label: string, slot: RoleSlotConfig): string {
  const m = slot.model ? `模型：${slot.model}` : "模型：默认";
  const e = slot.effort ? `推理强度：${slot.effort}` : "推理强度：默认";
  return `${label} → ${slot.providerId}（${m}，${e}）`;
}

export const TopBar: React.FC<TopBarProps> = ({
  workspace,
  recentProjects,
  roles,
  providerStatuses,
  workflowMode,
  theme,
  drawerOpen,
  onPickFolder,
  onSelectRecent,
  onRefreshWorkspace,
  onChangeWorkflowMode,
  onOpenRoleModal,
  onToggleDrawer,
  onToggleTheme,
}) => {
  const [menuOpen, setMenuOpen] = useState(false);
  const menuRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const onDocClick = (ev: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(ev.target as Node)) {
        setMenuOpen(false);
      }
    };
    document.addEventListener("mousedown", onDocClick);
    return () => document.removeEventListener("mousedown", onDocClick);
  }, []);

  const dotClass = (providerId: string) => {
    const s = providerStatuses.find((p) => p.id === providerId);
    if (!s) return "muted";
    if (s.circuitBreakerTripped) return "danger";
    return s.available ? "ok" : "warn";
  };

  return (
    <header className="topbar">
      <div className="topbar-left">
        <div className="brand-mark" title="Vidar 静默工作台">
          <span className="brand-icon" aria-hidden="true">
            <span className="brand-dot" />
            V
          </span>
          <span>Vidar</span>
        </div>

        <span className="divider-v" />

        <div ref={menuRef} className="project-picker-wrap">
          <button
            type="button"
            className="btn project-picker-btn"
            onClick={() => setMenuOpen((v) => !v)}
            aria-label="切换或选择项目文件夹"
          >
            <FolderOpen size={14} style={{ flexShrink: 0, color: "var(--accent)" }} />
            <span className="truncate">
              {workspace ? workspace.projectName : "选择项目文件夹"}
            </span>
            <ChevronDown size={13} style={{ flexShrink: 0, color: "var(--ink-muted)" }} />
          </button>

          {menuOpen && (
            <div
              className="paper-card"
              style={{
                position: "absolute",
                top: "calc(100% + 6px)",
                left: 0,
                width: 300,
                zIndex: 50,
                boxShadow: "var(--shadow-md)",
                padding: 6,
              }}
            >
              <button
                type="button"
                className="btn btn-primary"
                style={{ width: "100%", justifyContent: "flex-start" }}
                onClick={() => {
                  setMenuOpen(false);
                  onPickFolder();
                }}
              >
                <FolderOpen size={14} />
                打开本地项目文件夹…
              </button>

              {recentProjects.length > 0 && (
                <div style={{ marginTop: 8 }}>
                  <div
                    className="muted-text"
                    style={{ padding: "4px 8px", fontSize: 11.5, fontWeight: 600 }}
                  >
                    最近打开的项目
                  </div>
                  {recentProjects.map((dir) => {
                    const name = dir.split(/[\\/]/).filter(Boolean).pop() || dir;
                    const active = workspace?.projectDir === dir;
                    return (
                      <button
                        key={dir}
                        type="button"
                        className="btn btn-ghost"
                        style={{
                          width: "100%",
                          height: "auto",
                          padding: "6px 8px",
                          justifyContent: "space-between",
                          background: active ? "var(--accent-soft)" : undefined,
                        }}
                        onClick={() => {
                          setMenuOpen(false);
                          onSelectRecent(dir);
                        }}
                      >
                        <div style={{ textAlign: "left", minWidth: 0 }}>
                          <div
                            style={{
                              fontSize: 12.5,
                              fontWeight: 600,
                              color: "var(--ink-primary)",
                            }}
                            className="truncate"
                          >
                            {name}
                          </div>
                          <div className="muted-text truncate" style={{ fontSize: 11 }}>
                            {dir}
                          </div>
                        </div>
                      </button>
                    );
                  })}
                </div>
              )}
            </div>
          )}
        </div>

        {workspace && (
          <>
            {workspace.isGitRepo ? (
              <span
                className="badge badge-neutral git-branch-badge"
                title={`本地版本保护已开启（分支 ${workspace.gitBranch}）`}
                style={{ flexShrink: 0 }}
              >
                <GitBranch size={11} />
                <span>{workspace.gitBranch}</span>
              </span>
            ) : (
              <span
                className="badge badge-warn git-branch-badge"
                title="尚未开启本地版本保护，可在页面提示中一键开启"
                style={{ flexShrink: 0 }}
              >
                <ShieldAlert size={11} />
                <span>未开版本保护</span>
              </span>
            )}
            <button
              type="button"
              className="btn btn-ghost btn-icon"
              onClick={onRefreshWorkspace}
              title="刷新工作区状态与改动"
              aria-label="刷新工作区"
            >
              <RefreshCw size={14} />
            </button>
          </>
        )}
      </div>

      <div className="topbar-center">
        <div className="segmented" role="tablist" aria-label="工作模式切换">
          <button
            type="button"
            role="tab"
            aria-selected={workflowMode === "quick"}
            className={`segmented-item ${workflowMode === "quick" ? "active" : ""}`}
            onClick={() => onChangeWorkflowMode("quick")}
            title="直达模式：跳过策划步骤，一句话直接交付执行"
          >
            <Zap size={13} />
            <span>直达模式</span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={workflowMode === "rigorous"}
            className={`segmented-item ${workflowMode === "rigorous" ? "active" : ""}`}
            onClick={() => onChangeWorkflowMode("rigorous")}
            title="三权模式：策划看效果与建议 → 确认执行 → 批注返工 → 交叉审查"
          >
            <ShieldCheck size={13} />
            <span>三权模式</span>
          </button>
        </div>

        <button
          type="button"
          className="role-pill-group"
          onClick={onOpenRoleModal}
          title={[
            formatSlotTooltip("策划师", roles.planner),
            formatSlotTooltip("执行人", roles.builder),
            formatSlotTooltip("检查者", roles.reviewer),
          ].join("\n")}
          aria-label="配置角色、模型与推理强度"
        >
          <span className="role-chip">
            <span className={`status-dot ${dotClass(roles.planner.providerId)}`} />
            策划 <strong>{formatSlotShort(roles.planner)}</strong>
          </span>
          <span className="role-chip">
            <span className={`status-dot ${dotClass(roles.builder.providerId)}`} />
            执行 <strong>{formatSlotShort(roles.builder)}</strong>
          </span>
          <span className="role-chip">
            <span className={`status-dot ${dotClass(roles.reviewer.providerId)}`} />
            审查 <strong>{formatSlotShort(roles.reviewer)}</strong>
          </span>
        </button>
      </div>

      <div className="topbar-right">
        <button
          type="button"
          className={`btn btn-icon ${drawerOpen ? "" : "btn-ghost"}`}
          onClick={onToggleDrawer}
          title="展开或收起右侧抽屉（策划记忆 / 决策 / 跨项目 / 快照）"
          aria-label="切换右侧抽屉"
        >
          <PanelRight size={15} />
        </button>
        <button
          type="button"
          className="btn btn-ghost btn-icon"
          onClick={onToggleTheme}
          title={theme === "light" ? "切换至深色纸感主题" : "切换至浅色纸感主题"}
          aria-label="切换主题"
        >
          {theme === "light" ? <Moon size={15} /> : <Sun size={15} />}
        </button>
      </div>
    </header>
  );
};
