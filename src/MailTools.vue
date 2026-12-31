<script setup lang="ts">
import { vModalFocus } from "./modalFocus";
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import {
  X,
  Download,
  ArrowUp,
  ArrowDown,
  Plus,
  Trash2,
  Paperclip,
  ListFilter,
  RefreshCw,
} from "lucide-vue-next";
import AttachmentPreview from "./AttachmentPreview.vue";
import { canPreview, type PreviewFile } from "./preview";
type FileRow = {
  id: number;
  index: number;
  name: string;
  subject: string;
  sender: string;
  category: string;
  bytes: number;
  stamp: number;
  sent: boolean;
};
type Condition = { field: string; value: string; exclude: boolean };
type Rule = {
  name: string;
  enabled: boolean;
  any: boolean;
  conditions: Condition[];
  seen: boolean;
  star: boolean;
  mute: boolean;
  target: string;
};
const props = defineProps<{
  mode: "attachments" | "rules";
  folders: { id: number; name: string }[];
  pending: number;
  createFolder: () => Promise<string>;
  call: <T = void>(op: string, p?: object) => Promise<T>;
  ask: (
    title: string,
    message: string,
    ok?: string,
    danger?: boolean,
  ) => Promise<boolean>;
}>();
const emit = defineEmits<{
  close: [];
  open: [id: number];
  notice: [message: string];
  applied: [];
}>();
const filesMode = props.mode === "attachments";
const error = ref(""),
  busy = ref(false),
  status = ref("");
const filters = ref({
  q: "",
  direction: "",
  category: "",
  days: 0,
  min: 0,
  inline: false,
  largest: false,
});
const rows = ref<FileRow[]>([]),
  total = ref(0),
  page = ref(0),
  picked = ref<string[]>([]);
const previewFiles = ref<PreviewFile[]>([]);
const previewStart = ref(0);
const key = (r: FileRow) => r.id + "-" + r.index;
const size = (n: number) =>
  n >= 1048576
    ? (n / 1048576).toFixed(1) + " MB"
    : n >= 1024
      ? Math.ceil(n / 1024) + " KB"
      : n + " B";
let request = 0,
  timer: number;
