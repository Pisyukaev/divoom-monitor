use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DivoomDevice {
    pub name: String,
    pub mac_address: Option<String>,
    pub device_type: String,
    pub ip_address: Option<String>,
    pub signal_strength: Option<i32>,
    pub is_connected: bool,
    pub device_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkSettings {
    pub ssid: Option<String>,
    pub ip_address: Option<String>,
    pub mac_address: Option<String>,
    pub signal_strength: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceSettings {
    pub brightness: Option<u8>,
    pub rotation_flag: Option<u8>,
    pub date_format: Option<String>,
    pub time24_flag: Option<u8>,
    pub temperature_mode: Option<u8>,
    pub mirror_flag: Option<u8>,
    pub light_switch: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LcdInfo {
    pub lcd_clock_id: u64,
    /// Preview file of the dial (`https://f.divoom-gz.com/<id>`); empty if none.
    #[serde(default)]
    pub clock_image_pixel_id: String,
    /// What the LCD shows: 0 a dial, 1 the gallery ("Cloud Channel"),
    /// 3 a community picture (seen on a Times Gate; others unknown).
    #[serde(default)]
    pub lcd_select_index: u64,
}

/// A dial in a cloud catalogue (`Channel/GetClockList`, `Channel/Get5LcdClockListV2`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CatalogDial {
    pub clock_id: u64,
    pub name: String,
    /// Pixel-bean or WebP preview of one screen; empty if none.
    pub image_id: String,
    /// Whole-device dials: a WebP of all five screens side by side; empty if none.
    pub preview_id: String,
    /// When the dial was last picked in the Divoom app (ms since epoch, 0 = never).
    pub selected_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LcdIndependenceInfo {
    pub lcd_independence: u64,
    pub lcd_list: Vec<LcdInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LcdInfoResponse {
    pub device_id: u64,
    /// 0 = whole dial, 1 = independent dials.
    pub channel_type: u64,
    /// The independence dial currently selected on the device.
    pub lcd_independence: u64,
    pub independence_list: Vec<LcdIndependenceInfo>,
}
