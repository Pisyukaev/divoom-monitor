import { ref } from 'vue';

import {
  getLcdInfo,
  activatePcMonitor,
  startPcMonitor,
  stopPcMonitor,
  getPcMonitorStatus,
} from '../api/system';
import { selectedIndependence, type PcMonitorStatus } from '../types/system';

const STORAGE_KEY_PREFIX = 'pc_monitor_';
const ACTIVATION_MAX_RETRIES = 3;
const ACTIVATION_RETRY_DELAY_MS = 3000;

export interface PcMonitorSettings {
  lcdIndex: number;
  enabled: boolean;
  /** Mount point of the disk to show; absent (or gone) = the fullest disk. */
  disk?: string;
}

/**
 * Per device IP: the metrics loop's status (pc_monitor.rs). Refreshed by
 * `refreshPcMonitorStatus`, which the PC Monitor page calls while shown.
 */
export const pcMonitorStatus = ref<Record<string, PcMonitorStatus>>({});

export async function refreshPcMonitorStatus(): Promise<void> {
  try {
    pcMonitorStatus.value = await getPcMonitorStatus();
  } catch (err) {
    console.error('[PC Monitor] Could not read the status:', err);
  }
}

export function savePcMonitorSettings(
  deviceIp: string,
  settings: PcMonitorSettings
): void {
  localStorage.setItem(
    `${STORAGE_KEY_PREFIX}${deviceIp}`,
    JSON.stringify(settings)
  );
}

export function loadPcMonitorSettings(
  deviceIp: string
): PcMonitorSettings | null {
  const stored = localStorage.getItem(`${STORAGE_KEY_PREFIX}${deviceIp}`);
  if (!stored) return null;

  try {
    return JSON.parse(stored) as PcMonitorSettings;
  } catch {
    return null;
  }
}

function getAllSavedPcMonitorEntries(): {
  ip: string;
  settings: PcMonitorSettings;
}[] {
  const entries: { ip: string; settings: PcMonitorSettings }[] = [];

  for (let i = 0; i < localStorage.length; i++) {
    const key = localStorage.key(i);
    if (!key?.startsWith(STORAGE_KEY_PREFIX)) continue;

    const ip = key.slice(STORAGE_KEY_PREFIX.length);
    if (!ip) continue;

    try {
      const settings = JSON.parse(
        localStorage.getItem(key)!
      ) as PcMonitorSettings;
      entries.push({ ip, settings });
    } catch {
      // skip malformed entries
    }
  }

  return entries;
}

/**
 * Starts pushing metrics to the device from Rust (pc_monitor.rs), with the disk
 * from the saved settings. If the loop already runs, it takes the new settings
 * and sends at once at the normal interval, even after failed sends.
 */
export async function startPcMonitorLoop(deviceIp: string, lcdIndex: number): Promise<void> {
  try {
    await startPcMonitor(deviceIp, lcdIndex, loadPcMonitorSettings(deviceIp)?.disk);
  } catch (err) {
    console.error(`[PC Monitor] Could not start the metrics loop for ${deviceIp}:`, err);
  }
  await refreshPcMonitorStatus();
}

export async function stopPcMonitorLoop(deviceIp: string): Promise<void> {
  try {
    await stopPcMonitor(deviceIp);
  } catch (err) {
    console.error(`[PC Monitor] Could not stop the metrics loop for ${deviceIp}:`, err);
  }
  await refreshPcMonitorStatus();
}

/** Whether the metrics loop runs for the device, as last read from Rust. */
export function isPcMonitorRunning(deviceIp: string): boolean {
  return !!pcMonitorStatus.value[deviceIp]?.running;
}

/**
 * Activation needs the cloud's DeviceId and LcdIndependence (`get_lcd_info`).
 * The last ones that worked are kept per IP, so PC Monitor also starts while
 * the cloud is unavailable (moved with the device's other settings, deviceIps.ts).
 */
const LCD_DIAL_KEY_PREFIX = 'lcd_independence_';

interface LcdDial {
  device_id: number;
  lcd_independence: number;
}

export function rememberLcdDial(ip: string, deviceId: number, lcdIndependence: number): void {
  const dial: LcdDial = { device_id: deviceId, lcd_independence: lcdIndependence };
  localStorage.setItem(`${LCD_DIAL_KEY_PREFIX}${ip}`, JSON.stringify(dial));
}

function loadLcdDial(ip: string): LcdDial | null {
  try {
    const dial = JSON.parse(localStorage.getItem(`${LCD_DIAL_KEY_PREFIX}${ip}`) ?? 'null');
    return typeof dial?.device_id === 'number' && typeof dial?.lcd_independence === 'number' ? dial : null;
  } catch {
    return null;
  }
}