async function run(fn: () => Promise<void>) {
  if (busy.value) return;
  busy.value = true;
  error.value = status.value = "";
  try {
    await fn();
  } catch (e) {
    status.value = "";
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}
async function load(): Promise<void> {
  const seq = ++request;
  try {
    const f = filters.value;
    const data = await props.call<{ rows: FileRow[]; total: number }>(
      "attachments",
      {
        ...f,
        since: f.days ? Math.floor(Date.now() / 1000) - f.days * 86400 : 0,
        offset: page.value * 50,
      },
    );
    if (seq !== request) return;
    if (!data.rows.length && page.value) {
      page.value = 0;
      return load();
    }
    rows.value = data.rows;
    total.value = data.total;
    picked.value = picked.value.filter((k) =>
      data.rows.some((r) => key(r) === k),
    );
  } catch (e) {
    if (seq === request) error.value = String(e);
  }
}
function changePage(n: number) {
  page.value = n;
  picked.value = [];
  void load();
}
watch(
  filters,
  () => {
    request++;
    clearTimeout(timer);
    timer = window.setTimeout(() => changePage(0), 200);
  },
  { deep: true },
);
watch(
  () => props.pending,
  () => {
    if (filesMode && !picked.value.length) void load();
  },
);
function saveBatch() {
  const items = rows.value
    .filter((r) => picked.value.includes(key(r)))
    .map((r) => [r.id, r.index]);
  run(async () => {
    const result = await props.call<{ saved: number; failure: string } | null>(
      "save_attachments",
      { items },
    );
    if (result)
      status.value =
        "已保存 " +
        result.saved +
        " / " +
        items.length +
        " 个附件" +
        (result.failure ? " · " + result.failure : "");
  });
}
function saveOne(r: FileRow) {
  run(async () => {
    if (await props.call<boolean>("save", { id: r.id, index: r.index }))
      status.value = "已保存 " + r.name;
  });
}
function showFile(r: FileRow) {
  previewFiles.value = rows.value.filter(canPreview);
  previewStart.value = previewFiles.value.findIndex(f => f.id === r.id && f.index === r.index);
}
const rules = ref<Rule[]>([]),
  selected = ref(0),
  ready = ref(false);
let original = "";
const current = computed(() => rules.value[selected.value]);
const fields = {
  sender: "发件人",
  subject: "主题",
  to: "收件人",
  cc: "抄送",
  body: "正文",
  filename: "附件名",
  files: "附件",
};
const condition = (): Condition => ({
  field: "sender",
  exclude: false,
  value: "",
});
function add() {
  rules.value.push({
    name: "新规则 " + (rules.value.length + 1),
    enabled: true,
    any: false,
    conditions: [condition()],
    seen: false,
    star: false,
    mute: false,
    target: "",
  });
  selected.value = rules.value.length - 1;
}
function move(delta: number) {
  const i = selected.value;
  rules.value.splice(i + delta, 0, ...rules.value.splice(i, 1));
  selected.value += delta;
}
async function remove() {
  if (
    await props.ask(
      "删除规则",
      "删除「" + current.value.name + "」？保存后生效。",
      "删除",
      true,
    )
  ) {
    rules.value.splice(selected.value, 1);
    selected.value = Math.max(0, selected.value - 1);
  }
}
type RulePreview = {
  token: string;
  scanned: number;
  matched: number;
  changed: number;
  failed: number;
  moves: number;
  links: number;
  seen: number;
  stars: number;
};
const runAll = ref(false);
function executeRules() {
  run(async () => {
    const chosen = runAll.value ? rules.value.filter(r => r.enabled) : [current.value];
    const scope = runAll.value ? "全部 " + chosen.length + " 条启用规则" : "「" + current.value.name + "」";
    const unsaved = JSON.stringify(rules.value) !== original;
    status.value = "正在扫描本地收件箱…";
    const preview = await props.call<RulePreview>("preview_rules", { rules: chosen });
    const summary = "扫描 " + preview.scanned + " 封，匹配 " + preview.matched + " 封" +
      (preview.failed ? "，无法读取 " + preview.failed + " 封" : "");
    const actions = [
      preview.moves && "为 " + preview.moves + " 封邮件新增 " + preview.links + " 个分类关联",
      preview.seen && "标为已读 " + preview.seen + " 封",
      preview.stars && "添加星标 " + preview.stars + " 封",
    ].filter(Boolean).join("，");
    status.value = summary;
    const apply = preview.changed > 0 && await props.ask(
      "对收件箱执行规则",
      [scope, summary + "，将更改 " + preview.changed + " 封。", actions + "。",
       preview.seen || preview.stars ? "已读和星标将同步到服务器。" : "",
       unsaved ? "本次使用当前编辑内容，不会自动保存规则。" : ""].filter(Boolean).join("\n"),
      "确认执行",
    );
    if (!apply) {
      await props.call("finish_rules", { token: preview.token, apply: false });
      status.value = summary + (preview.changed ? "，已取消" : "，无需更改");
      return;
    }
    status.value = "正在执行规则…";
    const result = await props.call<{applied:number;skipped:number}>("finish_rules", {
      token: preview.token, apply: true,
    });
    status.value = "已处理 " + result.applied + " 封" +
      (result.skipped ? "，状态已变化跳过 " + result.skipped + " 封" : "") +
      (preview.failed ? "，无法读取 " + preview.failed + " 封" : "");
    emit("applied");
  });
}
function saveRules() {
  run(async () => {
    await props.call("save_rules", { rules: rules.value });
    emit("close");
    emit("notice", "收信规则已保存");
  });
}
function addFolder() {
  const rule = current.value;
  run(async () => {
    const id = await props.createFolder();
    if (id) rule.target = id;
  });
}
async function close() {
  if (
    !busy.value &&
    (filesMode ||
      !ready.value ||
      JSON.stringify(rules.value) === original ||
      (await props.ask("放弃修改", "收信规则还没有保存。", "放弃修改", true)))
  )
    emit("close");
}
onMounted(() => {
  if (filesMode) void load();
  else
    run(async () => {
      rules.value = await props.call<Rule[]>("rules");
      original = JSON.stringify(rules.value);
      ready.value = true;
    });
});
onUnmounted(() => clearTimeout(timer));
</script>
<template>
  <div v-modal-focus class="overlay tools" @keydown.esc.prevent="close" @click.self="close">
    <div class="window" :aria-label="filesMode ? '附件管理' : '收信规则'" role="dialog" aria-modal="true">
      <header>
        <Paperclip v-if="filesMode" /><ListFilter v-else />
        <h2>{{ filesMode ? "附件管理" : "自动收信规则" }}</h2>
        <small v-if="filesMode"
          >{{ total }} 个附件
          {{ pending ? " · 正在索引，剩余 " + pending + " 封" : "" }}</small
        ><b />
        <button v-if="filesMode" title="刷新" @click="load">
          <RefreshCw />
        </button>
        <button title="关闭" @click="close"><X /></button>
      </header>
      <template v-if="filesMode">
        <div class="strip">
          <input
            v-model="filters.q"
            type="search"
            placeholder="搜索附件名、主题、发件人"
          />
          <select v-model="filters.category">
            <option value="">全部类型</option>
            <option
              v-for="item in [
                '表格',
                '文档',
                '演示',
                'PDF',
                '图片',
                '压缩包',
                '其他',
              ]"
              :key="item"
            >
              {{ item }}
            </option>
          </select>
          <select v-model="filters.direction">
            <option value="">全部来源</option>
            <option value="received">非已发送</option>
            <option value="sent">已发送</option>
          </select>
          <select v-model="filters.days">
            <option :value="0">全部时间</option>
            <option v-for="d in [7, 30, 90, 365]" :key="d" :value="d">
              近 {{ d }} 天
            </option>
          </select>
          <select v-model="filters.min">
            <option :value="0">全部大小</option>
            <option v-for="n in [1, 5, 10, 20]" :key="n" :value="n * 1048576">
              ≥ {{ n }} MB
            </option>
          </select>
        </div>
        <div class="strip selection-strip">
          <label
            ><input
              type="checkbox"
              :checked="!!rows.length && picked.length === rows.length"
              @change="
                picked = picked.length === rows.length ? [] : rows.map(key)
              "
            />本页全选</label
          >
          <label
            ><input
              type="checkbox"
              v-model="filters.inline"
            />显示内嵌图片</label
          >
          <label
            ><input
              type="checkbox"
              v-model="filters.largest"
            />大文件优先</label
          ><b />
          <button
            class="primary"
            :disabled="busy || !picked.length"
            @click="saveBatch"
          >
            <Download />批量保存 {{ picked.length || "" }}
          </button>
        </div>
        <div class="scroll">
          <div class="file headings">
            <span /><span>附件名称</span><span>来源邮件 · 点击查看</span
            ><span>大小</span><span>日期</span><span />
          </div>
          <div v-for="r in rows" :key="key(r)" class="file">
            <input type="checkbox" :value="key(r)" v-model="picked" />
            <div>
              <button
                class="link"
                :title="r.name"
                @click="canPreview(r) ? showFile(r) : saveOne(r)"
              >
                {{ r.name }}</button
              ><small
                >{{ r.category
                }}{{ canPreview(r) ? " · 点击预览" : "" }}</small
              >
            </div>
            <div>
              <button
                class="link"
                :title="r.subject"
                @click="emit('open', r.id)"
              >
                {{ r.subject || "无主题" }}</button
              ><small :title="r.sender"
                >{{ r.sent ? "已发送 · " : "" }}{{ r.sender }}</small
              >
            </div>
            <span>{{ size(r.bytes) }}</span><span>{{
              new Date(r.stamp * 1000).toLocaleDateString("zh-CN")
            }}</span>
            <button title="另存为" @click="saveOne(r)"><Download /></button>
          </div>
          <p v-if="!rows.length">
            {{ pending ? "正在整理附件…" : "没有符合条件的附件" }}
          </p>
        </div>
        <div class="strip">
          <small>批量保存自动添加编号，跳过已有文件</small><b /><button
            :disabled="!page"
            @click="changePage(page - 1)"
          >
            上一页</button
          >{{ page + 1 }} / {{ Math.max(1, Math.ceil(total / 50))
          }}<button
            :disabled="(page + 1) * 50 >= total"
            @click="changePage(page + 1)"
          >
            下一页
          </button>
        </div>
        <AttachmentPreview v-if="previewFiles.length" :files="previewFiles" :start="previewStart" :call="call" @close="previewFiles = []" />
      </template>
      <template v-else>
        <div class="strip">
          <small
            >新邮件会应用所有命中的启用规则。多条规则可将同一封邮件归入多个文件夹。</small
          >
        </div>
        <div class="strip execution" v-if="ready && rules.length">
          <select v-model="runAll" :disabled="busy" aria-label="立即执行范围">
            <option :value="false">当前规则</option>
            <option :value="true">全部启用规则</option>
          </select>
          <button class="secondary" :disabled="busy || (runAll ? !rules.some(r => r.enabled) : !current?.enabled)" @click="executeRules">立即执行</button>
          <small v-if="!runAll && !current?.enabled">请先启用当前规则</small>
          <small v-else>预览收件箱全部邮件，保留已有分类</small>
        </div>
        <div class="split" :inert="busy">
          <div class="scroll side">
            <button class="secondary" :disabled="!ready" @click="add">
              <Plus />新建规则
            </button>
            <button
              v-for="(r, i) in rules"
              :key="i"
              :class="{ active: selected === i }"
              @click="selected = i"
            >
              <span>{{ i + 1 }}. {{ r.name || "未命名" }}</span
              ><small v-if="!r.enabled">停用</small>
            </button>
          </div>
          <div v-if="current" class="scroll settings">
            <div class="strip">
              <input v-model="current.name" placeholder="规则名称" /><label
                ><input type="checkbox" v-model="current.enabled" />启用</label
              >
              <button :disabled="!selected" title="上移" @click="move(-1)">
                <ArrowUp />
              </button>
              <button
                :disabled="selected === rules.length - 1"
                title="下移"
                @click="move(1)"
              >
                <ArrowDown />
              </button>
              <button title="删除规则" @click="remove"><Trash2 /></button>
            </div>
            <div class="strip">
              <strong>匹配条件</strong
              ><select v-model="current.any">
                <option :value="false">全部满足</option>
                <option :value="true">任一满足</option></select
              ><b /><button @click="current.conditions.push(condition())">
                <Plus />添加条件
              </button>
            </div>
            <div class="strip" v-for="(c, i) in current.conditions" :key="i">
              <select v-model="c.field">
                <option v-for="(label, key) in fields" :key="key" :value="key">
                  {{ label }}
                </option>
              </select>
              <select v-model="c.exclude">
                <option :value="false">
                  {{ c.field === "files" ? "有附件" : "包含" }}
                </option>
                <option :value="true">
                  {{ c.field === "files" ? "无附件" : "不包含" }}
                </option>
              </select>
              <input
                v-if="c.field !== 'files'"
                v-model="c.value"
                placeholder="关键词，忽略大小写"
              /><b v-else />
              <button
                :disabled="current.conditions.length === 1"
                title="移除条件"
                @click="current.conditions.splice(i, 1)"
              >
                <X />
              </button>
            </div>
            <div class="strip"><strong>执行动作</strong></div>
            <div class="strip">
              <label
                ><input v-model="current.seen" type="checkbox" />标为已读</label
              >
              <label
                ><input v-model="current.star" type="checkbox" />添加星标</label
              >
              <label
                ><input
                  v-model="current.mute"
                  type="checkbox"
                />不弹出通知</label
              >
            </div>
            <div class="strip">
              本地分类<select v-model="current.target">
                <option value="">不添加分类</option>
                <option v-for="f in folders" :key="f.id" :value="String(f.id)">{{ f.name }}</option>
              </select>
              <button :disabled="busy" @click="addFolder"><Plus />新建文件夹</button>
            </div>
            <small>分类后，收件箱和本地文件夹会显示同一封邮件。</small>
          </div>
          <div v-else-if="ready" class="rule-empty">
            <ListFilter /><strong>还没有收信规则</strong>
            <span>按发件人、主题等条件自动归类邮件。</span>
            <button class="primary" @click="add"><Plus />新建规则</button>
          </div>
        </div>
        <div class="strip">
          <small>{{ status }}</small
          ><b /><button @click="close">取消</button
          ><button
            class="primary"
            :disabled="busy || !ready || JSON.stringify(rules) === original"
            @click="saveRules"
          >
            保存全部规则
          </button>
        </div>
      </template>
      <div class="strip" v-if="error || (filesMode && status)">
        {{ error || status }}
      </div>
    </div>
  </div>
