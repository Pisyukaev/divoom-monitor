import { invoke } from '@tauri-apps/api/core';

/**
 * The Times Gate's ambient light (`set_ambient_light` → `Channel/SetRGBInfo`).
 * The device answers the matching read over the Divoom cloud only, so the app
 * can't know the current light: it remembers what it last set, per device.
 */
export interface AmbientLight {
  on: boolean;
  /** 0..100 */
  brightness: number;
  /** Index into AMBIENT_EFFECTS. */
  effect: number;
  /** `#rrggbb` */
  color: string;
}

/**
 * `SelectEffect` values for all zones (index = value), named after what each
 * one showed on a Times Gate (webcam, 10 s per effect, 2026-12-01). The
 * `usesColor` ones draw in `color`; the others pick their own colours.
 */
export const AMBIENT_EFFECTS = [
  { name: 'pastelFlow', usesColor: false }, // each zone its own pastel hue, drifting slowly
  { name: 'red', usesColor: false }, // steady red
  { name: 'rainbowWave', usesColor: false }, // dim rainbow moving around
  { name: 'colorCycle', usesColor: false }, // the whole light slowly shifts through hues
  { name: 'breathing', usesColor: true }, // fades in and out, ~8 s
  { name: 'solid', usesColor: true }, // steady
  { name: 'colorSparks', usesColor: false }, // dim coloured spots moving
  { name: 'colorShimmer', usesColor: false }, // zones change hue independently
  { name: 'runningLight', usesColor: true }, // a light runs through the zones
  { name: 'pulse', usesColor: true }, // fades in and out with a dark pause
  { name: 'party', usesColor: false }, // fast bright colour changes
  { name: 'flicker', usesColor: true }, // uneven brightness
] as const;

/** One steady `color`. */
export const SOLID_EFFECT = AMBIENT_EFFECTS.findIndex((e) => e.name === 'solid');

export function effectUsesColor(effect: number): boolean {
  return AMBIENT_EFFECTS[effect]?.usesColor ?? false;
}

export const DEFAULT_AMBIENT_LIGHT: AmbientLight = {
  on: true,
  brightness: 100,
  effect: SOLID_EFFECT,
  color: '#ffffff',
};

const KEY_PREFIX = 'ambient_light_';

/** What PixelHub last set on the device at `ip`, or null if it never did. */
export function getAmbientLight(ip: string): AmbientLight | null {
  const raw = localStorage.getItem(KEY_PREFIX + ip);
  if (!raw) return null;
  try {
    const saved = JSON.parse(raw) as Partial<AmbientLight>;
    return { ...DEFAULT_AMBIENT_LIGHT, ...saved };
  } catch {
    return null;
  }
}

/** Sends the light to the device and remembers it once the device took it. */
export async function setAmbientLight(ip: string, light: AmbientLight): Promise<void> {
  await invoke('set_ambient_light', { ipAddress: ip, light });
  localStorage.setItem(KEY_PREFIX + ip, JSON.stringify(light));
}
