//! On-demand WebP thumbnail generator with versioned disk caching, single-flight deduplication,
//! bounded concurrency, and strict decode memory limits.

use std::collections::HashMap;
use std::fs::{DirBuilder, File};
use std::io::{self, BufReader};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use image::codecs::gif::GifDecoder;
use image::codecs::png::PngDecoder;
use image::metadata::Orientation;
use image::{
    AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, RgbImage,
    RgbaImage,
};
use moxcms::{ColorProfile, DataColorSpace, Layout, TransformOptions};
use prince_inventory_core::{Sha256Digest, ThumbnailSize};
use tokio::sync::{Semaphore, watch};

use crate::blob::{BlobStore, TEMP_SUFFIX, THUMB_TEMP_PREFIX};

/// Maximum concurrent decode/resize/encode jobs across the server.
const MAX_CONCURRENT_JOBS: usize = 4;
/// Maximum distinct `(sha256, size)` jobs queued or running at once.
const MAX_IN_FLIGHT_JOBS: usize = 64;
/// Reject images wider or taller than this before decoding to guard against decompression bombs.
const MAX_IMAGE_DIMENSION: u32 = 12_000;
/// Reject images with more total pixels than this before decoding (36 MP).
const MAX_IMAGE_PIXELS: u64 = 36_000_000;
/// Cap decoder output allocations per image at 256 MiB.
const MAX_DECODE_ALLOC_BYTES: u64 = 256 * 1024 * 1024;
// 8-bit RGBA at the pixel limit always fits, so only 16-bit PNGs need the byte check.
const _: () = assert!(MAX_IMAGE_PIXELS * 4 <= MAX_DECODE_ALLOC_BYTES);
/// Cap EXIF and ICC metadata reads (e.g. WebP `EXIF`/`ICCP` chunks) at 1 MiB.
const MAX_METADATA_BYTES: usize = 1024 * 1024;
/// Lossy WebP quality (0–100) calibrated similarly to `cwebp -q 80`.
const WEBP_QUALITY: f32 = 80.0;
/// Compression effort (0 fastest to 6 smallest); 4 balances speed and file size.
const WEBP_METHOD: u8 = 4;

#[derive(Debug, Clone)]
enum FlightError {
    NotFound,
    Other(String),
}

type FlightKey = (Sha256Digest, ThumbnailSize);
type FlightResult = Result<Ready, FlightError>;
/// Holds only senders so `tx.is_closed()` reflects whether any live caller is still waiting.
type FlightMap = HashMap<FlightKey, Arc<watch::Sender<Option<FlightResult>>>>;

/// A ready-to-stream thumbnail (or original-file fallback) with its media type and length.
#[derive(Debug)]
pub struct Thumbnail {
    pub content_type: &'static str,
    pub size_bytes: u64,
    /// `true` when serving a generated WebP thumbnail; `false` for original-blob fallbacks.
    pub is_generated: bool,
    pub file: tokio::fs::File,
}

#[derive(Debug)]
pub(crate) enum ThumbnailError {
    Busy,
    Io(io::Error),
}

impl From<io::Error> for ThumbnailError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ready {
    CachedWebp,
    UseOriginal,
}

/// Coordinates on-demand thumbnail generation, deduplicating concurrent requests for the same
/// `(sha256, size)` and bounding parallel CPU/memory work and queue depth.
#[derive(Debug, Clone)]
pub(crate) struct ThumbnailCache {
    permits: Arc<Semaphore>,
    in_flight: Arc<Mutex<FlightMap>>,
    max_in_flight: usize,
}

impl ThumbnailCache {
    pub(crate) fn new() -> Self {
        Self::with_limits(MAX_CONCURRENT_JOBS, MAX_IN_FLIGHT_JOBS)
    }

    fn with_limits(max_concurrent: usize, max_in_flight: usize) -> Self {
        Self {
            permits: Arc::new(Semaphore::new(max_concurrent)),
            in_flight: Arc::new(Mutex::new(HashMap::new())),
            max_in_flight,
        }
    }

    /// Returns a file handle for the requested thumbnail size, generating and caching it on disk
    /// on first miss, or falling back to the original attachment blob when appropriate.
    pub(crate) async fn open(
        &self,
        blobs: &BlobStore,
        digest: &Sha256Digest,
        original_mime: &'static str,
        size: ThumbnailSize,
    ) -> Result<Thumbnail, ThumbnailError> {
        // There is no AVIF decoder here, so the original is always sent and no marker is needed.
        if original_mime != "image/avif" {
            // Cached WebP files are persisted atomically, so opening directly avoids a blocking
            // `try_exists` round-trip on every warm cache hit.
            if let Some(thumb) = open_cached(blobs, digest, size).await {
                return Ok(thumb);
            }
            if self.ensure_ready(blobs, digest, size).await? == Ready::CachedWebp
                && let Some(thumb) = open_cached(blobs, digest, size).await
            {
                return Ok(thumb);
            }
        }
        let file = blobs.open_blob(digest).await?;
        let size_bytes = file.metadata().await?.len();
        Ok(Thumbnail {
            content_type: original_mime,
            size_bytes,
            is_generated: false,
            file,
        })
    }

    async fn ensure_ready(
        &self,
        blobs: &BlobStore,
        digest: &Sha256Digest,
        size: ThumbnailSize,
    ) -> Result<Ready, ThumbnailError> {
        if let Some(cached) = check_disk_cache(blobs, digest, size).await {
            return Ok(cached);
        }

        let key = (digest.clone(), size);
        let mut rx = {
            let mut map = self
                .in_flight
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(existing) = map.get(&key) {
                existing.subscribe()
            } else {
                if map.len() >= self.max_in_flight {
                    return Err(ThumbnailError::Busy);
                }
                let (tx, rx) = watch::channel(None);
                let tx = Arc::new(tx);
                map.insert(key.clone(), tx.clone());
                let cache = self.clone();
                let blobs = blobs.clone();
                tokio::spawn(async move {
                    let _cleanup = FlightGuard {
                        in_flight: cache.in_flight.clone(),
                        key: key.clone(),
                        tx: tx.clone(),
                    };
                    if let Some(outcome) = cache.run_job(blobs, key, &tx).await {
                        // Stored even without receivers: a caller can still subscribe until the
                        // guard drops.
                        tx.send_replace(Some(outcome));
                    }
                });
                rx
            }
        };

        let result = rx
            .wait_for(|value| value.is_some())
            .await
            .map_err(|_| io::Error::other("thumbnail generation task exited unexpectedly"))?
            .as_ref()
            .expect("wait_for ensured Some")
            .clone();
        result.map_err(|err| match err {
            FlightError::NotFound => ThumbnailError::Io(io::Error::new(
                io::ErrorKind::NotFound,
                "attachment blob is missing",
            )),
            FlightError::Other(msg) => ThumbnailError::Io(io::Error::other(msg)),
        })
    }

    async fn run_job(
        &self,
        blobs: BlobStore,
        key: FlightKey,
        tx: &Arc<watch::Sender<Option<FlightResult>>>,
    ) -> Option<FlightResult> {
        let _permit = match self.permits.clone().acquire_owned().await {
            Ok(permit) => permit,
            Err(_) => {
                return Some(Err(FlightError::Other(
                    "thumbnail semaphore closed".to_owned(),
                )));
            }
        };
        // Skip CPU/disk work if every caller disconnected while this job was queued; remove the
        // map entry under the mutex while confirming no new caller subscribed in between.
        if tx.is_closed() {
            let mut map = self
                .in_flight
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if tx.is_closed() {
                if map.get(&key).is_some_and(|entry| Arc::ptr_eq(entry, tx)) {
                    map.remove(&key);
                }
                return None;
            }
        }
        let (digest, size) = key;
        // Re-check disk after waiting on the semaphore in case a previous run just finished.
        if let Some(ready) = check_disk_cache(&blobs, &digest, size).await {
            return Some(Ok(ready));
        }
        let outcome = tokio::task::spawn_blocking(move || {
            original_on_panic(&blobs, &digest, size, || {
                generate_and_cache(&blobs, &digest, size)
            })
        })
        .await
        .map_err(|err| FlightError::Other(format!("thumbnail task failed: {err}")))
        .and_then(|res| {
            res.map_err(|err| {
                if err.kind() == io::ErrorKind::NotFound {
                    FlightError::NotFound
                } else {
                    FlightError::Other(err.to_string())
                }
            })
        });
        Some(outcome)
    }
}

