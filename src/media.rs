//! Inline image previews for links in messages: checking, downloading,
//! caching and thumbnailing. The UI shows them; see `ui::chat` and
//! `lightbox`.
//!
//! A link that is shown in the transcript is checked once with a HEAD
//! request. If the server says it is a PNG, JPEG, GIF, WebP or BMP image of a
//! reasonable size, it is downloaded into a local cache and shown under the
//! message as a small thumbnail; clicking it opens a full-window viewer.
use std::path::{ Path, PathBuf };
use std::sync::Arc;
use std::time::{ Duration, SystemTime };


/// The decoded frames of an animated image.
pub struct Frames {
    pub width: u32,
    pub height: u32,
    /// RGBA pixels and how long each frame shows.
    pub frames: Vec<(Arc<Vec<u8>>, Duration)>,
}

impl std::fmt::Debug for Frames {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Frames({}x{}, {})", self.width, self.height, self.frames.len())
    }
}

/// Animations larger than this when decoded stay still.
#[cfg(feature = "desktop")]
const MAX_ANIMATION_BYTES: usize = 96 * 1024 * 1024;

#[cfg(feature = "desktop")]
/// Decode an animated GIF's frames, if it has more than one and they fit.
fn frames(path: &Path) -> Option<Frames> {
    use image::AnimationDecoder;
    let file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let reader = image::ImageReader::new(file).with_guessed_format().ok()?;
    if reader.format()? != image::ImageFormat::Gif { return None; }
    let decoder = image::codecs::gif::GifDecoder::new(reader.into_inner()).ok()?;
    let mut frames = Vec::new();
    let (mut width, mut height, mut bytes) = (0, 0, 0usize);
    for frame in decoder.into_frames() {
        let frame = frame.ok()?;
        let (numerator, denominator) = frame.delay().numer_denom_ms();
        let ms = numerator.checked_div(denominator).unwrap_or(0);
        // Browsers show "0 ms" frames for 100 ms, and nothing faster than 20 ms.
        let delay = Duration::from_millis(if ms < 20 { 100 } else { ms as u64 });
        let buffer = frame.into_buffer();
        (width, height) = buffer.dimensions();
        bytes += buffer.as_raw().len();
        if bytes > MAX_ANIMATION_BYTES { return None; }
        frames.push((Arc::new(buffer.into_raw()), delay));
    }
    (frames.len() > 1).then_some(Frames { width, height, frames })
}

/// Larger images are not previewed.
pub const MAX_BYTES: u64 = 25 * 1024 * 1024;
/// Images with more pixels than this are not decoded.
const MAX_PIXELS: u64 = 64_000_000;
/// The thumbnail's bounding box, in logical pixels (about 4 × 3 cm).
pub const THUMB_W: f32 = 240.;
pub const THUMB_H: f32 = 180.;
/// Downloads running at once.
pub const PARALLEL: usize = 3;
/// The cache keeps images used in the last 30 days, at most 500 MB of
/// them (200 MB on phones).
/// Anyone in a room can post image links, so it must not grow without limit.
pub const CACHE_MAX_AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
pub const CACHE_MAX_BYTES: u64 = if cfg!(feature = "mobile") { 200 } else { 500 } * 1024 * 1024;
/// A `.part` file older than this is left over from an interrupted download.
const STALE_PART: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone)]
pub enum Preview {
    Pending,
    /// `thumb` is a small still image for the transcript; `path` is the
    /// original, shown in the viewer. Animated GIFs also carry their frames.
    Ready { path: Arc<Path>, thumb: Arc<Path>, width: u32, height: u32, frames: Option<Arc<Frames>> },
    /// Not an image, too large, or unreachable.
    None,
}

