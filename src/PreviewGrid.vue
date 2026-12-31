<script setup lang="ts">
import { computed, ref, onMounted, onUnmounted, nextTick, watch } from "vue";
import type { Grid } from "./preview";
const props = defineProps<{ grid: Grid; zoom: number }>();
const box = ref<HTMLDivElement>(),
  top = ref(0),
  height = ref(800);
const line = computed(() => Math.round(30 * props.zoom));
const first = computed(() =>
  Math.max(0, Math.floor(top.value / line.value) - 6),
);
const last = computed(() =>
  Math.min(
    props.grid.rows.length,
    first.value + Math.ceil(height.value / line.value) + 14,
  ),
);
const columns = computed(() =>
  props.grid.rows.reduce((n, row) => Math.max(n, row.length), 0),
);
const selected = ref<[number, number]>();
watch(
  () => props.grid,
  () => {
    selected.value = undefined;
    cursor = -1;
    top.value = 0;
    box.value?.scrollTo(0, 0);
  },
);
const value = computed(() =>
  selected.value
    ? props.grid.rows[selected.value[0]]?.[selected.value[1]] || ""
    : "",
);
function col(i: number): string {
  return (
    (i >= 26 ? col(Math.floor(i / 26) - 1) : "") +
    String.fromCharCode(65 + (i % 26))
  );
}
const visible = computed(() => {
  const start = first.value,
    end = last.value;
  const covered = new Set<number>(),
    merged = new Map<number, { rows: number; cols: number; value: string }>();
  for (const [r, c, y, x] of props.grid.merges) {
    if (y < start || r >= end || c >= columns.value) continue;
    const a = Math.max(start, r),
      b = Math.min(y, end - 1),
      right = Math.min(columns.value - 1, x);
    for (let i = a; i <= b; i++)
      for (let j = c; j <= right; j++) covered.add(i * 256 + j);
    merged.set(a * 256 + c, {
      rows: b - a + 1,
      cols: right - c + 1,
      value: props.grid.rows[r]?.[c] || "",
    });
  }
  return props.grid.rows.slice(start, end).map((row, i) => {
    const r = start + i,
      cells = [];
    for (let c = 0; c < columns.value; c++) {
      const k = r * 256 + c,
        m = merged.get(k);
      if (!m && covered.has(k)) continue;
      cells.push({
        c,
        rows: m?.rows || 1,
        cols: m?.cols || 1,
        value: m?.value ?? row[c] ?? "",
      });
    }
    return { r, cells };
  });
});
const observer = new ResizeObserver(
  () => (height.value = box.value?.clientHeight || 800),
);
onMounted(() => observer.observe(box.value!));
onUnmounted(() => observer.disconnect());
watch(
  line,
  (n, old) => {
    if (box.value) box.value.scrollTop = (top.value * n) / old;
  },
  { flush: "post" },
);
let previous = "",
  cursor = -1;
