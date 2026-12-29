mod common;

use std::fs;
use std::io::Cursor;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use common::{TEST_KEY, problem, serve};
use flate2::read::GzDecoder;
use image::codecs::gif::{GifEncoder, Repeat};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{ColorType, Delay, Frame, ImageEncoder, ImageFormat, Rgba, RgbaImage};
use prince_inventory_client::InventoryClient;
use prince_inventory_core::{
    AttachmentTarget, Item, ItemDraft, Location, LocationDraft, Page, PageRequest, ThumbnailSize,
};
use reqwest::header;

/// Builds a synthetic photo-like RGB image (smooth gradient + pattern) encoded as PNG.
fn make_rgb_png(width: u32, height: u32) -> Vec<u8> {
    let mut rgb = vec![0u8; (width * height * 3) as usize];
    for y in 0..height {
        for x in 0..width {
            let idx = ((y * width + x) * 3) as usize;
            rgb[idx] = ((x * 255) / width.max(1)) as u8;
            rgb[idx + 1] = ((y * 255) / height.max(1)) as u8;
            rgb[idx + 2] = (((x ^ y) * 3) & 0xff) as u8;
        }
    }
    let mut out = Vec::new();
    PngEncoder::new(&mut out)
        .write_image(&rgb, width, height, ColorType::Rgb8.into())
        .unwrap();
    out
}

/// Builds a synthetic RGBA PNG with transparent left half and opaque red right half.
fn make_transparent_png(width: u32, height: u32) -> Vec<u8> {
    let mut img = RgbaImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let pixel = if x < width / 2 {
                Rgba([0, 0, 0, 0])
            } else {
                Rgba([220, 40, 40, 255])
            };
            img.put_pixel(x, y, pixel);
        }
    }
    let mut out = Vec::new();
    PngEncoder::new(&mut out)
        .write_image(img.as_raw(), width, height, ColorType::Rgba8.into())
        .unwrap();
    out
}

/// Builds a JPEG with a solid red top half and solid blue bottom half, optionally injecting an
/// EXIF APP1 segment with the given TIFF orientation tag (e.g., 6 = Rotate90 CW).
fn make_jpeg_with_exif_orientation(width: u32, height: u32, orientation: Option<u16>) -> Vec<u8> {
    let mut rgb = vec![0u8; (width * height * 3) as usize];
    for y in 0..height {
        for x in 0..width {
            let idx = ((y * width + x) * 3) as usize;
            if y < height / 2 {
                rgb[idx] = 240;
                rgb[idx + 1] = 20;
                rgb[idx + 2] = 20;
            } else {
                rgb[idx] = 20;
                rgb[idx + 1] = 20;
                rgb[idx + 2] = 240;
            }
        }
    }
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 92)
        .write_image(&rgb, width, height, ColorType::Rgb8.into())
        .unwrap();

    if let Some(orient) = orientation {
        // Minimal valid big-endian TIFF EXIF APP1 segment with one IFD0 entry: Orientation (0x0112).
        let mut exif = Vec::new();
        exif.extend_from_slice(b"Exif\0\0");
        exif.extend_from_slice(b"MM"); // big-endian
        exif.extend_from_slice(&42u16.to_be_bytes());
        exif.extend_from_slice(&8u32.to_be_bytes()); // offset to IFD0
        exif.extend_from_slice(&1u16.to_be_bytes()); // 1 entry
        exif.extend_from_slice(&0x0112u16.to_be_bytes()); // Orientation tag
        exif.extend_from_slice(&3u16.to_be_bytes()); // SHORT
        exif.extend_from_slice(&1u32.to_be_bytes()); // count = 1
        exif.extend_from_slice(&orient.to_be_bytes());
        exif.extend_from_slice(&0u16.to_be_bytes()); // padding
        exif.extend_from_slice(&0u32.to_be_bytes()); // next IFD = 0

        let seg_len = (exif.len() + 2) as u16;
        let mut with_exif = Vec::with_capacity(jpeg.len() + exif.len() + 4);
        with_exif.extend_from_slice(&jpeg[..2]); // SOI (FFD8)
        with_exif.extend_from_slice(&[0xFF, 0xE1]); // APP1
        with_exif.extend_from_slice(&seg_len.to_be_bytes());
        with_exif.extend_from_slice(&exif);
        with_exif.extend_from_slice(&jpeg[2..]);
        return with_exif;
    }
    jpeg
}