/** The dial to activate PC Monitor on: from the cloud, else the last one that worked. */
async function lcdDialFor(ip: string): Promise<LcdDial | null> {
  try {
    const info = await getLcdInfo(ip);
    const independence = selectedIndependence(info);
    return independence ? { device_id: info.device_id, lcd_independence: independence.lcd_independence } : null;
  } catch (err) {
    const saved = loadLcdDial(ip);
    if (!saved) throw err;
    console.warn(`[PC Monitor] No dial info from the cloud for ${ip}, using the saved one:`, err);
    return saved;
  }
}

async function activateWithRetry(
  ip: string,
  lcdIndex: number
): Promise<boolean> {
  for (let attempt = 0; attempt <= ACTIVATION_MAX_RETRIES; attempt++) {
    try {
      console.log(
        `[PC Monitor] Activating PC monitor on ${ip}, screen ${lcdIndex} (attempt ${attempt + 1})`
      );
      const dial = await lcdDialFor(ip);
      if (dial) {
        await activatePcMonitor(ip, dial.device_id, dial.lcd_independence, lcdIndex);
        rememberLcdDial(ip, dial.device_id, dial.lcd_independence);
        console.log(
          `[PC Monitor] Activated ClockId 625 on ${ip}, screen ${lcdIndex}`
        );
        return true;
      }
    } catch (err) {
      console.error(
        `[PC Monitor] Activation attempt ${attempt + 1} failed for ${ip}:`,
        err
      );
    }

    if (attempt < ACTIVATION_MAX_RETRIES) {
      await new Promise((resolve) =>
        setTimeout(resolve, ACTIVATION_RETRY_DELAY_MS)
      );
    }
  }
  return false;
}

export async function startPcMonitorForAllDevices(): Promise<void> {
  const entries = getAllSavedPcMonitorEntries();

  const tasks = entries
    .filter(({ settings }) => settings.enabled)
    .map(async ({ ip, settings }) => {
      const activated = await activateWithRetry(ip, settings.lcdIndex);
      if (!activated) {
        console.error(
          `[PC Monitor] All activation attempts failed for ${ip}, skipping metrics loop`
        );
        return;
      }

      console.log(
        `[PC Monitor] Auto-starting metrics send to ${ip}, screen ${settings.lcdIndex}`
      );
      // A game may have taken the screens over while activating, or the
      // device may have moved to another IP (useDeviceMoves.ts).
      if (!isPcMonitorPaused(ip) && loadPcMonitorSettings(ip)?.enabled) {
        await startPcMonitorLoop(ip, settings.lcdIndex);
      }
    });

  await Promise.allSettled(tasks);
}

/** Devices whose PC Monitor screen is replaced for now (e.g. by game screens). */
const pausedIps = new Set<string>();

/** Stops pushing metrics to the device until `resumePcMonitor`. */
export function pausePcMonitor(deviceIp: string): void {
  pausedIps.add(deviceIp);
  void stopPcMonitorLoop(deviceIp);
}

export function isPcMonitorPaused(deviceIp: string): boolean {
  return pausedIps.has(deviceIp);
}

/** Puts the PC Monitor dial back on its screen and restarts the metrics, if enabled. */
export async function resumePcMonitor(deviceIp: string): Promise<void> {
  pausedIps.delete(deviceIp);
  const settings = loadPcMonitorSettings(deviceIp);
  if (!settings?.enabled) return;
  if (await activateWithRetry(deviceIp, settings.lcdIndex)) {
    await startPcMonitorLoop(deviceIp, settings.lcdIndex);
  }
}

/**
 * The device answers again after it didn't (e.g. it lost power). Seen on a
 * Times Gate: after a power cycle the PC Monitor screen shows another picture
 * while UpdatePCParaInfo still succeeds, and selecting ClockId 625 again
 * brings it back. Starting the loop again also ends its longer retry delay,
 * so metrics come back at once. Does nothing if PC Monitor is off or paused (a game).
 */
export async function reactivatePcMonitor(deviceIp: string): Promise<void> {
  const settings = loadPcMonitorSettings(deviceIp);
  if (!settings?.enabled || isPcMonitorPaused(deviceIp)) return;
  if (await activateWithRetry(deviceIp, settings.lcdIndex)) {
    if (!isPcMonitorPaused(deviceIp) && loadPcMonitorSettings(deviceIp)?.enabled) {
      await startPcMonitorLoop(deviceIp, settings.lcdIndex);
    }
  }
}

/**
 * The device moved from `from` to `to` (its settings already did): stops the
 * loop for the old IP and starts it for the new one, if enabled.
 */
export function movePcMonitor(from: string, to: string): void {
  const wasPaused = pausedIps.delete(from);
  void stopPcMonitorLoop(from);
  if (wasPaused) {
    pausedIps.add(to);
    return;
  }
  const settings = loadPcMonitorSettings(to);
  if (!settings?.enabled || isPcMonitorRunning(to)) return;
  void activateWithRetry(to, settings.lcdIndex).then(async (activated) => {
    if (activated && !isPcMonitorPaused(to) && loadPcMonitorSettings(to)?.enabled) {
      await startPcMonitorLoop(to, settings.lcdIndex);
    }
  });
}
