import { Node, type Editor } from "@tiptap/vue-3";
import { escapeHtml } from "./composeHtml";

export const defaultFont = "Microsoft YaHei";
export const fonts = [
  ["Microsoft YaHei", "微软雅黑"],
  ["Microsoft YaHei Light", "微软雅黑 Light"],
  ["DengXian", "等线"],
  ["DengXian Light", "等线 Light"],
  ["SimSun", "宋体"],
  ["NSimSun", "新宋体"],
  ["SimHei", "黑体"],
  ["KaiTi", "楷体"],
  ["FangSong", "仿宋"],
  ["YouYuan", "幼圆"],
  ["LiSu", "隶书"],
  ["MingLiU", "细明体"],
  ["STXihei", "华文细黑"],
  ["STSong", "华文宋体"],
  ["STFangsong", "华文仿宋"],
  ["STKaiti", "华文楷体"],
  ["STZhongsong", "华文中宋"],
  ["STXingkai", "华文行楷"],
  ["STXinwei", "华文新魏"],
  ["STHupo", "华文琥珀"],
  ["STCaiyun", "华文彩云"],
  ["STLiti", "华文隶书"],
  ["FZShuTi", "方正舒体"],
  ["FZYaoTi", "方正姚体"],
  ["Arial", "Arial"],
  ["Arial Black", "Arial Black"],
  ["Arial Narrow", "Arial Narrow"],
  ["Bahnschrift", "Bahnschrift"],
  ["Calibri", "Calibri"],
  ["Calibri Light", "Calibri Light"],
  ["Cambria", "Cambria"],
  ["Candara", "Candara"],
  ["Comic Sans MS", "Comic Sans MS"],
  ["Consolas", "Consolas"],
  ["Constantia", "Constantia"],
  ["Corbel", "Corbel"],
  ["Courier New", "Courier New"],
  ["Franklin Gothic Medium", "Franklin Gothic Medium"],
  ["Gabriola", "Gabriola"],
  ["Georgia", "Georgia"],
  ["Impact", "Impact"],
  ["Ink Free", "Ink Free"],
  ["Lucida Console", "Lucida Console"],
  ["Lucida Sans Unicode", "Lucida Sans Unicode"],
  ["Microsoft Sans Serif", "Microsoft Sans Serif"],
  ["Palatino Linotype", "Palatino Linotype"],
  ["Segoe Print", "Segoe Print"],
  ["Segoe Script", "Segoe Script"],
  ["Segoe UI", "Segoe UI"],
  ["Tahoma", "Tahoma"],
  ["Times New Roman", "Times New Roman"],
  ["Trebuchet MS", "Trebuchet MS"],
  ["Verdana", "Verdana"],
];
export const sizes = [
  10, 11, 12, 13, 14, 15, 16, 18, 20, 22, 24, 26, 28, 32, 36, 40, 48, 56, 64,
  72,
];
const defaultColor = "#aabfe3";
const safeWidth = (n: unknown) =>
  Math.min(600, Math.max(60, Math.round(Number(n)) || 210));
const safeColor = (s: string) => (/^#[0-9a-f]{6}$/i.test(s) ? s : defaultColor);

export function loadSignature(raw: string, email: string) {
  let s: Record<string, unknown> = {};
  try {
    s = JSON.parse(raw) || {};
  } catch {
    /* Use the account defaults. */
  }
  return {
    text: typeof s.text === "string" ? s.text : email,
    compose: s.compose !== false,
    reply: s.reply === true,
    forward: s.forward === true,
    line: s.line !== false,
    width: safeWidth(s.width),
    color: safeColor(String(s.color)),
    font: fonts.some(([name]) => name === s.font) ? String(s.font) : defaultFont,
    size: sizes.includes(Number(s.size)) ? Number(s.size) : 14,
  };
}
export type Signature = ReturnType<typeof loadSignature>;

// The marker stays in editor HTML for reopening drafts. collectBody strips it for delivery.
export const SignatureBlock = Node.create({
  name: "mailSignature",
  group: "block",
  content: "paragraph+",
  defining: true,
  addAttributes() {
    return {
      width: {
        default: 210,
        parseHTML: (el) =>
          el.getAttribute("data-fmail-signature") === "0"
            ? 0
            : safeWidth(el.getAttribute("data-fmail-signature")),
      },
      color: {
        default: defaultColor,
        parseHTML: (el) => safeColor(el.getAttribute("data-line-color") || ""),
      },
    };
  },
  parseHTML() {
    return [{ tag: "div[data-fmail-signature]", contentElement: "div" }];
  },
  renderHTML({ node }) {
    const { width, color } = node.attrs;
    const attrs = {
      "data-fmail-signature": String(width),
      "data-line-color": color,
    };
    const content = ["div", { style: "line-height:1.55" }, 0] as const;
    if (!width) return ["div", attrs, content];
    return [
      "div",
      attrs,
      [
        "hr",
        {
          align: "left",
          width: String(width),
          style:
            "border:0;border-top:1px solid " +
            color +
            ";width:" +
            width +
            "px;max-width:100%;margin:12px auto 8px 0;",
        },
      ],
      content,
    ];
  },
});

export function signatureHtml(s: Signature) {
  if (!s.text.trim()) return "";
  const text = escapeHtml(s.text).replace(/\r?\n/g, "<br>");
  const style = "font-family:" + s.font + ";font-size:" + s.size + "px";
  return `<div data-fmail-signature="${s.line ? s.width : 0}" data-line-color="${s.color}"><div><p><span style="${style}">${text}</span></p></div></div>`;
}

export function signatureRange(editor: Editor) {
  let range: { from: number; to: number } | undefined;
  editor.state.doc.forEach((node, pos) => {
    if (node.type.name === "mailSignature")
      range = { from: pos, to: pos + node.nodeSize };
  });
  return range;
}
