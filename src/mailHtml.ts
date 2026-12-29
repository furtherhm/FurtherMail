import purify from "dompurify";

// Keep presentation markup inside the sandbox, never in the application DOM.
type InlineImage = { cid: string | null; src: string | null };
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
  const sources = new Map<string, string>();
  for (const { cid, src } of attachments) {
    if (cid && src) sources.set(cidKey(cid), src);
  }
  // Only bytes decoded from this message may reach the sandbox.
  for (const img of root.querySelectorAll("img")) {
    const ref = img.getAttribute("src")?.trim() || "";
    const local = /^cid:/i.test(ref) && sources.get(cidKey(ref.slice(4)));
    if (!local) {
      img.remove();
      continue;
    }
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