/// The file extension for a previewable image content type.
pub fn image_extension(content_type: &str) -> Option<&'static str> {
    let mime = content_type.split(';').next()?.trim().to_ascii_lowercase();
    Some(match mime.as_str() {
        "image/png" | "image/apng" => "png",
        "image/jpeg" | "image/jpg" | "image/pjpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/bmp" | "image/x-ms-bmp" => "bmp",
        _ => return None,
    })
}

/// A still, downscaled copy for the transcript (2× the box for sharp HiDPI).
/// GIFs keep only their first frame, so thumbnails never animate.
fn thumbnail(path: &Path) -> Option<PathBuf> {
    let target = path.with_extension("thumb.png");
    if target.exists() { return Some(target); }
    let image = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let (w, h) = ((THUMB_W * 2.) as u32, (THUMB_H * 2.) as u32);
    // Shrink only; small images are kept at their own size.
    let thumb = if image.width() <= w && image.height() <= h { image } else { image.thumbnail(w, h) };
    let temp = path.with_extension("thumb.png.part");
    thumb.save_with_format(&temp, image::ImageFormat::Png).ok()?;
    std::fs::rename(&temp, &target).ok()?;
    Some(target)
}

/// Photos often store their rotation as an EXIF tag. Some renderers apply
/// it and some do not, so a rotated photo gets an upright copy that every
/// view uses: original, thumbnail and size all agree.
fn upright(path: &Path) -> Option<PathBuf> {
    use image::ImageDecoder;
    let mut decoder = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    if orientation == image::metadata::Orientation::NoTransforms { return Some(path.to_path_buf()); }
    let target = path.with_extension("upright.jpg");
    if target.exists() { return Some(target); }
    let mut picture = image::DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(orientation);
    let temp = path.with_extension("upright.jpg.part");
    let file = std::io::BufWriter::new(std::fs::File::create(&temp).ok()?);
    picture.to_rgb8().write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(file, 92)).ok()?;
    std::fs::rename(&temp, &target).ok()?;
    Some(target)
}

