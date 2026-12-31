<script setup lang="ts">
import { vModalFocus } from "./modalFocus";
import { ref } from "vue";
import { X } from "lucide-vue-next";
import { fonts, sizes, loadSignature, type Signature } from "./signature";
const props = defineProps<{
  config: Signature;
  writing: boolean;
  hasSignature: boolean;
  save: (value: Signature, apply: boolean) => Promise<void>;
}>();
const emit = defineEmits<{ close: []; remove: [] }>();
const s = ref({ ...props.config });
const saving = ref(false);
const error = ref("");
async function submit(apply: boolean) {
  if (saving.value) return;
  if (!s.value.text.trim()) {
    error.value = "请填写签名内容。无需自动签名时，可取消下方勾选。";
    return;
  }
  saving.value = true;
  try {
    await props.save(loadSignature(JSON.stringify(s.value), ""), apply);
    emit("close");
  } catch (e) {
    error.value = String(e);
  } finally {
    saving.value = false;
  }
}
</script>
<template>
  <div
    v-modal-focus class="overlay top" role="dialog" aria-modal="true" aria-label="邮件签名"
    @click.self="!saving && emit('close')"
    @keydown.esc.prevent="!saving && emit('close')"
  >
    <form
      class="signature-panel"
      aria-label="邮件签名"
      @submit.prevent="submit(false)"
    >
      <header>
        <h2>邮件签名</h2>
        <b />
        <button
          type="button"
          title="关闭签名设置"
          :disabled="saving"
          @click="emit('close')"
        >
          <X />
        </button>
      </header>
      <div class="signature-scroll">
      <fieldset :disabled="saving">
        <label
          >签名内容
          <textarea
            v-model="s.text"
            rows="4"
            maxlength="3000"
            placeholder="姓名、公司、联系方式，可换行"
          />
        </label>
        <div class="pair">
          <label
            >字体
            <select v-model="s.font">
              <option
                v-for="[name, label] in fonts"
                :key="name"
                :value="name"
                :style="{ fontFamily: name }"
              >
                {{ label }}
              </option>
            </select>
          </label>
          <label
            >字号
            <select v-model="s.size">
              <option v-for="n in sizes" :key="n" :value="n">{{ n }} px</option>
            </select>
          </label>
        </div>
        <div class="line">
          <label class="choice"
            ><input type="checkbox" v-model="s.line" />签名分隔线</label
          >
          <input
            type="range"
            min="60"
            max="600"
            step="10"
            aria-label="横线长度"
            v-model.number="s.width"
            :disabled="!s.line"
          />
          <small>{{ s.width }} px</small>
          <input
            type="color"
            aria-label="横线颜色"
            v-model="s.color"
            :disabled="!s.line"
          />
        </div>
        <small>签名预览</small>
        <div class="sample">
          <hr
            v-if="s.line"
            :style="{ width: s.width + 'px', borderTopColor: s.color }"
          />
          <div :style="{ fontFamily: s.font, fontSize: s.size + 'px' }">
            {{ s.text }}
          </div>
        </div>
        <div class="line">
          <strong>自动添加</strong>
          <label class="choice"
            ><input type="checkbox" v-model="s.compose" />新邮件</label
          >
          <label class="choice"
            ><input type="checkbox" v-model="s.reply" />回复</label
          >
          <label class="choice"
            ><input type="checkbox" v-model="s.forward" />转发</label
          >
        </div>
        <small v-if="writing"
          >可在正文中直接修改本封签名。应用到本封会替换现有签名，或在光标处插入。</small
        >
        <div v-if="error" role="alert">{{ error }}</div>
      </fieldset>
      </div>
      <fieldset :disabled="saving" class="line signature-actions">
          <button v-if="hasSignature" type="button" @click="emit('remove')">
            移除本封签名
          </button>
          <b />
          <button type="submit" :class="{ primary: !writing }">
            保存为默认
          </button>
          <button
            type="button"
            class="primary"
            v-if="writing"
            @click="submit(true)"
          >
            保存并应用
          </button>
      </fieldset>
    </form>
  </div>
</template>
<style scoped>
.signature-panel {
  width: min(570px, 94vw);
}
fieldset {
  gap: 14px;
}
.choice {
  display: flex;
  align-items: center;
  white-space: nowrap;
}
input[type="checkbox"] {
  width: auto;
  accent-color: var(--blue);
}
input[type="range"] {
  flex: 1;
  padding: 0;
  accent-color: var(--blue);
}
input[type="color"] {
  width: 42px;
  height: 30px;
  padding: 3px;
}
.sample {
  padding: 16px;
  border: 1px solid var(--line);
  border-radius: 8px;
  max-height: 140px;
  overflow: auto;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  line-height: 1.55;
}
.sample hr {
  max-width: 100%;
  margin: 0 auto 8px 0;
  border: 0;
  border-top: 1px solid;
}
small {
  color: var(--dim);
}
[role="alert"] {
  color: var(--danger);
}
.signature-panel { overflow: hidden; }
.signature-panel header { flex: none; }
.signature-scroll { overflow: auto; min-height: 0; }
.signature-scroll textarea { min-height: 88px; height: 100px; }
.signature-actions { flex: none; flex-direction: row; padding: 12px 18px; border-top: 1px solid var(--line); }
.sample { flex-shrink: 0; background: var(--field); }
.choice input { margin: 0; accent-color: var(--primary); }
</style>
