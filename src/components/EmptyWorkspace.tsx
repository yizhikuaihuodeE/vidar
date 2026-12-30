import React from "react";
import { FolderOpen, ShieldCheck, Layers, SlidersHorizontal } from "lucide-react";
import type { ProviderStatus } from "../types/vidar";

interface EmptyWorkspaceProps {
  recentProjects: string[];
  providerStatuses: ProviderStatus[];
  onPickFolder: () => void;
  onSelectRecent: (dir: string) => void;
  onOpenRoleModal: () => void;
}

export const EmptyWorkspace: React.FC<EmptyWorkspaceProps> = ({
  recentProjects,
  providerStatuses,
  onPickFolder,
  onSelectRecent,
  onOpenRoleModal,
}) => {
  const readyCount = providerStatuses.filter((p) => p.available).length;

  return (
    <div className="stage-container" style={{ maxWidth: 740, paddingTop: 28 }}>
      <div className="paper-card" style={{ padding: "36px 32px" }}>
        <div className="row-gap" style={{ marginBottom: 14 }}>
          <span className="brand-icon" style={{ width: 34, height: 34, fontSize: 16 }}>
            <span className="brand-dot" style={{ top: 5 }} />
            V
          </span>
          <div>
            <h1 style={{ margin: 0, fontSize: 22, letterSpacing: "-0.02em" }}>
              Vidar 静默工作台
            </h1>
            <div className="muted-text">
              选好项目文件夹，自由指派策划师、执行人与检查者，所有改动留在本地目录。
            </div>
          </div>
        </div>

        <div
          style={{
            display: "grid",
            gridTemplateColumns: "repeat(auto-fit, minmax(180px, 1fr))",
            gap: 10,
            margin: "22px 0",
          }}
        >
          <div className="asset-item">
            <Layers size={15} style={{ color: "var(--accent)" }} />
            <strong style={{ fontSize: 13 }}>零聊天污染</strong>
            <span className="muted-text" style={{ fontSize: 12 }}>
              每轮修改只读取最新快照与修改单，抛弃历史试错噪音。
            </span>
          </div>
          <div className="asset-item">
            <ShieldCheck size={15} style={{ color: "var(--ok-fg)" }} />
            <strong style={{ fontSize: 13 }}>100% 合规 BYO-CLI</strong>
            <span className="muted-text" style={{ fontSize: 12 }}>
              只调用本机官方 CLI，串行锁 + 风控熔断，绝不碰 OAuth 凭证。
            </span>
          </div>
          <div className="asset-item">
            <SlidersHorizontal size={15} style={{ color: "var(--ink-secondary)" }} />
            <strong style={{ fontSize: 13 }}>代码与文档通吃</strong>
            <span className="muted-text" style={{ fontSize: 12 }}>
              内置 Git Diff 对比与 Markdown 纸感阅读双视图，随时回滚快照。
            </span>
          </div>
        </div>

        <div className="row-gap">
          <button type="button" className="btn btn-primary" onClick={onPickFolder}>
            <FolderOpen size={15} />
            选择项目文件夹开始
          </button>
          <button type="button" className="btn" onClick={onOpenRoleModal}>
            管理本机 Agent CLI（已就绪 {readyCount}/{providerStatuses.length}）
          </button>
        </div>

        <div style={{ marginTop: 22, paddingTop: 18, borderTop: "1px solid var(--border)" }}>
          <div className="muted-text" style={{ fontSize: 12, marginBottom: 8 }}>
            本机 CLI 探测状态
          </div>
          <div className="chip-list">
            {providerStatuses.map((p) => (
              <span
                key={p.id}
                className={`badge ${p.available ? "badge-ok" : "badge-neutral"}`}
              >
                <span className={`status-dot ${p.available ? "ok" : "muted"}`} />
                {p.displayName}
              </span>
            ))}
          </div>
        </div>

        {recentProjects.length > 0 && (
          <div style={{ marginTop: 20, paddingTop: 16, borderTop: "1px solid var(--border)" }}>
            <div className="muted-text" style={{ fontSize: 12, marginBottom: 8 }}>
              最近打开的工作区
            </div>
            <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
              {recentProjects.map((dir) => (
                <button
                  key={dir}
                  type="button"
                  className="btn"
                  style={{ justifyContent: "space-between", height: "auto", padding: "8px 12px" }}
                  onClick={() => onSelectRecent(dir)}
                >
                  <span style={{ fontWeight: 600 }}>
                    {dir.split(/[\\/]/).filter(Boolean).pop() || dir}
                  </span>
                  <span className="mono-text muted-text truncate" style={{ maxWidth: "60%" }}>
                    {dir}
                  </span>
                </button>
              ))}
            </div>
          </div>
        )}
      </div>
    </div>
  );
};
