import type { Dota2Game } from '../types/dota2';
import type { ScreenConfig, TextElement } from '../types/screen';
import { loadScreenImage, SCREEN_SIZE, type ScreenPainter } from './screenRender';

/**
 * The five Times Gate screens shown during a Dota 2 match:
 *   0 hero (portrait, level / respawn, HP, mana)
 *   1 gold (gold, GPM, buyback)
 *   2 inventory (gold, items, backpack, neutral item)
 *   3 KDA (kills / deaths / assists, last hits, XPM, streak)
 *   4 match (team scores, clock, day / night)
 *
 * Backgrounds and labels are drawn here; the numbers are `{dota_*}`
 * placeholders that the device draws and refreshes itself (live_screen.rs),
 * so only a change of hero, items or team re-sends a picture.
 */
export interface GameScreen {
  config: ScreenConfig;
  paint: ScreenPainter;
  /** Changes when the background must be re-sent. */
  signature: string;
}

const CDN = 'https://cdn.cloudflare.steamstatic.com/apps/dota2/images/dota_react';
const LABEL_FONT = '"Segoe UI", Verdana, sans-serif';

const COLORS = {
  gold: '#FFD34D',
  goldDim: '#E3BE63',
  hp: '#5BE36B',
  mana: '#58A8FF',
  kills: '#5BE36B',
  deaths: '#FF5A5A',
  assists: '#58A8FF',
  xp: '#C9B6FF',
  streak: '#FFB347',
  radiant: '#7DDC6F',
  dire: '#FF6B5A',
};

export function heroImageUrl(hero: string): string {
  return `${CDN}/heroes/${hero.replace(/^npc_dota_hero_/, '')}.png`;
}

export function itemImageUrl(item: string): string {
  const name = item.replace(/^item_/, '');
  return `${CDN}/items/${name.startsWith('recipe_') ? 'recipe' : name}.png`;
}

/**
 * A value the device draws, starting at `x`: `font` is a DEVICE_FONTS id.
 * Always left-aligned: on a Times Gate (2026-11-27, webcam) type-23 texts
 * ignored `align: 2` and were drawn from the left edge of their area, so
 * "centered" values are placed by x for their usual length instead.
 */
function live(
  id: number,
  content: string,
  x: number,
  y: number,
  color: string,
  font = 4,
): TextElement {
  return { id, content, x, y, textWidth: SCREEN_SIZE - x, deviceFont: font, color, alignment: 1 };
}

function label(
  ctx: CanvasRenderingContext2D,
  text: string,
  x: number,
  y: number,
  color: string,
  size = 9,
  align: CanvasTextAlign = 'center',
) {
  ctx.font = `bold ${size}px ${LABEL_FONT}`;
  ctx.fillStyle = color;
  ctx.textAlign = align;
  ctx.textBaseline = 'top';
  ctx.fillText(text, x, y);
}

function verticalGradient(ctx: CanvasRenderingContext2D, top: string, bottom: string, y0 = 0, y1 = SCREEN_SIZE) {
  const g = ctx.createLinearGradient(0, y0, 0, y1);
  g.addColorStop(0, top);
  g.addColorStop(1, bottom);
  ctx.fillStyle = g;
  ctx.fillRect(0, y0, SCREEN_SIZE, y1 - y0);
}

function roundRect(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  ctx.beginPath();
  ctx.moveTo(x + r, y);
  ctx.arcTo(x + w, y, x + w, y + h, r);
  ctx.arcTo(x + w, y + h, x, y + h, r);
  ctx.arcTo(x, y + h, x, y, r);
  ctx.arcTo(x, y, x + w, y, r);
  ctx.closePath();
}

/** Draws `img` into the box like CSS `object-fit: cover`. */
function drawCoverInto(ctx: CanvasRenderingContext2D, img: HTMLImageElement, x: number, y: number, w: number, h: number) {
  const scale = Math.max(w / img.naturalWidth, h / img.naturalHeight);
  const sw = w / scale;
  const sh = h / scale;
  ctx.imageSmoothingQuality = 'high';
  ctx.drawImage(img, (img.naturalWidth - sw) / 2, (img.naturalHeight - sh) / 2, sw, sh, x, y, w, h);
}