/// Builds a GIF with `frame_count` frames.
fn make_gif(width: u32, height: u32, frame_count: usize) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut out);
        encoder.set_repeat(Repeat::Infinite).unwrap();
        for i in 0..frame_count {
            let mut img = RgbaImage::new(width, height);
            let v = ((i * 80) % 255) as u8;
            for p in img.pixels_mut() {
                *p = Rgba([v, 100, 200, 255]);
            }
            let frame = Frame::from_parts(img, 0, 0, Delay::from_numer_denom_ms(100, 1));
            encoder.encode_frame(frame).unwrap();
        }
    }
    out
}

/// Builds a tiny valid PNG header claiming huge dimensions (20,000 × 20,000) to test Limits.
fn make_oversized_png_header(width: u32, height: u32) -> Vec<u8> {
    // Take a valid 1x1 PNG and patch IHDR width/height + recompute IHDR CRC-32.
    let mut png = make_rgb_png(1, 1);
    // PNG signature is 8 bytes, IHDR length is 4 bytes, "IHDR" is 4 bytes -> data starts at 16.
    png[16..20].copy_from_slice(&width.to_be_bytes());
    png[20..24].copy_from_slice(&height.to_be_bytes());
    let crc = crc32(&png[12..29]);
    png[29..33].copy_from_slice(&crc.to_be_bytes());
    png
}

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

