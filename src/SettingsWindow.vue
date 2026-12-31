<script lang="ts">
import {
  Mail,
  RefreshCw,
  Bell,
  PenLine,
  Languages,
  SlidersHorizontal,
  Plug,
  Info,
  X,
} from "lucide-vue-next";

const pages = [
  { id: "account", title: "邮箱账户", icon: Mail, color: "#1476de" },
  { id: "sync", title: "收信与索引", icon: RefreshCw, color: "#088575" },
  { id: "notifications", title: "通知与免打扰", icon: Bell, color: "#dc4055" },
  { id: "signature", title: "邮件签名", icon: PenLine, color: "#8356ce" },
  { id: "translation", title: "邮件翻译", icon: Languages, color: "#425ed2" },
  {
    id: "general",
    title: "通用与存储",
    icon: SlidersHorizontal,
    color: "#626b7c",
  },
  { id: "mcp", title: "MCP 服务", icon: Plug, color: "#147b71" },
  { id: "updates", title: "关于与更新", icon: Info, color: "#2563bb" },
] as const;
export type SettingsPage = (typeof pages)[number]["id"];
</script>

<script setup lang="ts">
import { vModalFocus } from "./modalFocus";
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
const current = defineModel<SettingsPage>({ required: true });
const props = defineProps<{
  email?: string;
  pending: SettingsPage[];
  busy: boolean;
  covered: boolean;
}>();
const emit = defineEmits<{ close: []; submit: [] }>();
const title = computed(() => pages.find((p) => p.id === current.value)?.title);
const tabs = ref<HTMLDivElement>();
const previous = document.activeElement;
function focusTab() {
  tabs.value
    ?.querySelector<HTMLButtonElement>('[aria-selected="true"]')
    ?.focus();
}
function navigate(e: KeyboardEvent) {
  const index = pages.findIndex((p) => p.id === current.value);
  const keys: Record<string, number> = {
    ArrowUp: (index + pages.length - 1) % pages.length,
    ArrowDown: (index + 1) % pages.length,
    Home: 0,
    End: pages.length - 1,
  };
  if (!(e.key in keys) || props.busy) return;
  e.preventDefault();
  current.value = pages[keys[e.key]].id;
  nextTick(focusTab);
}
onMounted(focusTab);
watch(
  () => props.covered || props.busy,
  (blocked) => {
    if (!blocked && document.activeElement === document.body)
      nextTick(focusTab);
  },
  { flush: "post" },
);
onUnmounted(() => {
  if (previous instanceof HTMLElement) previous.focus();
});
</script>

<template>
  <div
    v-modal-focus class="prefs"
    role="dialog"
    aria-modal="true"
    aria-labelledby="prefs-title"
    :inert="covered"
    @keydown.esc.prevent="!busy && !covered && emit('close')"
  >
    <div class="prefs-side">
      <h2 id="prefs-title">{{ email ? "账户设置" : "添加邮箱账户" }}</h2>
      <div
        ref="tabs"
        role="tablist"
        aria-label="设置分类"
        aria-orientation="vertical"
        @keydown="navigate"
      >
        <button
          v-for="page in pages"
          :key="page.id"
          type="button"
          role="tab"
          :id="'prefs-' + page.id"
          aria-controls="prefs-content"
          :aria-selected="current === page.id"
          :tabindex="current === page.id ? 0 : -1"
          :disabled="busy"
          @click="current = page.id; nextTick(focusTab)"
        >
          <i :style="{ background: page.color }"
            ><component :is="page.icon"
          /></i>
          {{ page.title }}
          <div
            v-if="pending.includes(page.id)"
            class="unsaved"
            title="尚未保存"
            aria-label="尚未保存"
          ></div>
        </button>
      </div>
      <div v-if="email" class="prefs-identity" :title="email">
        <i>{{ email[0].toUpperCase() }}</i><span>{{ email }}</span>
      </div>
    </div>
    <form
      id="prefs-content"
      role="tabpanel"
      :aria-labelledby="'prefs-' + current"
      @submit.prevent="emit('submit')"
    >
      <header>
        <h2>{{ title }}</h2>
        <button
          type="button"
          title="关闭设置 (Esc)"
          :disabled="busy"
          @click="emit('close')"
        >
          <X />
        </button>
      </header>
      <div :key="current" class="prefs-scroll">
        <fieldset :disabled="busy"><slot /></fieldset>
      </div>
      <div class="prefs-actions">
        <small v-if="pending.includes(current)">有未保存的更改</small>
        <small v-else-if="['mcp', 'updates', 'general'].includes(current)">更改立即生效</small>
        <b />
        <slot name="actions" />
      </div>
    </form>
  </div>
