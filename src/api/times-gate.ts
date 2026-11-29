import { invoke } from '@tauri-apps/api/core';
import type { DeviceScreen, DialPreview } from '../types/screen';

import { commands } from '../constants';

export const invokeCommand = async (
  method: (typeof commands)[number],
  options: { ipAddress: string; value?: string | number }
) => {
  try {
    const response = await invoke(method, options);

    return response;
  } catch (e) {
    console.error(`Error during update ${method} method: ${e}`);

    return null;
  }
};

/** What the app last put on each of the device's 5 screens (src-tauri/src/screen_state.rs). */
export const getDeviceScreens = (ipAddress: string): Promise<(DeviceScreen | null)[]> =>
  invoke<(DeviceScreen | null)[]>('get_device_screens', { ipAddress });

/** The dials selected on the device's 5 screens (in the Divoom app), with previews from the Divoom cloud. */
export const getDialPreviews = (ipAddress: string): Promise<DialPreview[]> =>
  invoke<DialPreview[]>('get_dial_previews', { ipAddress });

/** Dial names by ClockId from the Divoom cloud catalogue (fetched once per run). */
export const getDialNames = (): Promise<Record<string, string>> =>
  invoke<Record<string, string>>('get_dial_names');
