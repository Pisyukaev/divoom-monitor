//! Previews of the dials selected on a Times Gate (in the Divoom app), from
//! the Divoom cloud.
//!
//! `Channel/Get5LcdInfoV2` names, for every LCD, the selected dial
//! (`LcdClockId`) and its preview file (`ClockImagePixelId`), which is served at
//! `https://f.divoom-gz.com/<id>`. The files are Divoom "pixel bean"
//! animations; the layout below follows the servoom decoder
//! (github.com/fabkury/servoom, Apache-2.0) and was checked against the
//! dials of a real Times Gate:
//!
//! - format 0x1A (26): `1A, frames, speed (BE u16, ms), rows, columns` (16 px
//!   tiles), then per frame a BE u32 size and a block `AA, len (LE u16), ?, ?,
//!   type, colours (LE u16, 0 = 256), RGB palette, pixels`. 64 × 64 frames are
//!   palette indices (LSB-first, `ceil(log2 colours)` bits) in 16 × 16 tiles;
//!   128 × 128 frames are four 64 × 64 quadtrees with local palettes.
//! - format 0x12 (18): same header, then AES-128-CBC over the rest; each frame
//!   is a BE u32 size and LZO1X data that unpacks to RGB in 16 × 16 tiles.
//!
//! Some LCDs have no preview id (e.g. an album); the UI shows the dial's name.
//!
//! Whole-device dials ("normal dial" in the Divoom app, one design over all
//! five screens) are not in `Get5LcdInfoV2` (`ChannelType` stays 1). They come
//! from `Channel/Get5LcdClockListV2`: each has a `ClickTime` (when it was last
//! picked) and a `PreviewImageId`, a WebP of the five screens side by side.
//! Names come from that list and `Channel/GetClockList` (per-screen dials).
//! Both answer without an account token; they are not in the official docs.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use aes::cipher::{block_padding::NoPadding, BlockDecryptMut, KeyIvInit};
use base64::{engine::general_purpose, Engine as _};
use image::codecs::gif::{GifEncoder, Repeat};
use image::{Delay, Frame, ImageOutputFormat, Rgb, RgbImage, RgbaImage};
use serde::Serialize;

use crate::divoom_api::{get_clock_list_at, get_whole_clock_list_at};
use crate::divoom_protocol::{CLOUD_BASE_URL, FILE_BASE_URL};
use crate::draw_commands::get_lcd_info_from;
use crate::models::{CatalogDial, LcdInfo, LcdInfoResponse};

const TILE: usize = 16;
/// Previews are small; this keeps a broken file from allocating a lot.
const MAX_SIZE: usize = 256;
const MAX_FRAMES: usize = 120;
const MAX_FILE_BYTES: usize = 4 * 1024 * 1024;
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15);
/// Key and IV of format 18, from the Divoom app (via servoom).
const AES_KEY: &[u8; 16] = b"78hrey23y28ogs89";
const AES_IV: &[u8; 16] = b"1234567890123456";

#[derive(Debug, Clone, PartialEq)]
pub struct Animation {
    pub width: u32,
    pub height: u32,
    pub frames: Vec<RgbImage>,
    /// Time per frame, ms.
    pub speed: u16,
}

pub fn decode(bytes: &[u8]) -> Result<Animation, String> {
    if bytes.len() < 6 {
        return Err("Preview file is too short".into());
    }
    let frames = bytes[1] as usize;
    let speed = u16::from_be_bytes([bytes[2], bytes[3]]);
    let height = bytes[4] as usize * TILE;
    let width = bytes[5] as usize * TILE;
    if width == 0 || height == 0 || width > MAX_SIZE || height > MAX_SIZE {
        return Err(format!("Unsupported preview size {}x{}", width, height));
    }
    let frames = frames.clamp(1, MAX_FRAMES);
    let images = match bytes[0] {
        0x1A => decode_26(&bytes[6..], frames, width, height)?,
        0x12 => decode_18(&bytes[6..], frames, width, height)?,
        other => return Err(format!("Unsupported preview format {:#04x}", other)),
    };
    if images.is_empty() {
        return Err("Preview has no frames".into());
    }
    Ok(Animation { width: width as u32, height: height as u32, frames: images, speed })
}

