import { ref, onUnmounted } from "vue";
import type { Editor } from "@tiptap/core";

type Person = { name: string; email: string };
type Fields = { to: string; cc: string; bcc: string };

function addresses(value: string) {
  return new Set(value.split(/[,;，；\r\n]/).map(part =>
    (part.match(/<([^<>]+)>/)?.[1] ?? part).trim().toLowerCase()));
}

export function useMentions(getEditor: () => Editor | undefined, people: () => Person[], fields: () => Fields) {
  const mention = ref<{
    from: number; to: number; left: number; top: number; index: number;
    rows: (Person & { status: string })[];
  }>();
  function hideMention() {
    mention.value = undefined;
  }
  window.addEventListener("resize", hideMention);
  window.addEventListener("scroll", hideMention, true);
  onUnmounted(() => {
    window.removeEventListener("resize", hideMention);
    window.removeEventListener("scroll", hideMention, true);
  });

  function updateMention() {
    const ed = getEditor();
    if (!ed?.isFocused || !ed.isEditable) return hideMention();
    const { empty, $from, from } = ed.state.selection;
    if (!empty || $from.marks().some(m => m.type.name === "link")) return hideMention();
    const end = $from.parentOffset;
    const before = $from.parent.textBetween(Math.max(0, end - 52), end, "\n", "\ufffc");
    const match = before.match(/(?:^|[\s，。！？、：；（(,;:！\u3400-\u9fff])@([^\s@,;，；。！？：]{0,48})$/u);
    if (!match) return hideMention();
    const query = match[1].toLowerCase();
    const draft = fields();
    const to = addresses(draft.to), cc = addresses(draft.cc), hidden = addresses(draft.bcc);
    const rows = [];
    for (const person of people()) {
      const email = person.email.trim().toLowerCase();
      if (hidden.has(email) || !/^[^@<>\s,;?&#]+@[^@<>\s,;?&#]+$/.test(email)) continue;
      if (!email.includes(query) && !person.name.toLowerCase().includes(query)) continue;
      rows.push({ ...person, status: to.has(email) ? "已在收件人" : cc.has(email) ? "已在抄送" : "加入收件人" });
      if (rows.length === 5) break;
    }
    if (!rows.length) return hideMention();
    const pos = ed.view.coordsAtPos(from);
    const height = rows.length * 50 + 14;
    mention.value = {
      rows, index: 0, from: from - match[1].length - 1, to: from,
      left: Math.max(8, Math.min(pos.left, innerWidth - 360)),
      top: pos.bottom + height + 8 <= innerHeight ? pos.bottom + 5 : Math.max(8, pos.top - height - 5),
    };
  }

  function chooseMention(index: number) {
    const ed = getEditor(), menu = mention.value;
    if (!menu || !ed || ed.state.selection.from !== menu.to) return hideMention();
    const { name, email } = menu.rows[index];
    hideMention();
    const inserted = ed.chain().focus().insertContentAt({ from: menu.from, to: menu.to }, [
      { type: "text", text: "@" + (name.trim() || email),
        marks: [{ type: "link", attrs: { href: "mailto:" + email } }] },
      { type: "text", text: " " },
    ]).run();
    const draft = fields();
    if (inserted && ![draft.to, draft.cc, draft.bcc].some(raw => addresses(raw).has(email.toLowerCase()))) {
      draft.to = [draft.to.trim().replace(/[,;，；]+$/, ""), email].filter(Boolean).join(", ");
    }
  }

  function mentionKey(e: KeyboardEvent): boolean {
    const menu = mention.value;
    if (!menu || e.isComposing || e.keyCode === 229 || e.ctrlKey || e.altKey || e.metaKey || e.shiftKey) return false;
    const count = menu.rows.length;
    if (e.key === "ArrowDown") menu.index = (menu.index + 1) % count;
    else if (e.key === "ArrowUp") menu.index = (menu.index + count - 1) % count;
    else if (e.key === "Escape") hideMention();
    else if (e.key === "Enter" || e.key === "Tab") chooseMention(menu.index);
    else return false;
    e.preventDefault();
    return true;
  }
  return { mention, updateMention, chooseMention, mentionKey, hideMention };
}
