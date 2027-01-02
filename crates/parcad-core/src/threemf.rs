//! 3MF: the file a slicer opens with every body still its own named object.
//!
//! STL has no objects, so a part in several bodies reaches a slicer as one
//! triangle soup and its halves cannot be placed, coloured or printed apart.
//! This writes the 3MF core specification and nothing past it — no slicer's
//! own project settings, which are undocumented and belong to that slicer:
//! <https://github.com/3MFConsortium/spec_core/blob/master/3MF%20Core%20Specification.md>.
//! Bambu Studio 02.08.02 warns that such a file has "invalid config"; that is
//! their bug, fixed in 02.08.03 — docs/GOTCHAS.md has the diagnosis.
//!
//! The package is a ZIP, written here by hand: three entries, deflated, no
//! ZIP64. A crate for it would be most of a ZIP implementation to use a tenth.

use crate::mesh::Tessellation;
use anyhow::{bail, Result};
use std::fmt::Write as _;
use std::io::Write as _;

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>"#;

const RELATIONSHIPS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>"#;

/// One object of the file: a body alone, or bodies printed together, which a
/// slicer lays on the bed as one thing with their places kept.
pub struct Object<'a> {
    pub name: &'a str,
    pub parts: Vec<Part<'a>>,
    /// Row-major 4×4 that stands it on the bed; none leaves it as drawn.
    pub pose: Option<[f64; 16]>,
}

/// One body's mesh in an object, and the colour it prints in.
pub struct Part<'a> {
    pub name: &'a str,
    pub mesh: &'a Tessellation,
    /// sRGB, from the body's `.material({ color })`.
    pub color: Option<[u8; 3]>,
}

/// The materials extension's namespace, for `m:colorgroup`: the one colour
/// record both Bambu Studio and OrcaSlicer read from a file they did not write.
/// OrcaSlicer 2.5.4 keeps one colour per group, the last, and colours a whole
/// object by its group, so each colour is a group of its own.
const MATERIALS: &str = "http://schemas.microsoft.com/3dmanufacturing/material/2015/02";

/// The line every file carries in its `Description`, as a STEP file does in its header.
const MADE_WITH: &str = "Made with ParCAD, parcad.dev";

