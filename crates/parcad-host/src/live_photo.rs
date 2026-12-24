//! The part in a window as a photo that follows its camera. Each window keeps a
//! renderer of its own, given up when nobody has looked for a while.

use crate::photo;
use parcad_photo::live::{Live, Look};
use parcad_photo::{Photo, Processor};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// A page closed without a word leaves the card held this long.
const LET_GO_AFTER: Duration = Duration::from_secs(60);
/// One picture on the processor.
const PATIENCE: Duration = Duration::from_secs(60);
/// Windows that hold the card at once: past it, the one looked at longest ago starts over when it looks again.
const MOST_WINDOWS: usize = 4;

#[derive(Clone)]
enum Tracing {
    Gpu(Arc<Mutex<Live>>),
    /// Every look is a whole photo, taken once the camera rests.
    Cpu(Arc<Photo>),
}

struct Set {
    stage: u64,
    tracing: Tracing,
    looked: Instant,
    /// Ends the photo being taken on the processor: a newer look or stage wants its cores.
    stop: Arc<AtomicBool>,
}

impl Drop for Set {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

static SETS: Mutex<Option<HashMap<String, Set>>> = Mutex::new(None);

/// Windows whose card took the part and then failed to trace it, and why: their next stage is on the processor.
static FAILED: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

fn failed_on_the_card(window: &str) -> Option<String> {
    let mut failed = locked(&FAILED);
    let at = failed.iter().position(|(name, _)| name == window)?;
    Some(failed.swap_remove(at).1)
}

fn locked<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a window asks for: the part, dressed, in front of its own camera.
#[derive(Deserialize)]
pub struct Staging {
    #[serde(flatten)]
    seat: Seat,
    #[serde(flatten)]
    photo: photo::Request,
}

#[derive(Deserialize)]
struct Seat {
    /// The window's own name for itself.
    window: String,
    /// What this window shows as chosen; the kept choice where it does not say.
    #[serde(default)]
    trace_on: Option<Processor>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Staged {
    /// Names this stage in every look at it: the window's next one replaces it.
    pub stage: u64,
    pub on: Processor,
    pub card: String,
    /// Why the graphics card is not used, where it was asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fell_back: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct LookAt {
    pub window: String,
    pub stage: u64,
    #[serde(flatten)]
    pub look: Look,
}

pub fn stage(Staging { seat, photo }: Staging) -> Result<Staged, String> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let stage = NEXT.fetch_add(1, Ordering::Relaxed);
    let (doc, asked) = photo.read()?;
    let (photo, _) = photo::set_up(&crate::service::evaluate_first(&doc, None)?, &asked)?;
    let running = match locked(&SETS).as_mut() {
        Some(sets) => earlier(sets, &seat.window, stage)?.map(|set| set.tracing.clone()),
        None => None,
    };
    let failed = failed_on_the_card(&seat.window);
    let (tracing, card, fell_back) = match seat.trace_on.unwrap_or_else(photo::processor) {
        Processor::Cpu => (Tracing::Cpu(Arc::new(photo)), String::new(), None),
        Processor::Gpu => match failed.map_or_else(|| on_the_card(running, &photo), Err) {
            Ok(live) => {
                let card = locked(&live).card.clone();
                (Tracing::Gpu(live), card, None)
            }
            Err(why) => (Tracing::Cpu(Arc::new(photo)), String::new(), Some(why)),
        },
    };
    let on = if matches!(tracing, Tracing::Gpu(_)) { Processor::Gpu } else { Processor::Cpu };

