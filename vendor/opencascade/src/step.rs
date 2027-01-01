//! Writing a STEP file that says what it holds, and what a STEP writer left
//! out of its file. Added for parcad; see PARCAD-CHANGES.md.

use crate::{primitives::Shape, Error};
use glam::dvec3;
use std::path::Path;

#[cxx::bridge]
pub(crate) mod ffi {
    unsafe extern "C++" {
        include!("include/step.hxx");

        type TopoDS_Shape = opencascade_sys::ffi::TopoDS_Shape;
        type STEPControl_Writer = opencascade_sys::ffi::STEPControl_Writer;
        type ParcadStepOut;

        fn parcad_faces_left_out(writer: &STEPControl_Writer, shape: &TopoDS_Shape) -> Result<Vec<f64>>;

        fn parcad_step_out() -> Result<UniquePtr<ParcadStepOut>>;
        fn parcad_step_out_body(out: Pin<&mut ParcadStepOut>, body: &TopoDS_Shape, colour: &[f64]) -> Result<()>;
        fn parcad_step_out_transfer(out: Pin<&mut ParcadStepOut>) -> Result<bool>;
        fn parcad_step_out_faces_left_out(out: &ParcadStepOut) -> Result<Vec<f64>>;
        fn parcad_step_out_text(out: Pin<&mut ParcadStepOut>, first: usize, lines: usize) -> Result<UniquePtr<CxxString>>;
    }
}

/// One body of a STEP file: a product of its own, and its solids and surfaces
/// under the same name.
pub struct StepBody<'a> {
    pub name: &'a str,
    pub shape: &'a Shape,
    /// Red, green and blue, as sRGB.
    pub colour: Option<[u8; 3]>,
}

/// What a STEP file says of itself.
pub struct StepTitle<'a> {
    /// The file's own name, without the folder it is in.
    pub file: &'a str,
    /// What the file describes; the assembly's name where there are several bodies.
    pub part: &'a str,
    /// The program the part was made in, and its version.
    pub system: &'a str,
    /// What the header says of the contents, a line to each; one at least.
    pub description: &'a [&'a str],
}

/// Write `bodies` as one STEP file, or nothing: the writer calls a transfer
/// done that made nothing of some of the faces.
pub fn write_step(path: impl AsRef<Path>, title: &StepTitle, bodies: &[StepBody]) -> Result<(), Error> {
    let failed = |_| Error::StepWriteFailed;
    let mut out = ffi::parcad_step_out().map_err(failed)?;
    for body in bodies {
        let colour = body.colour.map(|rgb| rgb.map(|part| f64::from(part) / 255.0));
        let colour = colour.as_ref().map_or(&[][..], |rgb| &rgb[..]);
        ffi::parcad_step_out_body(out.pin_mut(), &body.shape.inner, colour).map_err(failed)?;
    }
    if !ffi::parcad_step_out_transfer(out.pin_mut()).map_err(failed)? {
        return Err(Error::StepWriteFailed);
    }
    let left_out = ffi::parcad_step_out_faces_left_out(&out).map_err(failed)?;
    if let [x, y, z, ..] = left_out[..] {
        let of = bodies.iter().map(|body| body.shape.faces().count()).sum();
        return Err(Error::StepLeftFacesOut { left: left_out.len() / 3, of, near: dvec3(x, y, z) });
    }

    // A product's id is its own: an assembly of the name of one of its bodies takes another.
    let mut assembly = title.part.to_owned();
    while bodies.iter().any(|body| body.name == assembly) {
        assembly.push_str(" assembly");
    }
    let of_products = [&assembly, title.part].into_iter().chain(bodies.iter().map(|body| body.name));
    let of_header = [title.file, title.system].into_iter().chain(title.description.iter().copied());
    let texts: Vec<String> = of_products.chain(of_header).map(encoded).collect();
    let marked = ffi::parcad_step_out_text(out.pin_mut(), 2 + bodies.len(), title.description.len()).map_err(failed)?;
    let text = marked.to_str().ok().filter(|marked| !marked.is_empty()).and_then(|marked| with_texts(marked, &texts));
    std::fs::write(path, text.ok_or(Error::StepWriteFailed)?).map_err(|_| Error::StepWriteFailed)
}

/// `marked` with `texts`, already [`encoded`], in place of the marks
/// `include/step.hxx` leaves for them: OCCT's writer breaks a long string over
/// two lines, inside a `\X2\` directive where that is where the line ends.
fn with_texts(marked: &str, texts: &[String]) -> Option<String> {
    let mut pieces = marked.split("'parcad-text-");
    let mut whole = pieces.next()?.to_owned();
    for piece in pieces {
        let (number, rest) = piece.split_once('\'')?;
        whole.push('\'');
        whole.push_str(texts.get(number.parse::<usize>().ok()?)?);
        whole.push('\'');
        whole.push_str(rest);
    }
    Some(whole)
}

/// Which of ISO 10303-21's three ways of writing a character one takes.
#[derive(PartialEq, Clone, Copy)]
enum Alphabet {
    Basic,
    TwoOctets,
    FourOctets,
}

fn alphabet(c: char) -> Alphabet {
    match c {
        ' '..='~' => Alphabet::Basic,
        '\0'..='\u{ffff}' => Alphabet::TwoOctets,
        _ => Alphabet::FourOctets,
    }
}

/// `text` as it stands between the quotes of an ISO 10303-21 string.
fn encoded(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let hex = |run: &[char], digits: usize| run.iter().map(|c| format!("{:0digits$X}", u32::from(*c))).collect::<String>();
    chars
        .chunk_by(|a, b| alphabet(*a) == alphabet(*b))
        .map(|run| match alphabet(run[0]) {
            Alphabet::Basic => run.iter().collect::<String>().replace('\\', r"\\").replace('\'', "''"),
            Alphabet::TwoOctets => format!(r"\X2\{}\X0\", hex(run, 4)),
            Alphabet::FourOctets => format!(r"\X4\{}\X0\", hex(run, 8)),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{encoded, with_texts};

    /// ISO 10303-21, 6.4.3: a quote and a backslash are doubled, and a
    /// character outside the basic alphabet is its code in hexadecimal.
    #[test]
    fn a_text_is_written_in_the_alphabet_the_standard_has() {
        assert_eq!(encoded("lid 2"), "lid 2");
        assert_eq!(encoded("the 'A' lid"), "the ''A'' lid");
        assert_eq!(encoded(r"a\X2\b"), r"a\\X2\\b");
        assert_eq!(encoded("Корпус 3"), r"\X2\041A043E0440043F04430441\X0\ 3");
        assert_eq!(encoded("a\nb"), r"a\X2\000A\X0\b");
        assert_eq!(encoded("é🙂"), r"\X2\00E9\X0\\X4\0001F642\X0\");
    }

    #[test]
    fn a_text_goes_where_its_mark_was_and_is_not_read_for_marks() {
        let texts = ["'parcad-text-1".to_owned(), "b".to_owned()];
        let marked = "#1 = PRODUCT('parcad-text-1','parcad-text-0','',(#2));\n";
        assert_eq!(with_texts(marked, &texts).unwrap(), "#1 = PRODUCT('b',''parcad-text-1','',(#2));\n");
        assert_eq!(with_texts("'parcad-text-7'", &texts), None);
    }
}
