<script setup lang="ts">
import { ref, computed, watch, onUnmounted } from 'vue';
import { useI18n } from 'vue-i18n';

import { getDeviceScreens, getDialNames, getDialPreviews } from '../../api/times-gate';
import { PC_MONITOR_CLOCK_ID } from '../../constants';
import type { DeviceScreen, DialPreview } from '../../types/screen';
import { renderDeviceScreen } from '../../utils/deviceScreenRender';

/**
 * The five screens as they are on the device now. Two sources:
 * - the dial selected on each screen (in the Divoom app), with its preview
 *   from the Divoom cloud (`get_dial_previews`, src-tauri/src/dial_preview.rs);
 * - what this app sent over it: a picture or a live screen
 *   (`get_device_screens`, src-tauri/src/screen_state.rs).
 * A picture the app sent covers the dial until the cloud reports a different
 * dial on that screen (picked in the Divoom app after the send).
 */
const props = defineProps<{ deviceIp: string }>();

const SCREEN_COUNT = 5;
const SCREENS_POLL_MS = 2000;
/** Each poll is two cloud requests; dials change rarely. */
const DIALS_POLL_MS = 15000;

const { t } = useI18n();

interface AppScreen {
  screen: DeviceScreen;
  picture: string | null;
  key: string;
  /** Date.now() when the app sent it. */
  sentAt: number;
}

interface DialState {
  ids: number[];
  /** Date.now() when the cloud first reported a different dial on each screen, 0 if not seen. */
  changedAt: number[];
}

/** Last seen dials per device, kept across page visits to notice changes. */
const dialStates = new Map<string, DialState>();
/**
 * Dial names are only needed for dials without a cloud preview. The catalogue
 * takes the cloud dozens of slow requests, so it is asked once per run and the
 * names are kept in localStorage.
 */
const NAMES_KEY = 'dial_names';
let namesRequested = false;

function storedNames(): Record<string, string> {
  try {
    return JSON.parse(localStorage.getItem(NAMES_KEY) ?? '{}');
  } catch {
    return {};
  }
}

const appScreens = ref<(AppScreen | null)[]>(Array(SCREEN_COUNT).fill(null));
const dials = ref<DialPreview[] | null>(null);
const changedAt = ref<number[]>(Array(SCREEN_COUNT).fill(0));
const names = ref<Record<string, string>>(storedNames());
const dialsLoading = ref(true);

function screenKey(screen: DeviceScreen): string {
  // Live values change without a new version.
  return screen.kind === 'live' ? `${screen.version}:${JSON.stringify(screen.texts)}` : String(screen.version);
}

let stopped = false;
let screensTimer: ReturnType<typeof setTimeout> | undefined;
let dialsTimer: ReturnType<typeof setTimeout> | undefined;
let screensSeq = 0;
let dialsSeq = 0;

async function refreshScreens() {
  const seq = ++screensSeq;
  const ip = props.deviceIp;
  try {
    const screens = await getDeviceScreens(ip);
    const now = Date.now();
    const next = await Promise.all(
      Array.from({ length: SCREEN_COUNT }, async (_, i): Promise<AppScreen | null> => {
        const screen = screens[i];
        if (!screen) return null;
        const key = screenKey(screen);
        const sentAt = now - screen.sent_ago_ms;
        const current = appScreens.value[i];
        if (current && current.key === key) return { ...current, screen, sentAt };
        let picture: string | null = null;
        try {
          picture = await renderDeviceScreen(screen);
        } catch (e) {
          console.error(`Failed to draw screen ${i} of ${ip}:`, e);
        }
        return { screen, picture, key, sentAt };
      }),
    );
    if (seq === screensSeq) appScreens.value = next;
  } catch (e) {
    console.error(`Failed to get screens of ${ip}:`, e);
  } finally {
    if (!stopped && seq === screensSeq) screensTimer = setTimeout(refreshScreens, SCREENS_POLL_MS);
  }
}

