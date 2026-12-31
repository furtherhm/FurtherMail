<script setup lang="ts">
import { nextTick, onMounted, onUnmounted, ref } from "vue";
import {
  ChevronLeft,
  ChevronRight,
  Check,
  Folder,
  Forward,
  Mail,
  MailOpen,
  PenLine,
  Plus,
  Reply,
  ReplyAll,
  Star,
  StarOff,
  Trash2,
} from "lucide-vue-next";
import type { Row } from "./useMailFeed";

const props = defineProps<{
  row: Row;
  ids: number[];
  x: number;
  y: number;
  folders: { id: number; name: string }[];
}>();
const emit = defineEmits<{
  close: [];
  compose: [kind: "reply" | "all" | "fw" | "draft" | "again"];
  flag: [key: "seen" | "star", value: boolean];
  classify: [target: string];
  delete: [];
}>();
const root = ref<HTMLDivElement>();
const categories = ref(false);
const multiple = props.ids.length > 1;
const draft = !multiple && (props.row.draft || props.row.slot === -2);
const trash = props.row.slot === -3;
const previous = document.activeElement;
function focusItem(index: number) {
  const items = Array.from(root.value!.querySelectorAll("button"));
  items[(index + items.length) % items.length]?.focus({ preventScroll: true });
  document.activeElement?.scrollIntoView({ block: "nearest" });
}
async function showCategories(show: boolean) {
  categories.value = show;
  await nextTick();
  const el = root.value;
  if (!el) return;
  el.style.left =
    Math.max(6, Math.min(props.x, innerWidth - el.offsetWidth - 6)) + "px";
  el.style.top =
    Math.max(6, Math.min(props.y, innerHeight - el.offsetHeight - 6)) + "px";
  el.scrollTop = 0;
  focusItem(0);
}
function keydown(event: KeyboardEvent) {
  const items = Array.from(root.value!.querySelectorAll("button"));
  const index = items.indexOf(document.activeElement as HTMLButtonElement);
  switch (event.key) {
    case "ArrowDown":
      focusItem(index + 1);
      break;
    case "ArrowUp":
      focusItem(index - 1);
      break;
    case "Home":
      focusItem(0);
      break;
    case "End":
      focusItem(-1);
      break;
    case "ArrowRight":
      if (items[index]?.hasAttribute("aria-haspopup")) showCategories(true);
      break;
    case "ArrowLeft":
      if (categories.value) showCategories(false);
      break;
    case "Escape":
      if (categories.value) showCategories(false);
      else {
        emit("close");
        if (previous instanceof HTMLElement)
          previous.focus({ preventScroll: true });
      }
      break;
    case "Tab":
      emit("close");
      return;
    default:
      return;
  }
  event.preventDefault();
}
function dismiss() {
  emit("close");
}
function outside(e: Event) {
  if (!root.value?.contains(e.target as Node)) dismiss();
}
onMounted(() => {
  showCategories(false);
  document.addEventListener("pointerdown", outside, true);
  document.addEventListener("scroll", outside, true);
  window.addEventListener("blur", dismiss);
  window.addEventListener("resize", dismiss);
});
onUnmounted(() => {
  document.removeEventListener("pointerdown", outside, true);
  document.removeEventListener("scroll", outside, true);
  window.removeEventListener("blur", dismiss);
  window.removeEventListener("resize", dismiss);
});
</script>
<template>
  <div
    ref="root"
    class="mail-context"
    role="menu"
    aria-label="邮件操作"
    @contextmenu.prevent
    @keydown.stop="keydown"
  >
    <template v-if="categories">
      <button role="menuitem" @click="showCategories(false)">
        <ChevronLeft />本地分类
      </button>
      <hr />
      <button
        v-for="f in folders"
        :key="f.id"
        role="menuitem"
        :title="f.name"
        @click="emit('classify', String(f.id))"
      >
        <Check
          v-if="!multiple && row.localIds.includes(f.id)"
          aria-label="已添加"
        />
        <Folder v-else /><span
          >{{ multiple ? "添加到 " : "" }}{{ f.name }}</span
        >
      </button>
      <button role="menuitem" @click="emit('classify', 'new')">
        <Plus />新建文件夹…
      </button>
      <template v-if="multiple && folders.length">
        <hr />
        <button
          v-for="f in folders"
          :key="'remove' + f.id"
          role="menuitem"
          @click="emit('classify', 'remove:' + f.id)"
        >
          <Folder /><span>从 {{ f.name }} 移除</span>
        </button>
      </template>
    </template>
    <template v-else>
      <small v-if="multiple">已选 {{ ids.length }} 封邮件</small>
      <template v-if="!multiple && draft">
        <button
          role="menuitem"
          @click="emit('compose', row.draft ? 'draft' : 'again')"
        >
          <PenLine />{{ row.draft ? "继续编辑" : "再次编辑" }}
        </button>
      </template>
      <template v-else-if="!multiple">
        <button role="menuitem" @click="emit('compose', 'reply')">
          <Reply />回复
        </button>
        <button role="menuitem" @click="emit('compose', 'all')">
          <ReplyAll />全部回复
        </button>
        <button role="menuitem" @click="emit('compose', 'fw')">
          <Forward />转发
        </button>
        <hr />
      </template>
      <template v-if="!draft">
        <button
          v-if="multiple || !row.seen"
          role="menuitem"
          @click="emit('flag', 'seen', true)"
        >
          <MailOpen />标为已读
        </button>
        <button
          v-if="multiple || row.seen"
          role="menuitem"
          @click="emit('flag', 'seen', false)"
        >
          <Mail />标为未读
        </button>
        <button
          v-if="multiple || !row.star"
          role="menuitem"
          @click="emit('flag', 'star', true)"
        >
          <Star />添加星标
        </button>
        <button
          v-if="multiple || row.star"
          role="menuitem"
          @click="emit('flag', 'star', false)"
        >
          <StarOff />取消星标
        </button>
        <button
          v-if="!trash"
          role="menuitem"
          aria-haspopup="menu"
          @click="showCategories(true)"
        >
          <Folder />本地分类<ChevronRight class="more" />
        </button>
      </template>
      <hr />
      <button role="menuitem" class="remove" @click="emit('delete')">
        <Trash2 />{{ trash ? "永久删除" : draft ? "删除草稿" : "删除"
        }}{{ multiple ? " " + ids.length + " 封" : "" }}
      </button>
    </template>
  </div>
</template>
<style scoped>
.mail-context {
  position: fixed;
  z-index: 120;
  width: 212px;
  max-height: calc(100vh - 12px);
  overflow: auto;
  background: var(--form-bg);
  color: var(--text);
  border: 1px solid var(--line);
  border-radius: var(--menu-radius);
  box-shadow: var(--menu-shadow);
  padding: 5px;
}
button {
  width: 100%;
  justify-content: flex-start;
  gap: 10px;
  min-height: 32px;
  padding: 5px 10px;
  font-size: 14px;
}
button span {
  overflow: hidden;
  text-overflow: ellipsis;
}
button svg {
  width: 16px;
  height: 16px;
}
.more {
  margin-left: auto;
}
.remove {
  color: var(--danger);
}
button:hover,
button:focus-visible {
  background: var(--primary);
  color: var(--primary-text);
  outline-offset: -2px;
}
.mail-context:has(button:hover) button:focus-visible:not(:hover) {
  background: transparent;
  color: inherit;
  outline: none;
}
hr {
  height: 1px;
  border: 0;
  background: var(--line);
  margin: 4px 8px;
}
small {
  display: block;
  color: var(--dim);
  padding: 5px 10px;
}
</style>
