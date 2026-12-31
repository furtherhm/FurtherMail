<script setup lang="ts">
import {
  computed,
  defineAsyncComponent,
  nextTick,
  onMounted,
  onBeforeUnmount,
  ref,
  shallowRef,
  watch,
} from "vue";
import {
  ChevronLeft,
  ChevronRight,
  X,
  Download,
  Minus,
  Plus,
  Maximize,
  Minimize,
  Search,
} from "lucide-vue-next";
import {
  bytesOf,
  csvGrid,
  decode,
  fileKind,
  prettyJSON,
  type PreviewFile,
  type Workbook,
  type Grid,
  type WordData,
} from "./preview";
import { wordContent } from "./wordPreview";
import PreviewGrid from "./PreviewGrid.vue";
const PreviewPdf = defineAsyncComponent(() => import("./PreviewPdf.vue"));
const props = defineProps<{
  files: PreviewFile[];
  start: number;
  call: <T = void>(op: string, p?: object) => Promise<T>;
}>();
const emit = defineEmits<{ close: [] }>();
const pos = ref(props.start),
  file = computed(() => props.files[pos.value]),
  kind = computed(() => fileKind(file.value));
const dialog = ref<HTMLDialogElement>(),
  paper = ref<HTMLDivElement>(),
  textArea = ref<HTMLTextAreaElement>();
const gridView = ref<InstanceType<typeof PreviewGrid>>(),
  pdfView = ref<{ find: (q: string) => Promise<boolean> }>();
const zoom = ref(1),
  full = ref(false),
  original = ref(false),
  encoding = ref("auto"),
  sheet = ref(0),
  names = ref<string[]>([]);
const loading = ref(true),
  error = ref(""),
  notice = ref(""),
  image = ref(""),
  text = ref("");
const grid = shallowRef<Grid>(),
  raw = shallowRef<Uint8Array>(),
  search = ref<HTMLInputElement>(),
  query = ref(""),
  searching = ref(false);
let request = 0,
  lastMatch = -1,
  lastQuery = "",
  timer: number;
