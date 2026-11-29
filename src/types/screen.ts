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
  /** 1 left, 2 center, 3 right of `x` (TEXT_ALIGNMENT_OPTIONS). */
  alignment?: number;
  /**
   * Older configs only: the width of an area the text was aligned in. Now `x`
   * is the text's anchor (see normalizeText in utils/screenRender.ts).
   */
  textWidth?: number;
  /**
   * Font of a live text (one with `{cpu}`-style placeholders), which the device
   * draws itself: an id from DEVICE_FONTS. `font`/`fontSize` apply to static texts only.
   */
  deviceFont?: number;
}

export interface ScreenImage {
  /**
   * 'stored': a copy in the app data folder, `source` is its name
   * (src-tauri/src/image_store.rs). 'local': a file path, from older configs
   * whose file could not be copied yet (utils/screenImages.ts). 'url': a web address.
   */
  type: 'stored' | 'local' | 'url';
  source: string;
  /** File name of the picture as it was chosen, for 'stored' (shown in the editor). */
  name?: string;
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
  /** `LcdSelectIndex`: 0 a dial, 1 the gallery, 3 a community picture. */
  select_index: number;
  name: string | null;
  /** `data:` URL (PNG, or GIF if animated); null if the cloud has no preview. */
  image: string | null;
}

/** The whole-device dial picked last in the Divoom app (`WholeDial` in dial_preview.rs). */
export interface WholeDial {
  clock_id: number;
  name: string;
  /** When it was picked, ms since epoch. */
  selected_at: number;
  /** One `data:` URL per screen; empty if the cloud has no preview. */
  screens: string[];
}

/** `DialPreviews` in dial_preview.rs. */
export interface DialPreviews {
  /** The set of per-screen dials in use (`LcdIndependence`). */
  independence: number;
  screens: DialPreview[];
  /** May be on the device or not: the cloud doesn't say (see DeviceScreensNow.vue). */
  whole: WholeDial | null;
}
