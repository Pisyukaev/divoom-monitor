//! Copies of the pictures chosen from disk for the screens.
//!
//! A screen used to keep the path of the chosen file, so moving or deleting
//! the file left the screen without its picture. Now the file is copied into
//! `<app_data_dir>/images/<hash>.<ext>` when it is chosen, and the screen
//! config keeps only that name (`ScreenImage { type: 'stored' }` in
//! `src/types/screen.ts`). The same picture chosen twice is stored once.
//! Copies that no screen uses any more are removed by `prune_stored_images`.

use std::fs;
use std::path::{Path, PathBuf};

use base64::{engine::general_purpose, Engine as _};
use image::ImageFormat;
use tauri::{AppHandle, Manager};

const IMAGES_DIR: &str = "images";

fn images_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|dir| dir.join(IMAGES_DIR))
        .map_err(|e| format!("No app data folder: {}", e))
}

/// FNV-1a, 64 bit: stable across Rust versions, unlike `DefaultHasher`.
fn content_hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &b| {
        (hash ^ b as u64).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The file extension and MIME type of a picture the screens can show.
fn format_info(format: ImageFormat) -> Option<(&'static str, &'static str)> {
    match format {
        ImageFormat::Png => Some(("png", "image/png")),
        ImageFormat::Jpeg => Some(("jpg", "image/jpeg")),
        ImageFormat::Gif => Some(("gif", "image/gif")),
        ImageFormat::WebP => Some(("webp", "image/webp")),
        ImageFormat::Bmp => Some(("bmp", "image/bmp")),
        _ => None,
    }
}

fn mime_of_extension(ext: &str) -> Option<&'static str> {
    [
        ImageFormat::Png,
        ImageFormat::Jpeg,
        ImageFormat::Gif,
        ImageFormat::WebP,
        ImageFormat::Bmp,
    ]
    .into_iter()
    .filter_map(format_info)
    .find(|(e, _)| *e == ext)
    .map(|(_, mime)| mime)
}

/// True for names this module makes (`<16 hex digits>.<ext>`). Anything else,
/// such as a path, is refused, so a name from the webview can't reach other files.
fn is_stored_name(name: &str) -> bool {
    match name.split_once('.') {
        Some((hash, ext)) => {
            hash.len() == 16
                && hash.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
                && mime_of_extension(ext).is_some()
        }
        None => false,
    }
}

/// Copies the picture at `source` into `dir` and returns its stored name.
pub fn store_in(dir: &Path, source: &Path) -> Result<String, String> {
    let bytes = fs::read(source).map_err(|e| format!("Can't read {}: {}", source.display(), e))?;
    let format = image::guess_format(&bytes).map_err(|_| "The file is not a picture".to_string())?;
    let (ext, _) = format_info(format).ok_or_else(|| format!("Unsupported image format: {:?}", format))?;
    let name = format!("{:016x}.{}", content_hash(&bytes), ext);

    let target = dir.join(&name);
    if fs::read(&target).ok().as_deref() != Some(bytes.as_slice()) {
        fs::create_dir_all(dir).map_err(|e| format!("Can't create {}: {}", dir.display(), e))?;
        // Written next to the target and renamed, so a crash never leaves half a picture.
        let partial = dir.join(format!("{}.part", name));
        fs::write(&partial, &bytes).map_err(|e| format!("Can't write {}: {}", partial.display(), e))?;
        fs::rename(&partial, &target).map_err(|e| format!("Can't write {}: {}", target.display(), e))?;
    }
    Ok(name)
}

/// The stored picture as a `data:` URL.
pub fn read_in(dir: &Path, name: &str) -> Result<String, String> {
    if !is_stored_name(name) {
        return Err(format!("Not a stored picture: {}", name));
    }
    let mime = name.rsplit('.').next().and_then(mime_of_extension).unwrap_or("image/png");
    let bytes = fs::read(dir.join(name)).map_err(|e| format!("The copy of the picture is missing ({}): {}", name, e))?;
    Ok(format!("data:{};base64,{}", mime, general_purpose::STANDARD.encode(bytes)))
}

