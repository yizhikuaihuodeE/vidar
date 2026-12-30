import React from "react";
import {
  CheckCircle2,
  FolderOpen,
  Code2,
  FileText,
  ThumbsUp,
  MessageSquarePlus,
  ShieldCheck,
  RotateCcw,
  PlusCircle,
  Flame,
  PlayCircle,
} from "lucide-react";
import type { DocFileInfo, SwarmRunResult, WorkerRunResult } from "../types/vidar";

export interface DeliveryPayload {
  historyId?: string;
  kind: "single" | "swarm";
  accepted: boolean;
  ok: boolean;
  cancelled: boolean;
  title: string;
  meta: string;
  goal?: string;
  summary: string;
  howToUse?: string;
  highlights: string[];
  changedFiles: string[];
  snapshotRef: string | null;
  error: string | null;
  singleRun?: WorkerRunResult;
  swarmRun?: SwarmRunResult;
}

interface DeliveryReportCardProps {
  delivery: DeliveryPayload;
  docFiles: DocFileInfo[];
  isGitRepo: boolean;
  busy: boolean;
  onAccept: () => void;
  onGoRevision: () => void;
  onGoCrossReview: () => void;
  onOpenFolder: () => void;
  onPreviewDiff: () => void;
  onPreviewFile: (relPath: string) => void;
  onRestoreSnapshot: (snapshotRef: string) => void;
  onStartNewTask: () => void;
}

