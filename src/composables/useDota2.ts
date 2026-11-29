import { ref } from 'vue';

import { getDota2Status, getLiveScreenIdle, selectLcdClock } from '../api/dota2';
import { getLcdInfo } from '../api/system';
import { selectedIndependence } from '../types/system';
import type { Dota2Game, Dota2Status } from '../types/dota2';
import type { ScreenConfigs } from '../types/screen';
import {
  buildDota2Screens,
  SAMPLE_GAME,
  SAMPLE_HERO_NAME,
  type GameScreen,
} from '../utils/dota2Screens';
import { sendScreen } from '../utils/screenRender';
import { pausePcMonitor, resumePcMonitor } from './usePcMonitorSend';

/**
 * Switches Times Gate screens to the Dota 2 screens while a match is on.
 *
 * The webview polls the GSI state from Rust (dota2.rs). When a match starts
 * on a device with the integration enabled, the dials it shows are noted
 * (`dota2_restore_<ip>`, so a restart mid-game can still restore them), PC
 * Monitor is paused and the five game screens are sent. During the match only
 * screens whose background changed (hero, items, team) are re-sent; the
 * numbers are refreshed by the device. When the match ends, saved screen
 * configs are re-sent, other screens get their dial back, and PC Monitor resumes.
 */

const SETTINGS_PREFIX = 'dota2_';
const RESTORE_PREFIX = 'dota2_restore_';
const DIALS_PREFIX = 'dota2_dials_';
const PC_MONITOR_CLOCK_ID = 625;
const POLL_MS = 1000;
const IDLE_CHECK_MS = 5000;
/** The device polls each value every 2 s; this much silence means it lost the screen. */
const LOST_AFTER_SECONDS = 15;

export interface Dota2Settings {
  enabled: boolean;
}

interface DialSnapshot {
  device_id: number;
  lcd_independence: number;
  clocks: number[];
}

interface Session {
  signatures: string[];
  /** Started with "Show on device"; kept until a match ends or it is restored. */
  manual: boolean;
  /** When `deviceLostScreens` last asked Rust. */
  checkedAt: number;
}

const status = ref<Dota2Status | null>(null);
/** IPs that show the game screens now. */
const showing = ref<string[]>([]);

const sessions = new Map<string, Session>();
const busy = new Set<string>();
let timer: number | undefined;

function readJson<T>(key: string): T | null {
  try {
    const raw = localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as T) : null;
  } catch {
    return null;
  }
}

export function loadDota2Settings(ip: string): Dota2Settings {
  return readJson<Dota2Settings>(`${SETTINGS_PREFIX}${ip}`) ?? { enabled: false };
}

export function saveDota2Settings(ip: string, settings: Dota2Settings): void {
  localStorage.setItem(`${SETTINGS_PREFIX}${ip}`, JSON.stringify(settings));
}

function enabledIps(): string[] {
  const ips: string[] = [];
  for (let i = 0; i < localStorage.length; i++) {
    const key = localStorage.key(i);
    if (!key?.startsWith(SETTINGS_PREFIX) || key.startsWith(RESTORE_PREFIX) || key.startsWith(DIALS_PREFIX)) {
      continue;
    }
    const ip = key.slice(SETTINGS_PREFIX.length);
    if (ip && loadDota2Settings(ip).enabled) ips.push(ip);
  }
  return ips;
}

function pendingRestoreIps(): string[] {
  const ips: string[] = [];
  for (let i = 0; i < localStorage.length; i++) {
    const key = localStorage.key(i);
    if (key?.startsWith(RESTORE_PREFIX)) ips.push(key.slice(RESTORE_PREFIX.length));
  }
  return ips;
}

function screensFor(game: Dota2Game, values: Record<string, string>): GameScreen[] {
  return buildDota2Screens(game, values.dota_hero && values.dota_hero !== '--' ? values.dota_hero : '');
}

async function sendGameScreen(ip: string, screen: GameScreen): Promise<boolean> {
  try {
    await sendScreen(ip, screen.config, screen.paint);
    return true;
  } catch (error) {
    console.error(`[Dota 2] Failed to send screen ${screen.config.screenIndex} to ${ip}:`, error);
    return false;
  }
}

/**
 * Marks the device as showing game screens (`dota2_restore_<ip>`, kept across
 * restarts) and notes its dials. The dials come from the Divoom cloud, which
 * sometimes doesn't answer; the last good reading is kept in `dota2_dials_<ip>`
 * so the screens can still be put back then.
 */
async function snapshotDials(ip: string): Promise<void> {
  const key = `${RESTORE_PREFIX}${ip}`;
  // Kept from before a restart in the middle of a match.
  if (localStorage.getItem(key)) return;
  localStorage.setItem(key, '{}');
  try {
    const info = await getLcdInfo(ip);
    const independence = selectedIndependence(info);
    if (independence) {
      const dials: DialSnapshot = {
        device_id: info.device_id,
        lcd_independence: independence.lcd_independence,
        clocks: independence.lcd_list.map((lcd) => lcd.lcd_clock_id),
      };
      localStorage.setItem(`${DIALS_PREFIX}${ip}`, JSON.stringify(dials));
    }
  } catch (error) {
    console.error(`[Dota 2] Could not read the dials of ${ip}; the last known ones will be restored:`, error);
  }
}

async function start(ip: string, game: Dota2Game, values: Record<string, string>, manual: boolean) {
  await snapshotDials(ip);
  pausePcMonitor(ip);
  const screens = screensFor(game, values);
  const signatures: string[] = [];
  for (const screen of screens) {
    // A screen that failed is retried on the next poll.
    signatures.push((await sendGameScreen(ip, screen)) ? screen.signature : '');
  }
  sessions.set(ip, { signatures, manual, checkedAt: Date.now() });
  showing.value = [...sessions.keys()];
}

