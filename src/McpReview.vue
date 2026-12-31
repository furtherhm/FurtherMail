<script setup lang="ts">
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { renderMail } from "./mailHtml";
import { computed, onMounted, onUnmounted, ref, nextTick } from "vue";
type Review = {
  id: string;
  from: string;
  action: string;
  mail: {
    to: string;
    subject: string;
    text: string;
    html?: string;
    inline?: { cid: string; mime: string; data: string }[];
  };
};
const dialog = ref<HTMLDialogElement>();
const item = ref<Review>();
const preview = computed(() => {
  const mail = item.value?.mail;
  if (!mail?.html) return "";
  const images = mail.inline?.map(({ cid, mime, data }) => ({
    cid,
    src: "data:" + mime + ";base64," + data,
  }));
  return renderMail(
    mail.html,
    images,
    document.body.classList.contains("dark"),
  );
});
const listeners: Promise<() => void>[] = [];
function close(id: string) {
  if (item.value?.id !== id) return;
  dialog.value?.close();
  item.value = undefined;
}
async function decide(allow: boolean) {
  if (!item.value) return;
  const id = item.value.id;
  close(id);
  await invoke("request", { op: "mcp_confirm", p: { id, allow } }).catch(
    () => {},
  );
}
onMounted(() => {
  listeners.push(
    listen<string>("mcp-end", ({ payload }) => close(payload)),
    listen<Review>("mcp-review", async ({ payload }) => {
      item.value = payload;
      await nextTick();
      if (item.value?.id === payload.id) dialog.value?.showModal();
    }),
  );
});
onUnmounted(() => listeners.forEach(async (off) => (await off)()));
</script>
<template>
  <dialog
    ref="dialog"
    aria-labelledby="review-title"
    @cancel.prevent="decide(false)"
    @keydown.stop
  >
    <template v-if="item">
      <h3 id="review-title">
        MCP 请求{{
          item.action === "reply_email"
            ? "回复"
            : item.action === "forward_email"
              ? "转发"
              : "发送"
        }}邮件
      </h3>
      <p>请核对实际收件人和完整正文。90 秒内未确认将自动拒绝。</p>
      <dl>
        <dt>发件人</dt>
        <dd>{{ item.from }}</dd>
        <dt>收件人</dt>
        <dd>{{ item.mail.to }}</dd>
        <dt>主题</dt>
        <dd>{{ item.mail.subject || "（无主题）" }}</dd>
      </dl>
      <iframe
        v-if="preview"
        title="回复正文及引用原文"
        sandbox=""
        :srcdoc="preview"
      ></iframe>
      <pre v-else>{{ item.mail.text }}</pre>
      <div>
        <button type="button" autofocus @click="decide(false)">拒绝</button
        ><button type="button" class="primary" @click="decide(true)">
          确认发送
        </button>
      </div>
    </template>
  </dialog>
</template>
<style scoped>
dialog {
  background: var(--form-bg);
  color: var(--text);
  width: min(590px, 90vw);
  padding: 24px;
  border: 0;
  border-radius: var(--dialog-radius);
  box-shadow: 0 15px 70px var(--shadow);
}
dialog:has(iframe) {
  width: min(880px, 92vw);
}
iframe {
  width: 100%;
  height: 50vh;
  min-height: 100px;
  margin: 16px 0;
  padding: 12px;
  border: 1px solid var(--line);
  border-radius: 10px;
  background: var(--form-bg);
}
dialog::backdrop {
  background: var(--overlay);
}
dialog[open] {
  display: flex;
  flex-direction: column;
  max-height: 90vh;
}
h3,
p,
dl,
dd,
pre {
  margin: 0;
}
p,
dt {
  color: var(--dim);
  font-size: 13px;
}
p {
  margin: 8px 0 16px;
}
dl {
  display: grid;
  grid-template-columns: 60px 1fr;
  gap: 8px;
  max-height: 25vh;
  overflow: auto;
  flex-shrink: 0;
}
dd,
pre {
  overflow-wrap: anywhere;
  unicode-bidi: plaintext;
}
pre {
  white-space: pre-wrap;
  overflow: auto;
  min-height: 90px;
  margin: 16px 0;
  padding: 16px;
  background: var(--field);
  border-radius: 10px;
  font: inherit;
  line-height: 1.6;
}
div {
  display: flex;
  justify-content: flex-end;
  gap: 10px;
}
h3 { font-size: 17px; }
button { min-height: 36px; border-radius: var(--control-radius); padding: 8px 16px; }
button:not(.primary) { background: var(--panel); }
button:not(.primary):hover { background: var(--hover); }
</style>
