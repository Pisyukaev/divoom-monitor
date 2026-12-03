import { invoke } from '@tauri-apps/api/core';
import type { DeviceScreen, DialPreviews } from '../types/screen';

import { commands } from '../constants';

/** Runs a device command; rejects when it fails, so the caller can tell the user. */
export const invokeCommand = (
  method: (typeof commands)[number],
  options: { ipAddress: string; value?: string | number }
): Promise<unknown> => invoke(method, options);

/** What the app last put on each of the device's 5 screens (src-tauri/src/screen_state.rs). */
export const getDeviceScreens = (ipAddress: string): Promise<(DeviceScreen | null)[]> =>
  invoke<(DeviceScreen | null)[]>('get_device_screens', { ipAddress });

/** The dials selected on the device (in the Divoom app), with previews from the Divoom cloud. */
export const getDialPreviews = (ipAddress: string): Promise<DialPreviews> =>
  invoke<DialPreviews>('get_dial_previews', { ipAddress });
