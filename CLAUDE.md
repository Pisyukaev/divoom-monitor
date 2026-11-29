# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project

PixelHub (repository and executable: `divoom-monitor`) is a Tauri 2 desktop app (Rust backend + Vue 3/TypeScript/Element Plus frontend) for controlling Divoom devices over the local network: device settings, per-screen image/text editing, and a "PC Monitor" mode that streams CPU/GPU/RAM/disk metrics to the device. On Windows, temperatures come from a separate .NET 8 sidecar built on LibreHardwareMonitor. The Times Gate (5 × 128×128 LCDs) is the most fully supported device; most screen-editing code assumes its layout.

## Commands

Package manager is **pnpm**. Rust unit tests cover the Divoom API layer (`pnpm test` = `cargo test`); there are no frontend tests and no linter, so type-checking is the other correctness gate.

```bash
pnpm install
pnpm build:sidecar      # dotnet publish -> src-tauri/sidecar/ + download PawnIO setup -> src-tauri/redist/ (Windows, needs .NET 8 SDK)
pnpm sidecar:install    # (UAC) rebuild sidecar, install PawnIO, register/restart the dev service; also sidecar:uninstall / sidecar:status
pnpm start              # tauri dev (runs `pnpm dev` = Vite on :1420, strictPort)
pnpm start:linux        # same, with WEBKIT_DISABLE_COMPOSITING_MODE=1
pnpm build              # vue-tsc --noEmit && vite build  (frontend type-check + bundle)
pnpm tauri build        # full installer; beforeBuildCommand runs build:sidecar + build
cargo check --manifest-path src-tauri/Cargo.toml   # fast Rust check
```

UI-only work doesn't need Rust: `pnpm dev` serves the frontend at http://localhost:1420, and outside Tauri `src/dev/mockTauri.ts` mocks every `invoke` (fake devices, settings, metrics). The mock is loaded only when `import.meta.env.DEV` and is not part of production builds. When you add a Tauri command, add a case to that mock too.

`pnpm tauri build` always rebuilds the sidecar, so it needs the .NET SDK even if you only changed frontend code. Without the sidecar the app still runs; it falls back to `sysinfo`/WMI/NVML and temperatures may be missing.

Releases: pushing to the `release` branch (or manual dispatch) runs `.github/workflows/release.yml` on `windows-latest`, which creates a **draft** GitHub release via tauri-action, signed with `TAURI_SIGNING_PRIVATE_KEY`. The version must be bumped in three places that are kept in sync: `package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`. The in-app updater reads `releases/latest/download/latest.json`.

## Architecture

### Three processes

