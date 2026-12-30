export interface DiffLine {
  type: "add" | "del" | "context" | "hunk";
  oldLine: number | null;
  newLine: number | null;
  content: string;
}

export interface DiffFileSection {
  filePath: string;
  additions: number;
  deletions: number;
  lines: DiffLine[];
}

const HUNK_RE = /^@@\s+-(\d+)(?:,\d+)?\s+\+(\d+)(?:,\d+)?\s+@@/;

export function parseUnifiedDiff(rawDiff: string): DiffFileSection[] {
  if (!rawDiff.trim()) {
    return [];
  }

  const sections: DiffFileSection[] = [];
  let current: DiffFileSection | null = null;
  let oldNum = 0;
  let newNum = 0;

  for (const line of rawDiff.split(/\r?\n/)) {
    if (line.startsWith("diff --git ")) {
      if (current) {
        sections.push(current);
      }
      const match = line.match(/^diff --git a\/(.+?) b\/(.+)$/);
      const filePath = match ? match[2] : line.replace("diff --git ", "");
      current = { filePath, additions: 0, deletions: 0, lines: [] };
      continue;
    }

    if (!current) {
      continue;
    }

    if (
      line.startsWith("index ") ||
      line.startsWith("--- ") ||
      line.startsWith("+++ ") ||
      line.startsWith("new file mode") ||
      line.startsWith("deleted file mode")
    ) {
      continue;
    }

    const hunk = line.match(HUNK_RE);
    if (hunk) {
      oldNum = parseInt(hunk[1], 10);
      newNum = parseInt(hunk[2], 10);
      current.lines.push({
        type: "hunk",
        oldLine: null,
        newLine: null,
        content: line,
      });
      continue;
    }

    if (line.startsWith("+")) {
      current.additions += 1;
      current.lines.push({
        type: "add",
        oldLine: null,
        newLine: newNum++,
        content: line.slice(1),
      });
    } else if (line.startsWith("-")) {
      current.deletions += 1;
      current.lines.push({
        type: "del",
        oldLine: oldNum++,
        newLine: null,
        content: line.slice(1),
      });
    } else if (line.startsWith(" ")) {
      current.lines.push({
        type: "context",
        oldLine: oldNum++,
        newLine: newNum++,
        content: line.slice(1),
      });
    }
  }

  if (current) {
    sections.push(current);
  }
  return sections;
}
