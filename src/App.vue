<script setup lang="ts">
import RecipientInput from "./RecipientInput.vue";
import { vModalFocus } from "./modalFocus";
import { useMentions } from "./useMentions";
import { AtSign, Ellipsis, Tags, Rows3, CircleAlert, CircleCheck } from "lucide-vue-next";
import { ref, reactive, computed, watch, onMounted, onUnmounted, nextTick } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useMailFeed, type Row } from "./useMailFeed";
import { useMailLayout } from "./useMailLayout";
import McpPanel from "./McpPanel.vue";
import McpReview from "./McpReview.vue";
import UpdatePanel from "./UpdatePanel.vue";
import { useUpdates } from "./useUpdates";
import SettingsWindow, { type SettingsPage } from "./SettingsWindow.vue";
import SignatureDialog from "./SignatureDialog.vue";
import { defaultFont, fonts, sizes, loadSignature, SignatureBlock, signatureHtml, signatureRange, type Signature } from "./signature";
import AttachmentPreview from "./AttachmentPreview.vue";
import { canPreview, type PreviewFile } from "./preview";
import MailContextMenu from "./MailContextMenu.vue";
import MailTools from "./MailTools.vue";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { renderMail } from "./mailHtml";
import { translatedHtml, translatedText } from "./translate";
import { tableFromClipboard, type PastedTable } from "./pasteTable";
import { replyQuote, replyBody, type ReplyRequest } from "./replyBody";
import { cleanPaste, collectBody, plainToHtml, prepareReplyHtml } from "./composeHtml";
import { useEditor, EditorContent } from "@tiptap/vue-3";
import Code from "@tiptap/extension-code";
import StarterKit from "@tiptap/starter-kit";
import {
  Color,
  FontFamily,
  FontSize,
  TextStyle,
} from "@tiptap/extension-text-style";
import TextAlign from "@tiptap/extension-text-align";
import Placeholder from "@tiptap/extension-placeholder";
import { AlignableImage, MailTable, MailTableCell, MailTableHeader, MailTableRow } from "./editorExtensions";
import {
  Mail,
  MailOpen,
  Pencil,
  ShieldAlert,
  ListFilter,
  Star,
  Inbox,
  Folder,
  Settings,
  SquarePen,
  Search,
  RefreshCw,
  Pause,
  ChevronDown,
  ChevronUp,
  X,
  Paperclip,
  Reply,
  ReplyAll,
  Forward,
  Download,
  Send,
  Plus,
  ShieldCheck,
  ArrowRight,
  HardDrive,
  PanelLeft,
  Bold,
  Italic,
  Underline,
  Strikethrough,
  List,
  ListOrdered,
  TextQuote,
  Link,
  RemoveFormatting,
  ImagePlus,
  Sun,
  Moon,
  Users,
  Trash2,
  SlidersHorizontal,
  CheckSquare,
  StarOff,
  AlignLeft,
  AlignCenter,
  AlignRight,
  AlignJustify,
  Undo2,
  Redo2,
  Scaling,
  Minus,
  PenLine,
  Languages,
  LoaderCircle,
} from "lucide-vue-next";
const defaults = {
  email: "",
  login: "",
  host: "",
  port: 993,
  start: false,
  smtp: "",
  sport: 465,
  sstart: false,
  sent: "",
};
type Account = typeof defaults;
type Detail = {
  to: string[];
  cc: string[];
  reply: string[];
  text: string;
  html: string;
  mid: string;
  attachments: {
    name: string;
    size: number;
    image: boolean;
    cid: string | null;
    src: string | null;
  }[];
};
type Schedule = {
  mode: "realtime" | "timed" | "manual";
  minutes: number;
  fullMinutes: number;
  indexing: boolean;
};
const defaultSchedule: Schedule = { mode: "realtime", minutes: 5, fullMinutes: 30, indexing: true };
const schedule = ref({ ...defaultSchedule });
const savingSchedule = ref(false);
type Info = {
  schedule: Schedule;
  signature: string;
  hideClassifiedInbox: boolean;
  pendingFlags: number;
  mailTotal: number;
  indexedPending: number;
  indexFailures: number;
  indexError: string;
  sentTarget: string | null;
  sentDiscovery?: {
    preferred: string;
    automatic: string | null;
    alternatives: { key: string; label: string }[];
  } | null;
  account: Account | null;
  targets: {
    key: string;
    label: string;
    sent: boolean;
    total: number | null;
    local: number | null;
  }[];
  folders: { id: number; name: string; total: number; unread: number }[];
  status: string;
  listener: string;
  revision: number;
  paused: boolean;
  flagError: string;
  running: boolean;
  root: string;
  defaultRoot: string;
  dndStart: string;
  dndEnd: string;
  translate: {
    baseUrl: string;
    model: string;
    target: string;
    hasKey: boolean;
  };
};
type Pick = { token: string; name: string };
type Contact = { email: string; name: string; note: string; manual: boolean };
type ContactMode = "manage" | "to" | "cc" | "bcc";
type RecipientField = "to" | "cc" | "bcc";
type SavedSearch = { id: number; name: string; query: string };
type ReeditData = {
  to: string;
  cc: string;
  bcc: string;
  subject: string;
  html: string;
  text: string;
  inline: { cid: string | null; src: string | null }[];
  files: Pick[];
};
type DraftData = {
  id: number;
  to: string;
  cc: string;
  bcc: string;
  subject: string;
  html: string;
  mid: string;
  forward: number | null;
  files: Pick[];
};
const nativeWindow = getCurrentWindow();
const [role, mode, sourceId] = nativeWindow.label.split("-");
const composing = role === "compose";
const { collapsed, density, layout, panes, dragging, start, move, finish, adjust } =
  useMailLayout(!composing, measureAttachments);
const info = ref<Info>({
  schedule: { ...defaultSchedule },
  signature: "",
  hideClassifiedInbox: false,
  pendingFlags: 0,
  mailTotal: 0,
  indexedPending: 0,
  indexFailures: 0,
  indexError: "",
  sentTarget: null,
  account: null,
  targets: [],
  folders: [],
  running: false,
  listener: "",
  revision: 0,
  paused: false,
  flagError: "",
  status: "",
  root: "",
  defaultRoot: "",
  dndStart: "",
  dndEnd: "",
  translate: { baseUrl: "", model: "", target: "简体中文", hasKey: false },
});
const acc = computed(() => info.value.account);
const dark = ref(document.body.classList.contains("dark"));
const systemTheme = window.matchMedia("(prefers-color-scheme: dark)");
const theme = ref(localStorage.getItem("furthermail-theme") || "system");
function applyTheme() {
  dark.value = theme.value === "dark" || (theme.value === "system" && systemTheme.matches);
  document.body.classList.toggle("dark", dark.value);
}
function receiveTheme(e: StorageEvent) {
  if (e.key === "furthermail-theme") theme.value = e.newValue || "system";
}
function toggleTheme() {
  theme.value = dark.value ? "light" : "dark";
}
watch(theme, (value) => {
  if (value === "system") localStorage.removeItem("furthermail-theme");
  else localStorage.setItem("furthermail-theme", value);
  applyTheme();
});
systemTheme.addEventListener("change", applyTheme);
window.addEventListener("storage", receiveTheme);
onUnmounted(() => {
  systemTheme.removeEventListener("change", applyTheme);
  window.removeEventListener("storage", receiveTheme);
});
const call = <T = void,>(op: string, p: object = {}) =>
  invoke<T>("request", { op, p });
const form = ref({ ...defaults }),
  password = ref(""),
  modal = ref(""),
  busy = ref(false),
  note = ref(""),
  error = ref("");
const everywhere = ref(false);
const folder = ref(0),
  star = ref(false),
  unread = ref(false),
  q = ref(""),
  selected = ref<Row>(),
  detail = ref<Detail>(),
  plain = ref(false);
const translated = ref<{ missing: number; html?: string; text?: string; subject: string }>();
const showTranslated = ref(false);
const translating = ref(false);
let translateRequest = 0;
function popup(event: MouseEvent, id: string) {
  const anchor = (event.currentTarget as HTMLElement).getBoundingClientRect();
  const panel = document.getElementById(id);
  if (!panel) return;
  if (panel.matches(":popover-open")) return panel.hidePopover();
  panel.showPopover();
  const { width, height } = panel.getBoundingClientRect();
  panel.style.left = Math.max(8, Math.min(innerWidth - width - 8, anchor.right - width)) + "px";
  panel.style.top = Math.max(8, anchor.bottom + height + 12 <= innerHeight ?
    anchor.bottom + 6 : anchor.top - height - 6) + "px";
}
function closePopup(id: string) {
  document.getElementById(id)?.hidePopover();
}
const advOpen = ref(false),
  sFrom = ref(""),
  sTo = ref(""),
  dateFrom = ref(""),
  dateTo = ref(""),
  sAttach = ref(false),
  savedSearches = ref<SavedSearch[]>([]),
  savedSearchId = ref(""),
  saveName = ref("");
const selectedIds = ref<number[]>([]);
const selectMode = ref(false);
const moveTarget = ref("");
const confirmOpen = ref(false);
const confirmTitle = ref("");
const confirmMessage = ref("");
const confirmOk = ref("确定");
const confirmDanger = ref(false);
const canImport = ref(false);
type MigrationTask = { done: boolean; kind: "fmail" | "move"; from: string; to: string };
type MigrationProgress = { processed: number; total: number; files: number; totalFiles: number };
const migration = ref<MigrationTask | null>(null);
const migrationCard = ref<HTMLElement | null>(null);
const migrationPhase = ref<"offer" | "copy" | "failed" | "done" | "confirm" | "finishing">("offer");
const migrationProgress = reactive<MigrationProgress>({ processed: 0, total: 0, files: 0, totalFiles: 0 });
const migrationError = ref("");
const migrationBusy = ref(false);
const cancelling = ref(false);
const cleanupFailed = ref(false);
const migrationMessage = computed(() => {
  const detail = migrationError.value;
  if (detail.includes("已取消")) return "复制已取消，原数据未更改。";
  if (cleanupFailed.value) return "未能完成清理。请使用新数据，并保留原目录中的剩余文件。";
  if (/选择空目录|选择其他存储目录|相互嵌套/.test(detail)) return "请另选一个独立的空目录。";
  if (/空间|disk full|os error (112|28)\b/i.test(detail)) return "磁盘空间不足，请释放空间后重试。";
  if (/权限|denied|os error (5|13)\b/i.test(detail)) return "无法读写目录，请检查访问权限后重试。";
  if (/未找到|原存储设备/.test(detail)) return "找不到原数据，请连接原存储设备后重试。";
  if (/校验/.test(detail)) return "数据校验未通过，请关闭其他邮件程序后重试。";
  return migration.value?.kind === "fmail"
    ? "导入未完成，请退出 FMail 并检查磁盘空间和目录权限。"
    : "迁移未完成，请检查存储设备、可用空间和目录权限。";
});
let unlistenStorage: (() => void) | undefined;
let unlistenMailChanged: (() => void) | undefined;
const migrationPercent = computed(() =>
  migrationProgress.total > 0
    ? Math.min(100, Math.floor((migrationProgress.processed * 100) / migrationProgress.total))
    : 0,
);
const migrationMb = (bytes: number) => (bytes / 1048576).toFixed(1) + " MB";
const migrationStatus = computed(() => {
  if (cancelling.value) return "正在取消…";
  if (!migrationProgress.total) return "正在检查原数据…";
  if (migrationPercent.value === 100) return "正在校验复制结果…";
  return "已复制 " + Math.floor(migrationPercent.value / 10) * 10 + "%";
});
watch([migration, migrationPhase], async () => {
  await nextTick();
  const card = migrationCard.value;
  if (!card) return;
  const target = card.querySelector<HTMLElement>("button[data-safe]:not(:disabled)")
    ?? card.querySelector<HTMLElement>("button.primary:not(:disabled)");
  (target ?? card).focus();
});
let confirmResolve: ((value: boolean) => void) | null = null;
const inputOpen = ref(false);
const inputTitle = ref("");
const inputValue = ref("");
let inputResolve: ((value: string | null) => void) | null = null;
function askConfirm(
  title: string,
  message: string,
  ok = "确定",
  danger = false,
): Promise<boolean> {
  confirmTitle.value = title;
  confirmMessage.value = message;
  confirmOk.value = ok;
  confirmDanger.value = danger;
  confirmOpen.value = true;
  return new Promise((resolve) => {
    confirmResolve = resolve;
  });
}
function answerConfirm(value: boolean) {
  if (!confirmResolve) return;
  confirmOpen.value = false;
  const resolve = confirmResolve;
  confirmResolve = null;
  resolve(value);
}
function askText(title: string, value: string): Promise<string | null> {
  inputTitle.value = title;
  inputValue.value = value;
  inputOpen.value = true;
  return new Promise((resolve) => {
    inputResolve = resolve;
  });
}
function answerText(value: string | null) {
  if (!inputResolve) return;
  inputOpen.value = false;
  const resolve = inputResolve;
  inputResolve = null;
  resolve(value);
}
const dndStart = ref(""),
  dndEnd = ref("");
const translateForm = ref({
  baseUrl: "",
  model: "",
  target: "简体中文",
  key: "",
});
const translateTargets = ["简体中文", "繁體中文", "English", "日本語", "한국어"];
const draftId = ref<number | null>(null);
let pendingDraft: Promise<void> | undefined;
const closingDraft = ref("");
const unchangedDraft = ref(false);
const draftSaved = ref("");
let lastDraftSig = "";
const heading = computed(() =>
  star.value
    ? "星标邮件"
    : info.value.folders.find((f) => f.id === folder.value)?.name || "全部邮件",
);
const canReedit = computed(
  () =>
    !!selected.value &&
    (folder.value === -1 || selected.value.recipients != null),
);
const sentDiscovery = computed(() => info.value.sentDiscovery);
const missingSent = computed(() => !!sentDiscovery.value &&
  sentDiscovery.value.preferred === (acc.value?.sent || "") && !info.value.sentTarget);
const automaticSentLabel = computed(() => {
  const label = sentDiscovery.value?.automatic ||
    (!sentDiscovery.value && !acc.value?.sent
      ? info.value.targets.find(t => t.key === info.value.sentTarget)?.label : null);
  return label ? "自动识别（" + label + "）" : "自动识别";
});
const sentChoices = computed(() => [
  ...info.value.targets, ...(sentDiscovery.value?.alternatives || []),
]);
const globalSearch = computed(() => everywhere.value && !!q.value.trim());
const keywords = computed(() =>
  q.value
    .trim()
    .split(/\s+/)
    .filter(Boolean)
    .map((x) => x.toLowerCase()),
);
function excerpt(text: string) {
  if (!keywords.value.length) return [{ text, hit: false }];
  const parts: { text: string; hit: boolean }[] = [];
  let pos = 0;
  const folded = text.toLowerCase();
  while (pos < text.length) {
    const key = keywords.value.find((t) => folded.startsWith(t, pos));
    if (key) {
      parts.push({ text: text.slice(pos, pos + key.length), hit: true });
      pos += key.length;
    } else {
      const ch = text[pos++];
      const last = parts.at(-1);
      if (last && !last.hit) last.text += ch;
      else parts.push({ text: ch, hit: false });
    }
  }
  return parts;
}
function listDate(row: Row) {
  const sent = new Date(row.stamp * 1000);
  const today = new Date();
  if (sent.toDateString() === today.toDateString())
    return sent.toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit", hour12: false });
  if (sent.getFullYear() !== today.getFullYear()) return sent.toLocaleDateString("zh-CN");
  return (sent.getMonth() + 1) + "月" + sent.getDate() + "日";
}
const date = (r: Row) =>
  new Date(r.stamp * 1000).toLocaleString("zh-CN", { hour12: false });
let timer: number,
  toast: number,
  autosaveTimer: number,
  unlisten: (() => void) | undefined;
function tell(msg: string) {
  note.value = msg;
  clearTimeout(toast);
  toast = window.setTimeout(() => (note.value = ""), 4000);
}
async function attempt(fn: () => Promise<void>) {
  error.value = "";
  try {
    await fn();
  } catch (e) {
    error.value = String(e);
  }
}
function listParams() {
  return {
    folder: globalSearch.value ? 0 : folder.value,
    star: globalSearch.value ? false : star.value,
    unread: unread.value,
    q: q.value.trim(),
    from: sFrom.value.trim(),
    to: sTo.value.trim(),
    attach: sAttach.value,
    dateFrom: dateFrom.value
      ? Math.floor(new Date(dateFrom.value + "T00:00:00").getTime() / 1000)
      : null,
    dateTo: dateTo.value
      ? Math.floor(new Date(dateTo.value + "T23:59:59").getTime() / 1000)
      : null,
  };
}
const tool = ref<"attachments" | "rules" | "">("");
async function markScope() {
  const scope = globalSearch.value ? "全部邮件" : heading.value;
  const params = listParams();
  const ids = await call<number[]>("scope_ids", params);
  if (!ids.length) return tell("当前范围没有邮件");
  if (!(await askConfirm("全部标为已读",
    "将「" + scope + "」当前筛选结果的全部 " + ids.length + " 封邮件（含尚未加载的邮件）标为已读，并向服务器重新提交已读状态。仅处理已下载邮件。",
    "全部已读"))) return;
  await call("flag_many", { ids, key: "seen", value: true });
  if (selected.value && ids.includes(selected.value.id)) selected.value.seen = true;
  await refresh();
  tell(info.value.paused ? "本地已标记，恢复同步后写回" : "本地已标记，后台同步中");
}
const { rows, viewport, top, height, added, total, visible, stride, loading, more, failure,
  scroll, selectScope, list, loadMore, toTop } = useMailFeed(listParams, call, density, selected, selectedIds);
