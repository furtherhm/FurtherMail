<script setup lang="ts">
import { Copy, RefreshCw } from "lucide-vue-next";
import { invoke } from "@tauri-apps/api/core";
import { onMounted, ref } from "vue";

type Config = {
  enabled: boolean;
  read: boolean;
  search: boolean;
  contacts: boolean;
  attachments: boolean;
  drafts: boolean;
  flags: boolean;
  sending: "off" | "confirm" | "direct";
};
type Status = {
  config: Config;
  running: boolean;
  url: string;
  error: string;
  log: { time: number; tool: string; ok: boolean }[];
};
const permissions = [
  ["read", "读取邮件与文件夹"],
  ["search", "搜索邮件"],
  ["contacts", "读取联系人"],
  ["attachments", "读取附件"],
  ["drafts", "创建并同步草稿"],
  ["flags", "更改已读与星标"],
] as const;
const state = ref<Status>();
const busy = ref(false);
const notice = ref("");
const error = ref("");
const request = <T,>(op: string, p: object = {}) =>
  invoke<T>("request", { op, p });

async function run(op = "mcp_status", change: Partial<Config> = {}) {
  if (busy.value) return;
  busy.value = true;
  error.value = notice.value = "";
  try {
    state.value = await request<Status>(op, {
      ...state.value?.config,
      ...change,
    });
    if (op === "mcp_rotate")
      notice.value = "令牌已重置，请重新复制客户端配置。";
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}
const props = defineProps<{
  ask: (title: string, message: string, ok: string, danger: boolean) => Promise<boolean>;
}>();
async function sending(e: Event) {
  const el = e.target as HTMLSelectElement;
  const sending = el.value as Config["sending"];
  el.value = state.value!.config.sending;
  if (sending === "direct" && !(await props.ask("允许直接发送邮件？",
    "持有令牌的程序将能以你的名义发送邮件，发送前不再询问。", "允许直接发送", true))) return;
  await run("mcp_save", { sending });
}
async function rotate() {
  if (await props.ask("重置访问令牌？", "旧令牌将立即失效。请在所有客户端更新配置。", "重置令牌", true))
    await run("mcp_rotate");
}
async function copy(kind: string) {
  error.value = notice.value = "";
  try {
    const token = await request<string>("mcp_token");
    const url = state.value!.url;
    const headers = { Authorization: "Bearer " + token };
    const value =
      kind === "Codex"
        ? '[mcp_servers.furthermail]\nurl = "' +
          url +
          '"\nhttp_headers = { Authorization = "Bearer ' +
          token +
          '" }\ntool_timeout_sec = 240'
        : kind === "Claude Code"
          ? JSON.stringify(
              { mcpServers: { furthermail: { type: "http", url, headers } } },
              null,
              2,
            )
          : token;
    await navigator.clipboard.writeText(value);
    notice.value = kind + " 已复制，内容含私密令牌，请勿分享或提交到仓库。";
  } catch (e) {
    error.value = String(e);
  }
}
onMounted(() => run());
</script>
<template>
  <p v-if="error" role="alert">{{ error }}</p>
  <fieldset
    v-if="state"
    class="mcp-settings"
    :disabled="busy"
    aria-label="MCP 服务设置"
  >
    <div class="prefs-group">
      <label class="check">
        <strong>启用本机 MCP 服务</strong>
        <input
          type="checkbox"
          role="switch"
          :checked="state.config.enabled"
          @change="run('mcp_save', { enabled: !state.config.enabled })"
        />
      </label>
      <div class="mcp-line endpoint">
        <code>{{ state.url }}</code>
        <span role="status" :class="{ online: state.running }">{{
          state.running ? "运行中" : state.error ? "启动失败" : "未运行"
        }}</span>
      </div>
      <div v-if="state.error" class="mcp-line">
        <p role="alert">{{ state.error }}</p>
        <button type="button" @click="run('mcp_save')">重试</button>
      </div>
    </div>
    <p class="caption">
      仅允许本机连接。请只连接可信客户端，邮件内容可能会发送给云端模型。
    </p>

    <div class="prefs-group">
      <div class="mcp-line">
        <strong>客户端配置</strong>
        <div class="mcp-actions">
          <button
            v-for="kind in ['Codex', 'Claude Code']"
            :key="kind"
            type="button"
            :disabled="!state.running"
            @click="copy(kind)"
          >
            <Copy aria-hidden="true" />复制 {{ kind }} 配置
          </button>
        </div>
      </div>
      <div class="mcp-line divider">
        <span>访问令牌</span>
        <div class="mcp-actions">
          <button
            type="button"
            :disabled="!state.running"
            @click="copy('令牌')"
          >
            复制令牌
          </button>
          <button type="button" @click="rotate">重置令牌…</button>
        </div>
      </div>
    </div>
    <p v-if="notice" class="caption" role="status">{{ notice }}</p>
    <p v-else class="caption">配置包含私密令牌，请保存在个人配置文件中。</p>

    <h3>访问权限</h3>
    <div class="prefs-group">
      <div class="permissions">
        <label v-for="[key, title] in permissions" :key="key" class="check">
          {{ title }}
          <input
            type="checkbox"
            role="switch"
            :checked="state.config[key]"
            :disabled="
              !state.config.read &&
              ['search', 'attachments', 'flags'].includes(key)
            "
            @change="run('mcp_save', { [key]: !state.config[key] })"
          />
        </label>
      </div>
      <label class="mcp-line divider"
        >发送策略
        <select :value="state.config.sending" @change="sending">
          <option value="off">禁止发送</option>
          <option value="confirm">每次发送前确认</option>
          <option value="direct">允许直接发送</option>
        </select>
      </label>
    </div>
    <p v-if="state.config.sending === 'direct'" class="caption" role="alert">
      持有令牌的程序无需确认即可发信。
    </p>
    <p class="caption">权限立即生效。变更后请刷新客户端工具列表。</p>

    <details
      class="mcp-log"
      @toggle="($event.target as HTMLDetailsElement).open && run()"
    >
      <summary>本次运行记录</summary>
      <div class="mcp-line">
        <p>{{ state.log.length ? "仅保留最近 100 条记录" : "暂无工具调用" }}</p>
        <button type="button" @click="run()">
          <RefreshCw aria-hidden="true" />刷新
        </button>
      </div>
      <div v-for="(item, i) in state.log" :key="i" class="log-item">
        <time>{{ new Date(item.time * 1000).toLocaleString() }}</time>
        <code>{{ item.tool }}</code>
        <span>{{ item.ok ? "成功" : "未完成" }}</span>
      </div>
    </details>
  </fieldset>
</template>
<style scoped>
fieldset.mcp-settings {
  padding: 0;
  gap: 12px;
  container-type: inline-size;
}
.mcp-settings .prefs-group {
  gap: 8px;
  padding: 11px 16px;
}
.mcp-line,
.mcp-settings .check,
.mcp-actions {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 14px;
}
.mcp-line,
.mcp-actions {
  flex-wrap: wrap;
}
.mcp-actions {
  gap: 6px;
}
.mcp-settings .check {
  min-height: 26px;
}
.mcp-settings .divider {
  border-top: 1px solid var(--line);
  padding-top: 8px;
}
.endpoint,
p,
.log-item {
  margin: 0;
  color: var(--dim);
  font-size: 13px;
  line-height: 1.55;
}
code {
  font:
    13px ui-monospace,
    "SFMono-Regular",
    Consolas,
    monospace;
  user-select: text;
  overflow-wrap: anywhere;
}
.endpoint span {
  margin-left: auto;
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
.endpoint span::before {
  content: "";
  border-radius: 50%;
  background: var(--icon-muted);
  width: 7px;
  height: 7px;
}
.endpoint .online::before {
  background: #28ad56;
}
.caption {
  margin: -7px 4px 0;
}
[role="alert"] {
  color: var(--danger);
}
p[role="status"] {
  color: var(--blue);
}
h3,
summary {
  margin: 0;
  font-size: 14px;
  font-weight: 600;
}
h3 {
  margin: 2px 0 -5px 4px;
}
.mcp-settings button {
  padding: 5px 8px;
  gap: 5px;
  font-size: 13px;
  color: var(--blue);
}
.mcp-settings button:disabled {
  color: var(--dim);
  opacity: 0.68;
  background: transparent;
}
.mcp-settings button svg {
  width: 14px;
  height: 14px;
}
.permissions {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 10px 36px;
}
.mcp-settings select {
  width: auto;
  max-width: 100%;
  font-size: 13px;
  padding: 6px 10px;
}
.mcp-log {
  border-top: 1px solid var(--line);
  padding: 0 4px;
}
summary {
  cursor: pointer;
  padding: 12px 0;
}
.log-item {
  display: grid;
  grid-template-columns: 1.2fr 1fr auto;
  align-items: center;
  gap: 8px;
  padding: 8px 0;
  border-top: 1px solid var(--line);
  font-variant-numeric: tabular-nums;
}
.mcp-settings :focus-visible {
  outline: 2px solid var(--blue);
  outline-offset: 3px;
}
@container (max-width: 455px) {
  .permissions {
    grid-template-columns: 1fr;
  }
  .mcp-actions {
    justify-content: flex-start;
  }
}
</style>
