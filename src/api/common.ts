import { invoke } from '@tauri-apps/api/core';

import type { DeviceStatus, DivoomDevice } from '../types/device';

export const scanDevices = async (): Promise<DivoomDevice[]> => {
  try {
    return await invoke<DivoomDevice[]>('scan_devices');
  } catch (err) {
    console.error('Error scanning devices:', err);
    return [];
  }
};

/** Relabels the tray menu (built in Rust) in the UI language. */
export const setTrayLabels = async (show: string, quit: string): Promise<void> => {
  try {
    await invoke('set_tray_labels', { show, quit });
  } catch (err) {
    console.error('Error setting tray labels:', err);
  }
};

/** How the device at `ipAddress` answers on the LAN (no cloud needed). */
export const checkDevice = async (ipAddress: string): Promise<DeviceStatus> => {
  try {
    return await invoke<DeviceStatus>('check_device', { ipAddress });
  } catch (err) {
    console.error('Error checking device:', err);
    return 'unreachable';
  }
};