const selectedSet = computed(() => new Set(selectedIds.value));
const allSelected = computed(() =>
  rows.value.length > 0 && rows.value.every(r => selectedSet.value.has(r.id)),
);
let defaulted = false;
let refreshId = 0;
let polling = false;
let updating = false;
async function pollStatus() {
  if (document.hidden || polling || updating) return;
  polling = true;
  const id = refreshId;
  try {
    const pulse = await call<PickStatus>("pulse");
    if (id !== refreshId || document.hidden) return;
    if (pulse.revision !== info.value.revision) await refresh(false);
    else Object.assign(info.value, pulse);
  } catch (e) {
    error.value = String(e);
  } finally {
    polling = false;
  }
}
type PickStatus = {
  revision: number; running: boolean; paused: boolean; status: string;
  listener: string; flagError: string; indexError: string;
};
async function refresh(force = true) {
  const id = ++refreshId;
  updating = true;
  let next: Info;
  try {
    next = await call<Info>("state");
  } finally {
    if (id === refreshId) updating = false;
  }
  if (id !== refreshId) return;
  const changed = next.revision !== info.value.revision;
  info.value = next;
  if (!defaulted && next.account) {
    const inbox = next.folders.find((f) => f.name === "收件箱");
    if (inbox) {
      defaulted = true;
      folder.value = inbox.id;
    }
  }
  if (force || changed) await list();
}
const contextMenu = ref<{ row: Row; ids: number[]; x: number; y: number }>();
let anchorId: number | undefined;
let shortcutSelection = false;
function clearSelection() {
  selectedIds.value = [];
  selectMode.value = false;
  shortcutSelection = false;
  anchorId = undefined;
  moveTarget.value = "";
}
watch(() => JSON.stringify(listParams()), () => {
  contextMenu.value = undefined;
  clearSelection();
}, { flush: "sync" });
watch(selectedIds, ids => {
  if (shortcutSelection && !ids.length) clearSelection();
});
function selectRow(r: Row, event: MouseEvent | KeyboardEvent) {
  const additive = event.ctrlKey || event.metaKey;
  if (!additive && !event.shiftKey) {
    if (shortcutSelection) clearSelection();
    anchorId = r.id;
    openRow(r);
    return;
  }
  event.preventDefault();
  const anchor = rows.value.findIndex(x => x.id === anchorId);
  if (!selectMode.value) {
    shortcutSelection = true;
    selectMode.value = true;
    if (additive && anchor >= 0 && selected.value?.id === anchorId)
      selectedIds.value = [rows.value[anchor].id];
  }
  if (event.shiftKey) {
    const end = rows.value.findIndex(x => x.id === r.id);
    if (end < 0) return;
    const start = anchor < 0 ? end : anchor;
    const range = rows.value.slice(Math.min(start, end), Math.max(start, end) + 1).map(x => x.id);
    selectedIds.value = additive ? [...new Set([...selectedIds.value, ...range])] : range;
    if (anchor < 0) anchorId = r.id;
  } else {
    toggleSelectId(r.id);
    anchorId = r.id;
  }
}
function showMailMenu(row: Row, e: MouseEvent | KeyboardEvent) {
  const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
  const pointer = e instanceof MouseEvent && (e.clientX || e.clientY);
  contextMenu.value = {
    row,
    ids: selectedSet.value.has(row.id) ? [...selectedIds.value] : [row.id],
    x: pointer ? e.clientX : rect.left + 16,
    y: pointer ? e.clientY : rect.top + 20,
  };
}
function menuAction(action: (ids: number[], row: Row) => Promise<void>) {
  const menu = contextMenu.value;
  contextMenu.value = undefined;
  if (menu) attempt(() => action(menu.ids, menu.row));
}
function menuClassify(target: string) {
  menuAction((ids, row) => moveLocal(ids,
    ids.length === 1 && row.localIds.includes(Number(target)) ? "remove:" + target : target));
}
function updateSelected(id: number, checked: boolean) {
  if (checked) {
    if (!selectedIds.value.includes(id))
      selectedIds.value = [...selectedIds.value, id];
  } else selectedIds.value = selectedIds.value.filter((x) => x !== id);
}
function toggleSelect(id: number, e: Event) {
  anchorId = id;
  updateSelected(id, (e.target as HTMLInputElement).checked);
}
function toggleSelectId(id: number) {
  updateSelected(id, !selectedIds.value.includes(id));
}
function toggleSelectMode() {
  if (selectMode.value) clearSelection();
  else selectMode.value = true;
}
function toggleAll(e: Event) {
  const checked = (e.target as HTMLInputElement).checked;
  selectedIds.value = checked ? rows.value.map(r => r.id) : [];
}
async function deleteIds(ids: number[]) {
  if (!ids.length) return;
  const permanent = await call<boolean>("includes_trash", { ids });
  if (
    (permanent || folder.value > 0 || ids.length > 1) &&
    !(await askConfirm(
      permanent ? "永久删除邮件" : "删除邮件",
      permanent
        ? `确定永久删除选中的 ${ids.length} 封邮件？此操作无法撤销。`
        : `此操作也会删除服务器邮件。确定删除选中的 ${ids.length} 封邮件？`,
      permanent ? "永久删除" : "删除",
      true,
    ))
  )
    return;
  try {
    const result = await call<string>("delete", { ids });
    tell(result);
  } finally {
    const removed = new Set(ids);
    selectedIds.value = selectedIds.value.filter(id => !removed.has(id));
    if (selected.value && ids.includes(selected.value.id)) {
      selected.value = undefined;
      detail.value = undefined;
    }
    await refresh();
  }
}
async function batchFlag(key: "seen" | "star", value: boolean, ids = [...selectedIds.value]) {
  if (!ids.length) return;
  await call("flag_many", { ids, key, value });
  if (selected.value && ids.includes(selected.value.id)) selected.value[key] = value;
  await refresh();
}
const systemFolders = computed(() => info.value.folders.filter(f => f.id < 0));
const localFolders = computed(() => info.value.folders.filter(f => f.id > 0));
const selectedCategories = computed(() =>
  localFolders.value.filter(f => selected.value?.localIds.includes(f.id)),
);
async function createFolder() {
  const name = await askText("新建本地文件夹", "");
  if (name === null) return "";
  const id = await call<number>("folder_create", { name });
  await refresh();
  return String(id);
}
async function refreshAfterRules() {
  await refresh();
  const id = selected.value?.id;
  if (!id) return;
  const row = await call<Row | null>("mail_row", { id });
  if (selected.value?.id !== id) return;
  if (!row) {
    selected.value = undefined;
    detail.value = undefined;
  } else {
    selected.value = row;
  }
}
async function renameFolder(id: number, oldName: string) {
  const name = await askText("重命名本地文件夹", oldName);
  if (name === null || name === oldName) return;
  await call("folder_rename", { id, name });
  await refresh();
}
async function deleteFolder(id: number, name: string) {
  if (!(await askConfirm("删除本地文件夹", "删除「" + name + "」只会移除此分类，原邮件和其他分类都会保留。", "删除文件夹", true))) return;
  await call("folder_delete", { id });
  if (folder.value === id) choose(-4);
  if (moveTarget.value === String(id)) moveTarget.value = "";
  await refresh();
}
const dragFolderId = ref<number | null>(null);
const folderDrop = ref<{ id: number; after: boolean } | null>(null);
let folderPointer: {
  id: number;
  pointerId: number;
  startX: number;
  startY: number;
  dragging: boolean;
  element: HTMLElement | null;
} | null = null;
function moveFolderPointer(e: PointerEvent) {
  const state = folderPointer;
  if (!state || e.pointerId !== state.pointerId) return;
  if (!state.dragging) {
    if (
      Math.abs(e.clientY - state.startY) < 4 &&
      Math.abs(e.clientX - state.startX) < 4
    ) {
      return;
    }
    state.dragging = true;
    dragFolderId.value = state.id;
    try {
      state.element?.setPointerCapture(state.pointerId);
    } catch {
      /* Pointer capture is best-effort. */
    }
  }
  e.preventDefault();
  const target = document.elementFromPoint(e.clientX, e.clientY);
  const item = target?.closest?.(".local-folder") as HTMLElement | null;
  const id = item ? Number(item.dataset.folderId) : NaN;
  if (!item || !Number.isFinite(id) || id === state.id) {
    folderDrop.value = null;
    return;
  }
  const rect = item.getBoundingClientRect();
  const after = e.clientY >= rect.top + rect.height / 2;
  if (
    !folderDrop.value ||
    folderDrop.value.id !== id ||
    folderDrop.value.after !== after
  ) {
    folderDrop.value = { id, after };
  }
}
function clearFolderPointer() {
  if (!folderPointer) return;
  folderPointer = null;
  window.removeEventListener("pointermove", moveFolderPointer, true);
  window.removeEventListener("pointerup", endFolderPointer, true);
  window.removeEventListener("pointercancel", endFolderPointer, true);
  dragFolderId.value = null;
  folderDrop.value = null;
}
function endFolderPointer(e: PointerEvent) {
  const state = folderPointer;
  if (!state || e.pointerId !== state.pointerId) return;
  const dragged = state.dragging;
  const drop = folderDrop.value;
  clearFolderPointer();
  if (!dragged) return;
  // Suppress the click that follows a drag on the folder button.
  const block = (ev: MouseEvent) => {
    ev.preventDefault();
    ev.stopPropagation();
  };
  window.addEventListener("click", block, true);
  window.setTimeout(() => window.removeEventListener("click", block, true), 0);
  if (e.type === "pointercancel" || !drop || drop.id === state.id) return;
  const current = localFolders.value.map((f) => f.id);
  const ids = current.filter((id) => id !== state.id);
  const targetIndex = ids.indexOf(drop.id);
  if (targetIndex < 0) return;
  ids.splice(targetIndex + (drop.after ? 1 : 0), 0, state.id);
  if (ids.every((id, i) => id === current[i])) return;
  void attempt(async () => {
    await call("folder_reorder", { ids });
    await refresh(false);
  });
}
function startFolderPointer(e: PointerEvent, id: number) {
  if (e.button !== 0 || !e.isPrimary) return;
  const target = e.target as Element | null;
  if (target?.closest(".folder-actions")) return;
  clearFolderPointer();
  folderPointer = {
    id,
    pointerId: e.pointerId,
    startX: e.clientX,
    startY: e.clientY,
    dragging: false,
    element: (target?.closest(".local-folder") as HTMLElement | null) || null,
  };
  window.addEventListener("pointermove", moveFolderPointer, true);
  window.addEventListener("pointerup", endFolderPointer, true);
  window.addEventListener("pointercancel", endFolderPointer, true);
}
async function moveLocal(ids: number[], target: string) {
  if (!ids.length || !target) return;
  if (target === "new") target = await createFolder();
  if (!target) return;
  const remove = target.startsWith("remove:");
  if (remove) target = target.slice(7);
  const result = await call<string>("move", { ids, target, remove });
  tell(result);
  const changed = new Set(ids);
  selectedIds.value = selectedIds.value.filter(id => !changed.has(id));
  moveTarget.value = "";
  const id = selected.value?.id;
  await refresh();
  if (id && ids.includes(id)) {
    const row = await call<Row | null>("mail_row", { id });
    if (selected.value?.id === id) {
      if (!row || (folder.value > 0 && !globalSearch.value && !row.localIds.includes(folder.value))) {
        selected.value = undefined;
        detail.value = undefined;
      } else {
        selected.value = row;
      }
    }
  }
}
function classifyOne(event: Event) {
  const input = event.target as HTMLSelectElement;
  const target = input.value;
  input.value = "";
  const id = selected.value?.id;
  if (id) attempt(() => moveLocal([id], target));
}
function onKeydown(e: KeyboardEvent) {
  if (migration.value) {
    if (e.key === "Escape" && !e.repeat) {
      e.preventDefault();
      if (migrationPhase.value === "copy") void migrationCancel();
      else if (migrationPhase.value === "confirm") migrationPhase.value = "done";
      else if (migrationPhase.value === "done") void migrationFinish(false);
      else if (!migrationBusy.value) void migrationSkip();
    }
    return;
  }
  if (document.querySelector(":popover-open") || previewFiles.value.length || contextMenu.value || document.querySelector("dialog[open]")) return;
  if (modal.value || contactsOpen.value || tool.value || confirmOpen.value || inputOpen.value) return;
  const t = e.target as HTMLElement | null;
  const inputType = t instanceof HTMLInputElement ? t.type : "";
  if (
    t &&
    (t.tagName === "TEXTAREA" ||
      t.tagName === "SELECT" ||
      t.isContentEditable ||
      (t.tagName === "INPUT" &&
        !["checkbox", "radio", "button"].includes(inputType)))
  )
    return;
  if (e.key === "Escape" && selectMode.value) {
    clearSelection();
    return;
  }
  if (e.key !== "Delete") return;
  if (selectedIds.value.length) {
    e.preventDefault();
    attempt(() => deleteIds([...selectedIds.value]));
  } else if (!selectMode.value && selected.value) {
    const id = selected.value.id;
    e.preventDefault();
    attempt(() => deleteIds([id]));
  }
}
async function loadSavedSearches() {
  savedSearches.value = await call<SavedSearch[]>("saved_searches");
}
function clearAdvanced() {
  sFrom.value = "";
  sTo.value = "";
  dateFrom.value = "";
  dateTo.value = "";
  sAttach.value = false;
  savedSearchId.value = "";
}
async function saveSearch() {
  if (!saveName.value.trim()) return;
  const query = JSON.stringify({
    q: q.value,
    from: sFrom.value,
    to: sTo.value,
    attach: sAttach.value,
    dateFrom: dateFrom.value,
    dateTo: dateTo.value,
    unread: unread.value,
    star: star.value,
    everywhere: everywhere.value,
  });
  savedSearches.value = await call<SavedSearch[]>("save_search", {
    name: saveName.value.trim(),
    query,
  });
  saveName.value = "";
  tell("搜索条件已保存");
}
function applySavedSearch() {
  const item = savedSearches.value.find(
    (s) => String(s.id) === savedSearchId.value,
  );
  if (!item) return;
  try {
    const data = JSON.parse(item.query);
    q.value = data.q || "";
    sFrom.value = data.from || "";
    sTo.value = data.to || "";
    sAttach.value = !!data.attach;
    dateFrom.value = data.dateFrom || "";
    dateTo.value = data.dateTo || "";
    unread.value = !!data.unread;
    star.value = !!data.star;
    everywhere.value = !!data.everywhere;
  } catch (e) {
    error.value = "搜索条件格式无效";
  }
}
async function deleteSavedSearch() {
  if (!savedSearchId.value) return;
  await call("delete_search", { id: Number(savedSearchId.value) });
  savedSearchId.value = "";
  await loadSavedSearches();
}
function draftSignature() {
  return JSON.stringify([
    draft.value.to,
    draft.value.cc,
    draft.value.bcc,
    draft.value.subject,
    draft.value.files.map((f) => f.token),
    draft.value.forward,
    editor.value?.getHTML() || "",
  ]);
}
function editorHasContent() {
  const ed = editor.value;
  return !!(
    ed &&
    (ed.getText().trim() || ed.getHTML().includes("<img"))
  );
}
function draftHasContent() {
  return !!(
    draft.value.to.trim() ||
    draft.value.cc.trim() ||
    draft.value.bcc.trim() ||
    draft.value.subject.trim() ||
    draft.value.files.length ||
    editorHasContent()
  );
}
const closeDialog = ref<HTMLDialogElement>();
let readyToSave = false;
let snapshotSig = "";
let snapshotTimer: number;
let needsSnapshot = false;