function tell(s: string) {
  clearTimeout(timer);
  notice.value = s;
  timer = window.setTimeout(() => (notice.value = ""), 3000);
}
async function load(reset = true) {
  const id = ++request;
  const f = file.value;
  const p = { id: f.id, index: f.index, sheet: reset ? 0 : sheet.value };
  loading.value = true;
  error.value = notice.value = "";
  grid.value = undefined;
  raw.value = undefined;
  image.value = text.value = "";
  lastMatch = -1;
  if (reset) {
    zoom.value = 1;
    original.value = false;
    encoding.value = "auto";
    sheet.value = 0;
    names.value = [];
    searching.value = false;
    query.value = "";
  }
  try {
    if (kind.value === "image") {
      const src = f.src || (await props.call<string>("preview", p));
      if (id === request) image.value = src;
    } else if (kind.value === "excel") {
      const result = await props.call<Workbook>("inspect_attachment", p);
      if (id !== request) return;
      names.value = result.names;
      grid.value = result.grid;
    } else if (kind.value === "word") {
      const data = await props.call<WordData>("inspect_attachment", p);
      if (id !== request) return;
      const fragment = wordContent(data);
      loading.value = false;
      await nextTick();
      if (id === request) paper.value?.replaceChildren(fragment);
    } else {
      const data = await props.call<string>("inspect_attachment", p);
      if (id !== request) return;
      raw.value = bytesOf(data);
      if (kind.value !== "pdf") await changeEncoding();
    }
  } catch (e) {
    if (id === request) error.value = String(e);
  } finally {
    if (id === request) loading.value = false;
  }
}
async function changeEncoding() {
  if (!raw.value) return;
  const id = request;
  lastMatch = -1;
  const source = decode(raw.value, encoding.value);
  if (kind.value === "csv") {
    const parsed = await csvGrid(source, /\.tsv$/i.test(file.value.name));
    if (id === request) grid.value = parsed;
  } else {
    text.value = source;
    if (/\.json$/i.test(file.value.name) && source.length < 1000000) {
      try {
        text.value = prettyJSON(source);
      } catch {
        tell("JSON 格式不完整，已显示原文");
      }
    }
  }
}
async function save() {
  const f = file.value;
  try {
    const saved = f.index < 0
      ? await props.call<boolean>("save_embedded_image", { src: f.src })
      : await props.call<boolean>("save", { id: f.id, index: f.index });
    if (saved)
      tell("已保存 " + f.name);
  } catch (e) {
    tell(String(e));
  }
}
function step(delta: number) {
  pos.value = Math.min(props.files.length - 1, Math.max(0, pos.value + delta));
}
function scale(delta: number) {
  if (kind.value === "image") original.value = true;
  zoom.value = Math.max(
    0.5,
    Math.min(3, Math.round((zoom.value + delta) * 10) / 10),
  );
}
function wheel(e: WheelEvent) {
  if (!e.ctrlKey && !e.metaKey) return;
  e.preventDefault();
  scale(e.deltaY < 0 ? 0.1 : -0.1);
}
async function toggleSearch() {
  searching.value = !searching.value;
  await nextTick();
  if (searching.value) search.value?.focus();
}
async function find() {
  const q = query.value.trim();
  if (!q) return;
  if (q !== lastQuery) {
    lastMatch = -1;
    lastQuery = q;
  }
  try {
    if (gridView.value) {
      if (await gridView.value.find(q)) return;
    } else if (pdfView.value) {
      if (await pdfView.value.find(q)) return;
    } else if (textArea.value) {
      const area = textArea.value,
        source = text.value.toLowerCase();
      lastMatch = source.indexOf(q.toLowerCase(), lastMatch + 1);
      if (lastMatch < 0) lastMatch = source.indexOf(q.toLowerCase());
      if (lastMatch >= 0) {
        area.focus();
        area.setSelectionRange(lastMatch, lastMatch + q.length);
        area.scrollTop = Math.max(
          0,
          (source.slice(0, lastMatch).split("\n").length - 4) *
            parseFloat(getComputedStyle(area).lineHeight),
        );
        return;
      }
    } else if (paper.value) {
      const walker = document.createTreeWalker(
        paper.value,
        NodeFilter.SHOW_TEXT,
      );
      let n,
        offset = 0;
      const ranges: Range[] = [];
      while ((n = walker.nextNode()) && ranges.length < 1000) {
        const v = n.nodeValue || "";
        const lower = v.toLowerCase();
        offset = 0;
        while (ranges.length < 1000) {
          offset = lower.indexOf(q.toLowerCase(), offset);
          if (offset < 0 || offset + q.length > v.length) break;
          const range = new Range();
          range.setStart(n, offset);
          range.setEnd(n, offset + q.length);
          ranges.push(range);
          offset += q.length;
        }
      }
      if (ranges.length) {
        const range = ranges[++lastMatch % ranges.length];
        window.getSelection()?.removeAllRanges();
        window.getSelection()?.addRange(range);
        range.startContainer.parentElement?.scrollIntoView({ block: "center" });
        return;
      }
    }
    tell("未找到匹配内容");
  } catch {
    tell("无法查找，请稍后重试");
  }
}
function key(e: KeyboardEvent) {
  if (!dialog.value?.open || e.isComposing) return;
  const k = e.key.toLowerCase();
  if (k === "escape" && searching.value) {
    e.preventDefault();
    searching.value = false;
    return;
  }
  if (e.ctrlKey || e.metaKey) {
    if (k === "s") {
      e.preventDefault();
      void save();
    }
    if (k === "f" && kind.value !== "image") {
      e.preventDefault();
      if (searching.value) search.value?.select();
      else void toggleSearch();
    }
    return;
  }
  if (
    e.target instanceof HTMLElement &&
    e.target.matches("input,select,textarea")
  )
    return;
  if (e.target instanceof HTMLElement && e.target.closest(".grid-view")) return;
  if (k === "arrowleft" || k === "arrowright") {
    e.preventDefault();
    step(k === "arrowleft" ? -1 : 1);
  }
}
watch(pos, () => load());
onMounted(() => {
  dialog.value?.showModal();
  window.addEventListener("keydown", key, true);
  void load();
});
onBeforeUnmount(() => {
  window.removeEventListener("keydown", key, true);
  request++;
  clearTimeout(timer);
});
</script>
<template>
  <dialog
    ref="dialog"
    class="preview"
    :class="{ full }"
    aria-label="附件预览"
    @close="emit('close')"
    @click.self="dialog?.close()"
    @wheel="wheel"
  >
    <header>
      <template v-if="files.length > 1">
        <button title="上一个附件 (←)" :disabled="pos === 0" @click="step(-1)">
          <ChevronLeft />
        </button>
        <small>{{ pos + 1 }} / {{ files.length }}</small>
        <button
          title="下一个附件 (→)"
          :disabled="pos === files.length - 1"
          @click="step(1)"
        >
          <ChevronRight />
        </button>
      </template>
      <strong :title="file.name">{{ file.name }}</strong>
      <select
        v-if="kind === 'text' || kind === 'csv'"
        v-model="encoding"
        title="字符编码"
        @change="changeEncoding"
      >
        <option value="auto">自动编码</option>
        <option
          v-for="enc in [
            'UTF-8',
            'GB18030',
            'Big5',
            'UTF-16LE',
            'UTF-16BE',
            'Windows-1252',
          ]"
          :key="enc"
        >
          {{ enc }}
        </option>
      </select>
      <button
        v-if="kind !== 'image'"
        title="查找 (Ctrl+F)"
        :class="{ active: searching }"
        @click="toggleSearch"
      >
        <Search />
      </button>
      <i class="divider" aria-hidden="true"></i>
      <button title="缩小" :disabled="zoom <= 0.5" @click="scale(-0.1)">
        <Minus />
      </button>
      <button
        title="重置缩放"
        @click="
          zoom = 1;
          original = false;
        "
      >
        {{
          kind === "image" && !original ? "适应" : Math.round(zoom * 100) + "%"
        }}
      </button>
      <button title="放大" :disabled="zoom >= 3" @click="scale(0.1)">
        <Plus />
      </button>
      <i class="divider" aria-hidden="true"></i>
      <button title="另存为 (Ctrl+S)" @click="save"><Download />另存为</button>
      <button :title="full ? '还原窗口' : '铺满窗口'" @click="full = !full">
        <Minimize v-if="full" /><Maximize v-else />
      </button>
      <button title="关闭 (Esc)" @click="dialog?.close()"><X /></button>
    </header>
    <div v-if="searching" class="find">
      <input
        ref="search"
        v-model="query"
        :placeholder="kind === 'pdf' ? '查找包含文字的页面' : '查找当前内容'"
        @keydown.enter.prevent="find"
      />
      <button @click="find">查找下一个</button
      ><button title="关闭查找" @click="toggleSearch"><X /></button>
    </div>
    <div v-if="loading || error" class="status preview-state" :role="error ? 'alert' : 'status'">
      {{ error || "正在读取附件…" }}
    </div>
    <div v-else-if="image" class="image-pane" @click.self="dialog?.close()">
      <img
        :src="image"
        :alt="file.name"
        :class="{ original }"
        :style="{ zoom: original ? zoom : 1 }"
        @click="
          original = !original;
          zoom = 1;
        "
        @error="error = '图片解码失败，请另存为后查看'"
      />
    </div>
    <PreviewPdf
      v-else-if="kind === 'pdf' && raw"
      ref="pdfView"
      :bytes="raw"
      :zoom="zoom"
    />
    <PreviewGrid v-else-if="grid" ref="gridView" :grid="grid" :zoom="zoom" />
    <div v-else-if="kind === 'word'" class="word-pane">
      <div ref="paper" class="paper" :style="{ zoom }"></div>
    </div>
    <textarea
      v-else
      readonly
      wrap="off"
      aria-label="附件文本"
      :value="text"
      :style="{ fontSize: 15 * zoom + 'px' }"
    ></textarea>
    <div v-if="names.length" class="tabs">
      <button
        v-for="(name, i) in names"
        :key="i"
        :class="{ active: i === sheet }"
        @click="
          sheet = i;
          load(false);
        "
      >
        {{ name }}
      </button>
    </div>
    <div v-if="notice" class="tip" role="status">{{ notice }}</div>
  </dialog>