/// Write objects as one 3MF package, one build item each.
///
/// Vertices keep the part's own coordinates, and an object's `pose` is its
/// build item's transform, so the mesh in the file is the mesh measured. An object
/// of several parts is a mesh object per part gathered by `<components>`,
/// which slicers read as one object of several parts. Each colour is an
/// `m:colorgroup` of its own, in order of first use, since Bambu Studio
/// numbers filaments in that order. Every triangle must use three distinct vertices
/// — the spec rejects anything else, which [`Tessellation::weld`] already
/// guarantees. `note` opens the model's `Description`, one of the metadata
/// names the core specification defines, which a slicer may show.
pub fn write_3mf(objects: &[Object], note: Option<&str>) -> Result<Vec<u8>> {
    if objects.is_empty() {
        bail!("a 3MF needs at least one object, and the part has no bodies");
    }
    let mut colors: Vec<[u8; 3]> = Vec::new();
    for color in objects.iter().flat_map(|o| &o.parts).filter_map(|p| p.color) {
        if !colors.contains(&color) {
            colors.push(color);
        }
    }
    let mut model = String::new();
    // A script's names are in any language, and the specification wants `und` where it is not known.
    model.push_str(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <model unit=\"millimeter\" xml:lang=\"und\" \
         xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\"",
    );
    if !colors.is_empty() {
        write!(model, " xmlns:m=\"{MATERIALS}\"")?;
    }
    model.push_str(">\n<metadata name=\"Application\">ParCAD</metadata>\n");
    let note = note.map(|note| format!("{}\n", escape(note))).unwrap_or_default();
    writeln!(model, "<metadata name=\"Description\">{note}{MADE_WITH}</metadata>")?;
    model.push_str("<resources>\n");
    for (i, [r, g, b]) in colors.iter().enumerate() {
        writeln!(model, "<m:colorgroup id=\"{}\"><m:color color=\"#{r:02X}{g:02X}{b:02X}\"/></m:colorgroup>", i + 1)?;
    }
    let mut next_id = colors.len() + 1;
    let mut build = Vec::new();
    for object in objects {
        if object.parts.is_empty() {
            bail!("object {:?} has no bodies", object.name);
        }
        let mut part_ids = Vec::new();
        for part in &object.parts {
            let tess = part.mesh;
            let name = part.name;
            if tess.triangles.is_empty() {
                bail!("body {name:?} has no triangles, and a 3MF object must have at least one");
            }
            if let Some(t) = tess.triangles.iter().find(|t| t[0] == t[1] || t[1] == t[2] || t[2] == t[0]) {
                bail!("body {name:?} has a triangle with a repeated vertex {t:?}; weld the mesh before writing it");
            }
            let id = next_id;
            next_id += 1;
            part_ids.push(id);
            write!(model, "<object id=\"{id}\" type=\"model\" name=\"{}\"", escape(name))?;
            if let Some(color) = part.color {
                let group = colors.iter().position(|c| *c == color).expect("every colour has its group") + 1;
                write!(model, " pid=\"{group}\" pindex=\"0\"")?;
            }
            // f32's Display is the shortest decimal that reads back to the same
            // f32, so vertices welded together stay bit-identical in the file.
            model.push_str("><mesh><vertices>");
            for v in &tess.vertices {
                write!(model, "<vertex x=\"{}\" y=\"{}\" z=\"{}\"/>", v[0], v[1], v[2])?;
            }
            model.push_str("</vertices><triangles>");
            for t in &tess.triangles {
                write!(model, "<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>", t[0], t[1], t[2])?;
            }
            model.push_str("</triangles></mesh></object>\n");
        }
        if let [only] = part_ids[..] {
            build.push((only, object.pose));
            continue;
        }
        let id = next_id;
        next_id += 1;
        write!(model, "<object id=\"{id}\" type=\"model\" name=\"{}\"><components>", escape(object.name))?;
        for part in &part_ids {
            write!(model, "<component objectid=\"{part}\"/>")?;
        }
        model.push_str("</components></object>\n");
        build.push((id, object.pose));
    }
    model.push_str("</resources>\n<build>");
    for (id, pose) in build {
        write!(model, "<item objectid=\"{id}\"")?;
        if let Some(m) = pose {
            // The specification multiplies a row vector, so it lists the matrix by columns: x, y, z, then the move.
            let columns: Vec<String> = (0..4).flat_map(|col| (0..3).map(move |row| m[row * 4 + col])).map(decimal).collect();
            write!(model, " transform=\"{}\"", columns.join(" "))?;
        }
        model.push_str("/>");
    }
    model.push_str("</build>\n</model>\n");

    zip(&[
        ("[Content_Types].xml", CONTENT_TYPES.as_bytes()),
        ("_rels/.rels", RELATIONSHIPS.as_bytes()),
        ("3D/3dmodel.model", model.as_bytes()),
    ])
}

/// A tenth of a micron, with no exponent and no `-0`: some readers take neither.
fn decimal(v: f64) -> String {
    let rounded = (v * 1e7).round() / 1e7;
    format!("{}", if rounded == 0.0 { 0.0 } else { rounded })
}

/// No character XML 1.0 cannot carry, and no `&#9;` for a tab: either has some reader refuse the whole file (docs/DEV_GOTCHAS.md, "3MF").
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(c),
            '\0'..='\u{1F}' | '\u{FFFE}' | '\u{FFFF}' => out.push('\u{FFFD}'),
            c => out.push(c),
        }
    }
    out
}