/// Frames that follow each other as `BE u32 size, data`.
fn sized_frames(mut data: &[u8], count: usize) -> Vec<&[u8]> {
    let mut frames = Vec::new();
    while frames.len() < count && data.len() >= 4 {
        let size = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as usize;
        let Some(frame) = data.get(4..4 + size) else { break };
        frames.push(frame);
        data = &data[4 + size..];
    }
    frames
}

/// Puts pixels that are stored in 16 × 16 tiles (tile rows, then tiles in a
/// row; pixels row-major within a tile) at their place in the image.
fn untile(width: usize, height: usize, pixel: impl Fn(usize) -> [u8; 3]) -> RgbImage {
    let mut img = RgbImage::new(width as u32, height as u32);
    let columns = width / TILE;
    for i in 0..width * height {
        let tile = i / (TILE * TILE);
        let within = i % (TILE * TILE);
        let x = (tile % columns) * TILE + within % TILE;
        let y = (tile / columns) * TILE + within / TILE;
        img.put_pixel(x as u32, y as u32, Rgb(pixel(i)));
    }
    img
}

fn bits_for(colours: usize) -> u32 {
    if colours <= 1 {
        0
    } else {
        usize::BITS - (colours - 1).leading_zeros()
    }
}

/// Reads LSB-first bit fields.
struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    bit: u32,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8], pos: usize) -> Self {
        Bits { data, pos, bit: 0 }
    }

    fn read(&mut self, bits: u32) -> usize {
        let mut v = 0usize;
        for i in 0..bits {
            let byte = self.data.get(self.pos).copied().unwrap_or(0);
            v |= (((byte >> self.bit) & 1) as usize) << i;
            self.bit += 1;
            if self.bit == 8 {
                self.bit = 0;
                self.pos += 1;
            }
        }
        v
    }

    /// Position after the stream, rounded up to a whole byte.
    fn end(&self) -> usize {
        self.pos + usize::from(self.bit != 0)
    }
}

// ---------------------------------------------------------------------------
// Format 26
// ---------------------------------------------------------------------------

fn decode_26(data: &[u8], count: usize, width: usize, height: usize) -> Result<Vec<RgbImage>, String> {
    let mut palette: Vec<[u8; 3]> = Vec::new();
    let mut images = Vec::new();
    for frame in sized_frames(data, count) {
        if frame.len() < 8 || frame[0] != 0xAA {
            return Err("Unexpected preview frame".into());
        }
        let kind = frame[5] & 0x7F;
        let colours = match u16::from_le_bytes([frame[6], frame[7]]) {
            0 => 256,
            n => n as usize,
        };
        let pixels_at = 8 + colours * 3;
        let new_colours = frame
            .get(8..pixels_at)
            .ok_or("Preview palette is cut off")?
            .chunks_exact(3)
            .map(|c| [c[0], c[1], c[2]]);

        if kind == 0x11 {
            // Raw RGB.
            let rgb = frame.get(8..8 + width * height * 3).ok_or("Preview frame is cut off")?;
            images.push(RgbImage::from_raw(width as u32, height as u32, rgb.to_vec()).ok_or("Bad frame")?);
            palette.clear();
            continue;
        }
        if kind == 0x13 {
            palette.extend(new_colours); // added to the previous frame's colours
        } else {
            palette = new_colours.collect();
        }
        if palette.is_empty() {
            return Err("Preview frame has no colours".into());
        }

        let image = if width == 64 && height == 64 {
            let mut bits = Bits::new(frame, pixels_at);
            let bpp = bits_for(palette.len());
            let indices: Vec<usize> = (0..64 * 64).map(|_| bits.read(bpp)).collect();
            untile(64, 64, |i| palette.get(indices[i]).copied().unwrap_or(palette[0]))
        } else if width == 128 && height == 128 {
            Quadtree::decode(frame, pixels_at, &palette)
        } else {
            return Err(format!("Unsupported preview size {}x{}", width, height));
        };
        images.push(image);
    }
    Ok(images)
}

