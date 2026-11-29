//! Dota 2 Game State Integration (GSI).
//!
//! Dota 2 posts the game state as JSON to every endpoint listed in
//! `<dota>/game/dota/cfg/gamestate_integration/*.cfg`
//! (https://developer.valvesoftware.com/wiki/Counter-Strike:_Global_Offensive_Game_State_Integration
//! describes the same mechanism for CS). `install_dota2_gsi_config` writes such
//! a file pointing at `http://127.0.0.1:GSI_PORT/`, and a small HTTP server here
//! keeps the latest state.
//!
//! The webview polls `get_dota2_status` and, while a match is on, puts the
//! game screens on the device (src/composables/useDota2.ts). Their values are
//! `{dota_*}` placeholders, drawn by the device and served by live_screen.rs
//! through `placeholder_value` below, so they update without re-sending pictures.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// Fixed, because it is written into the game's config file.
pub const GSI_PORT: u16 = 47631;
const CONFIG_FILE_NAME: &str = "gamestate_integration_divoom_monitor.cfg";
/// Dota sends a heartbeat every `heartbeat` seconds of the config (10) even
/// when nothing changes; after this long without one the game is considered closed.
const STALE_AFTER: Duration = Duration::from_secs(35);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_HEADER_BYTES: usize = 8 * 1024;
const MAX_BODY_BYTES: usize = 512 * 1024;

/// Map states in which the player's hero is on screen.
const PLAYING_STATES: &[&str] = &[
    "DOTA_GAMERULES_STATE_STRATEGY_TIME",
    "DOTA_GAMERULES_STATE_TEAM_SHOWCASE",
    "DOTA_GAMERULES_STATE_WAIT_FOR_MAP_TO_LOAD",
    "DOTA_GAMERULES_STATE_PRE_GAME",
    "DOTA_GAMERULES_STATE_GAME_IN_PROGRESS",
];

/// Keys of the `{dota_*}` placeholders. Must match DOTA2_VALUES in src/constants.ts.
pub const VALUE_KEYS: &[&str] = &[
    "dota_hero",
    "dota_level",
    "dota_state",
    "dota_hp",
    "dota_max_hp",
    "dota_mana",
    "dota_max_mana",
    "dota_gold",
    "dota_gpm",
    "dota_xpm",
    "dota_buyback",
    "dota_kills",
    "dota_deaths",
    "dota_assists",
    "dota_lh",
    "dota_dn",
    "dota_streak",
    "dota_radiant",
    "dota_dire",
    "dota_clock",
    "dota_daytime",
];

/// What the screens show; fields keep their snake_case names on the JS side
/// (src/types/dota2.ts).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Dota2Game {
    /// A match with the player's hero is on (hero picked, not finished).
    pub active: bool,
    /// `DOTA_GAMERULES_STATE_*`, if the game is on a map.
    pub game_state: Option<String>,
    /// Internal name, e.g. `npc_dota_hero_antimage`; empty before the pick.
    pub hero: String,
    /// "radiant" or "dire".
    pub team: Option<String>,
    pub level: u32,
    pub alive: bool,
    pub respawn_seconds: u32,
    pub health: u32,
    pub max_health: u32,
    pub mana: u32,
    pub max_mana: u32,
    pub gold: u32,
    pub gpm: u32,
    pub xpm: u32,
    pub buyback_cost: u32,
    pub kills: u32,
    pub deaths: u32,
    pub assists: u32,
    pub last_hits: u32,
    pub denies: u32,
    pub kill_streak: u32,
    pub radiant_score: u32,
    pub dire_score: u32,
    /// Seconds, negative before the horn.
    pub clock_time: i64,
    pub daytime: bool,
    /// Internal item names (`item_blink`) of slots 0–5; `None` for an empty slot.
    pub items: Vec<Option<String>>,
    /// Slots 6–8.
    pub backpack: Vec<Option<String>>,
    pub neutral: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Dota2Status {
    /// The GSI server is listening on `port`.
    pub listening: bool,
    pub port: u16,
    /// Why the server isn't listening (e.g. port taken).
    pub error: Option<String>,
    /// Dota sent something recently (it is running with the config installed).
    pub connected: bool,
    pub game: Dota2Game,
    /// Current text of every `{dota_*}` placeholder, as the device shows it.
    pub values: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Dota2Setup {
    /// The `dota 2 beta` folder, if found.
    pub dota_path: Option<String>,
    pub config_installed: bool,
}

struct Shared {
    server_error: Option<String>,
    listening: bool,
    last_update: Option<Instant>,
    game: Dota2Game,
}

fn shared() -> &'static Mutex<Shared> {
    static SHARED: OnceLock<Mutex<Shared>> = OnceLock::new();
    SHARED.get_or_init(|| {
        Mutex::new(Shared {
            server_error: None,
            listening: false,
            last_update: None,
            game: Dota2Game::default(),
        })
    })
}