/// Catches panics from third-party decoders or encoders, caching a `.orig` marker and falling back
/// to the original blob so a malformed input never turns into a 500 or loops on retries.
fn original_on_panic(
    blobs: &BlobStore,
    digest: &Sha256Digest,
    size: ThumbnailSize,
    work: impl FnOnce() -> io::Result<Ready>,
) -> io::Result<Ready> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| {
        tracing::warn!(sha256 = digest.as_str(), "thumbnail generation panicked");
        cache_orig_marker(blobs, digest, size);
        Ok(Ready::UseOriginal)
    })
}

/// Removes the single-flight map entry even if the spawned generator task panics.
struct FlightGuard {
    in_flight: Arc<Mutex<FlightMap>>,
    key: FlightKey,
    tx: Arc<watch::Sender<Option<FlightResult>>>,
}

impl Drop for FlightGuard {
    fn drop(&mut self) {
        let mut map = self
            .in_flight
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if map
            .get(&self.key)
            .is_some_and(|entry| Arc::ptr_eq(entry, &self.tx))
        {
            map.remove(&self.key);
        }
    }
}

fn webp_path(blobs: &BlobStore, digest: &Sha256Digest, size: ThumbnailSize) -> PathBuf {
    blobs
        .thumbnail_dir(digest)
        .join(format!("{}.webp", size.as_str()))
}

fn orig_marker_path(blobs: &BlobStore, digest: &Sha256Digest, size: ThumbnailSize) -> PathBuf {
    blobs
        .thumbnail_dir(digest)
        .join(format!("{}.orig", size.as_str()))
}

async fn open_cached(
    blobs: &BlobStore,
    digest: &Sha256Digest,
    size: ThumbnailSize,
) -> Option<Thumbnail> {
    let file = match tokio::fs::File::open(webp_path(blobs, digest, size)).await {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return None,
        Err(err) => {
            tracing::warn!(error = %err, "failed to read cached thumbnail");
            return None;
        }
    };
    match file.metadata().await {
        Ok(meta) => Some(Thumbnail {
            content_type: "image/webp",
            size_bytes: meta.len(),
            is_generated: true,
            file,
        }),
        Err(err) => {
            tracing::warn!(error = %err, "failed to read cached thumbnail metadata");
            None
        }
    }
}

async fn check_disk_cache(
    blobs: &BlobStore,
    digest: &Sha256Digest,
    size: ThumbnailSize,
) -> Option<Ready> {
    let webp = webp_path(blobs, digest, size);
    let orig = orig_marker_path(blobs, digest, size);
    tokio::task::spawn_blocking(move || {
        match webp.try_exists() {
            Ok(true) => return Some(Ready::CachedWebp),
            Ok(false) => {}
            Err(error) => {
                tracing::warn!(%error, "failed to check thumbnail cache");
                return None;
            }
        }
        match orig.try_exists() {
            Ok(true) => Some(Ready::UseOriginal),
            Ok(false) => None,
            Err(error) => {
                tracing::warn!(%error, "failed to check thumbnail fallback marker");
                None
            }
        }
    })
    .await
    .unwrap_or_else(|error| {
        tracing::warn!(%error, "thumbnail cache check task failed");
        None
    })
}

fn decode_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIMENSION);
    limits.max_image_height = Some(MAX_IMAGE_DIMENSION);
    limits.max_alloc = Some(MAX_DECODE_ALLOC_BYTES);
    limits
}

fn dimensions_within_limits(width: u32, height: u32) -> bool {
    width > 0
        && height > 0
        && width <= MAX_IMAGE_DIMENSION
        && height <= MAX_IMAGE_DIMENSION
        && u64::from(width) * u64::from(height) <= MAX_IMAGE_PIXELS
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fallback {
    UnrecognizedFormat,
    UnsupportedFormat,
    Animated,
    PixelLimit,
    AllocLimit,
    ExifLimit,
    IccLimit,
    DecodeError,
}

enum Decoded {
    Image {
        image: DynamicImage,
        icc_profile: Option<Vec<u8>>,
        orientation: Orientation,
    },
    /// Animated format, unsupported subformat, corrupt data, or over-limit dimensions/bytes;
    /// serve the original blob and cache a `.orig` marker so repeat requests do not re-parse it.
    UseOriginal(Fallback),
}

fn decode_source(path: &Path) -> io::Result<Decoded> {
    let file = File::open(path)?;
    let reader = ImageReader::new(BufReader::new(file)).with_guessed_format()?;
    let Some(format) = reader.format() else {
        return Ok(Decoded::UseOriginal(Fallback::UnrecognizedFormat));
    };
    match format {
        ImageFormat::Png if is_apng(path)? => Ok(Decoded::UseOriginal(Fallback::Animated)),
        ImageFormat::Png | ImageFormat::Jpeg => decode_static(reader),
        ImageFormat::Gif => decode_gif(path),
        ImageFormat::WebP => decode_webp(path),
        _ => Ok(Decoded::UseOriginal(Fallback::UnsupportedFormat)),
    }
}

fn is_data_io_error(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidData | io::ErrorKind::Other
    )
}

fn classify_image_error(err: image::ImageError) -> io::Result<Decoded> {
    match err {
        image::ImageError::IoError(io_err) if !is_data_io_error(&io_err) => Err(io_err),
        _ => Ok(Decoded::UseOriginal(Fallback::DecodeError)),
    }
}

fn classify_webp_error(err: image_webp::DecodingError) -> io::Result<Decoded> {
    match err {
        image_webp::DecodingError::IoError(io_err) if !is_data_io_error(&io_err) => Err(io_err),
        _ => Ok(Decoded::UseOriginal(Fallback::DecodeError)),
    }
}

fn is_apng(path: &Path) -> io::Result<bool> {
    let file = File::open(path)?;
    match PngDecoder::with_limits(BufReader::new(file), decode_limits()) {
        Ok(decoder) => match decoder.is_apng() {
            Ok(apng) => Ok(apng),
            Err(image::ImageError::IoError(err)) if !is_data_io_error(&err) => Err(err),
            Err(_) => Ok(false),
        },
        Err(image::ImageError::IoError(err)) if !is_data_io_error(&err) => Err(err),
        Err(_) => Ok(false),
    }
}

fn decode_static(mut reader: ImageReader<BufReader<File>>) -> io::Result<Decoded> {
    let mut limits = decode_limits();
    reader.limits(limits.clone());
    let mut decoder = match reader.into_decoder() {
        Ok(decoder) => decoder,
        Err(err) => return classify_image_error(err),
    };
    let (width, height) = decoder.dimensions();
    if !dimensions_within_limits(width, height) {
        return Ok(Decoded::UseOriginal(Fallback::PixelLimit));
    }
    if limits.reserve(decoder.total_bytes()).is_err() {
        return Ok(Decoded::UseOriginal(Fallback::AllocLimit));
    }
    let exif = match decoder.exif_metadata() {
        Ok(Some(chunk)) if chunk.len() > MAX_METADATA_BYTES => {
            return Ok(Decoded::UseOriginal(Fallback::ExifLimit));
        }
        Ok(chunk) => chunk,
        Err(image::ImageError::Limits(_)) => {
            return Ok(Decoded::UseOriginal(Fallback::ExifLimit));
        }
        Err(image::ImageError::IoError(err)) if !is_data_io_error(&err) => return Err(err),
        Err(_) => None,
    };
    let orientation = exif
        .as_deref()
        .and_then(Orientation::from_exif_chunk)
        .unwrap_or(Orientation::NoTransforms);
    let icc_profile = match decoder.icc_profile() {
        Ok(Some(icc)) if icc.len() > MAX_METADATA_BYTES => {
            return Ok(Decoded::UseOriginal(Fallback::IccLimit));
        }
        Ok(icc) => icc,
        Err(image::ImageError::Limits(_)) => {
            return Ok(Decoded::UseOriginal(Fallback::IccLimit));
        }
        Err(image::ImageError::IoError(err)) if !is_data_io_error(&err) => return Err(err),
        Err(_) => None,
    };
    let image = match DynamicImage::from_decoder(decoder) {
        Ok(image) => image,
        Err(err) => return classify_image_error(err),
    };
    Ok(Decoded::Image {
        image,
        icc_profile,
        orientation,
    })
}

