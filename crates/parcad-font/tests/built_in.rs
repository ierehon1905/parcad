//! The reader against the table `app/fonts/glyph-table.ts` generated from the
//! same font: every glyph line, the metrics and the kerning, byte for byte.
//! The two measure strokes with one disk, so a drift in either shows here.

use std::path::Path;

fn repo(path: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path)
}

/// The value of `export const NAME ... = <json>;` or the array literal after it.
fn exported<'a>(source: &'a str, name: &str) -> &'a str {
    let start = source.find(&format!("export const {name}")).unwrap_or_else(|| panic!("glyphs.ts exports {name}"));
    let rest = &source[start..];
    let eq = rest.find("= ").expect("an initialiser") + 2;
    &rest[eq..]
}

#[test]
fn reads_overpass_as_the_generated_table_has_it() {
    let source = std::fs::read_to_string(repo("app/src/glyphs.ts")).expect("app/src/glyphs.ts");
    let glyphs: Vec<String> = exported(&source, "GLYPHS")
        .lines()
        .skip(1)
        .take_while(|line| !line.starts_with("];"))
        .map(|line| serde_json::from_str(line.trim().trim_end_matches(',')).expect("a glyph line is a JSON string"))
        .collect();
    let missing: String = serde_json::from_str(exported(&source, "MISSING").split(';').next().unwrap()).unwrap();
    let characters: String = glyphs.iter().map(|g| g.chars().next().unwrap()).chain(missing.chars()).collect();

    let bytes = std::fs::read(repo("app/fonts/Overpass-SemiBold.ttf")).expect("the built-in font");
    let table = parcad_font::table(&bytes, &characters).expect("Overpass reads");

    let differ: Vec<String> = glyphs
        .iter()
        .zip(&table.glyphs)
        .filter(|(want, got)| want != got)
        .map(|(want, got)| format!("\n  want {want}\n  got  {got}"))
        .take(5)
        .collect();
    assert!(differ.is_empty(), "glyph lines differ:{}", differ.join(""));
    assert_eq!(table.glyphs.len(), glyphs.len());
    assert_eq!(table.missing, missing);
    assert_eq!(table.overlapping, "", "the built-in font was cut with overlaps removed");

    let font: serde_json::Value = serde_json::from_str(exported(&source, "FONT").split(" as const").next().unwrap()).unwrap();
    for key in ["unitsPerEm", "capHeight", "xHeight", "ascender", "descender", "lineGap"] {
        assert_eq!(serde_json::to_value(&table.font).unwrap()[key], font[key], "FONT.{key}");
    }

    let kerning = exported(&source, "KERNING");
    let field = |name: &str| -> serde_json::Value {
        let at = kerning.find(&format!("  {name}: ")).unwrap() + name.len() + 4;
        serde_json::from_str(kerning[at..].split(" as ").next().unwrap()).unwrap()
    };
    assert_eq!(serde_json::to_value(&table.kerning.left).unwrap(), field("left"));
    assert_eq!(serde_json::to_value(&table.kerning.right).unwrap(), field("right"));
    assert_eq!(serde_json::to_value(&table.kerning.pairs).unwrap(), field("pairs"));
}
