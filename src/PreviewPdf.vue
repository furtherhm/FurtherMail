<script setup lang="ts">
import { ref, onMounted, onBeforeUnmount, watch, nextTick } from "vue";
import * as pdf from "pdfjs-dist/legacy/build/pdf.mjs";
import worker from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";

pdf.GlobalWorkerOptions.workerSrc = worker;
const props = defineProps<{ bytes: Uint8Array; zoom: number }>();
const count = ref(0),
  current = ref(1),
  box = ref<HTMLDivElement>(),
  error = ref("");
const width = ref(800),
  height = ref(1050);
let doc: pdf.PDFDocumentProxy | undefined,
  task: pdf.PDFDocumentLoadingTask | undefined;
let viewer: IntersectionObserver | undefined,
  resize: ResizeObserver | undefined,
  resizeTimer: number | undefined,
  disposed = false;
const events = new AbortController();
const density = ref(Math.max(2, window.devicePixelRatio));
const active = new Map<HTMLElement, { cancel: () => void }>();
function clear(el: HTMLElement) {
  active.get(el)?.cancel();
  active.delete(el);
  const canvas = el.querySelector("canvas");
  if (canvas) canvas.width = canvas.height = 0;
  el.replaceChildren();
}
async function draw(el: HTMLElement) {
  if (!doc || active.has(el)) return;
  const job = { cancel: (): void => {} };
  active.set(el, job);
  try {
    const page = await doc.getPage(Number(el.dataset.page));
    if (active.get(el) !== job) return;
    const view = page.getViewport({ scale: 1 });
    // Supersample small text, bounding the backing buffer at 48 MB per page.
    const scale = Math.min(
      (width.value * props.zoom * density.value) / view.width,
      Math.sqrt(12e6 / (view.width * view.height)),
      8192 / Math.max(view.width, view.height),
    );
    const vp = page.getViewport({ scale });
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(vp.width));
    canvas.height = Math.max(1, Math.round(vp.height));
    el.style.aspectRatio = vp.width + "/" + vp.height;
    el.append(canvas);
    const render = page.render({ canvas, viewport: vp });
    job.cancel = () => render.cancel();
    await render.promise;
  } catch {
    if (active.get(el) === job) el.textContent = "此页无法显示";
  }
}
function pages() {
  return Array.from(
    box.value?.querySelectorAll<HTMLElement>("[data-page]") || [],
  );
}
function go(n: number) {
  const page = pages()[n - 1];
  if (page && box.value) box.value.scrollTop = page.offsetTop - 12;
}
function scroll() {
  if (!box.value) return;
  const y = box.value.scrollTop + box.value.clientHeight * 0.4;
  for (const el of pages())
    if (el.offsetTop + el.offsetHeight >= y) {
      current.value = Number(el.dataset.page);
      break;
    }
}
let searchId = 0;
async function find(q: string) {
  const id = ++searchId;
  if (!doc) return false;
  const start = current.value;
  for (let i = 0; i < count.value; i++) {
    const n = ((start + i) % count.value) + 1;
    const text = await (await doc.getPage(n)).getTextContent();
    if (disposed || id !== searchId) return false;
    if (
      text.items
        .map((t) => ("str" in t ? t.str : ""))
        .join("")
        .toLowerCase()
        .includes(q.toLowerCase())
    ) {
      go(n);
      return true;
    }
  }
  return false;
}
defineExpose({ find });
onMounted(async () => {
  try {
    const base = new URL(
      import.meta.env.DEV ? "/node_modules/pdfjs-dist/" : "/pdf/",
      location.href,
    ).href;
    task = pdf.getDocument({
      data: props.bytes.slice(),
      useWasm: false,
      useWorkerFetch: true,
      cMapUrl: base + "cmaps/",
      cMapPacked: true,
      standardFontDataUrl: base + "standard_fonts/",
      wasmUrl: base + "wasm/",
    });
    doc = await task.promise;
    if (disposed) return;
    if (doc.numPages > 2000) throw Error("PDF 超过 2000 页，请另存为后打开");
    const first = (await doc.getPage(1)).getViewport({ scale: 1 });
    if (disposed) return;
    function fit() {
      if (!box.value || disposed) return;
      width.value = Math.max(1, Math.min(960, box.value.clientWidth - 44));
      height.value = Math.round((first.height * width.value) / first.width);
      density.value = Math.max(2, window.devicePixelRatio);
    }
    fit();
    const scheduleFit = () => {
      clearTimeout(resizeTimer);
      resizeTimer = window.setTimeout(fit, 120);
    };
    resize = new ResizeObserver(scheduleFit);
    resize.observe(box.value!);
    window.addEventListener("resize", scheduleFit, { signal: events.signal });
    count.value = doc.numPages;
    await nextTick();
    if (disposed) return;
    viewer = new IntersectionObserver(
      (entries) => {
        if (disposed) return;
        for (const e of entries) {
          const el = e.target as HTMLElement;
          if (e.isIntersecting) void draw(el);
          else clear(el);
        }
      },
      { root: box.value, rootMargin: "400px 0px" },
    );
    pages().forEach((el) => viewer!.observe(el));
  } catch (e) {
    error.value =
      e instanceof Error && e.name === "PasswordException"
        ? "PDF 已加密，请另存为后打开"
        : e instanceof Error && e.message.startsWith("PDF 超过")
          ? e.message
          : "无法打开 PDF，请检查文件是否损坏";
  }
});
watch(
  [() => props.zoom, width, density],
  async () => {
    const n = current.value;
    await nextTick();
    if (disposed) return;
    go(n);
    for (const el of [...active.keys()]) {
      clear(el);
      void draw(el);
    }
  },
);
onBeforeUnmount(() => {
  disposed = true;
  viewer?.disconnect();
  events.abort();
  resize?.disconnect();
  clearTimeout(resizeTimer);
  for (const el of active.keys()) clear(el);
  void task?.destroy().catch(() => {});
});
</script>
<template>
  <div v-if="count" class="pdf-nav">
    <button :disabled="current <= 1" @click="go(current - 1)">上一页</button
    >{{ current }} / {{ count
    }}<button :disabled="current >= count" @click="go(current + 1)">
      下一页
    </button>
  </div>
  <div class="pdf-body" ref="box" @scroll="scroll">
    <div v-if="!count" class="muted preview-state" :role="error ? 'alert' : 'status'">{{ error || "正在读取 PDF…" }}</div>
    <div
      v-for="n in count"
      :key="n"
      :data-page="n"
      :style="{ width: width * zoom + 'px', aspectRatio: width + '/' + height }"
    ></div>
  </div>
</template>
<style scoped>
.pdf-nav {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 14px;
  font-size: 13px;
  background: var(--bg);
}
.pdf-body {
  flex: 1;
  overflow: auto;
  position: relative;
  padding: 12px;
}
[data-page] {
  margin: 0 auto 14px;
  background: white;
  color: #444;
  box-shadow: 0 2px 8px #0002;
}
[data-page] :deep(canvas) {
  display: block;
  width: 100%;
  height: 100%;
}
</style>