fn lock() -> MutexGuard<'static, Shared> {
    shared().lock().unwrap_or_else(|e| e.into_inner())
}

/// The latest game, or an inactive one if Dota has been silent too long.
fn current_game() -> Option<Dota2Game> {
    let shared = lock();
    match shared.last_update {
        Some(at) if at.elapsed() < STALE_AFTER => Some(shared.game.clone()),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn get_dota2_status() -> Dota2Status {
    let game = current_game();
    let connected = game.is_some();
    let game = game.unwrap_or_default();
    let values = VALUE_KEYS
        .iter()
        .map(|key| {
            let value = game_value(key, &game).flatten().unwrap_or_else(|| "--".into());
            (key.to_string(), value)
        })
        .collect();
    let shared = lock();
    Dota2Status {
        listening: shared.listening,
        port: GSI_PORT,
        error: shared.server_error.clone(),
        connected,
        game,
        values,
    }
}

#[tauri::command]
pub fn get_dota2_setup() -> Dota2Setup {
    let dota_path = find_dota_path();
    let config_installed = dota_path
        .as_deref()
        .map(|p| config_path(p).exists())
        .unwrap_or(false);
    Dota2Setup {
        dota_path: dota_path.map(|p| p.to_string_lossy().into_owned()),
        config_installed,
    }
}

/// Writes the GSI config into `dota_path` (or the detected install) and
/// returns the file written. Dota reads it at start, so a running game must be restarted.
#[tauri::command]
pub fn install_dota2_gsi_config(dota_path: Option<String>) -> Result<String, String> {
    let dota_path = match dota_path {
        Some(p) => normalize_dota_path(Path::new(&p))
            .ok_or_else(|| format!("Not a Dota 2 folder: {}", p))?,
        None => find_dota_path().ok_or("Dota 2 was not found")?,
    };
    let file = config_path(&dota_path);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("Failed to create {}: {}", dir.display(), e))?;
    }
    std::fs::write(&file, gsi_config(GSI_PORT))
        .map_err(|e| format!("Failed to write {}: {}", file.display(), e))?;
    Ok(file.to_string_lossy().into_owned())
}

// ---------------------------------------------------------------------------
// Placeholders
// ---------------------------------------------------------------------------

/// For live_screen.rs: `None` if `key` is not a Dota placeholder, `Some(None)`
/// when there is no game data.
pub fn placeholder_value(key: &str) -> Option<Option<String>> {
    if !VALUE_KEYS.contains(&key) {
        return None;
    }
    match current_game() {
        Some(game) => game_value(key, &game),
        None => Some(None),
    }
}

