import { invoke } from '@tauri-apps/api/core';
import { readFile } from '@tauri-apps/plugin-fs';

import {
  DEFAULT_DEVICE_FONT,
  DEFAULT_TEXT_ALIGNMENT,
  DEFAULT_TEXT_FONT,
  DEFAULT_TEXT_SIZE,
  DEVICE_FONTS,
  DOTA2_VALUES,
  FONT_OPTIONS,
  LIVE_TEXT_HEIGHT,
  LIVE_VALUES,
  TEXT_ALIGNMENT_OPTIONS,
} from '../constants';
import type { ScreenConfig, ScreenConfigs, ScreenImage, TextElement } from '../types/screen';

/**
 * A Times Gate screen is composed here (image + texts on a 128 × 128 canvas)
 * and sent as one picture with `upload_image_data` → Draw/SendHttpGif. The
 * editor preview shows the same rendered picture.
 *
 * Live texts (with `{cpu}`-style placeholders) are the exception: re-sending
 * the picture on every change makes the screen flash "loading...", so the
 * picture without them becomes a static background and the device draws and
 * updates the values itself (`send_live_screen`, src-tauri/src/live_screen.rs).
 * The preview draws them with sample values in an approximate font.
 */
export const SCREEN_SIZE = 128;

const PLACEHOLDER = /\{([a-z_]+)\}/g;
const SAMPLES = new Map([...LIVE_VALUES, ...DOTA2_VALUES].map((v) => [v.key, v.sample]));

/** True if the text has at least one known placeholder such as `{cpu}`. */
export function isLiveText(text: Pick<TextElement, 'content'>): boolean {
  return [...text.content.matchAll(PLACEHOLDER)].some((m) => SAMPLES.has(m[1]));
}

/**
 * The text as the preview shows it: placeholders replaced by `values` (e.g.
 * the current game), or else by sample values.
 */
export function fillSamples(content: string, values?: Record<string, string>): string {
  return content.replace(PLACEHOLDER, (match, key: string) =>
    values?.[key] ?? SAMPLES.get(key) ?? match);
}

export function deviceFont(font: number | undefined): number {
  return DEVICE_FONTS.some((f) => f.value === font) ? (font as number) : DEFAULT_DEVICE_FONT;
}

export function textFont(font: number | undefined): number {
  return FONT_OPTIONS.some((f) => f.value === font) ? (font as number) : DEFAULT_TEXT_FONT;
}

/** Older configs used 0 (scroll) and 4 (left); both are drawn as left. */
export function textAlignment(alignment: number | undefined): number {
  return TEXT_ALIGNMENT_OPTIONS.some((a) => a.value === alignment)
    ? (alignment as number)
    : DEFAULT_TEXT_ALIGNMENT;
}

export function textSize(text: Pick<TextElement, 'fontSize'>): number {
  return text.fontSize ?? DEFAULT_TEXT_SIZE;
}

export function textFontFamily(font: number | undefined): string {
  return FONT_OPTIONS.find((f) => f.value === textFont(font))?.family ?? 'sans-serif';
}

/** Height of a text's box: the font size plus room for descenders (a device line for live texts). */
export function textBoxHeight(text: Pick<TextElement, 'fontSize' | 'content'>): number {
  if (isLiveText(text)) return LIVE_TEXT_HEIGHT;
  return Math.ceil(textSize(text) * 1.25);
}

const imageCache = new Map<string, Promise<HTMLImageElement>>();

async function imageSource(image: ScreenImage): Promise<string> {
  if (image.type === 'stored') {
    return invoke<string>('read_stored_image', { name: image.source });
  }
  if (image.type === 'local') {
    let bytes: Uint8Array;
    try {
      bytes = await readFile(image.source);
    } catch (e) {
      throw new Error(`${image.source}: ${e instanceof Error ? e.message : String(e)}`);
    }
    return URL.createObjectURL(new Blob([bytes as BlobPart]));
  }
  // Fetched by Rust: a cross-origin <img> would taint the canvas and block export.
  return invoke<string>('fetch_image_base64', { url: image.source });
}

function decodeImage(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error('Failed to decode image'));
    img.src = src;
  });
}

/** Loads (once per source) the image of a screen. Failed loads are retried next time. */
export function loadScreenImage(image: ScreenImage): Promise<HTMLImageElement> {
  const key = `${image.type}:${image.source}`;
  let promise = imageCache.get(key);
  if (!promise) {
    promise = imageSource(image).then(decodeImage);
    promise.catch(() => imageCache.delete(key));
    imageCache.set(key, promise);
  }
  return promise;
}

