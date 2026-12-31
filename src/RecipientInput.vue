<script setup lang="ts">
import { computed, ref, nextTick, watch } from "vue";
import { X } from "lucide-vue-next";

const props = defineProps<{ label: string; suggesting: boolean }>();
const raw = defineModel<string>({ required: true });
const emit = defineEmits<{ typing: []; leave: []; keypress: [event: KeyboardEvent] }>();
const input = ref<HTMLInputElement>();
const typing = ref(false);
watch(() => props.suggesting, active => { if (!active) typing.value = false; });
const parts = computed(() => raw.value.split(/[,;，；\r\n]+/));
const tokens = computed(() => (typing.value ? parts.value.slice(0, -1) : parts.value)
  .map(v => v.trim()).filter(Boolean));
const tail = computed(() => typing.value ? parts.value.at(-1)?.trimStart() || "" : "");
function update(items: string[], value: string) {
  raw.value = [...items, value].filter(s => s.length).join(", ") + (items.length && !value && typing.value ? ", " : "");
}
function change(el: HTMLInputElement, event?: Event) {
  if (event instanceof InputEvent && event.isComposing) return;
  const prefix = tokens.value;
  typing.value = true;
  update(prefix, el.value);
  emit("typing");
}
function edit(index: number, remove = false) {
  const remaining = tokens.value.slice();
  const [item] = remaining.splice(index, 1);
  const text = tail.value;
  if (!remove && text) remaining.push(text);
  typing.value = !remove || !!text;
  update(remaining, remove ? text : item);
  nextTick(() => { input.value?.focus(); if (!remove) input.value?.select(); });
}
function key(e: KeyboardEvent) {
  if (e.isComposing || e.keyCode === 229) return;
  emit("keypress", e);
  if (e.defaultPrevented) return;
  if (e.key === "Backspace" && !tail.value && tokens.value.length) {
    e.preventDefault();
    edit(tokens.value.length - 1);
  } else if (e.key === "Enter") {
    e.preventDefault();
    typing.value = false;
    emit("leave");
  }
}
function paste(e: ClipboardEvent) {
  const text = e.clipboardData?.getData("text/plain");
  if (!text || !/[\r\n]/.test(text) || !input.value) return;
  e.preventDefault();
  const el = input.value;
  el.setRangeText(text.replace(/[\r\n]+/g, ", "), el.selectionStart || 0, el.selectionEnd || 0, "end");
  change(el);
}
</script>

<template>
  <div class="recipient-tokens" @click.self="input?.focus()">
    <span v-for="(item, i) in tokens" :key="i" class="address-chip">
      <button type="button" :title="'编辑 ' + item" @mousedown.prevent @click="edit(i)">{{ item }}</button>
      <button type="button" :aria-label="'移除 ' + item" @mousedown.prevent @click="edit(i, true)"><X /></button>
    </span>
    <input ref="input" :value="tail" :aria-label="label" autocomplete="off" spellcheck="false"
      :placeholder="tokens.length ? '' : '姓名或邮箱，可粘贴多个地址'"
      @input="change($event.target as HTMLInputElement, $event)"
      @compositionend="change($event.target as HTMLInputElement)" @paste="paste" @keydown="key"
      @blur="typing = false; emit('leave')" />
  </div>
</template>