function scheduleSnapshot() {
  if (!readyToSave || busy.value || modal.value !== "write") return;
  needsSnapshot = true;
  draftSaved.value = "";
  clearTimeout(snapshotTimer);
  snapshotTimer = window.setTimeout(flushSnapshot, 650);
}
function flushSnapshot() {
  if (!needsSnapshot || busy.value || pendingDraft || modal.value !== "write") return;
  needsSnapshot = false;
  pendingDraft = persistDraft(true).catch(e => {
    needsSnapshot = true;
    draftSaved.value = "本地自动保存失败";
    error.value = String(e);
  }).finally(() => { pendingDraft = undefined; });
}
async function persistDraft(local: boolean) {
  const signature = draftSignature();
  if (local && (signature === lastDraftSig || !draftHasContent())) {
    if (snapshotSig) await call("clear_recovery");
    snapshotSig = "";
    draftSaved.value = "";
    return;
  }
  if (local && signature === snapshotSig) {
    draftSaved.value = "已自动保存到本机";
    return;
  }
  const editorHtml = editor.value?.getHTML() || "";
  const text =
    editor.value?.getText({ blockSeparator: "\n" }) || "";
  const body = editor.value
    ? collectBody(editorHtml, text)
    : { html: "", text: "", inline: [] };
  const payload = {
    ...draft.value,
    draftId: draftId.value,
    html: body.html,
    editorHtml,
    text: body.text,
    inline: body.inline,
  };
  if (local) {
    await call("snapshot", payload);
    snapshotSig = signature;
    if (!needsSnapshot) draftSaved.value = "已自动保存到本机";
    return;
  }
  const result = await call<{ id: number }>("save_draft", payload);
  draftId.value = result.id;
  lastDraftSig = signature;
}

async function composeAgain(id: number) {
  const data = await call<ReeditData>("reedit", { id });
  loadContacts().catch(() => undefined);
  draftId.value = null;
  draftSaved.value = "";
  lastDraftSig = "";
  const html = data.html
    ? prepareReplyHtml(data.html, data.inline)
    : plainToHtml(data.text || "");
  draft.value = {
    to: data.to,
    cc: data.cc,
    bcc: data.bcc,
    subject: data.subject,
    html,
    files: data.files,
    mid: "",
    forward: null,
  };
  error.value = "";
  modal.value = "write";
  nextTick(() => {
    setEditorContent(draft.value.html, true);
    lastDraftSig = draftSignature();
  });
}
async function openDraft(id: number) {
  if (!composing) return openComposer("draft", id);
  const data = await call<DraftData>("draft_load", { id });
  draftId.value = data.id;
  draft.value = {
    to: data.to,
    cc: data.cc,
    bcc: data.bcc,
    subject: data.subject,
    html: data.html,
    files: data.files,
    mid: data.mid,
    forward: data.forward,
  };
  modal.value = "write";
  error.value = "";
  draftSaved.value = "";
  lastDraftSig = "";
  nextTick(() => {
    setEditorContent(draft.value.html, true);
    lastDraftSig = draftSignature();
  });
}
function openRow(r: Row) {
  if (selectMode.value) {
    toggleSelectId(r.id);
    return;
  }
  attempt(() => (r.draft ? openDraft(r.id) : read(r)));
}
async function openMail(id: number) {
  const r = await call<Row | null>("mail_row", { id });
  if (!r) return;
  if (r.draft) await openDraft(r.id);
  else await read(r);
}
async function testNotification() {
  await call("test_notification");
  tell("已提交通知。若未弹出，请检查系统通知设置和免打扰模式");
}
async function saveSchedule() {
  const value = { ...schedule.value };
  if (value.mode === "manual") {
    value.minutes = info.value.schedule.minutes;
    value.fullMinutes = info.value.schedule.fullMinutes;
  }
  if (!Number.isInteger(value.minutes) || !Number.isInteger(value.fullMinutes) ||
      value.minutes < 1 || value.fullMinutes > 1440 || value.fullMinutes < value.minutes)
    throw new Error("请输入 1–1440 的整数分钟数，完整核对间隔不能小于收信间隔");
  savingSchedule.value = true;
  try {
    await call("set_schedule", value);
    info.value.schedule = value;
    schedule.value = { ...value };
    tell("收信设置已保存");
  } finally {
    savingSchedule.value = false;
  }
}
async function saveNotifications() {
  await call("set_notifications", {
    dndStart: dndStart.value,
    dndEnd: dndEnd.value,
  });
  await refresh(false);
  tell("通知设置已保存");
}
async function updateHideClassified(value: boolean) {
  await call("set_hide_classified", { value });
  await refresh();
  tell(value ? "收件箱已隐藏已分类邮件" : "收件箱恢复显示已分类邮件");
}
function choose(id = 0, fav = false) {
  if (id === -1 && acc.value && !info.value.paused && info.value.schedule.mode !== "manual")
    attempt(() => call("sync_sent"));
  everywhere.value = false;
  folder.value = id;
  star.value = fav;
  unread.value = false;
  q.value = "";
  selectedIds.value = [];
  selectMode.value = false;
  moveTarget.value = "";
  selected.value = undefined;
  detail.value = undefined;
  attempt(list);
}
type StartupSettings = { enabled: boolean; tray: boolean; moved: boolean };
const startup = ref<StartupSettings>();
const startupPending = ref(false);
const startupError = ref("");
async function updateStartup(enabled?: boolean, tray = true) {
  if (startupPending.value) return;
  startupPending.value = true;
  startupError.value = "";
  try {
    startup.value = enabled === undefined
      ? await call<StartupSettings>("autostart")
      : await call<StartupSettings>("set_autostart", { enabled, tray });
  } catch (e) {
    startupError.value = String(e);
  } finally {
    startupPending.value = false;
  }
}
const update = useUpdates(!composing, askConfirm);
const settingsPage = ref<SettingsPage>("account");
const savingPreferences = ref(false);
const pendingSettings = computed(() => {
  const pending: SettingsPage[] = [];
  const saved = acc.value || defaults;
  if (password.value || (Object.keys(defaults) as (keyof Account)[]).some(k => form.value[k] !== saved[k]))
    pending.push("account");
  const sync = info.value.schedule;
  if ((Object.keys(sync) as (keyof Schedule)[]).some(k => schedule.value[k] !== sync[k]))
    pending.push("sync");
  if (dndStart.value !== info.value.dndStart || dndEnd.value !== info.value.dndEnd)
    pending.push("notifications");
  const t = translateForm.value;
  if (t.key || t.baseUrl !== info.value.translate.baseUrl || t.model !== info.value.translate.model ||
      t.target !== info.value.translate.target) pending.push("translation");
  return pending;
});
watch(settingsPage, page => {
  if (page === "general") void updateStartup();
});
async function closeSettings() {
  if (busy.value || savingPreferences.value || confirmOpen.value || update.phase === "installing") return;
  if (pendingSettings.value.length &&
      !(await askConfirm("放弃未保存的更改？", "已保存的设置会保留。", "放弃更改", true))) return;
  translateForm.value.key = "";
  await close();
}
async function submitSettings() {
  if (busy.value || savingPreferences.value) return;
  if (settingsPage.value === "account") return connect(true);
  const save = { sync: saveSchedule, notifications: saveNotifications, translation: saveTranslate,
    signature: undefined, general: undefined, mcp: undefined, updates: undefined }[settingsPage.value];
  if (!save) return;
  savingPreferences.value = true;
  try {
    await attempt(save);
  } finally {
    savingPreferences.value = false;
  }
}
function settings(page: SettingsPage = "account") {
  settingsPage.value = page;
  schedule.value = { ...info.value.schedule };
  form.value = { ...(acc.value || defaults) };
  password.value = "";
  error.value = "";
  dndStart.value = info.value.dndStart;
  dndEnd.value = info.value.dndEnd;
  translateForm.value = {
    baseUrl: info.value.translate.baseUrl,
    model: info.value.translate.model,
    target: info.value.translate.target,
    key: "",
  };
  modal.value = "settings";
}
async function saveTranslate() {
  const saved = await call<Info["translate"]>("translate_save", {
    baseUrl: translateForm.value.baseUrl,
    model: translateForm.value.model,
    target: translateForm.value.target,
    key: translateForm.value.key,
  });
  info.value.translate = saved;
  translateForm.value.key = "";
  await call("translate_test");
  tell("翻译设置已保存，接口连接成功");
}
async function chooseStorage() {
  const result = await call<{
    path: string;
    restart?: boolean;
    same?: boolean;
  } | null>("choose_storage");
  if (!result) return;
  if (result.same) {
    tell("当前已使用该目录");
    return;
  }
  if (
    await askConfirm(
      "更改存储目录",
      `邮件数据将迁移到：\n${result.path}\n\n重启后会显示复制进度，复制完成后可选择是否删除原数据。是否立即重启？`,
      "立即重启",
    )
  ) {
    modal.value = "";
    await call("restart");
  } else {
    tell("已设置存储目录，下次启动时自动迁移");
  }
}
async function resetStorage() {
  if (
    !(await askConfirm(
      "恢复默认存储目录",
      `将邮件数据迁移回默认目录：\n${info.value.defaultRoot}\n\n重启后会显示复制进度，复制完成后可选择是否删除原数据。是否立即重启？`,
      "立即重启",
    ))
  )
    return;
  const result = await call<{
    path: string;
    restart?: boolean;
    same?: boolean;
  }>("reset_storage");
  if (result.same) {
    tell("当前已使用默认目录");
    return;
  }
  modal.value = "";
  await call("restart");
}
async function requestImport() {
  if (await askConfirm("导入 FMail 数据？", "重启后可选择导入。数据将复制到独立目录，当前目录会保留。", "重启并继续")) {
    await call("request_import");
  }
}
async function migrationReselect() {
  if (migrationBusy.value || !migration.value) return;
  migrationBusy.value = true;
  let target: string | null = null;
  try {
    target = await invoke<string | null>("startup_reselect");
  } catch (e) {
    migrationError.value = String(e);
  } finally {
    migrationBusy.value = false;
  }
  if (target) {
    migration.value.to = target;
    await migrationCopy();
  }
}
async function migrationCancel() {
  if (cancelling.value || migrationPhase.value !== "copy") return;
  cancelling.value = true;
  try {
    await invoke("startup_cancel");
  } catch (e) {
    cancelling.value = false;
    migrationError.value = String(e);
  }
}
async function migrationCopy() {
  if (!migration.value || migrationBusy.value) return;
  migrationBusy.value = true;
  migrationError.value = "";
  migrationPhase.value = "copy";
  migrationProgress.processed = 0;
  migrationProgress.total = 0;
  migrationProgress.files = 0;
  migrationProgress.totalFiles = 0;
  try {
    unlistenStorage?.();
    unlistenStorage = await listen<MigrationProgress>("storage-progress", (event) => {
      Object.assign(migrationProgress, event.payload);
    });
    if (cancelling.value) throw new Error("已取消复制");
    const result = await invoke<MigrationProgress>("startup_start");
    Object.assign(migrationProgress, result);
    migrationPhase.value = "done";
  } catch (e) {
    migrationError.value = String(e);
    migrationPhase.value = "failed";
  } finally {
    unlistenStorage?.();
    unlistenStorage = undefined;
    cancelling.value = false;
    migrationBusy.value = false;
  }
}
async function migrationFinish(removeData: boolean) {
  if (migrationBusy.value) return;
  migrationBusy.value = true;
  migrationError.value = "";
  migrationPhase.value = "finishing";
  try {
    await invoke("startup_finish", { remove: removeData });
  } catch (e) {
    cleanupFailed.value = removeData;
    migrationError.value = String(e);
    migrationPhase.value = "done";
    migrationBusy.value = false;
  }
}
async function migrationSkip() {
  if (migrationBusy.value) return;
  migrationBusy.value = true;
  migrationError.value = "";
  migrationPhase.value = "finishing";
  try {
    await invoke("startup_skip");
  } catch (e) {
    migrationError.value = String(e);
    migrationPhase.value = "failed";
    migrationBusy.value = false;
  }
}
async function finishCompose(action: "save" | "discard" | "close") {
  if (busy.value) return;
  closeDialog.value?.close();
  busy.value = true;
  closingDraft.value = action === "save" ? "保存草稿中…" : action === "discard" ? "删除草稿中…" : "关闭中…";
  try {
    await pendingDraft;
    if (action === "save") await persistDraft(false);
    if (action === "discard" && draftId.value) {
      await call("discard_draft", { id: draftId.value });
      draftId.value = null;
    }
    if (composing) await call("close_composer");
    else modal.value = "";
    readyToSave = false;
  } finally {
    closingDraft.value = "";
    busy.value = false;
  }
}
async function close() {
  if (pasting.value) return tell("正在读取附件，请稍后关闭");
  if (busy.value || closeDialog.value?.open) return;
  if (modal.value === "write") {
    unchangedDraft.value = draftSignature() === lastDraftSig;
    if (draftId.value || (draftHasContent() && !unchangedDraft.value)) {
      flushSnapshot();
      closeDialog.value?.showModal();
      return;
    }
    return finishCompose("close");
  }
  if (composing) return call("close_composer");
  modal.value = "";
  password.value = "";
  error.value = "";
}
async function sync() {
  await call(
    info.value.running && !info.value.paused
      ? "pause"
      : folder.value === -1
        ? "sync_sent"
        : "sync",
  );
  await refresh();
}
const needsPassword = computed(() => {
  const old = acc.value;
  const next = form.value;
  return !old || old.port !== next.port || old.start !== next.start ||
    (!!next.smtp && (old.smtp !== next.smtp || old.sport !== next.sport || old.sstart !== next.sstart));
});
async function connect(save: boolean) {
  busy.value = true;
  await attempt(async () => {
    const account = {
      ...form.value,
      login: form.value.login || form.value.email,
    };
    const unchanged = acc.value && !password.value &&
      (Object.keys(defaults) as (keyof Account)[]).every(key => account[key] === acc.value?.[key]);
    if (!save || !unchanged) {
      await call("connect", { account, password: password.value, save });
    }
    if (!save) {
      tell("连接测试成功");
      return;
    }
    password.value = "";
    await refresh();
    form.value = { ...(acc.value || account) };
    if (!pendingSettings.value.length) modal.value = "";
    else tell("账户已保存，其他分类仍有未保存的更改");
    await call("sync");
  });
  busy.value = false;
}
async function flag(r: Row, key: "star" | "seen") {
  const value = !r[key];
  await call("flag", { id: r.id, key, value });
  r[key] = value;
  if (selected.value?.id === r.id) selected.value[key] = value;
  await refresh();
}
async function read(r: Row) {
  selected.value = r;
  detail.value = undefined;
  plain.value = false;
  translated.value = undefined;
  showTranslated.value = false;
  translating.value = false;
  translateRequest++;
  const data = await call<Detail>("read", { id: r.id });
  if (selected.value?.id !== r.id) return;
  detail.value = data;
  addressesExpanded.value = false;
  attachmentsExpanded.value = false;
  attachmentsOverflow.value = false;
  await nextTick();
  measureAttachments();
  if (!r.seen) await flag(r, "seen");
}
const attachmentList = ref<HTMLDivElement>();
const attachmentsExpanded = ref(false);
const attachmentsOverflow = ref(false);
function measureAttachments() {
  const el = attachmentList.value;
  if (!el || attachmentsExpanded.value) return;
  const cards = Array.from(el.querySelectorAll<HTMLElement>(".attachment"));
  const gap = parseFloat(getComputedStyle(el).columnGap) || 0;
  attachmentsOverflow.value = cards.reduce((sum, card) => sum + card.offsetWidth + gap, -gap) > el.clientWidth + 1;
}
watch(attachmentList, (el, _, cleanup) => {
  if (!el) return;
  const resize = new ResizeObserver(measureAttachments);
  resize.observe(el);
  cleanup(() => resize.disconnect());
});
function toggleAttachments() {
  attachmentsExpanded.value = !attachmentsExpanded.value;
  nextTick(measureAttachments);
}
const addressesExpanded = ref(false);
const rendered = computed(() => {
  const inline = new Map<number, string | null>();
  const html = renderMail(
    (showTranslated.value ? translated.value?.html : undefined) || detail.value?.html || "",
    detail.value?.attachments, dark.value, inline,
  );
  return { html, inline };
});
const visibleAttachments = computed(() =>
  (detail.value?.attachments || []).flatMap((file, index) =>
    rendered.value.inline.has(index) ? [] : [{ file, index }]),
);
watch(visibleAttachments, () => nextTick(measureAttachments));
function bindMailImages(event: Event) {
  const frame = event.target as HTMLIFrameElement;
  const body = frame.contentDocument;
  if (!body) return;
  const current = rendered.value;
  for (const image of body.querySelectorAll<HTMLElement>("[data-preview-index]")) {
    const index = Number(image.dataset.previewIndex);
    const open = () => {
      if (rendered.value === current && current.inline.has(index)) preview(index, true);
    };
    image.addEventListener("click", open);
    image.addEventListener("keydown", e => {
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        open();
      }
    });
  }
}
const shownSubject = computed(() =>
  showTranslated.value && translated.value?.subject
    ? translated.value.subject
    : selected.value?.subject || "",
);
const translateMail = async (force = false) => {
  if (translating.value) return;
  if (!force && showTranslated.value) {
    showTranslated.value = false;
    return;
  }
  const mail = selected.value;
  const data = detail.value;
  if (!mail || !data) return;
  if (!force && translated.value) {
    showTranslated.value = true;
    if (translated.value.html) plain.value = false;
    return;
  }
  const request = ++translateRequest;
  translating.value = true;
  error.value = "";
  const stale = () =>
    request !== translateRequest ||
    selected.value?.id !== mail.id ||
    detail.value !== data;
  try {
    let missing = 0;
    const ask = async (segments: string[], subject: string) => {
      const response = await call<{ subject: string; segments: string[]; missing?: number }>("translate", {
        id: mail.id,
        sender: mail.sender,
        subject,
        segments,
        force,
      });
      missing += response.missing ?? 0;
      return response;
    };
    if (data.html) {
      const result = await translatedHtml(data.html, mail.subject, ask);
      if (stale()) return;
      translated.value = { missing, html: result.html, subject: result.subject };
      showTranslated.value = true;
      plain.value = false;
    } else {
      const result = await translatedText(data.text || "", mail.subject, ask);
      if (stale()) return;
      translated.value = { missing, text: result.text, subject: result.subject };
      showTranslated.value = true;
    }
  } catch (e) {
    if (stale()) return;
    error.value = String(e).replace(/^Error:\s*/, "");
    if (/API Key/i.test(error.value)) settings("translation");
  } finally {
    if (!stale()) translating.value = false;
  }
};
const previewFiles = ref<PreviewFile[]>([]);
const previewStart = ref(0);
function preview(index: number, inline = false) {
  if (!detail.value || !selected.value) return;
  const id = selected.value.id;
  const files = detail.value.attachments.map((a, i) => ({ ...a, id, index: i }));
  // Negative indices belong to data URLs, never pass them to the MIME save operation.
  previewFiles.value = inline
    ? Array.from(rendered.value.inline, ([i, src]) => i >= 0 ? files[i] : {
        id, index: i, src, image: true, name: "内嵌图片 " + (-i),
      })
    : files.filter(f => canPreview(f) && !rendered.value.inline.has(f.index));
  previewStart.value = previewFiles.value.findIndex(f => f.index === index);
}
async function save(index?: number) {
  if (await call<boolean>("save", { id: selected.value?.id, index }))
    tell("已保存");
}
const empty = () => ({
  to: "",
  cc: "",
  bcc: "",
  subject: "",
  html: "",
  files: [] as Pick[],
  mid: "",
  forward: null as number | null,
});
const draft = ref(empty());
watch(draft, scheduleSnapshot, { deep: true });
const imageInput = ref<HTMLInputElement>();
const editorTick = ref(0);
const editor = useEditor({
  extensions: [
    StarterKit.configure({
      heading: { levels: [1, 2, 3] },
      codeBlock: false,
      code: false,
      horizontalRule: {
        HTMLAttributes: { style: "border:0;border-top:1px solid #aabfe3;margin:12px 0;" },
      },
      link: {
        openOnClick: false,
        autolink: true,
        linkOnPaste: true,
        HTMLAttributes: { rel: "noopener noreferrer" },
      },
    }),
    // Pasted inline code must remain compatible with the mail formatting toolbar.
    Code.extend({ excludes: "code" }),
    SignatureBlock,
    TextStyle,
    Color,
    FontFamily,
    FontSize,
    TextAlign.configure({ types: ["heading", "paragraph"] }),
    AlignableImage.configure({
      allowBase64: true,
      resize: {
        enabled: true,
        directions: ["top-left", "top-right", "bottom-left", "bottom-right"],
        minWidth: 40,
        minHeight: 20,
        alwaysPreserveAspectRatio: true,
      },
    }),
    Placeholder.configure({ placeholder: "输入正文，支持粘贴表格和图片…" }),
    MailTable.configure({ resizable: false }),
    MailTableRow,
    MailTableHeader,
    MailTableCell,
  ],
  content: "",
  editable: true,
  editorProps: {
    handleKeyDown: (_view, event): boolean => mentionKey(event),
    attributes: { "aria-label": "正文", spellcheck: "false" },
    transformPastedHTML: (html) => cleanPaste(html),
    handlePaste: (_view, event) => {
      const dt = event.clipboardData;
      if (!dt) return false;
      const images: File[] = [];
      for (const item of Array.from(dt.items)) {
        if (
          item.kind === "file" &&
          /^image\/(png|jpeg|gif|webp|bmp)$/i.test(item.type)
        ) {
          const file = item.getAsFile();
          if (file) images.push(file);
        }
      }
      if (images.length) {
        event.preventDefault();
        insertFiles(images).catch((err) => (error.value = String(err)));
        return true;
      }
      return false;
    },
  },
  onBlur: () => hideMention(),
  onUpdate: () => {
    scheduleSnapshot();
    updateMention();
    editorTick.value++;
    syncEditor();
  },
  onTransaction: ({ transaction }) => {
    if (transaction.storedMarksSet) editorTick.value++;
  },
  onSelectionUpdate: () => {
    updateMention();
    editorTick.value++;
  },
});
watch(busy, (value) => {
  editor.value?.setEditable(!value);
});
const currentFontFamily = computed(() => {
  editorTick.value;
  const family =
    (editor.value?.getAttributes("textStyle") as Record<string, any> | undefined)
      ?.fontFamily || "";
  return family || defaultFont;
});
const fontChoices = computed(() => {
  const current = currentFontFamily.value;
  return fonts.some(([name]) => name === current)
    ? fonts
    : [[current, current], ...fonts];
});
const currentFontSize = computed(() => {
  editorTick.value;
  return (
    (editor.value?.getAttributes("textStyle") as Record<string, any> | undefined)
      ?.fontSize || ""
  );
});
function active(name: any, attrs?: any) {
  editorTick.value;
  return editor.value?.isActive(name, attrs) ?? false;
}
function imageNodeSelected() {
  const ed = editor.value;
  if (!ed) return false;
  const selection = ed.state.selection as any;
  return selection.node?.type?.name === "image";
}
const imageSelected = computed(() => {
  editorTick.value;
  return imageNodeSelected();
});
function aligned(align: string) {
  editorTick.value;
  const ed = editor.value;
  if (!ed) return false;
  if (imageNodeSelected()) {
    return (ed.getAttributes("image").align || "left") === align;
  }
  return ed.isActive({ textAlign: align } as any);
}
const contacts = ref<Contact[]>([]);
const { mention, updateMention, chooseMention, mentionKey, hideMention } =
  useMentions(() => editor.value, () => contacts.value, () => draft.value);
