<script setup lang="ts">
import { toRef } from 'vue';
import { useI18n } from 'vue-i18n';

import { useDeviceScreensNow } from '../../composables/useDeviceScreensNow';

/**
 * The "On the device now" strip above the device tabs. The pictures and how
 * they are chosen are in composables/useDeviceScreensNow.ts.
 */
const props = defineProps<{ deviceIp: string }>();

const { t } = useI18n();
const { tiles, dials, dialMode } = useDeviceScreensNow(toRef(props, 'deviceIp'));
</script>

<template>
  <section class="app-card device-now">
    <div class="app-card-header">
      <div>
        <div class="app-card-title">{{ t('deviceScreens.title') }}</div>
        <div class="app-muted hint">{{ t('deviceScreens.hint') }}</div>
      </div>
      <el-tooltip v-if="dials?.whole" :content="t('deviceScreens.modeHint')" placement="bottom">
        <el-segmented v-model="dialMode" size="small" :options="[
          { label: t('deviceScreens.modeWhole', { name: dials.whole.name }), value: 'whole' },
          { label: t('deviceScreens.modeScreens'), value: 'screens' },
        ]" />
      </el-tooltip>
    </div>
    <div class="app-card-body">
      <div class="strip">
        <figure v-for="(tile, i) in tiles" :key="i" class="screen">
          <div class="lcd">
            <img v-if="tile.picture" :src="tile.picture" :alt="tile.caption" draggable="false" />
            <div v-else class="lcd-empty">{{ tile.placeholder }}</div>
          </div>
          <figcaption>
            <span class="screen-n">{{ t('screenManager.screenN', { n: i + 1 }) }}</span>
            <span class="caption" :title="tile.caption">{{ tile.caption }}</span>
          </figcaption>
        </figure>
      </div>
    </div>
  </section>
</template>

<style scoped>
.hint {
  font-size: 13px;
  margin-top: 2px;
}


.strip {
  display: flex;
  justify-content: safe center;
  gap: 14px;
  padding: 18px;
  border-radius: var(--app-radius);
  background:
    radial-gradient(circle at 80% 0%, rgba(124, 124, 240, 0.14), transparent 55%),
    var(--app-screen-bezel);
  overflow-x: auto;
}

.screen {
  margin: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
}

.lcd {
  width: 96px;
  height: 96px;
  border-radius: 10px;
  overflow: hidden;
  background: #000;
  box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.08);
}

.lcd img {
  display: block;
  width: 100%;
  height: 100%;
  /* The LCD's pixels, sharp. */
  image-rendering: pixelated;
}

.lcd-empty {
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 8px;
  box-sizing: border-box;
  text-align: center;
  font-size: 12px;
  color: rgba(255, 255, 255, 0.45);
  background-color: #111216;
  background-image: radial-gradient(rgba(255, 255, 255, 0.07) 1px, transparent 1.3px);
  background-size: 8px 8px;
}

figcaption {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 2px;
  font-size: 12px;
  color: rgba(255, 255, 255, 0.85);
  width: 104px;
  text-align: center;
}

.caption {
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: rgba(255, 255, 255, 0.5);
  font-size: 11px;
}

.screen-n {
  font-weight: 500;
}
</style>
