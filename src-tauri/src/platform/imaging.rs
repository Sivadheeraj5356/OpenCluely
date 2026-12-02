//! Cross-platform image helpers shared by the screen-capture pipelines.
use crate::platform::traits::CapturedFrame;
use image::{ImageFormat, RgbaImage, imageops};
use sha2::{Digest, Sha256};
use std::io::Cursor;

/// Computes a fast perceptual digest over sampled image rows to drop identical live-watch frames.
pub fn frame_fingerprint(rgba: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    // Stride across 64-byte offsets for sub-millisecond change detection on 4K buffers.
    for chunk in rgba.chunks(64).step_by(4) {
        hasher.update(chunk);
    }
    hasher.finalize().into()
}

/// Compresses and caps oversized screenshots into compact JPEG bytes for multimodal LLM fallback.
pub fn encode_frame_jpeg(
    frame: &CapturedFrame,
    max_dim: u32,
    quality: u8,
) -> Result<Vec<u8>, String> {
    let img = RgbaImage::from_raw(frame.width, frame.height, frame.rgba.clone())
        .ok_or_else(|| "invalid RGBA frame buffer dimensions".to_string())?;

    let resized = if frame.width > max_dim || frame.height > max_dim {
        imageops::resize(
            &img,
            max_dim.min(frame.width),
            ((u64::from(frame.height) * u64::from(max_dim.min(frame.width)))
                / u64::from(frame.width.max(1))) as u32,
            imageops::FilterType::Triangle,
        )
    } else {
        img
    };

    let rgb = image::DynamicImage::ImageRgba8(resized).into_rgb8();
    let mut out = Cursor::new(Vec::new());
    let mut encoder =
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.clamp(50, 95));
    encoder
        .encode_image(&rgb)
        .map_err(|e| format!("failed encoding capture JPEG: {e}"))?;
    let _ = ImageFormat::Jpeg;
    Ok(out.into_inner())
}
