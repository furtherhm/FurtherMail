// Translate email content segment by segment while keeping the HTML layout.
// Only text inside leaf block elements is replaced; images are kept as placeholders.
export type TranslateSegments = (
  segments: string[],
  subject: string,
) => Promise<{ subject: string; segments: string[] }>;

const BLOCK_TAGS = [
  "P",
  "DIV",
  "LI",
  "TD",
  "TH",
  "H1",
  "H2",
  "H3",
  "H4",
  "H5",
  "H6",
  "BLOCKQUOTE",
  "CAPTION",
  "DT",
  "DD",
  "CENTER",
  "SECTION",
  "ARTICLE",
  "HEADER",
  "FOOTER",
  "MAIN",
  "ASIDE",
  "FIGURE",
  "FIGCAPTION",
  "ADDRESS",
];
const BLOCK_SELECTOR = BLOCK_TAGS.join(",").toLowerCase();
const SKIP_SELECTOR = "pre,code,script,style,noscript,template,textarea,svg,math";
const LETTER = /\p{L}/u;
const TOKEN_SPLIT = /(⟦\d+⟧)/g;
const TOKEN_MATCH = /^⟦(\d+)⟧$/;
const TOKEN_TIDY = /⟦\s*(\d+)\s*⟧/g;

type SegmentStore = {
  segments: string[];
  seen: Map<string, number>;
};

type Block = {
  el: Element;
  imgs: HTMLImageElement[];
  text: string;
  seg: number;
};

type Translated = { html?: string; text?: string; subject: string };

function collapse(text: string) {
  return text.replace(/\s+/g, " ").trim();
}

function addSegment(store: SegmentStore, text: string) {
  const existing = store.seen.get(text);
  if (existing !== undefined) return existing;
  const index = store.segments.length;
  store.segments.push(text);
  store.seen.set(text, index);
  return index;
}

function translatable(text: string) {
  if (!LETTER.test(text)) return false;
  if (/^(https?:\/\/\S+|www\.\S+|[\w.+-]+@[\w.-]+(\.[\w.-]+)+)$/i.test(text)) {
    return false;
  }
  return true;
}

function isSignatureMarker(text: string) {
  return /^--(\s|$)/.test(text);
}

function isSentFrom(text: string) {
  return /^(sent from my|发自我的|来自我的)/i.test(text);
}

function isQuoteStart(text: string) {
  return /^(on .+wrote:|在.+写道[:：]?\s*$|from:\s|发件人[:：]|sent:\s|>)/i.test(
    text,
  );
}

function inlineText(node: Node, imgs: HTMLImageElement[]) {
  let out = "";
  for (const child of Array.from(node.childNodes)) {
    if (child.nodeType === Node.TEXT_NODE) {
      out += child.textContent || "";
    } else if (child.nodeType === Node.ELEMENT_NODE) {
      const el = child as Element;
      if (el.tagName === "IMG") {
        out += ` ⟦${imgs.length}⟧ `;
        imgs.push(el as HTMLImageElement);
      } else if (el.tagName === "BR") {
        out += " ";
      } else if (!el.matches("script,style,noscript,template,svg")) {
        out += inlineText(child, imgs);
      }
    }
  }
  return out;
}

function restoreBlock(doc: Document, block: Block, output: string) {
  const nodes: Node[] = [];
  const used = new Set<number>();
  const tokens = output.replace(TOKEN_TIDY, "⟦$1⟧").split(TOKEN_SPLIT);
  for (const token of tokens) {
    const match = TOKEN_MATCH.exec(token);
    if (match) {
      const index = Number(match[1]);
      const img = block.imgs[index];
      if (img && !used.has(index)) {
        used.add(index);
        nodes.push(img.cloneNode(true));
      }
    } else if (token) {
      nodes.push(doc.createTextNode(token));
    }
  }
  block.imgs.forEach((img, index) => {
    if (!used.has(index)) nodes.push(img.cloneNode(true));
  });
  block.el.replaceChildren(...nodes);
}

export async function translatedHtml(
  source: string,
  subject: string,
  translate: TranslateSegments,
): Promise<Translated> {
  const doc = new DOMParser().parseFromString(source, "text/html");
  const body = doc.body;
  if (!body) return { html: source, subject };
  const store: SegmentStore = { segments: [], seen: new Map() };
  const blocks: Block[] = [];
  let inSignature = false;
  const elements = [body, ...Array.from(body.querySelectorAll("*"))];
  for (const el of elements) {
    if (el !== body && !BLOCK_TAGS.includes(el.tagName)) continue;
    if (el.closest(SKIP_SELECTOR)) continue;
    if (el.querySelector(BLOCK_SELECTOR)) continue;
    const imgs: HTMLImageElement[] = [];
    const text = collapse(inlineText(el, imgs));
    if (!text) continue;
    if (isSignatureMarker(text)) {
      inSignature = true;
      continue;
    }
    if (inSignature) {
      if (isQuoteStart(text)) inSignature = false;
      else continue;
    }
    if (isSentFrom(text)) continue;
    const plain = text.replace(TOKEN_TIDY, " ").trim();
    if (!translatable(plain)) continue;
    blocks.push({ el, imgs, text, seg: addSegment(store, text) });
  }
  if (!blocks.length) return { html: source, subject };
  const result = await translate(store.segments, subject);
  if (!Array.isArray(result.segments)) throw new Error("翻译结果格式异常");
  for (const block of blocks) {
    const output = result.segments[block.seg] ?? block.text;
    restoreBlock(doc, block, output);
  }
  return {
    html: "<!doctype html>" + doc.documentElement.outerHTML,
    subject: result.subject || subject,
  };
}

export async function translatedText(
  source: string,
  subject: string,
  translate: TranslateSegments,
): Promise<Translated> {
  const lines = source.replace(/\r\n?/g, "\n").split("\n");
  const store: SegmentStore = { segments: [], seen: new Map() };
  const paragraphs: { prefix: string; text: string; seg: number }[] = [];
  let prefix = "";
  let buffer: string[] = [];
  let inSignature = false;
  const flush = () => {
    const text = collapse(buffer.join(" "));
    buffer = [];
    if (!text) return;
    if (isSignatureMarker(text)) {
      inSignature = true;
      paragraphs.push({ prefix, text, seg: -1 });
      return;
    }
    if (inSignature) {
      if (!isQuoteStart(text)) {
        paragraphs.push({ prefix, text, seg: -1 });
        return;
      }
      inSignature = false;
    }
    if (isSentFrom(text) || !translatable(text)) {
      paragraphs.push({ prefix, text, seg: -1 });
      return;
    }
    paragraphs.push({ prefix, text, seg: addSegment(store, text) });
  };
  for (const line of lines) {
    const match = /^(?:>+\s*)+/.exec(line);
    const linePrefix = match ? match[0] : "";
    const content = match ? line.slice(linePrefix.length) : line;
    if (!content.trim()) {
      flush();
      prefix = "";
      continue;
    }
    if (linePrefix !== prefix) {
      flush();
      prefix = linePrefix;
    }
    buffer.push(content);
  }
  flush();
  if (!paragraphs.some((item) => item.seg >= 0)) {
    return { text: source, subject };
  }
  const result = await translate(store.segments, subject);
  if (!Array.isArray(result.segments)) throw new Error("翻译结果格式异常");
  const text = paragraphs
    .map(
      (item) =>
        item.prefix +
        (item.seg >= 0 ? (result.segments[item.seg] ?? item.text) : item.text),
    )
    .join("\n\n");
  return { text, subject: result.subject || subject };
}