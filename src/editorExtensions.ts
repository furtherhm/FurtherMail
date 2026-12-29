import Image from "@tiptap/extension-image";
import { Table, TableCell, TableHeader, TableRow } from "@tiptap/extension-table";

const styleAttribute = {
  default: null,
  parseHTML: (element: HTMLElement) => element.getAttribute("style"),
  renderHTML: (attributes: Record<string, any>) =>
    attributes.style ? { style: attributes.style } : {},
};

function htmlAttribute(name: string) {
  return {
    default: null,
    parseHTML: (element: HTMLElement) => element.getAttribute(name),
    renderHTML: (attributes: Record<string, any>) =>
      attributes[name] ? { [name]: attributes[name] } : {},
  };
}

export const MailTable = Table.extend({
  addAttributes() {
    return {
      ...(this.parent?.() ?? {}),
      style: styleAttribute,
      border: htmlAttribute("border"),
      cellspacing: htmlAttribute("cellspacing"),
      cellpadding: htmlAttribute("cellpadding"),
      bgcolor: htmlAttribute("bgcolor"),
    };
  },
});

export const MailTableRow = TableRow.extend({
  addAttributes() {
    return {
      ...(this.parent?.() ?? {}),
      style: styleAttribute,
    };
  },
});

export const MailTableCell = TableCell.extend({
  addAttributes() {
    return {
      ...(this.parent?.() ?? {}),
      style: styleAttribute,
      bgcolor: htmlAttribute("bgcolor"),
    };
  },
});

export const MailTableHeader = TableHeader.extend({
  addAttributes() {
    return {
      ...(this.parent?.() ?? {}),
      style: styleAttribute,
      bgcolor: htmlAttribute("bgcolor"),
    };
  },
});

export const AlignableImage = Image.extend({
  addAttributes() {
    return {
      ...(this.parent?.() ?? {}),
      align: {
        default: "left",
        parseHTML: (element: HTMLElement) => {
          const parent = element.parentElement;
          const raw =
            parent?.style.textAlign ||
            parent?.getAttribute("align") ||
            element.getAttribute("align") ||
            "";
          const value = raw.trim().toLowerCase();
          return ["left", "center", "right"].includes(value) ? value : "left";
        },
        renderHTML: (attributes: Record<string, any>) => ({
          "data-align": attributes.align || "left",
        }),
      },
    };
  },
  renderHTML({ node, HTMLAttributes }: any) {
    const { "data-align": _align, ...imgAttrs } = HTMLAttributes || {};
    const align = node.attrs.align || "left";
    if (align === "center" || align === "right") {
      return ["div", { style: `text-align: ${align};` }, ["img", imgAttrs]];
    }
    return ["img", imgAttrs];
  },
});