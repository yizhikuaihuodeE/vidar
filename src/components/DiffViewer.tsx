import React, { useMemo, useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  FileCode2,
  FilePlus2,
  Folder,
  Search,
  ShieldCheck,
} from "lucide-react";
import { parseUnifiedDiff } from "../lib/diff";
import type { GitDiffInfo } from "../types/vidar";

interface DiffViewerProps {
  diffInfo: GitDiffInfo | null;
  loading?: boolean;
  enablingGit?: boolean;
  onEnableVersionProtection?: () => void;
}

interface UntrackedGroup {
  dir: string;
  files: string[];
}

export const DiffViewer: React.FC<DiffViewerProps> = ({
  diffInfo,
  loading,
  enablingGit,
  onEnableVersionProtection,
}) => {
  const [untrackedQuery, setUntrackedQuery] = useState("");
  const [expandedDirs, setExpandedDirs] = useState<Record<string, boolean>>({});
  const [dirLimits, setDirLimits] = useState<Record<string, number>>({});

  const sections = useMemo(
    () => (diffInfo?.diff ? parseUnifiedDiff(diffInfo.diff) : []),
    [diffInfo?.diff]
  );

  // 将大量新增文件按顶层/二级目录聚合，彻底解决 1369 个资源文件刷屏卡顿问题
  const untrackedGroups = useMemo<UntrackedGroup[]>(() => {
    const raw = diffInfo?.untrackedFiles ?? [];
    const q = untrackedQuery.trim().toLowerCase();
    const filtered = q ? raw.filter((f) => f.toLowerCase().includes(q)) : raw;
    const map = new Map<string, string[]>();
    for (const f of filtered) {
      const parts = f.split("/");
      const groupKey =
        parts.length >= 3
          ? `${parts[0]}/${parts[1]}/`
          : parts.length === 2
            ? `${parts[0]}/`
            : "(根目录)";
      const bucket = map.get(groupKey);
      if (bucket) {
        bucket.push(f);
      } else {
        map.set(groupKey, [f]);
      }
    }
    return Array.from(map.entries())
      .map(([dir, files]) => ({ dir, files }))
      .sort((a, b) => b.files.length - a.files.length);
  }, [diffInfo?.untrackedFiles, untrackedQuery]);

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
          开启后，每次改动都会清晰标出前后差异并支持随时回滚；所有历史完全保存在本地，绝不上传。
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
          </div>
        )}
      </div>
    );
  }

  const hasTrackedDiff = sections.length > 0;
  const totalUntracked = diffInfo.untrackedFiles.length;
  const hasUntracked = totalUntracked > 0;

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
        <div className="asset-item" style={{ gap: 10 }}>
          <div className="row-between">
            <div className="row-gap" style={{ fontSize: 12.5, fontWeight: 600 }}>
              <FilePlus2 size={13} style={{ color: "var(--ok-fg)" }} />
              新增未跟踪文件（共 {totalUntracked} 个，按目录折叠）
            </div>
            {totalUntracked > 12 && (
              <div className="row-gap" style={{ maxWidth: 240, flex: 1 }}>
                <Search size={12} style={{ color: "var(--ink-muted)" }} />
                <input
                  className="field-input"
                  style={{ padding: "4px 8px", fontSize: 12 }}
                  placeholder="过滤文件名…"
                  value={untrackedQuery}
                  onChange={(e) => setUntrackedQuery(e.target.value)}
                />
              </div>
            )}
          </div>

          <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
            {untrackedGroups.map((grp) => {
              const autoOpen = totalUntracked <= 15 && grp.files.length <= 15;
              const isOpen = expandedDirs[grp.dir] ?? autoOpen;
              const limit = dirLimits[grp.dir] ?? 40;
              const visibleFiles = grp.files.slice(0, limit);
              const remaining = grp.files.length - visibleFiles.length;

              return (
                <div
                  key={grp.dir}
                  style={{
                    border: "1px solid var(--border)",
                    borderRadius: "var(--radius-sm)",
                    background: "var(--bg-surface)",
                  }}
                >
                  <button
                    type="button"
                    className="btn btn-ghost"
                    style={{
                      width: "100%",
                      justifyContent: "space-between",
                      height: 32,
                      padding: "0 10px",
                      border: "none",
                    }}
                    onClick={() =>
                      setExpandedDirs((prev) => ({ ...prev, [grp.dir]: !isOpen }))
                    }
                  >
                    <span className="row-gap" style={{ minWidth: 0 }}>
                      {isOpen ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
                      <Folder size={13} style={{ color: "var(--accent)" }} />
                      <span className="mono-text truncate">{grp.dir}</span>
                    </span>
                    <span className="badge badge-ok">{grp.files.length} 个文件</span>
                  </button>

                  {isOpen && (
                    <div style={{ padding: "8px 10px 10px", borderTop: "1px solid var(--border)" }}>
                      <div className="chip-list">
                        {visibleFiles.map((f) => (
                          <span key={f} className="badge mono-text">
                            {f}
                          </span>
                        ))}
                      </div>
                      {remaining > 0 && (
                        <button
                          type="button"
                          className="btn btn-sm"
                          style={{ marginTop: 8 }}
                          onClick={() =>
                            setDirLimits((prev) => ({ ...prev, [grp.dir]: limit + 50 }))
                          }
                        >
                          再展开 50 个（剩余 {remaining} 个）
                        </button>
                      )}
                    </div>
                  )}
                </div>
              );
            })}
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