async function loadUrl(url: string): Promise<HTMLImageElement | null> {
  try {
    return await loadScreenImage({ type: 'url', source: url });
  } catch {
    return null;
  }
}

async function drawItemSlot(
  ctx: CanvasRenderingContext2D,
  item: string | null,
  x: number,
  y: number,
  w: number,
  h: number,
  alpha = 1,
) {
  ctx.save();
  ctx.globalAlpha = alpha;
  roundRect(ctx, x, y, w, h, 3);
  ctx.fillStyle = '#161B26';
  ctx.fill();
  const img = item ? await loadUrl(itemImageUrl(item)) : null;
  if (img) {
    ctx.save();
    roundRect(ctx, x, y, w, h, 3);
    ctx.clip();
    drawCoverInto(ctx, img, x, y, w, h);
    ctx.restore();
  }
  roundRect(ctx, x + 0.5, y + 0.5, w - 1, h - 1, 3);
  ctx.strokeStyle = img ? 'rgba(255,255,255,0.25)' : '#2A3242';
  ctx.lineWidth = 1;
  ctx.stroke();
  ctx.restore();
}

function heroScreen(game: Dota2Game, heroName: string): GameScreen {
  const paint: ScreenPainter = async (ctx) => {
    verticalGradient(ctx, '#1A1F2B', '#07090D');
    const img = game.hero ? await loadUrl(heroImageUrl(game.hero)) : null;
    if (img) drawCoverInto(ctx, img, 0, 0, SCREEN_SIZE, 82);
    // Fade the portrait into the value area.
    const fade = ctx.createLinearGradient(0, 50, 0, 84);
    fade.addColorStop(0, 'rgba(7,9,13,0)');
    fade.addColorStop(1, 'rgba(7,9,13,1)');
    ctx.fillStyle = fade;
    ctx.fillRect(0, 50, SCREEN_SIZE, 34);
    ctx.fillStyle = '#07090D';
    ctx.fillRect(0, 84, SCREEN_SIZE, SCREEN_SIZE - 84);
    ctx.shadowColor = 'rgba(0,0,0,0.9)';
    ctx.shadowBlur = 3;
    label(ctx, heroName.toUpperCase(), 6, 66, '#FFFFFF', 12, 'left');
  };
  return {
    paint,
    signature: `hero:${game.hero}`,
    config: {
      screenIndex: 0,
      textIds: [],
      texts: [
        live(1, '{dota_state}', 6, 82, COLORS.gold),
        live(2, 'HP {dota_hp}/{dota_max_hp}', 6, 97, COLORS.hp),
        live(3, 'MP {dota_mana}/{dota_max_mana}', 6, 112, COLORS.mana),
      ],
    },
  };
}

function goldScreen(): GameScreen {
  const paint: ScreenPainter = (ctx) => {
    const bg = ctx.createRadialGradient(26, 34, 4, 40, 50, 110);
    bg.addColorStop(0, '#3A2A0C');
    bg.addColorStop(1, '#0B0904');
    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, SCREEN_SIZE, SCREEN_SIZE);
    // Coin.
    const coin = ctx.createRadialGradient(20, 28, 2, 26, 34, 19);
    coin.addColorStop(0, '#FFF1A8');
    coin.addColorStop(0.6, '#F2BC2E');
    coin.addColorStop(1, '#A86F0A');
    ctx.beginPath();
    ctx.arc(26, 34, 18, 0, Math.PI * 2);
    ctx.fillStyle = coin;
    ctx.fill();
    ctx.lineWidth = 2;
    ctx.strokeStyle = '#7A4E05';
    ctx.stroke();
    ctx.beginPath();
    ctx.arc(26, 34, 12, 0, Math.PI * 2);
    ctx.lineWidth = 1.5;
    ctx.strokeStyle = 'rgba(122,78,5,0.7)';
    ctx.stroke();
    label(ctx, 'GOLD', 52, 18, COLORS.goldDim, 9, 'left');
    ctx.fillStyle = 'rgba(227,190,99,0.35)';
    ctx.fillRect(8, 64, 112, 1);
  };
  return {
    paint,
    signature: 'gold',
    config: {
      screenIndex: 1,
      textIds: [],
      texts: [
        live(1, '{dota_gold}', 52, 32, COLORS.gold, 20),
        live(2, 'GPM {dota_gpm}', 8, 74, '#FFFFFF'),
        live(3, 'Buyback {dota_buyback}', 8, 94, COLORS.goldDim),
      ],
    },
  };
}

