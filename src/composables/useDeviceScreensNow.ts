import { computed, onUnmounted, ref, shallowRef, watch, type Ref } from 'vue';
import { useI18n } from 'vue-i18n';

import { getDeviceScreens, getDialPreviews } from '../api/times-gate';
import { PC_MONITOR_CLOCK_ID } from '../constants';
import type { DeviceScreen, DialPreviews, WholeDial } from '../types/screen';
import { renderDeviceScreen } from '../utils/deviceScreenRender';

/**
 * The five Times Gate screens as they are on the device now, for the
 * "On the device now" strip and the home device cards. Sources:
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
 * cloud (nor in the device's answers), so it can't be noticed: `dialMode`
 * lets the user say so, which counts as such an event.
 *
 * State is shared per device and polled while at least one component uses
 * it, so moving from a home card to the device page shows the same pictures
 * at once.
 */

export const SCREEN_COUNT = 5;
const SCREENS_POLL_MS = 2000;
/** Each poll is three small cloud requests. */
const DIALS_POLL_MS = 5000;
const STATE_PREFIX = 'dial_state_';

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

function saveState(ip: string, state: DialState) {
  localStorage.setItem(STATE_PREFIX + ip, JSON.stringify(state));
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

function screenKey(screen: DeviceScreen): string {
  // Live values change without a new version.
  return screen.kind === 'live' ? `${screen.version}:${JSON.stringify(screen.texts)}` : String(screen.version);
}

/** One device's state and polling, shared by every component that shows it. */
class DeviceFeed {
  readonly appScreens = ref<(AppScreen | null)[]>(Array(SCREEN_COUNT).fill(null));
  readonly dials = ref<DialPreviews | null>(null);
  readonly dialState = ref<DialState | null>(null);
  readonly dialsLoading = ref(true);

  private users = 0;
  private screensTimer: ReturnType<typeof setTimeout> | undefined;
  private dialsTimer: ReturnType<typeof setTimeout> | undefined;
  private screensSeq = 0;
  private dialsSeq = 0;

  constructor(readonly ip: string) {
    this.dialState.value = loadState(ip);
  }

  acquire() {
    if (this.users++ === 0) {
      this.refreshScreens();
      this.refreshDials();
    }
  }

  release() {
    if (--this.users > 0) return;
    clearTimeout(this.screensTimer);
    clearTimeout(this.dialsTimer);
    // Results still on the way are dropped.
    this.screensSeq++;
    this.dialsSeq++;
  }

  setState(state: DialState) {
    saveState(this.ip, state);
    this.dialState.value = state;
  }

  private async refreshScreens() {
    const seq = ++this.screensSeq;
    try {
      const screens = await getDeviceScreens(this.ip);
      const now = Date.now();
      const next = await Promise.all(
        Array.from({ length: SCREEN_COUNT }, async (_, i): Promise<AppScreen | null> => {
          const screen = screens[i];
          if (!screen) return null;
          const key = screenKey(screen);
          const sentAt = now - screen.sent_ago_ms;
          const current = this.appScreens.value[i];
          if (current && current.key === key) return { ...current, screen, sentAt };
          let picture: string | null = null;
          try {
            picture = await renderDeviceScreen(screen);
          } catch (e) {
            console.error(`Failed to draw screen ${i} of ${this.ip}:`, e);
          }
          return { screen, picture, key, sentAt };
        }),
      );
      if (seq === this.screensSeq) this.appScreens.value = next;
    } catch (e) {
      console.error(`Failed to get screens of ${this.ip}:`, e);
    } finally {
      if (seq === this.screensSeq) {
        this.screensTimer = setTimeout(() => this.refreshScreens(), SCREENS_POLL_MS);
      }
    }
  }

  private async refreshDials() {
    const seq = ++this.dialsSeq;
    try {
      const previews = await getDialPreviews(this.ip);
      if (seq !== this.dialsSeq) return;
      this.setState(nextState(loadState(this.ip), previews, Date.now()));
      this.dials.value = previews;
    } catch (e) {
      // Offline or not in the cloud: only what the app sent is shown.
      console.error(`Failed to get dials of ${this.ip}:`, e);
    } finally {
      if (seq === this.dialsSeq) {
        this.dialsLoading.value = false;
        this.dialsTimer = setTimeout(() => this.refreshDials(), DIALS_POLL_MS);
      }
    }
  }
}

const feeds = new Map<string, DeviceFeed>();

function feedFor(ip: string): DeviceFeed {
  let feed = feeds.get(ip);
  if (!feed) {
    feed = new DeviceFeed(ip);
    feeds.set(ip, feed);
  }
  return feed;
}

export interface ScreenTile {
  picture: string | null;
  caption: string;
  /** Text inside the screen when there is no picture. */
  placeholder: string;
}

export type DialMode = 'whole' | 'screens';

export function useDeviceScreensNow(ip: Ref<string>) {
  const { t } = useI18n();
  // shallowRef: a deep ref would unwrap the feed's own refs.
  const feed = shallowRef<DeviceFeed>(feedFor(ip.value));

  watch(
    ip,
    (next, prev) => {
      if (prev !== undefined) feed.value.release();
      feed.value = feedFor(next);
      feed.value.acquire();
    },
    { immediate: true },
  );
  onUnmounted(() => feed.value.release());

  const dials = computed(() => feed.value.dials.value);

  function dialName(clockId: number, name?: string | null): string {
    return name || (clockId === PC_MONITOR_CLOCK_ID ? 'PC Monitor' : t('deviceScreens.dial', { id: clockId }));
  }

  /** The whole-device dial, if it was picked after the per-screen dials last changed. */
  const wholeDial = computed<WholeDial | null>(() => {
    const whole = feed.value.dials.value?.whole;
    const state = feed.value.dialState.value;
    return whole && state && whole.selected_at > state.lcdChangedAt ? whole : null;
  });

  /**
   * Which mode the device is in, for when the app can't tell. Choosing
   * "per-screen" counts as a per-screen change now; choosing "whole" moves the
   * last per-screen change to just before the whole dial's pick.
   */
  const dialMode = computed<DialMode>({
    get: () => (wholeDial.value ? 'whole' : 'screens'),
    set: (mode) => {
      const whole = feed.value.dials.value?.whole;
      const state = feed.value.dialState.value;
      if (!whole || !state) return;
      const lcdChangedAt = mode === 'whole'
        ? Math.min(state.lcdChangedAt, whole.selected_at - 1)
        : Math.max(Date.now(), whole.selected_at + 1);
      feed.value.setState({ ...state, lcdChangedAt });
    },
  });

  const tiles = computed<ScreenTile[]>(() =>
    Array.from({ length: SCREEN_COUNT }, (_, i) => {
      const app = feed.value.appScreens.value[i];
      const whole = wholeDial.value;
      const dial = feed.value.dials.value?.screens[i];
      const loading = feed.value.dialsLoading.value;
      // When a dial was last put on this screen in the Divoom app.
      const dialChangedAt = whole ? whole.selected_at : (feed.value.dialState.value?.changedAt[i] ?? 0);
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
        caption: loading ? t('deviceScreens.loading') : t('deviceScreens.unknown'),
        placeholder: loading ? '…' : '?',
      };
    }));

  return { tiles, dials, wholeDial, dialMode };
}
