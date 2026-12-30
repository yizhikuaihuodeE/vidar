import { describe, expect, it } from "vitest";
import { parseUnifiedDiff } from "./diff";

describe("parseUnifiedDiff", () => {
  it("parses multiple file sections with line numbers and counts", () => {
    const raw = `diff --git a/src/a.ts b/src/a.ts
index 111..222 100644
--- a/src/a.ts
+++ b/src/a.ts
@@ -1,3 +1,4 @@
 const x = 1;
-const y = 2;
+const y = 3;
+const z = 4;
 export { x, y };
`;
    const sections = parseUnifiedDiff(raw);
    expect(sections).toHaveLength(1);
    expect(sections[0].filePath).toBe("src/a.ts");
    expect(sections[0].additions).toBe(2);
    expect(sections[0].deletions).toBe(1);
    expect(sections[0].lines.some((l) => l.type === "add" && l.content === "const z = 4;")).toBe(true);
  });

  it("returns empty array for blank diff", () => {
    expect(parseUnifiedDiff("   \n")).toEqual([]);
  });
});
