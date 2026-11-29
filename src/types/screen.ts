export interface TextElement {
  id: number;
  content: string;
  x: number;
  y: number;
  /** Index into FONT_OPTIONS. */
  font?: number;
  /** Font size in device pixels; DEFAULT_TEXT_SIZE when missing (older configs). */
  fontSize?: number;
  color?: string;
  alignment?: number;
  textWidth: number;
  /**
   * Font of a live text (one with `{cpu}`-style placeholders), which the device
   * draws itself: an id from DEVICE_FONTS. `font`/`fontSize` apply to static texts only.
   */
  deviceFont?: number;
}

export interface ScreenImage {
  type: 'local' | 'url';
  source: string;
}

export interface ScreenConfig {
  screenIndex: number;
  image?: ScreenImage;
  texts: TextElement[];
  textIds: number[];
}

export interface ScreenConfigs {
  [screenIndex: number]: ScreenConfig;
}

/** A live text with its current value, as the device shows it (`ShownText` in live_screen.rs). */
export interface ShownText {
  text: string;
  x: number;
  y: number;
  width: number;
  /** Device font id (DEVICE_FONTS). */
  font: number;
  color: string;
  align: number;
}

/** What a screen shows now, as far as the app knows (`DeviceScreen` in screen_state.rs). */
export interface DeviceScreen {
  kind: 'image' | 'live' | 'dial';
  /** Changes whenever the screen changes. */
  version: number;
  /** `data:` URL: the picture (image) or the background (live). */
  image: string | null;
  texts: ShownText[];
  clock_id: number | null;
  /** Milliseconds since the app sent this content. */
  sent_ago_ms: number;
  /** PC Monitor values: CPU, GPU, CPU temp, GPU temp, RAM, disk. */
  values: string[];
}

/** The dial selected on one LCD, from the Divoom cloud (`DialPreview` in dial_preview.rs). */
export interface DialPreview {
  /** 0 when the LCD has no dial. */
  clock_id: number;
  /** `data:` URL (PNG, or GIF if animated); null if the cloud has no preview. */
  image: string | null;
}
