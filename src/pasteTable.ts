import { escapeHtml } from "./composeHtml";

export type PastedTable = { html: string; rows: number; cols: number };

type CellStyle = Record<string, string>;

type RichCell = {
  text: string;
  colspan: number;
  rowspan: number;
  style: string;
  bgcolor: string;
};

type RichRow = { cells: RichCell[]; style: string };

const COLOR_WORDS: Record<string, string> = {
  windowtext: "#000000",
  buttontext: "#000000",
  captiontext: "#000000",
  highlight: "#ffff00",
};

function clampSpan(value: string | null) {
  const n = Number(value);
  return Number.isFinite(n) && n > 1 ? Math.min(50, Math.floor(n)) : 1;
}

function cellText(node: Node): string {
  let out = "";
  for (const child of Array.from(node.childNodes)) {
    if (child.nodeType === Node.TEXT_NODE) {
      out += child.textContent || "";
    } else if (child.nodeType === Node.ELEMENT_NODE) {
      const el = child as Element;
      const tag = el.tagName;
      if (tag === "BR") out += "\n";
      else if (tag === "SCRIPT" || tag === "STYLE" || tag === "IMG") continue;
      else {
        const before = out.length;
        out += cellText(child);
        if (/^(P|DIV|LI|TR|H[1-6])$/.test(tag) && out.length > before) {
          out += "\n";
        }
      }
    }
  }
  return out;
}

function tidyCell(text: string) {
  const lines = text
    .replace(/\u00a0/g, " ")
    .split("\n")
    .map((line) => line.replace(/[ \t]+/g, " ").trim())
    .filter((line, index, all) => {
      if (line) return true;
      if (index === 0 || index === all.length - 1) return false;
      return all[index - 1] !== "";
    });
  return lines.join("\n").replace(/\n+$/, "");
}

