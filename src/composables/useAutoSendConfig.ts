import { loadKnownDevices } from '../utils/knownDevices';
import { sendSavedScreens } from './useDeviceMoves';

/**
 * Sends the saved screens to the remembered devices at their last IPs, without
 * waiting for the cloud. A device that has moved gets them again when the scan
 * finds it at its new IP, and one seen for the first time when the scan finds
 * it (`scanDevicesFollowingIps`).
 */
export async function sendConfigsToAllDevices(): Promise<void> {
  const ips = loadKnownDevices().map((d) => d.ip_address);
  if (ips.length === 0) {
    console.log('No remembered devices yet, saved screens are sent once the scan finds them');
    return;
  }
  await Promise.allSettled(ips.map(sendSavedScreens));
}