/// Removes stored pictures not named in `keep`; returns how many were removed.
pub fn prune_in(dir: &Path, keep: &[String]) -> Result<usize, String> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(format!("Can't read {}: {}", dir.display(), e)),
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else { continue };
        let stale = if is_stored_name(name) {
            !keep.iter().any(|k| k == name)
        } else {
            name.ends_with(".part") // left by an interrupted copy
        };
        if stale && fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    Ok(removed)
}

/// Copies a picture chosen from disk into the app data folder; returns its stored name.
#[tauri::command]
pub async fn store_screen_image(app: AppHandle, path: String) -> Result<String, String> {
    let dir = images_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || store_in(&dir, Path::new(&path)))
        .await
        .map_err(|e| e.to_string())?
}

/// A stored picture as a `data:` URL.
#[tauri::command]
pub async fn read_stored_image(app: AppHandle, name: String) -> Result<String, String> {
    let dir = images_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || read_in(&dir, &name))
        .await
        .map_err(|e| e.to_string())?
}

/// Removes stored pictures that no screen uses (`keep`: the names still in use).
#[tauri::command]
pub async fn prune_stored_images(app: AppHandle, keep: Vec<String>) -> Result<usize, String> {
    let dir = images_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || prune_in(&dir, &keep))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pixelhub-image-store-{}-{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn png_bytes(rgb: [u8; 3]) -> Vec<u8> {
        let img = image::RgbImage::from_pixel(2, 2, image::Rgb(rgb));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageOutputFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn stored_copy_outlives_the_original() {
        let root = temp_dir("outlive");
        let source = root.join("photo.PNG");
        let png = png_bytes([255, 0, 0]);
        fs::write(&source, &png).unwrap();
        let store = root.join("images");

        let name = store_in(&store, &source).unwrap();
        assert!(is_stored_name(&name), "{}", name);
        assert!(name.ends_with(".png"));
        fs::remove_file(&source).unwrap();

        let url = read_in(&store, &name).unwrap();
        let b64 = url.strip_prefix("data:image/png;base64,").expect(&url);
        assert_eq!(general_purpose::STANDARD.decode(b64).unwrap(), png);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn same_picture_is_stored_once() {
        let root = temp_dir("dedup");
        let png = png_bytes([0, 255, 0]);
        fs::write(root.join("a.png"), &png).unwrap();
        fs::write(root.join("b.png"), &png).unwrap();
        let store = root.join("images");

        let a = store_in(&store, &root.join("a.png")).unwrap();
        let b = store_in(&store, &root.join("b.png")).unwrap();
        assert_eq!(a, b);
        assert_eq!(fs::read_dir(&store).unwrap().count(), 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn extension_comes_from_the_content() {
        let root = temp_dir("ext");
        let source = root.join("really-a-png.jpg");
        fs::write(&source, png_bytes([1, 2, 3])).unwrap();
        assert!(store_in(&root.join("images"), &source).unwrap().ends_with(".png"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_missing_files_and_non_pictures() {
        let root = temp_dir("reject");
        let store = root.join("images");
        assert!(store_in(&store, &root.join("nope.png")).is_err());
        fs::write(root.join("notes.png"), b"hello").unwrap();
        assert!(store_in(&store, &root.join("notes.png")).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn read_refuses_paths() {
        let dir = temp_dir("paths");
        for name in ["../settings.json", "C:\\Windows\\win.ini", "0123456789abcdef.exe", "abc.png"] {
            assert!(read_in(&dir, name).is_err(), "{}", name);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn prune_keeps_used_pictures_only() {
        let root = temp_dir("prune");
        let store = root.join("images");
        fs::write(root.join("a.png"), png_bytes([10, 0, 0])).unwrap();
        fs::write(root.join("b.png"), png_bytes([0, 10, 0])).unwrap();
        let a = store_in(&store, &root.join("a.png")).unwrap();
        let b = store_in(&store, &root.join("b.png")).unwrap();
        fs::write(store.join("readme.txt"), b"not ours").unwrap();
        fs::write(store.join(format!("{}.part", b)), b"half").unwrap();

        assert_eq!(prune_in(&store, &[a.clone()]).unwrap(), 2);
        assert!(store.join(&a).exists());
        assert!(!store.join(&b).exists());
        assert!(store.join("readme.txt").exists());
        assert_eq!(prune_in(&root.join("missing"), &[]).unwrap(), 0);
        let _ = fs::remove_dir_all(&root);
    }
}