const contactsOpen = ref(false);
const contactMode = ref<ContactMode>("manage");
const contactQuery = ref("");
const contactEditing = ref(false);
const creatingContact = ref(false);
const contactBusy = ref(false);
const contactForm = ref({ email: "", name: "", note: "" });
const filteredContacts = computed(() => {
  const needle = contactQuery.value.trim().toLowerCase();
  if (!needle) return contacts.value;
  return contacts.value.filter((c) =>
    `${c.name} ${c.email} ${c.note}`.toLowerCase().includes(needle),
  );
});
const contactTitle = computed(() => {
  if (contactMode.value === "manage") return "联系人";
  const label = { to: "收件人", cc: "抄送", bcc: "密送" }[contactMode.value];
  return `选择联系人 · ${label}`;
});
async function loadContacts() {
  contacts.value = await call<Contact[]>("contacts");
}
function openContacts(mode: ContactMode = "manage") {
  contactMode.value = mode;
  contactQuery.value = "";
  creatingContact.value = false;
  contactEditing.value = false;
  contactForm.value = { email: "", name: "", note: "" };
  contactsOpen.value = true;
  loadContacts().catch((e) => (error.value = String(e)));
}
function closeContacts() {
  contactsOpen.value = false;
  contactBusy.value = false;
}
function newContact() {
  creatingContact.value = true;
  contactEditing.value = false;
  contactForm.value = { email: "", name: "", note: "" };
}
function editContact(c: Contact) {
  creatingContact.value = false;
  contactEditing.value = true;
  contactForm.value = { email: c.email, name: c.name, note: c.note };
}
async function saveContact() {
  if (contactBusy.value || (!contactEditing.value && !creatingContact.value)) return;
  contactBusy.value = true;
  await attempt(async () => {
    await call("contact_save", { ...contactForm.value });
    creatingContact.value = false;
    contactEditing.value = false;
    contactForm.value = { email: "", name: "", note: "" };
    await loadContacts();
    tell("联系人已保存");
  });
  contactBusy.value = false;
}
async function deleteContact(c: Contact) {
  if (
    !(await askConfirm(
      "删除联系人",
      `确定删除联系人 ${c.name || c.email}？`,
      "删除",
      true,
    ))
  )
    return;
  await call("contact_delete", { email: c.email });
  if (contactForm.value.email === c.email) contactEditing.value = creatingContact.value = false;
  await loadContacts();
}
function pickContact(c: Contact) {
  if (contactMode.value === "manage") {
    editContact(c);
    return;
  }
  const key = contactMode.value;
  const current = draft.value[key].trim().replace(/[,;，；]+$/, "");
  const existing = current
    .split(/[\r\n,;，；]+/)
    .map((x) => x.trim().toLowerCase())
    .filter(Boolean);
  if (!existing.includes(c.email.toLowerCase())) {
    draft.value[key] = current ? `${current}, ${c.email}` : c.email;
  }
  contactsOpen.value = false;
}
const suggestField = ref<RecipientField | "">("");
const suggestIndex = ref(0);
const recipientFields = [
  { field: "to", title: "收件人" }, { field: "cc", title: "抄送" }, { field: "bcc", title: "密送" },
] as const;
const showCopies = ref(false);
const copiesPresent = computed(() => !!(draft.value.cc || draft.value.bcc));
watch(copiesPresent, present => { if (present) showCopies.value = true; });
const recipientExpanded = ref<Record<RecipientField, boolean>>({
  to: false,
  cc: false,
  bcc: false,
});
function toggleRecipient(field: RecipientField) {
  const next = !recipientExpanded.value[field];
  if (!next) {
    draft.value[field] = draft.value[field]
      .split(/[\r\n,;，；]+/)
      .map((x) => x.trim())
      .filter(Boolean)
      .join(", ");
    suggestField.value = "";
  }
  recipientExpanded.value[field] = next;
}
function lastDelimiter(raw: string) {
  return Math.max(
    raw.lastIndexOf(","),
    raw.lastIndexOf(";"),
    raw.lastIndexOf("，"),
    raw.lastIndexOf("；"),
    raw.lastIndexOf("\n"),
    raw.lastIndexOf("\r"),
  );
}
const suggestions = computed(() => {
  const field = suggestField.value;
  if (!field) return [];
  const raw = draft.value[field];
  const token = raw.slice(lastDelimiter(raw) + 1).trim().toLowerCase();
  if (!token) return [];
  const chosen = new Set(
    raw
      .split(/[\r\n,;，；]+/)
      .map((x) => x.trim().toLowerCase())
      .filter((x) => x && x !== token),
  );
  const score = (c: Contact) => {
    const email = c.email.toLowerCase();
    const name = c.name.toLowerCase();
    return email.startsWith(token) || name.startsWith(token) ? 0 : 1;
  };
  return contacts.value
    .filter(
      (c) =>
        !chosen.has(c.email.toLowerCase()) &&
        (c.email.toLowerCase().includes(token) ||
          c.name.toLowerCase().includes(token)),
    )
    .sort(
      (a, b) =>
        score(a) - score(b) ||
        (a.name || a.email).localeCompare(b.name || b.email, "zh-CN"),
    )
    .slice(0, 8);
});
const activeSuggest = computed(() =>
  Math.min(suggestIndex.value, Math.max(0, suggestions.value.length - 1)),
);
function recipientInput(field: RecipientField) {
  suggestField.value = field;
  suggestIndex.value = 0;
}
function blurSuggest(field: RecipientField) {
  window.setTimeout(() => {
    if (suggestField.value === field) suggestField.value = "";
  }, 150);
}
function chooseSuggestion(c: Contact) {
  const field = suggestField.value;
  if (!field) return;
  const raw = draft.value[field];
  const idx = lastDelimiter(raw);
  if (idx >= 0) {
    const delim = raw[idx];
    const before = raw.slice(0, idx).trimEnd();
    const sep = delim === "\n" || delim === "\r" ? "\n" : `${delim} `;
    draft.value[field] = `${before}${sep}${c.email}`;
  } else {
    draft.value[field] = c.email;
  }
  suggestField.value = "";
}
function recipientKey(field: RecipientField, e: KeyboardEvent) {
  if (e.isComposing || e.keyCode === 229 || suggestField.value !== field || !suggestions.value.length) return;
  if (e.key === "ArrowDown") {
    e.preventDefault();
    suggestIndex.value = (suggestIndex.value + 1) % suggestions.value.length;
  } else if (e.key === "ArrowUp") {
    e.preventDefault();
    suggestIndex.value =
      (suggestIndex.value - 1 + suggestions.value.length) %
      suggestions.value.length;
  } else if (e.key === "Enter") {
    e.preventDefault();
    chooseSuggestion(
      suggestions.value[activeSuggest.value] ?? suggestions.value[0],
    );
  } else if (e.key === "Escape") {
    suggestField.value = "";
  }
}
const signatureOpen = ref(false);
const signatureConfig = computed(() => loadSignature(info.value.signature, acc.value?.email || form.value.email));
const hasSignature = computed(() => {
  editorTick.value;
  return modal.value === "write" && !!editor.value && !!signatureRange(editor.value);
});
function removeSignature() {
  const ed = editor.value;
  const range = ed && signatureRange(ed);
  if (ed && range) ed.chain().focus().deleteRange(range).run();
  signatureOpen.value = false;
}
async function saveSignature(value: Signature, apply: boolean) {
  await call("set_signature", value);
  info.value.signature = JSON.stringify(value);
  if (apply && modal.value === "write" && editor.value) {
    const ed = editor.value;
    const range = signatureRange(ed);
    const html = signatureHtml(value);
    if (range) ed.chain().focus().insertContentAt(range, html).run();
    else ed.chain().focus().insertContentAt(ed.state.selection.to, html).run();
  }
  tell("邮件签名已保存");
}
async function openComposer(kind: string, id = 0) {
  if (!acc.value?.smtp && kind !== "draft" && kind !== "again") {
    settings();
    error.value = "请先填写 SMTP 服务器并保存";
    return;
  }
  await call("open_composer", { kind, id });
}
async function compose(kind: string) {
  if (!acc.value) throw new Error("请先在主窗口配置邮箱账户");
  loadContacts().catch(() => undefined);
  const r = selected.value,
    d = detail.value;
  const m = empty();
  if (kind && r && d) {
    const fw = kind === "fw";
    m.subject = (fw ? "Fwd: " : "Re: ") + r.subject;
    if (fw) {
      const body =
        "\n\n-------- 原邮件 --------\n发件人：" +
        r.sender +
        "\n时间：" +
        date(r) +
        "\n主题：" +
        r.subject +
        "\n\n" +
        (d.text || "");
      m.html = plainToHtml(body);
      if (d.attachments.length) m.forward = r.id;
    } else {
      m.mid = d.mid || "";
      m.to = d.reply.join(", ");
      if (kind === "all") {
        const excluded = [...d.reply, acc.value.email].map((x) =>
          x.toLowerCase(),
        );
        m.cc = [...new Set([...d.to, ...d.cc])]
          .filter((x) => !excluded.includes(x.toLowerCase()))
          .join(", ");
      }
      const quote = await replyQuote(r, d, index =>
        call<string>("preview", { id: r.id, index }).catch(() => ""));
      m.html = "<p></p>" + quote.html;
    }
  }
  const config = signatureConfig.value;
  const automatic = !kind ? config.compose : kind === "fw" ? config.forward : config.reply;
  if (automatic) {
    const signature = signatureHtml(config);
    if (signature) m.html = "<p></p>" + signature + (m.html ? "<p></p>" + m.html : "");
  }
  draft.value = m;
  error.value = "";
  modal.value = "write";
  nextTick(() => {
    setEditorContent(draft.value.html, true);
    lastDraftSig = draftSignature();
  });
}
function syncEditor() {
  editorTick.value++;
}
function setEditorContent(html: string, atStart = false) {
  const ed = editor.value;
  if (!ed) return;
  ed.commands.setContent(html || "", { emitUpdate: false });
  editorTick.value++;
  nextTick(() => {
    editor.value?.commands.focus(atStart ? "start" : "end");
  });
  lastDraftSig = draftSignature();
}
function toggleBold() {
  editor.value?.chain().focus().toggleBold().run();
}
function toggleItalic() {
  editor.value?.chain().focus().toggleItalic().run();
}
function toggleUnderline() {
  editor.value?.chain().focus().toggleUnderline().run();
}
function toggleStrike() {
  editor.value?.chain().focus().toggleStrike().run();
}
function toggleBulletList() {
  editor.value?.chain().focus().toggleBulletList().run();
}
function toggleOrderedList() {
  editor.value?.chain().focus().toggleOrderedList().run();
}
function toggleQuote() {
  editor.value?.chain().focus().toggleBlockquote().run();
}
function clearFormatting() {
  editor.value?.chain().focus().unsetAllMarks().clearNodes().run();
}
function setAlign(value: "left" | "center" | "right" | "justify") {
  const ed = editor.value;
  if (!ed) return;
  if (imageNodeSelected()) {
    ed.chain()
      .focus()
      .updateAttributes("image", {
        align: value === "justify" ? "left" : value,
      })
      .run();
  } else {
    ed.chain().focus().setTextAlign(value).run();
  }
}
function setFontFamilyValue(e: Event) {
  const value = (e.target as HTMLSelectElement).value;
  const ed = editor.value;
  if (!ed || !value) return;
  ed.chain().focus().setFontFamily(value).run();
}
function setFontSizeValue(e: Event) {
  const value = (e.target as HTMLSelectElement).value;
  const ed = editor.value;
  if (!ed) return;
  if (value) ed.chain().focus().setFontSize(value).run();
  else ed.chain().focus().unsetFontSize().run();
}
function undo() {
  editor.value?.chain().focus().undo().run();
}
function redo() {
  editor.value?.chain().focus().redo().run();
}
function insertMention() {
  const ed = editor.value;
  if (!ed) return;
  if (!contacts.value.length) return tell("通讯录中暂无可提及的联系人");
  const { $from } = ed.state.selection;
  const space = $from.parentOffset && !/\s$/.test($from.nodeBefore?.text || "");
  ed.chain().focus().unsetLink().insertContent(space ? " @" : "@").run();
  nextTick(updateMention);
}
async function insertLink() {
  const ed = editor.value;
  if (!ed) return;
  const input = await askText("插入链接", "https://");
  if (input === null) return;
  const url = input.trim();
  if (!/^(https?:\/\/|mailto:)/i.test(url)) {
    tell("链接仅支持 http(s) 或 mailto");
    return;
  }
  const { from, to } = ed.state.selection;
  if (from === to) {
    ed.chain()
      .focus()
      .insertContent({
        type: "text",
        text: url,
        marks: [{ type: "link", attrs: { href: url } }],
      })
      .run();
  } else {
    ed.chain().focus().extendMarkRange("link").setLink({ href: url }).run();
  }
}
function readImage(file: Blob) {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result || ""));
    reader.onerror = () => reject(reader.error || new Error("读取图片失败"));
    reader.readAsDataURL(file);
  });
}
async function insertFiles(files: File[]) {
  const usable = files.filter((f) =>
    /^image\/(png|jpeg|gif|webp|bmp)$/i.test(f.type),
  );
  if (!usable.length) return;
  const urls = await Promise.all(usable.map(readImage));
  const ed = editor.value;
  if (!ed) return;
  ed.chain()
    .focus()
    .insertContent(
      urls.map((src) => ({
        type: "image",
        attrs: { src, alt: "内嵌图片" },
      })),
    )
    .run();
}
function loadNaturalSize(
  src: string,
): Promise<{ width: number; height: number }> {
  return new Promise((resolve) => {
    const probe = new Image();
    probe.onload = () =>
      resolve({ width: probe.naturalWidth, height: probe.naturalHeight });
    probe.onerror = () => resolve({ width: 0, height: 0 });
    probe.src = src;
  });
}
async function fitImage() {
  const ed = editor.value;
  if (!ed) return;
  if (!imageNodeSelected()) {
    tell("请先选择图片");
    return;
  }
  const pos = ed.state.selection.from;
  const attrs = ed.getAttributes("image");
  const dom = ed.view.nodeDOM(pos) as HTMLElement | null;
  const imgEl =
    dom?.tagName === "IMG"
      ? (dom as HTMLImageElement)
      : (dom?.querySelector("img") as HTMLImageElement | null);
  let naturalWidth = imgEl?.naturalWidth || 0;
  let naturalHeight = imgEl?.naturalHeight || 0;
  if (!naturalWidth || !naturalHeight) {
    const size = await loadNaturalSize(attrs.src || "");
    naturalWidth = size.width;
    naturalHeight = size.height;
  }
  if (!naturalWidth || !naturalHeight) return;
  const pm = ed.view.dom as HTMLElement;
  const style = window.getComputedStyle(pm);
  const available =
    pm.clientWidth -
    parseFloat(style.paddingLeft || "0") -
    parseFloat(style.paddingRight || "0");
  const width = Math.max(
    1,
    Math.round(Math.min(naturalWidth, available || naturalWidth)),
  );
  const height = Math.max(
    1,
    Math.round((width * naturalHeight) / naturalWidth),
  );
  ed.chain().focus().updateAttributes("image", { width, height }).run();
  const updated = ed.view.nodeDOM(pos) as HTMLElement | null;
  const target =
    updated?.tagName === "IMG"
      ? (updated as HTMLImageElement)
      : (updated?.querySelector("img") as HTMLImageElement | null);
  if (target) {
    target.style.width = `${width}px`;
    target.style.height = `${height}px`;
  }
}
function pickImages() {
  imageInput.value?.click();
}
async function onImagePick(e: Event) {
  const input = e.target as HTMLInputElement;
  try {
    await insertFiles(Array.from(input.files || []));
  } catch (err) {
    error.value = String(err);
  } finally {
    input.value = "";
  }
}
async function send() {
  if (busy.value || pasting.value) return;
  if (!draft.value.to.split(/[,;，；\n\r]/).some(part => part.trim())) {
    error.value = "请输入收件人";
    return;
  }
  const ed = editor.value;
  if (!ed) return;
  const editorHtml = ed.getHTML();
  const text = ed.getText({ blockSeparator: "\n" });
  const body = collectBody(editorHtml, text);
  flushSnapshot();
  busy.value = true;
  await attempt(async () => {
    if (pendingDraft) await pendingDraft;
    await call<string>("send", {
      ...draft.value,
      draftId: draftId.value,
      html: body.html,
      editorHtml,
      text: body.text,
      inline: body.inline,
    });
    modal.value = "";
    draft.value = empty();
    draftId.value = null;
    draftSaved.value = "";
    lastDraftSig = "";
    await call("close_composer");
  });
  busy.value = false;
}
async function attach() {
  draft.value.files.push(...(await call<Pick[]>("pick")));
}
let unlistenNotificationError: (() => void) | undefined;
let unlistenReply: (() => void) | undefined;
let unlistenNotice: (() => void) | undefined;
const pasting = ref(false);
let keyPaste: Promise<boolean> | undefined;
type PasteChoice = {
  table: PastedTable | null;
  html: string;
  text: string;
  images: File[];
};
const pasteChoice = ref<PasteChoice | null>(null);

