//! Reads a photo request on stdin, writes the PNG to `--out PATH`.
//! A failure the request caused ends with a `refused: ` line on stderr; the
//! last line is what the host reports. `@timings` carries what it cost.
use std::io::Read;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let Some(out) = args.iter().position(|a| a == "--out").and_then(|i| args.get(i + 1)) else {
        eprintln!("usage: parcad-photo --out PATH < request");
        return ExitCode::from(2);
    };
    let mut request = Vec::new();
    if let Err(e) = std::io::stdin().read_to_end(&mut request) {
        eprintln!("could not read the request: {e}");
        return ExitCode::FAILURE;
    }
    let photo = match parcad_photo::decode(&request) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("refused: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = photo.check() {
        eprintln!("refused: {e}");
        return ExitCode::FAILURE;
    }
    let (picture, timings) = match parcad_photo::trace::render(&photo) {
        Ok(done) => done,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let png = match parcad_photo::trace::png(&picture) {
        Ok(png) => png,
        Err(e) => {
            eprintln!("could not encode the picture: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = std::fs::write(out, png) {
        eprintln!("could not write {out}: {e}");
        return ExitCode::FAILURE;
    }
    eprintln!("@timings {}", serde_json::to_string(&timings).unwrap_or_default());
    ExitCode::SUCCESS
}
