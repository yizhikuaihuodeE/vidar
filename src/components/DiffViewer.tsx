import React, { useMemo } from "react";
import { FileCode2, FilePlus2, ShieldCheck } from "lucide-react";
import { parseUnifiedDiff } from "../lib/diff";
import type { GitDiffInfo } from "../types/vidar";

interface DiffViewerProps {
  diffInfo: GitDiffInfo | null;
  loading?: boolean;
  enablingGit?: boolean;
  onEnableVersionProtection?: () => void;
}

export const DiffViewer: React.FC<DiffViewerProps> = ({
  diffInfo,
  loading,
  enablingGit,
  onEnableVersionProtection,
}) => {
  const sections = useMemo(
    () => (diffInfo?.diff ? parseUnifiedDiff(diffInfo.diff) : []),
    [diffInfo?.diff]
  );

  if (loading) {
    return (
      <div className="muted-text" style={{ padding: "28px 0", textAlign: "center" }}>
        正在读取当前工作区改动对比…
      </div>
    );
  }

  if (!diffInfo || !diffInfo.isGitRepo) {
    return (
      <div className="asset-item" style={{ padding: 18, gap: 10 }}>
        <div className="row-gap">
          <ShieldCheck size={16} style={{ color: "var(--accent)" }} />
          <strong style={{ fontSize: 13.5 }}>这个文件夹尚未开启「本地版本保护」</strong>
        </div>
        <div className="muted-text" style={{ fontSize: 13, lineHeight: 1.6 }}>
          不了解 Git 也没关系——开启后，每次 AI 修改你的代码或文档，这里都会清晰标出删了什么、加了什么；
          改偏了还能随时一键退回之前的版本。所有历史完全存在你的电脑本地，绝不上传。
        </div>
        {onEnableVersionProtection && (
          <div className="row-gap" style={{ paddingTop: 4 }}>
            <button
              type="button"
              className="btn btn-primary btn-sm"
              disabled={enablingGit}
              onClick={onEnableVersionProtection}
            >
              <ShieldCheck size={13} />
              {enablingGit ? "正在开启…" : "一键开启本地版本保护"}
            </button>
            <span className="muted-text" style={{ fontSize: 12 }}>
              也可以直接切到「文档预览」查看文件
            </span>
          </div>
        )}
      </div>
    );
  }

  const hasTrackedDiff = sections.length > 0;
  const hasUntracked = diffInfo.untrackedFiles.length > 0;

  if (!hasTrackedDiff && !hasUntracked) {
    return (
      <div className="muted-text" style={{ padding: "28px 0", textAlign: "center" }}>
        当前工作区相对基线 <code className="mono-text">{diffInfo.effectiveBaseRef || "HEAD"}</code>{" "}
        暂无改动。
      </div>
    );
  }

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
      {diffInfo.note && (
        <div className="muted-text" style={{ fontSize: 12 }}>
          {diffInfo.note}
        </div>
      )}

      {sections.map((sec) => (
        <div key={sec.filePath} className="diff-file-card">
          <div className="diff-file-header">
            <span className="row-gap" style={{ minWidth: 0 }}>
              <FileCode2 size={13} style={{ color: "var(--ink-muted)", flexShrink: 0 }} />
              <span className="truncate">{sec.filePath}</span>
            </span>
            <span className="row-gap" style={{ flexShrink: 0 }}>
              <span style={{ color: "var(--ok-fg)", fontWeight: 600 }}>+{sec.additions}</span>
              <span style={{ color: "var(--danger-fg)", fontWeight: 600 }}>-{sec.deletions}</span>
            </span>
          </div>
          <div className="diff-table-wrap">
            {sec.lines.map((ln, idx) => (
              <div key={idx} className={`diff-line ${ln.type}`}>
                <span className="diff-num">{ln.oldLine ?? ""}</span>
                <span className="diff-num">{ln.newLine ?? ""}</span>
                <span className="diff-sign">
                  {ln.type === "add" ? "+" : ln.type === "del" ? "-" : ln.type === "hunk" ? "…" : ""}
                </span>
                <span className="diff-code">{ln.content}</span>
              </div>
            ))}
          </div>
        </div>
      ))}

      {hasUntracked && (
        <div className="asset-item">
          <div className="row-gap" style={{ fontSize: 12.5, fontWeight: 600 }}>
            <FilePlus2 size={13} style={{ color: "var(--ok-fg)" }} />
            新增文件（{diffInfo.untrackedFiles.length}）
          </div>
          <div className="chip-list">
            {diffInfo.untrackedFiles.map((f) => (
              <span key={f} className="badge badge-ok mono-text">
                {f}
              </span>
            ))}
          </div>
        </div>
      )}

      {diffInfo.truncated && (
        <div className="muted-text" style={{ fontSize: 12 }}>
          差异内容较长，已按预算截断展示（原始 {diffInfo.totalChars} 字符）。
        </div>
      )}
    </div>
  );
};
