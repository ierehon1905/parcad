//! A CFF font reads as cubic controls, and traces the curves its TrueType
//! original does: `eval/scripts/cubic-fixture.otf` is Overpass's own glyphs,
//! each quadratic raised to the cubic of the same curve (app/fonts/cubic-fixture.py).

use std::path::Path;

fn read(path: &str) -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path)).expect(path)
}

const WORD: &str = "AVo10 ";

/// A glyph line's advance, stroke and the area its contours enclose, material
/// minus holes, from every curve cut into 4096 chords.
fn measured(line: &str) -> (f64, f64, f64, usize, usize) {
    let mut parts = line[line.chars().next().unwrap().len_utf8()..].split('|');
    let head: Vec<f64> = parts.next().unwrap().split(' ').map(|n| n.parse().unwrap()).collect();
    let (mut area, mut quads, mut cubics) = (0.0, 0, 0);
    for contour in parts {
        let (depth, points) = contour.split_once(':').unwrap();
        let points: Vec<(char, f64, f64)> = points
            .split(' ')
            .map(|token| {
                let mark = token.chars().next().unwrap();
                let xy = if mark == '~' || mark == '^' { &token[1..] } else { token };
                let (x, y) = xy.split_once(',').unwrap();
                (mark, x.parse().unwrap(), y.parse().unwrap())
            })
            .collect();
        let n = points.len();
        let mut chords = Vec::new();
        for i in 0..n {
            let (mark, x, y) = points[i];
            if mark == '~' || mark == '^' {
                continue;
            }
            let controls: Vec<(f64, f64)> = (1..)
                .map(|k| points[(i + k) % n])
                .take_while(|p| p.0 == '~' || p.0 == '^')
                .map(|p| (p.1, p.2))
                .collect();
            quads += usize::from(controls.len() == 1);
            cubics += usize::from(controls.len() == 2);
            let end = points[(i + controls.len() + 1) % n];
            let mut poles = vec![(x, y)];
            poles.extend(&controls);
            poles.push((end.1, end.2));
            for s in 0..4096 {
                let t = s as f64 / 4096.0;
                // de Casteljau, whatever the degree.
                let mut row = poles.clone();
                while row.len() > 1 {
                    row = row.windows(2).map(|w| (w[0].0 + t * (w[1].0 - w[0].0), w[0].1 + t * (w[1].1 - w[0].1))).collect();
                }
                chords.push(row[0]);
            }
        }
        let signed: f64 = (0..chords.len())
            .map(|i| {
                let (a, b) = (chords[i], chords[(i + 1) % chords.len()]);
                a.0 * b.1 - b.0 * a.1
            })
            .sum::<f64>()
            / 2.0;
        area += if depth.parse::<usize>().unwrap() % 2 == 0 { signed.abs() } else { -signed.abs() };
    }
    (head[0], head[1], area, quads, cubics)
}

#[test]
fn a_cff_font_traces_the_curves_of_its_truetype_original() {
    let cubic = parcad_font::table(&read("eval/scripts/cubic-fixture.otf"), WORD).expect("the fixture reads");
    let quadratic = parcad_font::table(&read("app/fonts/Overpass-SemiBold.ttf"), WORD).expect("Overpass reads");
    assert_eq!(cubic.missing, "");
    assert_eq!(cubic.overlapping, "");
    assert_eq!(cubic.font.cap_height, quadratic.font.cap_height);
    assert_eq!(cubic.font.units_per_em, quadratic.font.units_per_em);
    assert_eq!(cubic.kerning, quadratic.kerning, "GPOS kerning came along");
    assert!(!cubic.kerning.pairs.is_empty(), "A and V kern");
    for (c, q) in cubic.glyphs.iter().zip(&quadratic.glyphs) {
        let (c_advance, c_stroke, c_area, c_quads, c_cubics) = measured(c);
        let (q_advance, q_stroke, q_area, q_quads, _) = measured(q);
        assert_eq!(c_advance, q_advance, "{c}");
        assert_eq!(c_quads, 0, "a CFF glyph has no quadratic: {c}");
        assert_eq!(c_cubics, q_quads, "one cubic for each quadratic: {c}");
        assert!((c_area - q_area).abs() <= 1e-6 * q_area.max(1.0), "{c}: area {c_area} against {q_area}");
        assert!((c_stroke - q_stroke).abs() <= 2.0, "{c}: stroke {c_stroke} against {q_stroke}");
    }
}

#[test]
fn refuses_what_is_not_a_font() {
    let error = parcad_font::table(b"<svg/>", "A").unwrap_err();
    assert!(error.contains("not a TrueType or OpenType font"), "{error}");
}

#[test]
fn says_which_characters_it_has_no_glyph_for() {
    let table = parcad_font::table(&read("eval/scripts/cubic-fixture.otf"), "AxÖ").unwrap();
    assert_eq!(table.missing, "xÖ");
    assert_eq!(table.glyphs.len(), 1);
}
