import React, { useState } from "react";
import { Plus, Trash2, Sparkles, Lock, ThumbsUp } from "lucide-react";

interface ReviewComposerProps {
  builderName: string;
  reviewItems: string[];
  keepItems: string[];
  busy: boolean;
  onChangeReviewItems: (items: string[]) => void;
  onChangeKeepItems: (items: string[]) => void;
  onRunCleanRevision: () => void;
  onAcceptNoChanges: () => void;
}

export const ReviewComposer: React.FC<ReviewComposerProps> = ({
  builderName,
  reviewItems,
  keepItems,
  busy,
  onChangeReviewItems,
  onChangeKeepItems,
  onRunCleanRevision,
  onAcceptNoChanges,
}) => {
  const [newFix, setNewFix] = useState("");
  const [newKeep, setNewKeep] = useState("");

  const addFix = () => {
    const t = newFix.trim();
    if (!t) return;
    onChangeReviewItems([...reviewItems, t]);
    setNewFix("");
  };

  const addKeep = () => {
    const t = newKeep.trim();
    if (!t) return;
    onChangeKeepItems([...keepItems, t]);
    setNewKeep("");
  };

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
      {/* 满意直通车：如果对交付已经很满意，直接一键结项 */}
      <div
        className="asset-item"
        style={{
          flexDirection: "row",
          alignItems: "center",
          justifyContent: "space-between",
          background: "var(--ok-bg)",
          borderColor: "var(--ok-border)",
          padding: "10px 14px",
        }}
      >
        <div style={{ fontSize: 13 }}>
          <strong style={{ color: "var(--ok-fg)" }}>对当前结果已经很满意？</strong>
          <span className="muted-text" style={{ marginLeft: 8 }}>
            无需填写任何意见，直接确认结项即可。
          </span>
        </div>
        <button
          type="button"
          className="btn btn-ok btn-sm"
          disabled={busy}
          onClick={onAcceptNoChanges}
        >
          <ThumbsUp size={13} />
          没什么修改意见，非常满意
        </button>
      </div>

      <div className="muted-text">
        如果还有不满意的地方，把修改意见写在下方。点击返工后，Vidar 会新开一个
        <strong>空白上下文</strong>的执行人（{builderName}）严格按清单修改，彻底隔绝历史噪音。
      </div>

      {/* 必须修改项 */}
      <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
        <label style={{ fontSize: 13, fontWeight: 600 }}>需要修改的意见</label>
        <div className="row-gap">
          <input
            className="field-input"
            style={{ flex: 1, minWidth: 200 }}
            placeholder="例如：把第二段改得更精炼，或者修复空值时的错误提示"
            value={newFix}
            onChange={(e) => setNewFix(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                addFix();
              }
            }}
          />
          <button type="button" className="btn" onClick={addFix}>
            <Plus size={14} />
            添加
          </button>
        </div>

        {reviewItems.length > 0 && (
          <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
            {reviewItems.map((item, idx) => (
              <div
                key={`${idx}-${item}`}
                className="asset-item"
                style={{
                  flexDirection: "row",
                  alignItems: "center",
                  justifyContent: "space-between",
                  padding: "8px 11px",
                }}
              >
                <span style={{ fontSize: 13 }}>
                  <span className="badge badge-danger" style={{ marginRight: 8 }}>
                    必须修改
                  </span>
                  {item}
                </span>
                <button
                  type="button"
                  className="btn btn-ghost btn-sm"
                  onClick={() => onChangeReviewItems(reviewItems.filter((_, i) => i !== idx))}
                  aria-label="移除该修改意见"
                >
                  <Trash2 size={13} />
                </button>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* 已确认保留约束 */}
      <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
        <label className="row-gap" style={{ fontSize: 13, fontWeight: 600 }}>
          <Lock size={13} style={{ color: "var(--ok-fg)" }} />
          已确认保留（告诉新工人这部分别动）
        </label>
        <div className="row-gap">
          <input
            className="field-input"
            style={{ flex: 1, minWidth: 200 }}
            placeholder="可选：例如 保持现有章节结构与配色不变"
            value={newKeep}
            onChange={(e) => setNewKeep(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                addKeep();
              }
            }}
          />
          <button type="button" className="btn" onClick={addKeep}>
            <Plus size={14} />
            添加保留项
          </button>
        </div>

        {keepItems.length > 0 && (
          <div className="chip-list">
            {keepItems.map((item, idx) => (
              <span key={`${idx}-${item}`} className="badge badge-ok" style={{ padding: "4px 9px" }}>
                已保留：{item}
                <button
                  type="button"
                  onClick={() => onChangeKeepItems(keepItems.filter((_, i) => i !== idx))}
                  style={{
                    border: "none",
                    background: "transparent",
                    cursor: "pointer",
                    marginLeft: 4,
                    padding: 0,
                    color: "inherit",
                  }}
                  aria-label="移除保留项"
                >
                  ×
                </button>
              </span>
            ))}
          </div>
        )}
      </div>

      <div className="row-between" style={{ paddingTop: 6 }}>
        <span className="muted-text" style={{ fontSize: 12 }}>
          待修改 {reviewItems.length} 条 · 锁定保留 {keepItems.length} 条
        </span>
        <button
          type="button"
          className="btn btn-accent"
          disabled={busy || reviewItems.length === 0}
          onClick={onRunCleanRevision}
        >
          <Sparkles size={14} />
          {busy ? "干净工人执行中…" : `开启干净返工 (${builderName})`}
        </button>
      </div>
    </div>
  );
};