/**
 * True if the device stopped polling a game screen's values: it no longer
 * shows them (it rebooted, or something else took the screen), so all game
 * screens are sent again. Checked every IDLE_CHECK_MS.
 */
async function deviceLostScreens(ip: string, session: Session): Promise<boolean> {
  if (Date.now() - session.checkedAt < IDLE_CHECK_MS) return false;
  session.checkedAt = Date.now();
  try {
    const idle = await getLiveScreenIdle(ip);
    return idle.some((seconds) => seconds !== null && seconds > LOST_AFTER_SECONDS);
  } catch {
    return false;
  }
}

async function update(ip: string, session: Session, game: Dota2Game, values: Record<string, string>) {
  if (await deviceLostScreens(ip, session)) {
    console.warn(`[Dota 2] ${ip} stopped fetching the game screens; sending them again`);
    session.signatures = [];
  }
  const screens = screensFor(game, values);
  for (const [i, screen] of screens.entries()) {
    if (session.signatures[i] === screen.signature) continue;
    if (await sendGameScreen(ip, screen)) session.signatures[i] = screen.signature;
  }
}

/** Puts back what the device showed before the game screens. */
async function restore(ip: string) {
  sessions.delete(ip);
  showing.value = [...sessions.keys()];

  const snapshot = readJson<Partial<DialSnapshot>>(`${DIALS_PREFIX}${ip}`);
  const configs = readJson<ScreenConfigs>(`screen_configs_${encodeURIComponent(ip)}`) ?? {};
  const hasConfig = (i: number) => !!configs[i] && (!!configs[i].image || configs[i].texts.length > 0);
  // Checked on a Times Gate (2026-11-27, webcam): selecting the dial a screen
  // already has does nothing, so the game picture stays. Switching one screen
  // to another dial and back makes the device redraw its dials on all screens.
  // Dials first, since redrawing them replaces every screen; then saved configs.
  if (snapshot?.clocks && snapshot.device_id != null && snapshot.lcd_independence != null) {
    const { device_id: deviceId, lcd_independence: independence, clocks } = snapshot;
    let redrawn = false;
    for (let i = 0; i < 5; i++) {
      if (hasConfig(i) || !clocks[i]) continue;
      try {
        if (!redrawn) {
          const other = clocks.find((c) => c && c !== clocks[i]) ?? PC_MONITOR_CLOCK_ID;
          await selectLcdClock(ip, deviceId, independence, i, other);
          redrawn = true;
        }
        await selectLcdClock(ip, deviceId, independence, i, clocks[i]);
      } catch (error) {
        console.error(`[Dota 2] Failed to restore the dial of screen ${i} of ${ip}:`, error);
      }
    }
  }
  for (let i = 0; i < 5; i++) {
    if (!hasConfig(i)) continue;
    try {
      await sendScreen(ip, { ...configs[i], screenIndex: i });
    } catch (error) {
      console.error(`[Dota 2] Failed to restore screen ${i} of ${ip}:`, error);
    }
  }
  localStorage.removeItem(`${RESTORE_PREFIX}${ip}`);
  await resumePcMonitor(ip);
}

/** Runs `task` for a device unless one is already running for it. */
async function exclusive(ip: string, task: () => Promise<void>) {
  if (busy.has(ip)) return;
  busy.add(ip);
  try {
    await task();
  } finally {
    busy.delete(ip);
  }
}

async function tick() {
  let current: Dota2Status;
  try {
    current = await getDota2Status();
  } catch {
    return;
  }
  status.value = current;
  const playing = current.connected && current.game.active;
  const enabled = enabledIps();

  for (const ip of enabled) {
    const session = sessions.get(ip);
    if (playing && session) {
      session.manual = false;
      void exclusive(ip, () => update(ip, session, current.game, current.values));
    } else if (playing) {
      void exclusive(ip, () => start(ip, current.game, current.values, false));
    } else if (session && !session.manual) {
      void exclusive(ip, () => restore(ip));
    }
  }
  // Disabled mid-game, or screens left over from before a restart.
  const leftovers = new Set([...sessions.keys(), ...pendingRestoreIps()]);
  for (const ip of leftovers) {
    const session = sessions.get(ip);
    if (enabled.includes(ip) && (playing || session?.manual)) continue;
    void exclusive(ip, () => restore(ip));
  }
}

/** Starts watching for matches; called once from App.vue. */
export function startDota2Watcher(): void {
  if (timer !== undefined) return;
  void tick();
  timer = window.setInterval(tick, POLL_MS);
}

/** Sends the game screens now (with the current or empty values), until `restoreDeviceScreens`. */
export async function showGameScreens(ip: string): Promise<void> {
  const current = status.value ?? (await getDota2Status());
  // Without a match the backgrounds show a sample hero and items; the values read "--".
  const inGame = current.connected && current.game.active;
  const game = inGame ? current.game : SAMPLE_GAME;
  const values = inGame ? current.values : { dota_hero: SAMPLE_HERO_NAME };
  await exclusive(ip, () => start(ip, game, values, true));
}

export async function restoreDeviceScreens(ip: string): Promise<void> {
  await exclusive(ip, () => restore(ip));
}

/** The device moved to another IP (useDeviceMoves.ts); its saved state already moved with it. */
export function forgetDota2Device(ip: string): void {
  if (!sessions.delete(ip)) return;
  showing.value = [...sessions.keys()];
}

export function useDota2() {
  return { status, showing };
}

// Dev only: an edit re-runs this module; stop the old poller and start the new one.
if (import.meta.hot) {
  import.meta.hot.dispose((data) => {
    data.running = timer !== undefined;
    window.clearInterval(timer);
  });
  if (import.meta.hot.data.running) startDota2Watcher();
}
