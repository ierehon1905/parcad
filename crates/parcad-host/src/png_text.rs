//! `tEXt` entries in a PNG: how a thumbnail records the script it was drawn from.
//!
//! Inside the image rather than beside it, so the picture and its provenance
//! cannot be copied, deleted or restored apart.

use std::io::{BufRead, Seek};

/// `png` re-encoded with `entries` as `tEXt` chunks. Decoding it first is
/// also what refuses an upload that is not a PNG at all, or shows nothing.
pub fn with_text(png: &[u8], entries: &[(&str, &str)]) -> Result<Vec<u8>, String> {
    let (frame, pixels) = decoded(png)?;
    if is_clear(&frame, &pixels) {
        return Err("the preview is empty: every pixel of it is transparent. Draw the part again in a new scene".into());
    }

    let mut out = Vec::with_capacity(png.len() + 128);
    let mut encoder = png::Encoder::new(&mut out, frame.width, frame.height);
    encoder.set_color(frame.color_type);
    encoder.set_depth(frame.bit_depth);
    for (keyword, text) in entries {
        encoder.add_text_chunk(keyword.to_string(), text.to_string()).map_err(|e| e.to_string())?;
    }
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&pixels[..frame.buffer_size()]).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

fn decoded(png: &[u8]) -> Result<(png::OutputInfo, Vec<u8>), String> {
    let bad = |e: &dyn std::fmt::Display| format!("the preview is not a readable PNG: {e}");
    let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().map_err(|e| bad(&e))?;
    let mut pixels = vec![0; reader.output_buffer_size().ok_or_else(|| bad(&"too large"))?];
    let frame = reader.next_frame(&mut pixels).map_err(|e| bad(&e))?;
    Ok((frame, pixels))
}

/// What a browser hands over of a canvas whose WebGL context is gone.
fn is_clear(frame: &png::OutputInfo, pixels: &[u8]) -> bool {
    let channels = frame.color_type.samples();
    let has_alpha = matches!(frame.color_type, png::ColorType::Rgba | png::ColorType::GrayscaleAlpha);
    has_alpha && frame.bit_depth == png::BitDepth::Eight && pixels[..frame.buffer_size()].chunks_exact(channels).all(|pixel| pixel[channels - 1] == 0)
}

/// An empty picture is far under this and one of a part far over, so a listing unpacks only what may be empty.
const EMPTY_UNDER_BYTES: u64 = 4096;

/// Whether the picture in `file` shows nothing, as one kept before [`with_text`] refused those may.
pub fn is_empty_picture(file: &std::path::Path) -> bool {
    let small = std::fs::metadata(file).is_ok_and(|kept| kept.len() < EMPTY_UNDER_BYTES);
    small && std::fs::read(file).is_ok_and(|png| decoded(&png).is_ok_and(|(frame, pixels)| is_clear(&frame, &pixels)))
}

/// Every `tEXt` entry before the image data; the pixels are never read.
pub fn text(file: impl BufRead + Seek) -> Vec<(String, String)> {
    let Ok(reader) = png::Decoder::new(file).read_info() else {
        return Vec::new();
    };
    reader
        .info()
        .uncompressed_latin1_text
        .iter()
        .map(|chunk| (chunk.keyword.clone(), chunk.text.clone()))
        .collect()
}

/// A 1 × 1 PNG as a browser canvas encodes one.
#[cfg(test)]
pub(crate) fn pixel() -> Vec<u8> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==")
        .unwrap()
}

/// An empty picture at the size the window draws one, with `entries`, as the server kept it before it refused them.
#[cfg(test)]
pub(crate) fn empty(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, 512, 384);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    for (keyword, text) in entries {
        encoder.add_text_chunk(keyword.to_string(), text.to_string()).unwrap();
    }
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[0; 512 * 384 * 4]).unwrap();
    writer.finish().unwrap();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_of_nothing_is_refused_and_small_enough_to_be_looked_at() {
        let refused = with_text(&empty(&[]), &[]).unwrap_err();
        assert!(refused.contains("every pixel of it is transparent"), "{refused}");
        let kept = empty(&[("parcad:source", &"0".repeat(64)), ("parcad:framed", &"-123.456789 ".repeat(6))]);
        assert!((kept.len() as u64) < EMPTY_UNDER_BYTES / 2, "{} bytes", kept.len());
    }

    #[test]
    fn entries_written_are_the_entries_read() {
        let png = with_text(&pixel(), &[("parcad:source", "abc123"), ("parcad:look", "1")]).unwrap();
        assert_eq!(
            text(std::io::Cursor::new(&png)),
            vec![("parcad:source".into(), "abc123".into()), ("parcad:look".into(), "1".into())]
        );
    }

    #[test]
    fn a_png_without_entries_reads_as_none_and_a_non_png_is_refused() {
        assert!(text(std::io::Cursor::new(pixel())).is_empty());
        assert!(text(std::io::Cursor::new(b"not a png".to_vec())).is_empty());
        assert!(with_text(b"not a png", &[]).is_err());
    }
}
