<script setup lang="ts">
import { toRef } from 'vue';

import { useDeviceScreensNow } from '../../composables/useDeviceScreensNow';

/** The five screens of a Times Gate as they are now, small, for its home card. */
const props = defineProps<{ deviceIp: string }>();

const { tiles } = useDeviceScreensNow(toRef(props, 'deviceIp'));
</script>

<template>
  <div class="card-screens">
    <span v-for="(tile, i) in tiles" :key="i" class="card-screen" :title="tile.caption">
      <img v-if="tile.picture" :src="tile.picture" :alt="tile.caption" draggable="false" />
    </span>
  </div>
</template>

<style scoped>
.card-screens {
  display: flex;
  gap: 6px;
}

.card-screen {
  width: 46px;
  height: 46px;
  border-radius: 6px;
  overflow: hidden;
  background-color: #1a1c22;
  background-image: radial-gradient(rgba(255, 255, 255, 0.14) 1px, transparent 1.2px);
  background-size: 6px 6px;
  box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.06);
}

.card-screen img {
  display: block;
  width: 100%;
  height: 100%;
  /* The LCD's pixels, sharp. */
  image-rendering: pixelated;
}
</style>