/// A 128 × 128 frame: four 64 × 64 nodes (top-left, top-right, bottom-left,
/// bottom-right). Each node either holds indices into its parent's colours,
/// or picks a subset of them (a bit mask) and then holds indices into that
/// subset or splits into four smaller nodes, down to 8 × 8.
struct Quadtree<'a> {
    data: &'a [u8],
    pos: usize,
    /// Colour index per pixel, into the frame palette.
    out: Vec<usize>,
}

impl<'a> Quadtree<'a> {
    const SIZE: usize = 128;

    fn decode(data: &'a [u8], pos: usize, palette: &[[u8; 3]]) -> RgbImage {
        let mut tree = Quadtree { data, pos, out: vec![0; Self::SIZE * Self::SIZE] };
        let all: Vec<usize> = (0..palette.len()).collect();
        for (x, y) in [(0, 0), (64, 0), (0, 64), (64, 64)] {
            tree.node(x, y, 64, &all);
        }
        let mut img = RgbImage::new(Self::SIZE as u32, Self::SIZE as u32);
        for (i, &c) in tree.out.iter().enumerate() {
            let colour = palette.get(c).copied().unwrap_or([0, 0, 0]);
            img.put_pixel((i % Self::SIZE) as u32, (i / Self::SIZE) as u32, Rgb(colour));
        }
        img
    }

    fn byte(&mut self) -> u8 {
        let b = self.data.get(self.pos).copied().unwrap_or(0);
        self.pos += 1;
        b
    }

    /// `count` mask bits over `parent`; the set ones are kept.
    fn subset(&mut self, parent: &[usize], count: usize) -> Vec<usize> {
        let mask = self.pos;
        self.pos += count.div_ceil(8);
        (0..count.min(parent.len()))
            .filter(|i| (self.data.get(mask + (i >> 3)).copied().unwrap_or(0) >> (i & 7)) & 1 == 1)
            .map(|i| parent[i])
            .collect()
    }

    /// `size × size` indices into `map`, stored as 8 × 8 tiles.
    fn fill(&mut self, x0: usize, y0: usize, size: usize, map: &[usize]) {
        let mut bits = Bits::new(self.data, self.pos);
        let bpp = bits_for(map.len());
        let fallback = map.first().copied().unwrap_or(0);
        for ty in 0..size / 8 {
            for tx in 0..size / 8 {
                for r in 0..8 {
                    for c in 0..8 {
                        let v = bits.read(bpp);
                        let (x, y) = (x0 + tx * 8 + c, y0 + ty * 8 + r);
                        self.out[y * Self::SIZE + x] = map.get(v).copied().unwrap_or(fallback);
                    }
                }
            }
        }
        self.pos = bits.end();
    }

