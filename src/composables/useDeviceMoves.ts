import { scanDevices } from '../api/common';
import type { DivoomDevice } from '../types/device';
import type { ScreenConfigs } from '../types/screen';
import { followDeviceIps, type IpMove } from '../utils/deviceIps';
import { pushLocalToken } from '../utils/localToken';
import { sendConfigsToDevice } from '../utils/screenRender';
import { forgetDota2Device } from './useDota2';
import { movePcMonitor } from './usePcMonitorSend';

/**
 * Scans for devices and follows IP changes (utils/deviceIps.ts): settings are
 * moved to the new IP, then the LocalToken, PC Monitor and, with
 * `resendScreens`, the saved screens are sent to the device at its new IP.
 * Live screens must be sent again: the device fetches their values from URLs
 * that include its IP.
 */
export async function scanDevicesFollowingIps(options: { resendScreens: boolean }): Promise<DivoomDevice[]> {
  const devices = await scanDevices();
  const moves = followDeviceIps(devices);
  for (const move of moves) await applyMove(move, options.resendScreens);
  return devices;
}

async function applyMove({ from, to }: IpMove, resendScreens: boolean): Promise<void> {
  // The token moved with the other settings; Rust keeps its copy by IP.
  await pushLocalToken(from);
  await pushLocalToken(to);
  forgetDota2Device(from);
  movePcMonitor(from, to);

  // The game screens are on; the saved screens are put back when the match ends (useDota2.ts).
  if (!resendScreens || localStorage.getItem(`dota2_restore_${to}`)) return;
  try {
    const stored = localStorage.getItem(`screen_configs_${encodeURIComponent(to)}`);
    if (stored) await sendConfigsToDevice(to, JSON.parse(stored) as ScreenConfigs);
  } catch (error) {
    console.error(`Error sending configs to ${to}:`, error);
  }
}