function canPaste() {
  return modal.value === "write" && !closeDialog.value?.open && !busy.value && !contactsOpen.value &&
    !signatureOpen.value && !inputOpen.value && !confirmOpen.value &&
    !pasteChoice.value;
}
async function pasteAttachments(explicit = false) {
  if (pasting.value) return false;
  pasting.value = true;
  try {
    const files = await call<Pick[]>("clipboard_files");
    if (!files.length) {
      if (explicit) tell("请先在文件管理器中复制文件");
      return false;
    }
    draft.value.files.push(...files);
    tell("已添加 " + files.length + " 个附件");
    return true;
  } catch (e) {
    error.value = String(e);
    return true;
  } finally {
    pasting.value = false;
  }
}
// WebView2 may omit the paste event altogether for Explorer file lists.
function pasteShortcut(e: KeyboardEvent) {
  if (!e.isTrusted) return;
  if (pasteChoice.value) {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      pasteChoice.value = null;
    }
    return;
  }
  if (e.repeat || !canPaste() || e.altKey) return;
  if (((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "v") || (e.shiftKey && e.key === "Insert")) {
    const pending = keyPaste = pasteAttachments();
    window.setTimeout(() => { if (keyPaste === pending) keyPaste = undefined; }, 500);
  }
}
function clipboardImages(dt: DataTransfer | null) {
  const images: File[] = [];
  if (!dt) return images;
  for (const file of Array.from(dt.files || [])) {
    if (/^image\/(png|jpeg|gif|webp|bmp)$/i.test(file.type)) images.push(file);
  }
  if (images.length) return images;
  for (const item of Array.from(dt.items || [])) {
    if (item.kind === "file" && /^image\/(png|jpeg|gif|webp|bmp)$/i.test(item.type)) {
      const file = item.getAsFile();
      if (file) images.push(file);
    }
  }
  return images;
}
function pasteFiles(e: ClipboardEvent) {
  if (!e.isTrusted || !canPaste()) return;
  const pending = keyPaste;
  keyPaste = undefined;
  const dt = e.clipboardData;
  const files = Array.from(dt?.files || []);
  const inEditor = e.target instanceof Element && !!e.target.closest(".editor");
  if (inEditor) {
    const images = clipboardImages(dt);
    if (images.length) {
      const html = dt?.getData("text/html") || "";
      const text = dt?.getData("text/plain") || "";
      const table = tableFromClipboard(html, text);
      if (table || html.trim() || text.trim()) {
        // Excel and Word put both an image and HTML/text on the clipboard.
        e.preventDefault();
        e.stopImmediatePropagation();
        pasteChoice.value = { table, html, text, images };
        return;
      }
      e.preventDefault();
      e.stopImmediatePropagation();
      attempt(async () => {
        if (await (pending || pasteAttachments())) return;
        await insertFiles(images);
      });
      return;
    }
  }
  if (!files.length) return;
  e.preventDefault();
  e.stopImmediatePropagation();
  attempt(async () => {
    if (await (pending || pasteAttachments())) return;
    if (inEditor && files.some(f => f.type.startsWith("image/"))) await insertFiles(files);
    else tell("请从文件管理器复制文件，或点击添加附件");
  });
}
function applyPaste(kind: "table" | "html" | "text" | "image") {
  const choice = pasteChoice.value;
  pasteChoice.value = null;
  const ed = editor.value;
  if (!choice || !ed) return;
  if (kind === "image") {
    if (choice.images.length) {
      insertFiles(choice.images).catch((err) => (error.value = String(err)));
    }
    return;
  }
  if (kind === "table" && choice.table) {
    ed.chain().focus().insertContent(choice.table.html).run();
    return;
  }
  if (kind === "html") {
    const html = cleanPaste(choice.html);
    if (html) ed.chain().focus().insertContent(html).run();
    return;
  }
  const lines = choice.text.replace(/\r\n?/g, "\n").split("\n");
  const content = lines.map((line) =>
    line
      ? { type: "paragraph", content: [{ type: "text", text: line }] }
      : { type: "paragraph" },
  );
  ed.chain().focus().insertContent(content).run();
}

async function startComposer() {
  unlisten = await nativeWindow.onCloseRequested(event => {
    event.preventDefault();
    attempt(close);
  });
  window.addEventListener("keydown", pasteShortcut, true);
  window.addEventListener("paste", pasteFiles, true);
  info.value = await call<Info>("state");
  const id = Number(sourceId);
  if (mode === "draft") {
    loadContacts().catch(() => undefined);
    await openDraft(id);
  } else if (mode === "again") {
    await composeAgain(id);
  } else {
    if (mode !== "new") {
      const row = await call<Row | null>("mail_row", { id });
      if (!row) throw new Error("原邮件不存在");
      selected.value = row;
      detail.value = await call<Detail>("read", { id });
    }
    await compose(mode === "new" ? "" : mode);
  }
  await nextTick();
  readyToSave = true;
  autosaveTimer = window.setInterval(flushSnapshot, 4000);
}