fn game_value(key: &str, g: &Dota2Game) -> Option<Option<String>> {
    let n = |v: u32| Some(v.to_string());
    Some(match key {
        "dota_hero" => (!g.hero.is_empty()).then(|| hero_display_name(&g.hero)),
        "dota_level" => n(g.level),
        "dota_state" => Some(if g.alive || g.hero.is_empty() {
            format!("Level {}", g.level)
        } else {
            format!("Dead {}s", g.respawn_seconds)
        }),
        "dota_hp" => n(g.health),
        "dota_max_hp" => n(g.max_health),
        "dota_mana" => n(g.mana),
        "dota_max_mana" => n(g.max_mana),
        "dota_gold" => n(g.gold),
        "dota_gpm" => n(g.gpm),
        "dota_xpm" => n(g.xpm),
        "dota_buyback" => n(g.buyback_cost),
        "dota_kills" => n(g.kills),
        "dota_deaths" => n(g.deaths),
        "dota_assists" => n(g.assists),
        "dota_lh" => n(g.last_hits),
        "dota_dn" => n(g.denies),
        "dota_streak" => n(g.kill_streak),
        "dota_radiant" => n(g.radiant_score),
        "dota_dire" => n(g.dire_score),
        "dota_clock" => Some(format_clock(g.clock_time)),
        "dota_daytime" => Some(if g.daytime { "Day" } else { "Night" }.to_string()),
        _ => return None,
    })
}

fn format_clock(seconds: i64) -> String {
    let sign = if seconds < 0 { "-" } else { "" };
    let s = seconds.unsigned_abs();
    format!("{}{}:{:02}", sign, s / 60, s % 60)
}

/// `npc_dota_hero_antimage` → `Anti-Mage`. Internal names that differ from
/// the shown ones are listed; the rest are title-cased.
pub fn hero_display_name(internal: &str) -> String {
    let short = internal.trim_start_matches("npc_dota_hero_");
    let known = match short {
        "antimage" => "Anti-Mage",
        "abyssal_underlord" => "Underlord",
        "centaur" => "Centaur Warrunner",
        "doom_bringer" => "Doom",
        "furion" => "Nature's Prophet",
        "life_stealer" => "Lifestealer",
        "magnataur" => "Magnus",
        "necrolyte" => "Necrophos",
        "nevermore" => "Shadow Fiend",
        "obsidian_destroyer" => "Outworld Destroyer",
        "queenofpain" => "Queen of Pain",
        "rattletrap" => "Clockwerk",
        "shredder" => "Timbersaw",
        "skeleton_king" => "Wraith King",
        "treant" => "Treant Protector",
        "vengefulspirit" => "Vengeful Spirit",
        "windrunner" => "Windranger",
        "wisp" => "Io",
        "zuus" => "Zeus",
        "keeper_of_the_light" => "Keeper of the Light",
        "skywrath_mage" => "Skywrath Mage",
        "drow_ranger" => "Drow Ranger",
        _ => "",
    };
    if !known.is_empty() {
        return known.to_string();
    }
    short
        .split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(c) => c.to_uppercase().chain(chars).collect::<String>(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

// ---------------------------------------------------------------------------
// GSI payload
// ---------------------------------------------------------------------------

fn parse_payload(payload: &Value) -> Dota2Game {
    let map = &payload["map"];
    let player = &payload["player"];
    let hero = &payload["hero"];
    let items = &payload["items"];

    let num = |v: &Value| v.as_u64().map(|n| n.min(u32::MAX as u64) as u32).unwrap_or(0);
    let item = |slot: &str| {
        items[slot]["name"]
            .as_str()
            .filter(|name| !name.is_empty() && *name != "empty")
            .map(str::to_string)
    };

    let game_state = map["game_state"].as_str().map(str::to_string);
    let hero_name = hero["name"]
        .as_str()
        .filter(|n| n.starts_with("npc_dota_hero_"))
        .unwrap_or("")
        .to_string();
    let active = !hero_name.is_empty()
        && game_state.as_deref().is_some_and(|s| PLAYING_STATES.contains(&s));

    Dota2Game {
        active,
        game_state,
        hero: hero_name,
        team: player["team_name"].as_str().map(str::to_string),
        level: num(&hero["level"]),
        alive: hero["alive"].as_bool().unwrap_or(true),
        respawn_seconds: num(&hero["respawn_seconds"]),
        health: num(&hero["health"]),
        max_health: num(&hero["max_health"]),
        mana: num(&hero["mana"]),
        max_mana: num(&hero["max_mana"]),
        gold: num(&player["gold"]),
        gpm: num(&player["gpm"]),
        xpm: num(&player["xpm"]),
        buyback_cost: num(&hero["buyback_cost"]),
        kills: num(&player["kills"]),
        deaths: num(&player["deaths"]),
        assists: num(&player["assists"]),
        last_hits: num(&player["last_hits"]),
        denies: num(&player["denies"]),
        kill_streak: num(&player["kill_streak"]),
        radiant_score: num(&map["radiant_score"]),
        dire_score: num(&map["dire_score"]),
        clock_time: map["clock_time"].as_i64().unwrap_or(0),
        daytime: map["daytime"].as_bool().unwrap_or(true),
        items: (0..6).map(|i| item(&format!("slot{}", i))).collect(),
        backpack: (6..9).map(|i| item(&format!("slot{}", i))).collect(),
        neutral: item("neutral0"),
    }
}

// ---------------------------------------------------------------------------
// HTTP server
// ---------------------------------------------------------------------------

/// Starts the GSI server; called once at app start. Only this PC can reach it.
pub async fn start_gsi_server() {
    match TcpListener::bind(("127.0.0.1", GSI_PORT)).await {
        Ok(listener) => serve(listener).await,
        Err(e) => {
            lock().server_error = Some(format!("Port {} is not available: {}", GSI_PORT, e));
        }
    }
}

async fn serve(listener: TcpListener) {
    lock().listening = true;
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                tauri::async_runtime::spawn(async move {
                    let _ = handle(stream).await;
                });
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
        }
    }
}

