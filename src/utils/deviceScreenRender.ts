import { DEVICE_FONTS, LIVE_TEXT_HEIGHT, PC_MONITOR_CLOCK_ID } from '../constants';
import type { DeviceScreen } from '../types/screen';
import { SCREEN_SIZE, deviceFont } from './screenRender';

/**
 * Pictures of what a Times Gate shows now. The device can't return a picture
 * of its screens, so Rust remembers what the app last sent to each one
 * (src-tauri/src/screen_state.rs) and this draws it: the sent picture as is,
 * a live screen's background with its current values (in the same approximate
 * font as the editor preview), or the PC Monitor values. Other dials are
 * drawn by the device itself; only their id is known.
 */

function loadImage(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error('Failed to decode image'));
    img.src = src;
  });
}

function newCanvas() {
  const canvas = document.createElement('canvas');
  canvas.width = SCREEN_SIZE;
  canvas.height = SCREEN_SIZE;
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new Error('Canvas 2D is not available');
  ctx.fillStyle = '#000000';
  ctx.fillRect(0, 0, SCREEN_SIZE, SCREEN_SIZE);
  return { canvas, ctx };
}

async function renderLive(screen: DeviceScreen): Promise<string> {
  const { canvas, ctx } = newCanvas();
  if (screen.image) ctx.drawImage(await loadImage(screen.image), 0, 0, SCREEN_SIZE, SCREEN_SIZE);
  for (const text of screen.texts) {
    const font = DEVICE_FONTS.find((f) => f.value === deviceFont(text.font));
    let content = text.text;
    if (font?.chars) content = [...content].filter((c) => font.chars!.includes(c)).join('');
    ctx.save();
    ctx.beginPath();
    ctx.rect(text.x, text.y, text.width, LIVE_TEXT_HEIGHT);
    ctx.clip();
    ctx.font = `bold ${font?.previewSize ?? 10}px Verdana, sans-serif`;
    ctx.fillStyle = text.color || '#FFFFFF';
    ctx.textBaseline = 'top';
    // The device ignores `align` for these texts: they start at x.
    ctx.textAlign = 'left';
    ctx.fillText(content, text.x, text.y);
    ctx.restore();
  }
  return canvas.toDataURL('image/png');
}

const PC_LABELS = ['CPU', 'GPU', 'CPU°', 'GPU°', 'RAM', 'HDD'];

/** The values pushed to the PC Monitor dial; the dial's own artwork is the device's. */
function renderPcMonitor(screen: DeviceScreen): string {
  const { canvas, ctx } = newCanvas();
  ctx.textBaseline = 'middle';
  ctx.font = 'bold 11px Verdana, sans-serif';
  ctx.fillStyle = '#7c7cf0';
  ctx.textAlign = 'center';
  ctx.fillText('PC MONITOR', SCREEN_SIZE / 2, 12);
  PC_LABELS.forEach((label, i) => {
    const y = 32 + i * 17;
    ctx.font = '10px Verdana, sans-serif';
    ctx.fillStyle = 'rgba(255, 255, 255, 0.6)';
    ctx.textAlign = 'left';
    ctx.fillText(label, 10, y);
    ctx.font = 'bold 11px Verdana, sans-serif';
    ctx.fillStyle = '#ffffff';
    ctx.textAlign = 'right';
    ctx.fillText(screen.values[i] ?? '—', SCREEN_SIZE - 10, y);
  });
  return canvas.toDataURL('image/png');
}

/** A picture of the screen, or null for a dial the app can't draw. */
export async function renderDeviceScreen(screen: DeviceScreen): Promise<string | null> {
  switch (screen.kind) {
    case 'image':
      return screen.image;
    case 'live':
      return renderLive(screen);
    case 'dial':
      return screen.clock_id === PC_MONITOR_CLOCK_ID ? renderPcMonitor(screen) : null;
  }
}