/// Phone apps decode images themselves, at the size they show them. Only the
/// upright size is needed here, to make room for the image.
#[cfg(feature = "mobile")]
async fn ready(path: PathBuf) -> Option<Preview> {
    tokio::task::spawn_blocking(move || {
        use image::{ ImageDecoder, metadata::Orientation::* };
        let (mut width, mut height) = dimensions(&path)?;
        let mut decoder = image::ImageReader::open(&path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
        if matches!(decoder.orientation(), Ok(Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH)) {
            (width, height) = (height, width);
        }
        let path: Arc<Path> = path.into();
        Some(Preview::Ready { thumb: path.clone(), path, width, height, frames: None })
    }).await.ok().flatten()
}

#[cfg(feature = "desktop")]
async fn ready(path: PathBuf) -> Option<Preview> {
    tokio::task::spawn_blocking(move || {
        let shown = upright(&path).unwrap_or(path);
        let (width, height) = dimensions(&shown)?;
        let thumb = thumbnail(&shown).unwrap_or_else(|| shown.clone());
        let frames = frames(&shown).map(Arc::new);
        Some(Preview::Ready { path: shown.into(), thumb: thumb.into(), width, height, frames })
    }).await.ok().flatten()
}

pub fn cache_name(url: &str) -> String {
    crate::text::sha256_hex(url.as_bytes())
}

/// Width and height of an image file, if it is one we can show.
fn dimensions(path: &Path) -> Option<(u32, u32)> {
    let reader = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    use image::ImageFormat::*;
    if !matches!(reader.format()?, Png | Jpeg | Gif | WebP | Bmp) { return None; }
    let (w, h) = reader.into_dimensions().ok()?;
    (w > 0 && h > 0 && (w as u64) * (h as u64) <= MAX_PIXELS).then_some((w, h))
}

/// The cached preview for a link, if its image was downloaded before.
async fn cached(url: &str, dir: &Path) -> Option<Preview> {
    let name = cache_name(url);
    for ext in ["png", "jpg", "gif", "webp", "bmp"] {
        let path = dir.join(format!("{name}.{ext}"));
        if path.exists() {
            touch(&path);
            if let Some(preview) = ready(path).await { return Some(preview); }
        }
    }
    None
}

pub async fn fetch(url: &str, dir: &Path) -> Result<Preview, String> {
    let name = cache_name(url);
    if let Some(preview) = cached(url, dir).await { return Ok(preview); }

    // Ask first, so pages and large files are never downloaded.
    let head = crate::http::head(url).await?;
    if head.success() {
        if image_extension(head.header("content-type").unwrap_or("")).is_none() { return Ok(Preview::None); }
        if head.content_length().is_some_and(|length| length > MAX_BYTES) { return Ok(Preview::None); }
    } else if !matches!(head.status, 403 | 405 | 501) {
        // Some servers refuse HEAD; the GET below still checks the type
        // before reading the body.
        return Err(format!("HEAD returned {}", head.status));
    }

    let (head, body) = crate::http::get(url, MAX_BYTES, |head| image_extension(head.header("content-type").unwrap_or("")).is_some()).await?;
    if !head.success() { return Err(format!("GET returned {}", head.status)); }
    let (Some(ext), Some(bytes)) = (image_extension(head.header("content-type").unwrap_or("")), body) else { return Ok(Preview::None); };

    let path = dir.join(format!("{name}.{ext}"));
    let temp = dir.join(format!("{name}.{ext}.part"));
    let target = path.clone();
    let valid = tokio::task::spawn_blocking(move || -> Result<bool, String> {
        std::fs::write(&temp, &bytes).map_err(|e| e.to_string())?;
        if dimensions(&temp).is_none() { let _ = std::fs::remove_file(&temp); return Ok(false); }
        std::fs::rename(&temp, &target).map_err(|e| e.to_string())?;
        if let Some(dir) = target.parent() { prune(dir, CACHE_MAX_BYTES, CACHE_MAX_AGE, SystemTime::now()); }
        Ok(true)
    }).await.map_err(|e| e.to_string())??;
    if !valid { return Ok(Preview::None); }
    Ok(ready(path).await.unwrap_or(Preview::None))
}

/// Fit an image into the thumbnail box without enlarging it.
pub fn thumbnail_size(width: u32, height: u32) -> (f32, f32) {
    let (w, h) = (width.max(1) as f32, height.max(1) as f32);
    let scale = (THUMB_W / w).min(THUMB_H / h).min(1.0);
    ((w * scale).max(16.), (h * scale).max(16.))
}

/// Where previews are cached, created on first use.
pub fn cache_dir() -> Option<PathBuf> {
    let dir = crate::storage::cache_dir()?.join("images");
    std::fs::create_dir_all(&dir).map_err(|error| log::warn!("Cannot create the image cache {}: {error}", dir.display())).ok()?;
    Some(dir)
}

/// Marks a cached image as used now, so pruning keeps it.
fn touch(path: &Path) {
    let _ = std::fs::File::options().append(true).open(path).and_then(|file| file.set_modified(SystemTime::now()));
}

/// Keeps the image cache bounded: deletes leftover `.part` files, images not
/// used within `max_age`, then the least recently used until the rest fit in
/// `max_bytes`. An image's files (original, thumbnail, upright copy) share
/// the name up to the first dot and are deleted together.
pub fn prune(dir: &Path, max_bytes: u64, max_age: Duration, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(dir) else { return; };
    let age = |time: SystemTime| now.duration_since(time).unwrap_or_default();
    // name prefix -> (bytes, last used, files)
    let mut images: std::collections::HashMap<String, (u64, SystemTime, Vec<PathBuf>)> = Default::default();
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue; };
        if !meta.is_file() { continue; }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let modified = meta.modified().unwrap_or(now);
        if name.ends_with(".part") {
            if age(modified) > STALE_PART { let _ = std::fs::remove_file(&path); }
            continue;
        }
        let key = name.split('.').next().unwrap_or_default().to_owned();
        let image = images.entry(key).or_insert((0, SystemTime::UNIX_EPOCH, Vec::new()));
        image.0 += meta.len();
        image.1 = image.1.max(modified);
        image.2.push(path);
    }
    let mut images: Vec<_> = images.into_values().collect();
    // Newest first; drop from the end.
    images.sort_by(|a, b| b.1.cmp(&a.1));
    let mut total: u64 = images.iter().map(|image| image.0).sum();
    let mut removed = 0;
    while let Some(oldest) = images.last() {
        if age(oldest.1) <= max_age && total <= max_bytes { break; }
        let (bytes, _, files) = images.pop().unwrap();
        for file in files { let _ = std::fs::remove_file(file); }
        total -= bytes;
        removed += 1;
    }
    if removed > 0 { log::info!("Image cache: removed {removed} images, {} MB left", total / (1024 * 1024)); }
}

