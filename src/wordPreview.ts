import type { WordData } from "./preview";

function xml(text: string) {
  if (/<!DOCTYPE/i.test(text)) throw Error("不支持此文档的 XML 声明");
  const doc = new DOMParser().parseFromString(text, "application/xml");
  if (doc.querySelector("parsererror")) throw Error("Word 文档结构损坏");
  return doc;
}
function attr(el: Element | undefined, name = "val") {
  return (
    el && Array.from(el.attributes).find((a) => a.localName === name)?.value
  );
}
function child(el: Element | undefined, name: string) {
  return el && Array.from(el.children).find((c) => c.localName === name);
}

// Build only known elements. Document URLs, HTML, CSS and embedded objects are never inserted.
export function wordContent(data: WordData) {
  const root = xml(data.document);
  const media = new Map<string, string>();
  if (data.rels)
    for (const rel of Array.from(xml(data.rels).documentElement.children)) {
      const key = attr(rel, "Target")?.match(
        /^(?:\/word\/)?media\/([^/]+)$/,
      )?.[1];
      const src = key && data.media[key];
      if (
        typeof src === "string" &&
        src.startsWith("data:image/") &&
        attr(rel, "TargetMode") !== "External"
      )
        media.set(attr(rel, "Id") || "", src);
    }
  const body = child(root.documentElement, "body");
  if (!body) throw Error("找不到 Word 正文");
  const fragment = document.createDocumentFragment();
  let budget = 60000;
  function render(
    el: Element,
    parent: HTMLElement | DocumentFragment,
    depth: number,
  ) {
    if (--budget < 0 || depth > 50)
      throw Error("Word 排版过于复杂，请另存为后查看");
    let node: HTMLElement | undefined;
    switch (el.localName) {
      case "p": {
        const props = child(el, "pPr");
        const heading = attr(child(props, "pStyle"))?.match(
          /^(?:Heading|标题)\s*([1-6])$/i,
        );
        node = document.createElement(heading ? "h" + heading[1] : "p");
        const align = attr(child(props, "jc"));
        if (align && ["center", "right", "left", "justify"].includes(align))
          node.style.textAlign = align;
        if (child(props, "numPr")) node.append("• ");
        break;
      }
      case "r": {
        node = document.createElement("span");
        const props = child(el, "rPr");
        const enabled = (name: string) =>
          !!child(props, name) &&
          !["0", "false", "none"].includes(attr(child(props, name)) || "");
        if (enabled("b")) node.style.fontWeight = "bold";
        if (enabled("i")) node.style.fontStyle = "italic";
        if (enabled("u")) node.style.textDecoration = "underline";
        const size = Number(attr(child(props, "sz"))) / 2;
        if (size >= 8 && size <= 60) node.style.fontSize = size + "pt";
        const color = attr(child(props, "color"));
        if (color && /^[a-f0-9]{6}$/i.test(color))
          node.style.color = "#" + color;
        break;
      }
      case "t":
        parent.append(el.textContent || "");
        return;
      case "tab":
        parent.append("\t");
        return;
      case "br":
      case "cr":
        parent.append(document.createElement("br"));
        return;
      case "tbl":
        node = document.createElement("table");
        break;
      case "tr":
        node = document.createElement("tr");
        break;
      case "tc": {
        const td = document.createElement("td");
        const span = Number(attr(child(child(el, "tcPr"), "gridSpan")));
        if (span > 1 && span <= 256) td.colSpan = span;
        node = td;
        break;
      }
      case "drawing":
      case "pict": {
        const blip = el.getElementsByTagNameNS("*", "blip")[0];
        const id =
          attr(blip, "embed") ||
          attr(el.getElementsByTagNameNS("*", "imagedata")[0], "id");
        const src = id && media.get(id);
        if (!src) {
          parent.append("〔图片未载入〕");
          return;
        }
        const img = document.createElement("img");
        img.loading = "lazy";
        img.src = src;
        img.alt = "文档图片";
        const width =
          Number(attr(el.getElementsByTagNameNS("*", "extent")[0], "cx")) /
          9525;
        if (width > 0) img.width = Math.min(1600, width);
        parent.append(img);
        return;
      }
      case "hyperlink":
      case "sdt":
      case "sdtContent":
      case "ins":
      case "fldSimple":
      case "body":
        break;
      default:
        return;
    }
    if (node) parent.append(node);
    for (const c of Array.from(el.children))
      render(c, node || parent, depth + 1);
  }
  render(body, fragment, 0);
  return fragment;
}
