import { computed, onMounted, onUnmounted, ref, watch } from "vue";

type Pane = "nav" | "list";
const clamp = (v: number, min: number, max: number) => Math.max(min, Math.min(max, v));

export function useMailLayout(enabled: boolean, measure: () => void) {
  const width = ref(window.innerWidth);
  const sizes = ref({
    nav: Number(localStorage.getItem("furthermail-nav")) || 0,
    list: Number(localStorage.getItem("furthermail-list")) || 0,
  });
  const density = ref(localStorage.getItem("furthermail-density") || "standard");
  watch(density, value => localStorage.setItem("furthermail-density", value));
  const collapsed = ref(localStorage.getItem("furthermail-collapsed") === "true");
  watch(collapsed, value => localStorage.setItem("furthermail-collapsed", String(value)));
  const nav = computed(() => collapsed.value ? 0 : clamp(sizes.value.nav || 216, 175, Math.min(420, width.value - 710)));
  const list = computed(() => clamp(sizes.value.list || clamp(width.value * .28, 310, 420),
    310, width.value - nav.value - 400));
  const panes = computed(() => [
    { key: "nav" as const, title: "侧栏", size: nav.value, min: 175,
      max: Math.min(420, width.value - list.value - 400) },
    { key: "list" as const, title: "邮件列表", size: list.value, min: 310,
      max: width.value - nav.value - 400 },
  ].slice(collapsed.value ? 1 : 0));
  const layout = computed(() => ({ "--nav-width": nav.value + "px", "--list-width": list.value + "px" }));
  const resize = () => { width.value = window.innerWidth; };
  if (enabled) {
    onMounted(() => window.addEventListener("resize", resize));
    onUnmounted(() => window.removeEventListener("resize", resize));
    watch(layout, measure, { flush: "post" });
  }
  const dragging = ref<Pane>();
  let origin = 0;
  function start(e: PointerEvent, pane: typeof panes.value[number]) {
    if (e.button !== 0 || dragging.value) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    dragging.value = pane.key;
    origin = e.clientX - pane.size;
  }
  function move(e: PointerEvent, pane: typeof panes.value[number]) {
    if (dragging.value === pane.key && (e.currentTarget as HTMLElement).hasPointerCapture(e.pointerId))
      sizes.value[pane.key] = clamp(e.clientX - origin, pane.min, pane.max);
  }
  function finish(key: Pane, value = sizes.value[key]) {
    dragging.value = undefined;
    sizes.value[key] = value;
    localStorage.setItem("furthermail-" + key, String(value));
  }
  function adjust(e: KeyboardEvent, pane: typeof panes.value[number]) {
    if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
    e.preventDefault();
    finish(pane.key, clamp(pane.size + (e.key === "ArrowLeft" ? -10 : 10), pane.min, pane.max));
  }
  return { collapsed, density, layout, panes, dragging, start, move, finish, adjust };
}
