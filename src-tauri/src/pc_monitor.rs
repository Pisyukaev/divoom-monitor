//! PC Monitor metrics loop: one tokio task per device pushes the PC's metrics
//! with `Device/UpdatePCParaInfo` every 2 s.
//!
//! It used to be a `setInterval` in the webview, which started a new request
//! every 2 s whether or not the previous one had finished, so requests piled
//! up when the device was slow, and an offline device got a failing request
//! (and a console error) every 2 s. Here a device gets one request at a time,
//! the delay grows while it doesn't answer, and the normal interval comes back
//! with the first answer. Selecting the PC Monitor dial (ClockId 625) stays in
//! the webview, because it needs the cloud and the dial remembered there.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tokio::sync::watch;

use crate::system_metrics::SystemMetrics;

const SEND_INTERVAL: Duration = Duration::from_secs(2);
const MAX_RETRY_DELAY: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq)]
struct LoopConfig {
    lcd_index: u32,
    /// Mount point of the disk to show; `None` (or gone) = the fullest disk.
    disk: Option<String>,
}

#[derive(Debug, Clone, Copy)]
struct Timing {
    interval: Duration,
    max_retry_delay: Duration,
}

const TIMING: Timing = Timing { interval: SEND_INTERVAL, max_retry_delay: MAX_RETRY_DELAY };

type MetricsFuture = Pin<Box<dyn Future<Output = Result<SystemMetrics, String>> + Send>>;
type MetricsSource = Arc<dyn Fn() -> MetricsFuture + Send + Sync>;

/// Whether the metrics reach a device. Kept after the loop stops.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct PcMonitorStatus {
    pub running: bool,
    /// When metrics last reached the device (ms since epoch), in this session.
    pub last_ok_at: Option<u64>,
    /// The last send failed with this error; `None` once one succeeds.
    pub error: Option<String>,
    /// Failed sends in a row.
    pub failures: u32,
    /// When the next send is due (ms since epoch), while the loop runs.
    pub next_send_at: Option<u64>,
}

struct Running {
    config: watch::Sender<LoopConfig>,
    task: tokio::task::AbortHandle,
}

static LOOPS: LazyLock<Mutex<HashMap<String, Running>>> = LazyLock::new(Default::default);
static STATUS: LazyLock<Mutex<HashMap<String, PcMonitorStatus>>> = LazyLock::new(Default::default);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn update_status(ip: &str, f: impl FnOnce(&mut PcMonitorStatus)) {
    let mut status = STATUS.lock().unwrap();
    f(status.entry(ip.to_string()).or_default());
}

/// Delay before the next send after `failures` failed sends in a row:
/// the interval, then doubling up to `max_retry_delay`.
fn retry_delay(failures: u32, timing: Timing) -> Duration {
    if failures == 0 {
        return timing.interval;
    }
    let factor = 1u32 << (failures - 1).min(16);
    timing.interval.saturating_mul(factor).min(timing.max_retry_delay)
}

/// Usage of the chosen disk, or of the fullest one.
fn disk_usage_percent(m: &SystemMetrics, disk: Option<&str>) -> Option<f32> {
    if let Some(chosen) = disk.and_then(|d| m.disks.iter().find(|x| x.mount_point == d)) {
        return Some(chosen.usage_percent);
    }
    m.disks.iter().map(|d| d.usage_percent).reduce(f32::max)
}

/// The six values of the PC Monitor dial: CPU, GPU, CPU temp, GPU temp, RAM, disk.
pub fn build_disp_data(m: &SystemMetrics, disk: Option<&str>) -> Vec<String> {
    let percent = |v: f32| format!("{}%", v.round() as i64);
    let temp = |v: Option<f32>| v.map_or("N/A".to_string(), |t| format!("{} C", t.round() as i64));
    let ram = if m.memory_total > 0 {
        m.memory_used as f64 / m.memory_total as f64 * 100.0
    } else {
        0.0
    };
    vec![
        percent(m.cpu_usage),
        percent(m.gpu_usage.unwrap_or(0.0)),
        temp(m.cpu_temperature),
        temp(m.gpu_temperature),
        format!("{}%", ram.round() as i64),
        percent(disk_usage_percent(m, disk).unwrap_or(0.0)),
    ]
}

