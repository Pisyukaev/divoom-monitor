import { scanDevices } from '../api/common';
import type { DivoomDevice } from '../types/device';
import type { ScreenConfigs } from '../types/screen';
import { followDeviceIps, type IpMove } from '../utils/deviceIps';
import { isKnownDevice, rememberScannedDevices } from '../utils/knownDevices';
import { pushLocalToken } from '../utils/localToken';
import { sendConfigsToDevice } from '../utils/screenRender';
import { forgetDota2Device } from './useDota2';
import { movePcMonitor } from './usePcMonitorSend';

/**
 * Scans for devices and follows IP changes (utils/deviceIps.ts): settings are
 * moved to the new IP, then the LocalToken, PC Monitor and, with
 * `resendScreens`, the saved screens are sent to the device at its new IP.
 * Live screens must be sent again: the device fetches their values from URLs
 * that include its IP. With `resendScreens`, devices seen for the first time
 * also get their saved screens (startup sends them only to remembered devices,
 * `sendConfigsToAllDevices`). The scanned devices are remembered
 * (utils/knownDevices.ts).
 */
export async function scanDevicesFollowingIps(options: { resendScreens: boolean }): Promise<DivoomDevice[]> {
  const devices = await scanDevices();
  const firstSeen = devices.filter((d) => d.ip_address && !isKnownDevice(d));
  const moves = followDeviceIps(devices);
  rememberScannedDevices(devices);
  for (const move of moves) await applyMove(move, options.resendScreens);
  if (options.resendScreens) {
    const moved = new Set(moves.map((m) => m.to));
    for (const device of firstSeen) {
      if (!moved.has(device.ip_address!)) await sendSavedScreens(device.ip_address!);
    }
  }
  return devices;
}

/** Sends the screens saved for the device at `ip`, if any. */
export async function sendSavedScreens(ip: string): Promise<void> {
  // The game screens are on (or were, before a restart mid-match); the saved
  // screens are put back when the match ends (useDota2.ts).
  if (localStorage.getItem(`dota2_restore_${ip}`)) return;
  try {
    const stored = localStorage.getItem(`screen_configs_${encodeURIComponent(ip)}`);
    if (!stored) return;
    console.log(`Sending saved screens to ${ip}`);
    await sendConfigsToDevice(ip, JSON.parse(stored) as ScreenConfigs);
  } catch (error) {
    console.error(`Error sending configs to ${ip}:`, error);
  }
}

async function applyMove({ from, to }: IpMove, resendScreens: boolean): Promise<void> {
  // The token moved with the other settings; Rust keeps its copy by IP.
  await pushLocalToken(from);
  await pushLocalToken(to);
  forgetDota2Device(from);
  movePcMonitor(from, to);
  if (resendScreens) await sendSavedScreens(to);
}
