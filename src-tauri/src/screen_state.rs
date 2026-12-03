//! What this app last put on each Times Gate screen. The UI shows it over the
//! dial chosen in the Divoom app (`dial_preview.rs`).
//!
//! The device has no command that returns a picture of its screens, so the
//! app remembers what it last put on each one: a static picture
//! (`Draw/SendHttpGif`), a live screen (background + values the device polls,
//! `live_screen.rs`) or a dial (`Channel/SetClockSelectId`, e.g. PC Monitor).
//! Only successful sends are recorded. The state is in memory, so it is empty
//! after a restart until the app sends something again (startup re-sends the
//! saved screens and PC Monitor), and changes made from the Divoom app are not
//! seen.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use base64::{engine::general_purpose, Engine as _};
use serde::Serialize;

use crate::divoom_protocol::PC_MONITOR_CLOCK_ID;
use crate::live_screen::{self, ShownText};

const SCREEN_COUNT: u32 = 5;

enum Shown {
    /// JPEG exactly as sent.
    Image(Vec<u8>),
    /// Background and texts are kept by `live_screen`.
    Live,
    Dial {
        clock_id: u64,
        /// PC Monitor values last pushed with `Device/UpdatePCParaInfo`.
        values: Vec<String>,
    },
}

struct Entry {
    shown: Shown,
    /// Changes with every update, so the UI redraws only what changed.
    version: u64,
    /// When the screen got this content (new PC Monitor values don't count).
    at: Instant,
}

type ScreenKey = (String, u32);

fn state() -> &'static Mutex<HashMap<ScreenKey, Entry>> {
    static STATE: OnceLock<Mutex<HashMap<ScreenKey, Entry>>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn next_version() -> u64 {
    static VERSION: AtomicU64 = AtomicU64::new(1);
    VERSION.fetch_add(1, Ordering::Relaxed)
}

fn set(ip_address: &str, screen_index: u32, shown: Shown) {
    lock(state()).insert(
        (ip_address.to_string(), screen_index),
        Entry { shown, version: next_version(), at: Instant::now() },
    );
}

pub fn set_image(ip_address: &str, screen_index: u32, jpeg: Vec<u8>) {
    set(ip_address, screen_index, Shown::Image(jpeg));
}

pub fn set_live(ip_address: &str, screen_index: u32) {
    set(ip_address, screen_index, Shown::Live);
}

pub fn set_dial(ip_address: &str, screen_index: u32, clock_id: u64) {
    set(ip_address, screen_index, Shown::Dial { clock_id, values: Vec::new() });
}

/// PC Monitor values were pushed to a screen. They only show on the PC Monitor
/// dial, so a screen with a picture keeps it; an unknown screen (e.g. the dial
/// was selected before a restart) is taken to show the dial.
pub fn set_pc_values(ip_address: &str, screen_index: u32, values: &[String]) {
    let mut state = lock(state());
    let key = (ip_address.to_string(), screen_index);
    match state.get_mut(&key) {
        Some(Entry { shown: Shown::Dial { clock_id, values: current }, version, .. })
            if *clock_id == PC_MONITOR_CLOCK_ID =>
        {
            if current.as_slice() != values {
                *current = values.to_vec();
                *version = next_version();
            }
        }
        Some(_) => {}
        None => {
            state.insert(
                key,
                Entry {
                    shown: Shown::Dial { clock_id: PC_MONITOR_CLOCK_ID, values: values.to_vec() },
                    version: next_version(),
                    at: Instant::now(),
                },
            );
        }
    }
}

/// One screen as the UI draws it; fields stay snake_case on the JS side.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DeviceScreen {
    /// "image", "live" or "dial".
    pub kind: &'static str,
    pub version: u64,
    /// `data:` URL of the picture (image) or the background (live).
    pub image: Option<String>,
    /// Live texts with their current values.
    pub texts: Vec<ShownText>,
    pub clock_id: Option<u64>,
    /// Milliseconds since the app sent this content.
    pub sent_ago_ms: u64,
    /// PC Monitor values (CPU, GPU, CPU temp, GPU temp, RAM, disk).
    pub values: Vec<String>,
}

impl DeviceScreen {
    fn new(kind: &'static str, entry: &Entry) -> Self {
        DeviceScreen {
            kind,
            version: entry.version,
            sent_ago_ms: entry.at.elapsed().as_millis() as u64,
            image: None,
            texts: Vec::new(),
            clock_id: None,
            values: Vec::new(),
        }
    }
}

