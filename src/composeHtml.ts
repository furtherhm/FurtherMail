import purify from "dompurify";
import { quotedHtml } from "./mailHtml";

export type InlineImage = { cid: string; mime: string; data: string };

const IMAGE_SRC = /^data:(image\/(?:png|jpeg|gif|webp|bmp));base64,([a-z0-9+/=\s]+)$/i;

const ALLOWED_TAGS = [
  "b",
  "strong",
  "i",
  "em",
  "u",
  "s",
  "strike",
  "del",
  "ins",
  "br",
  "p",
  "div",
  "span",
  "ul",
  "ol",
  "li",
  "blockquote",
  "a",
  "pre",
  "code",
  "h1",
  "h2",
  "h3",
  "hr",
  "img",
  "sub",
  "sup",
  "table",
  "thead",
  "tbody",
  "tfoot",
  "tr",
  "th",
  "td",
  "font",
  "center",
];

const ALLOWED_ATTR = [
  "href",
  "src",
  "alt",
  "title",
  "style",
  "width",
  "height",
  "align",
  "valign",
  "dir",
  "colspan",
  "rowspan",
  "cellpadding",
  "cellspacing",
  "border",
  "bgcolor",
  "color",
  "face",
  "size",
];

function sanitize(html: string) {
  return purify.sanitize(html, {
    ALLOWED_TAGS,
    ALLOWED_ATTR,
    ALLOW_DATA_ATTR: false,
    ALLOW_ARIA_ATTR: false,
  });
}

export function escapeHtml(text: string) {
  return text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

export function plainToHtml(text: string) {
  return escapeHtml(text).replace(/\r?\n/g, "<br>");
}

export function cleanPaste(html: string) {
  const box = document.createElement("div");
  box.innerHTML = sanitize(html);
  for (const img of Array.from(box.querySelectorAll("img"))) {
    const src = img.getAttribute("src")?.trim() || "";
    if (!IMAGE_SRC.test(src)) img.remove();
  }
  return box.innerHTML;
}

export function prepareReplyHtml(
  source: string,
  attachments: { cid: string | null; src: string | null }[],
) {
  return sanitize(quotedHtml(source, attachments));
}

const DEFAULT_EMAIL_FONT = '"Microsoft YaHei", "微软雅黑", sans-serif';

export function collectBody(html: string, text: string) {
  const box = document.createElement("div");
  box.innerHTML = sanitize(html);
  for (const link of box.querySelectorAll<HTMLAnchorElement>('a[href^="mailto:"]')) {
    if (link.textContent?.startsWith("@")) link.style.color = "#0064d9";
  }
  // Table cells should not inherit paragraph margins inside mail clients.
  for (const p of Array.from(box.querySelectorAll("td p, th p"))) {
    (p as HTMLElement).style.margin = "0";
  }
  // The composer default font is Microsoft YaHei; make it explicit for recipients.
  for (const child of Array.from(box.children)) {
    const el = child as HTMLElement;
    if (!el.style.fontFamily) el.style.fontFamily = DEFAULT_EMAIL_FONT;
  }
  const inline: InlineImage[] = [];
  for (const img of Array.from(box.querySelectorAll("img"))) {
    const src = img.getAttribute("src")?.trim() || "";
    const match = IMAGE_SRC.exec(src);
    if (!match) {
      img.remove();
      continue;
    }
    const mime = match[1].toLowerCase();
    const cid = `${crypto.randomUUID()}@furthermail.local`;
    inline.push({ cid, mime, data: match[2].replace(/\s+/g, "") });
    img.setAttribute("src", `cid:${cid}`);
  }
  const hasContent = !!box.textContent?.trim() || inline.length > 0;
  return {
    html: hasContent ? box.innerHTML : "",
    text:
      text.replace(/\u00a0/g, " ").trimEnd() ||
      (inline.length ? "（内嵌图片）" : ""),
    inline,
  };
}