</template>
<style scoped>
.preview {
  padding: 0;
  border: none;
  border-radius: var(--dialog-radius);
  width: 93vw;
  height: 92vh;
  max-width: 100vw;
  max-height: 100vh;
  background: var(--panel);
  color: var(--text);
  overflow: hidden;
  box-shadow: var(--menu-shadow);
}
.preview[open] {
  display: flex;
  flex-direction: column;
}
.preview.full {
  width: 100vw;
  height: 100vh;
  border-radius: 0;
}
.preview::backdrop {
  background: var(--overlay);
}
header,
.tabs,
.find {
  display: flex;
  align-items: center;
  gap: 4px;
  background: var(--form-bg);
  border-bottom: 1px solid var(--line);
  flex: none;
  min-height: 52px;
  padding: 7px 12px;
}
header strong {
  flex: 1;
  min-width: 40px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  padding: 0 8px;
}
header button,
.find button {
  padding: 8px;
  font-size: 13px;
}
header select {
  width: auto;
  max-width: 125px;
  padding: 6px;
  font-size: 13px;
}
.find {
  justify-content: flex-end;
  min-height: 40px;
}
.find input {
  background: var(--field);
  border: 1px solid var(--line);
  padding: 6px 10px;
  border-radius: 7px;
}
.tabs {
  overflow: auto;
  border-top: 1px solid var(--line);
  min-height: 42px;
  padding: 4px 12px;
}
.tabs button {
  font-size: 13px;
}
.status {
  margin: auto;
  padding: 24px;
  overflow-wrap: anywhere;
  text-align: center;
}
.tip {
  position: absolute;
  bottom: 45px;
  left: 50%;
  transform: translateX(-50%);
  background: var(--text);
  color: var(--bg);
  border-radius: 12px;
  padding: 10px 18px;
}
textarea {
  flex: 1;
  resize: none;
  padding: 20px;
  border: none;
  border-radius: 0;
  background: var(--bg);
  font-family: Consolas, monospace;
  line-height: 1.65;
}
.image-pane,
.word-pane {
  flex: 1;
  overflow: auto;
  padding: 18px;
}
.image-pane {
  display: flex;
  background: #191a1d;
}
.image-pane img {
  margin: auto;
  max-width: 100%;
  max-height: 100%;
  cursor: zoom-in;
  flex: none;
}
.image-pane img.original {
  max-width: none;
  max-height: none;
  cursor: zoom-out;
}
.paper {
  width: 790px;
  min-height: 100%;
  margin: auto;
  padding: 64px 76px;
  background: white;
  color: #202124;
  box-shadow: 0 2px 12px #0002;
  line-height: 1.65;
  overflow-wrap: anywhere;
}
.paper :deep(p) {
  margin: 0 0 8px;
  min-height: 1em;
  white-space: pre-wrap;
  font-size: 15px;
  color: inherit;
}
.paper :deep(span) {
  white-space: inherit;
  overflow: visible;
  text-align: inherit;
}
.paper :deep(table) {
  width: 100%;
  border-collapse: collapse;
  margin-bottom: 12px;
}
.paper :deep(td) {
  border: 1px solid #bbb;
  padding: 6px;
  vertical-align: top;
}
.paper :deep(img) {
  max-width: 100%;
}
.divider { width: 1px; height: 20px; border-radius: 0; background: var(--line); margin: 0 4px; }
header strong { text-align: left; unicode-bidi: plaintext; }
</style>