async fn handle(mut stream: TcpStream) -> std::io::Result<()> {
    let body = match tokio::time::timeout(REQUEST_TIMEOUT, read_post_body(&mut stream)).await {
        Ok(Ok(Some(body))) => body,
        _ => {
            stream.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await?;
            return stream.shutdown().await;
        }
    };
    if let Ok(payload) = serde_json::from_slice::<Value>(&body) {
        let game = parse_payload(&payload);
        let mut shared = lock();
        shared.last_update = Some(Instant::now());
        shared.game = game;
    }
    stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await?;
    stream.shutdown().await
}

/// Body of a `POST` with `Content-Length`; `None` for anything else.
async fn read_post_body(stream: &mut TcpStream) -> std::io::Result<Option<Vec<u8>>> {
    let mut data = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        if let Some(pos) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        if data.len() > MAX_HEADER_BYTES {
            return Ok(None);
        }
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            return Ok(None);
        }
        data.extend_from_slice(&chunk[..n]);
    };
    let Some(length) = parse_post_headers(&String::from_utf8_lossy(&data[..header_end])) else {
        return Ok(None);
    };
    if length > MAX_BODY_BYTES {
        return Ok(None);
    }
    while data.len() < header_end + length {
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            return Ok(None);
        }
        data.extend_from_slice(&chunk[..n]);
    }
    Ok(Some(data[header_end..header_end + length].to_vec()))
}

/// `Content-Length` of a `POST` request head.
fn parse_post_headers(head: &str) -> Option<usize> {
    let mut lines = head.lines();
    if !lines.next()?.starts_with("POST ") {
        return None;
    }
    lines.find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case("content-length")
            .then(|| value.trim().parse().ok())
            .flatten()
    })
}

// ---------------------------------------------------------------------------
// Install
// ---------------------------------------------------------------------------

fn gsi_config(port: u16) -> String {
    format!(
        r#""Divoom Monitor"
{{
    "uri"           "http://127.0.0.1:{port}/"
    "timeout"       "5.0"
    "buffer"        "0.1"
    "throttle"      "0.5"
    "heartbeat"     "10.0"
    "data"
    {{
        "provider"  "1"
        "map"       "1"
        "player"    "1"
        "hero"      "1"
        "items"     "1"
    }}
}}
"#
    )
}

fn config_path(dota_path: &Path) -> PathBuf {
    dota_path
        .join("game")
        .join("dota")
        .join("cfg")
        .join("gamestate_integration")
        .join(CONFIG_FILE_NAME)
}

/// Accepts the `dota 2 beta` folder or one inside it (e.g. `game/dota`).
fn normalize_dota_path(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .find(|p| p.join("game").join("dota").is_dir())
        .map(Path::to_path_buf)
}