export const DeliveryReportCard: React.FC<DeliveryReportCardProps> = ({
  delivery,
  docFiles,
  isGitRepo,
  busy,
  onAccept,
  onGoRevision,
  onGoCrossReview,
  onOpenFolder,
  onPreviewDiff,
  onPreviewFile,
  onRestoreSnapshot,
  onStartNewTask,
}) => {
  const describeFile = (relPath: string) => {
    const found = docFiles.find((d) => d.relPath === relPath);
    return found ? found.displayTitle : relPath.split("/").pop() || relPath;
  };

  return (
    <section
      className={`paper-card delivery-card ${delivery.accepted ? "accepted" : ""}`}
      aria-label="交付成果汇报"
    >
      <div className="paper-card-header" style={{ background: delivery.accepted ? "var(--ok-bg)" : "var(--bg-subtle)" }}>
        <div className="row-gap">
          {delivery.accepted ? (
            <span className="badge badge-ok">
              <CheckCircle2 size={12} />
              已确认满意结项
            </span>
          ) : delivery.ok ? (
            <span className="badge badge-ok">
              {delivery.kind === "swarm" ? <Flame size={12} /> : <CheckCircle2 size={12} />}
              {delivery.title}
            </span>
          ) : delivery.cancelled ? (
            <span className="badge badge-warn">已手动停止</span>
          ) : (
            <span className="badge badge-danger">执行未完成</span>
          )}
          <span className="muted-text" style={{ fontSize: 12 }}>
            {delivery.meta}
          </span>
        </div>

        <div className="row-gap">
          <button type="button" className="btn btn-sm" onClick={onOpenFolder}>
            <FolderOpen size={12} />
            打开项目文件夹
          </button>
          {isGitRepo && delivery.changedFiles.length > 0 && (
            <button type="button" className="btn btn-sm" onClick={onPreviewDiff}>
              <Code2 size={12} />
              查看改动对比
            </button>
          )}
          {delivery.snapshotRef && (
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => onRestoreSnapshot(delivery.snapshotRef!)}
            >
              <RotateCcw size={12} />
              回滚快照
            </button>
          )}
        </div>
      </div>

      <div className="paper-card-body" style={{ display: "flex", flexDirection: "column", gap: 14 }}>
        {delivery.goal && (
          <div className="muted-text" style={{ fontSize: 12.5 }}>
            <strong>当时目标：</strong>
            {delivery.goal}
          </div>
        )}

        {delivery.error ? (
          <div className="alert-banner">{delivery.error}</div>
        ) : (
          <div>
            <div style={{ fontSize: 12.5, fontWeight: 600, color: "var(--ink-secondary)", marginBottom: 4 }}>
              做了什么
            </div>
            <div style={{ fontSize: 14, lineHeight: 1.7, color: "var(--ink-primary)" }}>
              {delivery.summary}
            </div>
          </div>
        )}

        {/* 怎么使用：直接告诉用户怎么打开、运行或使用刚做完的成果 */}
        {delivery.ok && (
          <div
            className="asset-item"
            style={{
              background: "var(--accent-soft)",
              borderColor: "var(--accent-border)",
              padding: "12px 14px",
              gap: 6,
            }}
          >
            <div
              className="row-gap"
              style={{ fontSize: 12.5, fontWeight: 600, color: "var(--accent)" }}
            >
              <PlayCircle size={14} />
              怎么使用
            </div>
            <div
              style={{
                fontSize: 13.5,
                lineHeight: 1.7,
                color: "var(--ink-primary)",
                whiteSpace: "pre-line",
              }}
            >
              {delivery.howToUse?.trim()
                ? delivery.howToUse.trim()
                : "点击下方改动文件即可直接阅览内容；或点击右上角「打开项目文件夹」直接查看、运行刚生成的产物。"}
            </div>
          </div>
        )}

        {/* 蜂群多通道成果要点 */}
        {delivery.highlights.length > 0 && (
          <div className="asset-item" style={{ background: "var(--bg-canvas)" }}>
            <div style={{ fontSize: 12, fontWeight: 600, color: "var(--ink-secondary)" }}>
              各子代理协同战报
            </div>
            <ul style={{ margin: "2px 0 0", paddingLeft: 18, fontSize: 13, lineHeight: 1.65 }}>
              {delivery.highlights.map((h, i) => (
                <li key={i}>{h}</li>
              ))}
            </ul>
          </div>
        )}

        {/* 改动与产出的文件（展示中文说明，点击直接按需预览） */}
        {delivery.changedFiles.length > 0 && (
          <div>
            <div className="muted-text" style={{ fontSize: 12, marginBottom: 6 }}>
              本次改动的文件（点击可直接预览内容）：
            </div>
            <div className="chip-list">
              {delivery.changedFiles.map((f) => (
                <button
                  key={f}
                  type="button"
                  className="btn btn-sm"
                  style={{ height: "auto", padding: "5px 10px" }}
                  onClick={() => onPreviewFile(f)}
                  title={f}
                >
                  <FileText size={12} style={{ color: "var(--accent)" }} />
                  <span>{describeFile(f)}</span>
                  <span className="mono-text muted-text" style={{ fontSize: 11 }}>
                    {f.split("/").pop()}
                  </span>
                </button>
              ))}
            </div>
          </div>
        )}

        {/* 清晰下一步动作：防止用户迷茫误点重跑烧 Token */}
        <div
          className="row-between"
          style={{ paddingTop: 12, borderTop: "1px solid var(--border)" }}
        >
          {delivery.accepted ? (
            <>
              <span style={{ fontSize: 13, color: "var(--ok-fg)", fontWeight: 500 }}>
                所有改动已稳妥保存在你的项目目录里，可以放心开始下一件事。
              </span>
              <div className="row-gap">
                <button type="button" className="btn btn-sm" onClick={onGoCrossReview} disabled={busy}>
                  <ShieldCheck size={13} />
                  可选：让检查者体检一下
                </button>
                <button type="button" className="btn btn-primary btn-sm" onClick={onStartNewTask}>
                  <PlusCircle size={13} />
                  开启下一项新任务
                </button>
              </div>
            </>
          ) : (
            <>
              <div className="row-gap">
                {delivery.ok && (
                  <button
                    type="button"
                    className="btn btn-ok"
                    disabled={busy}
                    onClick={onAccept}
                  >
                    <ThumbsUp size={14} />
                    我很满意，确认验收
                  </button>
                )}
                <button
                  type="button"
                  className="btn"
                  disabled={busy}
                  onClick={onGoRevision}
                >
                  <MessageSquarePlus size={14} />
                  提修改意见（干净返工）
                </button>
                <button
                  type="button"
                  className="btn"
                  disabled={busy}
                  onClick={onGoCrossReview}
                >
                  <ShieldCheck size={14} />
                  请检查者把关
                </button>
              </div>
              <button
                type="button"
                className="btn btn-ghost btn-sm"
                onClick={onStartNewTask}
              >
                下达全新任务
              </button>
            </>
          )}
        </div>
      </div>
    </section>
  );
};