async function refreshDials() {
  const seq = ++dialsSeq;
  const ip = props.deviceIp;
  try {
    const previews = await getDialPreviews(ip);
    if (seq !== dialsSeq) return;
    const now = Date.now();
    const state = dialStates.get(ip);
    const ids = previews.map((p) => p.clock_id);
    const changed = Array.from({ length: SCREEN_COUNT }, (_, i) =>
      state && state.ids[i] !== ids[i] ? now : (state?.changedAt[i] ?? 0));
    dialStates.set(ip, { ids, changedAt: changed });
    dials.value = previews;
    changedAt.value = changed;
    if (previews.some((p) => p.clock_id && !p.image && !names.value[String(p.clock_id)])) loadNames();
  } catch (e) {
    // Offline or not in the cloud: only what the app sent is shown.
    console.error(`Failed to get dials of ${ip}:`, e);
  } finally {
    if (seq === dialsSeq) {
      dialsLoading.value = false;
      if (!stopped) dialsTimer = setTimeout(refreshDials, DIALS_POLL_MS);
    }
  }
}

async function loadNames() {
  if (namesRequested) return;
  namesRequested = true;
  try {
    // Merged: a category the cloud skipped this time keeps last run's names.
    const merged = { ...storedNames(), ...(await getDialNames()) };
    localStorage.setItem(NAMES_KEY, JSON.stringify(merged));
    names.value = merged;
  } catch (e) {
    console.error('Failed to get dial names:', e);
  }
}

watch(
  () => props.deviceIp,
  (ip) => {
    clearTimeout(screensTimer);
    clearTimeout(dialsTimer);
    appScreens.value = Array(SCREEN_COUNT).fill(null);
    const state = dialStates.get(ip);
    dials.value = null;
    changedAt.value = state?.changedAt ?? Array(SCREEN_COUNT).fill(0);
    dialsLoading.value = true;
    refreshScreens();
    refreshDials();
  },
  { immediate: true },
);

onUnmounted(() => {
  stopped = true;
  clearTimeout(screensTimer);
  clearTimeout(dialsTimer);
});

interface Tile {
  picture: string | null;
  caption: string;
  /** Text inside the screen when there is no picture. */
  placeholder: string;
}

function dialName(clockId: number): string {
  return names.value[String(clockId)]
    ?? (clockId === PC_MONITOR_CLOCK_ID ? 'PC Monitor' : t('deviceScreens.dial', { id: clockId }));
}

const tiles = computed<Tile[]>(() =>
  Array.from({ length: SCREEN_COUNT }, (_, i) => {
    const app = appScreens.value[i];
    const dial = dials.value?.[i];
    // A dial the app selected (PC Monitor, dials put back after a game) is
    // shown from the cloud like any other; the app only adds pictures.
    const appContent = app && app.screen.kind !== 'dial' ? app : null;

    if (appContent && !(changedAt.value[i] > appContent.sentAt)) {
      return {
        picture: appContent.picture,
        caption: appContent.screen.kind === 'live' ? t('deviceScreens.live') : t('deviceScreens.image'),
        placeholder: '',
      };
    }
    if (dial && dial.clock_id) {
      // No cloud preview for PC Monitor: draw the values the app pushes.
      const pcFallback = !dial.image && app?.screen.kind === 'dial' && app.screen.clock_id === dial.clock_id
        ? app.picture
        : null;
      return {
        picture: dial.image ?? pcFallback,
        caption: dialName(dial.clock_id),
        placeholder: t('deviceScreens.noPreview'),
      };
    }
    if (dial) {
      return { picture: null, caption: t('deviceScreens.empty'), placeholder: '' };
    }
    if (app) {
      // The cloud is not reachable: the app's own record is all there is.
      return {
        picture: app.picture,
        caption: app.screen.kind === 'dial' ? dialName(app.screen.clock_id ?? 0) : t('deviceScreens.image'),
        placeholder: t('deviceScreens.noPreview'),
      };
    }
    return {
      picture: null,
      caption: dialsLoading.value ? t('deviceScreens.loading') : t('deviceScreens.unknown'),
      placeholder: dialsLoading.value ? '…' : '?',
    };
  }));
</script>

<template>
  <section class="app-card device-now">
    <div class="app-card-header">
      <div>
        <div class="app-card-title">{{ t('deviceScreens.title') }}</div>
        <div class="app-muted hint">{{ t('deviceScreens.hint') }}</div>
      </div>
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
