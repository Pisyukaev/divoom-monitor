import type { ScreenConfigs } from '../types/screen';
import type { DivoomDevice } from '../types/device';
import { sendConfigsToDevice } from '../utils/screenRender';
import { scanDevicesFollowingIps } from './useDeviceMoves';

/**
 * Gets device ID from device (same logic as useDevice.getDeviceId)
 */
function getDeviceId(device: DivoomDevice): string {
  return encodeURIComponent(
    device.ip_address || device.mac_address || device.name
  );
}

/**
 * Sends saved configurations to all devices that have configs
 */
export async function sendConfigsToAllDevices(): Promise<void> {
  try {
    // Scan for devices; settings of a device whose IP changed are moved to the new IP first.
    const devices = await scanDevicesFollowingIps({ resendScreens: false });

    if (devices.length === 0) {
      console.log('No devices found, skipping config send');
      return;
    }

    // Send configs to each device that has saved configs
    const sendPromises = devices.map(async (device) => {
      if (!device.ip_address) {
        return; // Skip devices without IP
      }
      // The game screens are on (or were, before a restart mid-match); the
      // saved screens are put back when the match ends (useDota2.ts).
      if (localStorage.getItem(`dota2_restore_${device.ip_address}`)) {
        return;
      }

      const deviceId = getDeviceId(device);
      const stored = localStorage.getItem(`screen_configs_${deviceId}`);

      if (stored) {
        try {
          const screenConfigs: ScreenConfigs = JSON.parse(stored);
          console.log(
            `Sending configs to device ${device.name} (${device.ip_address})`
          );
          await sendConfigsToDevice(device.ip_address, screenConfigs);
          console.log(`Configs sent successfully to ${device.name}`);
        } catch (error) {
          console.error(`Error sending configs to ${device.name}:`, error);
        }
      }
    });

    await Promise.allSettled(sendPromises);
  } catch (error) {
    console.error('Error in sendConfigsToAllDevices:', error);
  }
}
