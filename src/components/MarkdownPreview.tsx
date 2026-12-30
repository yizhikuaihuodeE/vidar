import React, { useMemo } from "react";
import { marked } from "marked";
import { FileText } from "lucide-react";
import type { DocFileInfo } from "../types/vidar";

interface MarkdownPreviewProps {
  docFiles: DocFileInfo[];
  selectedPath: string;
  content: string;
  loading?: boolean;
  error?: string | null;
  onSelectFile: (relPath: string) => void;
}

function sanitizeRenderedHtml(html: string): string {
  return html
    .replace(/<script[\s\S]*?>[\s\S]*?<\/script>/gi, "")
    .replace(/<iframe[\s\S]*?>[\s\S]*?<\/iframe>/gi, "")
    .replace(/\son[a-z]+\s*=\s*("[^"]*"|'[^']*'|[^\s>]+)/gi, "");
}

export const MarkdownPreview: React.FC<MarkdownPreviewProps> = ({
  docFiles,
  selectedPath,
  content,
  loading,
  error,
  onSelectFile,
}) => {
  const activeMeta = docFiles.find((f) => f.relPath === selectedPath);
  const isMarkdown = activeMeta?.isMarkdown ?? selectedPath.toLowerCase().endsWith(".md");

  const renderedHtml = useMemo(() => {
    if (!isMarkdown || !content) return "";
    const parsed = marked.parse(content, { async: false, gfm: true, breaks: true }) as string;
    return sanitizeRenderedHtml(parsed);
  }, [content, isMarkdown]);

  if (docFiles.length === 0) {
    return (
      <div className="muted-text" style={{ padding: "28px 0", textAlign: "center" }}>
        当前项目目录中暂无可预览的 Markdown 或文本文件。
      </div>
    );
  }

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
      <div className="row-between">
        <div className="row-gap" style={{ flex: 1, minWidth: 0 }}>
          <FileText size={14} style={{ color: "var(--accent)", flexShrink: 0 }} />
          <select
            className="field-input mono-text"
            style={{ padding: "6px 10px", maxWidth: 420 }}
            value={selectedPath}
            onChange={(e) => onSelectFile(e.target.value)}
            aria-label="选择要预览的项目文档"
          >
            {docFiles.map((f) => (
              <option key={f.relPath} value={f.relPath}>
                {f.displayTitle}（{f.name}）
              </option>
            ))}
          </select>
        </div>
        {activeMeta && (
          <span className="muted-text" style={{ fontSize: 12 }}>
            {(activeMeta.sizeBytes / 1024).toFixed(1)} KB
          </span>
        )}
      </div>

      {loading ? (
        <div className="muted-text" style={{ padding: "24px 0", textAlign: "center" }}>
          正在加载文件内容…
        </div>
      ) : error ? (
        <div className="alert-banner">{error}</div>
      ) : isMarkdown ? (
        <article
          className="markdown-sheet"
          style={{
            padding: "18px 20px",
            borderRadius: "var(--radius-md)",
            border: "1px solid var(--border)",
            background: "var(--bg-canvas)",
          }}
          dangerouslySetInnerHTML={{ __html: renderedHtml }}
        />
      ) : (
        <pre
          className="mono-text"
          style={{
            margin: 0,
            padding: 16,
            borderRadius: "var(--radius-md)",
            border: "1px solid var(--border)",
            background: "var(--bg-canvas)",
            overflowX: "auto",
            lineHeight: 1.6,
          }}
        >
          {content}
        </pre>
      )}
    </div>
  );
};