fn decode_gif(path: &Path) -> io::Result<Decoded> {
    let file = File::open(path)?;
    let mut decoder = match GifDecoder::new(BufReader::new(file)) {
        Ok(decoder) => decoder,
        Err(err) => return classify_image_error(err),
    };
    let (width, height) = decoder.dimensions();
    if !dimensions_within_limits(width, height) {
        return Ok(Decoded::UseOriginal(Fallback::PixelLimit));
    }
    if decoder.set_limits(decode_limits()).is_err() {
        return Ok(Decoded::UseOriginal(Fallback::AllocLimit));
    }
    let mut frames = decoder.into_frames();
    let first = match frames.next() {
        Some(Ok(frame)) => frame,
        Some(Err(err)) => return classify_image_error(err),
        None => return Ok(Decoded::UseOriginal(Fallback::DecodeError)),
    };
    match frames.next() {
        // Animated GIF: serve original bytes to preserve animation.
        Some(Ok(_)) => Ok(Decoded::UseOriginal(Fallback::Animated)),
        Some(Err(err)) => classify_image_error(err),
        None => Ok(Decoded::Image {
            image: DynamicImage::ImageRgba8(first.into_buffer()),
            icc_profile: None,
            orientation: Orientation::NoTransforms,
        }),
    }
}

/// Decodes static WebP directly via `image_webp::WebPDecoder` so `set_memory_limit` is enforced
/// on EXIF/ICC chunk reads as well as image decoding.
fn decode_webp(path: &Path) -> io::Result<Decoded> {
    let file = File::open(path)?;
    let mut decoder = match image_webp::WebPDecoder::new(BufReader::new(file)) {
        Ok(decoder) => decoder,
        Err(err) => return classify_webp_error(err),
    };
    if decoder.is_animated() {
        return Ok(Decoded::UseOriginal(Fallback::Animated));
    }
    let (width, height) = decoder.dimensions();
    if !dimensions_within_limits(width, height) {
        return Ok(Decoded::UseOriginal(Fallback::PixelLimit));
    }
    let Some(out_bytes) = decoder.output_buffer_size() else {
        return Ok(Decoded::UseOriginal(Fallback::AllocLimit));
    };

    // Bound EXIF and ICC chunk allocations tightly before reading metadata.
    decoder.set_memory_limit(MAX_METADATA_BYTES);
    let orientation = match decoder.exif_metadata() {
        Ok(Some(chunk)) => {
            Orientation::from_exif_chunk(&chunk).unwrap_or(Orientation::NoTransforms)
        }
        Ok(None) => Orientation::NoTransforms,
        Err(image_webp::DecodingError::MemoryLimitExceeded) => {
            return Ok(Decoded::UseOriginal(Fallback::ExifLimit));
        }
        Err(err) => return classify_webp_error(err),
    };
    let icc_profile = match decoder.icc_profile() {
        Ok(Some(icc)) if icc.len() > MAX_METADATA_BYTES => {
            return Ok(Decoded::UseOriginal(Fallback::IccLimit));
        }
        Ok(icc) => icc,
        Err(image_webp::DecodingError::MemoryLimitExceeded) => {
            return Ok(Decoded::UseOriginal(Fallback::IccLimit));
        }
        Err(err) => return classify_webp_error(err),
    };

    decoder.set_memory_limit(MAX_DECODE_ALLOC_BYTES as usize);
    let mut buf = vec![0u8; out_bytes];
    if let Err(err) = decoder.read_image(&mut buf) {
        return classify_webp_error(err);
    }
    let image = if decoder.has_alpha() {
        let Some(rgba) = RgbaImage::from_raw(width, height, buf) else {
            return Ok(Decoded::UseOriginal(Fallback::DecodeError));
        };
        DynamicImage::ImageRgba8(rgba)
    } else {
        let Some(rgb) = RgbImage::from_raw(width, height, buf) else {
            return Ok(Decoded::UseOriginal(Fallback::DecodeError));
        };
        DynamicImage::ImageRgb8(rgb)
    };
    Ok(Decoded::Image {
        image,
        icc_profile,
        orientation,
    })
}

/// Computes target dimensions preserving aspect ratio without upscaling.
fn fit_dimensions(width: u32, height: u32, max_edge: u32) -> (u32, u32, bool) {
    if width <= max_edge && height <= max_edge {
        return (width, height, false);
    }
    if width >= height {
        let scaled_h = ((u64::from(height) * u64::from(max_edge) + u64::from(width) / 2)
            / u64::from(width))
        .max(1) as u32;
        (max_edge, scaled_h, true)
    } else {
        let scaled_w = ((u64::from(width) * u64::from(max_edge) + u64::from(height) / 2)
            / u64::from(height))
        .max(1) as u32;
        (scaled_w, max_edge, true)
    }
}

/// Converts RGB/RGBA or grayscale pixels tagged with an embedded ICC profile (such as Display P3,
/// Adobe RGB, or a linear/gamma grayscale profile) into sRGB so generated metadata-free WebP
/// thumbnails preserve colour accuracy.
/// Returns `Err` if the profile cannot be parsed, is grayscale on a colour image, uses an
/// unsupported colour space (such as CMYK), or fails to transform so the caller falls back to
/// the original file rather than caching shifted colours.
fn convert_to_srgb(
    pixels: &mut Vec<u8>,
    has_alpha: bool,
    has_color: bool,
    icc: &[u8],
) -> Result<(), String> {
    let src = ColorProfile::new_from_slice(icc)
        .map_err(|err| format!("unsupported ICC profile: {err}"))?;
    let dst = ColorProfile::new_srgb();
    let mut converted = vec![0u8; pixels.len()];
    match src.color_space {
        DataColorSpace::Rgb => {
            let layout = if has_alpha { Layout::Rgba } else { Layout::Rgb };
            let transform = src
                .create_transform_8bit(layout, &dst, layout, TransformOptions::default())
                .map_err(|err| format!("failed to build ICC->sRGB transform: {err}"))?;
            transform
                .transform(pixels, &mut converted)
                .map_err(|err| format!("ICC->sRGB transform failed: {err}"))?;
        }
        DataColorSpace::Gray if has_color => {
            return Err("grayscale ICC profile on a colour image".to_owned());
        }
        DataColorSpace::Gray => {
            let (src_layout, dst_layout, gray_src) = if has_alpha {
                let mut src_buf = Vec::with_capacity((pixels.len() / 4) * 2);
                for px in pixels.as_chunks::<4>().0 {
                    src_buf.push(px[0]);
                    src_buf.push(px[3]);
                }
                (Layout::GrayAlpha, Layout::Rgba, src_buf)
            } else {
                let mut src_buf = Vec::with_capacity(pixels.len() / 3);
                for px in pixels.as_chunks::<3>().0 {
                    src_buf.push(px[0]);
                }
                (Layout::Gray, Layout::Rgb, src_buf)
            };
            let transform = src
                .create_transform_8bit(src_layout, &dst, dst_layout, TransformOptions::default())
                .map_err(|err| format!("failed to build gray ICC->sRGB transform: {err}"))?;
            transform
                .transform(&gray_src, &mut converted)
                .map_err(|err| format!("gray ICC->sRGB transform failed: {err}"))?;
        }
        other => {
            return Err(format!("unsupported ICC colour space: {other:?}"));
        }
    }
    *pixels = converted;
    Ok(())
}

