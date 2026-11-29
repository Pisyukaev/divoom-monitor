import { invoke } from '@tauri-apps/api/core';

import { DivoomDevice } from '../types/device';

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

/** True when a Divoom device answers at `ipAddress` on the LAN (no cloud needed). */
export const probeDevice = async (ipAddress: string): Promise<boolean> => {
  try {
    await invoke('probe_device', { ipAddress });
    return true;
  } catch {
    return false;
  }
};