#[tokio::test]
async fn primary_image_id_tracks_first_inline_image_on_items_and_locations() {
    let (base, service, _dir) = serve().await;
    let item = service
        .create_item(&ItemDraft::new("cordless drill"))
        .await
        .unwrap();
    let loc = service
        .create_location(&LocationDraft::new("workbench"))
        .await
        .unwrap();
    assert_eq!(item.primary_image_id, None);
    assert_eq!(loc.primary_image_id, None);

    // Non-image attachments do not set primary_image_id.
    service
        .attach(
            AttachmentTarget::Item(item.id),
            "manual.pdf",
            "application/pdf",
            b"%PDF-1.4".to_vec(),
        )
        .await
        .unwrap();
    service
        .attach(
            AttachmentTarget::Item(item.id),
            "icon.svg",
            "image/svg+xml",
            b"<svg/>".to_vec(),
        )
        .await
        .unwrap();
    service
        .attach(
            AttachmentTarget::Item(item.id),
            "fake.html",
            "text/html; image/png",
            b"<html/>".to_vec(),
        )
        .await
        .unwrap();
    assert_eq!(
        service.get_item(item.id).await.unwrap().primary_image_id,
        None
    );

    // First inline image (including uppercase + parameter) becomes primary_image_id.
    let img1 = service
        .attach(
            AttachmentTarget::Item(item.id),
            "photo1.png",
            "IMAGE/PNG ; quality=90",
            make_rgb_png(32, 32),
        )
        .await
        .unwrap();
    let img2 = service
        .attach(
            AttachmentTarget::Item(item.id),
            "photo2.jpg",
            "image/jpeg",
            make_jpeg_with_exif_orientation(32, 32, None),
        )
        .await
        .unwrap();
    let loc_img = service
        .attach(
            AttachmentTarget::Location(loc.id),
            "bench.png",
            "image/png",
            make_rgb_png(32, 32),
        )
        .await
        .unwrap();

    // Check get, list, and search all return primary_image_id consistently.
    let http = common::http();
    let fetched_item: Item = http
        .get(format!("{base}/items/{}", item.id.0))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(fetched_item.primary_image_id, Some(img1.id));

    let listed_items: Page<Item> = http
        .get(format!("{base}/items"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(listed_items.items[0].primary_image_id, Some(img1.id));

    let searched_items: Page<Item> = http
        .get(format!("{base}/search?q=drill"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(searched_items.items[0].primary_image_id, Some(img1.id));

    let fetched_loc: Location = http
        .get(format!("{base}/locations/{}", loc.id.0))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(fetched_loc.primary_image_id, Some(loc_img.id));

    let listed_locs: Page<Location> = http
        .get(format!("{base}/locations"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(listed_locs.items[0].primary_image_id, Some(loc_img.id));

    // Deleting the first image advances primary_image_id to the second image.
    service.delete_attachment(img1.id).await.unwrap();
    assert_eq!(
        service.get_item(item.id).await.unwrap().primary_image_id,
        Some(img2.id)
    );
    // Deleting the second image clears primary_image_id to None.
    service.delete_attachment(img2.id).await.unwrap();
    assert_eq!(
        service.get_item(item.id).await.unwrap().primary_image_id,
        None
    );
}

#[tokio::test]
async fn thumbnail_sizes_resize_preserve_aspect_and_cache_on_disk() {
    let (base, service, dir) = serve().await;
    let item = service
        .create_item(&ItemDraft::new("camera"))
        .await
        .unwrap();
    let png = make_rgb_png(1600, 1000);
    let att = service
        .attach(
            AttachmentTarget::Item(item.id),
            "photo.png",
            "image/png",
            png.clone(),
        )
        .await
        .unwrap();
    let http = common::http();

    for (query, size_name, exp_w, exp_h) in [
        ("?size=sm", "sm", 128, 80),
        ("", "md", 480, 300),
        ("?size=md", "md", 480, 300),
        ("?size=lg", "lg", 1200, 750),
    ] {
        let url = format!("{base}/attachments/{}/thumbnail{query}", att.id.0);
        let resp = http.get(&url).send().await.unwrap();
        assert_eq!(resp.status(), 200, "{query}");
        assert_eq!(resp.headers()[header::CONTENT_TYPE], "image/webp");
        assert_eq!(resp.headers()[header::CONTENT_DISPOSITION], "inline");
        assert_eq!(resp.headers()[header::CACHE_CONTROL], "private, no-cache");
        assert_eq!(resp.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        let expected_etag = format!("\"v1-{}-{size_name}\"", att.sha256.as_str());
        assert_eq!(resp.headers()[header::ETAG], expected_etag.as_str());

        let bytes = resp.bytes().await.unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WEBP");
        let decoded = image::load_from_memory_with_format(&bytes, ImageFormat::WebP).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (exp_w, exp_h));
        assert!(
            bytes.len() < png.len(),
            "expected webp ({}) < png ({})",
            bytes.len(),
            png.len()
        );

        let cached_path = dir
            .path()
            .join("attachments")
            .join(".thumbnails")
            .join("v1")
            .join(att.sha256.as_str())
            .join(format!("{size_name}.webp"));
        assert!(cached_path.exists(), "missing cache file {cached_path:?}");
        #[cfg(unix)]
        {
            let file_mode = fs::metadata(&cached_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(file_mode, 0o600);
            let dir_mode = fs::metadata(cached_path.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(dir_mode, 0o700);
        }
    }

    // Verify crates/client helper works too.
    let client = InventoryClient::new(
        base.strip_suffix("/api/v1").unwrap(),
        Some(TEST_KEY.to_owned()),
    )
    .unwrap();
    let (client_bytes, content_type) = client
        .thumbnail(att.id, ThumbnailSize::Sm, 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(content_type, "image/webp");
    assert_eq!(&client_bytes[8..12], b"WEBP");
}

#[tokio::test]
async fn thumbnail_applies_exif_orientation_and_strips_exif_metadata() {
    let (base, service, _dir) = serve().await;
    let item = service.create_item(&ItemDraft::new("phone")).await.unwrap();
    // 600x400 landscape raw pixels (top half red, bottom half blue) tagged Rotate90 CW (6).
    // After applying Rotate90 CW, dimensions become 400x600 and the original top half (red) moves
    // to the right half, while the original bottom half (blue) moves to the left half!
    let jpeg = make_jpeg_with_exif_orientation(600, 400, Some(6));
    let att = service
        .attach(
            AttachmentTarget::Item(item.id),
            "portrait.jpg",
            "image/jpeg",
            jpeg,
        )
        .await
        .unwrap();

    let url = format!("{base}/attachments/{}/thumbnail?size=md", att.id.0);
    let resp = common::http().get(url).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.headers()[header::CONTENT_TYPE], "image/webp");
    let bytes = resp.bytes().await.unwrap();

    // EXIF chunk must not be present in the WebP output.
    assert!(!bytes.windows(4).any(|w| w == b"EXIF"));
    let decoded = image::load_from_memory_with_format(&bytes, ImageFormat::WebP)
        .unwrap()
        .to_rgb8();
    assert_eq!((decoded.width(), decoded.height()), (320, 480));
    let left = decoded.get_pixel(40, 240);
    let right = decoded.get_pixel(280, 240);
    assert!(
        left[2] > 180 && left[0] < 80,
        "expected blue left: {left:?}"
    );
    assert!(
        right[0] > 180 && right[2] < 80,
        "expected red right: {right:?}"
    );
}

#[tokio::test]
async fn thumbnail_preserves_alpha_and_never_upscales_small_images() {
    let (base, service, _dir) = serve().await;
    let item = service.create_item(&ItemDraft::new("badge")).await.unwrap();
    let rgba_png = make_transparent_png(600, 300);
    let att = service
        .attach(
            AttachmentTarget::Item(item.id),
            "logo.png",
            "image/png",
            rgba_png,
        )
        .await
        .unwrap();

    // Large transparent PNG resized to sm (128x64) keeps transparent left half & opaque right half.
    let url = format!("{base}/attachments/{}/thumbnail?size=sm", att.id.0);
    let resp = common::http().get(url).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.headers()[header::CONTENT_TYPE], "image/webp");
    let bytes = resp.bytes().await.unwrap();
    let decoded = image::load_from_memory_with_format(&bytes, ImageFormat::WebP)
        .unwrap()
        .to_rgba8();
    assert_eq!((decoded.width(), decoded.height()), (128, 64));
    assert!(decoded.get_pixel(16, 32)[3] < 10, "left half transparent");
    assert!(decoded.get_pixel(110, 32)[3] > 245, "right half opaque");

    // Small 40x30 PNG requested at lg (1200) must NOT be upscaled, and still returns clean WebP.
    let tiny_png = make_rgb_png(40, 30);
    let tiny = service
        .attach(
            AttachmentTarget::Item(item.id),
            "tiny.png",
            "image/png",
            tiny_png,
        )
        .await
        .unwrap();
    let resp = common::http()
        .get(format!(
            "{base}/attachments/{}/thumbnail?size=lg",
            tiny.id.0
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.headers()[header::CONTENT_TYPE], "image/webp");
    let body = resp.bytes().await.unwrap();
    let decoded = image::load_from_memory_with_format(&body, ImageFormat::WebP).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (40, 30));
}

#[tokio::test]
async fn thumbnail_strips_metadata_even_on_tiny_images_without_upscaling() {
    let (base, service, _dir) = serve().await;
    let item = service.create_item(&ItemDraft::new("dot")).await.unwrap();
    // Inject a PNG tEXt metadata chunk before IEND to verify generated WebP strips it.
    let mut png = make_transparent_png(4, 4);
    let iend_pos = png.len() - 12;
    let text_data = b"Comment\0gps-secret-coordinates";
    let mut text_chunk = Vec::new();
    text_chunk.extend_from_slice(&(text_data.len() as u32).to_be_bytes());
    text_chunk.extend_from_slice(b"tEXt");
    text_chunk.extend_from_slice(text_data);
    let crc = crc32(&text_chunk[4..]);
    text_chunk.extend_from_slice(&crc.to_be_bytes());
    png.splice(iend_pos..iend_pos, text_chunk);
    assert!(png.windows(10).any(|w| w == b"gps-secret"));

    let att = service
        .attach(AttachmentTarget::Item(item.id), "dot.png", "image/png", png)
        .await
        .unwrap();

    let url = format!("{base}/attachments/{}/thumbnail?size=sm", att.id.0);
    let resp = common::http().get(&url).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.headers()[header::CONTENT_TYPE], "image/webp");
    let body = resp.bytes().await.unwrap();
    assert!(!body.windows(10).any(|w| w == b"gps-secret"));
    let decoded = image::load_from_memory_with_format(&body, ImageFormat::WebP).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (4, 4));
}

#[tokio::test]
async fn thumbnail_graceful_fallbacks_for_avif_animated_gif_corrupt_and_oversized() {
    let (base, service, dir) = serve().await;
    let item = service.create_item(&ItemDraft::new("misc")).await.unwrap();
    let http = common::http();

    let cases: [(&str, &str, Vec<u8>, &str, bool); 4] = [
        (
            "photo.avif",
            "image/avif",
            b"fake-avif-bytes".to_vec(),
            "image/avif",
            false,
        ),
        (
            "anim.gif",
            "image/gif",
            make_gif(200, 200, 2),
            "image/gif",
            true,
        ),
        (
            "broken.png",
            "image/png",
            b"not-a-real-png".to_vec(),
            "image/png",
            true,
        ),
        (
            "bomb.png",
            "image/png",
            make_oversized_png_header(20_000, 20_000),
            "image/png",
            true,
        ),
    ];

    for (name, mime, bytes, expected_ct, expects_marker) in cases {
        let att = service
            .attach(AttachmentTarget::Item(item.id), name, mime, bytes.clone())
            .await
            .unwrap();
        let url = format!("{base}/attachments/{}/thumbnail?size=sm", att.id.0);
        for _ in 0..2 {
            let resp = http.get(&url).send().await.unwrap();
            assert_eq!(resp.status(), 200, "{name}");
            assert_eq!(resp.headers()[header::CONTENT_TYPE], expected_ct, "{name}");
            assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store", "{name}");
            assert!(
                resp.headers().get(header::ETAG).is_none(),
                "fallback response should not emit an ETag for {name}"
            );
            assert_eq!(
                resp.bytes().await.unwrap().as_ref(),
                bytes.as_slice(),
                "{name}"
            );
        }
        let marker = dir
            .path()
            .join("attachments")
            .join(".thumbnails")
            .join("v1")
            .join(att.sha256.as_str())
            .join("sm.orig");
        assert_eq!(marker.exists(), expects_marker, "{name}");
    }

    // A static 1-frame GIF DOES get converted to WebP and emits an ETag!
    let static_gif = make_gif(300, 300, 1);
    let att = service
        .attach(
            AttachmentTarget::Item(item.id),
            "still.gif",
            "image/gif",
            static_gif,
        )
        .await
        .unwrap();
    let resp = http
        .get(format!("{base}/attachments/{}/thumbnail?size=sm", att.id.0))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.headers()[header::CONTENT_TYPE], "image/webp");
    assert_eq!(resp.headers()[header::CACHE_CONTROL], "private, no-cache");
    assert!(resp.headers().get(header::ETAG).is_some());
    let decoded =
        image::load_from_memory_with_format(&resp.bytes().await.unwrap(), ImageFormat::WebP)
            .unwrap();
    assert_eq!((decoded.width(), decoded.height()), (128, 128));
}

#[tokio::test]
async fn thumbnail_validates_inputs_auth_etag_and_keeps_no_store_elsewhere() {
    let (base, service, _dir) = serve().await;
    let item = service
        .create_item(&ItemDraft::new("router"))
        .await
        .unwrap();
    let pdf = service
        .attach(
            AttachmentTarget::Item(item.id),
            "manual.pdf",
            "application/pdf",
            b"%PDF-1.4".to_vec(),
        )
        .await
        .unwrap();
    let png = service
        .attach(
            AttachmentTarget::Item(item.id),
            "front.png",
            "image/png",
            make_rgb_png(300, 200),
        )
        .await
        .unwrap();
    let http = common::http();

    // Non-image -> 422 not_an_image with Cache-Control: no-store.
    let resp = http
        .get(format!("{base}/attachments/{}/thumbnail", pdf.id.0))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store");
    problem(resp, 422, "not_an_image").await;

    // Missing attachment -> 404 not_found with Cache-Control: no-store.
    let resp = http
        .get(format!("{base}/attachments/999/thumbnail"))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store");
    problem(resp, 404, "not_found").await;

    // Invalid size or unknown parameter -> 400 invalid_request.
    for bad in ["?size=xl", "?size=256", "?size=", "?size=sm&width=100"] {
        let resp = http
            .get(format!("{base}/attachments/{}/thumbnail{bad}", png.id.0))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store", "{bad}");
        problem(resp, 400, "invalid_request").await;
    }

    // Unauthenticated request (even with If-None-Match: *) -> 401 unauthenticated.
    let unauth = reqwest::Client::new()
        .get(format!("{base}/attachments/{}/thumbnail", png.id.0))
        .header(header::IF_NONE_MATCH, "*")
        .send()
        .await
        .unwrap();
    assert_eq!(unauth.headers()[header::CACHE_CONTROL], "no-store");
    problem(unauth, 401, "unauthenticated").await;

    // First authenticated request -> 200 with ETag & private, no-cache.
    let thumb_url = format!("{base}/attachments/{}/thumbnail?size=sm", png.id.0);
    let first = http.get(&thumb_url).send().await.unwrap();
    assert_eq!(first.status(), 200);
    let etag = first.headers()[header::ETAG].to_str().unwrap().to_owned();
    assert_eq!(etag, format!("\"v1-{}-sm\"", png.sha256.as_str()));

    // Conditional revalidation: strong ETag, weak ETag, list, and `*` -> 304 Not Modified.
    for inm in [
        etag.clone(),
        format!("W/{etag}"),
        format!("\"other\", {etag}"),
        "*".to_owned(),
    ] {
        let resp = http
            .get(&thumb_url)
            .header(header::IF_NONE_MATCH, &inm)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 304, "{inm}");
        assert_eq!(resp.headers()[header::CACHE_CONTROL], "private, no-cache");
        assert_eq!(resp.headers()[header::ETAG], etag.as_str());
        assert_eq!(resp.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert!(resp.bytes().await.unwrap().is_empty());
    }

    // Non-matching ETag -> 200 OK.
    let mismatch = http
        .get(&thumb_url)
        .header(header::IF_NONE_MATCH, "\"different-sm\"")
        .send()
        .await
        .unwrap();
    assert_eq!(mismatch.status(), 200);

    // Other API routes STILL carry Cache-Control: no-store!
    for other in [
        format!("{base}/items"),
        format!("{base}/items/{}", item.id.0),
        format!("{base}/attachments/{}/content", png.id.0),
        format!("{base}/health"),
    ] {
        let resp = http.get(&other).send().await.unwrap();
        assert_eq!(resp.status(), 200, "{other}");
        assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store", "{other}");
    }
}

#[tokio::test]
async fn thumbnail_single_flight_cleanup_and_excluded_from_export() {
    let (base, service, dir) = serve().await;
    let item = service.create_item(&ItemDraft::new("saw")).await.unwrap();
    let png = make_rgb_png(800, 600);
    let att1 = service
        .attach(
            AttachmentTarget::Item(item.id),
            "copy1.png",
            "image/png",
            png.clone(),
        )
        .await
        .unwrap();
    // Second attachment with identical content shares the same sha256 blob.
    let att2 = service
        .attach(
            AttachmentTarget::Item(item.id),
            "copy2.png",
            "image/png",
            png.clone(),
        )
        .await
        .unwrap();
    assert_eq!(att1.sha256, att2.sha256);

    // Concurrent requests all receive identical WebP bytes (single-flight deduplication itself is
    // proved in `thumbnails::tests::single_flight_deduplicates_concurrent_callers_within_one_slot`).
    let url = format!("{base}/attachments/{}/thumbnail?size=sm", att1.id.0);
    let tasks: Vec<_> = (0..12)
        .map(|_| {
            let url = url.clone();
            tokio::spawn(async move {
                let resp = common::http().get(&url).send().await.unwrap();
                assert_eq!(resp.status(), 200);
                assert_eq!(resp.headers()[header::CONTENT_TYPE], "image/webp");
                resp.bytes().await.unwrap().to_vec()
            })
        })
        .collect();
    let mut outputs = Vec::new();
    for task in tasks {
        outputs.push(task.await.unwrap());
    }
    for out in &outputs[1..] {
        assert_eq!(out, &outputs[0]);
    }

    let thumb_dir = dir
        .path()
        .join("attachments")
        .join(".thumbnails")
        .join("v1")
        .join(att1.sha256.as_str());
    assert!(thumb_dir.join("sm.webp").exists());

    // Archive export excludes .thumbnails/ completely.
    let mut archive = Vec::new();
    tokio::io::AsyncReadExt::read_to_end(
        &mut service.export_archive().await.unwrap(),
        &mut archive,
    )
    .await
    .unwrap();
    let mut tar = tar::Archive::new(GzDecoder::new(Cursor::new(archive)));
    for entry in tar.entries().unwrap() {
        let name = entry
            .unwrap()
            .path()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(
            !name.contains(".thumbnails") && !name.ends_with(".webp"),
            "unexpected archive entry: {name}"
        );
    }

    // Leftover temp file in .thumbnails/ is cleaned by startup sweep without removing cached .webp.
    let stray_tmp = thumb_dir.join(".thumb-stray.tmp");
    fs::write(&stray_tmp, b"partial").unwrap();
    service.sweep_attachments().await.unwrap();
    assert!(!stray_tmp.exists());
    assert!(thumb_dir.join("sm.webp").exists());

    // Deleting only att1 keeps the shared blob and its thumbnail directory.
    service.delete_attachment(att1.id).await.unwrap();
    assert!(thumb_dir.join("sm.webp").exists());

    // Deleting att2 unlinks the last reference and cleans up .thumbnails/<sha256>/.
    service.delete_attachment(att2.id).await.unwrap();
    assert!(!thumb_dir.exists());
    assert_eq!(
        service
            .list_attachments(AttachmentTarget::Item(item.id), PageRequest::default())
            .await
            .unwrap()
            .total,
        0
    );
}

#[tokio::test]
async fn primary_image_id_matches_every_inline_image_mime_type() {
    let (service, _dir) = common::service().await;
    for mime in prince_inventory_core::INLINE_IMAGE_MIME_TYPES {
        let item = service.create_item(&ItemDraft::new(mime)).await.unwrap();
        let img = service
            .attach(AttachmentTarget::Item(item.id), "a", mime, b"x".to_vec())
            .await
            .unwrap();
        let fetched = service.get_item(item.id).await.unwrap();
        assert_eq!(fetched.primary_image_id, Some(img.id), "item {mime}");

        let loc = service
            .create_location(&LocationDraft::new(mime))
            .await
            .unwrap();
        let loc_img = service
            .attach(AttachmentTarget::Location(loc.id), "a", mime, b"x".to_vec())
            .await
            .unwrap();
        let fetched_loc = service.get_location(loc.id).await.unwrap();
        assert_eq!(
            fetched_loc.primary_image_id,
            Some(loc_img.id),
            "location {mime}"
        );
    }
}

#[tokio::test]
async fn thumbnail_missing_blob_returns_500_without_caching_orig_marker() {
    let (base, service, dir) = serve().await;
    let item = service
        .create_item(&ItemDraft::new("Missing"))
        .await
        .unwrap();
    let att = service
        .attach(
            AttachmentTarget::Item(item.id),
            "photo.png",
            "image/png",
            make_rgb_png(32, 32),
        )
        .await
        .unwrap();

    let blobs = dir.path().join("attachments");
    fs::remove_file(blobs.join(att.sha256.as_str())).unwrap();

    let resp = common::http()
        .get(format!("{base}/attachments/{}/thumbnail?size=sm", att.id.0))
        .send()
        .await
        .unwrap();
    problem(resp, 500, "internal").await;
    assert!(
        !blobs
            .join(".thumbnails/v1")
            .join(att.sha256.as_str())
            .exists(),
        "missing blob must not leave a cached fallback marker behind"
    );
}
