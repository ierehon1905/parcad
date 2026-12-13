//! `parcad-font FONT CHARACTERS`: the glyph table for those characters, as JSON
//! on stdout. `tools/run.ts` lays out a part's own font with it, so a script run
//! in bun reads the font the same way the host does.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [path, characters] = args.as_slice() else {
        eprintln!("usage: parcad-font FONT.ttf|FONT.otf CHARACTERS");
        return ExitCode::from(2);
    };
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) => {
            eprintln!("{path}: {e}");
            return ExitCode::FAILURE;
        }
    };
    match parcad_font::table(&bytes, characters) {
        Ok(table) => {
            println!("{}", serde_json::to_string(&table).expect("a table serialises"));
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{path} {e}");
            ExitCode::FAILURE
        }
    }
}
