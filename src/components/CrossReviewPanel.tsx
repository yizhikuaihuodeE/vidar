import React, { useState } from "react";
import { ShieldCheck, ArrowRightCircle, AlertOctagon, Lightbulb, CheckCircle2 } from "lucide-react";
import type { CrossReviewResult } from "../types/vidar";

interface CrossReviewPanelProps {
  reviewerName: string;
  reviewResult: CrossReviewResult | null;
  busy: boolean;
  onRunCrossReview: (extraInstruction: string) => void;
  onPromoteToRevision: (text: string) => void;
}

export const CrossReviewPanel: React.FC<CrossReviewPanelProps> = ({
  reviewerName,
  reviewResult,
  busy,
  onRunCrossReview,
  onPromoteToRevision,
}) => {
  const [focusNote, setFocusNote] = useState("");

  const blockers = reviewResult?.findings.filter((f) => f.severity === "blocker") ?? [];
  const suggestions = reviewResult?.findings.filter((f) => f.severity === "suggestion") ?? [];
  const verified = reviewResult?.findings.filter((f) => f.severity === "verified") ?? [];

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
      <div className="row-gap">
        <input
          className="field-input"
          style={{ flex: 1, minWidth: 200 }}
          placeholder="可选：补充本次审查重点（如 边界异常处理、中文文档逻辑连贯性）"
          value={focusNote}
          onChange={(e) => setFocusNote(e.target.value)}
        />
        <button
          type="button"
          className="btn btn-primary"
          disabled={busy}
          onClick={() => onRunCrossReview(focusNote)}
        >
          <ShieldCheck size={14} />
          {busy ? "独立审查中…" : `请 ${reviewerName} 独立审查 Diff`}
        </button>
      </div>

      {!reviewResult ? (
        <div className="muted-text" style={{ fontSize: 13 }}>
          检查者仅以只读方式审阅 <code className="mono-text">git diff</code>、
          <code className="mono-text">TASK.md</code> 与 <code className="mono-text">DECISIONS.md</code>，
          绝不改动你的文件。发现问题后可一键转入下一轮干净修改单。
        </div>
      ) : !reviewResult.run.ok ? (
        <div className="alert-banner">
          <strong>审查未完成：</strong>
          {reviewResult.run.error || reviewResult.run.summary}
        </div>
      ) : (
        <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
          <div className="row-between">
            <div className="row-gap">
              <span className="badge badge-danger">必须修复 {blockers.length}</span>
              <span className="badge badge-warn">优化建议 {suggestions.length}</span>
              <span className="badge badge-ok">已验证 {verified.length}</span>
            </div>
            <span className="muted-text" style={{ fontSize: 12 }}>
              基线 {reviewResult.baseRef} · 耗时 {reviewResult.run.durationSec}s
            </span>
          </div>

          {blockers.map((item, idx) => (
            <div
              key={`b-${idx}`}
              className="asset-item"
              style={{
                background: "var(--danger-bg)",
                borderColor: "var(--danger-border)",
              }}
            >
              <div className="row-between">
                <span className="row-gap" style={{ color: "var(--danger-fg)", fontWeight: 600, fontSize: 12.5 }}>
                  <AlertOctagon size={14} />
                  必须修复（Blocker）
                </span>
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => onPromoteToRevision(item.text)}
                >
                  <ArrowRightCircle size={12} />
                  转入修改单
                </button>
              </div>
              <div style={{ fontSize: 13 }}>{item.text}</div>
            </div>
          ))}

          {suggestions.map((item, idx) => (
            <div
              key={`s-${idx}`}
              className="asset-item"
              style={{
                background: "var(--warn-bg)",
                borderColor: "var(--warn-border)",
              }}
            >
              <div className="row-between">
                <span className="row-gap" style={{ color: "var(--warn-fg)", fontWeight: 600, fontSize: 12.5 }}>
                  <Lightbulb size={14} />
                  优化建议（Suggestion）
                </span>
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => onPromoteToRevision(item.text)}
                >
                  <ArrowRightCircle size={12} />
                  转入修改单
                </button>
              </div>
              <div style={{ fontSize: 13 }}>{item.text}</div>
            </div>
          ))}

          {verified.map((item, idx) => (
            <div
              key={`v-${idx}`}
              className="asset-item"
              style={{
                background: "var(--ok-bg)",
                borderColor: "var(--ok-border)",
              }}
            >
              <span className="row-gap" style={{ color: "var(--ok-fg)", fontWeight: 600, fontSize: 12.5 }}>
                <CheckCircle2 size={14} />
                已验证达标
              </span>
              <div style={{ fontSize: 13 }}>{item.text}</div>
            </div>
          ))}

          {reviewResult.findings.length === 0 && reviewResult.reportMarkdown && (
            <pre
              className="mono-text"
              style={{
                margin: 0,
                padding: 14,
                borderRadius: "var(--radius-md)",
                background: "var(--bg-canvas)",
                border: "1px solid var(--border)",
                whiteSpace: "pre-wrap",
              }}
            >
              {reviewResult.reportMarkdown}
            </pre>
          )}
        </div>
      )}
    </div>
  );
};
