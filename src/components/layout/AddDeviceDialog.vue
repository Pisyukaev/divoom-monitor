<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { useRouter } from 'vue-router';
import { useI18n } from 'vue-i18n';
import { ElMessage } from 'element-plus';

import { DEVICE_MODELS } from '../../constants';
import { getDeviceRouteId, useDevices } from '../../composables/useDevices';

const { t } = useI18n();
const router = useRouter();
const { addDialogVisible, addDeviceByIp } = useDevices();

const ip = ref('');
const model = ref<string>(DEVICE_MODELS[0]);
const name = ref('');
const isAdding = ref(false);
const error = ref('');

const IPV4 = /^(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)(\.(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)){3}$/;
const trimmedIp = computed(() => ip.value.trim());
const ipValid = computed(() => IPV4.test(trimmedIp.value));

watch(addDialogVisible, (visible) => {
  if (visible) error.value = '';
});

async function submit() {
  if (!ipValid.value || isAdding.value) return;
  isAdding.value = true;
  error.value = '';
  try {
    const result = await addDeviceByIp(trimmedIp.value, model.value, name.value);
    if (result.status === 'unreachable') {
      error.value = t('addDevice.unreachable', { ip: trimmedIp.value });
      return;
    }
    ElMessage.success(
      result.status === 'exists' ? t('addDevice.exists', { name: result.device.name }) : t('addDevice.added', { name: result.device.name })
    );
    addDialogVisible.value = false;
    ip.value = '';
    name.value = '';
    router.push(`/device/${getDeviceRouteId(result.device)}`);
  } finally {
    isAdding.value = false;
  }
}
</script>

<template>
  <el-dialog v-model="addDialogVisible" :title="t('addDevice.title')" width="440px" align-center>
    <p class="app-muted hint">{{ t('addDevice.hint') }}</p>
    <el-form label-position="top" @submit.prevent="submit">
      <el-form-item :label="t('addDevice.ip')" :error="ip && !ipValid ? t('addDevice.ipInvalid') : ''">
        <el-input v-model="ip" placeholder="192.168.1.42" class="app-mono" autofocus clearable />
      </el-form-item>
      <el-form-item :label="t('addDevice.model')">
        <el-select v-model="model" class="full-width">
          <el-option v-for="m in DEVICE_MODELS" :key="m" :label="m" :value="m" />
        </el-select>
        <div class="field-hint">{{ t('addDevice.modelHint') }}</div>
      </el-form-item>
      <el-form-item :label="t('addDevice.name')">
        <el-input v-model="name" :placeholder="model" clearable />
      </el-form-item>
    </el-form>
    <el-alert v-if="error" :title="error" type="error" :closable="false" show-icon />
    <template #footer>
      <el-button @click="addDialogVisible = false">{{ t('common.cancel') }}</el-button>
      <el-button type="primary" :loading="isAdding" :disabled="!ipValid" @click="submit">
        {{ isAdding ? t('addDevice.checking') : t('addDevice.add') }}
      </el-button>
    </template>
  </el-dialog>
</template>

<style scoped>
.hint {
  margin: 0 0 16px;
  font-size: 13px;
}

.full-width {
  width: 100%;
}

.field-hint {
  width: 100%;
  margin-top: 4px;
  font-size: 12px;
  line-height: 1.4;
  color: var(--el-text-color-secondary);
}
</style>
