import { invoke } from '@tauri-apps/api/core';

import type { Dota2Setup, Dota2Status } from '../types/dota2';

export const getDota2Status = (): Promise<Dota2Status> => invoke<Dota2Status>('get_dota2_status');

export const getDota2Setup = (): Promise<Dota2Setup> => invoke<Dota2Setup>('get_dota2_setup');

/** Writes the GSI config into `dotaPath` (or the detected install); returns the file written. */
export const installDota2GsiConfig = (dotaPath?: string): Promise<string> =>
  invoke<string>('install_dota2_gsi_config', { dotaPath: dotaPath ?? null });

/** Per screen: seconds since the device last fetched its live screen, or null if not live. */
export const getLiveScreenIdle = (ipAddress: string): Promise<(number | null)[]> =>
  invoke<(number | null)[]>('get_live_screen_idle', { ipAddress });

export const selectLcdClock = (
  ipAddress: string,
  deviceId: number,
  lcdIndependence: number,
  lcdIndex: number,
  clockId: number,
): Promise<void> =>
  invoke('select_lcd_clock', { ipAddress, deviceId, lcdIndependence, lcdIndex, clockId });
