//! "My parts", the page a chat client shows of an account's saved parts:
//! what `my_parts` answers, what the page asks for afterwards through
//! `parts_page`, which no model sees, and the picture kept of each part.
//!
//! The page is the chat viewer's own (`app/src/viewer/`), so a part opens in
//! place. docs/ARCHITECTURE.md, "My parts".

use crate::projects::{self, Entry, Part};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};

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
    // Left out of the schema: `tools/list` is one answer for everybody, and only a guest is told this.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    not_signed_in: Option<&'static str>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PageRequest {
    // The parts to send pictures of; without it, the listing.
    #[serde(default)]
    pub pictures: Option<Vec<String>>,
    // The person's languages, best first: the reply is the page's words in the first there is (`words.rs`).
    #[serde(default)]
    pub words: Option<Vec<String>>,
    // A saved part: the reply is its public link, for the page's Share button. Beside `list` or `pictures` it is the
    // part the chat has open, by which a guest is found (`guests::naming`).
    #[serde(default)]
    pub link: Option<String>,
    // The reply is the listing, as it is with no argument at all.
    #[serde(default)]
    pub list: bool,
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
        not_signed_in: crate::guests::told("my_parts"),
    };
    let page = draws.then(|| listing(tree));
    Ok((reply, page))
}

/// The list as the page takes it. A guest reads their part's name without the key it is kept under.
fn listing(mut tree: Vec<Entry>) -> serde_json::Value {
    if !crate::guests::served() {
        return serde_json::json!({ "tree": tree });
    }
    without_keys(&mut tree);
    serde_json::json!({ "tree": tree, "guest": true })
}

fn without_keys(entries: &mut [Entry]) {
    for entry in entries {
        match entry {
            Entry::Folder { children, .. } => without_keys(children),
            Entry::Part(part) if !part.shipped => part.title = crate::guests::title_without_key(&part.path, &part.title),
            Entry::Part(_) => {}
        }
    }
}

/// What the page's Share button goes by: whether the part can be shared, the link it has, and whether the person
/// has signed in. An example, or a server with no public links, has nothing to share: the page then draws no button.
/// Never a null: a chat that drops one on the way back would make every `WatchRequest::known` look out of date.
pub fn sharing(project: &str) -> serde_json::Value {
    // A guest is told what signing in would give, and their own part is what there is to share.
    if crate::guests::served() {
        return serde_json::json!({ "shares": crate::shared::offered() && !projects::ships(project), "guest": true });
    }
    match crate::shared::link(project) {
        Ok(Some(link)) => serde_json::json!({ "shares": true, "link": link }),
        Ok(None) => serde_json::json!({ "shares": true }),
        Err(_) => serde_json::json!({ "shares": false }),
    }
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
    if let Some(languages) = &request.words {
        return Ok(crate::words::first_of(languages));
    }
    let Some(asked) = &request.pictures else {
        return Ok(match &request.link {
            Some(project) if !request.list => sharing(project),
            _ => listing(projects::tree()?),
        });
    };
    // A part without a picture, or one gone since the listing, is left out: its card keeps its initials.
    let pictures: serde_json::Map<String, serde_json::Value> = asked
        .iter()
        .take(PICTURES_AT_ONCE)
        .filter_map(|path| Some((path.clone(), sent(&projects::preview(path).ok()?).ok()?.into())))
        .collect();
    Ok(serde_json::json!({ "pictures": pictures }))
}

/// A kept picture as the page takes it.
fn sent(png: &[u8]) -> Result<String, String> {
    let data = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, smaller(png)?);
    Ok(format!("data:image/jpeg;base64,{data}"))
}

/// A page's reply, which no model reads.
pub fn for_the_page(reply: serde_json::Value) -> rmcp::model::CallToolResult {
    let mut result = rmcp::model::CallToolResult::success(vec![rmcp::model::ContentBlock::text("For the page.")]);
    result.structured_content = Some(reply);
    result
}

/// The kernel time a picture may take in a call for several, so that one slow part does not hold up the rest.
const QUICK_KERNEL: Duration = Duration::from_secs(2);
/// And in a call for it alone. A part over this gets its picture once it is opened, which is given more.
const ALONE_KERNEL: Duration = Duration::from_secs(10);
/// No picture is begun this long into a call, so that those drawn arrive while the rest are asked for again.
const DRAWING_SLICE: Duration = Duration::from_secs(2);