</template>

<style scoped>
.prefs {
  display: grid;
  grid-template-columns: 198px minmax(0, 1fr);
  width: min(840px, 94vw);
  height: min(570px, 94vh);
  overflow: hidden;
  background: var(--form-bg);
  border-radius: 18px;
  box-shadow: 0 20px 70px var(--shadow);
  color: var(--text);
}
.prefs-side {
  min-height: 0;
  display: flex;
  flex-direction: column;
  background: var(--panel);
  border-right: 1px solid var(--line);
  padding: 0 10px;
}
.prefs-side h2,
header {
  display: flex;
  align-items: center;
  height: 62px;
  flex: none;
  font-size: 18px;
}
.prefs-side h2 {
  padding: 0 12px;
}
[role="tablist"] {
  overflow: auto;
  flex: 1;
}
[role="tab"] {
  width: 100%;
  margin: 2px 0;
  justify-content: flex-start;
  gap: 10px;
  border-radius: 10px;
  padding: 8px 10px;
}
[role="tab"]:focus-visible {
  outline-offset: -2px;
}
[role="tab"][aria-selected="true"] {
  background: var(--light);
  font-weight: 600;
}
[role="tab"] i {
  width: 24px;
  height: 24px;
  border-radius: 7px;
  color: white;
}
[role="tab"] svg {
  width: 16px;
  height: 16px;
  stroke-width: 2;
}
.unsaved {
  width: 7px;
  height: 7px;
  background: var(--blue);
  border-radius: 50%;
  margin-left: auto;
}
.prefs-identity {
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 15px 6px;
  font-size: 13px;
  border-top: 1px solid var(--line);
}
.prefs-identity i {
  border-radius: 50%;
  background: #476897;
}
form {
  width: 100%;
  height: 100%;
  min-height: 0;
  max-height: none;
  overflow: hidden;
  box-shadow: none;
  border-radius: 0;
}
header {
  padding: 0 18px 0 26px;
  min-height: 0;
  border: none;
}
header button {
  color: var(--dim);
  border-radius: 50%;
}
.prefs-scroll {
  flex: 1;
  min-height: 0;
  overflow: auto;
  overscroll-behavior: contain;
}
fieldset {
  padding: 2px 26px 18px;
  gap: 16px;
}
fieldset :deep(label) {
  gap: 5px;
  font-weight: 500;
}
fieldset :deep(input:not([type="checkbox"])),
fieldset :deep(select) {
  padding: 8px 10px;
  border-radius: 8px;
}
fieldset :deep(input:disabled) {
  color: var(--dim);
}
fieldset :deep(small) {
  white-space: normal;
  line-height: 1.6;
  overflow-wrap: anywhere;
  font-size: 13px;
}
.prefs-actions {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 11px 24px;
  min-height: 64px;
  flex: none;
  border-top: 1px solid var(--line);
}
.prefs-actions :deep(button) {
  padding: 8px 16px;
  border-radius: var(--control-radius);
}
.prefs-actions :deep(button:not(.primary)) {
  background: var(--field);
  border: 1px solid var(--line);
}
.prefs-actions :deep(button:not(.primary):hover) {
  background: var(--hover);
}
@media (max-height: 680px) {
  .prefs-side h2,
  header {
    height: 52px;
  }
  fieldset {
    gap: 12px;
    padding-bottom: 12px;
  }
  .prefs-actions {
    min-height: 56px;
    padding-block: 8px;
  }
}
</style>