/** Draws like CSS `object-fit: cover`: fills the screen, crops the overflow. */
function drawCover(ctx: CanvasRenderingContext2D, img: HTMLImageElement) {
  const scale = Math.max(SCREEN_SIZE / img.naturalWidth, SCREEN_SIZE / img.naturalHeight);
  const w = img.naturalWidth * scale;
  const h = img.naturalHeight * scale;
  ctx.imageSmoothingQuality = 'high';
  ctx.drawImage(img, (SCREEN_SIZE - w) / 2, (SCREEN_SIZE - h) / 2, w, h);
}

/**
 * Where a text sits: `x` is its anchor, like point text in an image editor.
 * Left-aligned text starts at x, centered text is centered on x, right-aligned
 * text ends at x. Live texts are always left-aligned: the device ignores
 * `align` for them (see utils/dota2Screens.ts). Only the screen's edges cut text.
 */
export function textAnchorAlign(text: Pick<TextElement, 'content' | 'alignment'>): number {
  return isLiveText(text) ? 1 : textAlignment(text.alignment);
}

/**
 * Older configs placed a text in an area (`x`, `textWidth`) and aligned it
 * there; this turns such a text into the anchor form above, drawn the same way.
 */
export function normalizeText(text: TextElement): TextElement {
  if (text.textWidth === undefined) return text;
  const { textWidth, ...rest } = text;
  const align = textAnchorAlign(text);
  const x = align === 2 ? text.x + textWidth / 2 : align === 3 ? text.x + textWidth : text.x;
  return { ...rest, x: Math.round(x) };
}

export function normalizeConfig<T extends Pick<ScreenConfig, 'texts'>>(config: T): T {
  return config.texts.some((t) => t.textWidth !== undefined)
    ? { ...config, texts: config.texts.map(normalizeText) }
    : config;
}

/** How a text is drawn: the canvas font, the shown string and its anchor. */
function textLayout(source: TextElement, values?: Record<string, string>) {
  const text = normalizeText(source);
  let content = text.content;
  let font: string;
  if (isLiveText(text)) {
    const deviceFontDef = DEVICE_FONTS.find((f) => f.value === deviceFont(text.deviceFont));
    font = `bold ${deviceFontDef?.previewSize ?? 10}px Verdana, sans-serif`;
    content = fillSamples(content, values);
    if (deviceFontDef?.chars) content = [...content].filter((c) => deviceFontDef.chars!.includes(c)).join('');
  } else {
    font = `${textSize(text)}px ${textFontFamily(text.font)}`;
  }
  const align = textAnchorAlign(text);
  const canvasAlign: CanvasTextAlign = align === 2 ? 'center' : align === 3 ? 'right' : 'left';
  return { font, content, canvasAlign, anchorX: text.x, y: text.y };
}

function drawText(ctx: CanvasRenderingContext2D, text: TextElement, values?: Record<string, string>) {
  if (!text.content) return;
  const { font, content, canvasAlign, anchorX, y } = textLayout(text, values);
  ctx.save();
  ctx.font = font;
  ctx.fillStyle = text.color || '#FFFFFF';
  ctx.textBaseline = 'top';
  ctx.textAlign = canvasAlign;
  ctx.fillText(content, anchorX, y);
  ctx.restore();
}

let measureCtx: CanvasRenderingContext2D | null = null;