/// What [`draw`] made. A part named nowhere in it was not reached: the page asks for it again.
#[derive(Default, Serialize)]
pub struct Drawing {
    pictures: serde_json::Map<String, serde_json::Value>,
    /// Parts that take longer than each of several may: the page asks for each alone, after the others.
    slow: Vec<String>,
    /// Parts there is no picture to be had of: they do not build, or take longer than a picture may.
    undrawable: Vec<String>,
    /// True when the account's build time is half spent, and the rest is kept for what the person builds.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    enough: bool,
}

/// Draw the parts that have no picture as they now are, in the order asked: a page names the cards on its screen from the top.
/// It is no use of a part, whose expiry stays where it was, and the build is kept, so a part drawn opens at once.
pub fn draw(asked: &[String]) -> Drawing {
    let began = Instant::now();
    let kernel = if asked.len() == 1 { ALONE_KERNEL } else { QUICK_KERNEL };
    let mut drawing = Drawing::default();
    crate::storage::unused(|| {
        for path in asked.iter().take(PICTURES_AT_ONCE) {
            if began.elapsed() > DRAWING_SLICE {
                break;
            }
            if !half_left() {
                drawing.enough = true;
                break;
            }
            match drawn_now(path, kernel) {
                Ok(picture) => drop(drawing.pictures.insert(path.clone(), picture.into())),
                Err(NoPicture::Yet) => drawing.slow.push(path.clone()),
                Err(NoPicture::AtAll) => drawing.undrawable.push(path.clone()),
            }
        }
    });
    drawing
}

/// Whether the page has half its day's build time left: pictures leave the rest for a part to be opened.
fn half_left() -> bool {
    let tenant = crate::tenant::current();
    let spent = tenant.account.spent(&tenant.root).page_seconds_today;
    tenant.limits.page_seconds_per_day.is_none_or(|most| spent * 2 < most)
}

/// Versions of parts that gave no picture, so that a list opened again does not build them again. For as long as the server runs.
static UNDRAWABLE: Mutex<Option<HashSet<String>>> = Mutex::new(None);
const UNDRAWABLE_KEPT: usize = 10_000;

enum NoPicture {
    /// It ran out of the time one of several gets.
    Yet,
    AtAll,
}

/// Whether a part with no picture after `took` ran out of the time one of several gets, which says nothing against it.
fn hurried(kernel: Duration, took: Duration) -> bool {
    kernel < ALONE_KERNEL && took >= kernel
}

fn drawn_now(path: &str, kernel: Duration) -> Result<String, NoPicture> {
    let as_sent = |png: &[u8]| sent(png).map_err(|_| NoPicture::AtAll);
    let version = projects::digest(path).map_err(|_| NoPicture::AtAll)?;
    let kept = projects::pictured(path).map_err(|_| NoPicture::AtAll)?;
    if kept.is_some_and(|kept| is_current(&kept, &version)) {
        return as_sent(&projects::preview(path).map_err(|_| NoPicture::AtAll)?);
    }
    let this = crate::tenant::key(&format!("{path}@{version}"));
    let known = || UNDRAWABLE.lock().unwrap_or_else(|e| e.into_inner());
    if known().as_ref().is_some_and(|known| known.contains(&this)) {
        return Err(NoPicture::AtAll);
    }
    let began = Instant::now();
    let Ok(png) = picture_of(path, kernel) else {
        if hurried(kernel, began.elapsed()) {
            return Err(NoPicture::Yet);
        }
        // A limit of the account's says nothing of the part.
        if crate::limits::current().is_none_or(|call| call.limited().is_none()) {
            let mut known = known();
            let known = known.get_or_insert_default();
            if known.len() >= UNDRAWABLE_KEPT {
                known.clear();
            }
            known.insert(this);
        }
        return Err(NoPicture::AtAll);
    };
    let _ = projects::write_preview(path, &png, &version, LOOK, None);
    as_sent(&png)
}

fn picture_of(path: &str, kernel: Duration) -> Result<Vec<u8>, String> {
    let budget = crate::service::budget(Some(kernel.as_secs_f64()));
    let built = crate::service::resolve_script(None, Some(path), &[], None)?.build(budget.script)?;
    let doc = crate::service::parse_graph(built.graph)?;
    let evaluated = crate::service::evaluate_to_view(&doc, budget.kernel)?;
    crate::service::card(&evaluated, PICTURE_WIDTH as u32)
}

/// How `service::card` draws, raised when that changes and kept with each picture. It counts from [`FIRST_LOOK`], apart
/// from the window's `THUMBNAIL_LOOK`: a window's picture is left alone here, and a window draws its own over ours.
const LOOK: u32 = 1001;
const FIRST_LOOK: u32 = 1001;

