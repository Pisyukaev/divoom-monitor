<script setup lang="ts">
import { ref, computed, onMounted } from 'vue';
import { useI18n } from 'vue-i18n';
import { Odometer } from '@element-plus/icons-vue';
import type { InputInstance } from 'element-plus';
import {
  TEXT_ALIGNMENT_OPTIONS,
  FONT_OPTIONS,
  DEVICE_FONTS,
  LIVE_VALUES,
  MIN_TEXT_SIZE,
  MAX_TEXT_SIZE,
} from '../../constants';
import {
  SCREEN_SIZE,
  deviceFont,
  isLiveText,
  realignText,
  textAlignment,
  textFont,
  textSize,
} from '../../utils/screenRender';
import type { TextElement as TextElementType } from '../../types/screen';

/** Settings of one text on a screen; every change is applied at once. */
const { t } = useI18n();

const props = defineProps<{
  text: TextElementType;
  /** Focus the text field and select its content when shown (a text just added). */
  autofocus?: boolean;
}>();

const emit = defineEmits<{
  'update:text': [text: TextElementType];
}>();

/** Values shown in the form; older configs' font/alignment/size are shown as they are drawn. */
const current = computed<TextElementType>(() => ({
  ...props.text,
  font: textFont(props.text.font),
  fontSize: textSize(props.text),
  alignment: textAlignment(props.text.alignment),
  deviceFont: deviceFont(props.text.deviceFont),
}));

/** Drawn and updated by the device itself (see utils/screenRender.ts). */
const isLive = computed(() => isLiveText(current.value));

function placeholderOf(key: string): string {
  return `{${key}}`;
}

function insertValue(key: string) {
  change('content', current.value.content + placeholderOf(key));
}

/** A new alignment keeps the text where it is; only how it grows changes. */
function changeAlignment(alignment: number) {
  emit('update:text', realignText(current.value, alignment));
}

function change<K extends keyof TextElementType>(key: K, value: TextElementType[K] | null | undefined) {
  if (value === null || value === undefined) return;
  emit('update:text', { ...current.value, [key]: value });
}

const input = ref<InputInstance | null>(null);

onMounted(() => {
  if (!props.autofocus) return;
  input.value?.focus();
  input.value?.select();
});
</script>

<template>
  <div class="text-editor">
    <div class="row">
      <el-input ref="input" :model-value="current.content" :placeholder="t('textElement.textContent')" maxlength="511"
        @update:model-value="(v: string) => change('content', v)" />
      <el-color-picker :model-value="current.color" @update:model-value="(v) => change('color', v?.toUpperCase())" />
      <el-dropdown trigger="click" @command="insertValue">
        <el-button :icon="Odometer">{{ t('textElement.insertValue') }}</el-button>
        <template #dropdown>
          <el-dropdown-menu>
            <el-dropdown-item v-for="value in LIVE_VALUES" :key="value.key" :command="value.key">
              <span>{{ t(`liveValue.${value.labelKey}`) }}</span>
              <code class="placeholder">{{ placeholderOf(value.key) }}</code>
            </el-dropdown-item>
          </el-dropdown-menu>
        </template>
      </el-dropdown>
    </div>

    <div class="grid">
      <label v-if="isLive" class="field wide">
        <span class="app-muted label">{{ t('textElement.deviceFont') }}</span>
        <el-select :model-value="current.deviceFont" @update:model-value="(v: number) => change('deviceFont', v)">
          <el-option v-for="font in DEVICE_FONTS" :key="font.value" :value="font.value"
            :label="font.noteKey ? `${font.value} — ${t(`textElement.${font.noteKey}`)}` : String(font.value)" />
        </el-select>
      </label>
      <template v-else>
        <label class="field">
          <span class="app-muted label">{{ t('textElement.font') }}</span>
          <el-select :model-value="current.font" @update:model-value="(v: number) => change('font', v)">
            <el-option v-for="font in FONT_OPTIONS" :key="font.value" :label="font.label" :value="font.value"
              :style="{ fontFamily: font.family }" />
          </el-select>
        </label>
        <label class="field">
          <span class="app-muted label">{{ t('textElement.fontSize') }}</span>
          <el-input-number :model-value="current.fontSize" :min="MIN_TEXT_SIZE" :max="MAX_TEXT_SIZE"
            controls-position="right" @update:model-value="(v) => change('fontSize', v)" />
        </label>
      </template>
      <label class="field">
        <span class="app-muted label">{{ t('textElement.positionX') }}</span>
        <el-input-number :model-value="current.x" :min="0" :max="SCREEN_SIZE - 1" controls-position="right"
          @update:model-value="(v) => change('x', v)" />
      </label>
      <label class="field">
        <span class="app-muted label">{{ t('textElement.positionY') }}</span>
        <el-input-number :model-value="current.y" :min="0" :max="SCREEN_SIZE - 1" controls-position="right"
          @update:model-value="(v) => change('y', v)" />
      </label>
      <!-- The device draws live values from the left only. -->
      <label v-if="!isLive" class="field wide">
        <span class="app-muted label">{{ t('textElement.alignment') }}</span>
        <el-segmented :model-value="current.alignment" :options="TEXT_ALIGNMENT_OPTIONS.map((o) => ({
          label: t(`textElement.${o.labelKey}`), value: o.value,
        }))" @change="changeAlignment" />
      </label>
    </div>

    <p class="app-muted note">{{ isLive ? t('textElement.liveNote') : t('textElement.drawNote') }}</p>
  </div>
</template>

<style scoped>
.text-editor {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.row {
  display: flex;
  gap: 8px;
  align-items: center;
}

.row :deep(.el-color-picker),
.row :deep(.el-dropdown) {
  flex-shrink: 0;
}

.grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px 12px;
}

.field {
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-width: 0;
}

.field.wide {
  grid-column: 1 / -1;
}

.field :deep(.el-input-number),
.field :deep(.el-select),
.field :deep(.el-segmented) {
  width: 100%;
}

.label {
  font-size: 12px;
}

.placeholder {
  margin-left: 12px;
  font-size: 11px;
  opacity: 0.6;
}

.note {
  margin: 0;
  font-size: 12px;
}
</style>