fn find_dota_path() -> Option<PathBuf> {
    steam_libraries()
        .into_iter()
        .map(|lib| lib.join("steamapps").join("common").join("dota 2 beta"))
        .find(|p| p.join("game").join("dota").is_dir())
}

/// Steam's own folder first, then the libraries listed in its `libraryfolders.vdf`.
fn steam_libraries() -> Vec<PathBuf> {
    let mut roots = steam_roots();
    let mut libraries = Vec::new();
    for root in &roots {
        if let Ok(vdf) = std::fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")) {
            libraries.extend(library_paths_from_vdf(&vdf).into_iter().map(PathBuf::from));
        }
    }
    roots.append(&mut libraries);
    let mut unique: Vec<PathBuf> = Vec::new();
    for path in roots {
        if path.is_dir() && !unique.contains(&path) {
            unique.push(path);
        }
    }
    unique
}

fn library_paths_from_vdf(vdf: &str) -> Vec<String> {
    vdf.lines()
        .filter_map(|line| {
            let line = line.trim();
            if !line.starts_with("\"path\"") {
                return None;
            }
            line.split('"').nth(3).map(|p| p.replace("\\\\", "\\"))
        })
        .collect()
}

fn steam_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    #[cfg(target_os = "windows")]
    {
        if let Some(path) = steam_path_from_registry() {
            roots.push(path);
        }
        roots.push(PathBuf::from(r"C:\Program Files (x86)\Steam"));
        roots.push(PathBuf::from(r"C:\Program Files\Steam"));
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            roots.push(home.join(".steam").join("steam"));
            roots.push(home.join(".local").join("share").join("Steam"));
            roots.push(home.join("Library").join("Application Support").join("Steam"));
        }
    }
    roots
}