function inventoryScreen(game: Dota2Game): GameScreen {
  const items = [...game.items, null, null, null, null, null, null].slice(0, 6);
  const backpack = [...game.backpack, null, null, null].slice(0, 3);
  const paint: ScreenPainter = async (ctx) => {
    verticalGradient(ctx, '#121722', '#06080C');
    const w = 40;
    const h = 30;
    const gap = 3;
    const x0 = (SCREEN_SIZE - (3 * w + 2 * gap)) / 2;
    await Promise.all(
      items.map((item, i) =>
        drawItemSlot(ctx, item, x0 + (i % 3) * (w + gap), 17 + Math.floor(i / 3) * (h + gap), w, h)),
    );
    label(ctx, 'BACKPACK', 4, 87, '#5D6578', 7, 'left');
    await Promise.all(
      backpack.map((item, i) => drawItemSlot(ctx, item, 4 + i * 30, 97, 27, 20, 0.6)),
    );
    // Neutral item in a circle.
    const cx = 110;
    const cy = 106;
    const r = 15;
    ctx.save();
    ctx.beginPath();
    ctx.arc(cx, cy, r, 0, Math.PI * 2);
    ctx.fillStyle = '#161B26';
    ctx.fill();
    const neutral = game.neutral ? await loadUrl(itemImageUrl(game.neutral)) : null;
    if (neutral) {
      ctx.clip();
      drawCoverInto(ctx, neutral, cx - r, cy - r, r * 2, r * 2);
    }
    ctx.restore();
    ctx.beginPath();
    ctx.arc(cx, cy, r, 0, Math.PI * 2);
    ctx.lineWidth = 1.5;
    ctx.strokeStyle = neutral ? '#3FA9A0' : '#2A3242';
    ctx.stroke();
  };
  return {
    paint,
    signature: `items:${items.join(',')}|${backpack.join(',')}|${game.neutral ?? ''}`,
    config: {
      screenIndex: 2,
      textIds: [],
      // A live value also lets useDota2 notice when the device drops this screen.
      texts: [live(1, 'Gold {dota_gold}', 4, 1, COLORS.gold)],
    },
  };
}

function kdaScreen(): GameScreen {
  const columns = [
    { title: 'KILLS', color: COLORS.kills, key: 'dota_kills' },
    { title: 'DEATHS', color: COLORS.deaths, key: 'dota_deaths' },
    { title: 'ASSISTS', color: COLORS.assists, key: 'dota_assists' },
  ];
  const colWidth = 42;
  const x0 = (SCREEN_SIZE - 3 * colWidth) / 2;
  const paint: ScreenPainter = (ctx) => {
    verticalGradient(ctx, '#151A2A', '#06070C');
    columns.forEach((col, i) => {
      const x = x0 + i * colWidth;
      ctx.fillStyle = col.color;
      ctx.fillRect(x + 8, 6, colWidth - 16, 2);
      label(ctx, col.title, x + colWidth / 2, 11, col.color, 8);
    });
    ctx.fillStyle = 'rgba(255,255,255,0.12)';
    ctx.fillRect(x0 + colWidth, 12, 1, 30);
    ctx.fillRect(x0 + 2 * colWidth, 12, 1, 30);
    ctx.fillRect(12, 48, 104, 1);
  };
  return {
    paint,
    signature: 'kda',
    config: {
      screenIndex: 3,
      textIds: [],
      texts: [
        ...columns.map((col, i) =>
          live(i + 1, `{${col.key}}`, x0 + i * colWidth + 13, 26, '#FFFFFF', 20)),
        live(4, 'LH {dota_lh} / DN {dota_dn}', 10, 56, '#FFFFFF'),
        live(5, 'XPM {dota_xpm}', 10, 76, COLORS.xp),
        live(6, 'Streak {dota_streak}', 10, 96, COLORS.streak),
      ],
    },
  };
}

