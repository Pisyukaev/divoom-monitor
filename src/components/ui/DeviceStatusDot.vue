<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';

import { useDeviceStatus } from '../../composables/useDeviceStatus';

const props = defineProps<{
  ip: string | null | undefined;
  /** Shows the status text next to the dot. */
  label?: boolean;
}>();

const { t } = useI18n();
const status = useDeviceStatus(() => props.ip);

const CLASSES = {
  online: 'is-online',
  token_required: 'is-warning',
  unreachable: 'is-offline',
  unknown: '',
} as const;

const text = computed(() => t(`deviceStatus.${status.value}`));
</script>

<template>
  <el-tooltip :content="text" :disabled="label" placement="right">
    <span class="device-status" :class="{ 'with-label': label }">
      <span class="app-status-dot" :class="CLASSES[status]" :aria-label="text" role="img" />
      <span v-if="label">{{ text }}</span>
    </span>
  </el-tooltip>
</template>

<style scoped>
.device-status {
  display: inline-flex;
  align-items: center;
  flex-shrink: 0;
}

.device-status.with-label {
  gap: 6px;
}
</style>
