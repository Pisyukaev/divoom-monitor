export interface DiskUsage {
  name: string;
  mount_point: string;
  total_space: number;
  available_space: number;
  used_space: number;
  usage_percent: number;
}

export interface SystemMetrics {
  cpu_usage: number;
  cpu_temperature: number | null;
  gpu_usage: number | null;
  gpu_temperature: number | null;
  memory_total: number;
  memory_used: number;
  disks: DiskUsage[];
  /** Why cpu_temperature is null (see the sidecar). */
  cpu_temperature_issue?: 'not_elevated' | 'no_driver' | 'no_sidecar' | null;
}

/** Whether PC Monitor metrics reach a device (`PcMonitorStatus` in pc_monitor.rs). */
export interface PcMonitorStatus {
  running: boolean;
  /** When metrics last reached the device (ms since epoch), in this session. */
  last_ok_at: number | null;
  /** The last send failed with this error; null once one succeeds. */
  error: string | null;
  /** Failed sends in a row. */
  failures: number;
  /** When the next send is due (ms since epoch), while the loop runs. */
  next_send_at: number | null;
}

export interface LcdInfo {
  lcd_clock_id: number;
  /** Preview file of the dial on the Divoom file host; empty if none. */
  clock_image_pixel_id: string;
  /** 0 a dial, 1 the gallery, 3 a community picture. */
  lcd_select_index: number;
}

export interface LcdIndependenceInfo {
  lcd_independence: number;
  lcd_list: LcdInfo[];
}

export interface LcdInfoResponse {
  device_id: number;
  /** 0 = whole dial, 1 = independent dials */
  channel_type: number;
  /** Independence dial currently selected on the device */
  lcd_independence: number;
  independence_list: LcdIndependenceInfo[];
}

/** The independence dial the device is showing, falling back to the first one. */
export function selectedIndependence(info: LcdInfoResponse): LcdIndependenceInfo | null {
  return (
    info.independence_list.find((i) => i.lcd_independence === info.lcd_independence) ??
    info.independence_list[0] ??
    null
  );
}
