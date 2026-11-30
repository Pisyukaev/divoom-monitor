use std::time::Duration;

use serde_json::{Number, Value};

use crate::divoom_api::{discover_via_divoom_api, send_command, send_command_with_timeout};
use crate::divoom_protocol as proto;
use crate::models::{DeviceSettings, DivoomDevice};

#[tauri::command]
pub async fn scan_devices() -> Result<Vec<DivoomDevice>, String> {
    let devices = discover_via_divoom_api().await.unwrap_or_default();
    Ok(proto::dedup_devices(devices))
}

#[tauri::command]
pub async fn get_device_info(ip_address: String) -> Result<DeviceSettings, String> {
    let result = send_command(&ip_address, &proto::get_all_conf())
        .await
        .map_err(|e| format!("Failed to send command: {}", e))?;

    if proto::is_token_error(&result) {
        return Err(format!(
            "{}: device needs a valid LocalToken to read settings",
            proto::TOKEN_REQUIRED_ERROR
        ));
    }

    Ok(proto::parse_device_settings(&result))
}

/// A device answers `Channel/GetAllConf` within this time, or is taken as unreachable.
const PROBE_TIMEOUT: Duration = Duration::from_millis(1500);

/// Whether the device at an IP answers on the LAN (`check_device`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceStatus {
    /// Answered with its settings.
    Online,
    /// Answered "DeviceToken is err": it is there and takes writes, but reads
    /// need a valid LocalToken.
    TokenRequired,
    /// No answer, or not a Divoom device.
    Unreachable,
}

/// Checks the device at `ip_address` on the LAN, without the cloud: a cheap
/// `Channel/GetAllConf` with a short timeout. Polled while the app is open.
#[tauri::command]
pub async fn check_device(ip_address: String) -> DeviceStatus {
    match send_command_with_timeout(&ip_address, &proto::get_all_conf(), PROBE_TIMEOUT).await {
        Ok(reply) if proto::is_token_error(&reply) => DeviceStatus::TokenRequired,
        Ok(_) => DeviceStatus::Online,
        Err(_) => DeviceStatus::Unreachable,
    }
}

/// Sets (or with `None` clears) the `LocalToken` sent to the device at `ip_address`.
#[tauri::command]
pub fn set_local_token(ip_address: String, token: Option<u32>) {
    crate::divoom_api::set_local_token(&ip_address, token);
}

// The setters report failures, so the UI can tell the user. "DeviceToken is
// err" is a success here: the device applies writes without a token.
async fn write(ip_address: &str, command: Value) -> Result<(), String> {
    send_command(ip_address, &command).await.map(|_| ())
}

#[tauri::command]
pub async fn set_brightness(ip_address: String, value: Number) -> Result<(), String> {
    write(&ip_address, proto::set_brightness(&value)).await
}

#[tauri::command]
pub async fn set_switch_screen(ip_address: String, value: Number) -> Result<(), String> {
    write(&ip_address, proto::on_off_screen(&value)).await
}

#[tauri::command]
pub async fn set_temperature_mode(ip_address: String, value: Number) -> Result<(), String> {
    write(&ip_address, proto::set_temperature_mode(&value)).await
}

#[tauri::command]
pub async fn set_mirror_mode(ip_address: String, value: Number) -> Result<(), String> {
    write(&ip_address, proto::set_mirror_mode(&value)).await
}

#[tauri::command]
pub async fn set_24_hours_mode(ip_address: String, value: Number) -> Result<(), String> {
    write(&ip_address, proto::set_time24_flag(&value)).await
}

#[tauri::command]
pub async fn reboot_device(ip_address: String) -> Result<(), String> {
    write(&ip_address, proto::sys_reboot()).await
}

/// The Times Gate's ambient light (all zones). The device can't report it on
/// the LAN, so the frontend keeps the last values (`ambient_light_<ip>`).
#[derive(Debug, Clone, serde::Deserialize)]
pub struct AmbientLight {
    pub on: bool,
    /// 0..=100
    pub brightness: u8,
    /// `SelectEffect`, 0..AMBIENT_EFFECT_COUNT; 5 is one steady `color`.
    pub effect: u8,
    /// `#rrggbb`
    pub color: String,
}