/// A link's preview: from the cache at once, else downloaded, at most
/// `PARALLEL` downloads at a time.
pub async fn preview(url: String) -> Preview {
    // Clean up once per run, off the GUI thread.
    static PRUNED: std::sync::Once = std::sync::Once::new();
    PRUNED.call_once(|| {
        if let Some(dir) = cache_dir() {
            tokio::task::spawn_blocking(move || prune(&dir, CACHE_MAX_BYTES, CACHE_MAX_AGE, SystemTime::now()));
        }
    });
    let Some(dir) = cache_dir() else { return Preview::None; };
    // A cached image never waits behind downloads.
    if let Some(preview) = cached(&url, &dir).await { return preview; }
    static LIMIT: std::sync::OnceLock<Arc<tokio::sync::Semaphore>> = std::sync::OnceLock::new();
    let limit = LIMIT.get_or_init(|| Arc::new(tokio::sync::Semaphore::new(PARALLEL))).clone();
    let _permit = limit.acquire_owned().await;
    // Checks the cache again: another link may have fetched it meanwhile.
    match fetch(&url, &dir).await {
        Ok(preview) => preview,
        Err(error) => { log::debug!("No preview for {url}: {error}"); Preview::None }
    }
}

/// Whether a link can be previewed at all (http or https).
pub fn is_web_link(url: &str) -> bool {
    url.get(..7).is_some_and(|s| s.eq_ignore_ascii_case("http://")) || url.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("https://"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_common_image_types_are_previewed() {
        assert_eq!(image_extension("image/png"), Some("png"));
        assert_eq!(image_extension("IMAGE/JPEG; charset=binary"), Some("jpg"));
        assert_eq!(image_extension("image/webp"), Some("webp"));
        assert_eq!(image_extension("image/gif"), Some("gif"));
        assert_eq!(image_extension("image/svg+xml"), None);
        assert_eq!(image_extension("text/html"), None);
        assert_eq!(image_extension(""), None);
    }

    #[test]
    fn thumbnails_fit_the_box_and_keep_their_shape() {
        assert_eq!(thumbnail_size(4000, 3000), (240., 180.));
        assert_eq!(thumbnail_size(3000, 4000), (135., 180.));
        let (w, h) = thumbnail_size(10000, 100);
        assert_eq!(w, 240.);
        assert!(h >= 16.);
        // Small images are not enlarged.
        assert_eq!(thumbnail_size(100, 50), (100., 50.));
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbImage::from_pixel(width, height, image::Rgb([200, 100, 50]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("snack-media-{name}-{}", crate::uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    // A one-route-per-path HTTP server: HEAD and GET, Content-Type, 405s.
    async fn serve(image: Vec<u8>) -> std::net::SocketAddr {
        use tokio::io::{ AsyncReadExt, AsyncWriteExt };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else { return; };
                let image = image.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0; 4096];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let request = String::from_utf8_lossy(&buf[..n]).to_string();
                    let head = request.starts_with("HEAD ");
                    let path = request.split_whitespace().nth(1).unwrap_or("/").to_string();
                    let (status, kind, body): (&str, &str, Vec<u8>) = match path.as_str() {
                        "/a.png" => ("200 OK", "image/png", image.clone()),
                        "/nohead" if head => ("405 Method Not Allowed", "text/plain", Vec::new()),
                        "/nohead" => ("200 OK", "image/png", image.clone()),
                        "/fake.png" => ("200 OK", "image/png", b"not an image".to_vec()),
                        _ => ("200 OK", "text/html", b"<html></html>".to_vec()),
                    };
                    let header = format!("HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                    let _ = socket.write_all(header.as_bytes()).await;
                    if !head { let _ = socket.write_all(&body).await; }
                });
            }
        });
        addr
    }

    #[test]
    fn the_cache_drops_old_images_then_the_least_recently_used() {
        let dir = temp_dir("prune");
        let now = SystemTime::now();
        let day = Duration::from_secs(24 * 60 * 60);
        let put = |name: &str, bytes: usize, ago: Duration| {
            let path = dir.join(name);
            std::fs::write(&path, vec![0u8; bytes]).unwrap();
            std::fs::File::options().append(true).open(&path).unwrap().set_modified(now - ago).unwrap();
        };
        put("old.png", 10, 40 * day);
        put("old.thumb.png", 10, 40 * day);
        put("a.png", 300, 3 * day);
        put("a.thumb.png", 50, 3 * day);
        put("b.jpg", 300, 2 * day);
        // The thumbnail was made today, so b counts as used today.
        put("b.thumb.png", 50, Duration::ZERO);
        put("c.png", 300, day);
        put("c.png.part", 5, Duration::ZERO);
        put("d.png.part", 5, day);
        prune(&dir, 800, 30 * day, now);
        let mut left: Vec<String> = std::fs::read_dir(&dir).unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        // old: too old. a: least recently used, over 800 bytes with it.
        // d's .part is stale; c's may still be downloading.
        assert_eq!(left, ["b.jpg", "b.thumb.png", "c.png", "c.png.part"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn images_are_checked_downloaded_cached_and_thumbnailed() {
        let addr = serve(png(1200, 600)).await;
        let dir = temp_dir("fetch");
        let url = format!("http://{addr}/a.png");
        let Preview::Ready { path, thumb, width, height, .. } = fetch(&url, &dir).await.unwrap() else { panic!("expected a preview"); };
        assert_eq!((width, height), (1200, 600));
        assert!(path.exists() && thumb.exists());
        // Phone apps shrink images themselves.
        assert_eq!(dimensions(&thumb), Some(if cfg!(feature = "mobile") { (1200, 600) } else { (480, 240) }));
        // The second look uses the cache.
        assert!(matches!(fetch(&url, &dir).await.unwrap(), Preview::Ready { .. }));
        // Pages are not downloaded; a refused HEAD still works; fakes are dropped.
        assert!(matches!(fetch(&format!("http://{addr}/page"), &dir).await.unwrap(), Preview::None));
        assert!(matches!(fetch(&format!("http://{addr}/nohead"), &dir).await.unwrap(), Preview::Ready { .. }));
        assert!(matches!(fetch(&format!("http://{addr}/fake.png"), &dir).await.unwrap(), Preview::None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // A JPEG whose EXIF says "rotate 90° clockwise" (orientation 6).
    fn rotated_jpeg(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbImage::from_pixel(width, height, image::Rgb([10, 200, 30]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Jpeg).unwrap();
        let jpeg = bytes.into_inner();
        let mut tiff = b"MM\x00\x2a\x00\x00\x00\x08".to_vec();
        tiff.extend_from_slice(&[0, 1, 0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, 0, 0, 0, 0]);
        let mut app1 = b"Exif\x00\x00".to_vec();
        app1.extend_from_slice(&tiff);
        let length = (app1.len() + 2) as u16;
        let mut out = jpeg[..2].to_vec();
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&length.to_be_bytes());
        out.extend_from_slice(&app1);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    // The renderer's own loader (vendored iced_graphics) also turns photos
    // upright, from the decoder's EXIF orientation.
    #[cfg(feature = "desktop")]
    #[test]
    fn the_renderer_loads_rotated_photos_upright() {
        let handle = iced::widget::image::Handle::from_bytes(rotated_jpeg(40, 20));
        let buffer = iced_winit::graphics::image::load(&handle).unwrap();
        assert_eq!(buffer.dimensions(), (20, 40));
    }

    // Phone apps turn photos themselves, so they get the original.
    #[cfg(feature = "mobile")]
    #[tokio::test]
    async fn rotated_photos_keep_their_file_and_report_the_upright_size() {
        let dir = temp_dir("upright");
        let path = dir.join("photo.jpg");
        std::fs::write(&path, rotated_jpeg(200, 100)).unwrap();
        let Some(Preview::Ready { path: shown, width, height, .. }) = ready(path.clone()).await else { panic!("expected a preview"); };
        assert_eq!((&*shown, width, height), (path.as_path(), 100, 200));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(feature = "desktop")]
    #[tokio::test]
    async fn rotated_photos_are_shown_upright_everywhere() {
        let dir = temp_dir("upright");
        let path = dir.join("photo.jpg");
        std::fs::write(&path, rotated_jpeg(200, 100)).unwrap();
        let Some(Preview::Ready { path: shown, thumb, width, height, .. }) = ready(path.clone()).await else { panic!("expected a preview"); };
        assert_eq!((width, height), (100, 200), "the size is the upright one");
        assert_ne!(&*shown, path.as_path(), "an upright copy is shown");
        assert_eq!(dimensions(&thumb), Some((100, 200)));
        // Upright photos are used as they are.
        let plain = dir.join("plain.png");
        std::fs::write(&plain, png(30, 20)).unwrap();
        let Some(Preview::Ready { path: shown, .. }) = ready(plain.clone()).await else { panic!(); };
        assert_eq!(&*shown, plain.as_path());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(feature = "desktop")]
    #[tokio::test]
    async fn animated_gifs_keep_their_frames_and_stills_do_not() {
        use image::{ codecs::gif::GifEncoder, Delay, Frame, RgbaImage };
        let dir = temp_dir("gif");
        let path = dir.join("anim.gif");
        {
            let mut encoder = GifEncoder::new(std::fs::File::create(&path).unwrap());
            for (shade, ms) in [(0u8, 50u32), (255, 0)] {
                let frame = Frame::from_parts(RgbaImage::from_pixel(8, 6, image::Rgba([shade, 0, 0, 255])), 0, 0, Delay::from_numer_denom_ms(ms, 1));
                encoder.encode_frame(frame).unwrap();
            }
        }
        let Some(Preview::Ready { frames: Some(frames), .. }) = ready(path).await else { panic!("expected frames"); };
        assert_eq!((frames.width, frames.height, frames.frames.len()), (8, 6, 2));
        assert_eq!(frames.frames[0].1, Duration::from_millis(50));
        assert_eq!(frames.frames[1].1, Duration::from_millis(100), "0 ms frames show for 100 ms");
        let still = dir.join("still.png");
        std::fs::write(&still, png(8, 6)).unwrap();
        assert!(matches!(ready(still).await, Some(Preview::Ready { frames: None, .. })));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cache_names_are_stable_hex() {
        let name = cache_name("https://example.org/a.png");
        assert_eq!(name.len(), 64);
        assert_eq!(name, cache_name("https://example.org/a.png"));
        assert_ne!(name, cache_name("https://example.org/b.png"));
    }
}