    let mut sets = locked(&SETS);
    let sets = sets.get_or_insert_with(|| {
        std::thread::spawn(let_go_when_idle);
        HashMap::new()
    });
    earlier(sets, &seat.window, stage)?;
    if sets.len() >= MOST_WINDOWS && !sets.contains_key(&seat.window) {
        let longest_ago = sets.iter().min_by_key(|(_, set)| set.looked).map(|(window, _)| window.clone());
        longest_ago.and_then(|window| sets.remove(&window));
    }
    sets.insert(seat.window.clone(), Set { stage, tracing, looked: Instant::now(), stop: Arc::default() });
    Ok(Staged { stage, on, card, fell_back })
}

/// Takes away what the window looked at before `stage`. Stages asked for one after another may finish the
/// other way round, and the window looks at the last it asked for.
fn earlier(sets: &mut HashMap<String, Set>, window: &str, stage: u64) -> Result<Option<Set>, String> {
    if sets.get(window).is_some_and(|set| set.stage > stage) {
        return Err("the part was staged again since".into());
    }
    Ok(sets.remove(window))
}

/// The renderer already running takes the new part; one that cannot is replaced, once.
fn on_the_card(running: Option<Tracing>, photo: &Photo) -> Result<Arc<Mutex<Live>>, String> {
    if let Some(Tracing::Gpu(live)) = running {
        if locked(&live).stage(photo).is_ok() {
            return Ok(live);
        }
    }
    Live::start(photo).map(|live| Arc::new(Mutex::new(live))).map_err(|e| e.to_string())
}

/// A look's answer as the window takes it over either transport: samples, whether
/// it is settled, width and height, each a little-endian u32, then RGBA rows from the top.
pub fn look(at: LookAt) -> Result<Vec<u8>, String> {
    let (tracing, stop) = {
        let mut sets = locked(&SETS);
        let Some(set) = sets.as_mut().and_then(|sets| sets.get_mut(&at.window)).filter(|set| set.stage == at.stage) else {
            return Err("the renderer was let go: stage the part again".into());
        };
        set.looked = Instant::now();
        set.stop.store(true, Ordering::Relaxed);
        set.stop = Arc::default();
        (set.tracing.clone(), set.stop.clone())
    };
    let answered = match tracing {
        Tracing::Gpu(live) => {
            let looked = locked(&live).look(at.look).map(|(a, rgba)| (a.samples, a.settled, rgba)).map_err(|e| e.to_string());
            if let Err(why) = &looked {
                locked(&FAILED).push((at.window.clone(), why.clone()));
            }
            looked
        }
        Tracing::Cpu(photo) => on_the_processor(&photo, at.look, &stop),
    };
    if let Some(sets) = locked(&SETS).as_mut() {
        if let Some(set) = sets.get_mut(&at.window).filter(|set| set.stage == at.stage) {
            set.looked = Instant::now();
            // A renderer that failed once is not asked again: the next stage starts another.
            if answered.is_err() && !stop.load(Ordering::Relaxed) {
                sets.remove(&at.window);
            }
        }
    }
    let (samples, settled, rgba) = answered?;
    let mut answer = Vec::with_capacity(16 + rgba.len());
    for word in [samples, u32::from(settled), at.look.width, at.look.height] {
        answer.extend(word.to_le_bytes());
    }
    answer.extend(rgba);
    Ok(answer)
}

/// A draft where the window wants one quickly, then the photo itself.
fn on_the_processor(photo: &Photo, look: Look, stop: &AtomicBool) -> Result<(u32, bool, Vec<u8>), String> {
    let samples = if look.moving { 1 } else { photo.samples };
    let photo = Photo { eye: Some(look.eye), width: look.width, height: look.height, samples, ..photo.clone() };
    let taken = photo::develop(&photo, Processor::Cpu, PATIENCE, Some(stop))?;
    Ok((samples, !look.moving, rgba_of(&taken.png)?))
}

/// The window looks elsewhere: the card is free again.
pub fn let_go(window: &str) {
    failed_on_the_card(window);
    locked(&SETS).as_mut().and_then(|sets| sets.remove(window));
}

fn let_go_when_idle() {
    loop {
        std::thread::sleep(LET_GO_AFTER / 4);
        let mut sets = locked(&SETS);
        let Some(open) = sets.as_mut() else { return };
        open.retain(|_, set| set.looked.elapsed() < LET_GO_AFTER);
        if open.is_empty() {
            *sets = None;
            return;
        }
    }
}

fn rgba_of(png: &[u8]) -> Result<Vec<u8>, String> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().map_err(|e| e.to_string())?;
    let mut rgb = vec![0; reader.output_buffer_size().ok_or("the photo is too large")?];
    reader.next_frame(&mut rgb).map_err(|e| e.to_string())?;
    Ok(rgb.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_stage_that_ends_last_leaves_the_newer_one() {
        let photo = Photo { scene: Default::default(), view: Default::default(), eye: None, width: 1, height: 1, samples: 1, bodies: Vec::new() };
        let set = Set { stage: 2, tracing: Tracing::Cpu(Arc::new(photo)), looked: Instant::now(), stop: Arc::default() };
        let mut sets = HashMap::from([("window".to_string(), set)]);
        assert!(earlier(&mut sets, "window", 1).is_err());
        assert_eq!(earlier(&mut sets, "window", 3).unwrap().map(|set| set.stage), Some(2));
        assert!(earlier(&mut sets, "window", 4).unwrap().is_none());
    }
}