export interface TextBounds {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** The box a text is drawn in, in screen pixels; it may reach past the screen. */
export function textExtent(text: TextElement): TextBounds {
  measureCtx ??= document.createElement('canvas').getContext('2d');
  const { font, content, canvasAlign, anchorX, y } = textLayout(text);
  let width = 0;
  if (measureCtx) {
    measureCtx.font = font;
    width = Math.ceil(measureCtx.measureText(content).width);
  }
  width = Math.max(width, 6); // an empty or tiny text can still be grabbed
  const x = canvasAlign === 'center' ? anchorX - width / 2 : canvasAlign === 'right' ? anchorX - width : anchorX;
  return { x, y, width, height: textBoxHeight(text) };
}

/** `textExtent` cut to the screen: what the editor outlines. */
export function textBounds(text: TextElement): TextBounds {
  const e = textExtent(text);
  const x0 = Math.max(e.x, 0);
  const y0 = Math.max(e.y, 0);
  const x1 = Math.min(e.x + e.width, SCREEN_SIZE);
  const y1 = Math.min(e.y + e.height, SCREEN_SIZE);
  return { x: x0, y: y0, width: Math.max(x1 - x0, 1), height: Math.max(y1 - y0, 1) };
}

/** Moves the anchor for a new alignment so the text stays where it is drawn. */
export function realignText(text: TextElement, alignment: number): TextElement {
  const e = textExtent(text);
  const x = alignment === 2 ? e.x + e.width / 2 : alignment === 3 ? e.x + e.width : e.x;
  const anchor = Math.max(0, Math.min(SCREEN_SIZE - 1, Math.round(x)));
  return { ...normalizeText(text), alignment, x: anchor };
}

export interface RenderedScreen {
  /** PNG data URL, 128 × 128. */
  dataUrl: string;
  /** Set when the screen's image could not be loaded; the rest is still drawn. */
  imageError: string | null;
}

/**
 * Draws a screen's background on the 128 × 128 canvas in place of an image
 * (the game screens use it). It may throw; that is reported as `imageError`.
 */
export type ScreenPainter = (ctx: CanvasRenderingContext2D) => Promise<void> | void;

export interface RenderOptions {
  /** false leaves live texts out (the background the device draws them on). */
  liveTexts?: boolean;
  /** Values for live texts in the preview; samples are used for missing ones. */
  values?: Record<string, string>;
  paint?: ScreenPainter;
}

/**
 * Draws the screen. `liveTexts: false` leaves live texts out (the background
 * sent to the device, which draws them itself); the preview draws them with samples.
 */
export async function renderScreen(
  config: Pick<ScreenConfig, 'image' | 'texts'>,
  { liveTexts = true, values, paint }: RenderOptions = {},
): Promise<RenderedScreen> {
  const canvas = document.createElement('canvas');
  canvas.width = SCREEN_SIZE;
  canvas.height = SCREEN_SIZE;
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new Error('Canvas 2D is not available');

  ctx.fillStyle = '#000000';
  ctx.fillRect(0, 0, SCREEN_SIZE, SCREEN_SIZE);

  let imageError: string | null = null;
  try {
    if (paint) {
      ctx.save();
      await paint(ctx);
      ctx.restore();
    } else if (config.image) {
      drawCover(ctx, await loadScreenImage(config.image));
    }
  } catch (e) {
    imageError = e instanceof Error ? e.message : String(e);
  }

  for (const text of config.texts) {
    if (liveTexts || !isLiveText(text)) drawText(ctx, text, values);
  }

  return { dataUrl: canvas.toDataURL('image/png'), imageError };
}

/**
 * Renders a screen and sends it to the device: as one picture, or, when it has
 * live texts, as a background plus values the device keeps updating. Throws if
 * the image can't be loaded, so a broken image never silently replaces the
 * screen with black.
 */
export async function sendScreen(
  ipAddress: string,
  config: ScreenConfig,
  paint?: ScreenPainter,
): Promise<void> {
  const live = config.texts.filter(isLiveText);
  const { dataUrl, imageError } = await renderScreen(config, {
    liveTexts: live.length === 0,
    paint,
  });
  if (imageError) throw new Error(imageError);

  if (live.length === 0) {
    await invoke('upload_image_data', {
      ipAddress,
      screenIndex: config.screenIndex,
      data: dataUrl,
    });
    return;
  }

  // Fields inside a struct argument keep their Rust (snake_case) names.
  await invoke('send_live_screen', {
    ipAddress,
    screenIndex: config.screenIndex,
    background: dataUrl,
    texts: live.map(normalizeText).map((text) => ({
      id: text.id,
      template: text.content,
      x: text.x,
      y: text.y,
      width: SCREEN_SIZE - text.x,
      font: deviceFont(text.deviceFont),
      color: (text.color || '#FFFFFF').toUpperCase(),
      align: 1,
    })),
  });
}

/**
 * Sends saved screen configs to a device. Empty screens are left alone so the
 * device keeps whatever dial it shows there.
 */
export async function sendConfigsToDevice(deviceIp: string, screenConfigs: ScreenConfigs): Promise<void> {
  for (let i = 0; i < 5; i++) {
    const config = screenConfigs[i];
    if (!config || (!config.image && config.texts.length === 0)) continue;

    try {
      await sendScreen(deviceIp, { ...config, screenIndex: i });
    } catch (error) {
      console.error(`Error sending screen ${i} to ${deviceIp}:`, error);
    }
  }
}
