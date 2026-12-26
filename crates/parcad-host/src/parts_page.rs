//! "My parts", the page a chat client shows of an account's saved parts:
//! what `my_parts` answers, what the page asks for afterwards through
//! `parts_page`, which no model sees, and the picture kept of each part.
//!
//! The page is the chat viewer's own (`app/src/viewer/`), so a part opens in
//! place. docs/ARCHITECTURE.md, "My parts".

use crate::projects::{self, Entry, Part};
use serde::{Deserialize, Serialize};

/// Where `my_parts`' reply carries the listing: for the page, past the model.
pub(crate) const PARTS_META: &str = "parcad/parts";

/// Pictures one call answers with; the page asks again for the rest.
const PICTURES_AT_ONCE: usize = 12;
/// The width a picture is sent at: twice a card's, for a dense screen.
const PICTURE_WIDTH: usize = 384;
const PICTURE_QUALITY: u8 = 82;
/// The largest kept picture read. An account uploads its own, and one small on disk can unpack to gigabytes.
const MOST_PIXELS: u64 = 4_000_000;
/// The parts the reply names to the model.
const NAMED: usize = 8;

#[derive(Serialize, schemars::JsonSchema)]
pub struct MyParts {
    /// The parts the account keeps, without the examples parcad ships.
    parts: usize,
    /// The last few changed, newest first, as every project tool takes them.
    recent: Vec<String>,
    /// True when the chat drew the page.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    shown_in_chat: bool,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PageRequest {
    /// The parts to send pictures of; without it, the listing.
    #[serde(default)]
    #[schemars(skip)]
    pub pictures: Option<Vec<String>>,
}

/// The reply, and the listing for a chat that draws the page.
pub fn my_parts(draws: bool) -> Result<(MyParts, Option<serde_json::Value>), String> {
    let tree = projects::tree()?;
    let mut own = Vec::new();
    own_parts(&tree, &mut own);
    own.sort_by_key(|part| std::cmp::Reverse(part.modified));
    let reply = MyParts {
        parts: own.len(),
        recent: own.iter().take(NAMED).map(|part| part.path.clone()).collect(),
        shown_in_chat: draws,
    };
    let page = draws.then(|| serde_json::json!({ "tree": tree }));
    Ok((reply, page))
}

fn own_parts<'a>(entries: &'a [Entry], found: &mut Vec<&'a Part>) {
    for entry in entries {
        match entry {
            Entry::Folder { children, .. } => own_parts(children, found),
            Entry::Part(part) if !part.shipped => found.push(part),
            Entry::Part(_) => {}
        }
    }
}

pub fn page(request: &PageRequest) -> Result<serde_json::Value, String> {
    let Some(asked) = &request.pictures else {
        return Ok(serde_json::json!({ "tree": projects::tree()? }));
    };
    // A part without a picture, or one gone since the listing, is left out: its card keeps its initials.
    let pictures: serde_json::Map<String, serde_json::Value> = asked
        .iter()
        .take(PICTURES_AT_ONCE)
        .filter_map(|path| {
            let jpeg = smaller(&projects::preview(path).ok()?).ok()?;
            let data = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, jpeg);
            Some((path.clone(), format!("data:image/jpeg;base64,{data}").into()))
        })
        .collect();
    Ok(serde_json::json!({ "pictures": pictures }))
}

/// How `service::card` draws, raised when that changes and kept with each picture. It counts from [`FIRST_LOOK`], apart
/// from the window's `THUMBNAIL_LOOK`: a window's picture is left alone here, and a window draws its own over ours.
const LOOK: u32 = 1001;
const FIRST_LOOK: u32 = 1001;

/// Keep the picture `draw` makes of a part just built where the one its cards show is missing or of an older script.
/// Best effort: a card without one shows the part's initials.
fn keep_picture(project: &str, version: &str, draw: impl FnOnce() -> Option<Vec<u8>>) {
    let current = |drawn: &projects::Drawn| {
        let latest = drawn.look.is_none_or(|look| look < FIRST_LOOK || look == LOOK);
        latest && drawn.source.as_deref() == Some(version)
    };
    let Ok(kept) = projects::pictured(project) else { return };
    if kept.as_ref().is_some_and(current) {
        return;
    }
    if let Some(png) = draw() {
        let _ = projects::write_preview(project, &png, version, LOOK, None);
    }
}

/// [`keep_picture`] of a part opened in a chat, at `version`.
pub fn picture_opened(project: &str, version: &str, evaluated: &crate::service::Evaluated) {
    keep_picture(project, version, || crate::service::card(evaluated, PICTURE_WIDTH as u32).ok());
}

/// [`keep_picture`] of a part just saved, from the build its save was judged on. `opens` is the graph of the part as it
/// opens, which is what a card shows.
pub fn picture_saved(project: &str, opens: &parcad_core::graph::Doc) {
    let Ok(version) = projects::digest(project) else { return };
    keep_picture(project, &version, || crate::service::card_of_kept(opens, PICTURE_WIDTH as u32));
}

/// The kernel time an example's shape may take: the slowest took 41 s alone on GitHub's machine, over 60 beside three others.
const EXAMPLE_KERNEL: std::time::Duration = std::time::Duration::from_secs(240);

/// Draw every part of a folder of examples, for the server that ships it: a part of no account keeps no picture of
/// its own. A picture already there of the script as it is stays. Says each part drawn, or why it was not.
pub fn draw_examples(shipped: &std::path::Path, mut say: impl FnMut(&str, Result<(), String>)) -> Result<(), String> {
    let parts = projects::list()?;
    let next = std::sync::atomic::AtomicUsize::new(0);
    // Half the threads, as the corpus runs its cases: the kernel uses several for one shape.
    let at_once = std::thread::available_parallelism().map_or(1, |threads| (threads.get() / 2).max(1));
    let (done, drawn) = std::sync::mpsc::channel();
    std::thread::scope(|threads| {
        for _ in 0..at_once {
            let done = done.clone();
            let (parts, next) = (&parts, &next);
            threads.spawn(move || {
                while let Some(path) = parts.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let _ = done.send((path, draw_example(shipped, path)));
                }
            });
        }
        drop(done);
        for (path, result) in drawn {
            say(path, result);
        }
    });
    Ok(())
}

