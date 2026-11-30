<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import { Brush, MagicStick, Sunny, SwitchButton } from '@element-plus/icons-vue';

import SettingRow from '../ui/SettingRow.vue';
import { reportWriteFailure } from '../../composables/useDeviceStatus';
import {
  AMBIENT_EFFECTS,
  DEFAULT_AMBIENT_LIGHT,
  effectUsesColor,
  getAmbientLight,
  setAmbientLight,
  type AmbientLight,
} from '../../utils/ambientLight';

const props = defineProps<{ deviceIp: string }>();
const { t } = useI18n();

/** What PixelHub last set (the device can't report it). */
const light = ref<AmbientLight>({ ...DEFAULT_AMBIENT_LIGHT });
const everSet = ref(false);

watch(
  () => props.deviceIp,
  (ip) => {
    const saved = ip ? getAmbientLight(ip) : null;
    everSet.value = saved !== null;
    light.value = { ...(saved ?? DEFAULT_AMBIENT_LIGHT) };
  },
  { immediate: true },
);

// One send at a time; changes made meanwhile are sent once it ends.
let sending = false;
let pending = false;

async function apply(change: Partial<AmbientLight>) {
  light.value = { ...light.value, ...change };
  if (sending) {
    pending = true;
    return;
  }
  sending = true;
  try {
    do {
      pending = false;
      const next = { ...light.value };
      try {
        await setAmbientLight(props.deviceIp, next);
        everSet.value = true;
      } catch (error) {
        // Go back to what the device was last given, unless another change came since.
        if (!pending) light.value = { ...(getAmbientLight(props.deviceIp) ?? DEFAULT_AMBIENT_LIGHT) };
        reportWriteFailure(props.deviceIp, error);
      }
    } while (pending);
  } finally {
    sending = false;
  }
}

// el-slider's `change` reports its modelValue, so it needs a two-way binding.
const brightness = computed({
  get: () => light.value.brightness,
  set: (v: number) => {
    light.value.brightness = v;
  },
});

const effectOptions = computed(() =>
  AMBIENT_EFFECTS.map(({ name, usesColor }, value) => ({
    value,
    label: t(`control.lightEffects.${name}`),
    usesColor,
  })),
);
const usesColor = computed(() => effectUsesColor(light.value.effect));
</script>

<template>
  <section class="app-card">
    <div class="app-card-header">
      <span class="app-card-title">{{ t('control.light') }}</span>
    </div>
    <div class="app-card-body">
      <div class="hint app-muted">{{ everSet ? t('control.lightUnknown') : t('control.lightNeverSet') }}</div>
      <SettingRow :icon="SwitchButton" :title="t('control.lightPower')" :description="t('control.lightPowerDesc')">
        <el-switch :model-value="light.on" @change="(v) => apply({ on: Boolean(v) })" />
      </SettingRow>
      <SettingRow :icon="Sunny" :title="t('control.lightBrightness')" stacked>
        <div class="brightness">
          <el-slider v-model="brightness" :min="0" :max="100" :step="5" :disabled="!light.on"
            :format-tooltip="(v: number) => `${v}%`"
            @change="(v) => apply({ brightness: Array.isArray(v) ? v[0] : v })" />
          <span class="brightness-value">{{ light.brightness }}%</span>
        </div>
      </SettingRow>
      <SettingRow :icon="MagicStick" :title="t('control.lightEffect')">
        <el-select :model-value="light.effect" :disabled="!light.on" class="effect"
          @change="(v: number) => apply({ effect: v })">
          <el-option v-for="o in effectOptions" :key="o.value" :value="o.value" :label="o.label">
            <!-- Inline styles: the dropdown is teleported out of this component's scoped CSS. -->
            <span :style="{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '12px' }">
              {{ o.label }}
              <span v-if="o.usesColor" :title="t('control.lightColorDesc')" :style="{
                width: '10px', height: '10px', borderRadius: '50%', flexShrink: 0,
                background: light.color, boxShadow: '0 0 0 1px var(--el-border-color-darker)',
              }" />
            </span>
          </el-option>
        </el-select>
      </SettingRow>
      <SettingRow :icon="Brush" :title="t('control.lightColor')"
        :description="usesColor ? t('control.lightColorDesc') : t('control.lightColorUnused')">
        <el-color-picker :model-value="light.color" :disabled="!light.on || !usesColor"
          :predefine="['#ffffff', '#ff0000', '#ff8000', '#ffe000', '#00ff00', '#00e0ff', '#0040ff', '#a000ff']"
          @change="(v: string | null) => v && apply({ color: v.toLowerCase() })" />
      </SettingRow>
    </div>
  </section>
</template>

<style scoped>
.hint {
  font-size: 12px;
  margin-bottom: 8px;
}

.brightness {
  display: flex;
  align-items: center;
  gap: 16px;
}

.brightness .el-slider {
  flex: 1;
}

.brightness-value {
  min-width: 44px;
  text-align: right;
  font-variant-numeric: tabular-nums;
  font-weight: 600;
}

.effect {
  width: 200px;
}
</style>