async fn send_once(ip: &str, config: &LoopConfig, metrics: &MetricsSource) -> Result<(), String> {
    let m = metrics().await.map_err(|e| format!("Failed to read system metrics: {}", e))?;
    let data = build_disp_data(&m, config.disk.as_deref());
    crate::draw_commands::send_pc_metrics(ip.to_string(), config.lcd_index, data).await
}

async fn run(ip: String, mut config: watch::Receiver<LoopConfig>, timing: Timing, metrics: MetricsSource) {
    let mut failures = 0u32;
    loop {
        let current = config.borrow_and_update().clone();
        let started = Instant::now();
        let delay = match send_once(&ip, &current, &metrics).await {
            Ok(()) => {
                if failures > 0 {
                    eprintln!("[PC Monitor] {} answers again after {} failed sends", ip, failures);
                }
                failures = 0;
                // The interval counts from the start of this send.
                timing.interval.saturating_sub(started.elapsed())
            }
            Err(e) => {
                failures += 1;
                if failures == 1 {
                    eprintln!("[PC Monitor] Sending to {} failed, retrying less often: {}", ip, e);
                }
                update_status(&ip, |s| s.error = Some(e));
                retry_delay(failures, timing)
            }
        };
        update_status(&ip, |s| {
            if failures == 0 {
                s.last_ok_at = Some(now_ms());
                s.error = None;
            }
            s.failures = failures;
            s.next_send_at = Some(now_ms() + delay.as_millis() as u64);
        });
        tokio::select! {
            _ = tokio::time::sleep(delay) => {}
            changed = config.changed() => {
                if changed.is_err() {
                    return;
                }
                // Restarted (new settings, or the device answers again):
                // send now, at the normal interval.
                failures = 0;
            }
        }
    }
}

fn start_with(ip: &str, config: LoopConfig, timing: Timing, metrics: MetricsSource) {
    let mut loops = LOOPS.lock().unwrap();
    if let Some(running) = loops.get(ip) {
        if !running.task.is_finished() {
            // Wakes the loop even if nothing changed.
            running.config.send_replace(config);
            return;
        }
    }
    let (tx, rx) = watch::channel(config);
    let task = tauri::async_runtime::spawn(run(ip.to_string(), rx, timing, metrics));
    loops.insert(ip.to_string(), Running { config: tx, task: task.inner().abort_handle() });
    update_status(ip, |s| s.running = true);
}

/// Stops the loop for `ip`, if any. Its status is kept.
pub fn stop(ip: &str) {
    if let Some(running) = LOOPS.lock().unwrap().remove(ip) {
        running.task.abort();
    }
    update_status(ip, |s| {
        s.running = false;
        s.next_send_at = None;
    });
}

fn real_metrics() -> MetricsSource {
    Arc::new(|| Box::pin(crate::system_metrics::get_system_metrics()))
}

/// Starts pushing metrics to the device, or, if it already runs, takes the new
/// settings and sends at once at the normal interval (also used when the device
/// answers again after a power cycle).
#[tauri::command]
pub fn start_pc_monitor(ip_address: String, lcd_index: u32, disk: Option<String>) {
    start_with(&ip_address, LoopConfig { lcd_index, disk }, TIMING, real_metrics());
}

#[tauri::command]
pub fn stop_pc_monitor(ip_address: String) {
    stop(&ip_address);
}

