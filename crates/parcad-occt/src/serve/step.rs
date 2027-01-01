//! Writing the STEP file a request asks for.

use crate::backend::BuiltPart;
use crate::protocol::{Response, StepTitle};
use crate::STEP_LEFT_FACES_OUT;
use opencascade::step::{write_step, StepBody};
use opencascade::Error;
use parcad_core::envelope::HOST_VERSION;
use parcad_core::graph::Doc;
use std::path::Path;

/// The header's second line, for whoever opens the file to see where it is from.
const MADE_WITH: &str = "Made with ParCAD, parcad.dev";

/// Write `part` to `path`, each body under its own name and in its colour. A
/// reference body is not the part's, and stays out.
pub(super) fn write(path: &Path, title: &StepTitle, doc: &Doc, part: &BuiltPart) -> Result<(), Response> {
    let shapes = match &part.bodies[..] {
        [] => vec![(title.part.as_str(), &part.shape, false)],
        bodies => bodies.iter().map(|body| (body.name.as_str(), &body.shape, body.reference)).collect(),
    };
    let bodies: Vec<StepBody> = shapes
        .into_iter()
        .zip(doc.body_materials())
        .filter(|((_, _, reference), _)| !reference)
        .map(|((name, shape, _), material)| StepBody { name, shape, colour: material.and_then(|material| material.rgb()) })
        .collect();
    let system = format!("ParCAD {HOST_VERSION}");
    let file = title.file.rsplit(['/', '\\']).next().unwrap_or_default();
    let title = opencascade::step::StepTitle { file, part: &title.part, system: &system, description: &[&title.part, MADE_WITH] };
    write_step(path, &title, &bodies).map_err(|e| Response::Error {
        stage: "writing STEP".into(),
        message: match e {
            Error::StepLeftFacesOut { .. } => format!(
                "{e}, {STEP_LEFT_FACES_OUT}: it would be open there. Export 3mf or stl, which hold the \
                 whole part, or draw that face another way"
            ),
            _ => format!("cannot write {}: {e}", path.display()),
        },
    })
}

#[cfg(test)]
mod tests {
    use crate::backend::BuildCache;
    use crate::protocol::{Request, Response};
    use crate::serve::run;
    use serde_json::json;

    /// The text of the STEP file a worker writes of `doc` under `title`.
    fn written(doc: serde_json::Value, title: serde_json::Value) -> String {
        let path = std::env::temp_dir().join(format!("parcad-step-{}-{:?}.step", std::process::id(), std::thread::current().id()));
        let request: Request = serde_json::from_value(json!({
            "doc": doc, "deflection": 0.05, "step_path": path, "step_title": title, "stl_path": null,
        }))
        .unwrap();
        let reply = run(request, &mut BuildCache::default());
        let text = std::fs::read_to_string(&path);
        let _ = std::fs::remove_file(&path);
        assert!(matches!(reply, Response::Ok(_)), "{}", serde_json::to_string(&reply).unwrap());
        text.expect("the file was written")
    }

    #[test]
    fn the_header_names_the_part_and_nobody() {
        let plate = json!({ "units": "mm", "root": 0, "nodes": [{ "op": "cuboid", "size": { "x": 40, "y": 30, "z": 4 } }] });
        let text = written(plate, json!({ "part": "the 'left' plate", "file": "/Users/someone/parts/plate.step" }));
        let header = text.split_once("ENDSEC;").unwrap().0.replace("\n  ", "");
        assert!(header.starts_with("ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('the ''left'' plate','Made with ParCAD, parcad.dev'),'2;1');\nFILE_NAME('plate.step','20"), "{header}");
        let version = parcad_core::envelope::HOST_VERSION;
        assert!(header.contains(&format!("+00:00',(''),(''),'Open CASCADE STEP processor 8.0','ParCAD {version}','');")), "{header}");
        assert!(header.contains("'AUTOMOTIVE_DESIGN {"), "{header}");
        assert!(text.contains("PRODUCT('the ''left'' plate','the ''left'' plate','',"), "the one solid is the part");
        assert!(text.contains("= MANIFOLD_SOLID_BREP('the ''left'' plate',"));
        assert!(!text.contains("NEXT_ASSEMBLY") && !text.contains("someone"), "{text}");
    }

    /// One shape in two places is two parts, a body in two pieces is one, and a
    /// reference body is in no file.
    #[test]
    fn each_body_is_a_part_of_its_own_with_its_name_and_colour() {
        let red = json!({ "color": "#c83c32" });
        let doc = json!({ "units": "mm", "root": 7, "nodes": [
            { "op": "cuboid", "size": { "x": 4, "y": 4, "z": 4 } },
            { "op": "translate", "child": 0, "by": { "x": 20, "y": 0, "z": 0 } },
            { "op": "translate", "child": 0, "by": { "x": 40, "y": 0, "z": 0 } },
            { "op": "union", "children": [1, 2], "blend": 0, "material": red },
            { "op": "translate", "child": 0, "by": { "x": 0, "y": 20, "z": 0 }, "material": red },
            { "op": "translate", "child": 0, "by": { "x": 0, "y": 40, "z": 0 } },
            { "op": "translate", "child": 0, "by": { "x": 0, "y": 60, "z": 0 } },
            { "op": "bodies", "bodies": [
                { "name": "pads", "child": 3 }, { "name": "box", "child": 4 }, { "name": "Корпус", "child": 5 },
                { "name": "bench", "child": 6, "reference": true }
            ] }
        ] });
        let text = written(doc, json!({ "part": "box", "file": "box.step" }));
        let count = |what: &str| text.matches(what).count();
        assert!(text.contains("PRODUCT('box assembly','box',"), "its id is not the body's: {text}");
        assert_eq!((count("= PRODUCT("), count("= NEXT_ASSEMBLY_USAGE_OCCURRENCE(")), (4, 3));
        assert_eq!((count("= MANIFOLD_SOLID_BREP('pads',"), count("= MANIFOLD_SOLID_BREP('box',")), (2, 1));
        assert_eq!(count(r"= MANIFOLD_SOLID_BREP('\X2\041A043E0440043F04430441\X0\',"), 1);
        assert_eq!((count("= STYLED_ITEM("), count("= COLOUR_RGB(")), (3, 1), "a colour once, and none where none is asked");
        assert!(!text.contains("bench") && !text.contains("parcad-text-") && text.is_ascii());
    }
}