fn draw_example(shipped: &std::path::Path, path: &str) -> Result<(), String> {
    let version = projects::digest(path)?;
    let kept = projects::shipped_pictured(shipped, path);
    if kept.is_some_and(|kept| kept.source.as_deref() == Some(&version) && kept.look == Some(LOOK)) {
        return Ok(());
    }
    let built = crate::service::resolve_script(None, Some(path), &[], None)?.build(crate::script::BACKSTOP)?;
    let doc = crate::service::parse_graph(built.graph)?;
    let evaluated = crate::service::evaluate_shapes(&doc, EXAMPLE_KERNEL)?;
    let png = crate::service::card(&evaluated, PICTURE_WIDTH as u32)?;
    projects::write_shipped_preview(shipped, path, &png, &version, LOOK).map(|_| ())
}

/// A kept PNG at a card's size, as a JPEG over the well its card stands on.
fn smaller(png: &[u8]) -> Result<Vec<u8>, String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let (wide, high) = reader.info().size();
    if u64::from(wide) * u64::from(high) > MOST_PIXELS {
        return Err(format!("the picture is {wide} × {high} pixels, over {MOST_PIXELS} in all; save a smaller one"));
    }
    let mut pixels = vec![0; reader.output_buffer_size().ok_or("the picture is too large")?];
    let frame = reader.next_frame(&mut pixels).map_err(|e| e.to_string())?;
    let channels = frame.color_type.samples();
    let (width, height) = (frame.width as usize, frame.height as usize);
    let to_width = width.min(PICTURE_WIDTH);
    let to_height = (height * to_width / width).max(1);

    let rgb_at = |x: usize, y: usize, channel: usize| {
        let pixel = &pixels[(y * width + x) * channels..][..channels];
        let colour = u64::from(pixel[if channels < 3 { 0 } else { channel }]);
        let alpha = if channels % 2 == 0 { u64::from(pixel[channels - 1]) } else { 255 };
        colour * alpha / 255
    };
    let mut small = Vec::with_capacity(to_width * to_height * 3);
    for y in 0..to_height {
        let rows = y * height / to_height..((y + 1) * height).div_ceil(to_height);
        for x in 0..to_width {
            let columns = x * width / to_width..((x + 1) * width).div_ceil(to_width);
            let averaged = (rows.len() * columns.len()) as u64;
            for channel in 0..3 {
                let sum: u64 = rows.clone().flat_map(|y| columns.clone().map(move |x| (x, y))).map(|(x, y)| rgb_at(x, y, channel)).sum();
                small.push((sum / averaged) as u8);
            }
        }
    }

    let mut jpeg = Vec::new();
    let side = |pixels: usize| u16::try_from(pixels).map_err(|_| "the picture is too large".to_string());
    jpeg_encoder::Encoder::new(&mut jpeg, PICTURE_QUALITY)
        .encode(&small, side(to_width)?, side(to_height)?, jpeg_encoder::ColorType::Rgb)
        .map_err(|e| e.to_string())?;
    Ok(jpeg)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_of(width: u32, height: u32, colour: png::ColorType, pixel: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(colour);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&pixel.repeat((width * height) as usize)).unwrap();
        out
    }

    /// Width and height from a JPEG's frame header.
    fn size_of(jpeg: &[u8]) -> (u16, u16) {
        let at = jpeg.windows(2).position(|marker| marker == [0xff, 0xc0]).expect("a baseline frame");
        let read = |offset: usize| u16::from_be_bytes([jpeg[at + offset], jpeg[at + offset + 1]]);
        (read(7), read(5))
    }

    #[test]
    fn a_picture_is_sent_at_a_cards_size_and_never_enlarged() {
        let large = smaller(&png_of(512, 384, png::ColorType::Rgba, &[200, 30, 30, 255])).unwrap();
        assert_eq!(size_of(&large), (384, 288));
        let small = smaller(&png_of(100, 75, png::ColorType::Rgb, &[200, 30, 30])).unwrap();
        assert_eq!(size_of(&small), (100, 75));
        assert!(smaller(b"not a picture").is_err());
    }

    #[test]
    fn a_picture_that_unpacks_to_too_much_is_refused_unread() {
        let mut huge = png_of(4, 4, png::ColorType::Rgb, &[0, 0, 0]);
        // Its header rewritten to claim 50 000 pixels a side, with the checksum a decoder holds it to.
        huge[16..20].copy_from_slice(&50_000u32.to_be_bytes());
        huge[20..24].copy_from_slice(&50_000u32.to_be_bytes());
        let crc = crc_of(&huge[12..29]);
        huge[29..33].copy_from_slice(&crc.to_be_bytes());
        assert!(smaller(&huge).unwrap_err().contains("50000 × 50000"));
    }

    fn crc_of(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(!0u32, |crc, byte| {
            (0..8).fold(crc ^ u32::from(*byte), |crc, _| if crc & 1 == 1 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 })
        })
    }

    #[test]
    fn the_page_asks_for_the_listing_or_for_pictures() {
        assert!(serde_json::from_str::<PageRequest>(r#"{"pictures":["Mounts/bracket"]}"#).unwrap().pictures.is_some());
        assert!(serde_json::from_str::<PageRequest>("{}").unwrap().pictures.is_none());
    }
}
