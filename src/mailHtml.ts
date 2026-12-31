import purify from "dompurify";

// Keep presentation markup inside the sandbox, never in the application DOM.
type InlineImage = { cid: string | null; src: string | null; image?: boolean };
function cidKey(value: string) {
  try {
    value = decodeURIComponent(value);
  } catch {
    /* Keep literal percent signs. */
  }
  return value.trim().replace(/^<|>$/g, "");
}
export function quotedHtml(
  source: string,
  attachments: InlineImage[] = [],
) {
  if (!source.trim()) return "";
  const parsed = new DOMParser().parseFromString(source, "text/html");
  const sources = new Map<string, string>();
  for (const { cid, src } of attachments) {
    if (cid && src) sources.set(cidKey(cid), src);
  }
  for (const img of Array.from(parsed.body.querySelectorAll("img"))) {
    const ref = img.getAttribute("src")?.trim() || "";
    const local = /^cid:/i.test(ref)
      ? sources.get(cidKey(ref.slice(4)))
      : undefined;
    if (!local) {
      img.remove();
      continue;
    }
    img.setAttribute("src", local);
  }
  return parsed.body.innerHTML;
}
export function renderMail(
  source: string,
  attachments: InlineImage[] = [],
  dark = false,
  inline?: Map<number, string | null>,
) {
  const root = purify.sanitize(source, {
    WHOLE_DOCUMENT: true,
    RETURN_DOM: true,
    ALLOWED_TAGS: [
      "html",
      "head",
      "style",
      "body",
      "img",
      "p",
      "br",
      "span",
      "div",
      "blockquote",
      "b",
      "strong",
      "i",
      "u",
      "em",
      "s",
      "del",
      "ins",
      "ul",
      "ol",
      "li",
      "dl",
      "dt",
      "dd",
      "h1",
      "h2",
      "h3",
      "h4",
      "h5",
      "h6",
      "hr",
      "table",
      "thead",
      "tbody",
      "tfoot",
      "tr",
      "th",
      "td",
      "caption",
      "colgroup",
      "col",
      "pre",
      "code",
      "a",
      "font",
      "center",
      "small",
      "big",
      "sup",
      "sub",
      "section",
      "article",
      "header",
      "footer",
      "wbr",
    ],
    ALLOWED_ATTR: [
      "class",
      "src",
      "alt",
      "id",
      "style",
      "lang",
      "dir",
      "align",
      "valign",
      "width",
      "height",
      "cellpadding",
      "cellspacing",
      "border",
      "bordercolor",
      "bgcolor",
      "color",
      "face",
      "size",
      "colspan",
      "rowspan",
      "span",
      "nowrap",
      "start",
      "type",
      "role",
      "media",
    ],
    ALLOW_DATA_ATTR: false,
    ALLOW_ARIA_ATTR: false,
  });
  const head = root?.querySelector("head");
  if (!root || !head) return "";
  let nextEmbedded = -1;
  const sources = new Map<string, number>();
  attachments.forEach((file, i) => {
    if (file.cid && !sources.has(cidKey(file.cid)) && (file.src || file.image))
      sources.set(cidKey(file.cid), i);
  });
  for (const img of root.querySelectorAll("img")) {
    const ref = img.getAttribute("src")?.trim() || "";
    const embedded = inline && /^data:image\/(png|jpeg|gif|webp|bmp);base64,[a-z0-9+/=\s]+$/i.test(ref);
    const index = embedded ? nextEmbedded-- :
      /^cid:/i.test(ref) ? sources.get(cidKey(ref.slice(4))) : undefined;
    const local = embedded ? ref : index === undefined ? null : attachments[index].src;
    if (index === undefined || (!local && !inline)) {
      img.remove();
      continue;
    }
    if (inline) {
      inline.set(index, local);
      const target = local ? img : document.createElement("button");
      if (!local) {
        target.textContent = "打开内嵌图片";
        img.replaceWith(target);
      }
      target.dataset.previewIndex = String(index);
      target.tabIndex = 0;
      target.title = "点击查看原图";
      target.setAttribute("role", "button");
      target.setAttribute("aria-label", img.alt || "查看原图");
      target.style.setProperty("cursor", "zoom-in", "important");
    }
    if (!local) continue;
    img.src = local;
    img.style.setProperty("max-width", "100%", "important");
    img.style.setProperty("height", "auto", "important");
  }
  const policy = document.createElement("meta");
  policy.httpEquiv = "Content-Security-Policy";
  policy.content =
    "default-src 'none'; img-src data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'";
  const defaults = document.createElement("style");
  defaults.textContent = `
    :where(body){margin:0;font:15px/1.7 'Segoe UI','Microsoft YaHei',sans-serif;overflow-wrap:anywhere}
    :where(table){max-width:100%;box-sizing:border-box}
    :where(pre){white-space:pre-wrap}
    button[data-preview-index]{font:14px system-ui;border:none;border-radius:8px;padding:7px 12px;background:#e3efff;color:#0056ac}
    [data-preview-index]:focus-visible{outline:2px solid #1682ee;outline-offset:2px}
  `;
  head.prepend(policy, defaults);
  if (dark) {
    const theme = document.createElement("style");
    theme.textContent = `
      html{color-scheme:dark;background:#1c1c1e!important}
      body{background:#1c1c1e!important;color:#f5f5f7!important}
      a{color:#79baff}
      pre,code{color:#f5f5f7}
      blockquote{color:#b4b4be}
      img{color-scheme:light}
    `;
    head.append(theme);
  }
  return "<!doctype html>" + root.outerHTML;
}
