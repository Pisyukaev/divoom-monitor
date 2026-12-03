import { invoke } from '@tauri-apps/api/core';

import type { LcdInfoResponse, PcMonitorStatus, SystemMetrics } from '../types/system';

export const getSystemMetrics = async (): Promise<SystemMetrics> => {
  return invoke<SystemMetrics>('get_system_metrics');
};

export const getLcdInfo = async (ipAddress: string): Promise<LcdInfoResponse> => {
  return invoke<LcdInfoResponse>('get_lcd_info', { ipAddress });
};

export const activatePcMonitor = async (
  ipAddress: string,
  deviceId: number,
  lcdIndependence: number,
  lcdIndex: number,
): Promise<void> => {
  return invoke('activate_pc_monitor', {
    ipAddress,
    deviceId,
    lcdIndependence,
    lcdIndex,
  });
};

/** Starts the device's metrics loop (pc_monitor.rs), or gives it new settings and sends at once. */
export const startPcMonitor = async (ipAddress: string, lcdIndex: number, disk?: string): Promise<void> => {
  return invoke('start_pc_monitor', { ipAddress, lcdIndex, disk: disk ?? null });
};

export const stopPcMonitor = async (ipAddress: string): Promise<void> => {
  return invoke('stop_pc_monitor', { ipAddress });
};

export const getPcMonitorStatus = async (): Promise<Record<string, PcMonitorStatus>> => {
  return invoke<Record<string, PcMonitorStatus>>('get_pc_monitor_status');
};
