import React, { useMemo } from "react";
import { marked } from "marked";

interface MarkdownBlockProps {
  content: string;
  className?: string;
}

function sanitizeHtml(html: string): string {
  return html
    .replace(/<script[\s\S]*?>[\s\S]*?<\/script>/gi, "")
    .replace(/<iframe[\s\S]*?>[\s\S]*?<\/iframe>/gi, "")
    .replace(/\son[a-z]+\s*=\s*("[^"]*"|'[^']*'|[^\s>]+)/gi, "");
}

/** 统一安全 Markdown 渲染器，彻底解决对话与卡片里裸露 ** 星号的问题。 */
export const MarkdownBlock: React.FC<MarkdownBlockProps> = ({ content, className = "" }) => {
  const html = useMemo(() => {
    if (!content.trim()) return "";
    const parsed = marked.parse(content, { async: false, gfm: true, breaks: true }) as string;
    return sanitizeHtml(parsed);
  }, [content]);

  if (!html) return null;

  return (
    <div
      className={`markdown-sheet markdown-inline ${className}`.trim()}
      dangerouslySetInnerHTML={{ __html: html }}
    />
  );
};