    fn node(&mut self, x: usize, y: usize, size: usize, parent: &[usize]) {
        if size == 8 {
            let flag = self.byte();
            if flag & 0x80 != 0 {
                let subset = self.subset(parent, (flag & 0x7F) as usize);
                self.fill(x, y, 8, &subset);
            } else {
                self.fill(x, y, 8, parent);
            }
            return;
        }
        let ctrl = self.byte();
        if ctrl == 0 {
            self.fill(x, y, size, parent);
            return;
        }
        let count = match self.byte() {
            0 => 256,
            n => n as usize,
        };
        let subset = self.subset(parent, count);
        if ctrl == 2 {
            self.fill(x, y, size, &subset);
        } else {
            let half = size / 2;
            for (dx, dy) in [(0, 0), (half, 0), (0, half), (half, half)] {
                self.node(x + dx, y + dy, half, &subset);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Format 18
// ---------------------------------------------------------------------------

fn decode_18(data: &[u8], count: usize, width: usize, height: usize) -> Result<Vec<RgbImage>, String> {
    let mut plain = data[..data.len() - data.len() % 16].to_vec();
    cbc::Decryptor::<aes::Aes128>::new(AES_KEY.into(), AES_IV.into())
        .decrypt_padded_mut::<NoPadding>(&mut plain)
        .map_err(|_| "Failed to decrypt preview".to_string())?;
    let size = width * height * 3;
    sized_frames(&plain, count)
        .into_iter()
        .map(|frame| {
            let rgb = lzokay_native::decompress_all(frame, Some(size))
                .map_err(|e| format!("Failed to unpack preview: {:?}", e))?;
            if rgb.len() < size {
                return Err("Preview frame is cut off".to_string());
            }
            Ok(untile(width, height, |i| [rgb[i * 3], rgb[i * 3 + 1], rgb[i * 3 + 2]]))
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Output and commands
// ---------------------------------------------------------------------------

/// A PNG for one frame, an endless GIF for several, as a `data:` URL.
pub fn to_data_url(animation: &Animation) -> Result<String, String> {
    let mut bytes = Vec::new();
    let mime = if animation.frames.len() == 1 {
        image::DynamicImage::ImageRgb8(animation.frames[0].clone())
            .write_to(&mut std::io::Cursor::new(&mut bytes), ImageOutputFormat::Png)
            .map_err(|e| format!("Failed to encode preview: {}", e))?;
        "image/png"
    } else {
        let delay = Delay::from_numer_denom_ms(u32::from(animation.speed.max(20)), 1);
        let mut encoder = GifEncoder::new_with_speed(&mut bytes, 10);
        encoder.set_repeat(Repeat::Infinite).map_err(|e| e.to_string())?;
        let frames = animation.frames.iter().map(|f| {
            let rgba: RgbaImage = image::DynamicImage::ImageRgb8(f.clone()).to_rgba8();
            Frame::from_parts(rgba, 0, 0, delay)
        });
        encoder
            .encode_frames(frames)
            .map_err(|e| format!("Failed to encode preview: {}", e))?;
        drop(encoder);
        "image/gif"
    };
    Ok(format!("data:{};base64,{}", mime, general_purpose::STANDARD.encode(&bytes)))
}

async fn download(file_id: &str) -> Result<Vec<u8>, String> {
    let response = reqwest::Client::builder()
        .timeout(DOWNLOAD_TIMEOUT)
        .build()
        .map_err(|e| e.to_string())?
        .get(format!("{}/{}", FILE_BASE_URL, file_id))
        .send()
        .await
        .map_err(|e| format!("Failed to download preview: {}", e))?;
    if !response.status().is_success() {
        return Err(format!("Failed to download preview: {}", response.status()));
    }
    let bytes = response.bytes().await.map_err(|e| e.to_string())?;
    if bytes.len() > MAX_FILE_BYTES {
        return Err("Preview file is too large".into());
    }
    Ok(bytes.to_vec())
}

fn is_webp(bytes: &[u8]) -> bool {
    bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP"
}

/// A preview file of one screen: pixel bean, or (newer dials) a WebP.
fn screen_preview(bytes: &[u8]) -> Result<String, String> {
    if is_webp(bytes) {
        let img = image::load_from_memory(bytes).map_err(|e| format!("Failed to decode preview: {}", e))?;
        return to_data_url(&Animation { width: img.width(), height: img.height(), frames: vec![img.to_rgb8()], speed: 0 });
    }
    decode(bytes).and_then(|a| to_data_url(&a))
}

/// A whole-device dial's preview is one picture of the five screens side by
/// side (1450 × 266 for the dials seen): five squares as tall as the picture,
/// evenly spaced. The rounded bezel drawn around each is trimmed off.
fn split_screens(strip: &RgbImage) -> Result<Vec<RgbImage>, String> {
    const SCREENS: u32 = 5;
    let (w, h) = strip.dimensions();
    if h == 0 || w < h * SCREENS {
        return Err(format!("Unexpected whole dial preview size {}x{}", w, h));
    }
    let stride = (w - h) / (SCREENS - 1);
    let inset = h * 4 / 100;
    let side = h - 2 * inset;
    Ok((0..SCREENS)
        .map(|i| {
            let square = image::imageops::crop_imm(strip, i * stride + inset, inset, side, side).to_image();
            image::imageops::resize(&square, 128, 128, image::imageops::FilterType::Lanczos3)
        })
        .collect())
}

fn whole_preview(bytes: &[u8]) -> Result<Vec<String>, String> {
    let strip = image::load_from_memory(bytes)
        .map_err(|e| format!("Failed to decode preview: {}", e))?
        .to_rgb8();
    split_screens(&strip)?
        .into_iter()
        .map(|screen| to_data_url(&Animation { width: 128, height: 128, frames: vec![screen], speed: 0 }))
        .collect()
}

/// Decoded previews by file id. A file that can't be decoded is kept as
/// `None` so it isn't downloaded again every poll.
type Cache<T> = Mutex<HashMap<String, Option<T>>>;

async fn cached<T: Clone>(cache: &Cache<T>, file_id: &str, convert: fn(&[u8]) -> Result<T, String>) -> Option<T> {
    if let Some(hit) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(file_id) {
        return hit.clone();
    }
    let result = match download(file_id).await {
        Ok(bytes) => convert(&bytes),
        // A network error is not cached: try again next time.
        Err(e) => {
            eprintln!("Dial preview {}: {}", file_id, e);
            return None;
        }
    };
    if let Err(e) = &result {
        eprintln!("Dial preview {}: {}", file_id, e);
    }
    let value = result.ok();
    cache.lock().unwrap_or_else(|e| e.into_inner()).insert(file_id.to_string(), value.clone());
    value
}

async fn preview(file_id: &str) -> Option<String> {
    static CACHE: OnceLock<Cache<String>> = OnceLock::new();
    cached(CACHE.get_or_init(Default::default), file_id, screen_preview).await
}

async fn whole_previews(file_id: &str) -> Option<Vec<String>> {
    static CACHE: OnceLock<Cache<Vec<String>>> = OnceLock::new();
    cached(CACHE.get_or_init(Default::default), file_id, whole_preview).await
}

/// Dial names by ClockId for a device, from both catalogues; fetched once per
/// run (again if it failed).
async fn dial_names(device_id: u64) -> HashMap<u64, String> {
    static NAMES: OnceLock<Mutex<HashMap<u64, HashMap<u64, String>>>> = OnceLock::new();
    let names = NAMES.get_or_init(Default::default);
    if let Some(hit) = names.lock().unwrap_or_else(|e| e.into_inner()).get(&device_id) {
        return hit.clone();
    }
    let (single, whole) = tokio::join!(
        get_clock_list_at(CLOUD_BASE_URL, device_id),
        get_whole_clock_list_at(CLOUD_BASE_URL, device_id)
    );
    let (Ok(single), Ok(whole)) = (single, whole) else {
        return HashMap::new();
    };
    let map: HashMap<u64, String> = single
        .into_iter()
        .chain(whole)
        .filter(|d| !d.name.is_empty())
        .map(|d| (d.clock_id, d.name))
        .collect();
    names.lock().unwrap_or_else(|e| e.into_inner()).insert(device_id, map.clone());
    map
}

/// The dial selected on one LCD; fields stay snake_case on the JS side.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DialPreview {
    /// 0 when the LCD has no dial.
    pub clock_id: u64,
    /// `LcdSelectIndex`: 0 a dial, 1 the gallery, 3 a community picture.
    pub select_index: u64,
    pub name: Option<String>,
    /// `data:` URL (PNG, or GIF if animated), if the cloud has a preview.
    pub image: Option<String>,
}

/// The whole-device dial picked last in the Divoom app.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct WholeDial {
    pub clock_id: u64,
    pub name: String,
    /// When it was picked (ms since epoch, the cloud's clock).
    pub selected_at: u64,
    /// One `data:` URL per screen; empty if the cloud has no preview.
    pub screens: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DialPreviews {
    /// The set of per-screen dials the device uses (`LcdIndependence`).
    pub independence: u64,
    pub screens: Vec<DialPreview>,
    /// The cloud doesn't say whether this or the per-screen dials are on the
    /// device now; the UI decides by what changed last.
    pub whole: Option<WholeDial>,
}

/// The LCD list of the independence the device is showing (or the first).
fn selected_lcds(info: &LcdInfoResponse) -> Vec<LcdInfo> {
    info.independence_list
        .iter()
        .find(|i| i.lcd_independence == info.lcd_independence)
        .or_else(|| info.independence_list.first())
        .map(|i| i.lcd_list.clone())
        .unwrap_or_default()
}

/// The whole-device dial with the latest `ClickTime`, if any was ever picked.
fn last_picked(whole: Vec<CatalogDial>) -> Option<CatalogDial> {
    whole.into_iter().filter(|d| d.selected_at > 0).max_by_key(|d| d.selected_at)
}

/// The dials selected on the device, as the Divoom cloud reports them.
#[tauri::command]
pub async fn get_dial_previews(ip_address: String) -> Result<DialPreviews, String> {
    let info = get_lcd_info_from(CLOUD_BASE_URL, &ip_address).await?;
    let (names, whole) = tokio::join!(
        dial_names(info.device_id),
        get_whole_clock_list_at(CLOUD_BASE_URL, info.device_id)
    );

    let mut screens = Vec::new();
    for lcd in selected_lcds(&info) {
        let image = if lcd.clock_image_pixel_id.is_empty() {
            None
        } else {
            preview(&lcd.clock_image_pixel_id).await
        };
        screens.push(DialPreview {
            clock_id: lcd.lcd_clock_id,
            select_index: lcd.lcd_select_index,
            name: names.get(&lcd.lcd_clock_id).cloned(),
            image,
        });
    }

    let whole = match whole.ok().and_then(last_picked) {
        Some(dial) => {
            let screens = if dial.preview_id.is_empty() {
                Vec::new()
            } else {
                whole_previews(&dial.preview_id).await.unwrap_or_default()
            };
            Some(WholeDial { clock_id: dial.clock_id, name: dial.name, selected_at: dial.selected_at, screens })
        }
        None => None,
    };

    Ok(DialPreviews { independence: info.lcd_independence, screens, whole })
}

#[cfg(test)]
mod tests {
    use super::*;
    use aes::cipher::BlockEncryptMut;

    fn header(format: u8, frames: u8, tiles: u8) -> Vec<u8> {
        vec![format, frames, 0x01, 0xF4, tiles, tiles]
    }

    fn sized(frame: &[u8]) -> Vec<u8> {
        let mut out = (frame.len() as u32).to_be_bytes().to_vec();
        out.extend_from_slice(frame);
        out
    }

    /// An 0xAA block with `palette` and `pixels`.
    fn aa_frame(kind: u8, palette: &[[u8; 3]], pixels: &[u8]) -> Vec<u8> {
        let mut f = vec![0xAA, 0, 0, 0xF4, 0x01, kind];
        f.extend_from_slice(&(palette.len() as u16).to_le_bytes());
        for c in palette {
            f.extend_from_slice(c);
        }
        f.extend_from_slice(pixels);
        let len = f.len() as u16;
        f[1..3].copy_from_slice(&len.to_le_bytes());
        f
    }

    const RED: [u8; 3] = [255, 0, 0];
    const BLUE: [u8; 3] = [0, 0, 255];

    #[test]
    fn bits_for_palette_sizes() {
        assert_eq!([1, 2, 3, 4, 5, 25, 255, 256].map(bits_for), [0, 1, 2, 2, 3, 5, 8, 8]);
    }

    #[test]
    fn decodes_64_px_tiles() {
        // 1 bit per pixel; first tile (16 × 16 = 256 px = 32 bytes) blue, rest red.
        let mut pixels = vec![0xFF; 32];
        pixels.extend(vec![0x00; 4096 / 8 - 32]);
        let mut file = header(0x1A, 1, 4);
        file.extend(sized(&aa_frame(0x0C, &[RED, BLUE], &pixels)));

        let anim = decode(&file).unwrap();
        assert_eq!((anim.width, anim.height, anim.frames.len(), anim.speed), (64, 64, 1, 500));
        let img = &anim.frames[0];
        assert_eq!(img.get_pixel(15, 15).0, BLUE);
        assert_eq!(img.get_pixel(16, 0).0, RED, "second tile is to the right");
        assert_eq!(img.get_pixel(0, 16).0, RED);
    }

    #[test]
    fn decodes_128_px_quadtree() {
        // Top-left quadrant: subset {BLUE} (ctrl 2, 1 colour → 0 bits per pixel).
        // The others: ctrl 0, indices into the full palette (1 bit each), all 0 = RED.
        let mut pixels = vec![2, 2, 0b10];
        for _ in 0..3 {
            pixels.push(0);
            pixels.extend(vec![0; 64 * 64 / 8]);
        }
        let mut file = header(0x1A, 1, 8);
        file.extend(sized(&aa_frame(0x15, &[RED, BLUE], &pixels)));

        let img = &decode(&file).unwrap().frames[0];
        assert_eq!(img.dimensions(), (128, 128));
        assert_eq!(img.get_pixel(63, 63).0, BLUE);
        assert_eq!(img.get_pixel(64, 0).0, RED);
        assert_eq!(img.get_pixel(127, 127).0, RED);
    }

    #[test]
    fn decodes_128_px_quadtree_split_to_8_px() {
        // TL quadrant splits (ctrl 1) down to 8 × 8 leaves; the first leaf takes
        // subset {BLUE} (flag 0x80 | 2, mask 0b10), the rest use the parent map
        // (flag 0, 1 bit per pixel, all RED).
        fn split(pixels: &mut Vec<u8>, size: usize, first: bool) {
            if size == 8 {
                if first {
                    pixels.extend([0x82, 0b10]);
                } else {
                    pixels.push(0);
                    pixels.extend([0; 8]);
                }
                return;
            }
            pixels.extend([1, 2, 0b11]);
            for i in 0..4 {
                split(pixels, size / 2, first && i == 0);
            }
        }
        let mut pixels = Vec::new();
        split(&mut pixels, 64, true);
        for _ in 0..3 {
            pixels.push(0);
            pixels.extend(vec![0; 64 * 64 / 8]);
        }
        let mut file = header(0x1A, 1, 8);
        file.extend(sized(&aa_frame(0x15, &[RED, BLUE], &pixels)));

        let img = &decode(&file).unwrap().frames[0];
        assert_eq!(img.get_pixel(7, 7).0, BLUE);
        assert_eq!(img.get_pixel(8, 0).0, RED);
        assert_eq!(img.get_pixel(0, 8).0, RED);
    }

    #[test]
    fn decodes_format_18() {
        let mut rgb = Vec::new();
        for i in 0..64 * 64 {
            rgb.extend(if i < 256 { BLUE } else { RED });
        }
        let mut plain = Vec::new();
        for _ in 0..2 {
            plain.extend(sized(&lzokay_native::compress(&rgb).unwrap()));
        }
        plain.resize(plain.len().div_ceil(16) * 16, 0);
        let len = plain.len();
        cbc::Encryptor::<aes::Aes128>::new(AES_KEY.into(), AES_IV.into())
            .encrypt_padded_mut::<NoPadding>(&mut plain, len)
            .unwrap();
        let mut file = header(0x12, 2, 4);
        file.extend(plain);

        let anim = decode(&file).unwrap();
        assert_eq!(anim.frames.len(), 2);
        assert_eq!(anim.frames[1].get_pixel(15, 15).0, BLUE);
        assert_eq!(anim.frames[1].get_pixel(16, 0).0, RED);
        assert!(to_data_url(&anim).unwrap().starts_with("data:image/gif;base64,"));
    }

    #[test]
    fn rejects_unknown_and_short_files() {
        assert!(decode(&[0x1A, 1]).is_err());
        assert!(decode(&header(0x99, 1, 4)).unwrap_err().contains("format"));
        assert!(decode(&header(0x1A, 1, 4)).unwrap_err().contains("no frames"));
    }

    #[test]
    fn single_frame_is_png() {
        let anim = Animation { width: 1, height: 1, frames: vec![RgbImage::new(1, 1)], speed: 100 };
        assert!(to_data_url(&anim).unwrap().starts_with("data:image/png;base64,"));
    }

    /// Against the real cloud: `DIVOOM_IP=<device ip> DIAL_PREVIEW_DIR=<dir> cargo test -- --ignored`
    /// writes `screen<N>.png` / `.gif` for the device's current dials.
    #[tokio::test]
    #[ignore]
    async fn real_device_previews() {
        let ip = std::env::var("DIVOOM_IP").expect("DIVOOM_IP");
        let dir = std::path::PathBuf::from(std::env::var("DIAL_PREVIEW_DIR").expect("DIAL_PREVIEW_DIR"));
        let write = |name: String, url: &str| {
            let (mime, b64) = url.split_once(";base64,").unwrap();
            let ext = if mime.ends_with("gif") { "gif" } else { "png" };
            std::fs::write(dir.join(format!("{}.{}", name, ext)), general_purpose::STANDARD.decode(b64).unwrap()).unwrap();
        };
        let previews = get_dial_previews(ip).await.unwrap();
        println!("independence {}", previews.independence);
        for (i, p) in previews.screens.iter().enumerate() {
            println!("screen {}: dial {} [{}] {:?}, preview: {}", i + 1, p.clock_id, p.select_index, p.name, p.image.is_some());
            if let Some(url) = &p.image {
                write(format!("screen{}", i + 1), url);
            }
        }
        if let Some(whole) = &previews.whole {
            println!("whole: {} {:?} picked {} ms, {} screens", whole.clock_id, whole.name, whole.selected_at, whole.screens.len());
            for (i, url) in whole.screens.iter().enumerate() {
                write(format!("whole{}", i + 1), url);
            }
        }
    }

    #[test]
    fn whole_preview_is_cut_into_five_squares() {
        // Like the real 1450 × 266 previews: 5 squares 266 wide, gaps of 30.
        let (w, h) = (1450u32, 266u32);
        let colours = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0], [0, 255, 255]];
        let strip = RgbImage::from_fn(w, h, |x, _| {
            let i = (x / 296) as usize;
            if x % 296 < 266 { Rgb(colours[i]) } else { Rgb([255, 255, 255]) }
        });
        let screens = split_screens(&strip).unwrap();
        assert_eq!(screens.len(), 5);
        for (screen, colour) in screens.iter().zip(colours) {
            assert_eq!(screen.dimensions(), (128, 128));
            assert_eq!(screen.get_pixel(0, 0).0, colour);
            assert_eq!(screen.get_pixel(127, 127).0, colour);
        }
        assert!(split_screens(&RgbImage::new(266, 266)).is_err());
    }

    #[test]
    fn last_picked_whole_dial_wins() {
        let dial = |clock_id, selected_at| CatalogDial {
            clock_id,
            name: String::new(),
            image_id: String::new(),
            preview_id: String::new(),
            selected_at,
        };
        assert_eq!(last_picked(vec![dial(1, 5), dial(2, 9), dial(3, 0)]).unwrap().clock_id, 2);
        assert!(last_picked(vec![dial(1, 0)]).is_none());
    }

    #[test]
    fn webp_screen_preview_is_png() {
        let mut webp = Vec::new();
        image::codecs::webp::WebPEncoder::new_lossless(&mut webp)
            .encode(&[255, 0, 0, 255].repeat(4), 2, 2, image::ColorType::Rgba8)
            .unwrap();
        assert!(is_webp(&webp));
        assert!(screen_preview(&webp).unwrap().starts_with("data:image/png;base64,"));
    }

    /// Decodes real files: `DIAL_PREVIEW_DIR=<dir with *.bin> cargo test -- --ignored`
    /// writes `<name>.png` / `.gif` next to them.
    #[test]
    #[ignore]
    fn decode_real_files() {
        let dir = std::env::var("DIAL_PREVIEW_DIR").expect("DIAL_PREVIEW_DIR");
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) != Some("bin") {
                continue;
            }
            let anim = decode(&std::fs::read(&path).unwrap()).unwrap();
            let url = to_data_url(&anim).unwrap();
            let (mime, b64) = url.split_once(";base64,").unwrap();
            let ext = if mime.ends_with("gif") { "gif" } else { "png" };
            std::fs::write(path.with_extension(ext), general_purpose::STANDARD.decode(b64).unwrap()).unwrap();
            println!("{}: {}x{}, {} frames", path.display(), anim.width, anim.height, anim.frames.len());
        }
    }
}
