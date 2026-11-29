<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue';
import { useRoute } from 'vue-router';
import { useI18n } from 'vue-i18n';
import { ElMessage } from 'element-plus';
import { open } from '@tauri-apps/plugin-dialog';
import { Document, Monitor, VideoPlay } from '@element-plus/icons-vue';

import SettingRow from '../components/ui/SettingRow.vue';
import { getDota2Setup, installDota2GsiConfig } from '../api/dota2';
import {
  loadDota2Settings,
  restoreDeviceScreens,
  saveDota2Settings,
  showGameScreens,
  useDota2,
} from '../composables/useDota2';
import type { Dota2Setup } from '../types/dota2';
import { buildDota2Screens, SAMPLE_GAME, SAMPLE_HERO_NAME } from '../utils/dota2Screens';
import { parseDeviceIp } from '../utils/device';
import { renderScreen } from '../utils/screenRender';

const { t } = useI18n();
const route = useRoute();
const { status, showing } = useDota2();

const deviceIp = computed(() => parseDeviceIp(route.params.id as string));

const enabled = ref(deviceIp.value ? loadDota2Settings(deviceIp.value).enabled : false);
watch(enabled, (value) => {
  if (deviceIp.value) saveDota2Settings(deviceIp.value, { enabled: value });
});

const setup = ref<Dota2Setup | null>(null);
const installing = ref(false);
const sending = ref(false);

const inMatch = computed(() => !!status.value?.connected && !!status.value.game.active);
const isShowing = computed(() => !!deviceIp.value && showing.value.includes(deviceIp.value));

const gameStatus = computed(() => {
  if (status.value?.error) return { type: 'danger', label: t('games.statusServerError') } as const;
  if (inMatch.value) return { type: 'success', label: t('games.statusInMatch') } as const;
  if (status.value?.connected) return { type: 'primary', label: t('games.statusConnected') } as const;
  return { type: 'info', label: t('games.statusWaiting') } as const;
});

async function loadSetup() {
  try {
    setup.value = await getDota2Setup();
  } catch (e) {
    console.error('[Dota 2] setup check failed', e);
  }
}

async function install(dotaPath?: string) {
  installing.value = true;
  try {
    const file = await installDota2GsiConfig(dotaPath);
    ElMessage.success(t('games.configInstalled', { file }));
    await loadSetup();
  } catch (e) {
    ElMessage.error(t('games.configError', { error: String(e) }));
  } finally {
    installing.value = false;
  }
}

async function chooseFolder() {
  const folder = await open({ directory: true, title: t('games.chooseFolderTitle') });
  if (typeof folder === 'string') await install(folder);
}

async function toggleDeviceScreens() {
  if (!deviceIp.value) return;
  sending.value = true;
  try {
    if (isShowing.value) await restoreDeviceScreens(deviceIp.value);
    else await showGameScreens(deviceIp.value);
  } finally {
    sending.value = false;
  }
}

// Preview: the current match, or a sample one.
const previews = ref<string[]>([]);
let renderSeq = 0;

async function renderPreviews() {
  const seq = ++renderSeq;
  const game = inMatch.value && status.value ? status.value.game : SAMPLE_GAME;
  const values = inMatch.value && status.value ? status.value.values : undefined;
  const heroName = values?.dota_hero ?? SAMPLE_HERO_NAME;
  const screens = buildDota2Screens(game, heroName);
  const rendered = await Promise.all(
    screens.map((s) => renderScreen(s.config, { paint: s.paint, values }).then((r) => r.dataUrl)),
  );
  if (seq === renderSeq) previews.value = rendered;
}

watch(() => [inMatch.value, status.value?.values, status.value?.game], renderPreviews, { deep: true });

const screenTitles = computed(() => [
  t('games.screenHero'),
  t('games.screenGold'),
  t('games.screenItems'),
  t('games.screenKda'),
  t('games.screenMatch'),
]);

