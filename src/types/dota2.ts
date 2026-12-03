/** Mirrors `Dota2Game` in src-tauri/src/dota2.rs (snake_case kept). */
export interface Dota2Game {
  active: boolean;
  game_state: string | null;
  /** Internal name, e.g. `npc_dota_hero_antimage`; empty before the pick. */
  hero: string;
  team: 'radiant' | 'dire' | string | null;
  level: number;
  alive: boolean;
  respawn_seconds: number;
  health: number;
  max_health: number;
  mana: number;
  max_mana: number;
  gold: number;
  gpm: number;
  xpm: number;
  buyback_cost: number;
  kills: number;
  deaths: number;
  assists: number;
  last_hits: number;
  denies: number;
  kill_streak: number;
  radiant_score: number;
  dire_score: number;
  clock_time: number;
  daytime: boolean;
  /** Internal item names of slots 0–5 (`item_blink`), null for an empty slot. */
  items: (string | null)[];
  backpack: (string | null)[];
  neutral: string | null;
}

export interface Dota2Status {
  listening: boolean;
  port: number;
  error: string | null;
  /** Dota sent something recently. */
  connected: boolean;
  game: Dota2Game;
  /** Current text of every `{dota_*}` placeholder. */
  values: Record<string, string>;
}

export interface Dota2Setup {
  dota_path: string | null;
  config_installed: boolean;
}