function safeValue(value: string) {
  const text = value
    .replace(/[\u0000-\u001f\u007f]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
  if (!text || text.length > 200) return "";
  if (/(url\s*\(|expression\s*\(|javascript|vbscript|@import|<|>|\\|`)/i.test(text)) {
    return "";
  }
  return text;
}

function normalizeColorWords(value: string) {
  return value.replace(
    /\b(windowtext|buttontext|captiontext|highlight)\b/gi,
    (word) => COLOR_WORDS[word.toLowerCase()] || word,
  );
}

function normalizeFontFamily(value: string) {
  const generic = new Set([
    "serif",
    "sans-serif",
    "monospace",
    "cursive",
    "fantasy",
    "system-ui",
    "ui-monospace",
    "emoji",
  ]);
  const names: string[] = [];
  for (const raw of value.split(",")) {
    const name = raw.trim().replace(/^['"]+|['"]+$/g, "").trim();
    if (!name) continue;
    if (!generic.has(name.toLowerCase()) && /\s/.test(name)) {
      names.push(`"${name}"`);
    } else {
      names.push(name);
    }
  }
  return names.join(", ");
}

function normalizeLength(value: string, units: string[]) {
  const match = /^([0-9]*\.?[0-9]+)\s*(pt|px|cm|mm|in|em|rem|%)$/i.exec(
    value.trim(),
  );
  if (!match) return "";
  const unit = match[2].toLowerCase();
  if (!units.includes(unit)) return "";
  const num = parseFloat(match[1]);
  if (!Number.isFinite(num) || num <= 0) return "";
  return `${Math.round(num * 100) / 100}${unit}`;
}

function attrLength(raw: string | null, unit: string) {
  if (!raw) return "";
  const value = raw.trim();
  if (/^[0-9]*\.?[0-9]+$/.test(value)) return `${value}${unit}`;
  return normalizeLength(value, ["pt", "px", "cm", "mm", "in"]);
}

function hexColor(value: string) {
  const match = /^#([0-9a-f]{6}|[0-9a-f]{3})$/i.exec(value.trim());
  if (!match) return "";
  const hex = match[1];
  const full =
    hex.length === 3
      ? hex
          .split("")
          .map((c) => c + c)
          .join("")
      : hex;
  return "#" + full.toUpperCase();
}

function parseDeclarations(text: string) {
  const out: CellStyle = {};
  const cleaned = text.replace(/\/\*[\s\S]*?\*\//g, "");
  for (const chunk of cleaned.split(";")) {
    const idx = chunk.indexOf(":");
    if (idx <= 0) continue;
    const prop = chunk.slice(0, idx).trim().toLowerCase();
    const raw = chunk.slice(idx + 1).trim();
    if (!prop || !raw) continue;
    if (prop.startsWith("mso-") || prop.startsWith("-mso-")) continue;
    const value = safeValue(raw);
    if (!value) continue;
    if (prop === "background") {
      const color = safeValue(normalizeColorWords(value));
      if (/^(#[0-9a-f]{3,8}|rgba?\([^)]*\)|[a-z]+)$/i.test(color)) {
        out["background-color"] = color;
      }
      continue;
    }
    if (prop === "font-family") {
      const family = normalizeFontFamily(value);
      if (family) out["font-family"] = family;
      continue;
    }
    if (prop === "font-size") {
      const size = normalizeLength(value, ["pt", "px", "em", "rem", "%"]);
      if (size) out["font-size"] = size;
      continue;
    }
    if (prop === "font-weight") {
      const weight = value.toLowerCase();
      if (/^(bold|bolder|lighter|normal|[1-9]00)$/.test(weight)) {
        out["font-weight"] = weight;
      }
      continue;
    }
    if (prop === "font-style") {
      const style = value.toLowerCase();
      if (style === "italic" || style === "oblique") out["font-style"] = style;
      continue;
    }
    if (prop === "text-decoration") {
      const deco = value.toLowerCase();
      if (/^(underline|line-through|overline)/.test(deco)) {
        out["text-decoration"] = deco;
      }
      continue;
    }
    if (prop === "color") {
      const color = safeValue(normalizeColorWords(value));
      if (color) out.color = color;
      continue;
    }
    if (prop === "background-color") {
      const color = safeValue(normalizeColorWords(value));
      if (color) out["background-color"] = color;
      continue;
    }
    if (prop === "text-align") {
      const align = value.toLowerCase();
      if (["left", "center", "right", "justify", "start", "end"].includes(align)) {
        out["text-align"] = align;
      }
      continue;
    }
    if (prop === "vertical-align") {
      const align = value.toLowerCase();
      if (["top", "middle", "bottom", "baseline"].includes(align)) {
        out["vertical-align"] = align;
      }
      continue;
    }
    if (prop === "white-space") {
      const space = value.toLowerCase();
      if (["normal", "nowrap", "pre", "pre-wrap", "pre-line"].includes(space)) {
        out["white-space"] = space;
      }
      continue;
    }
    if (prop === "width" || prop === "height") {
      const len = normalizeLength(value, ["pt", "px", "cm", "mm", "in", "em", "%"]);
      if (len) out[prop] = len;
      continue;
    }
    if (
      prop === "border" ||
      prop === "border-top" ||
      prop === "border-right" ||
      prop === "border-bottom" ||
      prop === "border-left"
    ) {
      const border = safeValue(normalizeColorWords(value));
      if (border) out[prop] = border;
      continue;
    }
    if (
      prop === "padding" ||
      prop === "padding-top" ||
      prop === "padding-right" ||
      prop === "padding-bottom" ||
      prop === "padding-left"
    ) {
      if (
        /^[0-9.]+\s*(pt|px|cm|mm|in|em|%)?(\s+[0-9.]+\s*(pt|px|cm|mm|in|em|%)?){0,3}$/i.test(
          value,
        )
      ) {
        out[prop] = value;
      }
      continue;
    }
    if (prop === "line-height") {
      const line =
        normalizeLength(value, ["pt", "px", "em", "%"]) ||
        (/^[0-9.]+$/.test(value) ? value : "");
      if (line) out["line-height"] = line;
      continue;
    }
  }
  return out;
}

type StyleRules = Map<string, CellStyle>;

function readStyleRules(doc: Document): StyleRules {
  const rules: StyleRules = new Map();
  for (const style of Array.from(doc.querySelectorAll("style"))) {
    const css = (style.textContent || "")
      .replace(/<!--|-->/g, "")
      .replace(/\/\*[\s\S]*?\*\//g, "");
    const ruleRe = /([^{}]+)\{([^{}]*)\}/g;
    let match: RegExpExecArray | null;
    while ((match = ruleRe.exec(css))) {
      const decls = parseDeclarations(match[2]);
      if (!Object.keys(decls).length) continue;
      for (const part of match[1].split(",")) {
        const selector = part.trim().toLowerCase();
        if (
          selector !== "td" &&
          selector !== "th" &&
          selector !== "tr" &&
          !/^\.[\w-]+$/.test(selector)
        ) {
          continue;
        }
        const key = selector.startsWith(".") ? selector.slice(1) : selector;
        rules.set(key, { ...(rules.get(key) || {}), ...decls });
      }
    }
  }
  return rules;
}

function elementDecls(el: Element, rules: StyleRules): CellStyle {
  const decls: CellStyle = {};
  const base = rules.get(el.tagName.toLowerCase());
  if (base) Object.assign(decls, base);
  const classes = (el.getAttribute("class") || "").split(/\s+/).filter(Boolean);
  for (const name of classes) {
    const rule = rules.get(name.toLowerCase());
    if (rule) Object.assign(decls, rule);
  }
  const inline = el.getAttribute("style");
  if (inline) Object.assign(decls, parseDeclarations(inline));
  return decls;
}

function styleString(decls: CellStyle) {
  return Object.entries(decls)
    .filter(([, value]) => value)
    .map(([key, value]) => `${key}:${value}`)
    .join(";");
}

function readColWidths(table: HTMLTableElement) {
  const widths: string[] = [];
  for (const col of Array.from(table.querySelectorAll("col"))) {
    if (col.closest("table") !== table) continue;
    const decls = parseDeclarations(col.getAttribute("style") || "");
    const width =
      decls.width ||
      attrLength(col.getAttribute("width"), "px") ||
      attrLength(col.getAttribute("style")?.match(/width\s*:\s*([^;]+)/i)?.[1] || "", "px");
    const span = Math.max(1, Math.min(100, Number(col.getAttribute("span")) || 1));
    for (let i = 0; i < span; i++) widths.push(width);
  }
  return widths;
}

function buildTable(
  rows: RichRow[],
  cols: number,
  tableStyle: string,
): PastedTable | null {
  if (!rows.length) return null;
  const body = rows
    .map(({ cells, style }) => {
      const tds = cells
        .map((cell) => {
          const spans =
            (cell.colspan > 1 ? ` colspan="${cell.colspan}"` : "") +
            (cell.rowspan > 1 ? ` rowspan="${cell.rowspan}"` : "");
          const bg = cell.bgcolor ? ` bgcolor="${cell.bgcolor}"` : "";
          const st = cell.style ? ` style="${escapeHtml(cell.style)}"` : "";
          const text = escapeHtml(cell.text).replace(/\n/g, "<br>");
          return `<td${spans}${bg}${st}><p>${text}</p></td>`;
        })
        .join("");
      const rowStyle = style ? ` style="${escapeHtml(style)}"` : "";
      return `<tr${rowStyle}>${tds}</tr>`;
    })
    .join("");
  const tableAttrs = `border="0" cellspacing="0" cellpadding="0"${
    tableStyle ? ` style="${escapeHtml(tableStyle)}"` : ""
  }`;
  return {
    html: `<table ${tableAttrs}><tbody>${body}</tbody></table>`,
    rows: rows.length,
    cols,
  };
}

function tableFromHtml(html: string): PastedTable | null {
  if (!/<table[\s>]/i.test(html)) return null;
  const doc = new DOMParser().parseFromString(html, "text/html");
  let best: HTMLTableElement | null = null;
  let bestCells = 0;
  for (const table of Array.from(doc.querySelectorAll("table"))) {
    const cells = table.querySelectorAll("td,th").length;
    if (cells > bestCells) {
      best = table;
      bestCells = cells;
    }
  }
  if (!best || !bestCells) return null;
  const rules = readStyleRules(doc);
  const colWidths = readColWidths(best);
  const tableDecls = elementDecls(best, rules);
  const rows: RichRow[] = [];
  let cols = 0;
  for (const row of Array.from(best.rows)) {
    const rowDecls = elementDecls(row, rules);
    const height =
      rowDecls.height || attrLength(row.getAttribute("height"), "px");
    const cells: RichCell[] = [];
    let column = 0;
    for (const cell of Array.from(row.cells)) {
      const decls = elementDecls(cell, rules);
      const colspan = clampSpan(cell.getAttribute("colspan"));
      const rowspan = clampSpan(cell.getAttribute("rowspan"));
      if (!decls.width) {
        const width = colWidths[column];
        if (width) decls.width = width;
      }
      if (!decls.height) {
        const cellHeight = attrLength(cell.getAttribute("height"), "px");
        if (cellHeight) decls.height = cellHeight;
      }
      const hasBorder =
        decls.border ||
        decls["border-top"] ||
        decls["border-right"] ||
        decls["border-bottom"] ||
        decls["border-left"];
      if (!hasBorder) decls.border = "none";
      const hasPadding =
        decls.padding ||
        decls["padding-top"] ||
        decls["padding-right"] ||
        decls["padding-bottom"] ||
        decls["padding-left"];
      if (!hasPadding) {
        decls.padding = "2px 4px";
      } else if (!decls.padding) {
        for (const side of [
          "padding-top",
          "padding-right",
          "padding-bottom",
          "padding-left",
        ]) {
          if (!decls[side]) decls[side] = "1px";
        }
      }
      if (!decls["white-space"]) decls["white-space"] = "normal";
      cells.push({
        text: tidyCell(cellText(cell)),
        colspan,
        rowspan,
        style: styleString(decls),
        bgcolor: hexColor(decls["background-color"] || ""),
      });
      column += colspan;
    }
    if (!cells.length) continue;
    cols = Math.max(cols, column);
    rows.push({
      cells,
      style: height ? `height:${height}` : "",
    });
  }
  if (!rows.length || !cols) return null;
  const width =
    tableDecls.width || attrLength(best.getAttribute("width"), "px");
  let tableStyle = "border-collapse:collapse";
  if (width) tableStyle += `;width:${width}`;
  const tableBg = hexColor(tableDecls["background-color"] || "");
  if (tableBg) tableStyle += `;background-color:${tableBg}`;
  return buildTable(rows, cols, tableStyle);
}

export function parseTsv(text: string): PastedTable | null {
  if (!text.trim()) return null;
  const rows: string[][] = [];
  let row: string[] = [];
  let field = "";
  let quoted = false;
  let index = 0;
  const pushField = () => {
    row.push(field);
    field = "";
  };
  const pushRow = () => {
    pushField();
    rows.push(row);
    row = [];
  };
  while (index < text.length) {
    const ch = text[index];
    if (quoted) {
      if (ch === '"') {
        if (text[index + 1] === '"') {
          field += '"';
          index += 2;
          continue;
        }
        quoted = false;
        index++;
        continue;
      }
      field += ch;
      index++;
      continue;
    }
    if (ch === '"' && field === "") {
      quoted = true;
      index++;
      continue;
    }
    if (ch === "\t") {
      pushField();
      index++;
      continue;
    }
    if (ch === "\r" && text[index + 1] === "\n") {
      index++;
      continue;
    }
    if (ch === "\n" || ch === "\r") {
      pushRow();
      index++;
      continue;
    }
    field += ch;
    index++;
  }
  if (field !== "" || row.length) pushRow();
  while (
    rows.length &&
    rows[rows.length - 1].every((cell) => cell.trim() === "")
  ) {
    rows.pop();
  }
  if (!rows.length) return null;
  const cols = Math.max(...rows.map((line) => line.length));
  if (cols < 2) return null;
  const rich: RichRow[] = rows.map((line) => {
    const padded = line.slice();
    while (padded.length < cols) padded.push("");
    return {
      cells: padded.map((value) => ({
        text: tidyCell(value),
        colspan: 1,
        rowspan: 1,
        style:
          "border:1px solid #b9c4d0;padding:6px 8px;white-space:normal;vertical-align:top",
        bgcolor: "",
      })),
      style: "",
    };
  });
  return buildTable(rich, cols, "border-collapse:collapse");
}

export function tableFromClipboard(html: string, text: string) {
  return tableFromHtml(html) ?? parseTsv(text);
}