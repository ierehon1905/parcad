//! `parcad-photo` on the graphics card. `--out PATH` takes one photo as that
//! binary does, with the same request on stdin and the same words on stderr;
//! `--live` keeps the part and answers looks at it (`parcad_photo::live`).

use parcad_photo::denoise::{Denoiser, On, Quality};
use parcad_photo::gpu::{Tracer, SETTLED_SAMPLES};
use parcad_photo::live::{receive, send, Answer, Ask, Look};
use parcad_photo::{decode, scene, Photo, Timings};
use std::io::Read;
use std::process::ExitCode;
use std::time::{Duration, Instant};

/// A turning part should answer within a screen's frame or two.
const FRAME: Duration = Duration::from_millis(16);
/// Standing still, each answer may take longer and show more change.
const REFINE: Duration = Duration::from_millis(45);

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let done = match args.iter().map(String::as_str).collect::<Vec<_>>()[1..] {
        ["--live"] => live(),
        ["--out", path] => once(path),
        _ => Err("usage: parcad-photo-gpu --out PATH < request, or --live".into()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}

fn denoiser() -> Result<Denoiser, String> {
    Denoiser::load(On::Fastest)
}

fn once(out: &str) -> Result<(), String> {
    let mut request = Vec::new();
    std::io::stdin().read_to_end(&mut request).map_err(|e| format!("could not read the request: {e}"))?;
    let photo = decode(&request).map_err(|e| format!("refused: {e}"))?;
    photo.check().map_err(|e| format!("refused: {e}"))?;
    let started = Instant::now();
    let mut tracer = Tracer::new(&photo)?;
    let bounds = scene::Bounds::of(&photo.bodies).ok_or("refused: the part has no triangles to photograph")?;
    tracer.look(photo.camera(&bounds), photo.width, photo.height);
    let setup_ms = started.elapsed().as_secs_f64() * 1000.0;
    let frame = Instant::now();
    let samples = tracer.samples_for(photo.samples);
    while tracer.expose(Duration::from_millis(200), samples)? < samples {}
    let rgba = tracer.clean_picture(&mut denoiser()?, Quality::High)?;
    let frame_ms = frame.elapsed().as_secs_f64() * 1000.0;
    write_png(out, &photo, &rgba).map_err(|e| format!("could not write {out}: {e}"))?;
    eprintln!("@timings {}", serde_json::to_string(&Timings { setup_ms, frame_ms, on: tracer.card().into() }).unwrap_or_default());
    Ok(())
}

fn write_png(out: &str, photo: &Photo, rgba: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let rgb: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    let mut encoder = png::Encoder::new(std::fs::File::create(out)?, photo.width, photo.height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&rgb)?;
    Ok(())
}

fn live() -> Result<(), String> {
    let mut asks = std::io::stdin().lock();
    let mut answers = std::io::stdout().lock();
    let mut studio = Studio::default();
    // The host closing the pipe is how a session ends.
    while let Ok((ask, payload)) = receive::<Ask>(&mut asks) {
        let answered = match ask {
            Ask::Stage => studio.stage(&payload),
            Ask::Look(look) => studio.look(look),
        };
        let (answer, picture) = answered.unwrap_or_else(|why| (Answer { error: Some(why), ..Answer::default() }, Vec::new()));
        if send(&mut answers, &answer, &picture).is_err() {
            break;
        }
    }
    Ok(())
}

#[derive(Default)]
struct Studio {
    tracer: Option<Tracer>,
    denoiser: Option<Denoiser>,
    /// The last look answered with a picture, and its samples.
    shown: Option<(Look, u32)>,
}

impl Studio {
    fn stage(&mut self, payload: &[u8]) -> Result<(Answer, Vec<u8>), String> {
        let photo = decode(payload)?;
        self.shown = None;
        match &mut self.tracer {
            Some(running) => running.restage(&photo)?,
            None => self.tracer = Some(Tracer::new(&photo)?),
        }
        let card = self.tracer.as_ref().map(|t| t.card().to_string()).unwrap_or_default();
        Ok((Answer { card, ..Answer::default() }, Vec::new()))
    }

    fn look(&mut self, look: Look) -> Result<(Answer, Vec<u8>), String> {
        let tracer = self.tracer.as_mut().ok_or("nothing is on the stage")?;
        tracer.look(look.eye, look.width, look.height);
        let samples = tracer.expose(if look.moving { FRAME } else { REFINE }, SETTLED_SAMPLES)?;
        let settled = samples >= SETTLED_SAMPLES;
        let answer = Answer { card: tracer.card().into(), samples, settled, error: None };
        // Noise falls with the root of the samples: short of twice as many, nobody would see the change.
        let shown = self.shown.filter(|(at, _)| *at == look).map_or(0, |(_, samples)| samples);
        if !settled && samples < 2 * shown {
            return Ok((answer, Vec::new()));
        }
        self.shown = Some((look, samples));
        if self.denoiser.is_none() {
            self.denoiser = Some(denoiser()?);
        }
        let quality = if look.moving { Quality::Fast } else { Quality::High };
        let picture = tracer.clean_picture(self.denoiser.as_mut().expect("just loaded"), quality)?;
        Ok((answer, picture))
    }
}
