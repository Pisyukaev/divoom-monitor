<script setup lang="ts">
import { ref, computed, watch, onUnmounted } from 'vue';
import { useI18n } from 'vue-i18n';

import { getDeviceScreens, getDialPreviews } from '../../api/times-gate';
import { PC_MONITOR_CLOCK_ID } from '../../constants';
import type { DeviceScreen, DialPreviews } from '../../types/screen';
import { renderDeviceScreen } from '../../utils/deviceScreenRender';

/**
 * The five screens as they are on the device now. Sources:
 * - the dials picked in the Divoom app, with previews from the Divoom cloud
 *   (`get_dial_previews`, src-tauri/src/dial_preview.rs): per-screen dials,
 *   and the whole-device dial ("normal dial") picked last;
 * - what this app sent over them: a picture or a live screen
 *   (`get_device_screens`, src-tauri/src/screen_state.rs).
 *
 * The cloud doesn't say which of the two dial modes is on, so the newer
 * event wins: the whole dial's pick time against the last change of the
 * per-screen dials seen here. Likewise a picture the app sent wins until a
 * dial is picked after it. What was seen is kept in localStorage
 * (`dial_state_<ip>`); on the first sight of a device only a whole dial
 * picked from then on is shown.
 *
 * Going back to the same set of per-screen dials changes nothing in the
 * cloud (nor in the device's answers), so it can't be noticed: the header has
 * a whole / per-screen switch, which counts as such an event.
 */
const props = defineProps<{ deviceIp: string }>();

const SCREEN_COUNT = 5;
const SCREENS_POLL_MS = 2000;
/** Each poll is three small cloud requests. */
const DIALS_POLL_MS = 5000;
const STATE_PREFIX = 'dial_state_';

const { t } = useI18n();

interface AppScreen {
  screen: DeviceScreen;
  picture: string | null;
  key: string;
  /** Date.now() when the app sent it. */
  sentAt: number;
}

interface DialState {
  /** Per screen: what the cloud reported, to notice changes. */
  keys: string[];
  /** Per screen: Date.now() when it last changed, 0 if never seen changing. */
  changedAt: number[];
  /** When the per-screen dials (or their set) last changed; first sight counts. */
  lcdChangedAt: number;
  independence: number;
}

function loadState(ip: string): DialState | null {
  try {
    return JSON.parse(localStorage.getItem(STATE_PREFIX + ip) ?? 'null');
  } catch {
    return null;
  }
}

/** Updates what was seen of the device's dials with a new cloud reading. */
function nextState(prev: DialState | null, previews: DialPreviews, now: number): DialState {
  const keys = Array.from({ length: SCREEN_COUNT }, (_, i) => {
    const p = previews.screens[i];
    // A new community picture keeps its ClockId: its preview tells it apart.
    return p ? `${p.clock_id}:${p.select_index}:${p.image?.length ?? 0}` : '';
  });
  if (!prev) {
    return { keys, changedAt: Array(SCREEN_COUNT).fill(0), lcdChangedAt: now, independence: previews.independence };
  }
  const changedAt = keys.map((k, i) => (k !== prev.keys[i] ? now : (prev.changedAt[i] ?? 0)));
  const changed = previews.independence !== prev.independence || keys.some((k, i) => k !== prev.keys[i]);
  return { keys, changedAt, lcdChangedAt: changed ? now : prev.lcdChangedAt, independence: previews.independence };
}

const appScreens = ref<(AppScreen | null)[]>(Array(SCREEN_COUNT).fill(null));
const dials = ref<DialPreviews | null>(null);
const dialState = ref<DialState | null>(null);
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
    const state = nextState(loadState(ip), previews, Date.now());
    localStorage.setItem(STATE_PREFIX + ip, JSON.stringify(state));
    dialState.value = state;
    dials.value = previews;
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

watch(
  () => props.deviceIp,
  (ip) => {
    clearTimeout(screensTimer);
    clearTimeout(dialsTimer);
    appScreens.value = Array(SCREEN_COUNT).fill(null);
    dials.value = null;
    dialState.value = loadState(ip);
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

function dialName(clockId: number, name?: string | null): string {
  return name || (clockId === PC_MONITOR_CLOCK_ID ? 'PC Monitor' : t('deviceScreens.dial', { id: clockId }));
}

/** The whole-device dial, if it was picked after the per-screen dials last changed. */
const wholeDial = computed(() => {
  const whole = dials.value?.whole;
  const state = dialState.value;
  return whole && state && whole.selected_at > state.lcdChangedAt ? whole : null;
});

type DialMode = 'whole' | 'screens';

/**
 * The header switch: says which mode the device is in when the app can't
 * tell. Choosing "per-screen" counts as a per-screen change now; choosing
 * "whole" moves the last per-screen change to just before the whole dial's pick.
 */
const dialMode = computed<DialMode>({
  get: () => (wholeDial.value ? 'whole' : 'screens'),
  set: (mode) => {
    const whole = dials.value?.whole;
    const state = dialState.value;
    if (!whole || !state) return;
    const lcdChangedAt = mode === 'whole'
      ? Math.min(state.lcdChangedAt, whole.selected_at - 1)
      : Math.max(Date.now(), whole.selected_at + 1);
    const next = { ...state, lcdChangedAt };
    localStorage.setItem(STATE_PREFIX + props.deviceIp, JSON.stringify(next));
    dialState.value = next;
  },
});

const tiles = computed<Tile[]>(() =>
  Array.from({ length: SCREEN_COUNT }, (_, i) => {
    const app = appScreens.value[i];
    const whole = wholeDial.value;
    const dial = dials.value?.screens[i];
    // When a dial was last put on this screen in the Divoom app.
    const dialChangedAt = whole ? whole.selected_at : (dialState.value?.changedAt[i] ?? 0);
    // A dial the app selected (PC Monitor, dials put back after a game) is
    // shown from the cloud like any other; the app only adds pictures.
    const appContent = app && app.screen.kind !== 'dial' ? app : null;

    if (appContent && !(dialChangedAt > appContent.sentAt)) {
      return {
        picture: appContent.picture,
        caption: appContent.screen.kind === 'live' ? t('deviceScreens.live') : t('deviceScreens.image'),
        placeholder: '',
      };
    }
    if (whole) {
      return { picture: whole.screens[i] ?? null, caption: whole.name, placeholder: t('deviceScreens.noPreview') };
    }
    if (dial && dial.clock_id) {
      // No cloud preview for PC Monitor: draw the values the app pushes.
      const pcFallback = !dial.image && app?.screen.kind === 'dial' && app.screen.clock_id === dial.clock_id
        ? app.picture
        : null;
      const caption = dial.select_index === 3
        ? t('deviceScreens.community')
        : dial.select_index === 1 && !dial.name
          ? t('deviceScreens.gallery')
          : dialName(dial.clock_id, dial.name);
      return {
        picture: dial.image ?? pcFallback,
        caption,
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
