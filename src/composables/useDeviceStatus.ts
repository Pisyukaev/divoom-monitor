import { computed, ref, watch } from 'vue';
import { ElMessage } from 'element-plus';

import { checkDevice } from '../api/common';
import i18n from '../i18n';
import type { DeviceStatus } from '../types/device';
import { sendSavedScreens } from './useDeviceMoves';
import { useDevices } from './useDevices';
import { reactivatePcMonitor } from './usePcMonitorSend';

/**
 * How each listed device answers on the LAN (`check_device`: a cheap
 * `Channel/GetAllConf`), polled while the app runs. The cloud's `is_connected`
 * only says the device was seen by the cloud, not that it answers.
 */
const POLL_MS = 5000;
/** While the window is hidden (tray), checks are rarer. */
const HIDDEN_POLL_MS = 30000;

export type ShownDeviceStatus = DeviceStatus | 'unknown';

const statuses = ref<Record<string, DeviceStatus>>({});
let timer: number | undefined;
let running = false;
let lastRound = 0;

/** A device that just started answers before it is ready for pictures. */
const RECONNECT_DELAY_MS = 3000;

async function check(ip: string): Promise<DeviceStatus> {
  const status = await checkDevice(ip);
  const previous = statuses.value[ip];
  statuses.value[ip] = status;
  if (previous === 'unreachable' && status !== 'unreachable') {
    setTimeout(() => void restoreAfterReconnect(ip), RECONNECT_DELAY_MS);
  }
  return status;
}

/**
 * The device answers again after it didn't, e.g. it lost power and lost what
 * the app had put on it: PC Monitor is selected again, then the saved screens
 * are sent again.
 */
async function restoreAfterReconnect(ip: string): Promise<void> {
  if (statuses.value[ip] === 'unreachable') return;
  console.log(`[Status] ${ip} answers again; restoring PC Monitor and saved screens`);
  await reactivatePcMonitor(ip);
  await sendSavedScreens(ip);
}

async function checkAll(force = false): Promise<void> {
  if (running) return;
  if (!force && document.hidden && Date.now() - lastRound < HIDDEN_POLL_MS) return;
  running = true;
  lastRound = Date.now();
  try {
    const { devices } = useDevices();
    const ips = new Set(devices.value.map((d) => d.ip_address).filter((ip): ip is string => !!ip));
    await Promise.all([...ips].map(check));
  } finally {
    running = false;
  }
}

/** Starts polling the listed devices; new ones are checked when they appear. */
export function startDeviceStatusWatch(): void {
  if (timer !== undefined) return;
  const { devices } = useDevices();
  watch(
    () => devices.value.map((d) => d.ip_address).join(','),
    () => {
      for (const d of devices.value) {
        if (d.ip_address && !(d.ip_address in statuses.value)) void check(d.ip_address);
      }
    },
    { immediate: true }
  );
  timer = window.setInterval(() => void checkAll(), POLL_MS);
}

/** Checks one device now, e.g. after a write to it failed. */
export function refreshDeviceStatus(ip: string): Promise<DeviceStatus> {
  return check(ip);
}

/**
 * Tells the user a write to the device failed (the device didn't answer or
 * returned an error) and re-checks its status, so the dot shows it too.
 */
export function reportWriteFailure(ip: string, error: unknown): void {
  console.error(`Write to ${ip} failed:`, error);
  void check(ip).then((status) => {
    ElMessage.error({
      message:
        status === 'unreachable'
          ? i18n.global.t('deviceStatus.writeFailedOffline')
          : i18n.global.t('deviceStatus.writeFailed', { error: String(error) }),
      grouping: true,
    });
  });
}

export function deviceStatusOf(ip: string | null | undefined): ShownDeviceStatus {
  return (ip && statuses.value[ip]) || 'unknown';
}

/** Reactive status of one device. */
export function useDeviceStatus(ip: () => string | null | undefined) {
  return computed(() => deviceStatusOf(ip()));
}