/// Encodes `image` to a metadata-free sRGB WebP thumbnail fitted within `max_edge`, applying EXIF
/// orientation after downscaling so rotation never allocates a full-resolution copy.
fn encode_webp(
    image: DynamicImage,
    icc_profile: Option<&[u8]>,
    orientation: Orientation,
    max_edge: u32,
) -> Result<Vec<u8>, String> {
    let src_w = image.width();
    let src_h = image.height();
    if src_w == 0 || src_h == 0 {
        return Err("image has zero dimension".to_owned());
    }
    let (mut dst_w, mut dst_h, resized) = fit_dimensions(src_w, src_h, max_edge);
    let has_color = image.color().has_color();

    let (mut pixels, mut has_alpha) = if image.color().has_alpha() {
        (image.into_rgba8().into_raw(), true)
    } else {
        (image.into_rgb8().into_raw(), false)
    };

    if resized {
        let pixel_type = if has_alpha {
            PixelType::U8x4
        } else {
            PixelType::U8x3
        };
        let src_view = ImageRef::new(src_w, src_h, &pixels, pixel_type)
            .map_err(|err| format!("source image buffer invalid: {err}"))?;
        let mut dst = Image::new(dst_w, dst_h, pixel_type);
        let options = ResizeOptions::new()
            .resize_alg(ResizeAlg::Convolution(FilterType::Lanczos3))
            .use_alpha(has_alpha);
        let mut resizer = Resizer::new();
        resizer
            .resize(&src_view, &mut dst, &options)
            .map_err(|err| format!("resize failed: {err}"))?;
        pixels = dst.into_vec();
    }

    // Compact fully opaque RGBA -> RGB in-place on the (now <= 1200x1200) buffer so we never
    // allocate an extra full-resolution copy and encode opaque images as compact VP8.
    if has_alpha && pixels.as_chunks::<4>().0.iter().all(|px| px[3] == 255) {
        let count = pixels.len() / 4;
        for i in 0..count {
            pixels[i * 3] = pixels[i * 4];
            pixels[i * 3 + 1] = pixels[i * 4 + 1];
            pixels[i * 3 + 2] = pixels[i * 4 + 2];
        }
        pixels.truncate(count * 3);
        has_alpha = false;
    }

    if orientation != Orientation::NoTransforms {
        let mut small = if has_alpha {
            DynamicImage::ImageRgba8(
                RgbaImage::from_raw(dst_w, dst_h, pixels)
                    .ok_or_else(|| "resized rgba buffer invalid".to_owned())?,
            )
        } else {
            DynamicImage::ImageRgb8(
                RgbImage::from_raw(dst_w, dst_h, pixels)
                    .ok_or_else(|| "resized rgb buffer invalid".to_owned())?,
            )
        };
        small.apply_orientation(orientation);
        dst_w = small.width();
        dst_h = small.height();
        pixels = small.into_bytes();
    }

    if let Some(icc) = icc_profile {
        convert_to_srgb(&mut pixels, has_alpha, has_color, icc)?;
    }

    let config = webp_lossy::Config::new(WEBP_QUALITY).with_method(WEBP_METHOD);
    let encoder = webp_lossy::Encoder::new(config);
    if has_alpha {
        encoder
            .encode_rgba(dst_w, dst_h, &pixels)
            .map_err(|err| format!("webp rgba encode failed: {err}"))
    } else {
        encoder
            .encode_rgb(dst_w, dst_h, &pixels)
            .map_err(|err| format!("webp rgb encode failed: {err}"))
    }
}

fn cache_orig_marker(blobs: &BlobStore, digest: &Sha256Digest, size: ThumbnailSize) {
    if let Err(error) = write_cache_file(blobs, digest, &orig_marker_path(blobs, digest, size), &[])
    {
        tracing::warn!(%error, "failed to cache thumbnail fallback marker");
    }
}

fn generate_and_cache(
    blobs: &BlobStore,
    digest: &Sha256Digest,
    size: ThumbnailSize,
) -> io::Result<Ready> {
    let source_path = blobs.path(digest);
    // Ensure missing blobs propagate NotFound rather than caching a fallback marker.
    let _ = std::fs::metadata(&source_path)?;
    let (image, icc_profile, orientation) = match decode_source(&source_path)? {
        Decoded::Image {
            image,
            icc_profile,
            orientation,
        } => (image, icc_profile, orientation),
        Decoded::UseOriginal(reason) => {
            tracing::debug!(?reason, "thumbnail fallback to original");
            cache_orig_marker(blobs, digest, size);
            return Ok(Ready::UseOriginal);
        }
    };

    let webp = match encode_webp(image, icc_profile.as_deref(), orientation, size.max_edge()) {
        Ok(encoded) => encoded,
        Err(err) => {
            tracing::debug!(%err, "thumbnail fallback: encode failed");
            cache_orig_marker(blobs, digest, size);
            return Ok(Ready::UseOriginal);
        }
    };

    if let Err(error) = write_cache_file(blobs, digest, &webp_path(blobs, digest, size), &webp) {
        tracing::warn!(%error, "failed to cache thumbnail");
        return Ok(Ready::UseOriginal);
    }
    Ok(Ready::CachedWebp)
}

fn write_cache_file(
    blobs: &BlobStore,
    digest: &Sha256Digest,
    target: &Path,
    bytes: &[u8],
) -> io::Result<()> {
    // Avoid creating an orphan cache directory if the source blob was concurrently deleted.
    if !blobs.path(digest).try_exists()? {
        return Ok(());
    }
    let dir = blobs.thumbnail_dir(digest);
    ensure_private_dir(&dir)?;
    let mut temp = match tempfile::Builder::new()
        .prefix(THUMB_TEMP_PREFIX)
        .suffix(TEMP_SUFFIX)
        .tempfile_in(&dir)
    {
        Ok(temp) => temp,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
    io::Write::write_all(&mut temp, bytes)?;
    temp.as_file().sync_all()?;
    if !blobs.path(digest).try_exists()? {
        drop(temp);
        // Only succeeds when empty, so another size's file is never lost.
        let _ = std::fs::remove_dir(&dir);
        return Ok(());
    }
    match temp.persist(target) {
        Ok(_) => {}
        Err(err) if err.error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err.error),
    }
    #[cfg(unix)]
    match File::open(&dir) {
        Ok(dir_file) => dir_file.sync_all()?,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    }
    Ok(())
}