</template>
<style scoped>
.tools {
  z-index: 15;
}
.window {
  width: min(1020px, 95vw);
  height: min(720px, 90vh);
  display: flex;
  flex-direction: column;
  background: var(--bg);
  border-radius: var(--dialog-radius);
  overflow: hidden;
  box-shadow: 0 22px 70px var(--shadow);
}
header,
.strip {
  display: flex;
  gap: 12px;
  align-items: center;
  padding: 10px 20px;
  flex-wrap: wrap;
  border-bottom: 1px solid var(--line);
}
header {
  min-height: 56px;
}
h2 {
  margin: 0;
  font-size: 18px;
}
input:not([type="checkbox"]),
select {
  min-width: 0;
  width: auto;
  background: var(--field);
  color: var(--text);
  padding: 8px;
  border-radius: 7px;
  border: 1px solid var(--input-border);
  outline-color: var(--blue);
  max-width: 100%;
}
input:not([type="checkbox"]) {
  flex: 1;
}
label {
  display: flex;
  align-items: center;
  gap: 4px;
}
small {
  color: var(--dim);
}
.scroll {
  flex: 1;
  min-height: 0;
  overflow: auto;
}
.file {
  display: grid;
  align-items: center;
  grid-template-columns: 20px minmax(0, 1fr) minmax(0, 1fr) 84px 96px 42px;
  gap: 12px;
  padding: 9px 18px;
  border-bottom: 1px solid var(--line);
  font-size: 13px;
}
.file:hover {
  background: var(--row-hover);
}
.file.headings {
  position: sticky;
  top: 0;
  background: var(--panel);
  color: var(--dim);
}
.link,
.file small,
.side span {
  display: block;
  text-align: left;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  width: 100%;
}
.link {
  padding: 0 0 4px;
}
.link:hover {
  color: var(--blue);
  background: none;
}
.split {
  display: grid;
  grid-template-columns: 235px minmax(0, 1fr);
  min-height: 0;
  flex: 1;
  border-bottom: 1px solid var(--line);
}
.side {
  background: var(--panel);
  padding: 14px;
}
.side button {
  width: 100%;
  margin-bottom: 6px;
}
.settings {
  padding: 12px 20px;
}
.settings .strip {
  padding: 8px 0;
  border: none;
}
.settings strong {
  margin: 15px 0;
}
p {
  align-self: center;
  text-align: center;
  color: var(--dim);
}
.selection-strip { background: var(--panel); }
.secondary { color: var(--blue); background: var(--accent); min-height: 34px; border-radius: var(--control-radius); }
.secondary:hover { background: var(--light); }
.rule-empty { display: grid; justify-items: center; align-content: center; gap: 12px; color: var(--dim); }
.rule-empty svg { width: 32px; height: 32px; }
.rule-empty button svg { width: 16px; height: 16px; }
.rule-empty strong { font-size: 17px; color: var(--text); }
.window > .strip:has(.primary:last-child) { min-height: 56px; }
</style>
