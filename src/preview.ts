type FileInfo = { name: string; image?: boolean; category?: string };
export type PreviewFile = FileInfo & {
  id: number;
  index: number;
  src?: string | null;
};
export function fileKind(f: FileInfo) {
  if (f.image || f.category === "图片") return "image";
  switch (f.name.match(/\.([^.]+)$/)?.[1].toLowerCase()) {
    case "pdf":
      return "pdf";
    case "docx":
      return "word";
    case "xls":
    case "xlsx":
    case "xlsm":
      return "excel";
    case "csv":
    case "tsv":
      return "csv";
    case "txt":
    case "json":
    case "log":
    case "xml":
    case "ini":
    case "sql":
      return "text";
    default:
      return "";
  }
}
export const canPreview = (f: FileInfo) => !!fileKind(f);
export type Grid = { rows: string[][]; merges: number[][]; truncated: boolean };
export type Workbook = { names: string[]; grid: Grid };
export type WordData = {
  document: string;
  rels: string;
  media: Record<string, string>;
};
export function bytesOf(s: string) {
  const bin = atob(s);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return bytes;
}
export function decode(raw: Uint8Array, encoding: string) {
  if (encoding !== "auto") return new TextDecoder(encoding).decode(raw);
  if (raw[0] === 255 && raw[1] === 254)
    return new TextDecoder("utf-16le").decode(raw);
  if (raw[0] === 254 && raw[1] === 255)
    return new TextDecoder("utf-16be").decode(raw);
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(raw);
  } catch {
    return new TextDecoder("gb18030").decode(raw);
  }
}

// Format without converting numeric identifiers to JavaScript numbers.
export function prettyJSON(text: string) {
  JSON.parse(text);
  let out = "",
    quoted = false,
    escape = false,
    indent = 0,
    prev = "";
  for (const ch of text) {
    if (quoted) {
      out += ch;
      if (!escape && ch === '"') quoted = false;
      escape = !escape && ch === "\\";
      continue;
    }
    if (/\s/.test(ch)) continue;
    const close = ch === "]" || ch === "}";
    if (close) indent--;
    if (
      (close || prev === "[" || prev === "{" || prev === ",") &&
      !(close && (prev === "[" || prev === "{"))
    )
      out += "\n" + "  ".repeat(indent);
    if (ch === "[" || ch === "{") indent++;
    if (indent > 80 || out.length > 4_000_000) return text;
    if (ch === '"') quoted = true;
    out += ch === ":" ? ": " : ch;
    prev = ch;
  }
  return out;
}

export async function csvGrid(text: string, tsv: boolean): Promise<Grid> {
  const papa = (await import("papaparse")).default;
  const grid: Grid = { rows: [], merges: [], truncated: false };
  let count = 0;
  papa.parse<string[]>(text, {
    delimiter: tsv ? "\t" : ",",
    skipEmptyLines: false,
    step({ data }, parser) {
      if (grid.rows.length >= 20000 || (count += data.length) > 500000) {
        grid.truncated = true;
        parser.abort();
        return;
      }
      if (data.length > 256) grid.truncated = true;
      grid.rows.push(data.slice(0, 256));
    },
  });
  return grid;
}