1. **Vue webview** (`src/`) holds UI and nearly all persisted state, in `localStorage`.
2. **Rust core** (`src-tauri/src/`) exposes `#[tauri::command]`s and does all network I/O to devices and Divoom cloud, plus image processing.
3. **HardwareMonitorCli** (`hardware-monitor-cli/Program.cs`) is a .NET Worker that serves sensor JSON at `http://localhost:8765/`. It opens the port first and returns 503 until LibreHardwareMonitor has initialised.
   - **CPU temperature needs two things.** LibreHardwareMonitor ≥0.9.5 reads it through the **PawnIO** kernel driver (WinRing0 is gone). PawnIO must be installed system-wide (the NuGet package does not install it), and the reading process must be privileged. When the temperature is missing, the JSON field `cpu_temperature_issue` (`not_elevated` / `no_driver`; the Rust fallback adds `no_sidecar`) explains why, and the PC Monitor tab shows the reason.
   - **Production.** The NSIS hooks (`src-tauri/nsis/hooks.nsh`) do the setup at install time, which is why the installer is `perMachine`. PREINSTALL runs `net stop` so updates can overwrite the locked exe. POSTINSTALL runs the bundled `redist/PawnIO_setup.exe -install -silent` (pinned and hash-checked by `scripts/fetch-pawnio.ps1`), then registers the auto-start LocalSystem service with a quoted binPath. Uninstall removes the service and leaves PawnIO, because the driver is shared with other apps.
   - **Dev.** `system_metrics::start_sidecar_service` waits up to 30 s for the port when the service is registered (an unelevated app can't start it). Otherwise it spawns the exe as an unelevated child from `LHM_SIDECAR_PATH` (via `.env`, loaded by `dotenvy`) or `<exe_dir>/sidecar/`, which means no CPU temperature. Use `pnpm sidecar:install` to get the real setup.

### Talking to devices

- Official API docs: http://doc.divoom-gz.com/web/#/12 (section "TimeGate"). Payload builders and response parsers are in `divoom_protocol.rs` (pure, tested against the docs' examples); keep new commands there.
- `divoom_api.rs` is the single transport: every device command is `POST http://<ip>/post` with JSON `{"Command": "...", ...}` (default 500 ms timeout; image upload uses 1 s). A non-zero `error_code` from the device (number or string), or `ReturnCode` from the cloud, is returned as `Err`. Exception: newer Times Gate firmware answers `"DeviceToken is err"` to every request without a valid `LocalToken` (an undocumented numeric body field, shown in the Divoom app under the device's settings). Verified on a device: writes such as images and brightness are still applied, so this reply passes as success; reads come back empty, so `get_device_info` checks `is_token_error` and fails with `LOCAL_TOKEN_REQUIRED: ...`, and the control screen then keeps the controls with unknown values.
- Live screen values: a text with placeholders such as `{cpu}` or `{gpu_temp}` (`LIVE_VALUES` in `constants.ts`, rendered by `live_screen.rs#render_template`) is drawn by the device itself. `sendScreen` renders the screen without those texts and calls `send_live_screen`, which keeps the background (as a 128×128 GIF) and templates in memory and sends `Draw/SendHttpItemList` with type-23 items. Their URLs point to an HTTP server inside the app (`live_screen.rs`, port 47630 or any free one, on the PC's LAN address towards the device); the device downloads the background once and polls each value every 2 s, so nothing flickers. Re-sending a full picture each second instead flashed "loading..." on ~1 in 10 sends. Verified on a Times Gate: it hangs on "loading..." with a 64×64 background or a font id it lacks (only `DEVICE_FONTS` are known to work); type-22 fixed-text items don't show; `Draw/SendHttpText` rejects x, y or width above 64 ("Request data illegal json"). The device must reach the PC: the installer adds a Windows Firewall rule (`hooks.nsh`); in dev Windows asks once. Values stop updating while the app isn't running. Sending a static picture to a screen (`send_image`) drops its live state.
- Static screen text is drawn into the picture: `utils/screenRender.ts` draws each screen (image with `object-fit: cover`, then texts clipped to their area) on a 128×128 canvas in the webview and sends the PNG with `upload_image_data` → `Draw/SendHttpGif`. URL images are fetched by Rust (`fetch_image_base64`) because a cross-origin image would taint the canvas. `ScreenPreview.vue` shows that same rendered picture, so the preview matches the device; fonts are Windows fonts (`FONT_OPTIONS`, ids 0–7 kept from older configs). The screen editor sends 400 ms after the last edit; startup re-sends only screens with an image or texts.
- "On the device now": the strip above the device tabs (`DeviceScreensNow.vue`) and the Times Gate home card (`DeviceCardScreens.vue`) both use `composables/useDeviceScreensNow.ts`, which polls each device once, shared, while any of them is shown. It combines two sources, because the device can't return a picture of its screens:
  - Dials chosen in the Divoom app: `Get5LcdInfoV2` gives each LCD's `LcdClockId` and `ClockImagePixelId`, a file at `https://f.divoom-gz.com/<id>` in Divoom's "pixel bean" format. `dial_preview.rs` (`get_dial_previews`, polled every 15 s) downloads and decodes it to PNG/GIF, cached by id. It handles format 0x1A (64×64: palette indices LSB-first in 16×16 tiles; 128×128: quadtree of local palettes) and 0x12 (AES-128-CBC + LZO, RGB in 16×16 tiles), following github.com/fabkury/servoom, and was checked against the real device's dials. Some dials have no preview id (e.g. 57 "Cloud Channel"). `LcdSelectIndex` per LCD: 0 a dial, 1 the gallery, 3 a community picture (with its own preview).
  - Whole-device dials ("Темы → Обычный циферблат", one design over all five screens) are not in `Get5LcdInfoV2` (`ChannelType` stays 1). `Channel/Get5LcdClockListV2` lists them with `ClickTime` (when last picked) and `PreviewImageId`, a 1450×266 WebP of the five screens side by side that `split_screens` cuts into five 128×128 previews. `Channel/GetClockList` is the per-screen dial catalogue; both give the dial names. Both answer without an account token with `{"DeviceId", "DeviceType": "LCD"}`; they are not in the official docs and were found by trying names (the cloud answers "Command is not match" for unknown ones and "Token is not match" for ones that need a login, e.g. `Channel/GetClockInfo`, `StoreClockGetList`).
  - What the app sent over a dial: `screen_state.rs` remembers each successful send (picture, live screen, selected dial with the PC Monitor values) with its age; `get_device_screens` returns it every 2 s, drawn by `utils/deviceScreenRender.ts`. In memory only.
  - Neither the cloud nor the device says which mode is on (checked 2026-11-29): with a LocalToken the device's `Channel/GetIndex` gives only `SelectIndex` per screen (all 0 for a whole dial and for plain per-screen dials), `Channel/GetClockInfo`, `Channel/GetConfig`, `Channel/GetCustomPageIndex`, `Device/GetClockInfo`, `Sys/GetConf` return nothing, `Draw/GetHttpGifId` only a `PicId`, and the same in both modes; `Channel/Get5LcdInfo*` / `GetLcdInfo` are rejected. **Don't probe a device with guessed commands**: a batch of ~35 of them rebooted the Times Gate once and froze its screens another time. So the newer event wins: the whole dial's `ClickTime` (server clock, within seconds of the PC's) against the last change of the per-screen dials seen by the app, kept in localStorage `dial_state_<ip>`; dials are polled every 5 s. On the first sight of a device only a whole dial picked from then on is shown. Going back to the *same* set of per-screen dials changes nothing anywhere (cloud logged every 3 s), so the strip header has a whole / per-screen switch that records that event by hand. A picture sent by the app wins until a dial is picked after it.
  - `DIVOOM_IP=<ip> DIAL_PREVIEW_DIR=<dir> cargo test -- --ignored real_device_previews` writes the current dials' previews (and the last whole dial's five screens) to files.
- Dota 2: `dota2.rs` listens for Game State Integration posts on `127.0.0.1:47631` (fixed, because it is written into `<dota 2 beta>/game/dota/cfg/gamestate_integration/gamestate_integration_divoom_monitor.cfg` by `install_dota2_gsi_config`) and serves `{dota_*}` placeholders to live screens. `composables/useDota2.ts` polls `get_dota2_status` every second; for devices with `dota2_<ip>.enabled`, a match start marks the device (`dota2_restore_<ip>`), notes its dials (`dota2_dials_<ip>`, last good cloud reading), pauses PC Monitor and sends the five screens from `utils/dota2Screens.ts` (hero/item images from the Steam CDN); only screens whose background changed are re-sent, and all are re-sent if the device stops polling them (`get_live_screen_idle`). Match end puts the dials back with `select_lcd_clock` (switching one screen to another dial and back: re-selecting the same dial does nothing, the toggle redraws all screens), then re-sends saved screen configs and resumes PC Monitor. Type-23 texts ignore `align` on the device, so game values are placed by x. In dev, `__mockDota2(true)` in the console simulates a match.
- `LocalToken` is per device. The frontend persists it (`utils/localToken.ts`) and pushes it to Rust with `set_local_token`; `divoom_api.rs` keeps it in memory by IP and adds it to every `send_command` for that IP. The Rust copy is lost on restart, so `App.vue` awaits `syncLocalTokens()` before starting any device loop. Tests run it against a `wiremock` server; cloud calls take a base URL for that reason (`*_at` / `*_from` functions).
- **Discovery is cloud-based, not LAN scanning**: `scan_devices` calls `https://app.divoom-gz.com/Device/ReturnSameLANDevice`, and `Hardware` codes are mapped to model names there (400 = Times Gate, 401–408 = Pixoo/Ditoo variants). A device the Divoom cloud does not report will not appear.
- `get_lcd_info` also needs the cloud (`Channel/Get5LcdInfoV2`, POST with JSON body) to get `DeviceId` and the selected `LcdIndependence` (`selectedIndependence` in `types/system.ts`), which are required to activate PC Monitor (`Channel/SetClockSelectId`, `ClockId: 625`) before metrics are pushed with `Device/UpdatePCParaInfo`.
- Images are resized to exactly 128×128, JPEG-encoded, base64'd, and sent as `Draw/SendHttpGif` with an `LcdArray` one-hot over 5 screens. `PicID` comes from a process-global counter starting at 1000.
- Many setter commands in `device_commands.rs` swallow errors and return `()`; the frontend cannot tell whether they succeeded.

### Adding a Tauri command

A new command must be wired in **all** of these, or it fails at runtime with no compile error:
- the function in the appropriate `src-tauri/src/*_commands.rs` / module,
- `tauri::generate_handler![...]` in `src-tauri/src/lib.rs`,
- the `commands` tuple in `src/constants.ts` if it goes through the typed `invokeCommand` helper (`src/api/common.ts`); otherwise a wrapper in `src/api/*.ts`,
- `src-tauri/capabilities/default.json` if it needs a plugin permission.

Tauri converts Rust `snake_case` args to camelCase on the JS side (`ip_address` becomes `ipAddress`), but fields **inside** a serde struct argument keep their Rust names (`text_width`, not `textWidth`). Return structs are also snake_case in TS (`src/types/*.ts` mirror `models.rs`).

### Frontend state and startup

- Layout: `App.vue` is a shell with a persistent `AppSidebar` (device list and settings) and a `<RouterView>`. The discovered device list is module-level shared state in `composables/useDevices.ts` and is scanned once per session. Design tokens and shared classes (`.app-page`, `.app-card`, ...) live in `src/styles/theme.css`, which overrides Element Plus `--el-*` variables for light and `html.dark`.
- Routes: `/` home (device cards), `/settings` app settings, `/device/:id/{common,display,system,games}` (control, Times Gate screens, PC Monitor, game screens). The `display` and `games` tabs are hidden for devices other than Times Gate. `:id` is `encodeURIComponent(ip || mac || name)` (`getDeviceRouteId` in `useDevices.ts`, duplicated in `useAutoSendConfig.ts`); `utils/device.ts#parseDeviceIp` gets the IP back.
- localStorage keys: `screen_configs_<deviceId>` (Times Gate screen editor, `ScreenManager.vue`), `pc_monitor_<ip>` (PC Monitor settings), `dota2_<ip>` / `dota2_restore_<ip>` / `dota2_dials_<ip>` (game screens), `local_token_<ip>` (device LocalToken), `dial_state_<ip>` (dials seen in the cloud, for "On the device now"), plus theme, `app_locale`, `sidebarWidth`.
- On app mount, `App.vue` calls `startPcMonitorForAllDevices()` (re-activates ClockId 625 with retries, then pushes metrics every 2 s from a `setInterval` in the webview) and `sendConfigsToAllDevices()` (re-scans and re-sends saved screen configs). Both loops live in the webview, so they only run while the webview is alive (including when hidden to tray).
- The only setting persisted on the Rust side is `close_to_tray` (`app_settings.rs`, written to `<app_data_dir>/settings.json`), because the window-close handler needs it before JS runs. Autostart passes `--minimized`, which hides the window at launch.
- UI strings go through vue-i18n; add keys to both `src/i18n/locales/en.ts` and `ru.ts`. The tray menu labels in `lib.rs` are hard-coded Russian.

### Platform notes

- Windows-only code is behind `cfg(target_os = "windows")` (WMI, NVML, `CREATE_NO_WINDOW`, `sc`/`taskkill`). Keep non-Windows builds compiling when touching `system_metrics.rs`.
- `stop_sidecar_service` runs on quit, on close when not minimizing to tray, and from the panic hook. It only kills a child process the app spawned itself; the service keeps running.
- Code comments are a mix of English and Russian.