#[tauri::command]
pub async fn set_ambient_light(ip_address: String, light: AmbientLight) -> Result<(), String> {
    let color = proto::normalize_hex_color(&light.color)
        .ok_or_else(|| format!("Invalid color {:?}, expected #rrggbb", light.color))?;
    write(
        &ip_address,
        proto::set_rgb_info(light.on, light.brightness, light.effect, &color),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::divoom_api::tests::host;
    use serde_json::json;
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    async fn device_expecting(body: Value) -> MockServer {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/post"))
            .and(body_json(body))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "error_code": 0 })))
            .expect(1)
            .mount(&server)
            .await;
        server
    }

    #[tokio::test]
    async fn setters_send_documented_payloads() {
        let s = device_expecting(json!({ "Command": "Channel/SetBrightness", "Brightness": 70 })).await;
        set_brightness(host(&s), 70.into()).await.unwrap();

        let s = device_expecting(json!({ "Command": "Channel/OnOffScreen", "OnOff": 0 })).await;
        set_switch_screen(host(&s), 0.into()).await.unwrap();

        let s = device_expecting(json!({ "Command": "Device/SetDisTempMode", "Mode": 1 })).await;
        set_temperature_mode(host(&s), 1.into()).await.unwrap();

        let s = device_expecting(json!({ "Command": "Device/SetMirrorMode", "Mode": 1 })).await;
        set_mirror_mode(host(&s), 1.into()).await.unwrap();

        let s = device_expecting(json!({ "Command": "Device/SetTime24Flag", "Mode": 1 })).await;
        set_24_hours_mode(host(&s), 1.into()).await.unwrap();

        let s = device_expecting(json!({ "Command": "Device/SysReboot" })).await;
        reboot_device(host(&s)).await.unwrap();

        let s = device_expecting(proto::set_rgb_info(true, 60, 4, "#12abef")).await;
        let light = AmbientLight { on: true, brightness: 60, effect: 4, color: "#12ABEF".into() };
        set_ambient_light(host(&s), light).await.unwrap();
        // `expect(1)` is verified when each MockServer drops.
    }

    #[tokio::test]
    async fn ambient_light_rejects_a_bad_color_without_sending() {
        let light = AmbientLight { on: true, brightness: 50, effect: 4, color: "red".into() };
        // Nothing listens on port 9: a send would fail with another message.
        let err = set_ambient_light("127.0.0.1:9".into(), light).await.unwrap_err();
        assert!(err.starts_with("Invalid color"), "{err}");
    }

    #[tokio::test]
    async fn setters_report_an_unreachable_device() {
        // Port 9 (discard) on localhost is not listening.
        assert!(set_brightness("127.0.0.1:9".into(), 10.into()).await.is_err());
    }

    #[tokio::test]
    async fn setters_report_a_device_error_but_not_a_token_error() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "error_code": 2 })))
            .mount(&server)
            .await;
        assert!(set_mirror_mode(host(&server), 1.into()).await.is_err());

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({ "error_code": "DeviceToken is err" })),
            )
            .mount(&server)
            .await;
        // Verified on a Times Gate: writes are applied with this reply.
        set_mirror_mode(host(&server), 1.into()).await.unwrap();
    }

    #[tokio::test]
    async fn get_device_info_parses_get_all_conf() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(body_json(json!({ "Command": "Channel/GetAllConf" })))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "error_code": 0,
                "Brightness": 80,
                "Time24Flag": 0,
                "LightSwitch": 1
            })))
            .mount(&server)
            .await;

        let settings = get_device_info(host(&server)).await.unwrap();
        assert_eq!(settings.brightness, Some(80));
        assert_eq!(settings.time24_flag, Some(0));
        assert_eq!(settings.light_switch, Some(1));
        assert_eq!(settings.mirror_flag, None);
    }

    #[tokio::test]
    async fn get_device_info_propagates_device_error() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "error_code": 3 })))
            .mount(&server)
            .await;

        assert!(get_device_info(host(&server)).await.is_err());
    }

    #[tokio::test]
    async fn get_device_info_fails_on_token_error() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({ "error_code": "DeviceToken is err" })),
            )
            .mount(&server)
            .await;

        let err = get_device_info(host(&server)).await.unwrap_err();
        assert!(err.starts_with(proto::TOKEN_REQUIRED_ERROR), "{err}");
    }

    async fn device_answering(reply: Value) -> MockServer {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(body_json(json!({ "Command": "Channel/GetAllConf" })))
            .respond_with(ResponseTemplate::new(200).set_body_json(reply))
            .mount(&server)
            .await;
        server
    }

    #[tokio::test]
    async fn check_device_tells_online_from_token_required() {
        let s = device_answering(json!({ "error_code": 0, "Brightness": 50 })).await;
        assert_eq!(check_device(host(&s)).await, DeviceStatus::Online);

        let s = device_answering(json!({ "error_code": "DeviceToken is err" })).await;
        assert_eq!(check_device(host(&s)).await, DeviceStatus::TokenRequired);
    }

    #[tokio::test]
    async fn check_device_reports_no_device() {
        assert_eq!(check_device("127.0.0.1:9".into()).await, DeviceStatus::Unreachable);

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_string("<html></html>"))
            .mount(&server)
            .await;
        assert_eq!(check_device(host(&server)).await, DeviceStatus::Unreachable, "not a Divoom device");
    }

    #[test]
    fn device_status_is_snake_case_in_js() {
        assert_eq!(serde_json::to_value(DeviceStatus::TokenRequired).unwrap(), "token_required");
    }
}
