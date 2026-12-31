import { nextTick, type ObjectDirective } from "vue";

const stack: HTMLElement[] = [];
const previous = new WeakMap<HTMLElement, HTMLElement>();
const selector = "button, input, textarea, select, a[href], [tabindex], [contenteditable=true]";
function controls(el: HTMLElement) {
  return Array.from(el.querySelectorAll<HTMLElement>(selector))
    .filter(item => item.tabIndex >= 0 && item.getClientRects().length && !item.matches(":disabled") && !item.closest("[inert]"));
}
function trap(event: KeyboardEvent) {
  const top = stack.at(-1);
  if (!top || event.key !== "Tab" || document.querySelector("dialog[open]")) return;
  const buttons = controls(top);
  const index = buttons.indexOf(document.activeElement as HTMLElement);
  if (index < 0 || (event.shiftKey ? index === 0 : index === buttons.length - 1)) {
    event.preventDefault();
    (event.shiftKey ? buttons.at(-1) : buttons[0])?.focus();
  }
}

export const vModalFocus: ObjectDirective<HTMLElement> = {
  mounted(el) {
    if (document.activeElement instanceof HTMLElement) previous.set(el, document.activeElement);
    stack.push(el);
    document.addEventListener("keydown", trap, true);
    nextTick(() => {
      if (stack.at(-1) !== el || el.contains(document.activeElement)) return;
      const items = controls(el);
      (items.find(item => item.matches("[autofocus], [data-safe], [aria-selected=true]")) ??
        items.find(item => item.matches("input, textarea")) ?? items[0])?.focus();
    });
  },
  unmounted(el) {
    const top = stack.at(-1) === el;
    stack.splice(stack.indexOf(el), 1);
    if (!stack.length) document.removeEventListener("keydown", trap, true);
    if (top) nextTick(() => {
      const item = previous.get(el);
      if (item?.isConnected && (!stack.length || stack.at(-1)?.contains(item))) item.focus({ preventScroll: true });
    });
  },
};
