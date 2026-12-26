export type DiffLineKind = "file" | "hunk" | "add" | "del" | "context" | "meta";

export interface ParsedDiffLine {
  kind: DiffLineKind;
  text: string;
  oldLine: number | null;
  newLine: number | null;
}

export interface ParsedDiffFile {
  path: string;
  lines: ParsedDiffLine[];
}

export interface SplitRow {
  left: ParsedDiffLine | null;
  right: ParsedDiffLine | null;
}

const HUNK_HEADER_RE = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/;

export function parseUnifiedDiff(raw: string): ParsedDiffFile[] {
  if (!raw.trim()) return [];
  const rawLines = raw.split(/\r?\n/);
  const files: ParsedDiffFile[] = [];
  let current: ParsedDiffFile | null = null;
  let oldNum = 0;
  let newNum = 0;

  for (const line of rawLines) {
    if (line.startsWith("diff --git ")) {
      const match = / b\/(.+)$/.exec(line);
      current = { path: match ? match[1] : line.slice("diff --git ".length), lines: [] };
      files.push(current);
      current.lines.push({ kind: "file", text: line, oldLine: null, newLine: null });
      continue;
    }

    if (!current) {
      if (line.startsWith("... [diff truncated")) {
        current = { path: "(truncated)", lines: [] };
        files.push(current);
      } else {
        current = { path: "diff", lines: [] };
        files.push(current);
      }
    }

    if (line.startsWith("@@ ")) {
      const match = HUNK_HEADER_RE.exec(line);
      if (match) {
        oldNum = Number.parseInt(match[1], 10);
        newNum = Number.parseInt(match[2], 10);
      }
      current.lines.push({ kind: "hunk", text: line, oldLine: null, newLine: null });
    } else if (
      line.startsWith("index ") ||
      line.startsWith("--- ") ||
      line.startsWith("+++ ") ||
      line.startsWith("new file mode ") ||
      line.startsWith("deleted file mode ") ||
      line.startsWith("similarity index ") ||
      line.startsWith("rename from ") ||
      line.startsWith("rename to ") ||
      line.startsWith("\\ No newline") ||
      line.startsWith("... [diff truncated")
    ) {
      current.lines.push({ kind: "meta", text: line, oldLine: null, newLine: null });
    } else if (line.startsWith("+")) {
      current.lines.push({ kind: "add", text: line, oldLine: null, newLine: newNum });
      newNum += 1;
    } else if (line.startsWith("-")) {
      current.lines.push({ kind: "del", text: line, oldLine: oldNum, newLine: null });
      oldNum += 1;
    } else {
      current.lines.push({ kind: "context", text: line, oldLine: oldNum, newLine: newNum });
      oldNum += 1;
      newNum += 1;
    }
  }

  return files;
}

export function buildSplitRows(lines: ParsedDiffLine[]): SplitRow[] {
  const rows: SplitRow[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];
    if (line.kind === "file" || line.kind === "hunk" || line.kind === "meta") {
      rows.push({ left: line, right: line });
      i += 1;
      continue;
    }

    if (line.kind === "del") {
      const dels: ParsedDiffLine[] = [];
      const adds: ParsedDiffLine[] = [];
      while (i < lines.length && lines[i].kind === "del") {
        dels.push(lines[i]);
        i += 1;
      }
      while (i < lines.length && lines[i].kind === "add") {
        adds.push(lines[i]);
        i += 1;
      }
      const maxLen = Math.max(dels.length, adds.length);
      for (let k = 0; k < maxLen; k += 1) {
        rows.push({ left: dels[k] ?? null, right: adds[k] ?? null });
      }
      continue;
    }

    if (line.kind === "add") {
      rows.push({ left: null, right: line });
      i += 1;
      continue;
    }

    rows.push({ left: line, right: line });
    i += 1;
  }

  return rows;
}

export function shortSha(sha: string | null | undefined): string {
  if (!sha) return "none";
  return sha.slice(0, 8);
}
