import { computed, nextTick, onUnmounted, ref, watch, type Ref } from "vue";

type Cursor = { id: number; stamp: number };
type Position = { head: Cursor; loaded: number; id: number; index: number; offset: number };
type Page = { rows: Row[]; more: boolean; added: number; total: number | null };
const cursor = ({ stamp, id }: Cursor) => ({ stamp, id });

function groupLabel(stamp: number, today: Date) {
  const date = new Date(stamp * 1000);
  // Compare calendar days, including the 23/25-hour days around DST.
  const day = (d: Date) => Date.UTC(d.getFullYear(), d.getMonth(), d.getDate());
  const ago = (day(today) - day(date)) / 86400000;
  const monday = (today.getDay() + 6) % 7;
  if (ago === 0) return "今天";
  if (ago === 1) return "昨天";
  if (ago >= 0 && ago <= monday) return "本周";
  if (ago > monday && ago <= monday + 7) return "上周";
  return date.getFullYear() + "年" + (date.getMonth() + 1) + "月";
}

export function useMailFeed(
  params: () => { q: string },
  call: <T>(op: string, p: object) => Promise<T>,
  density: Ref<string>,
  selected: Ref<Row | undefined>,
  selectedIds: Ref<number[]>,
) {
  const rows = ref<Row[]>([]);
  const viewport = ref<HTMLElement>();
  const height = ref(0),
    top = ref(0),
    total = ref(0),
    added = ref(0);
  const loading = ref(false),
    more = ref(false),
    failure = ref("");
  const key = computed(() => JSON.stringify(params()));
  const positions = new Map<string, Position>();
  const today = ref(new Date());
  // Keep the previous geometry until the anchor is captured, even when
  // multiple filters change synchronously (e.g. opening a saved search).
  const searchMode = ref(!!params().q);
  const rowDensity = ref(density.value);
  const dayTimer = window.setInterval(() => {
    const now = new Date();
    if (now.toDateString() !== today.value.toDateString()) resize(density.value, now);
  }, 60000);
  const stride = computed(() => {
    const search = searchMode.value;
    if (rowDensity.value === "compact") return search ? 106 : 66;
    return (rowDensity.value === "comfortable" ? 126 : 100) + (search ? 20 : 0);
  });
  const layout = computed(() => {
    let last = "",
      size = 0;
    const items = rows.value.map((row) => {
      const label = groupLabel(row.stamp, today.value);
      const group = last === label ? "" : label;
      const start = size;
      size += stride.value + (group ? 30 : 0);
      last = label;
      return { row, group, start };
    });
    return { items, size };
  });
  function indexAt(y: number) {
    const { items } = layout.value;
    let lo = 0,
      hi = items.length;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      if (items[mid].start <= y) lo = mid + 1;
      else hi = mid;
    }
    return Math.max(0, lo - 1);
  }
  const visible = computed(() => {
    const { items, size } = layout.value;
    const start = Math.max(0, indexAt(top.value) - 6);
    const end = indexAt(top.value + height.value) + 7;
    return {
      items: items.slice(start, end),
      before: items[start]?.start ?? 0,
      after: size - (items[end]?.start ?? size),
    };
  });
  function position(): Position | undefined {
    if (!rows.value.length || top.value <= 0) return;
    const index = indexAt(top.value);
    return {
      head: cursor(rows.value[0]),
      loaded: rows.value.length,
      id: rows.value[index].id,
      index,
      offset: top.value - layout.value.items[index].start,
    };
  }
  function restore(pos?: Position) {
    const el = viewport.value;
    if (!el) return;
    const index = pos ? rows.value.findIndex((r) => r.id === pos.id) : -1;
    const item =
      pos && layout.value.items[index >= 0 ? index : Math.min(pos.index, rows.value.length - 1)];
    el.scrollTop =
      pos && item ? item.start + Math.min(pos.offset, stride.value + (item.group ? 30 : 0) - 1) : 0;
    top.value = el.scrollTop;
    if (!top.value) added.value = 0;
  }
  async function resize(value: string, now = today.value) {
    const pos = position();
    const scope = key.value;
    rowDensity.value = value;
    today.value = now;
    await nextTick();
    if (key.value === scope) restore(pos);
  }
  watch(density, (value) => resize(value));

  let generation = 0,
    debounce = 0;
  function prefetch() {
    if (
      more.value &&
      !loading.value &&
      !failure.value &&
      layout.value.size - top.value - height.value <= 10 * stride.value
    )
      void load(true);
  }
  function scroll() {
    top.value = viewport.value?.scrollTop ?? 0;
    if (top.value <= 1) added.value = 0;
    prefetch();
  }
  const observer = new ResizeObserver(() => {
    height.value = viewport.value?.clientHeight ?? 0;
    prefetch();
  });
  watch(viewport, (el) => {
    observer.disconnect();
    if (el) observer.observe(el);
  });

  async function load(append = false) {
    if (append && (loading.value || !more.value || !rows.value.length)) return;
    clearTimeout(debounce);
    const token = ++generation;
    const saved = !rows.value.length ? positions.get(key.value) : undefined;
    const query = params();
    const head = top.value > 0 && rows.value.length ? cursor(rows.value[0]) : saved?.head;
    const loaded = rows.value.length || saved?.loaded || 0;
    loading.value = true;
    failure.value = "";
    try {
      const page = await call<Page>(
        "list",
        append
          ? { ...query, before: cursor(rows.value[rows.value.length - 1]) }
          : { ...query, head, loaded },
      );
      if (token !== generation) return;
      let pos: Position | undefined;
      if (append) {
        const known = new Set(rows.value.map((r) => r.id));
        rows.value.push(...page.rows.filter((r) => !known.has(r.id)));
      } else {
        const valid = new Set(page.rows.map((r) => r.id));
        // Full-result selections may include rows beyond the loaded window.
        if (page.more && selectedIds.value.some((id) => !valid.has(id))) {
          const scope = await call<number[]>("scope_ids", query);
          if (token !== generation) return;
          for (const id of scope) valid.add(id);
        }
        pos = position() ?? saved;
        selectedIds.value = selectedIds.value.filter((id) => valid.has(id));
        rows.value = page.rows;
        total.value = page.total ?? 0;
        if (pos) added.value += page.added;
        const active = rows.value.find((r) => r.id === selected.value?.id);
        if (active) selected.value = active;
      }
      more.value = page.more;
      await nextTick();
      if (token === generation && !append) restore(pos);
    } catch (err) {
      if (token === generation) failure.value = String(err);
    } finally {
      if (token === generation) {
        loading.value = false;
        prefetch();
      }
    }
  }
  watch(
    key,
    (_, old) => {
      const pos = position();
      if (pos) positions.set(old, pos);
      else if (rows.value.length) positions.delete(old);
      searchMode.value = !!params().q;
      if (positions.size > 60) positions.delete(positions.keys().next().value!);
      generation++;
      rows.value = [];
      selectedIds.value = [];
      more.value = false;
      failure.value = "";
      total.value = added.value = top.value = 0;
      if (viewport.value) viewport.value.scrollTop = 0;
      loading.value = true;
      clearTimeout(debounce);
      debounce = window.setTimeout(() => load(), 220);
    },
    { flush: "sync" },
  );
  onUnmounted(() => {
    generation++;
    observer.disconnect();
    clearTimeout(debounce);
    clearInterval(dayTimer);
  });
  async function selectScope() {
    const current = key.value;
    const original = selectedIds.value;
    const ids = await call<number[]>("scope_ids", params());
    if (key.value === current && selectedIds.value === original) selectedIds.value = ids;
  }
  return {
    rows,
    viewport,
    top,
    height,
    added,
    total,
    visible,
    stride,
    loading,
    more,
    failure,
    scroll,
    selectScope,
    list: () => load(),
    loadMore: () => load(true),
    toTop: () => restore(),
  };
}

export type Row = {
  slot: number | null;
  localIds: number[];
  id: number;
  sender: string;
  recipients?: string;
  stamp: number;
  subject: string;
  preview: string;
  star: boolean;
  seen: boolean;
  files: number;
  draft?: boolean;
};