/// Whether a kept picture is of the part at `version`, and drawn as pictures now are.
fn is_current(kept: &projects::Drawn, version: &str) -> bool {
    let latest = kept.look.is_none_or(|look| look < FIRST_LOOK || look == LOOK);
    latest && kept.source.as_deref() == Some(version)
}

/// Keep the picture `draw` makes of a part just built where the one its cards show is missing or of an older script.
/// Best effort: a card without one shows the part's initials.
fn keep_picture(project: &str, version: &str, draw: impl FnOnce() -> Option<Vec<u8>>) {
    let Ok(kept) = projects::pictured(project) else { return };
    if kept.is_some_and(|kept| is_current(&kept, version)) {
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

    jpeg(&small, [to_width, to_height], PICTURE_QUALITY)
}

/// `rgb`, eight bits a colour, as a JPEG.
pub(crate) fn jpeg(rgb: &[u8], [width, height]: [usize; 2], quality: u8) -> Result<Vec<u8>, String> {
    let mut jpeg = Vec::new();
    let side = |pixels: usize| u16::try_from(pixels).map_err(|_| "the picture is too large".to_string());
    jpeg_encoder::Encoder::new(&mut jpeg, quality)
        .encode(rgb, side(width)?, side(height)?, jpeg_encoder::ColorType::Rgb)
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

    /// A part saved before its pictures were kept is drawn for its card, once, and lives no longer for it.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_part_with_no_picture_is_drawn_for_its_card_and_is_no_more_used() {
        use crate::tenant::tests::{as_build, fresh_root, hosted_with};
        let tenants = fresh_root("cards");
        let account = hosted_with("cards", &tenants, crate::limits::Limits::hosted(), None);
        let _cache = crate::service::tests::own_build_cache(&[&account]);
        let used = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let folder = |name: &str| account.root.join(format!("{name}.parcad"));
        for (name, script) in [("block", "return box(10, 20, 30);"), ("broken", "return box(")] {
            std::fs::create_dir_all(folder(name)).unwrap();
            std::fs::write(folder(name).join("part.js"), script).unwrap();
            crate::storage::set_modified(&folder(name), used).unwrap();
        }
        let asked = |name: &str| as_build(account.clone(), || draw(&[name.to_string()]));
        let version = as_build(account.clone(), || crate::storage::unused(|| projects::digest("block"))).unwrap();

        let drawn = asked("block");
        assert!(drawn.pictures["block"].as_str().unwrap().starts_with("data:image/jpeg;base64,"));
        let kept = as_build(account.clone(), || projects::pictured("block")).unwrap().expect("kept for the next listing");
        assert_eq!((kept.source, kept.look), (Some(version), Some(LOOK)));
        let script = folder("block").join("part.js");
        std::fs::write(&script, "return box(10, 20, 4);").unwrap();
        assert_ne!(asked("block").pictures["block"], drawn.pictures["block"], "drawn again since it changed");
        for name in ["broken", "gone"] {
            let none = asked(name);
            assert!(none.pictures.is_empty() && !none.enough);
            assert_eq!(none.undrawable, [name]);
        }
        for name in ["block", "broken"] {
            assert_eq!(std::fs::metadata(folder(name)).unwrap().modified().unwrap(), used, "{name} was not used");
        }

        let spent = crate::limits::Limits { page_seconds_per_day: Some(0), ..crate::limits::Limits::hosted() };
        let poor = hosted_with("cards-poor", &tenants, spent, None);
        let nothing = as_build(poor, || draw(&["block".to_string()]));
        assert!(nothing.enough && nothing.pictures.is_empty() && nothing.undrawable.is_empty());
        let _ = std::fs::remove_dir_all(&tenants);
    }

    #[test]
    fn a_part_is_slow_only_until_it_is_drawn_alone() {
        assert!(hurried(QUICK_KERNEL, QUICK_KERNEL));
        assert!(!hurried(QUICK_KERNEL, QUICK_KERNEL / 2), "refused, and no time would help");
        assert!(!hurried(ALONE_KERNEL, ALONE_KERNEL));
    }

    #[test]
    fn the_page_asks_for_the_listing_or_for_pictures() {
        assert!(serde_json::from_str::<PageRequest>(r#"{"pictures":["Mounts/bracket"]}"#).unwrap().pictures.is_some());
        let asked: PageRequest = serde_json::from_str(r#"{"words":["ru-RU","ru"]}"#).unwrap();
        assert_eq!(page(&asked).unwrap()["language"], "ru", "its words, and no listing with them");
        assert!(serde_json::from_str::<PageRequest>("{}").unwrap().pictures.is_none());
    }
}