onMounted(() => {
  attempt(async () => {
    unlistenNotice = await listen<string>("compose-notice", event => {
      tell(event.payload);
      if (!composing) attempt(() => refresh());
    });
    if (composing) return startComposer();
    unlistenReply = await listen<ReplyRequest>("mcp-quote", async ({ payload }) => {
      const body = await replyBody(payload, index =>
        call<string>("preview", { id: payload.row.id, index })).catch(() => null);
      await call("mcp_quoted", { key: payload.key, body }).catch(() => {});
    });
    unlistenMailChanged = await listen("mail-changed", () => {
      if (!composing && !migration.value) attempt(() => refresh());
    });
    unlistenNotificationError = await listen<string>("notification-error", event => {
      error.value = event.payload;
    });
    window.addEventListener("resize", measureAttachments);
    window.addEventListener("keydown", onKeydown);
    unlisten = await listen<number>("open-mail", (event) => {
      attempt(() => openMail(event.payload));
    });
    const task = await invoke<MigrationTask | null>("startup_info");
    if (task) {
      migration.value = task;
      if (task.done) {
        migrationPhase.value = "done";
      } else if (task.kind === "fmail") {
        migrationPhase.value = "offer";
      } else {
        await migrationCopy();
      }
      return;
    }
    loadContacts().catch(() => undefined);
    loadSavedSearches().catch(() => undefined);
    await refresh();
    const recovered = await call<string | null>("recovery_notice");
    if (recovered) tell(recovered);
    if (!acc.value) canImport.value = await call<boolean>("can_import").catch(() => false);
    document.addEventListener("visibilitychange", pollStatus);
    timer = window.setInterval(pollStatus, 3000);
  });
});
onUnmounted(() => {
  document.removeEventListener("visibilitychange", pollStatus);
  clearInterval(timer);
  clearInterval(autosaveTimer);
  clearTimeout(snapshotTimer);
  unlisten?.();
  unlistenReply?.();
  unlistenNotice?.();
  unlistenNotificationError?.();
  unlistenStorage?.();
  unlistenMailChanged?.();
  window.removeEventListener("keydown", pasteShortcut, true);
  window.removeEventListener("paste", pasteFiles, true);
  window.removeEventListener("resize", measureAttachments);
  window.removeEventListener("keydown", onKeydown);
  clearFolderPointer();
});
</script>
<template>
  <McpReview v-if="!composing" />
  <MailContextMenu v-if="contextMenu" :key="contextMenu.row.id" v-bind="contextMenu" :folders="localFolders"
    @close="contextMenu = undefined"
    @compose="kind => menuAction((_, row) => openComposer(kind, row.id))"
    @flag="(key, value) => menuAction(ids => batchFlag(key, value, ids))"
    @classify="menuClassify" @delete="menuAction(ids => deleteIds(ids))" />
  <main v-if="!composing" :inert="modal === 'settings' || !!migration" :style="layout" :class="[density, { resizing: dragging }]">
    <aside v-show="!collapsed" id="mail-sidebar">
      <div class="logo">
        <i><Mail /></i>FurtherMail<b />
        <button
          class="theme"
          @click="toggleTheme"
          :title="dark ? '切换到浅色模式' : '切换到深色模式'"
        >
          <Sun v-if="dark" /><Moon v-else />
        </button>
      </div>
      <button class="primary write" @click="acc ? attempt(() => openComposer('new')) : settings()">
        <SquarePen />写邮件
      </button>
      <nav aria-label="邮箱导航">
        <div class="group-title">邮箱</div>
        <button :class="{ active: !folder && !star }" @click="choose()">
          <Mail />全部邮件
        </button>
        <button :class="{ active: star }" @click="choose(0, true)">
          <Star />星标邮件
        </button>
        <button v-for="f in systemFolders" :key="f.id"
          :class="{ active: folder === f.id && !star }" @click="choose(f.id)">
          <Inbox v-if="f.id === -4" /><Send v-else-if="f.id === -1" />
          <SquarePen v-else-if="f.id === -2" /><Trash2 v-else-if="f.id === -3" />
          <ShieldAlert v-else />
          <span>{{ f.name }}</span><small v-if="f.unread">{{ f.unread }}</small>
        </button>
        <div class="group-title">工具</div>
        <button :class="{ active: contactsOpen }" @click="openContacts('manage')">
          <Users />联系人
        </button>
        <button @click="tool = 'attachments'"><Paperclip />附件管理</button>
        <button @click="tool = 'rules'"><ListFilter />收信规则</button>
        <div class="folder-head">
          <span title="拖动本地文件夹可调整顺序">本地文件夹</span>
          <button title="新建本地文件夹" @click="attempt(async () => { await createFolder() })"><Plus /></button>
        </div>
        <button v-if="!localFolders.length" class="empty-folders"
          @click="attempt(async () => { await createFolder() })"><Folder />新建文件夹</button>
        <div v-for="f in localFolders" :key="f.id" class="local-folder"
          :data-folder-id="f.id"
          :class="{
            dragging: dragFolderId === f.id,
            'drop-before': folderDrop?.id === f.id && !folderDrop.after,
            'drop-after': folderDrop?.id === f.id && folderDrop.after,
          }"
          @pointerdown="startFolderPointer($event, f.id)"
        >
          <button :class="{ active: folder === f.id && !star }" @click="choose(f.id)" :title="f.name">
            <Folder /><span>{{ f.name }}</span><small v-if="f.unread">{{ f.unread }}</small>
          </button>
          <div class="folder-actions">
            <button title="重命名文件夹" @click="attempt(() => renameFolder(f.id, f.name))"><Pencil /></button>
            <button title="删除本地文件夹" @click="attempt(() => deleteFolder(f.id, f.name))"><Trash2 /></button>
          </div>
        </div>
      </nav>
      <button v-if="update.release" class="update-link" @click="settings('updates')">
        <Download />{{ update.phase === "ready" ? "安装新版" : "发现新版" }} {{ update.release.version }}
      </button>
      <button
        class="account"
        @click="settings()"
        :title="acc?.email || '账户设置'"
      >
        <i>{{ acc?.email[0]?.toUpperCase() || "M" }}</i><span>{{
          acc?.email || "添加账户"
        }}</span
        ><Settings />
      </button>
    </aside>
    <section class="mailbox">
      <header>
        <button :title="collapsed ? '显示侧栏' : '隐藏侧栏'" aria-controls="mail-sidebar"
          :aria-expanded="!collapsed" @click="collapsed = !collapsed"><PanelLeft /></button>
        <h2 :title="globalSearch ? '全部邮件 · 搜索' : heading">{{ globalSearch ? "全部邮件 · 搜索" : heading }}</h2><b />
        <button v-if="collapsed" title="写邮件" @click="acc ? attempt(() => openComposer('new')) : settings()"><SquarePen /></button>
        <label class="icon-menu" :title="'邮件列表密度 · ' + ({compact:'紧凑',standard:'标准',comfortable:'宽松'})[density]"><Rows3 /><select v-model="density" class="density" title="邮件列表密度" aria-label="邮件列表密度">
          <option value="compact">紧凑</option>
          <option value="standard">标准</option>
          <option value="comfortable">宽松</option>
        </select></label>
        <button
          type="button"
          :class="{ active: selectMode }"
          :title="selectMode ? '退出批量选择' : '批量选择'"
          @click="toggleSelectMode"
        >
          <CheckSquare />
        </button>
        <button
          :title="
            info.running
              ? '暂停同步'
              : folder === -1
                ? '同步已发送'
                : '同步邮件'
          "
          @click="acc ? attempt(sync) : settings()"
        >
          <Pause v-if="info.running" /><RefreshCw v-else />
        </button>
      </header>
      <div class="search">
        <Search /><input
          v-model="q"
          aria-label="搜索邮件" placeholder="搜索邮件、联系人或附件"
          title="搜索主题、正文、发件人、收件人、抄送和附件名，空格分隔多个关键词"
        /><button v-if="q" title="清除搜索" @click="q = ''"><X /></button>
        <button
          type="button"
          title="高级搜索" :aria-expanded="advOpen"
          :class="{ active: advOpen }"
          @click="popup($event, 'search-pop')" aria-controls="search-pop"
        >
          <SlidersHorizontal />
        </button>
      </div>
      <div class="advanced floating" id="search-pop" popover="auto" @toggle="advOpen = ($event.target as HTMLElement).matches(':popover-open')">
        <div class="line"><strong>高级搜索</strong><b /><button @click="closePopup('search-pop')">完成</button></div>
        <div class="pair">
          <label>发件人<input v-model="sFrom" placeholder="姓名或邮箱" /></label>
          <label>收件人<input v-model="sTo" placeholder="姓名或邮箱" /></label>
        </div>
        <div class="pair">
          <label>开始日期<input type="date" v-model="dateFrom" /></label>
          <label>结束日期<input type="date" v-model="dateTo" /></label>
        </div>
        <div class="line">
          <label class="check"
            ><input type="checkbox" v-model="sAttach" />只看有附件</label
          ><b />
          <button type="button" @click="clearAdvanced">清空条件</button>
        </div>
        <div class="line">
          <select v-model="savedSearchId" @change="applySavedSearch">
            <option value="">已保存的搜索条件</option>
            <option
              v-for="s in savedSearches"
              :key="s.id"
              :value="String(s.id)"
            >
              {{ s.name }}
            </option>
          </select>
          <button
            type="button"
            v-if="savedSearchId"
            @click="attempt(deleteSavedSearch)"
          >
            删除
          </button>
        </div>
        <div class="line">
          <input v-model.trim="saveName" placeholder="保存当前搜索条件名称" />
          <button
            type="button"
            :disabled="!saveName"
            @click="attempt(saveSearch)"
          >
            保存条件
          </button>
        </div>
      </div>
      <div v-if="q.trim() && (folder || star)" class="scope">
        <button :class="{ active: !everywhere }" @click="everywhere = false">
          当前列表
        </button>
        <button :class="{ active: everywhere }" @click="everywhere = true">
          全部邮件
        </button>
      </div>
      <div v-if="folder === -1 && acc && !globalSearch && missingSent" class="scope sent-warning" role="status">
        <CircleAlert />
        <small>{{ acc.sent ? "所选的已发送目录已不可用" : "未识别到已发送目录" }}</small>
        <button @click="settings('account')">设置</button>
      </div>
      <div class="filters">
        <div class="segments" role="group" aria-label="邮件状态">
          <button :aria-pressed="!unread" @click="unread = false">全部</button>
          <button :aria-pressed="unread" @click="unread = true">未读</button>
        </div>
        <button title="将当前筛选结果全部标为已读" :disabled="!rows.length" @click="attempt(markScope)">全部已读</button>
        <b /><small v-if="total">{{ total.toLocaleString() }} 封</small>
      </div>
      <div class="batch" v-if="selectMode">
        <label class="check"
          ><input type="checkbox" :checked="allSelected" @change="toggleAll" />全选已加载</label
        >
        <small v-if="selectedIds.length">已选 {{ selectedIds.length }} 封</small>
        <b />
        <button v-if="selectedIds.length || more" title="更多选择操作" @click="popup($event, 'batch-pop')"><Ellipsis /></button>
        <div id="batch-pop" popover="auto" class="floating batch-pop" @click="closePopup('batch-pop')">
          <button v-if="more && selectedIds.length < total" @click="attempt(selectScope)">选择全部 {{ total }} 封</button>
          <button v-if="selectedIds.length" @click="selectedIds = []">取消选择</button>
        </div>
        <button type="button" title="退出批量选择" @click="toggleSelectMode"><X /></button>
        <div class="batch-actions" v-if="selectedIds.length">
          <button
            type="button"
            title="标为已读"
            @click="attempt(() => batchFlag('seen', true))"
          >
            <MailOpen />
          </button>
          <button
            type="button"
            title="标为未读"
            @click="attempt(() => batchFlag('seen', false))"
          >
            <Mail />
          </button>
          <button
            type="button"
            title="添加星标"
            @click="attempt(() => batchFlag('star', true))"
          >
            <Star />
          </button>
          <button
            type="button"
            title="取消星标"
            @click="attempt(() => batchFlag('star', false))"
          >
            <StarOff />
          </button>
          <label class="icon-menu" title="设置本地分类"><Tags /><select v-model="moveTarget" title="设置本地分类">
            <option value="">本地分类…</option>
            <optgroup label="添加到">
              <option v-for="f in localFolders" :key="f.id" :value="String(f.id)">添加 · {{ f.name }}</option>
              <option value="new">＋ 新建文件夹</option>
            </optgroup>
            <optgroup v-if="localFolders.length" label="仅移除指定分类">
              <option v-for="f in localFolders" :key="f.id" :value="'remove:' + f.id">移除 · {{ f.name }}</option>
            </optgroup>
          </select></label>
          <button
            type="button"
            v-if="moveTarget"
            class="move-btn"
            @click="attempt(() => moveLocal([...selectedIds], moveTarget))"
          >
            应用
          </button>
          <button
            type="button"
            title="删除所选"
            @click="attempt(() => deleteIds([...selectedIds]))"
          >
            <Trash2 />
          </button>
        </div>
      </div>
      <div class="feed">
        <button v-if="added" class="feed-new" @click="toTop"><ChevronUp />{{ added }} 封新邮件</button>
        <button v-if="top > height" class="feed-top" title="返回顶部" aria-label="返回顶部" @click="toTop"><ChevronUp /></button>
        <div ref="viewport" class="scroll" @scroll.passive="scroll"
          :style="{ '--stride': stride + 'px' }" :aria-busy="loading">
          <div :style="{ height: visible.before + 'px' }"></div>
          <template v-for="{ row: r, group } in visible.items" :key="r.id">
            <div v-if="group" class="feed-date">{{ group }}</div>
            <div
              class="row" tabindex="0" :aria-current="r.id === selected?.id"
              @keydown.enter.self.prevent="selectRow(r, $event)" @keydown.space.self.prevent="selectRow(r, $event)"
              @contextmenu.prevent="showMailMenu(r, $event)" @keydown.shift.f10.prevent="showMailMenu(r, $event)"
              :class="{ current: selectMode ? selectedSet.has(r.id) : r.id === selected?.id, new: !r.seen, targeted: contextMenu?.row.id === r.id }"
              :data-mail-id="r.id"
              @click="selectRow(r, $event)"
            >
              <div>
                <input
                  v-if="selectMode"
                  class="row-check" :aria-label="'选择邮件 ' + r.subject"
                  type="checkbox"
                  :checked="selectedSet.has(r.id)"
                  @click.stop="e => { if (e.shiftKey) selectRow(r, e) }"
                  @change="toggleSelect(r.id, $event)"
                />
                <strong>{{
                  r.draft
                    ? "草稿"
                    : folder === -1 && !globalSearch && r.recipients
                      ? "收件人：" + r.recipients
                      : r.sender.split(" <")[0] || "未知发件人"
                }}</strong><Paperclip v-if="r.files" /><small>{{
                  listDate(r)
                }}</small>
              </div>
              <div>
                <span>{{ r.subject || "（无主题）" }}</span><button
                  title="切换星标"
                  @click.stop="attempt(() => flag(r, 'star'))"
                >
                  <Star :class="{ gold: r.star }" />
                </button>
              </div>
              <small v-if="q.trim()" class="excerpt"
                ><template v-for="(part, i) in excerpt(r.preview)" :key="i"
                  ><mark v-if="part.hit">{{ part.text }}</mark
                  ><template v-else>{{ part.text }}</template></template
                ></small
              >
              <small v-else>{{ r.preview || "（无摘要）" }}</small>
            </div>
          </template>
          <div :style="{ height: visible.after + 'px' }"></div>
          <div class="feed-status" v-if="failure" role="alert">{{ failure }}<button @click="list">重试</button></div>
          <div class="feed-status" v-else-if="loading" role="status">正在加载邮件…</div>
          <button class="feed-status" v-else-if="more" @click="loadMore">加载更多邮件</button>
          <div class="feed-status" v-else-if="rows.length">已显示全部邮件</div>
          <div class="muted" v-else>
            {{
              q.trim() && info.indexedPending
                ? "正在建立索引，结果会自动更新"
                : acc
                  ? "暂无匹配邮件"
                  : "添加账户后，邮件将在这里显示"
            }}
          </div>
        </div>
      </div>
    </section>
    <article v-if="selected && detail">
      <header>
        <button title="回复" @click="attempt(() => openComposer('reply', selected!.id))"><Reply /><span>回复</span></button
        ><button title="全部回复" @click="attempt(() => openComposer('all', selected!.id))"><ReplyAll /><span>全部回复</span></button
        ><button title="转发" @click="attempt(() => openComposer('fw', selected!.id))"><Forward /><span>转发</span></button
        ><button title="再次编辑"
          v-if="canReedit"
          @click="attempt(() => openComposer('again', selected!.id))"
        >
          <SquarePen /><span>再次编辑</span></button
        ><b />
        <button
          @click="attempt(() => flag(selected!, 'seen'))"
          :title="selected.seen ? '标为未读' : '标为已读'"
        >
          <Mail v-if="selected.seen" /><MailOpen v-else />
        </button>
        <button
          title="切换星标"
          @click="attempt(() => flag(selected!, 'star'))"
        >
          <Star :class="{ gold: selected.star }" />
        </button>
        <label v-if="!selected.draft && selected.slot !== -3 && selected.slot !== -2" class="icon-menu" title="设置本地分类">
          <Tags />
          <select aria-label="设置本地分类" @change="classifyOne">
            <option value="">添加分类…</option>
            <option v-for="f in localFolders" :key="f.id" :value="f.id" :disabled="selected.localIds.includes(f.id)">
              {{ selected.localIds.includes(f.id) ? "✓ " : "" }}{{ f.name }}
            </option>
            <option value="new">＋ 新建文件夹</option>
          </select>
        </label>
        <button title="另存 EML" @click="attempt(() => save())">
          <Download />
        </button>
        <button
          title="删除 (Delete)"
          @click="attempt(() => deleteIds([selected!.id]))"
        >
          <Trash2 />
        </button>
      </header>
      <div class="meta">
        <h2>{{ shownSubject }}</h2>
        <small
          v-if="showTranslated && translated && translated.subject !== selected.subject"
          class="subject-original"
          >原文：{{ selected.subject }}</small
        >
        <div class="mail-categories" v-if="selectedCategories.length">
          <button v-for="f in selectedCategories" :key="f.id"
            :title="'仅移除分类「' + f.name + '」，保留邮件和其他分类'"
            @click="attempt(() => moveLocal([selected!.id], 'remove:' + f.id))">
            <span>{{ f.name }}</span><X />
          </button>
        </div>
        <div class="sender">
          <i aria-hidden="true">{{ Array.from(selected.sender.replace(/^[\s"'<]+/, ""))[0]?.toUpperCase() || "@" }}</i>
          <div>
            <div class="sender-line"><strong>{{ selected.sender }}</strong><time>{{ date(selected) }}</time></div>
            <p v-for="group in [{label:'收件人', items:detail.to}, {label:'抄送', items:detail.cc}].filter(g => g.items.length)" :key="group.label">
              {{ group.label }}　{{ (addressesExpanded ? group.items : group.items.slice(0, 2)).join(", ") }}
              <button v-if="group.items.length > 2 && !addressesExpanded" @click="addressesExpanded = true">等 {{ group.items.length }} 人 <ChevronDown /></button>
            </p>
          </div>
        </div>
        <div class="line">
          <button v-if="addressesExpanded" @click="addressesExpanded = false">收起地址 <ChevronUp /></button><b /><button
            v-if="detail.html || detail.text"
            :class="{ active: showTranslated }"
            :disabled="translating"
            :title="showTranslated ? '显示邮件原文' : '翻译邮件正文和主题'"
            @click="translateMail()"
          >
            <LoaderCircle v-if="translating && !showTranslated" class="spin" /><Languages v-else />{{
              translating && !showTranslated
                ? "翻译中…"
                : showTranslated
                  ? "查看原文"
                  : "翻译"
            }}
          </button>
          <small v-if="showTranslated && translated?.missing" role="status" class="translation-warning">
            {{ translated.missing }} 个段落未能翻译，已保留原文
          </small>
          <button
            v-if="showTranslated"
            :disabled="translating"
            title="忽略缓存重新请求翻译"
            @click="translateMail(true)"
          >
            <LoaderCircle v-if="translating" class="spin" /><RefreshCw v-else />{{
              translating ? "翻译中…" : "重新翻译"
            }}
          </button>
          <button
            v-if="detail.html && !showTranslated"
            @click="plain = !plain"
          >
            {{ plain ? "查看 HTML" : "纯文本" }}
          </button>
        </div>
      </div>
      <div class="file-strip" v-if="visibleAttachments.length">
        <div
          ref="attachmentList"
          class="files attachments"
          :class="{
            expanded: attachmentsExpanded,
            overflowing: attachmentsOverflow,
          }"
        >
          <div class="attachment" v-for="{ file: a, index: i } in visibleAttachments" :key="i">
            <button
              :title="(canPreview(a) ? '预览 ' : '另存为 ') + a.name"
              @click="canPreview(a) ? preview(i) : attempt(() => save(i))"
            >
              <img v-if="a.src" :src="a.src" alt="" /><Paperclip v-else />
              <span>{{ a.name }}</span>{{ Math.ceil(a.size / 1024) }} KB
              <Download v-if="!canPreview(a)" />
            </button>
            <button
              v-if="canPreview(a)"
              :title="'另存为 ' + a.name"
              @click="attempt(() => save(i))"
            >
              <Download />
            </button>
          </div>
          <button
            v-if="attachmentsOverflow || attachmentsExpanded"
            type="button"
            class="attachment-toggle"
            @click="toggleAttachments"
          >
            {{
              attachmentsExpanded
                ? "收起"
                : `展开全部 (${visibleAttachments.length})`
            }}
          </button>
        </div>
      </div>
      <iframe
        v-if="!plain && detail.html"
        sandbox="allow-same-origin"
        @load="bindMailImages"
        :srcdoc="rendered.html"
        title="邮件正文"
      ></iframe>
      <pre v-else>{{
        showTranslated && translated?.text !== undefined
          ? translated.text
          : detail.text || "（无文本正文）"
      }}</pre>
    </article>
    <article v-else class="welcome">
      <div class="illustration" aria-hidden="true">
        <div class="letter"><div></div></div>
      </div>
      <h1>{{ acc ? "选择一封邮件" : "连接你的工作邮箱" }}</h1>
      <p>
        {{
          acc
            ? "在左侧选择邮件，查看正文和附件。"
            : "添加 IMAP 账户，将邮件和附件同步到这台电脑。"
        }}
      </p>
      <button class="primary" v-if="!acc" @click="settings()">
        添加邮箱账户<ArrowRight />
      </button>
      <button v-if="!acc && canImport" @click="attempt(requestImport)">导入 FMail 数据</button>
      <div class="hint">
        <ShieldCheck />已读和星标会同步到服务器 · 关闭窗口后驻留托盘或菜单栏
      </div>
    </article>
    <footer :title="info.root">
      <small v-if="!info.schedule.indexing">索引已暂停</small>
      <small v-if="info.indexError" :title="info.indexError"
        >全文索引异常</small
      >
      <small v-else-if="info.indexedPending"
        >全文索引 · 剩余 {{ info.indexedPending }} 封</small
      >
      <small v-if="info.indexFailures"
        >未索引 {{ info.indexFailures }} 封</small
      >
      <small v-if="info.pendingFlags">待同步标记 {{ info.pendingFlags }}</small>
      <HardDrive /><strong v-if="acc">{{
        info.paused ? "已暂停" : info.schedule.mode === "manual" ? "手动收件"
          : info.schedule.mode === "timed" ? "定时收件" : info.listener || "连接中"
      }}</strong
      ><span v-if="info.flagError" :title="info.flagError">{{
        info.flagError
      }}</span
      >{{ info.status || (acc ? "" : "尚未连接") }}<b />{{
        info.mailTotal
      }}
      封邮件
    </footer>
    <div v-for="pane in panes" :key="pane.key" class="splitter" role="separator" tabindex="0"
      :class="[pane.key, { dragging: dragging === pane.key }]" aria-orientation="vertical"
      :aria-label="pane.title + '宽度'" :aria-valuenow="Math.round(pane.size)"
      :aria-valuemin="pane.min" :aria-valuemax="Math.round(pane.max)"
      :title="'拖动调整' + pane.title + '宽度，双击恢复默认'"
      @pointerdown="start($event, pane)" @pointermove="move($event, pane)"
      @lostpointercapture="finish(pane.key)" @keydown="adjust($event, pane)"
      @dblclick="finish(pane.key, 0)" />
  </main>
  <div v-else-if="!modal" class="composer-loading">{{ error ? "无法打开邮件，请关闭窗口后重试" : "正在打开写信窗口…" }}</div>
  <MailTools v-if="tool" :mode="tool" :folders="localFolders" :pending="info.indexedPending" :create-folder="createFolder" :call="call" :ask="askConfirm"
    @applied="attempt(refreshAfterRules)" @close="tool = ''" @open="id => { tool = ''; attempt(() => openMail(id)) }" @notice="tell" />
  <div :class="{ overlay: !composing }" v-if="modal">
    <SettingsWindow v-if="modal === 'settings'" v-model="settingsPage"
      :email="acc?.email" :pending="pendingSettings" :busy="busy || savingPreferences || update.phase === 'installing'"
      :covered="signatureOpen || confirmOpen" @update:model-value="error = ''" @close="closeSettings" @submit="submitSettings">
      <template v-if="settingsPage === 'account'">
        <div class="pair">
          <label>邮箱地址<input type="email" v-model.trim="form.email" required
            :disabled="!!acc" placeholder="name@example.com" /></label>
          <label>登录账号<input v-model.trim="form.login" :disabled="!!acc"
            placeholder="默认使用邮箱地址" /></label>
        </div>
        <label>邮箱密码<input type="password" :required="needsPassword" v-model="password"
          autocomplete="off" :placeholder="!acc ? '由系统安全保存' : needsPassword ? '连接设置已更改，请重新输入' : '留空沿用已保存的密码'" /></label>
        <div class="server">
          <label
            >IMAP 收件服务器<input
              v-model.trim="form.host"
              required
              :disabled="!!acc"
              placeholder="imap.example.com" /></label
          ><label
            >端口<input
              type="number"
              min="1"
              max="65535"
              required
              v-model.number="form.port" /></label
          ><label
            >连接方式<select
              v-model="form.start"
              @change="form.port = form.start ? 143 : 993"
            >
              <option :value="false">SSL/TLS</option>
              <option :value="true">STARTTLS</option>
            </select></label
          >
        </div>
        <div class="server">
          <label
            >SMTP 发件服务器（可选）<input
              v-model.trim="form.smtp"
              placeholder="smtp.example.com" /></label
          ><label
            >端口<input
              type="number"
              min="1"
              max="65535"
              required
              v-model.number="form.sport" /></label
          ><label
            >连接方式<select
              v-model="form.sstart"
              @change="form.sport = form.sstart ? 587 : 465"
            >
              <option :value="false">SSL/TLS</option>
              <option :value="true">STARTTLS</option>
            </select></label
          >
        </div>
        <label
          >已发送邮件保存位置
          <select v-model="form.sent">
            <option value="">{{ automaticSentLabel }}</option>
            <option v-if="form.sent && !sentChoices.some(t => t.key === form.sent)" :value="form.sent" disabled>
              {{ missingSent ? "原目录不可用，请重新选择" : "正在检查原目录…" }}
            </option>
            <option
              v-for="target in sentChoices"
              :key="target.key"
              :value="target.key"
            >
              {{ target.label }}
            </option>
          </select></label
        >
        <small v-if="missingSent" class="sent-help">无法保存到服务器时，发件副本只保存在本机。{{ sentChoices.length ? "请选择服务器上的已发送目录，然后保存并同步。" : "请检查服务器目录并重新同步。" }}</small>
        <small>收发共用登录凭据。已读和星标双向同步，所有识别到的已发送目录都会同步。邮件和附件保存在本机，原文未加密。</small>
      </template>
      <template v-else-if="settingsPage === 'sync'">
        <div class="prefs-group">
          <label>收信方式
            <select v-model="schedule.mode" :disabled="savingSchedule">
              <option value="realtime">优先实时收件（IMAP IDLE）</option>
              <option value="timed">定时收件</option>
              <option value="manual">仅手动收件</option>
            </select>
          </label>
          <template v-if="schedule.mode !== 'manual'">
            <div class="pair">
              <label>检查新邮件（分钟）
                <input type="number" min="1" max="1440" step="1" required
                  :disabled="savingSchedule" v-model.number="schedule.minutes" />
              </label>
              <label>完整核对（分钟）
                <input type="number" :min="schedule.minutes || 1" max="1440" step="1" required
                  :disabled="savingSchedule" v-model.number="schedule.fullMinutes" />
              </label>
            </div>
            <div class="line"><small>{{ schedule.mode === "realtime"
              ? "收到新邮件时立即收取。定时检查已发送，实时连接不可用时也检查收件箱。"
              : "按间隔检查收件箱和已发送，不启用实时推送。"
            }}启动和完整核对时同步系统文件夹、标记和缺失邮件。</small></div>
          </template>
          <div v-else class="line"><small>关闭自动收信和完整核对。点击同步按钮收信，发送邮件和回写已读、星标仍可用。</small></div>
        </div>
        <div class="prefs-group">
          <label class="check">后台索引与联系人提取
            <input type="checkbox" role="switch" v-model="schedule.indexing" :disabled="savingSchedule" />
          </label>
          <small>为全文搜索和附件管理建立索引，并从邮件头提取联系人。磁盘繁忙时可暂停，已有索引仍可用。</small>
          <div class="line">
            <small>{{ info.schedule.indexing ? '索引已开启' : '索引已暂停' }} · 待处理 {{ info.indexedPending }} 封</small>
          </div>
        </div>
      </template>
      <template v-else-if="settingsPage === 'notifications'">
        <div class="prefs-group">
          <strong>免打扰时段</strong>
          <div class="pair">
            <label>开始时间<input type="time" v-model="dndStart" /></label>
            <label>结束时间<input type="time" v-model="dndEnd" /></label>
          </div>
          <small>时段内不弹出新邮件通知，未读数照常更新。可跨午夜，清空时间即可关闭免打扰。</small>
          <div class="line"><b /><button type="button" @click="dndStart = dndEnd = ''">清空时间</button></div>
        </div>
        <small>如果收不到提醒，请检查系统是否允许 FurtherMail 发送通知。</small>
      </template>
      <template v-else-if="settingsPage === 'signature'">
        <div class="prefs-group">
          <strong>默认签名预览</strong>
          <div class="prefs-sample">
            <hr v-if="signatureConfig.line" :style="{width:signatureConfig.width+'px',borderTopColor:signatureConfig.color}" />
            <div :style="{fontFamily:signatureConfig.font,fontSize:signatureConfig.size+'px'}">{{ signatureConfig.text || '尚未设置签名' }}</div>
          </div>
          <small>自动添加范围　{{ [signatureConfig.compose && '新邮件', signatureConfig.reply && '回复',
            signatureConfig.forward && '转发'].filter(Boolean).join('、') || '不自动添加' }}</small>
        </div>
        <small>可在写信时单独修改本封邮件的签名。</small>
      </template>
      <template v-else-if="settingsPage === 'translation'">
        <div class="prefs-group">
          <strong>OpenAI 兼容接口</strong>
          <label>接口地址<input v-model.trim="translateForm.baseUrl" placeholder="https://api.deepseek.com" /></label>
          <label>API Key<input type="password" v-model="translateForm.key" autocomplete="off"
            :placeholder="info.translate.hasKey ? '已保存，留空沿用' : '本地接口可留空'" /></label>
          <div class="pair">
            <label>模型<input v-model.trim="translateForm.model" placeholder="deepseek-chat" /></label>
            <label>翻译为<select v-model="translateForm.target">
              <option v-for="lang in translateTargets" :key="lang" :value="lang">{{ lang }}</option>
            </select></label>
          </div>
        </div>
        <small>仅在点击翻译时向所选服务发送邮件文本，不发送附件。密钥由系统安全保存。第三方服务可能按用量收费。</small>
      </template>
      <McpPanel v-else-if="settingsPage === 'mcp'" :ask="askConfirm" />
      <UpdatePanel v-else-if="settingsPage === 'updates'" :update="update" :pending="pendingSettings.length > 0" />
      <template v-else>
        <div class="prefs-group">
          <label class="appearance-row">外观
            <select v-model="theme"><option value="system">跟随系统</option><option value="light">浅色</option><option value="dark">深色</option></select>
          </label>
        </div>
        <div class="prefs-group">
          <div class="line">
            <strong>启动与运行</strong><b />
            <small>{{ startupPending ? "正在访问启动项…" : "更改立即生效" }}</small>
          </div>
          <label class="check">
            <input type="checkbox" role="switch" :checked="startup?.enabled" :disabled="!startup || startupPending"
              @click.prevent="updateStartup(!startup?.enabled)" />
            开机自动启动
          </label>
          <label class="check">
            <input type="checkbox" role="switch" :checked="startup?.tray ?? true" :disabled="!startup?.enabled || startupPending"
              @click.prevent="updateStartup(true, !startup?.tray)" />
            自动启动时仅显示托盘或菜单栏图标
          </label>
          <div v-if="startup?.moved" class="line">
            <small>启动项指向其他路径</small>
            <button type="button" :disabled="startupPending" @click="updateStartup(true, startup.tray)">改用当前程序</button>
          </div>
          <div v-if="startupError" class="line">
            <small>{{ startupError }}</small>
            <button type="button" :disabled="startupPending" @click="updateStartup()">重新读取</button>
          </div>
        </div>
        <div class="prefs-group">
          <label class="check">
            收件箱中隐藏已分类邮件
            <input type="checkbox" role="switch" :checked="info.hideClassifiedInbox"
              @click.prevent="attempt(() => updateHideClassified(!info.hideClassifiedInbox))" />
          </label>
          <small>更改立即生效。仍可在对应分类和全部邮件中查看。</small>
        </div>
        <div class="prefs-group">
        <label
          >数据存储目录
          <div class="pick-row">
            <input :value="info.root" readonly title="当前数据存储目录" />
            <button
              type="button"
              title="选择新的存储目录"
              @click="attempt(chooseStorage)"
            >
              <Folder />
            </button>
          </div>
        </label>
        <div class="line storage-line">
          <small :title="info.defaultRoot">默认：{{ info.defaultRoot }}</small>
          <button
            type="button"
            v-if="info.root !== info.defaultRoot"
            @click="attempt(resetStorage)"
          >
            恢复默认
          </button>
        </div>
        </div>
      </template>
      <template #actions>
        <template v-if="settingsPage === 'account'">
          <button type="button" :disabled="busy" @click="connect(false)">测试连接</button>
          <button class="primary" :disabled="busy">{{ busy ? "连接中…" : "保存并同步" }}</button>
        </template>
        <button v-else-if="settingsPage === 'sync'" class="primary" :disabled="savingPreferences">保存收信设置</button>
        <template v-else-if="settingsPage === 'notifications'">
          <button type="button" :disabled="savingPreferences" @click="attempt(testNotification)">测试通知</button>
          <button class="primary" :disabled="savingPreferences">保存通知设置</button>
        </template>
        <button v-else-if="settingsPage === 'signature'" type="button" class="primary" @click="signatureOpen = true">
          <PenLine />编辑签名
        </button>
        <button v-else-if="settingsPage === 'translation'" class="primary" :disabled="savingPreferences">
          {{ savingPreferences ? "测试中…" : "保存并测试" }}
        </button>
        <button v-else type="button" class="primary" @click="closeSettings">完成</button>
      </template>
    </SettingsWindow>
    <form v-else class="composer" @submit.prevent="send">
      <header>
        <h2>写邮件</h2><small role="status">{{ draftSaved }}</small><b />
        <button type="button" title="关闭写信窗口" :disabled="busy || pasting" @click="attempt(close)">
          关闭
        </button>
      </header>
      <fieldset :disabled="busy">
        <template v-for="{ field, title } in recipientFields" :key="field">
          <div v-if="field === 'to' || showCopies || copiesPresent" class="address-row">
            <span>{{ title }}</span>
            <div class="pick-row" :class="{ expanded: recipientExpanded[field] }">
              <textarea v-if="recipientExpanded[field]" v-model="draft[field]" class="recipient-textarea"
                :aria-label="title" rows="4" placeholder="多个邮箱用逗号或换行分隔"
                @input="recipientInput(field)" @keydown="recipientKey(field, $event)" @blur="blurSuggest(field)" />
              <RecipientInput v-else v-model="draft[field]" :label="title"
                :suggesting="suggestField === field" @typing="recipientInput(field)"
                @keypress="recipientKey(field, $event)" @leave="blurSuggest(field)" />
              <button type="button" :title="'从联系人选择' + title" @click="openContacts(field)"><Users /></button>
              <button type="button" :title="(recipientExpanded[field] ? '收起' : '展开编辑') + title" @click="toggleRecipient(field)">
                <ChevronUp v-if="recipientExpanded[field]" /><ChevronDown v-else />
              </button>
              <button v-if="field === 'to' && !copiesPresent" type="button" class="copy-toggle"
                :aria-expanded="showCopies" @click="showCopies = !showCopies">{{ showCopies ? '收起' : '抄送 / 密送' }}</button>
              <div class="suggestions" v-if="suggestField === field && suggestions.length">
                <button type="button" v-for="(c, i) in suggestions" :key="c.email"
                  :class="{ current: i === activeSuggest }" @mousedown.prevent="chooseSuggestion(c)">
                  <strong>{{ c.name || c.email }}</strong><small v-if="c.name">{{ c.email }}</small>
                </button>
              </div>
            </div>
          </div>
        </template>
        <label class="address-row"><span>主题</span><input v-model="draft.subject" /></label>
        <div class="rich">
          <div class="editor-bar" role="toolbar" aria-label="正文格式">
            <select
              class="font-select"
              :value="currentFontFamily"
              title="字体"
              @change="setFontFamilyValue"
            >
              <option v-for="[name,label] in fontChoices" :key="name" :value="name" :style="{fontFamily:name}">{{ label }}</option>
            </select>
            <select
              class="size-select"
              :value="currentFontSize"
              title="字号"
              @change="setFontSizeValue"
            >
              <option value="">字号</option>
              <option v-for="n in sizes" :key="n" :value="n+'px'">{{ n }}</option>
            </select>
            <button
              type="button"
              title="加粗"
              :class="{ active: active('bold') }"
              @mousedown.prevent
              @click="toggleBold"
            >
              <Bold />
            </button>
            <button
              type="button"
              title="斜体"
              :class="{ active: active('italic') }"
              @mousedown.prevent
              @click="toggleItalic"
            >
              <Italic />
            </button>
            <button
              type="button"
              title="下划线"
              :class="{ active: active('underline') }"
              @mousedown.prevent
              @click="toggleUnderline"
            >
              <Underline />
            </button>
            <button
              type="button"
              title="删除线"
              :class="{ active: active('strike') }"
              @mousedown.prevent
              @click="toggleStrike"
            >
              <Strikethrough />
            </button>
            <button type="button" title="段落、列表及更多格式" @mousedown.prevent @click="popup($event, 'format-options')">
              <Ellipsis />
            </button>
            <div id="format-options" popover="auto" class="floating format-options" @click="closePopup('format-options')">
            <button
              type="button"
              title="左对齐"
              :class="{ active: aligned('left') }"
              @mousedown.prevent
              @click="setAlign('left')"
            >
              <AlignLeft />
            </button>
            <button
              type="button"
              title="居中"
              :class="{ active: aligned('center') }"
              @mousedown.prevent
              @click="setAlign('center')"
            >
              <AlignCenter />
            </button>
            <button
              type="button"
              title="右对齐"
              :class="{ active: aligned('right') }"
              @mousedown.prevent
              @click="setAlign('right')"
            >
              <AlignRight />
            </button>
            <button
              type="button"
              title="两端对齐"
              :class="{ active: aligned('justify') }"
              @mousedown.prevent
              @click="setAlign('justify')"
            >
              <AlignJustify />
            </button>
            <button
              type="button"
              title="无序列表"
              :class="{ active: active('bulletList') }"
              @mousedown.prevent
              @click="toggleBulletList"
            >
              <List />
            </button>
            <button
              type="button"
              title="有序列表"
              :class="{ active: active('orderedList') }"
              @mousedown.prevent
              @click="toggleOrderedList"
            >
              <ListOrdered />
            </button>
            <button
              type="button"
              title="引用"
              :class="{ active: active('blockquote') }"
              @mousedown.prevent
              @click="toggleQuote"
            >
              <TextQuote />
            </button>
            </div>
            <button
              type="button"
              title="插入链接"
              :class="{ active: active('link') }"
              @mousedown.prevent
              @click="insertLink"
            >
              <Link />
            </button>
            <button type="button" title="提及联系人（@）" aria-label="提及联系人"
              @mousedown.prevent @click="insertMention">
              <AtSign />
            </button>
            <button
              type="button"
              title="清除格式"
              @mousedown.prevent
              @click="clearFormatting"
            >
              <RemoveFormatting />
            </button>
            <button type="button" title="插入水平分隔线" @mousedown.prevent
              @click="editor?.chain().focus().setHorizontalRule().run()"><Minus /></button>
            <button type="button" title="设置或插入邮件签名" @mousedown.prevent
              @click="signatureOpen = true"><PenLine />签名</button>
            <b />
            <button
              type="button"
              title="撤销"
              @mousedown.prevent
              @click="undo"
            >
              <Undo2 />
            </button>
            <button
              type="button"
              title="重做"
              @mousedown.prevent
              @click="redo"
            >
              <Redo2 />
            </button>
            <button
              type="button"
              title="调整图片到最合适大小"
              :disabled="!imageSelected"
              @mousedown.prevent
              @click="fitImage"
            >
              <Scaling />
            </button>
            <button
              type="button"
              title="插入图片"
              @mousedown.prevent
              @click="pickImages"
            >
              <ImagePlus />
            </button>
          </div>
          <EditorContent :editor="editor" class="editor" />
          <input
            ref="imageInput"
            class="hidden-input"
            type="file"
            accept="image/png,image/jpeg,image/gif,image/webp,image/bmp"
            multiple
            @change="onImagePick"
          />
        </div>
        <div class="files">
          <button
            type="button"
            v-if="draft.forward"
            @click="draft.forward = null"
          >
            包含原邮件全部附件<X /></button
          ><button
            type="button"
            v-for="(f, i) in draft.files"
            @click="draft.files.splice(i, 1)"
          >
            <span>{{ f.name }}</span><X />
          </button>
        </div>
      </fieldset>
      <fieldset :disabled="busy" class="send-actions">
          <button type="button" @click="attempt(attach)">
            <Paperclip />添加附件</button
          ><button type="button" :disabled="pasting" title="粘贴文件管理器中复制的文件 (Ctrl/⌘+V)"
            @click="pasteAttachments(true)">粘贴附件</button>
          <b /><small>发送后保存到已发送</small><button class="primary" :disabled="pasting">
            <Send />{{ closingDraft || (busy ? "提交中…" : "发送") }}
          </button>
      </fieldset>
    </form>
  </div>
  <SignatureDialog v-if="signatureOpen" :config="signatureConfig" :writing="modal === 'write'"
    :has-signature="hasSignature" :save="saveSignature"
    @remove="removeSignature" @close="signatureOpen = false" />
  <div v-modal-focus class="overlay top" v-if="contactsOpen" @keydown.esc.prevent="!contactBusy && closeContacts()" @click.self="!contactBusy && closeContacts()">
    <form class="contacts" role="dialog" aria-modal="true" :aria-label="contactTitle" @submit.prevent="saveContact">
      <header>
        <h2>{{ contactTitle }}</h2><b />
        <button v-if="contactMode === 'manage' && !contactEditing && !creatingContact" type="button"
          title="添加联系人" @click="newContact"><Plus /></button>
        <button type="button" title="关闭" @click="closeContacts"><X /></button>
      </header>
      <fieldset :disabled="contactBusy">
        <div class="search contacts-search">
          <Search />
          <input v-model="contactQuery" placeholder="搜索姓名、邮箱或备注" />
          <button type="button" v-if="contactQuery" @click="contactQuery = ''">
            <X />
          </button>
        </div>
        <div
          class="contact-edit"
          v-if="contactMode === 'manage' && (contactEditing || creatingContact)"
        >
          <div class="pair">
            <label
              >邮箱<input
                type="email"
                required
                v-model.trim="contactForm.email"
                :disabled="contactEditing"
            /></label>
            <label
              >姓名<input v-model.trim="contactForm.name"
            /></label>
          </div>
          <label>备注<input v-model.trim="contactForm.note" /></label>
          <div class="line">
            <button type="button" @click="contactEditing = creatingContact = false">取消</button><b />
            <button class="primary" :disabled="contactBusy">
              {{ contactBusy ? "保存中…" : "保存" }}
            </button>
          </div>
        </div>
        <div class="contact-list">
          <div
            class="contact-row"
            v-for="c in filteredContacts"
            :key="c.email"
            @click="pickContact(c)"
          >
            <i>{{ (c.name || c.email)[0]?.toUpperCase() }}</i>
            <div class="contact-info">
              <strong>{{ c.name || c.email }}</strong>
              <small v-if="c.name">{{ c.email }}</small>
              <small v-if="c.note">{{ c.note }}</small>
            </div>
            <span v-if="c.manual" class="tag">手动</span>
            <template v-if="contactMode === 'manage'">
              <button type="button" title="编辑" @click.stop="editContact(c)">
                <SquarePen />
              </button>
              <button
                type="button"
                title="删除"
                @click.stop="attempt(() => deleteContact(c))"
              >
                <Trash2 />
              </button>
            </template>
            <button
              v-else
              type="button"
              class="contact-choose"
              @click.stop="pickContact(c)"
            >
              选择
            </button>
          </div>
          <div class="muted empty-contact" v-if="!filteredContacts.length">
            {{
              contactQuery
                ? "没有匹配的联系人"
                : "暂无联系人，收发邮件后会自动收集，也可以手动添加"
            }}
          </div>
        </div>
      </fieldset>
    </form>
  </div>
  <div v-modal-focus class="overlay top" v-if="confirmOpen" @keydown.esc.prevent="answerConfirm(false)" @click.self="answerConfirm(false)">
    <div class="dialog-card" role="dialog" aria-modal="true" aria-labelledby="confirm-title">
      <h2 id="confirm-title">{{ confirmTitle }}</h2>
      <p>{{ confirmMessage }}</p>
      <div class="line">
        <b /><button type="button" data-safe @click="answerConfirm(false)">取消</button>
        <button
          type="button"
          class="primary"
          :class="{ danger: confirmDanger }"
          @click="answerConfirm(true)"
        >
          {{ confirmOk }}
        </button>
      </div>
    </div>
  </div>
  <div v-modal-focus class="overlay top" v-if="inputOpen" @keydown.esc.prevent="answerText(null)" @click.self="answerText(null)">
    <form class="dialog-card" role="dialog" aria-modal="true" :aria-label="inputTitle" @submit.prevent="answerText(inputValue)">
      <h2>{{ inputTitle }}</h2>
      <label
        ><input autofocus v-model.trim="inputValue" autocomplete="off"
      /></label>
      <div class="line">
        <b /><button type="button" @click="answerText(null)">取消</button
        ><button class="primary">确定</button>
      </div>
    </form>
  </div>
  <div v-modal-focus class="overlay top" v-if="pasteChoice" @click.self="pasteChoice = null">
    <div class="dialog-card" role="dialog" aria-modal="true" aria-label="粘贴方式">
      <h2>粘贴方式</h2>
      <p v-if="pasteChoice.table">
        检测到表格（{{ pasteChoice.table.rows }} 行 ×
        {{ pasteChoice.table.cols }} 列）和图片，请选择粘贴方式。
      </p>
      <p v-else>剪贴板同时包含文本和图片，请选择粘贴方式。</p>
      <div class="line">
        <b /><button type="button" @click="pasteChoice = null">取消</button>
        <button
          v-if="pasteChoice.text.trim()"
          type="button"
          :class="{
            primary: !pasteChoice.table && !pasteChoice.html.trim(),
          }"
          @click="applyPaste('text')"
        >
          纯文本
        </button>
        <button type="button" @click="applyPaste('image')">图片</button>
        <button
          v-if="pasteChoice.table"
          type="button"
          class="primary"
          @click="applyPaste('table')"
        >
          表格
        </button>
        <button
          v-else-if="pasteChoice.html.trim()"
          type="button"
          class="primary"
          @click="applyPaste('html')"
        >
          保留格式
        </button>
      </div>
    </div>
  </div>
  <AttachmentPreview v-if="previewFiles.length" :files="previewFiles" :start="previewStart" :call="call" @close="previewFiles = []" />
  <div v-modal-focus class="overlay top" v-if="migration">
    <div ref="migrationCard" class="dialog-card migration-card" role="dialog" aria-modal="true" aria-labelledby="migration-title" tabindex="-1">
      <template v-if="migrationPhase === 'offer'">
        <h2 id="migration-title">将 FMail 账户导入 FurtherMail？</h2>
        <p>检测到本机 FMail 数据：
{{ migration.from }}</p>
        <p>请先退出 FMail。导入会复制账户配置、邮件、草稿和设置，默认保留原数据。导入后请重新填写邮箱密码和翻译密钥。</p>
        <p>选择“稍后导入”后，可在添加邮箱账户前从欢迎页继续导入。</p>
        <div class="line">
          <button type="button" @click="migrationSkip">稍后导入</button>
          <button type="button" class="primary" @click="migrationCopy">导入</button>
        </div>
      </template>
      <template v-else-if="migrationPhase === 'copy'">
        <h2 id="migration-title">{{ migration.kind === "fmail" ? "正在导入 FMail 数据" : "正在迁移存储目录" }}</h2>
        <p>源目录：{{ migration.from }}
目标目录：{{ migration.to }}</p>
        <progress aria-label="复制邮件数据进度" :value="migrationProgress.total ? migrationProgress.processed : undefined" :max="migrationProgress.total || 1" />
        <small v-if="migrationProgress.total && migrationPercent < 100 && !cancelling">
          {{ migrationMb(migrationProgress.processed) }} / {{ migrationMb(migrationProgress.total) }} · {{ migrationPercent }}% · {{ migrationProgress.files }}/{{ migrationProgress.totalFiles }} 个文件
        </small>
        <small role="status" aria-live="polite" :class="{ 'migration-sr': migrationProgress.total && migrationPercent < 100 && !cancelling }">{{ migrationStatus }}</small>
        <p>请保持 FurtherMail 运行{{ migration.kind === "fmail" ? "，并保持 FMail 关闭" : "" }}。</p>
        <div class="line"><button type="button" :disabled="cancelling" @click="migrationCancel">取消复制</button></div>
      </template>
      <template v-else-if="migrationPhase === 'failed'">
        <h2 id="migration-title">{{ migrationError.includes("已取消") ? "已取消复制" : "复制未完成" }}</h2>
        <p>目标目录：{{ migration.to }}</p>
        <div class="line">
          <button type="button" data-safe @click="migrationSkip">{{ migration.kind === "fmail" ? "稍后导入" : "恢复原目录并重启" }}</button>
          <button v-if="migration.kind === 'move'" type="button" :disabled="migrationBusy" @click="migrationReselect">重选目录…</button>
          <button type="button" class="primary" :disabled="migrationBusy" @click="migrationCopy">重试</button>
        </div>
      </template>
      <template v-else-if="migrationPhase === 'done'">
        <h2 id="migration-title">复制完成</h2>
        <p>新数据位置：{{ migration.to }}
原数据位置：{{ migration.from }}</p>
        <p>建议先保留原数据，确认邮件和草稿完整后再清理。历史备份会留在原目录。</p>
        <div class="line">
          <button v-if="!cleanupFailed" type="button" class="danger-text" @click="migrationPhase = 'confirm'">删除原数据…</button>
          <button type="button" data-safe class="primary" @click="migrationFinish(false)">{{ cleanupFailed ? "保留剩余文件并重启" : "保留原数据" }}</button>
        </div>
      </template>
      <template v-else-if="migrationPhase === 'confirm'">
        <h2 id="migration-title">永久删除原数据？</h2>
        <p>将删除以下目录中的原邮件数据库、邮件和草稿，此操作无法撤销。历史备份会保留。
{{ migration.from }}</p>
        <div class="line">
          <button type="button" data-safe @click="migrationPhase = 'done'">取消</button>
          <button type="button" class="danger-text" @click="migrationFinish(true)">永久删除</button>
        </div>
      </template>
      <template v-else>
        <h2 id="migration-title">正在完成操作</h2>
        <p>处理完成后将重启 FurtherMail，请稍候…</p>
        <progress aria-label="正在完成操作" />
      </template>
      <template v-if="migrationError">
        <div role="alert" :class="{ 'migration-error': !migrationError.includes('已取消') }">{{ migrationMessage }}</div>
        <details v-if="!migrationError.includes('已取消')"><summary>技术详情</summary><p>{{ migrationError }}</p></details>
      </template>
    </div>
  </div>
  <dialog ref="closeDialog" class="draft-close" aria-labelledby="draft-question" aria-describedby="draft-consequence">
    <h2 id="draft-question">{{ unchangedDraft ? "要保留这封草稿吗？" : "要将邮件保存到草稿箱吗？" }}</h2>
    <p id="draft-consequence">{{ draftId
      ? "删除后无法恢复这封草稿。客户端也会尝试删除服务器上的副本。"
      : "如果不保存，这封邮件的内容将无法恢复。" }}</p>
    <div>
      <button class="discard" @click="attempt(() => finishCompose('discard'))">{{ draftId ? "删除草稿" : "不保存" }}</button>
      <button @click="closeDialog?.close()">继续编辑</button>
      <button autofocus class="primary" @click="attempt(() => finishCompose(unchangedDraft ? 'close' : 'save'))">
        {{ unchangedDraft ? "保留草稿" : "保存草稿" }}
      </button>
    </div>
  </dialog>
  <div v-if="mention" class="mentions" role="listbox" aria-label="提及联系人"
    :style="{ left: mention.left + 'px', top: mention.top + 'px' }" @mousedown.prevent>
    <button v-for="(person, i) in mention.rows" :key="person.email" role="option"
      :aria-selected="mention.index === i" @mouseenter="mention.index = i" @click="chooseMention(i)">
      <span>{{ person.name || person.email }}<small>{{ person.email }}</small></span>
      <small>{{ person.status }}</small>
    </button>
  </div>
  <button v-if="error" class="toast err" role="alert" @click="error = ''"><CircleAlert />
    {{ error }} <X />
  </button>
  <div v-if="note" class="toast" role="status"><CircleCheck />{{ note }}</div>
</template>
