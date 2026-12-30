import React from "react";
import { X, Code2, BookOpen } from "lucide-react";
import type { DocFileInfo, GitDiffInfo } from "../types/vidar";
import { DiffViewer } from "./DiffViewer";
import { MarkdownPreview } from "./MarkdownPreview";

interface PreviewModalProps {
  mode: "diff" | "doc";
  diffInfo: GitDiffInfo | null;
  diffLoading: boolean;
  enablingGit: boolean;
  docFiles: DocFileInfo[];
  selectedDocPath: string;
  selectedDocContent: string;
  docLoading: boolean;
  docError: string | null;
  onChangeMode: (mode: "diff" | "doc") => void;
  onSelectDoc: (relPath: string) => void;
  onEnableVersionProtection: () => void;
  onClose: () => void;
}

export const PreviewModal: React.FC<PreviewModalProps> = ({
  mode,
  diffInfo,
  diffLoading,
  enablingGit,
  docFiles,
  selectedDocPath,
  selectedDocContent,
  docLoading,
  docError,
  onChangeMode,
  onSelectDoc,
  onEnableVersionProtection,
  onClose,
}) => {
  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-dialog"
        style={{ maxWidth: 880 }}
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-modal="true"
        aria-label="项目改动与文档按需预览"
      >
        <div className="paper-card-header">
          <div className="segmented" role="tablist">
            <button
              type="button"
              role="tab"
              aria-selected={mode === "diff"}
              className={`segmented-item ${mode === "diff" ? "active" : ""}`}
              onClick={() => onChangeMode("diff")}
            >
              <Code2 size={13} />
              代码改动对比
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={mode === "doc"}
              className={`segmented-item ${mode === "doc" ? "active" : ""}`}
              onClick={() => onChangeMode("doc")}
            >
              <BookOpen size={13} />
              文档与文件预览
            </button>
          </div>
          <button
            type="button"
            className="btn btn-ghost btn-icon"
            onClick={onClose}
            aria-label="关闭预览"
          >
            <X size={16} />
          </button>
        </div>

        <div className="paper-card-body">
          {mode === "diff" ? (
            <DiffViewer
              diffInfo={diffInfo}
              loading={diffLoading}
              enablingGit={enablingGit}
              onEnableVersionProtection={onEnableVersionProtection}
            />
          ) : (
            <MarkdownPreview
              docFiles={docFiles}
              selectedPath={selectedDocPath}
              content={selectedDocContent}
              loading={docLoading}
              error={docError}
              onSelectFile={onSelectDoc}
            />
          )}
        </div>
      </div>
    </div>
  );
};