/// Status of every device PC Monitor ran for in this session, by IP.
#[tauri::command]
pub fn get_pc_monitor_status() -> HashMap<String, PcMonitorStatus> {
    STATUS.lock().unwrap().clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::divoom_api::tests::host;
    use crate::system_metrics::DiskUsage;
    use serde_json::json;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn disk(mount: &str, usage: f32) -> DiskUsage {
        DiskUsage {
            name: mount.into(),
            mount_point: mount.into(),
            total_space: 100,
            available_space: 0,
            used_space: 0,
            usage_percent: usage,
        }
    }

    fn metrics() -> SystemMetrics {
        SystemMetrics {
            cpu_usage: 33.5,
            cpu_temperature: Some(56.4),
            cpu_temperature_issue: None,
            gpu_usage: None,
            gpu_temperature: None,
            memory_total: 32,
            memory_used: 8,
            disks: vec![disk("C:\\", 62.0), disk("D:\\", 25.2)],
        }
    }

    fn fake_metrics() -> MetricsSource {
        Arc::new(|| Box::pin(async { Ok(metrics()) }))
    }

    const FAST: Timing = Timing {
        interval: Duration::from_millis(50),
        max_retry_delay: Duration::from_millis(400),
    };

    fn status(ip: &str) -> PcMonitorStatus {
        STATUS.lock().unwrap().get(ip).cloned().unwrap_or_default()
    }

    async fn requests(server: &MockServer) -> usize {
        server.received_requests().await.unwrap().len()
    }

    #[test]
    fn disp_data_matches_the_dial_layout() {
        assert_eq!(build_disp_data(&metrics(), None), ["34%", "0%", "56 C", "N/A", "25%", "62%"]);
        assert_eq!(build_disp_data(&metrics(), Some("D:\\"))[5], "25%");
        // A disk that is gone falls back to the fullest one.
        assert_eq!(build_disp_data(&metrics(), Some("E:\\"))[5], "62%");
        let empty = SystemMetrics { memory_total: 0, disks: vec![], ..metrics() };
        assert_eq!(build_disp_data(&empty, None)[4..], ["0%", "0%"]);
    }

    #[test]
    fn retry_delay_doubles_up_to_the_cap() {
        let ms = |f| retry_delay(f, TIMING).as_millis();
        assert_eq!([ms(0), ms(1), ms(2), ms(3), ms(4), ms(5), ms(40)], [2000, 2000, 4000, 8000, 16000, 30000, 30000]);
    }

    #[tokio::test]
    async fn sends_metrics_at_the_interval() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/post"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "error_code": 0 })))
            .mount(&server)
            .await;
        let ip = host(&server);

        start_with(&ip, LoopConfig { lcd_index: 3, disk: None }, FAST, fake_metrics());
        tokio::time::sleep(Duration::from_millis(230)).await;
        stop(&ip);

        let bodies = server.received_requests().await.unwrap();
        assert!((3..=6).contains(&bodies.len()), "{} sends", bodies.len());
        let body: serde_json::Value = serde_json::from_slice(&bodies[0].body).unwrap();
        assert_eq!(body["Command"], "Device/UpdatePCParaInfo");
        assert_eq!(body["ScreenList"][0]["LcdId"], 3);
        let s = status(&ip);
        assert!(!s.running && s.last_ok_at.is_some() && s.error.is_none() && s.failures == 0);

        // Nothing is sent after the loop stops.
        let sent = bodies.len();
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(requests(&server).await, sent);
    }

    #[tokio::test]
    async fn backs_off_while_the_device_fails_and_recovers_on_restart() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "error_code": 1 })))
            .mount(&server)
            .await;
        let ip = host(&server);

        start_with(&ip, LoopConfig { lcd_index: 0, disk: None }, FAST, fake_metrics());
        // Sends at 0, 50, 150, 350 ms (delays 50, 100, 200, then 400 capped).
        tokio::time::sleep(Duration::from_millis(400)).await;
        let failed = requests(&server).await;
        assert!((3..=5).contains(&failed), "{} sends while failing", failed);
        let s = status(&ip);
        assert!(s.running && s.error.is_some() && s.failures >= 3 && s.last_ok_at.is_none());

        // The device answers again; starting again sends at once.
        server.reset().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "error_code": 0 })))
            .mount(&server)
            .await;
        // Without the restart the next send would come at 750 ms, 350 ms later.
        let restarted = Instant::now();
        start_with(&ip, LoopConfig { lcd_index: 0, disk: None }, FAST, fake_metrics());
        while status(&ip).error.is_some() && restarted.elapsed() < Duration::from_secs(2) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert!(restarted.elapsed() < Duration::from_millis(200), "sent after {:?}", restarted.elapsed());
        assert!(requests(&server).await >= 1);
        let s = status(&ip);
        assert!(s.error.is_none() && s.failures == 0 && s.last_ok_at.is_some());
        stop(&ip);
    }

    #[tokio::test]
    async fn one_request_at_a_time_when_the_device_is_slow() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({ "error_code": 0 }))
                    .set_delay(Duration::from_millis(120)),
            )
            .mount(&server)
            .await;
        let ip = host(&server);

        // Each send takes longer than the interval: the next one waits for it.
        start_with(&ip, LoopConfig { lcd_index: 0, disk: None }, FAST, fake_metrics());
        tokio::time::sleep(Duration::from_millis(400)).await;
        stop(&ip);
        let sent = requests(&server).await;
        assert!((3..=4).contains(&sent), "{} sends", sent);
    }
}
