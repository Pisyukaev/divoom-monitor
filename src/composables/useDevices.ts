import { ref } from 'vue';

import { probeDevice } from '../api/common';
import type { DivoomDevice } from '../types/device';
import { forgetDevice, loadKnownDevices, rememberManualDevice } from '../utils/knownDevices';
import { scanDevicesFollowingIps, sendSavedScreens } from './useDeviceMoves';

const MAX_AUTO_RETRIES = 3;
const RETRY_DELAY_MS = 3000;

/** Remembered devices missing from the scan, until they answer on the LAN. */
function rememberedDevices(scanned: DivoomDevice[]): DivoomDevice[] {
  const ips = new Set(scanned.map((d) => d.ip_address));
  return loadKnownDevices()
    .filter((d) => !ips.has(d.ip_address))
    .map((d) => ({ ...d, signal_strength: null, is_connected: false, remembered: true }));
}

// Module-level state: the device list is shared by the sidebar, the home page and device pages.
// Remembered devices are there from the start, so device pages and startup tasks don't wait for the cloud.
const devices = ref<DivoomDevice[]>(rememberedDevices([]));
const isScanning = ref(false);
const hasScanned = ref(false);
let initialScan: Promise<void> | null = null;

export function getDeviceRouteId(device: DivoomDevice): string {
  return encodeURIComponent(device.ip_address || device.mac_address || device.name);
}

/** Asks each remembered device that the cloud didn't report whether it is there. */
async function probeRemembered(): Promise<void> {
  await Promise.all(
    devices.value
      .filter((d) => d.remembered && d.ip_address)
      .map(async (device) => {
        const answered = await probeDevice(device.ip_address!);
        device.is_connected = answered;
        device.unreachable = !answered;
      })
  );
}

/** Scans the cloud; returns how many devices it reported. */
async function scan(): Promise<number> {
  isScanning.value = true;
  try {
    const scanned = await scanDevicesFollowingIps({ resendScreens: true });
    devices.value = [...scanned, ...rememberedDevices(scanned)];
    await probeRemembered();
    return scanned.length;
  } finally {
    isScanning.value = false;
    hasScanned.value = true;
  }
}

async function scanWithRetry() {
  for (let attempt = 0; attempt <= MAX_AUTO_RETRIES; attempt++) {
    if ((await scan()) > 0) return;
    if (attempt < MAX_AUTO_RETRIES) {
      await new Promise((resolve) => setTimeout(resolve, RETRY_DELAY_MS));
    }
  }
}

export type AddDeviceResult =
  | { status: 'added' | 'exists'; device: DivoomDevice }
  | { status: 'unreachable' };

/**
 * Adds a device by IP: it must answer on the LAN. If the cloud reports a device
 * at that IP, its record (model, id) is used; otherwise the given model and name.
 */
async function addDeviceByIp(ip: string, model: string, name: string): Promise<AddDeviceResult> {
  const existing = devices.value.find((d) => d.ip_address === ip);
  if (existing && !existing.unreachable) return { status: 'exists', device: existing };

  if (!(await probeDevice(ip))) return { status: 'unreachable' };

  await scan();
  const scanned = devices.value.find((d) => d.ip_address === ip && !d.remembered);
  if (scanned) return { status: existing ? 'exists' : 'added', device: scanned };

  const device: DivoomDevice = {
    name: name.trim() || model,
    mac_address: null,
    device_type: model,
    ip_address: ip,
    signal_strength: null,
    is_connected: true,
    device_id: null,
    remembered: true,
  };
  rememberManualDevice(device);
  devices.value = [...devices.value.filter((d) => d.ip_address !== ip), device];
  // Settings saved for this IP before (e.g. when the cloud still reported it) apply again.
  void sendSavedScreens(ip);
  return { status: 'added', device };
}

/** Removes a remembered device from the list. Its settings stay, for when it is found or added again. */
function forgetRemembered(ip: string): void {
  forgetDevice(ip);
  devices.value = devices.value.filter((d) => !(d.remembered && d.ip_address === ip));
}

const addDialogVisible = ref(false);

export function useDevices() {
  /** Runs the initial discovery (with retries) once per app session. */
  function ensureScanned() {
    if (!initialScan) {
      initialScan = scanWithRetry();
    }
    return initialScan;
  }

  /** Reactive when called inside a computed/template. */
  function findByRouteId(routeId: string): DivoomDevice | null {
    return devices.value.find((d) => getDeviceRouteId(d) === routeId) ?? null;
  }

  return {
    devices,
    isScanning,
    hasScanned,
    scan,
    ensureScanned,
    findByRouteId,
    addDeviceByIp,
    forgetRemembered,
    addDialogVisible,
    openAddDevice: () => {
      addDialogVisible.value = true;
    },
  };
}

export function isTimesGate(device: DivoomDevice | null): boolean {
  return device?.device_type === 'Times Gate';
}