fn ensure_private_dir(dir: &Path) -> io::Result<()> {
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

#[cfg(test)]
mod tests {
    use image::codecs::png::PngEncoder;
    use image::{ColorType, ImageEncoder};

    use super::*;

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &byte in data {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }

    fn make_patched_png(width: u32, height: u32, bit_depth: u8, color_type: u8) -> Vec<u8> {
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(&[0, 0, 0, 255], 1, 1, ColorType::Rgba8.into())
            .unwrap();
        png[16..20].copy_from_slice(&width.to_be_bytes());
        png[20..24].copy_from_slice(&height.to_be_bytes());
        png[24] = bit_depth;
        png[25] = color_type;
        let crc = crc32(&png[12..29]);
        png[29..33].copy_from_slice(&crc.to_be_bytes());
        png
    }

    #[test]
    fn fit_dimensions_preserves_aspect_ratio_and_never_upscales() {
        assert_eq!(fit_dimensions(100, 80, 128), (100, 80, false));
        assert_eq!(fit_dimensions(128, 128, 128), (128, 128, false));
        assert_eq!(fit_dimensions(1600, 1200, 480), (480, 360, true));
        assert_eq!(fit_dimensions(1200, 1600, 480), (360, 480, true));
        assert_eq!(fit_dimensions(4000, 10, 128), (128, 1, true));
        assert_eq!(fit_dimensions(10, 4000, 128), (1, 128, true));
    }

    #[test]
    fn encode_webp_produces_compact_valid_thumbnails_across_sizes() {
        let (w, h) = (1600u32, 1000u32);
        let mut rgb = vec![0u8; (w * h * 3) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 3) as usize;
                rgb[i] = ((x * 255) / w) as u8;
                rgb[i + 1] = ((y * 255) / h) as u8;
                rgb[i + 2] = (((x.wrapping_mul(7) ^ y.wrapping_mul(13)) >> 2) & 0xff) as u8;
            }
        }
        let img = DynamicImage::ImageRgb8(RgbImage::from_raw(w, h, rgb).unwrap());
        for size in [ThumbnailSize::Sm, ThumbnailSize::Md, ThumbnailSize::Lg] {
            let webp = encode_webp(
                img.clone(),
                None,
                Orientation::NoTransforms,
                size.max_edge(),
            )
            .unwrap();
            assert_eq!(&webp[..4], b"RIFF");
            assert_eq!(&webp[8..12], b"WEBP");
            let decoded = image::load_from_memory_with_format(&webp, ImageFormat::WebP).unwrap();
            let (exp_w, exp_h, _) = fit_dimensions(w, h, size.max_edge());
            assert_eq!((decoded.width(), decoded.height()), (exp_w, exp_h));
        }
    }

    #[test]
    fn crafted_webp_with_4gib_exif_chunk_falls_back_without_oom() {
        // Minimal valid VP8X WebP (1x1) with an EXIF chunk header claiming 0xFFFF_FFFE (~4 GiB).
        let mut webp = Vec::new();
        webp.extend_from_slice(b"RIFF");
        webp.extend_from_slice(&0xFFFF_FFF0u32.to_le_bytes()); // RIFF size
        webp.extend_from_slice(b"WEBP");
        // VP8X chunk (10 bytes): EXIF flag (bit 3 = 0x08), canvas 1x1 (stored as width-1, height-1)
        webp.extend_from_slice(b"VP8X");
        webp.extend_from_slice(&10u32.to_le_bytes());
        webp.extend_from_slice(&[0x08, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        // Minimal VP8L chunk (1x1 lossless stub) so header parsing reaches chunk scanning.
        webp.extend_from_slice(b"VP8L");
        webp.extend_from_slice(&5u32.to_le_bytes());
        webp.extend_from_slice(&[0x2f, 0x00, 0x00, 0x00, 0x00, 0x00]); // padded to even
        // EXIF chunk claiming ~4 GiB.
        webp.extend_from_slice(b"EXIF");
        webp.extend_from_slice(&0xFFFF_FFFEu32.to_le_bytes());
        webp.extend_from_slice(b"Exif\0\0");

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crafted.webp");
        std::fs::write(&path, &webp).unwrap();

        let decoded = decode_source(&path).unwrap();
        assert!(matches!(decoded, Decoded::UseOriginal(Fallback::ExifLimit)));
    }

    #[test]
    fn oversized_pixel_count_and_16bit_png_are_rejected_before_allocation() {
        let dir = tempfile::tempdir().unwrap();

        // 10,000 x 10,000 (100 MP > 36 MP), even though each axis <= 12,000.
        let hundred_mp = dir.path().join("100mp.png");
        std::fs::write(&hundred_mp, make_patched_png(10_000, 10_000, 8, 6)).unwrap();
        assert!(matches!(
            decode_source(&hundred_mp).unwrap(),
            Decoded::UseOriginal(Fallback::PixelLimit)
        ));

        // 6,000 x 6,000 16-bit RGBA (36 MP * 8 bytes = ~275 MiB > 256 MiB MAX_DECODE_ALLOC_BYTES).
        let huge_16bit = dir.path().join("36mp-rgba16.png");
        std::fs::write(&huge_16bit, make_patched_png(6_000, 6_000, 16, 6)).unwrap();
        assert!(matches!(
            decode_source(&huge_16bit).unwrap(),
            Decoded::UseOriginal(Fallback::AllocLimit)
        ));
    }

    #[test]
    fn display_p3_icc_profile_is_converted_to_srgb() {
        let p3_icc = ColorProfile::new_display_p3().encode().unwrap();
        let mut png = Vec::new();
        let mut encoder = PngEncoder::new(&mut png);
        encoder.set_icc_profile(p3_icc).unwrap();
        // A moderately saturated Display P3 red converts to a distinctly brighter/more saturated
        // sRGB red (higher R, lower G/B) rather than staying unchanged.
        let raw = [200u8, 80, 60].repeat(64);
        encoder
            .write_image(&raw, 8, 8, ColorType::Rgb8.into())
            .unwrap();

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("display-p3.png");
        std::fs::write(&path, &png).unwrap();

        let Decoded::Image {
            image,
            icc_profile,
            orientation,
        } = decode_source(&path).unwrap()
        else {
            panic!("expected Display P3 PNG to decode");
        };
        assert!(
            icc_profile.is_some(),
            "expected embedded ICC profile to be extracted from PNG"
        );
        let webp = encode_webp(image, icc_profile.as_deref(), orientation, 128).unwrap();
        let decoded = image::load_from_memory_with_format(&webp, ImageFormat::WebP)
            .unwrap()
            .to_rgb8();
        let px = decoded.get_pixel(4, 4).0;
        assert!(
            px[0] > 210 && px[1] < 80,
            "expected Display P3 -> sRGB shift through decode + encode, got {px:?}"
        );
    }

    #[tokio::test]
    async fn saturated_in_flight_queue_returns_busy_and_disconnected_waiter_skips_work() {
        let dir = tempfile::tempdir().unwrap();
        let blobs = BlobStore::open(dir.path().to_path_buf()).unwrap().unwrap();
        let digest1 = Sha256Digest::parse(&"1".repeat(64)).unwrap();
        let digest2 = Sha256Digest::parse(&"2".repeat(64)).unwrap();
        blobs.put(&digest1, b"not-an-image".to_vec()).await.unwrap();
        blobs.put(&digest2, b"not-an-image".to_vec()).await.unwrap();

        // Cache allowing 1 concurrent job and 1 in-flight entry total.
        let cache = ThumbnailCache::with_limits(1, 1);
        // Hold the only semaphore permit so queued jobs wait.
        let permit = cache.permits.clone().acquire_owned().await.unwrap();

        // Start a first job and wait until it enters `in_flight`, then drop it before the permit
        // is released (caller disconnect).
        {
            let mut fut =
                std::pin::pin!(cache.open(&blobs, &digest1, "image/png", ThumbnailSize::Sm));
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
            while cache.in_flight.lock().unwrap().is_empty() {
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "digest1 never entered in_flight"
                );
                let _ = tokio::time::timeout(std::time::Duration::from_millis(5), &mut fut).await;
            }
            // While digest1 is in_flight (len == 1 == max_in_flight), digest2 must be rejected Busy.
            let busy = cache
                .open(&blobs, &digest2, "image/png", ThumbnailSize::Sm)
                .await;
            assert!(matches!(busy, Err(ThumbnailError::Busy)));
            // Drop fut here -> receiver closes!
        }

        // Release permit: the detached task wakes, sees tx.is_closed(), skips decode/cache write,
        // and removes digest1 from in_flight.
        drop(permit);
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
        while !cache.in_flight.lock().unwrap().is_empty() {
            assert!(
                tokio::time::Instant::now() < deadline,
                "digest1 never cleared from in_flight"
            );
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        assert!(
            !orig_marker_path(&blobs, &digest1, ThumbnailSize::Sm).exists(),
            "disconnected waiter's job should have been skipped without writing cache"
        );
        // Queue is empty again, so digest2 now succeeds and caches `.orig`.
        let thumb = cache
            .open(&blobs, &digest2, "image/png", ThumbnailSize::Sm)
            .await
            .unwrap();
        assert_eq!(thumb.content_type, "image/png");
        assert!(orig_marker_path(&blobs, &digest2, ThumbnailSize::Sm).exists());
    }

    #[tokio::test]
    async fn single_flight_deduplicates_concurrent_callers_within_one_slot() {
        let dir = tempfile::tempdir().unwrap();
        let blobs = BlobStore::open(dir.path().to_path_buf()).unwrap().unwrap();
        let digest = Sha256Digest::parse(&"3".repeat(64)).unwrap();
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(&[10, 20, 30, 255], 1, 1, ColorType::Rgba8.into())
            .unwrap();
        blobs.put(&digest, png).await.unwrap();

        // With max_in_flight == 1, a broken deduplicator would refuse the second caller as Busy.
        let cache = ThumbnailCache::with_limits(1, 1);
        let permit = cache.permits.clone().acquire_owned().await.unwrap();
        let open = || cache.open(&blobs, &digest, "image/png", ThumbnailSize::Sm);
        let release = async {
            while cache
                .in_flight
                .lock()
                .unwrap()
                .values()
                .next()
                .is_none_or(|tx| tx.receiver_count() < 2)
            {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            drop(permit);
        };
        let both = async { tokio::join!(open(), open(), release) };
        let (a, b, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), both)
            .await
            .expect("both callers share one job");
        let a = a.unwrap();
        let b = b.unwrap();
        assert!(a.is_generated && b.is_generated);
        assert_eq!(a.content_type, "image/webp");
        assert_eq!(b.content_type, "image/webp");
    }

    #[tokio::test]
    async fn unreadable_thumbnail_cache_falls_back_to_original() {
        let dir = tempfile::tempdir().unwrap();
        let blobs = BlobStore::open(dir.path().to_path_buf()).unwrap().unwrap();
        let digest = Sha256Digest::parse(&"4".repeat(64)).unwrap();
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(&[10, 20, 30, 255], 1, 1, ColorType::Rgba8.into())
            .unwrap();
        blobs.put(&digest, png.clone()).await.unwrap();

        // Replace `.thumbnails` with a plain file so cache reads/writes fail with ENOTDIR/EEXIST.
        std::fs::write(dir.path().join(".thumbnails"), b"not a directory").unwrap();

        let cache = ThumbnailCache::new();
        let thumb = cache
            .open(&blobs, &digest, "image/png", ThumbnailSize::Sm)
            .await
            .unwrap();
        assert!(!thumb.is_generated);
        assert_eq!(thumb.content_type, "image/png");
        assert_eq!(thumb.size_bytes, png.len() as u64);
    }

    #[tokio::test]
    async fn static_rgb_rgba_and_animated_webp_paths_are_handled() {
        let dir = tempfile::tempdir().unwrap();
        let blobs = BlobStore::open(dir.path().to_path_buf()).unwrap().unwrap();
        let cache = ThumbnailCache::new();

        // 1. Static RGB WebP -> resized WebP thumbnail.
        let rgb_webp = encode_webp(
            DynamicImage::ImageRgb8(RgbImage::from_pixel(400, 200, image::Rgb([40, 120, 220]))),
            None,
            Orientation::NoTransforms,
            400,
        )
        .unwrap();
        let rgb_digest = Sha256Digest::parse(&"a".repeat(64)).unwrap();
        blobs.put(&rgb_digest, rgb_webp).await.unwrap();
        let mut rgb_thumb = cache
            .open(&blobs, &rgb_digest, "image/webp", ThumbnailSize::Sm)
            .await
            .unwrap();
        assert_eq!(rgb_thumb.content_type, "image/webp");
        let mut rgb_bytes = Vec::new();
        tokio::io::AsyncReadExt::read_to_end(&mut rgb_thumb.file, &mut rgb_bytes)
            .await
            .unwrap();
        let rgb_decoded =
            image::load_from_memory_with_format(&rgb_bytes, ImageFormat::WebP).unwrap();
        assert_eq!((rgb_decoded.width(), rgb_decoded.height()), (128, 64));

        // 2. Static transparent RGBA WebP -> resized WebP thumbnail preserving alpha.
        let rgba_webp = encode_webp(
            DynamicImage::ImageRgba8(RgbaImage::from_pixel(
                400,
                200,
                image::Rgba([220, 40, 40, 128]),
            )),
            None,
            Orientation::NoTransforms,
            400,
        )
        .unwrap();
        let rgba_digest = Sha256Digest::parse(&"b".repeat(64)).unwrap();
        blobs.put(&rgba_digest, rgba_webp).await.unwrap();
        let mut rgba_thumb = cache
            .open(&blobs, &rgba_digest, "image/webp", ThumbnailSize::Sm)
            .await
            .unwrap();
        assert_eq!(rgba_thumb.content_type, "image/webp");
        let mut rgba_bytes = Vec::new();
        tokio::io::AsyncReadExt::read_to_end(&mut rgba_thumb.file, &mut rgba_bytes)
            .await
            .unwrap();
        let rgba_decoded =
            image::load_from_memory_with_format(&rgba_bytes, ImageFormat::WebP).unwrap();
        assert_eq!((rgba_decoded.width(), rgba_decoded.height()), (128, 64));
        assert!(
            rgba_decoded.to_rgba8().get_pixel(64, 32)[3] < 200,
            "expected transparent alpha to be preserved"
        );

        // 3. Animated WebP (VP8X animation flag + ANIM + ANMF) -> original fallback + .orig marker.
        let frame_webp = encode_webp(
            DynamicImage::ImageRgb8(RgbImage::from_pixel(2, 2, image::Rgb([10, 20, 30]))),
            None,
            Orientation::NoTransforms,
            2,
        )
        .unwrap();
        let frame_chunk = &frame_webp[12..]; // VP8 / VP8L chunk inside the RIFF WEBP container
        let mut anmf_payload = Vec::new();
        anmf_payload.extend_from_slice(&[0, 0, 0]); // x = 0
        anmf_payload.extend_from_slice(&[0, 0, 0]); // y = 0
        anmf_payload.extend_from_slice(&[1, 0, 0]); // width - 1 = 1 (2px)
        anmf_payload.extend_from_slice(&[1, 0, 0]); // height - 1 = 1 (2px)
        anmf_payload.extend_from_slice(&[100, 0, 0]); // duration = 100ms
        anmf_payload.push(0); // flags
        anmf_payload.extend_from_slice(frame_chunk);
        let mut animated = Vec::new();
        animated.extend_from_slice(b"RIFF");
        animated.extend_from_slice(&0u32.to_le_bytes()); // patched below
        animated.extend_from_slice(b"WEBP");
        // VP8X: animation flag (0x02), canvas 2x2 (1, 1)
        animated.extend_from_slice(b"VP8X");
        animated.extend_from_slice(&10u32.to_le_bytes());
        animated.extend_from_slice(&[0x02, 0, 0, 0, 1, 0, 0, 1, 0, 0]);
        // ANIM: bgra + loop count
        animated.extend_from_slice(b"ANIM");
        animated.extend_from_slice(&6u32.to_le_bytes());
        animated.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        // ANMF
        animated.extend_from_slice(b"ANMF");
        animated.extend_from_slice(&(anmf_payload.len() as u32).to_le_bytes());
        animated.extend_from_slice(&anmf_payload);
        if anmf_payload.len() % 2 == 1 {
            animated.push(0);
        }
        let riff_size = (animated.len() - 8) as u32;
        animated[4..8].copy_from_slice(&riff_size.to_le_bytes());

        let anim_digest = Sha256Digest::parse(&"c".repeat(64)).unwrap();
        blobs.put(&anim_digest, animated.clone()).await.unwrap();
        let mut anim_thumb = cache
            .open(&blobs, &anim_digest, "image/webp", ThumbnailSize::Sm)
            .await
            .unwrap();
        assert_eq!(anim_thumb.content_type, "image/webp");
        let mut anim_bytes = Vec::new();
        tokio::io::AsyncReadExt::read_to_end(&mut anim_thumb.file, &mut anim_bytes)
            .await
            .unwrap();
        assert_eq!(anim_bytes, animated);
        assert!(orig_marker_path(&blobs, &anim_digest, ThumbnailSize::Sm).exists());
    }

    fn png_chunk(chunk_type: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(12 + data.len());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(chunk_type);
        out.extend_from_slice(data);
        let crc = crc32(&out[4..]);
        out.extend_from_slice(&crc.to_be_bytes());
        out
    }

    fn make_two_frame_apng() -> Vec<u8> {
        // Encode two 2x2 RGBA PNG frames and extract their compressed IDAT payloads.
        let encode_frame = |pixel: [u8; 4]| -> Vec<u8> {
            let mut png = Vec::new();
            let raw = [pixel; 4].concat();
            PngEncoder::new(&mut png)
                .write_image(&raw, 2, 2, ColorType::Rgba8.into())
                .unwrap();
            png
        };
        let extract_idat = |png: &[u8]| -> Vec<u8> {
            let mut pos = 8;
            while pos + 12 <= png.len() {
                let len = u32::from_be_bytes(png[pos..pos + 4].try_into().unwrap()) as usize;
                if &png[pos + 4..pos + 8] == b"IDAT" {
                    return png[pos + 8..pos + 8 + len].to_vec();
                }
                pos += 12 + len;
            }
            panic!("missing IDAT chunk");
        };

        let frame1 = encode_frame([220, 40, 40, 255]);
        let frame2_idat = extract_idat(&encode_frame([40, 40, 220, 255]));
        let frame1_idat = extract_idat(&frame1);

        let fctl = |seq: u32| -> Vec<u8> {
            let mut data = Vec::with_capacity(26);
            data.extend_from_slice(&seq.to_be_bytes());
            data.extend_from_slice(&2u32.to_be_bytes()); // width
            data.extend_from_slice(&2u32.to_be_bytes()); // height
            data.extend_from_slice(&0u32.to_be_bytes()); // x_offset
            data.extend_from_slice(&0u32.to_be_bytes()); // y_offset
            data.extend_from_slice(&100u16.to_be_bytes()); // delay_num
            data.extend_from_slice(&1000u16.to_be_bytes()); // delay_den
            data.push(0); // dispose_op
            data.push(0); // blend_op
            png_chunk(b"fcTL", &data)
        };

        let mut actl = Vec::with_capacity(8);
        actl.extend_from_slice(&2u32.to_be_bytes()); // num_frames
        actl.extend_from_slice(&0u32.to_be_bytes()); // num_plays

        let mut fdat = Vec::with_capacity(4 + frame2_idat.len());
        fdat.extend_from_slice(&2u32.to_be_bytes()); // sequence_number
        fdat.extend_from_slice(&frame2_idat);

        let mut apng = Vec::new();
        apng.extend_from_slice(&frame1[..33]); // PNG signature + IHDR chunk
        apng.extend_from_slice(&png_chunk(b"acTL", &actl));
        apng.extend_from_slice(&fctl(0));
        apng.extend_from_slice(&png_chunk(b"IDAT", &frame1_idat));
        apng.extend_from_slice(&fctl(1));
        apng.extend_from_slice(&png_chunk(b"fdAT", &fdat));
        apng.extend_from_slice(&png_chunk(b"IEND", &[]));
        apng
    }

    #[tokio::test]
    async fn animated_png_falls_back_to_original_and_writes_orig_marker() {
        let dir = tempfile::tempdir().unwrap();
        let blobs = BlobStore::open(dir.path().to_path_buf()).unwrap().unwrap();
        let apng = make_two_frame_apng();
        let digest = Sha256Digest::parse(&"d".repeat(64)).unwrap();
        blobs.put(&digest, apng.clone()).await.unwrap();

        let cache = ThumbnailCache::new();
        let mut thumb = cache
            .open(&blobs, &digest, "image/png", ThumbnailSize::Sm)
            .await
            .unwrap();
        assert!(!thumb.is_generated);
        assert_eq!(thumb.content_type, "image/png");
        let mut body = Vec::new();
        tokio::io::AsyncReadExt::read_to_end(&mut thumb.file, &mut body)
            .await
            .unwrap();
        assert_eq!(body, apng);
        assert!(orig_marker_path(&blobs, &digest, ThumbnailSize::Sm).exists());
    }

    #[tokio::test]
    async fn oversized_and_unusable_icc_profiles_fall_back_to_original() {
        let dir = tempfile::tempdir().unwrap();
        let blobs = BlobStore::open(dir.path().to_path_buf()).unwrap().unwrap();
        let cache = ThumbnailCache::new();

        // 1. Oversized ICC profile (> MAX_METADATA_BYTES) -> Fallback::IccLimit + original served.
        let mut oversized_png = Vec::new();
        let mut encoder = PngEncoder::new(&mut oversized_png);
        encoder
            .set_icc_profile(vec![0u8; MAX_METADATA_BYTES + 1])
            .unwrap();
        encoder
            .write_image(&[200, 80, 60], 1, 1, ColorType::Rgb8.into())
            .unwrap();
        let oversized_path = dir.path().join("oversized-icc.png");
        std::fs::write(&oversized_path, &oversized_png).unwrap();
        assert!(matches!(
            decode_source(&oversized_path).unwrap(),
            Decoded::UseOriginal(Fallback::IccLimit)
        ));

        let oversized_digest = Sha256Digest::parse(&"e".repeat(64)).unwrap();
        blobs
            .put(&oversized_digest, oversized_png.clone())
            .await
            .unwrap();
        let mut thumb = cache
            .open(&blobs, &oversized_digest, "image/png", ThumbnailSize::Sm)
            .await
            .unwrap();
        assert!(!thumb.is_generated);
        assert_eq!(thumb.content_type, "image/png");
        let mut body = Vec::new();
        tokio::io::AsyncReadExt::read_to_end(&mut thumb.file, &mut body)
            .await
            .unwrap();
        assert_eq!(body, oversized_png);
        assert!(orig_marker_path(&blobs, &oversized_digest, ThumbnailSize::Sm).exists());

        // 2. Unusable/corrupt ICC profile -> encode_webp fails and serves original + .orig marker.
        let mut bad_icc_png = Vec::new();
        let mut encoder = PngEncoder::new(&mut bad_icc_png);
        encoder
            .set_icc_profile(b"not-a-valid-icc-profile".to_vec())
            .unwrap();
        encoder
            .write_image(&[200, 80, 60], 1, 1, ColorType::Rgb8.into())
            .unwrap();
        let bad_digest = Sha256Digest::parse(&"f".repeat(64)).unwrap();
        blobs.put(&bad_digest, bad_icc_png.clone()).await.unwrap();
        let mut bad_thumb = cache
            .open(&blobs, &bad_digest, "image/png", ThumbnailSize::Sm)
            .await
            .unwrap();
        assert!(!bad_thumb.is_generated);
        assert_eq!(bad_thumb.content_type, "image/png");
        let mut bad_body = Vec::new();
        tokio::io::AsyncReadExt::read_to_end(&mut bad_thumb.file, &mut bad_body)
            .await
            .unwrap();
        assert_eq!(bad_body, bad_icc_png);
        assert!(orig_marker_path(&blobs, &bad_digest, ThumbnailSize::Sm).exists());
    }

    #[test]
    fn oversized_png_exif_chunk_falls_back_to_original() {
        let mut base = Vec::new();
        PngEncoder::new(&mut base)
            .write_image(&[10, 20, 30], 1, 1, ColorType::Rgb8.into())
            .unwrap();
        // Insert an eXIf chunk larger than MAX_METADATA_BYTES right after IHDR (offset 33).
        let oversized_exif = vec![0u8; MAX_METADATA_BYTES + 1];
        let mut png = Vec::with_capacity(base.len() + oversized_exif.len() + 12);
        png.extend_from_slice(&base[..33]);
        png.extend_from_slice(&png_chunk(b"eXIf", &oversized_exif));
        png.extend_from_slice(&base[33..]);

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("oversized-exif.png");
        std::fs::write(&path, &png).unwrap();

        assert!(matches!(
            decode_source(&path).unwrap(),
            Decoded::UseOriginal(Fallback::ExifLimit)
        ));
    }

    #[test]
    fn grayscale_icc_profile_is_converted_to_srgb() {
        // Linear gray (gamma 1.0): mid-gray 128 (~0.5 linear) converts to ~188 in sRGB.
        let linear_gray_icc = ColorProfile::new_gray_with_gamma(1.0).encode().unwrap();

        // 1. Opaque grayscale PNG (L8).
        let mut opaque_png = Vec::new();
        let mut encoder = PngEncoder::new(&mut opaque_png);
        encoder.set_icc_profile(linear_gray_icc.clone()).unwrap();
        encoder
            .write_image(&[128u8; 64], 8, 8, ColorType::L8.into())
            .unwrap();

        let dir = tempfile::tempdir().unwrap();
        let opaque_path = dir.path().join("linear-gray.png");
        std::fs::write(&opaque_path, &opaque_png).unwrap();
        let Decoded::Image {
            image,
            icc_profile,
            orientation,
        } = decode_source(&opaque_path).unwrap()
        else {
            panic!("expected grayscale PNG to decode");
        };
        assert!(icc_profile.is_some());
        let webp = encode_webp(image, icc_profile.as_deref(), orientation, 128).unwrap();
        let decoded = image::load_from_memory_with_format(&webp, ImageFormat::WebP)
            .unwrap()
            .to_rgb8();
        let px = decoded.get_pixel(4, 4).0;
        assert!(
            px[0] > 175 && px[1] > 175 && px[2] > 175,
            "expected linear gray -> sRGB gamma lift from 128 to ~188, got {px:?}"
        );

        // 2. Grayscale + alpha PNG (La8) preserves alpha while converting luminance.
        let mut alpha_png = Vec::new();
        let mut encoder = PngEncoder::new(&mut alpha_png);
        encoder.set_icc_profile(linear_gray_icc).unwrap();
        let raw_la = [128u8, 120].repeat(64);
        encoder
            .write_image(&raw_la, 8, 8, ColorType::La8.into())
            .unwrap();
        let alpha_path = dir.path().join("linear-gray-alpha.png");
        std::fs::write(&alpha_path, &alpha_png).unwrap();
        let Decoded::Image {
            image,
            icc_profile,
            orientation,
        } = decode_source(&alpha_path).unwrap()
        else {
            panic!("expected grayscale+alpha PNG to decode");
        };
        let webp = encode_webp(image, icc_profile.as_deref(), orientation, 128).unwrap();
        let decoded = image::load_from_memory_with_format(&webp, ImageFormat::WebP)
            .unwrap()
            .to_rgba8();
        let px = decoded.get_pixel(4, 4).0;
        assert!(
            px[0] > 175 && px[1] > 175 && px[2] > 175 && px[3] < 160,
            "expected lifted sRGB gray with preserved alpha, got {px:?}"
        );
    }

    #[tokio::test]
    async fn put_and_place_purge_cached_thumbnails_across_versions() {
        let dir = tempfile::tempdir().unwrap();
        let blobs = BlobStore::open(dir.path().to_path_buf()).unwrap().unwrap();
        let cache = ThumbnailCache::new();

        let mut valid_png = Vec::new();
        PngEncoder::new(&mut valid_png)
            .write_image(&[40, 120, 220], 1, 1, ColorType::Rgb8.into())
            .unwrap();

        // 1. `blobs.put` mends a damaged blob, clearing v1 `.orig` and older `v0` cache entries.
        let put_digest = Sha256Digest::parse(&"1".repeat(64)).unwrap();
        blobs
            .put(&put_digest, b"damaged-bytes".to_vec())
            .await
            .unwrap();
        let fallback = cache
            .open(&blobs, &put_digest, "image/png", ThumbnailSize::Sm)
            .await
            .unwrap();
        assert!(!fallback.is_generated);
        assert!(orig_marker_path(&blobs, &put_digest, ThumbnailSize::Sm).exists());

        let put_v0_dir = dir
            .path()
            .join(".thumbnails")
            .join("v0")
            .join(put_digest.as_str());
        std::fs::create_dir_all(&put_v0_dir).unwrap();
        std::fs::write(put_v0_dir.join("sm.webp"), b"stale-v0").unwrap();

        blobs.put(&put_digest, valid_png.clone()).await.unwrap();
        assert!(!orig_marker_path(&blobs, &put_digest, ThumbnailSize::Sm).exists());
        assert!(!put_v0_dir.exists());

        let mended = cache
            .open(&blobs, &put_digest, "image/png", ThumbnailSize::Sm)
            .await
            .unwrap();
        assert!(mended.is_generated);
        assert_eq!(mended.content_type, "image/webp");

        // 2. `blobs.place` mends a damaged blob, clearing v1 `.orig` and older `v0` cache entries.
        let place_digest = Sha256Digest::parse(&"2".repeat(64)).unwrap();
        blobs
            .put(&place_digest, b"damaged-bytes".to_vec())
            .await
            .unwrap();
        let fallback = cache
            .open(&blobs, &place_digest, "image/png", ThumbnailSize::Sm)
            .await
            .unwrap();
        assert!(!fallback.is_generated);
        assert!(orig_marker_path(&blobs, &place_digest, ThumbnailSize::Sm).exists());

        let place_v0_dir = dir
            .path()
            .join(".thumbnails")
            .join("v0")
            .join(place_digest.as_str());
        std::fs::create_dir_all(&place_v0_dir).unwrap();
        std::fs::write(place_v0_dir.join("sm.webp"), b"stale-v0").unwrap();

        let mut tmp = blobs.temp_file().unwrap();
        io::Write::write_all(&mut tmp, &valid_png).unwrap();
        tmp.as_file().sync_all().unwrap();
        blobs
            .place(vec![(place_digest.clone(), tmp.into_temp_path())])
            .await
            .unwrap();
        assert!(!orig_marker_path(&blobs, &place_digest, ThumbnailSize::Sm).exists());
        assert!(!place_v0_dir.exists());

        let mended = cache
            .open(&blobs, &place_digest, "image/png", ThumbnailSize::Sm)
            .await
            .unwrap();
        assert!(mended.is_generated);
        assert_eq!(mended.content_type, "image/webp");
    }

    #[tokio::test]
    async fn rgb_image_with_grayscale_icc_profile_falls_back_to_original() {
        let linear_gray_icc = ColorProfile::new_gray_with_gamma(1.0).encode().unwrap();
        let mut rgb_png = Vec::new();
        let mut encoder = PngEncoder::new(&mut rgb_png);
        encoder.set_icc_profile(linear_gray_icc).unwrap();
        let raw = [220u8, 40, 20].repeat(16);
        encoder
            .write_image(&raw, 4, 4, ColorType::Rgb8.into())
            .unwrap();

        let dir = tempfile::tempdir().unwrap();
        let blobs = BlobStore::open(dir.path().to_path_buf()).unwrap().unwrap();
        let digest = Sha256Digest::parse(&"5".repeat(64)).unwrap();
        blobs.put(&digest, rgb_png.clone()).await.unwrap();

        let cache = ThumbnailCache::new();
        let mut thumb = cache
            .open(&blobs, &digest, "image/png", ThumbnailSize::Sm)
            .await
            .unwrap();
        assert!(!thumb.is_generated);
        assert_eq!(thumb.content_type, "image/png");
        let mut body = Vec::new();
        tokio::io::AsyncReadExt::read_to_end(&mut thumb.file, &mut body)
            .await
            .unwrap();
        assert_eq!(body, rgb_png);
        assert!(orig_marker_path(&blobs, &digest, ThumbnailSize::Sm).exists());
    }

    #[test]
    fn static_webp_extracts_exif_orientation_and_icc_profile() {
        let (w, h) = (16u32, 8u32);
        let frame_webp = encode_webp(
            DynamicImage::ImageRgb8(RgbImage::from_pixel(w, h, image::Rgb([200, 80, 60]))),
            None,
            Orientation::NoTransforms,
            w,
        )
        .unwrap();
        let frame_chunk = &frame_webp[12..];
        let p3_icc = ColorProfile::new_display_p3().encode().unwrap();

        // Minimal big-endian TIFF EXIF chunk with Orientation = 6 (Rotate90 CW).
        let mut exif = Vec::new();
        exif.extend_from_slice(b"MM");
        exif.extend_from_slice(&42u16.to_be_bytes());
        exif.extend_from_slice(&8u32.to_be_bytes());
        exif.extend_from_slice(&1u16.to_be_bytes());
        exif.extend_from_slice(&0x0112u16.to_be_bytes()); // Orientation tag
        exif.extend_from_slice(&3u16.to_be_bytes()); // SHORT
        exif.extend_from_slice(&1u32.to_be_bytes()); // count = 1
        exif.extend_from_slice(&6u16.to_be_bytes()); // Rotate90
        exif.extend_from_slice(&0u16.to_be_bytes());
        exif.extend_from_slice(&0u32.to_be_bytes());

        let append_chunk = |out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]| {
            out.extend_from_slice(tag);
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(data);
            if data.len() % 2 == 1 {
                out.push(0);
            }
        };

        let mut webp = Vec::new();
        webp.extend_from_slice(b"RIFF");
        webp.extend_from_slice(&0u32.to_le_bytes()); // patched below
        webp.extend_from_slice(b"WEBP");
        // VP8X: ICCP (0x20) | EXIF (0x08), canvas (w - 1, h - 1) as 24-bit LE.
        let mut vp8x = [0u8; 10];
        vp8x[0] = 0x20 | 0x08;
        vp8x[4..7].copy_from_slice(&(w - 1).to_le_bytes()[..3]);
        vp8x[7..10].copy_from_slice(&(h - 1).to_le_bytes()[..3]);
        append_chunk(&mut webp, b"VP8X", &vp8x);
        append_chunk(&mut webp, b"ICCP", &p3_icc);
        webp.extend_from_slice(frame_chunk);
        append_chunk(&mut webp, b"EXIF", &exif);
        let riff_size = (webp.len() - 8) as u32;
        webp[4..8].copy_from_slice(&riff_size.to_le_bytes());

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("meta.webp");
        std::fs::write(&path, &webp).unwrap();

        let Decoded::Image {
            image,
            icc_profile,
            orientation,
        } = decode_source(&path).unwrap()
        else {
            panic!("expected WebP with EXIF and ICC metadata to decode");
        };
        assert_eq!(orientation, Orientation::Rotate90);
        assert_eq!(icc_profile.as_deref(), Some(p3_icc.as_slice()));

        let out = encode_webp(image, icc_profile.as_deref(), orientation, 128).unwrap();
        let decoded = image::load_from_memory_with_format(&out, ImageFormat::WebP)
            .unwrap()
            .to_rgb8();
        assert_eq!((decoded.width(), decoded.height()), (h, w));
        let px = decoded.get_pixel(4, 8).0;
        assert!(
            px[0] > 210 && px[1] < 80,
            "expected Display P3 -> sRGB shift on WebP, got {px:?}"
        );
    }

    #[tokio::test]
    async fn decoder_panic_falls_back_to_original_and_caches_marker() {
        let dir = tempfile::tempdir().unwrap();
        let blobs = BlobStore::open(dir.path().to_path_buf()).unwrap().unwrap();
        let digest = Sha256Digest::parse(&"6".repeat(64)).unwrap();
        blobs.put(&digest, b"fake-image".to_vec()).await.unwrap();

        let ready =
            original_on_panic(&blobs, &digest, ThumbnailSize::Sm, || panic!("decoder")).unwrap();
        assert!(matches!(ready, Ready::UseOriginal));
        assert!(orig_marker_path(&blobs, &digest, ThumbnailSize::Sm).exists());
    }

    #[test]
    fn transient_decode_io_errors_propagate_while_truncated_files_fall_back() {
        let transient = io::Error::new(io::ErrorKind::Interrupted, "mount dropped");
        let Err(err) = classify_image_error(image::ImageError::IoError(transient)) else {
            panic!("expected transient image I/O error to propagate");
        };
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);

        let transient_webp = io::Error::new(io::ErrorKind::PermissionDenied, "locked");
        let Err(err) = classify_webp_error(image_webp::DecodingError::IoError(transient_webp))
        else {
            panic!("expected transient webp I/O error to propagate");
        };
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);

        for kind in [
            io::ErrorKind::UnexpectedEof,
            io::ErrorKind::InvalidData,
            io::ErrorKind::Other,
        ] {
            assert!(matches!(
                classify_image_error(image::ImageError::IoError(io::Error::new(kind, "bad")))
                    .unwrap(),
                Decoded::UseOriginal(Fallback::DecodeError)
            ));
            assert!(matches!(
                classify_webp_error(image_webp::DecodingError::IoError(io::Error::new(
                    kind, "bad"
                )))
                .unwrap(),
                Decoded::UseOriginal(Fallback::DecodeError)
            ));
        }
    }
}