#[cfg(target_os = "windows")]
fn steam_path_from_registry() -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let output = std::process::Command::new("reg")
        .args(["query", r"HKCU\Software\Valve\Steam", "/v", "SteamPath"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    // "    SteamPath    REG_SZ    c:/program files (x86)/steam"
    let line = text.lines().find(|l| l.contains("SteamPath"))?;
    let value = line.split("REG_SZ").nth(1)?.trim();
    (!value.is_empty()).then(|| PathBuf::from(value.replace('/', "\\")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn playing_payload() -> Value {
        json!({
            "provider": { "name": "Dota 2", "appid": 570 },
            "map": {
                "game_state": "DOTA_GAMERULES_STATE_GAME_IN_PROGRESS",
                "clock_time": 754, "daytime": false,
                "radiant_score": 12, "dire_score": 9
            },
            "player": {
                "team_name": "radiant", "gold": 1820, "gpm": 512, "xpm": 640,
                "kills": 7, "deaths": 2, "assists": 11, "last_hits": 143,
                "denies": 12, "kill_streak": 3
            },
            "hero": {
                "name": "npc_dota_hero_nevermore", "level": 14, "alive": false,
                "respawn_seconds": 23, "buyback_cost": 1105,
                "health": 0, "max_health": 1650, "mana": 400, "max_mana": 900
            },
            "items": {
                "slot0": { "name": "item_power_treads" },
                "slot1": { "name": "empty" },
                "slot2": { "name": "item_black_king_bar" },
                "slot6": { "name": "item_ward_observer" },
                "neutral0": { "name": "item_mysterious_hat" }
            },
            "previously": { "player": { "gold": 1700 } }
        })
    }

    #[test]
    fn parses_a_match_in_progress() {
        let g = parse_payload(&playing_payload());
        assert!(g.active);
        assert_eq!(g.hero, "npc_dota_hero_nevermore");
        assert_eq!(g.team.as_deref(), Some("radiant"));
        assert_eq!((g.kills, g.deaths, g.assists), (7, 2, 11));
        assert_eq!((g.gold, g.gpm, g.buyback_cost), (1820, 512, 1105));
        assert_eq!((g.radiant_score, g.dire_score), (12, 9));
        assert_eq!(
            g.items,
            vec![
                Some("item_power_treads".into()),
                None,
                Some("item_black_king_bar".into()),
                None,
                None,
                None
            ]
        );
        assert_eq!(g.backpack, vec![Some("item_ward_observer".into()), None, None]);
        assert_eq!(g.neutral.as_deref(), Some("item_mysterious_hat"));
    }

    #[test]
    fn menu_hero_pick_and_post_game_are_not_active() {
        assert!(!parse_payload(&json!({ "provider": { "appid": 570 } })).active);

        let mut picking = playing_payload();
        picking["map"]["game_state"] = json!("DOTA_GAMERULES_STATE_HERO_SELECTION");
        picking["hero"] = json!({ "id": -1 });
        assert!(!parse_payload(&picking).active);

        let mut finished = playing_payload();
        finished["map"]["game_state"] = json!("DOTA_GAMERULES_STATE_POST_GAME");
        assert!(!parse_payload(&finished).active);

        let mut strategy = playing_payload();
        strategy["map"]["game_state"] = json!("DOTA_GAMERULES_STATE_STRATEGY_TIME");
        assert!(parse_payload(&strategy).active);
    }

    #[test]
    fn formats_values() {
        let g = parse_payload(&playing_payload());
        let v = |key| game_value(key, &g).flatten().unwrap();
        assert_eq!(v("dota_hero"), "Shadow Fiend");
        assert_eq!(v("dota_state"), "Dead 23s");
        assert_eq!(v("dota_clock"), "12:34");
        assert_eq!(v("dota_daytime"), "Night");
        assert_eq!(v("dota_gold"), "1820");
        assert_eq!(format_clock(-75), "-1:15");
        assert_eq!(format_clock(5), "0:05");
        assert!(game_value("cpu", &g).is_none());
        assert!(VALUE_KEYS.iter().all(|k| game_value(k, &g).is_some()));
    }

    #[test]
    fn hero_names() {
        assert_eq!(hero_display_name("npc_dota_hero_antimage"), "Anti-Mage");
        assert_eq!(hero_display_name("npc_dota_hero_crystal_maiden"), "Crystal Maiden");
        assert_eq!(hero_display_name("npc_dota_hero_zuus"), "Zeus");
    }

    #[test]
    fn reads_content_length_of_posts_only() {
        assert_eq!(
            parse_post_headers("POST / HTTP/1.1\r\nHost: 127.0.0.1\r\ncontent-length: 42\r\n\r\n"),
            Some(42)
        );
        assert_eq!(parse_post_headers("GET / HTTP/1.1\r\nContent-Length: 4\r\n\r\n"), None);
        assert_eq!(parse_post_headers("POST / HTTP/1.1\r\n\r\n"), None);
    }

    #[test]
    fn reads_steam_libraries() {
        let vdf = r#"
"libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"label"		""
	}
	"1"
	{
		"path"		"D:\\SteamLibrary"
	}
}"#;
        assert_eq!(
            library_paths_from_vdf(vdf),
            vec![r"C:\Program Files (x86)\Steam", r"D:\SteamLibrary"]
        );
    }

    #[test]
    fn config_points_at_the_server() {
        let cfg = gsi_config(GSI_PORT);
        assert!(cfg.contains("\"uri\"           \"http://127.0.0.1:47631/\""));
        assert!(cfg.contains("\"items\"     \"1\""));
    }

    #[tokio::test]
    async fn server_keeps_the_posted_state() {
        // Any free port: the app may be running and holding GSI_PORT.
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tauri::async_runtime::spawn(serve(listener));
        let body = playing_payload().to_string();
        let client = reqwest::Client::new();
        let mut sent = false;
        for _ in 0..50 {
            if client
                .post(format!("http://127.0.0.1:{}/", port))
                .body(body.clone())
                .send()
                .await
                .is_ok_and(|r| r.status().is_success())
            {
                sent = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(sent, "GSI server did not answer");
        let status = get_dota2_status();
        assert!(status.connected && status.game.active);
        assert_eq!(status.values["dota_kills"], "7");
        assert_eq!(placeholder_value("dota_radiant"), Some(Some("12".into())));
    }
}
