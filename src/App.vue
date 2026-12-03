<script setup lang="ts">
import { onMounted, watch } from 'vue';
import { RouterView } from 'vue-router';
import { useI18n } from 'vue-i18n';
import AppSidebar from './components/layout/AppSidebar.vue';
import AddDeviceDialog from './components/layout/AddDeviceDialog.vue';
import { setTrayLabels } from './api/common';
import { sendConfigsToAllDevices } from './composables/useAutoSendConfig';
import { startPcMonitorForAllDevices } from './composables/usePcMonitorSend';
import { startDota2Watcher } from './composables/useDota2';
import { startDeviceStatusWatch } from './composables/useDeviceStatus';
import { syncLocalTokens } from './utils/localToken';
import { prepareScreenImages } from './utils/screenImages';

const { t, locale } = useI18n();

// The tray menu is built in Rust with the fallback (Russian) labels.
watch(locale, () => setTrayLabels(t('tray.show'), t('tray.quit')), { immediate: true });

onMounted(async () => {
  // Copies pictures that older configs keep as file paths; removes unused copies.
  prepareScreenImages();
  // Tokens must reach the backend before the first device requests.
  await syncLocalTokens();
  startPcMonitorForAllDevices();
  sendConfigsToAllDevices();
  startDota2Watcher();
  startDeviceStatusWatch();
});
</script>

<template>
  <div class="shell">
    <AppSidebar />
    <AddDeviceDialog />
    <main class="shell-main">
      <RouterView v-slot="{ Component, route: currentRoute }">
        <component :is="Component" v-if="Component" />
        <div v-else class="no-route">
          <p>{{ t('app.routeNotFound', { path: currentRoute.path }) }}</p>
        </div>
      </RouterView>
    </main>
  </div>
</template>

<style scoped>
.shell {
  display: flex;
  height: 100vh;
  overflow: hidden;
  background: var(--el-bg-color-page);
}

.shell-main {
  flex: 1;
  min-width: 0;
  overflow-y: auto;
}

.no-route {
  padding: 40px;
  text-align: center;
}
</style>