fn data_url(mime: &str, bytes: &[u8]) -> String {
    format!("data:{};base64,{}", mime, general_purpose::STANDARD.encode(bytes))
}

/// The 5 screens of a device: what the app last showed on each, or `None`.
#[tauri::command]
pub async fn get_device_screens(ip_address: String) -> Vec<Option<DeviceScreen>> {
    enum Pending {
        Ready(DeviceScreen),
        Live(DeviceScreen),
    }

    // Copy out first: the live values may need a (slow) metrics reading.
    let pending: Vec<Option<Pending>> = {
        let state = lock(state());
        (0..SCREEN_COUNT)
            .map(|i| {
                let entry = state.get(&(ip_address.clone(), i))?;
                Some(match &entry.shown {
                    Shown::Image(jpeg) => Pending::Ready(DeviceScreen {
                        image: Some(data_url("image/jpeg", jpeg)),
                        ..DeviceScreen::new("image", entry)
                    }),
                    Shown::Live => Pending::Live(DeviceScreen::new("live", entry)),
                    Shown::Dial { clock_id, values } => Pending::Ready(DeviceScreen {
                        clock_id: Some(*clock_id),
                        values: values.clone(),
                        ..DeviceScreen::new("dial", entry)
                    }),
                })
            })
            .collect()
    };

    let mut screens = Vec::with_capacity(pending.len());
    for (i, item) in pending.into_iter().enumerate() {
        screens.push(match item {
            None => None,
            Some(Pending::Ready(screen)) => Some(screen),
            Some(Pending::Live(base)) => live_screen::current(&ip_address, i as u32)
                .await
                .map(|(gif, texts)| DeviceScreen {
                    image: Some(data_url("image/gif", &gif)),
                    texts,
                    ..base
                }),
        });
    }
    screens
}

#[cfg(test)]
mod tests {
    use super::*;

    // Each test uses its own IP: the state is process-global.

    #[tokio::test]
    async fn unknown_device_has_no_screens() {
        let screens = get_device_screens("10.0.0.1".into()).await;
        assert_eq!(screens, vec![None, None, None, None, None]);
    }

    #[tokio::test]
    async fn image_and_dial_are_reported() {
        let ip = "10.0.0.2";
        set_image(ip, 1, vec![0xFF, 0xD8]);
        set_dial(ip, 3, 42);

        let screens = get_device_screens(ip.into()).await;
        let image = screens[1].as_ref().unwrap();
        assert_eq!(image.kind, "image");
        assert_eq!(image.image.as_deref(), Some("data:image/jpeg;base64,/9g="));
        let dial = screens[3].as_ref().unwrap();
        assert_eq!((dial.kind, dial.clock_id), ("dial", Some(42)));
        assert!(screens[0].is_none());
    }

    #[tokio::test]
    async fn later_send_replaces_screen() {
        let ip = "10.0.0.3";
        set_dial(ip, 0, 7);
        set_image(ip, 0, vec![1]);
        let screens = get_device_screens(ip.into()).await;
        assert_eq!(screens[0].as_ref().unwrap().kind, "image");
    }

    #[tokio::test]
    async fn pc_values_update_only_the_pc_monitor_dial() {
        let ip = "10.0.0.4";
        let values = vec!["10%".to_string(), "20%".to_string()];
        set_dial(ip, 0, PC_MONITOR_CLOCK_ID);
        set_image(ip, 1, vec![1]);
        set_dial(ip, 2, 12);
        for i in 0..4 {
            set_pc_values(ip, i, &values);
        }

        let screens = get_device_screens(ip.into()).await;
        assert_eq!(screens[0].as_ref().unwrap().values, values);
        assert_eq!(screens[1].as_ref().unwrap().kind, "image");
        assert!(screens[2].as_ref().unwrap().values.is_empty());
        let unknown = screens[3].as_ref().unwrap();
        assert_eq!((unknown.clock_id, &unknown.values), (Some(PC_MONITOR_CLOCK_ID), &values));
    }

    #[tokio::test]
    async fn same_pc_values_keep_version() {
        let ip = "10.0.0.5";
        let values = vec!["1%".to_string()];
        set_pc_values(ip, 0, &values);
        let v1 = get_device_screens(ip.into()).await[0].as_ref().unwrap().version;
        set_pc_values(ip, 0, &values);
        let v2 = get_device_screens(ip.into()).await[0].as_ref().unwrap().version;
        assert_eq!(v1, v2);
    }
}
