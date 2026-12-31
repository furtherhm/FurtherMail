<script setup lang="ts">
import type { useUpdates } from "./useUpdates";
defineProps<{ update: ReturnType<typeof useUpdates>; pending: boolean }>();
const mb = (bytes: number) => (bytes / 1048576).toFixed(1) + " MB";
</script>
<template>
  <div class="prefs-group">
    <div class="line">
      <strong>FurtherMail {{ update.version }}</strong
      ><b />
      <button
        type="button"
        :disabled="
          ['checking', 'downloading', 'installing'].includes(update.phase)
        "
        @click="update.check()"
      >
        {{ update.phase === "checking" ? "正在检查…" : "检查更新" }}
      </button>
    </div>
    <label class="check"
      ><input type="checkbox" role="switch" v-model="update.automatic" />启动时检查更新</label
    >
    <label class="check"
      ><input
        type="checkbox" role="switch"
        v-model="update.preload"
        :disabled="!update.automatic"
      />启动检查发现新版时自动下载，安装前询问我</label
    >
    <small
      >从 GitHub Releases 获取正式版。检查更新不会上传邮件或账户信息。</small
    >
  </div>
  <div v-if="update.release" class="prefs-group">
    <strong>新版本 {{ update.release.version }}</strong>
    <div class="release-notes">
      {{ update.release.notes || "此版本没有更新说明。" }}
    </div>
    <button
      v-if="update.phase === 'available'"
      type="button"
      class="primary"
      @click="update.download"
    >
      下载更新
    </button>
    <template v-if="update.phase === 'downloading'">
      <progress
        :value="update.progress.total ? update.progress.received : undefined"
        :max="update.progress.total || 1"
      />
      <div class="line">
        {{ mb(update.progress.received) }}
        <template v-if="update.progress.total">
          / {{ mb(update.progress.total) }} ·
          {{
            Math.floor(
              (update.progress.received * 100) / update.progress.total,
            )
          }}%</template
        >
        <b /><button type="button" @click="update.cancel">取消下载</button>
      </div>
    </template>
    <template v-if="update.phase === 'ready'">
      <small
        >签名验证通过。{{
          pending ? "请先保存其他设置页的更改。" : "退出应用后需重新下载。"
        }}</small
      >
      <button
        type="button"
        class="primary"
        :disabled="pending"
        @click="update.install"
      >
        安装并重启
      </button>
    </template>
    <small v-if="update.phase === 'installing'">正在安装，请勿退出…</small>
  </div>
  <small v-if="update.phase === 'current'" role="status"
    >当前已是最新版本。</small
  >
  <div v-if="update.error" role="alert" class="update-error">
    {{ update.error }}
  </div>
</template>
<style scoped>
.release-notes,
.update-error {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  line-height: 1.6;
  user-select: text;
}
.release-notes {
  max-height: 145px;
  overflow: auto;
  color: var(--dim);
}
.update-error {
  color: var(--danger, #cf4545);
}
progress {
  width: 100%;
  accent-color: var(--blue);
}
small {
  white-space: normal;
}
</style>