async function find(q: string) {
  if (!q) return false;
  const needle = q.toLowerCase();
  if (previous !== needle) cursor = -1;
  previous = needle;
  const n = props.grid.rows.length;
  if (!n) return false;
  const start = cursor < 0 ? 0 : Math.floor(cursor / 256);
  for (let i = 0; i <= n; i++) {
    const r = (start + i) % n;
    const begin = i === 0 ? (cursor % 256) + 1 : 0;
    const c = props.grid.rows[r].findIndex(
      (v, j) => j >= begin && v.toLowerCase().includes(needle),
    );
    if (c < 0) continue;
    cursor = r * 256 + c;
    selected.value = [r, c];
    const el = box.value!;
    top.value = el.scrollTop = Math.max(0, (r - 2) * line.value);
    await nextTick();
    el.querySelector(".chosen")?.scrollIntoView({
      block: "nearest",
      inline: "center",
    });
    return true;
  }
  return false;
}
async function moveSelection(event: KeyboardEvent) {
  if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey || !columns.value) return;
  const steps: Record<string, [number, number]> = {
    ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1],
  };
  const step = steps[event.key];
  if (!step) return;
  event.preventDefault();
  let [row, col] = selected.value || [0, 0];
  const merged = (r: number, c: number) => props.grid.merges.find(
    ([top, left, bottom, right]) => r >= top && r <= bottom && c >= left && c <= right,
  );
  if (selected.value) {
    const area = merged(row, col);
    if (area) {
      row = step[0] > 0 ? area[2] : area[0];
      col = step[1] > 0 ? area[3] : area[1];
    }
    row = Math.max(0, Math.min(props.grid.rows.length - 1, row + step[0]));
    col = Math.max(0, Math.min(columns.value - 1, col + step[1]));
  }
  const area = merged(row, col);
  selected.value = area ? [area[0], area[1]] : [row, col];
  const el = box.value!;
  if (row < first.value || row >= last.value) {
    top.value = el.scrollTop = Math.max(0, (row - 2) * line.value);
  }
  await nextTick();
  el.querySelector(".chosen")?.scrollIntoView({ block: "nearest", inline: "nearest" });
}
defineExpose({ find });
</script>
<template>
  <div class="formula">
    <strong>{{
      selected ? col(selected[1]) + (selected[0] + 1) : "单元格"
    }}</strong><input
      readonly
      :value="value"
      placeholder="选择单元格可查看并复制完整内容"
      @click="($event.target as HTMLInputElement).select()"
    /><small>{{ grid.rows.length }} 行 × {{ columns }} 列</small>
  </div>
  <div v-if="grid.truncated" class="limit">
    仅预览部分数据，完整内容请另存为后查看
  </div>
  <div
    ref="box"
    class="grid-view" tabindex="0" aria-label="使用方向键选择单元格" @keydown="moveSelection"
    :style="{ '--line-height': line + 'px', fontSize: 14 * zoom + 'px' }"
    @scroll="top = box!.scrollTop"
  >
    <div v-if="!columns" class="muted preview-state" role="status">空工作表</div>
    <table v-else :style="{ width: (columns * 154 + 58) * zoom + 'px' }">
      <thead>
        <tr>
          <th :style="{ width: 58 * zoom + 'px' }"></th>
          <th v-for="c in columns" :key="c">{{ col(c - 1) }}</th>
        </tr>
      </thead>
      <tbody>
        <tr v-if="first">
          <td
            :colspan="columns + 1"
            :style="{ height: first * line + 'px' }"
          ></td>
        </tr>
        <tr v-for="row in visible" :key="row.r">
          <th>{{ row.r + 1 }}</th>
          <td
            v-for="cell in row.cells"
            :key="cell.c"
            :title="cell.value"
            :colspan="cell.cols"
            :rowspan="cell.rows"
            :class="{
              chosen: selected?.[0] === row.r && selected?.[1] === cell.c,
            }"
            @click="selected = [row.r, cell.c]; box?.focus({ preventScroll: true })"
          >
            {{ cell.value }}
          </td>
        </tr>
        <tr v-if="last < grid.rows.length">
          <td
            :colspan="columns + 1"
            :style="{ height: (grid.rows.length - last) * line + 'px' }"
          ></td>
        </tr>
      </tbody>
    </table>
  </div>
</template>
<style scoped>
.formula {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 6px 14px;
  background: var(--bg);
  border-bottom: 1px solid var(--line);
}
.formula strong {
  color: var(--blue);
  font-size: 13px;
}
.formula input {
  flex: 1;
  background: transparent;
  border: 0;
  min-width: 0;
}
.limit {
  background: var(--light);
  padding: 5px 12px;
  font-size: 13px;
}
.grid-view {
  flex: 1;
  min-height: 0;
  overflow: auto;
  background: var(--bg);
}
table {
  table-layout: fixed;
  border-spacing: 0;
  min-width: 100%;
  font-variant-numeric: tabular-nums;
}
th,
td {
  height: var(--line-height);
  padding: 0 8px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  border-right: 1px solid var(--line);
  border-bottom: 1px solid var(--line);
}
th {
  position: sticky;
  background: var(--panel);
  font-weight: 500;
  color: var(--dim);
  z-index: 1;
}
thead th {
  top: 0;
  z-index: 2;
}
tbody th,
thead th:first-child {
  left: 0;
}
thead th:first-child {
  z-index: 3;
}
td.chosen {
  outline: 2px solid var(--blue);
  outline-offset: -2px;
  background: var(--light);
}
tbody tr:hover {
  background: var(--row-hover);
}
.grid-view:focus-visible { outline-offset: -2px; }
td { scroll-margin-top: var(--line-height); scroll-margin-left: 62px; }
</style>