let setupTimer: number | undefined;
onMounted(() => {
  loadSetup();
  renderPreviews();
  // Dota may be installed or the config removed while the page is open.
  setupTimer = window.setInterval(loadSetup, 15000);
});
onUnmounted(() => window.clearInterval(setupTimer));
</script>

<template>
  <div class="games">
    <section class="app-card">
      <div class="app-card-header">
        <div class="title-row">
          <span class="dota-mark" aria-hidden="true">D2</span>
          <span class="app-card-title">Dota 2</span>
        </div>
        <el-tag :type="gameStatus.type" effect="light" round>{{ gameStatus.label }}</el-tag>
      </div>

      <div class="app-card-body">
        <el-alert v-if="status?.error" type="error" :title="status.error" show-icon :closable="false" />

        <SettingRow :icon="Monitor" :title="t('games.autoSwitch')" :description="t('games.autoSwitchDesc')">
          <el-switch v-model="enabled" :disabled="!deviceIp" />
        </SettingRow>

        <SettingRow :icon="Document" :title="t('games.config')" :description="setup?.dota_path
          ? t('games.configFound', { path: setup.dota_path })
          : t('games.configNotFound')">
          <el-tag v-if="setup?.config_installed" type="success" effect="light" round>
            {{ t('games.installed') }}
          </el-tag>
          <el-button v-if="setup?.dota_path" :type="setup.config_installed ? 'default' : 'primary'"
            :plain="!setup.config_installed" :loading="installing" @click="install()">
            {{ setup.config_installed ? t('games.reinstall') : t('games.install') }}
          </el-button>
          <el-button :loading="installing && !setup?.dota_path" @click="chooseFolder">
            {{ t('games.chooseFolder') }}
          </el-button>
        </SettingRow>

        <p class="app-muted hint">{{ t('games.restartHint') }}</p>
      </div>
    </section>

    <section class="app-card">
      <div class="app-card-header">
        <span class="app-card-title">{{ t('games.screens') }}</span>
        <el-button :icon="VideoPlay" :type="isShowing ? 'default' : 'primary'" plain :loading="sending"
          :disabled="!deviceIp || (inMatch && enabled)" @click="toggleDeviceScreens">
          {{ isShowing ? t('games.restoreScreens') : t('games.showOnDevice') }}
        </el-button>
      </div>
      <div class="app-card-body">
        <p class="app-muted preview-note">
          {{ inMatch ? t('games.previewLive') : t('games.previewSample') }}
        </p>
        <div class="preview-strip">
          <figure v-for="(title, i) in screenTitles" :key="i" class="preview">
            <div class="lcd">
              <img v-if="previews[i]" :src="previews[i]" :alt="title" draggable="false" />
            </div>
            <figcaption>{{ i + 1 }}. {{ title }}</figcaption>
          </figure>
        </div>
      </div>
    </section>
  </div>
</template>

<style scoped>
.games {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.title-row {
  display: flex;
  align-items: center;
  gap: 10px;
}

.dota-mark {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  border-radius: 7px;
  background: linear-gradient(135deg, #b8261b, #5c0d08);
  color: #fff;
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 0.02em;
}

.hint {
  margin: 4px 0 0 48px;
  font-size: 12.5px;
}

.preview-note {
  margin: 0 0 14px;
  font-size: 12.5px;
}

.preview-strip {
  display: grid;
  grid-template-columns: repeat(5, minmax(0, 1fr));
  gap: 14px;
}

.preview {
  margin: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-width: 0;
}

.lcd {
  aspect-ratio: 1;
  border-radius: 10px;
  overflow: hidden;
  background: #000;
  box-shadow: 0 0 0 4px var(--app-screen-bezel), 0 8px 20px rgba(0, 0, 0, 0.2);
}

.lcd img {
  width: 100%;
  height: 100%;
  display: block;
  image-rendering: pixelated;
}

figcaption {
  font-size: 12.5px;
  color: var(--el-text-color-secondary);
  text-align: center;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

@media (max-width: 760px) {
  .preview-strip {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
}
</style>