function matchScreen(game: Dota2Game): GameScreen {
  const team = game.team === 'radiant' || game.team === 'dire' ? game.team : null;
  const paint: ScreenPainter = (ctx) => {
    ctx.fillStyle = '#07090D';
    ctx.fillRect(0, 0, SCREEN_SIZE, SCREEN_SIZE);
    const half = (x: number, top: string, bottom: string) => {
      const g = ctx.createLinearGradient(0, 0, 0, 58);
      g.addColorStop(0, top);
      g.addColorStop(1, bottom);
      ctx.fillStyle = g;
      ctx.fillRect(x, 0, 64, 58);
    };
    half(0, '#1F6B3A', '#0A1F12');
    half(64, '#7A1F1F', '#220A0A');
    label(ctx, 'RADIANT', 32, 6, COLORS.radiant, 8);
    label(ctx, 'DIRE', 96, 6, COLORS.dire, 8);
    if (team) {
      const x = team === 'radiant' ? 0 : 64;
      ctx.fillStyle = team === 'radiant' ? COLORS.radiant : COLORS.dire;
      ctx.fillRect(x + 14, 54, 36, 3);
    }
    label(ctx, ':', 64, 22, 'rgba(255,255,255,0.6)', 14);
    label(ctx, 'TIME', 64, 64, '#5D6578', 8);
  };
  return {
    paint,
    signature: `match:${team ?? ''}`,
    config: {
      screenIndex: 4,
      textIds: [],
      texts: [
        live(1, '{dota_radiant}', 25, 26, '#FFFFFF', 20),
        live(2, '{dota_dire}', 89, 26, '#FFFFFF', 20),
        live(3, '{dota_clock}', 48, 76, '#FFFFFF', 32),
        live(4, '{dota_daytime}', 50, 98, '#FFD27A'),
      ],
    },
  };
}

/** The five game screens for the current state of the match. */
export function buildDota2Screens(game: Dota2Game, heroName: string): GameScreen[] {
  return [heroScreen(game, heroName), goldScreen(), inventoryScreen(game), kdaScreen(), matchScreen(game)];
}

export const SAMPLE_HERO_NAME = 'Shadow Fiend';

/** A plausible match for previews when no game is running. */
export const SAMPLE_GAME: Dota2Game = {
  active: true,
  game_state: 'DOTA_GAMERULES_STATE_GAME_IN_PROGRESS',
  hero: 'npc_dota_hero_nevermore',
  team: 'radiant',
  level: 14,
  alive: true,
  respawn_seconds: 0,
  health: 1320,
  max_health: 1650,
  mana: 610,
  max_mana: 900,
  gold: 1820,
  gpm: 512,
  xpm: 640,
  buyback_cost: 1105,
  kills: 7,
  deaths: 2,
  assists: 11,
  last_hits: 143,
  denies: 12,
  kill_streak: 3,
  radiant_score: 12,
  dire_score: 9,
  clock_time: 754,
  daytime: false,
  items: ['item_power_treads', 'item_black_king_bar', 'item_blink', null, 'item_magic_wand', 'item_aghanims_shard'],
  backpack: ['item_ward_observer', null, null],
  neutral: 'item_mysterious_hat',
};
