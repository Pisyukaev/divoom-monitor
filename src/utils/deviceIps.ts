import type { DivoomDevice } from '../types/device';

/**
 * Per-device settings in localStorage are keyed by the device's IP. The IP can
 * change (DHCP), so the last IP of each device is remembered here under a
 * stable id (the cloud's `DeviceId`, else the MAC). When a scan finds a device
 * at a new IP, its settings are moved to keys with the new IP.
 */
const REGISTRY_KEY = 'device_ips';

/** Keys that end in the device IP. `screen_configs_` uses the URL-encoded IP (the same for IPv4). */
const IP_KEY_PREFIXES = [
  'screen_configs_',
  'pc_monitor_',
  'local_token_',
  'dota2_',
  'dota2_restore_',
  'dota2_dials_',
  'dial_state_',
  'lcd_independence_',
  'ambient_light_',
];

export interface IpMove {
  from: string;
  to: string;
}

/** Stable id of a device across IP changes, or null if the cloud gave none. */
export function stableDeviceKey(device: DivoomDevice): string | null {
  if (device.device_id != null) return `id:${device.device_id}`;
  if (device.mac_address) return `mac:${device.mac_address.toLowerCase()}`;
  return null;
}

function readRegistry(): Record<string, string> {
  try {
    const parsed = JSON.parse(localStorage.getItem(REGISTRY_KEY) ?? '{}');
    return parsed && typeof parsed === 'object' ? parsed : {};
  } catch {
    return {};
  }
}

function ipKey(prefix: string, ip: string): string {
  return prefix + (prefix === 'screen_configs_' ? encodeURIComponent(ip) : ip);
}

/**
 * Records the IPs of the scanned devices and moves the settings of each device
 * whose IP changed since the last scan. Returns the moves. Devices seen for the
 * first time are only recorded.
 */
export function followDeviceIps(devices: DivoomDevice[]): IpMove[] {
  const previous = readRegistry();
  const current: Record<string, string> = {};
  const moves: IpMove[] = [];

  for (const device of devices) {
    const key = stableDeviceKey(device);
    const ip = device.ip_address;
    if (!key || !ip) continue;
    current[key] = ip;
    if (previous[key] && previous[key] !== ip) moves.push({ from: previous[key], to: ip });
  }
  // Devices missing from this scan keep their last IP, unless a scanned device
  // has it now: that entry is stale and would later move this device's settings away.
  const taken = new Set(Object.values(current));
  const registry: Record<string, string> = {};
  for (const [key, ip] of Object.entries(previous)) {
    if (!(key in current) && !taken.has(ip)) registry[key] = ip;
  }
  Object.assign(registry, current);
  localStorage.setItem(REGISTRY_KEY, JSON.stringify(registry));

  if (moves.length > 0) moveSettings(moves);
  return moves;
}

/** Read everything first, so two devices that swapped IPs keep their own settings. */
function moveSettings(moves: IpMove[]): void {
  const values = moves.map(({ from }) =>
    IP_KEY_PREFIXES.map((prefix) => localStorage.getItem(ipKey(prefix, from)))
  );
  for (const { from } of moves) {
    for (const prefix of IP_KEY_PREFIXES) localStorage.removeItem(ipKey(prefix, from));
  }
  moves.forEach(({ from, to }, i) => {
    IP_KEY_PREFIXES.forEach((prefix, j) => {
      const value = values[i][j];
      // Settings left at the new IP by a device that is no longer there are replaced.
      if (value !== null) localStorage.setItem(ipKey(prefix, to), value);
      else localStorage.removeItem(ipKey(prefix, to));
    });
    console.log(`[Devices] Device moved from ${from} to ${to}; its settings moved with it`);
  });
}