/// A ZIP archive of deflated entries: local headers, then the central directory.
fn zip(entries: &[(&str, &[u8])]) -> Result<Vec<u8>> {
    // 1980-01-01 00:00, the earliest time a ZIP can say; a fixed stamp keeps
    // the same part's file byte-identical from one export to the next.
    const DOS_TIME: u16 = 0;
    const DOS_DATE: u16 = (1 << 5) | 1;
    const DEFLATE: u16 = 8;
    const VERSION: u16 = 20;

    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(data)?;
        let packed = encoder.finish()?;
        let (Ok(size), Ok(packed_size), Ok(offset)) =
            (u32::try_from(data.len()), u32::try_from(packed.len()), u32::try_from(out.len()))
        else {
            bail!("the 3MF would be over 4 GB, which needs ZIP64; export STL for a mesh this large");
        };
        let crc = crc32fast::hash(data);

        let fields = |buf: &mut Vec<u8>| {
            buf.extend_from_slice(&VERSION.to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes()); // flags
            buf.extend_from_slice(&DEFLATE.to_le_bytes());
            buf.extend_from_slice(&DOS_TIME.to_le_bytes());
            buf.extend_from_slice(&DOS_DATE.to_le_bytes());
            buf.extend_from_slice(&crc.to_le_bytes());
            buf.extend_from_slice(&packed_size.to_le_bytes());
            buf.extend_from_slice(&size.to_le_bytes());
            buf.extend_from_slice(&(name.len() as u16).to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes()); // extra field length
        };

        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        fields(&mut out);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&packed);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&VERSION.to_le_bytes()); // made by
        fields(&mut central);
        central.extend_from_slice(&0u16.to_le_bytes()); // comment length
        central.extend_from_slice(&0u16.to_le_bytes()); // disk number
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attributes
        central.extend_from_slice(&0u32.to_le_bytes()); // external attributes
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }

    let (Ok(central_offset), Ok(central_size)) = (u32::try_from(out.len()), u32::try_from(central.len())) else {
        bail!("the 3MF would be over 4 GB, which needs ZIP64; export STL for a mesh this large");
    };
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // this disk
    out.extend_from_slice(&0u16.to_le_bytes()); // disk with the directory
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&central_size.to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment length
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read as _;

    fn cube(side: f32, x: f32) -> Tessellation {
        let h = side / 2.0;
        let vertices = (0..8)
            .map(|i| {
                let s = |bit: usize| if i & bit != 0 { h } else { -h };
                [s(1) + x, s(2), s(4)]
            })
            .collect();
        let triangles = vec![
            [0, 2, 3], [0, 3, 1], [4, 5, 7], [4, 7, 6], [0, 1, 5], [0, 5, 4],
            [2, 6, 7], [2, 7, 3], [0, 4, 6], [0, 6, 2], [1, 3, 7], [1, 7, 5],
        ];
        Tessellation { vertices, triangles, resolution_mm: 0.0 }
    }

    /// Read every entry back out of the archive by walking its central directory.
    fn unzip(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
        let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]) as usize;
        let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        let end = bytes.len() - 22;
        assert_eq!(u32_at(end), 0x0605_4b50, "end of central directory");
        let mut at = u32_at(end + 16);
        (0..u16_at(end + 10))
            .map(|_| {
                assert_eq!(u32_at(at), 0x0201_4b50, "central directory entry");
                let (crc, packed, size) = (u32_at(at + 16), u32_at(at + 20), u32_at(at + 24));
                let name_len = u16_at(at + 28);
                let name = String::from_utf8(bytes[at + 46..at + 46 + name_len].to_vec()).unwrap();
                let local = u32_at(at + 42);
                assert_eq!(u32_at(local), 0x0403_4b50, "local header for {name}");
                assert_eq!(bytes[local + 4..local + 30], bytes[at + 6..at + 32], "{name}'s two headers say the same");
                let data_at = local + 30 + u16_at(local + 26) + u16_at(local + 28);
                let mut data = Vec::new();
                flate2::read::DeflateDecoder::new(&bytes[data_at..data_at + packed])
                    .read_to_end(&mut data)
                    .unwrap();
                assert_eq!((data.len(), crc32fast::hash(&data) as usize), (size, crc), "{name}");
                at += 46 + name_len;
                (name, data)
            })
            .collect()
    }

    fn alone<'a>(name: &'a str, mesh: &'a Tessellation) -> Object<'a> {
        Object { name, parts: vec![Part { name, mesh, color: None }], pose: None }
    }

    fn attr(tag: &str, name: &str) -> String {
        let tag = format!(" {tag}");
        let start = tag.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
        tag[start..start + tag[start..].find('"').unwrap()].to_string()
    }

    #[test]
    fn two_bodies_read_back_as_two_named_objects_with_their_own_volume() {
        let (left, right) = (cube(10.0, -20.0), cube(4.0, 20.0));
        let bytes = write_3mf(&[alone("base & <lid>", &left), alone("lid", &right)], None).unwrap();

        let entries = unzip(&bytes);
        let names: Vec<_> = entries.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["[Content_Types].xml", "_rels/.rels", "3D/3dmodel.model"]);
        let model = String::from_utf8(entries[2].1.clone()).unwrap();
        assert!(model.contains("unit=\"millimeter\""));

        let objects: Vec<&str> = model.split("<object ").skip(1).collect();
        assert_eq!(objects.len(), 2);
        assert_eq!(attr(objects[0], "name"), "base &amp; &lt;lid&gt;");
        assert_eq!(model.matches("<item objectid=").count(), 2);

        for (object, expected) in objects.iter().zip([1000.0, 64.0]) {
            let number = |v: &str, a: &str| attr(v, a).parse::<f32>().unwrap();
            let vertices: Vec<[f32; 3]> = object
                .split("<vertex ")
                .skip(1)
                .map(|v| [number(v, "x"), number(v, "y"), number(v, "z")])
                .collect();
            let triangles: Vec<[usize; 3]> = object
                .split("<triangle ")
                .skip(1)
                .map(|t| ["v1", "v2", "v3"].map(|a| attr(t, a).parse().unwrap()))
                .collect();
            let read = Tessellation { vertices, triangles, resolution_mm: 0.0 };
            let volume = crate::measure::mass_properties(&read.vertices, &read.triangles).volume_mm3;
            assert!((volume - expected).abs() < 1e-3, "volume {volume}, expected {expected}");
            assert!(read.stats().watertight);
        }
    }

    #[test]
    fn the_same_meshes_write_the_same_bytes() {
        let a = cube(3.0, 0.0);
        assert_eq!(write_3mf(&[alone("a", &a)], None).unwrap(), write_3mf(&[alone("a", &a)], None).unwrap());
        let described = write_3mf(&[alone("a", &a)], Some("written over <checks> & a reason")).unwrap();
        assert_ne!(described, write_3mf(&[alone("a", &a)], None).unwrap(), "the note is in the package");
    }

    /// A keychain's base and its stripe print as one object, a lid as another;
    /// each part names its colour, and two parts of one colour share it.
    #[test]
    fn bodies_printed_together_are_one_object_of_coloured_parts() {
        let (base, stripe, logo, lid) = (cube(10.0, 0.0), cube(2.0, 0.0), cube(1.0, 3.0), cube(4.0, 20.0));
        let black = Some([0x20, 0x20, 0x20]);
        let green = Some([0x3c, 0xb0, 0x43]);
        let tag = Object {
            name: "tag",
            parts: vec![
                Part { name: "base", mesh: &base, color: black },
                Part { name: "stripe", mesh: &stripe, color: green },
                Part { name: "logo", mesh: &logo, color: green },
            ],
            pose: None,
        };
        let bytes = write_3mf(&[tag, alone("lid", &lid)], None).unwrap();
        let model = String::from_utf8(unzip(&bytes)[2].1.clone()).unwrap();

        assert!(model.contains(&format!("xmlns:m=\"{MATERIALS}\"")));
        assert!(model.contains("<m:colorgroup id=\"1\"><m:color color=\"#202020\"/></m:colorgroup>\n<m:colorgroup id=\"2\"><m:color color=\"#3CB043\"/></m:colorgroup>"), "{model}");
        let objects: Vec<&str> = model.split("<object ").skip(1).collect();
        let names: Vec<String> = objects.iter().map(|o| attr(o, "name")).collect();
        assert_eq!(names, ["base", "stripe", "logo", "tag", "lid"]);
        assert_eq!([attr(objects[0], "pid"), attr(objects[1], "pid"), attr(objects[2], "pid")], ["1", "2", "2"]);
        assert!(!objects[4].contains("pid="), "a body with no colour names none");
        assert!(objects[3].contains("<components><component objectid=\"3\"/><component objectid=\"4\"/><component objectid=\"5\"/></components>"));
        assert!(model.contains("<build><item objectid=\"6\"/><item objectid=\"7\"/></build>"), "the parts are reached through their object only");
    }

    /// Core specification 3.4, 4 and 4.1; that a mesh faces out is held by the volumes read back above.
    #[test]
    fn a_strict_reader_finds_every_reference_and_a_closed_mesh() {
        let (base, stripe, lid) = (cube(10.0, 0.0), cube(2.0, 0.0), cube(4.0, 20.0));
        let red = Some([0xff, 0, 0]);
        let tag = Object {
            name: "tag",
            parts: vec![Part { name: "base", mesh: &base, color: red }, Part { name: "stripe", mesh: &stripe, color: Some([0, 0, 0xff]) }],
            pose: None,
        };
        let bytes = write_3mf(&[alone("lid", &lid), tag], Some("a note")).unwrap();
        let model = String::from_utf8(unzip(&bytes)[2].1.clone()).unwrap();

        let mut groups: Vec<String> = Vec::new();
        let mut objects: Vec<String> = Vec::new();
        for tag in model.split('<').skip(1) {
            let known = |ids: &[String], name: &str| assert!(ids.contains(&attr(tag, name)), "<{tag} comes before what it names");
            match tag.split([' ', '>']).next().unwrap() {
                "m:colorgroup" => groups.push(attr(tag, "id")),
                "object" => {
                    if tag.contains(" pid=") {
                        known(&groups, "pid");
                    }
                    objects.push(attr(tag, "id"));
                }
                "component" | "item" => known(&objects, "objectid"),
                _ => {}
            }
        }
        let ids: std::collections::HashSet<&String> = groups.iter().chain(&objects).collect();
        assert_eq!((ids.len(), groups.len(), objects.len()), (6, 2, 4));

        for object in model.split("<object ").skip(1) {
            if object.contains("<components>") {
                assert!(!object.contains("pid="), "{object}");
                continue;
            }
            let edges: Vec<[String; 2]> = object
                .split("<triangle ")
                .skip(1)
                .flat_map(|t| [["v1", "v2"], ["v2", "v3"], ["v3", "v1"]].map(|ends| ends.map(|v| attr(t, v))))
                .collect();
            assert_eq!(edges.len(), 36);
            for [a, b] in &edges {
                let runs = |from: &String, to: &String| edges.iter().filter(|[p, q]| p == from && q == to).count();
                assert_eq!((runs(a, b), runs(b, a)), (1, 1), "the edge from {a} to {b}");
            }
        }
    }

    #[test]
    fn a_name_in_any_script_and_with_any_character_leaves_the_file_readable() {
        let a = cube(3.0, 0.0);
        let bytes = write_3mf(&[alone("Крышка 蓋 🙂\tM3\n\u{7}\u{ffff}", &a)], Some("bell \u{7}")).unwrap();
        let model = String::from_utf8(unzip(&bytes)[2].1.clone()).unwrap();
        assert!(model.contains("name=\"Крышка 蓋 🙂\tM3\n\u{fffd}\u{fffd}\""), "{model}");
        assert!(model.contains("<metadata name=\"Description\">bell \u{fffd}\nMade with ParCAD, parcad.dev</metadata>"), "{model}");
        assert!(model.contains(" xml:lang=\"und\""), "no one said which language the names are in");
    }

    #[test]
    fn a_file_with_no_colour_names_no_materials_extension() {
        let a = cube(3.0, 0.0);
        let model = String::from_utf8(unzip(&write_3mf(&[alone("a", &a)], None).unwrap())[2].1.clone()).unwrap();
        assert!(!model.contains("xmlns:m=") && !model.contains("colorgroup"));
        assert!(model.contains("<metadata name=\"Description\">Made with ParCAD, parcad.dev</metadata>"), "{model}");
    }

    #[test]
    fn a_collapsed_triangle_is_refused_by_name() {
        let mut a = cube(3.0, 0.0);
        a.triangles[0] = [1, 1, 2];
        let err = write_3mf(&[alone("peg", &a)], None).unwrap_err().to_string();
        assert!(err.contains("\"peg\"") && err.contains("weld"), "{err}");
    }

    #[test]
    fn an_object_stood_on_the_bed_carries_its_turn_and_move() {
        let a = cube(3.0, 0.0);
        // Turned over about x, then 40 along x and 28 up.
        let pose = [1.0, 0.0, 0.0, 40.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 28.0, 0.0, 0.0, 0.0, 1.0];
        let lid = Object { pose: Some(pose), ..alone("lid", &a) };
        let model = String::from_utf8(unzip(&write_3mf(&[alone("base", &a), lid], None).unwrap())[2].1.clone()).unwrap();
        assert!(model.contains("<build><item objectid=\"1\"/><item objectid=\"2\" transform=\"1 0 0 0 -1 0 0 0 -1 40 0 28\"/></build>"), "{model}");
    }
}
