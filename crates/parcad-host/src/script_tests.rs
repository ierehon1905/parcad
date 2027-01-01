use super::*;

/// `GRAPH_FEATURES` in features.ts and `envelope::FEATURES` are one list kept
/// in two languages: every id the DSL can stamp is one this host reads,
/// and every id the host reads is one the DSL stamps when it is used.
#[test]
fn every_graph_feature_is_stamped_and_read() {
    let triangle = "[[0, 0], [10, 0], [0, 10]]";
    let cases = [
        ("section-curves", "return extrude([[0, 0], [10, 0], { through: [7.07, 7.07] }, [0, 10]], 2);".to_owned()),
        (
            "fitted-sections",
            "const p = []; for (let i = 0; i < 12; i++) { const a = i * Math.PI / 6; p.push([5 * Math.cos(a), 5 * Math.sin(a)]); }\n\
             return extrude([{ fit: p, tolerance: 0.01 }], 2);"
                .to_owned(),
        ),
        ("inset-sections", format!("return extrude(inset({triangle}, 1), 2);")),
        ("sweep-spline", "return pipe({ spline: [[0, 0, 0], [30, 20, 0], [60, 0, 0]] }, 4);".to_owned()),
        ("loft-point", format!("return loft([{{ z: 0, outline: {triangle} }}, {{ z: 10, point: [3, 3] }}]);")),
        (
            "bspline-knots",
            "return extrude([[0, 0], { bspline: [[3, 5], [7, 5]], degree: 3, knots: [0, 0, 0, 0, 1, 1, 1, 1] }, [10, 0], [5, -5]], 2);"
                .to_owned(),
        ),
        (
            "held-curves",
            "return extrude([{ curve: (t) => [5 * Math.cos(t), 5 * Math.sin(t)], from: 0, to: Math.PI, tolerance: 0.01 }], 2);"
                .to_owned(),
        ),
        (
            "loft-wall",
            "const ring = (r) => { const p = []; for (let i = 0; i < 24; i++) { const a = i * Math.PI / 12; p.push([r * Math.cos(a), r * Math.sin(a)]); } return [{ fit: p, tolerance: 0.01 }]; };\n\
             return loft([{ z: 0, outline: ring(20) }, { z: 30, outline: ring(15) }], { wall: 2 });"
                .to_owned(),
        ),
        (
            "surfaces",
            "return surfaceExtrude([[0, 0], { through: [5, 3] }, [10, 0]], 5).thicken(1);".to_owned(),
        ),
        (
            "expect-range",
            "return box(10, 10, 10).edges(\"|Z\").expect({ atLeast: 1 }).fillet(1);".to_owned(),
        ),
        (
            "part-checks",
            "return { top: box(10, 10, 2), stack: cylinder(3, 5).at(0, 0, 4), checks: [{ clear: [\"top\", \"stack\"], atLeast: 0.2 }] };"
                .to_owned(),
        ),
        (
            "reference-bodies",
            "return { top: box(10, 10, 2), stack: cylinder(3, 5).at(0, 0, 4).reference() };".to_owned(),
        ),
        (
            "print-orientation",
            "return { top: box(10, 10, 2).printedUp(\"-z\"), base: box(10, 10, 5).at(0, 0, -4) };".to_owned(),
        ),
        (
            "part-brief",
            "brief({ envelope: [95, 70, 16], budgetCm3: 12 });\nreturn box(10, 10, 10);".to_owned(),
        ),
        (
            "printer-bed",
            "brief({ printer: { name: \"Voron 2.4\", bed: [300, 300, 280] } });\nreturn box(10, 10, 10);".to_owned(),
        ),
        (
            "query-not",
            "return box(10, 10, 10).fillet(1, { dihedral: \"convex\", not: { parallel: \"z\" } });".to_owned(),
        ),
        (
            "request-checks",
            "return { plate: box(80, 50, 6), checks: [{ holes: { diameter: 6, count: 4 } }] };".to_owned(),
        ),
        (
            "motion-checks",
            "return { base: box(40, 40, 5), lid: box(40, 40, 3).at(0, -42, 1.5), checks: [{ turns: { body: \"lid\", about: \"x\", at: [0, -21, 3], degrees: [0, 180] }, clearOf: [\"base\"], atLeast: 0.5 }] };"
                .to_owned(),
        ),
        (
            "mechanism",
            "return { base: box(40, 40, 5), lever: box(30, 6, 4).at(15, 0, 10), slider: box(6, 6, 6).at(34, 0, 3), \
             mechanism: { lever: { turns: { about: \"y\", at: [0, 0, 10], degrees: [0, -18] } }, slider: { slides: { along: \"x\", mm: [0, 5] } } }, \
             checks: [{ moves: \"all\", atLeast: 0.3 }] };"
                .to_owned(),
        ),
        (
            "named-movements",
            "return { base: box(40, 40, 5), left: box(6, 6, 6).at(-10, 0, 8), right: box(6, 6, 6).at(10, 0, 8), \
             mechanism: { \"left key\": { left: { slides: { along: \"-z\", mm: [0, 2] } } }, right: { right: { slides: { along: \"-z\", mm: [0, 2] } } } }, \
             checks: [{ moves: \"all\", atLeast: 0.3 }] };"
                .to_owned(),
        ),
        ("shell-corners", "return box(10, 10, 10).shell(1, { corners: \"sharp\" });".to_owned()),
        ("inset-past-axis", "return revolve([[0, 0], [10, 0], [10, 20], [0, 20]], { wall: 1 });".to_owned()),
        (
            "body-process",
            "return { top: box(10, 10, 2).made(sheet(2)), magnet: cylinder(3, 2).at(0, 0, 2).bought(\"magnet\") };".to_owned(),
        ),
        (
            "bridge-holes",
            "return box(20, 20, 8).at(0, 0, 4).cut(cylinder(3.25, 3.5).at(0, 0, 1.75), cylinder(1.7, 10).at(0, 0, 4)).bridgeHoles();".to_owned(),
        ),
        ("overhang-angle", "brief({ overhangFromBedDeg: 30 });\nreturn box(10, 10, 10);".to_owned()),
        ("accepted-supports", "brief({ supports: true });\nreturn box(10, 10, 10);".to_owned()),
        (
            "teardrop-holes",
            "return box(20, 12, 16).at(0, 0, 8).cut(cylinder(2.25, 22).rotate(\"y\", 90).at(0, 0, 8)).teardropHoles();".to_owned(),
        ),
        (
            "split-at",
            "const [under, over] = union(box(6, 6, 20).at(-12, 0, 10), box(6, 6, 20).at(12, 0, 10), box(30, 6, 4).at(0, 0, 22)).splitAt(20); const [left, right] = under.pieces(2); return { over, left, right };".to_owned(),
        ),
        ("chamfer-legs", "return box(20, 20, 6).at(0, 0, 3).edges(\"<Z\").chamfer(1.2, { face: \"-z\", other: 0.4 });".to_owned()),
        (
            "stated-asymmetry",
            "brief({ asymmetric: \"the left screw clears the cable\" });\nreturn box(10, 10, 10);".to_owned(),
        ),
        (
            "teardrop-holes-on",
            "return box(20, 12, 16).at(0, 0, 8).cut(cylinder(2.25, 22).rotate(\"y\", 90).at(0, 0, 8).tag(\"pin\")).teardropHoles({ on: \"pin\" });".to_owned(),
        ),
        (
            "bridge-holes-on",
            "return box(20, 20, 8).at(0, 0, 4).cut(cylinder(3.25, 3.5).at(0, 0, 1.75), cylinder(1.7, 10).at(0, 0, 4).tag(\"bolt\")).bridgeHoles({ on: \"bolt\" });".to_owned(),
        ),
        ("anchors", "const b = box(10, 10, 10); return b.anchor(\"top\", b.face(\"+z\"));".to_owned()),
        (
            "printed-together",
            "return { keychain: printedTogether({ base: box(20, 20, 2), logo: box(8, 8, 1).at(0, 0, 1.5) }) };".to_owned(),
        ),
        (
            "selector-v2",
            "return box(20, 20, 10).edges({ any: [{ parallel: \"x\" }, { parallel: \"y\" }], at: { z: \"max\" } }).fillet(1);".to_owned(),
        ),
        (
            "face-selectors",
            "return box(20, 20, 10).faces({ facing: \"+z\" }).expect({ count: 1 }).edges().fillet(1);".to_owned(),
        ),
        (
            "shell-open-faces",
            "const b = box(20, 20, 10); return b.shell(2, { open: b.faces({ facing: \"+z\" }).expect({ count: 1 }) });".to_owned(),
        ),
        (
            "frame-ref",
            "const p = box(40, 30, 10).cut(box(20, 14, 6).at(0, 0, 4).tag(\"pocket\")); return p.union(cylinder(3, 5).in(p.faces({ on: \"pocket\", facing: \"+z\" }).frame(), \"bottom\"));".to_owned(),
        ),
        ("split-seam", "const [left, right] = box(60, 20, 6).splitAt(0, { up: \"x\", seam: \"puzzle\" }); return { left, right };".to_owned()),
        ("loose-pins", "const [lower, upper, pin] = box(40, 40, 60).splitAt(0, { pins: 1 }); return { lower, upper, pin };".to_owned()),
        ("cut-marks", "const [lower, upper] = box(40, 40, 60).splitAt(0, { mark: true }); return { lower, upper };".to_owned()),
        ("body-groups", "return { base: box(20, 20, 4), display: { ring: box(8, 8, 4).at(20, 0, 0) } };".to_owned()),
        ("drop-in", "return dropIn({ body: box(40, 40, 10), coat: box(10, 10, 4).at(0, 0, 3) });".to_owned()),
        (
            "extrude-holes",
            "return extrude({ outer: [[-20, -15], [20, -15], [20, 15], [-20, 15]], holes: [[[-5, -5], [5, -5], [5, 5], [-5, 5]]] }, 4);".to_owned(),
        ),
        (
            "composable-groups",
            "return group({ pcb: box(40, 25, 1.6), usb: box(9, 7.5, 3.2).at(16, 0, 2.4) }).at(0, 0, 5);".to_owned(),
        ),
        (
            "frame-aim",
            "const a = box(10, 10, 10).cut(cylinder(2, 12)); const b = box(10, 10, 10).at(30, 0, 10); return a.union(cylinder(2, 30).in(a.faces({ facing: \"+z\" }).frame().toward(b.face(\"+z\")), \"bottom\"));".to_owned(),
        ),
        (
            "mate-options",
            "const base = box(40, 30, 10).cut(cylinder(2, 12)); const cap = box(20, 20, 4); return { base, cap: cap.mate(cap.face(\"+z\"), base.faces({ facing: \"+z\" }).frame(), { flush: true, gap: 0.5, turn: 90 }) };".to_owned(),
        ),
        (
            "select-body",
            "const [under] = union(box(6, 6, 20).at(-12, 0, 10), box(6, 6, 20).at(12, 0, 10), box(30, 6, 4).at(0, 0, 22)).splitAt(20); return under.piece({ at: \"+x\" });".to_owned(),
        ),
        (
            "hole-sections",
            "return { plate: box(20, 20, 6).cut(box(5, 8, 10)), checks: [{ holes: { across: [5, 8] } }] };".to_owned(),
        ),
        (
            "widest-gap",
            "return { hub: box(20, 20, 6).cut(cylinder(3.1, 10)), pin: cylinder(3, 20), checks: [{ clear: [\"hub\", \"pin\"], atMost: 0.2 }] };".to_owned(),
        ),
        ("outset-sections", format!("return extrude(outset({triangle}, 1), 2);")),
    ];
    let stamped: Vec<&str> = cases.iter().map(|(id, _)| *id).collect();
    assert_eq!(stamped, parcad_core::envelope::FEATURES, "the host's feature list and this table differ");
    for (id, source) in &cases {
        let graph = build_graph(source).unwrap_or_else(|e| panic!("{id}: {e}"));
        let requires: Vec<&str> = graph["requires"]
            .as_array()
            .unwrap_or_else(|| panic!("{id}: the graph requires nothing: {graph}"))
            .iter()
            .filter_map(|r| r["feature"].as_str())
            .collect();
        assert!(requires.contains(id), "{id} was not stamped: {requires:?}");
        parcad_core::envelope::parse_doc(graph.clone()).unwrap_or_else(|e| panic!("{id}: {e}"));
    }
    let plain = build_graph(&format!("return extrude({triangle}, 2).cut(box(1, 1, 9));")).unwrap();
    assert!(plain.get("requires").is_none(), "a graph using nothing new requires nothing: {plain}");
}

/// `note()` is the one channel out of the sandbox for a number the
/// script computed: kept beside the graph, capped with the excess
/// counted, and never on the graph itself.
#[test]
fn notes_come_back_beside_the_graph_and_truncate_with_a_count() {
    let script = "note(\"mouth 2€\", 23.75);\nnote(\"mouths\", [13.85, 15.05]);\nnote(\"finish\", \"PETG\");\nreturn box(10, 10, 10);";
    let built = build(script).expect("builds");
    let notes = built.notes.as_ref().expect("noted");
    assert_eq!(notes.source, "from the script, not measured");
    let values: Vec<(&str, &serde_json::Value)> = notes.values.iter().map(|n| (n.label.as_str(), &n.value)).collect();
    assert_eq!(
        values,
        [
            ("mouth 2€", &serde_json::json!(23.75)),
            ("mouths", &serde_json::json!([13.85, 15.05])),
            ("finish", &serde_json::json!("PETG")),
        ]
    );
    assert_eq!(notes.dropped, 0);
    assert!(built.graph.get("notes").is_none(), "a note is not part of the graph");
    assert!(build("return box(1, 1, 1);").expect("builds").notes.is_none(), "nothing noted, nothing carried");

    let many = "for (let i = 0; i < 50; i++) note(`n${i}`, i);\nreturn box(1, 1, 1);";
    let notes = build(many).expect("builds").notes.expect("noted");
    assert_eq!((notes.values.len(), notes.dropped), (40, 10));
    let long = "note(\"a\", \"x\".repeat(1990));\nnote(\"b\", \"y\".repeat(100));\nnote(\"c\", 1);\nreturn box(1, 1, 1);";
    let notes = build(long).expect("builds").notes.expect("noted");
    let labels: Vec<&str> = notes.values.iter().map(|n| n.label.as_str()).collect();
    assert_eq!((labels, notes.dropped), (vec!["a", "c"], 1), "the cap is on characters, and a short note still fits after a long one is dropped");
    let error = build("note(3, 4); return box(1, 1, 1);").err().expect("refused");
    assert!(error.contains("note() takes a label first"), "{error}");
    let error = build("note(\"x\", { y: 1 }); return box(1, 1, 1);").err().expect("refused");
    assert!(error.contains("takes a finite number, a string or a list of numbers"), "{error}");
    // A run that threw leaves nothing for the next run to pick up.
    build("note(\"stale\", 1); throw new Error(\"no\");").err().expect("threw");
    assert!(build("return box(2, 2, 2);").expect("builds").notes.is_none());
}

/// The claim this module exists to make. Asserted rather than described,
/// because "there is no filesystem in there" is exactly the kind of belief
/// that survives being false.
#[test]
fn the_realm_has_nothing_worth_reaching() {
    for name in [
        "fetch",
        "require",
        "process",
        "globalThis.process",
        "XMLHttpRequest",
        "WebSocket",
        "importScripts",
        "console",
        "window",
        "document",
        "localStorage",
        "__TAURI__",
        "__TAURI_INTERNALS__",
        "Deno",
        "Bun",
    ] {
        let source = format!("return typeof ({name}) !== 'undefined' ? box(1,1,1) : 0;");
        let error =
            build_graph(&source).expect_err(&format!("{name} is reachable in the sandbox"));
        // Reaching a *missing* global throws a ReferenceError; the script
        // failing to return a shape means the typeof was "undefined".
        assert!(
            error.contains("must return a shape"),
            "{name}: unexpected failure {error}"
        );
    }
}

#[test]
fn a_script_builds_the_same_graph_the_editor_would() {
    let graph = build_graph(
        "const plate = box(80, 60, 8).tag(\"plate\");\n\
         const hole = cylinder(3, 40);\n\
         return plate.cut(hole);",
    )
    .expect("the script should build");

    assert_eq!(graph["units"], "mm");
    let tags: Vec<_> = graph["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|n| n.get("tag").and_then(|t| t.as_str()))
        .collect();
    assert!(tags.contains(&"plate"), "graph lost its tags: {graph}");
}

#[test]
fn an_endless_script_is_stopped_rather_than_waited_for() {
    let error = build_graph("while (true) {}").expect_err("an endless loop should be stopped");
    assert!(
        error.contains("whole work budget of 600000000 steps")
            && error.contains("scriptBudget(4)")
            && error.contains("unbounded loop"),
        "unhelpful refusal: {error}"
    );
}

/// The point of counting: the same source takes the same number of steps
/// on every run, so it passes or fails the same way however busy the machine.
#[test]
fn work_is_counted_the_same_on_every_run() {
    let script = "let s = 0;\nfor (let i = 0; i < 2000000; i++) s += Math.sqrt(i);\nreturn box(1, 1, 1);";
    let fresh = || run(script, None, &Arc::new(Meter::new(BACKSTOP, MAX_BACKSTOP, None, BTreeMap::new()))).expect("builds").0.work_steps;
    let first = fresh();
    assert!(first >= 2_000_000, "{first}");
    for _ in 0..3 {
        assert_eq!(fresh(), first);
    }
    assert_eq!(build("return box(1, 1, 1);").expect("builds").work_steps, 0);
}

/// Past the default only with `scriptBudget`, which the source carries, so
/// every route that builds the part agrees; a caller's clock cannot buy work.
#[test]
fn a_script_asks_for_more_work_in_its_own_source() {
    let heavy = "for (let i = 0; i < 400000000; i++) {}\nreturn box(1, 1, 1);";
    let Err(error) = build_within(heavy, Duration::from_secs(600)) else {
        panic!("past the default budget");
    };
    assert!(error.contains("1x the default"), "{error}");
}

#[test]
fn a_raised_budget_covers_the_work_past_the_default() {
    let heavy = "for (let i = 0; i < 400000000; i++) {}\nreturn box(1, 1, 1);";
    let used = build(&format!("scriptBudget(2);\n{heavy}")).expect("a raised budget covers it").work_steps;
    assert!(used > WORK_STEPS && used <= 2 * WORK_STEPS, "{used}");
}

#[test]
fn a_budget_past_the_most_is_refused() {
    let refused = build_graph("scriptBudget(11);\nreturn box(1, 1, 1);").expect_err("past the most");
    assert!(refused.contains("from 1 to 10") && refused.contains("at line 1"), "{refused}");
    let meter = Meter::new(BACKSTOP, MAX_BACKSTOP, None, BTreeMap::new());
    meter.allow(1000);
    assert_eq!(meter.multiple(), u64::from(MAX_WORK_MULTIPLE));
}

/// The editor runs the helpers' JavaScript twins; the sandbox runs Rust.
/// A part must be the same part in both, so the answers must match to the bit.
#[test]
fn native_helpers_give_the_same_bits_as_their_javascript() {
    let script = r#"
let s = 7;
const rand = () => ((s = (s * 1664525 + 1013904223) >>> 0) / 4294967296);
const n = 100;
const noise = Array.from({ length: n }, () => 1 + 0.1 * (rand() - 0.5));
const ring = Array.from({ length: 180 }, (_, i) => {
  const t = (2 * Math.PI * i) / 180;
  return [30 * Math.sin(t) + rand(), 15 * Math.sin(2 * t) + rand()];
});
const run = () => [
  simulateReactionDiffusion({ model: "gierer-meinhardt", size: n, a: noise, b: noise.map((v) => 2 - v),
diffusion: [0.3, 60], dt: 0.2 / 60, steps: 3000, kappa: 0.05, decay: [1, 1.2], source: [0.01, 0] }),
  simulateReactionDiffusion({ model: "gray-scott", size: [10, 10], a: noise, b: noise.map((v) => (v - 0.9) * 2),
diffusion: [0.2, 0.1], dt: 1, steps: 200, feed: 0.037, kill: 0.06 }),
  outlineCrossings(ring),
  outlineGaps(ring, { ignoreWithin: 5 }),
  outlineGaps(ring, { ignoreWithin: 0, upTo: 4 }),
];
const native = run();
const saved = globalThis.__parcadNative;
globalThis.__parcadNative = undefined;
const script = run();
globalThis.__parcadNative = saved;
const flat = (v) => JSON.stringify(v, (_, x) => (typeof x === "number" ? [x].map(String)[0] + ":" + Object.is(x, -0) : x));
if (flat(native) !== flat(script)) throw new Error("native and script disagree");
if (native[2].length === 0) throw new Error("the test outline should cross itself");
return box(1, 1, 1);
"#;
    build(script).expect("both routes agree");
}

#[test]
fn native_work_is_charged_and_cannot_be_caught() {
    let cheap = "simulateReactionDiffusion({ model: 'gray-scott', size: 100, a: Array(100).fill(1), \
                 b: Array(100).fill(0), diffusion: [0.2, 0.1], dt: 1, steps: 1000, feed: 0.03, kill: 0.06 });\n\
                 return box(1, 1, 1);";
    let used = build(cheap).expect("builds").work_steps;
    assert!((100_000..200_000).contains(&used), "{used}");

    let spent = "try {\n  simulateReactionDiffusion({ model: 'gray-scott', size: 100, a: Array(100).fill(1), \
                 b: Array(100).fill(0), diffusion: [0.2, 0.1], dt: 1, steps: 7000000, feed: 0.03, kill: 0.06 });\n\
                 } catch (e) {}\nreturn box(1, 1, 1);";
    let started = Instant::now();
    let error = build_graph(spent).expect_err("past the budget, charged before it runs");
    assert!(started.elapsed() < Duration::from_secs(2), "the work ran: {:?}", started.elapsed());
    assert!(error.contains("whole work budget") && error.contains("scriptBudget(4)"), "{error}");
}

#[test]
fn the_same_source_is_run_once() {
    let script = "// the_same_source_is_run_once\nlet s = 0;\nfor (let i = 0; i < 3000000; i++) s += i;\nreturn box(1, 1, 1).at(s % 7, 0, 0);";
    let first = build(script).expect("builds");
    assert!(!first.reused);
    let started = Instant::now();
    let second = build(script).expect("builds");
    assert!(second.reused && started.elapsed() < Duration::from_millis(5), "{:?}", started.elapsed());
    assert_eq!(second.graph, first.graph);
    assert_eq!(second.work_steps, first.work_steps);

    let refused = "// kept too\nwhile (true) {}";
    let error = build_graph(refused).expect_err("over budget");
    let started = Instant::now();
    assert_eq!(build_graph(refused).expect_err("still over budget"), error);
    assert!(started.elapsed() < Duration::from_millis(5), "a budget refusal is a fact of the source");
}

/// A script that reads the clock or the random generator is not a function
/// of its source, so it is run again every time — and those still work.
#[test]
fn a_script_that_reads_the_clock_or_chance_is_never_reused() {
    for read in [
        "Math.random()",
        "Date.now()",
        "new Date().getTime()",
        "Date().length",
        "performance.now()",
        "performance.timeOrigin",
    ] {
        let script = format!("const x = {read};\nif (!(x > 0)) throw new Error('no value');\nreturn box(1, 1, 1);");
        build(&script).unwrap_or_else(|e| panic!("{read}: {e}"));
        assert!(!build(&script).expect("builds").reused, "{read} was reused");
    }
    let fixed = "class Day extends Date {}\n\
                 const d = new Day(2020, 0, 1);\n\
                 if (!(d instanceof Date) || new Date(0).getTime() !== 0 || Date.UTC(2020, 0) <= 0) throw new Error('Date broke');\n\
                 return box(1, 1, 1);";
    build(fixed).expect("a fixed date is ordinary");
    assert!(build(fixed).expect("builds").reused, "a fixed date is a function of the source");
}

#[test]
fn the_clock_backstop_names_itself() {
    let meter = Meter::new(BACKSTOP, MAX_BACKSTOP, None, BTreeMap::new());
    assert!(!meter.poll());
    meter.backstop_ms.store(0, Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(2));
    assert!(meter.poll());
    let refusal = meter.refusal().expect("stopped");
    assert!(refusal.contains("by the clock") && refusal.contains("timeout_s"), "{refusal}");
}

#[test]
fn a_script_that_returns_nothing_is_told_what_to_write() {
    let error = build_graph("const a = box(1,1,1);").expect_err("no shape was returned");
    assert!(
        error.contains("return body.cut(hole)"),
        "unhelpful refusal: {error}"
    );
}

/// The line arithmetic depends on how QuickJS wraps `new Function`; this
/// goes red if that ever changes, rather than every line being off by one.
#[test]
fn an_error_names_the_line_of_the_script_that_caused_it() {
    let threw = build_graph("const a = 1;\nconst b = 2;\nnope();\nreturn box(1,1,1);")
        .expect_err("nope is not defined");
    assert!(threw.contains("at line 3:") && threw.contains("3 | nope();"), "{threw}");

    let refused = build_graph("const a = 1;\n\nreturn box(1,1,1).fillet(1, {});")
        .expect_err("an empty edge query");
    assert!(refused.contains("at line 3:"), "a DSL refusal points at the calling line: {refused}");

    let unparsed = build_graph("const a = 1;\nreturn box(1,1;").expect_err("does not parse");
    assert!(unparsed.contains("at line 2:"), "{unparsed}");
}

#[test]
fn a_kernel_message_is_told_which_line_made_each_node() {
    let script = build("const plate = box(80, 60, 8);\nconst hole = cylinder(3, 40);\n\nreturn plate.cut(hole).tag(\"body\");")
        .expect("builds");
    let located = script.locate("node 2 (body) subtracts node 1 (untagged), and node 9 (x)".into());
    assert_eq!(
        located,
        "node 2 (line 4, body) subtracts node 1 (line 2, untagged), and node 9 (x)"
    );
}

/// A part runs inside a block of its own, so its `const clearance` shadows
/// parcad's instead of failing to parse; the coin-holder session lost a
/// build to that, and every new export used to break saved parts the same
/// way. Reading parcad's `clearance` above the part's own is a
/// ReferenceError QuickJS words as "clearance is not initialized", with no
/// line, so the refusal names the declaration that hides it.
#[test]
fn a_part_may_name_a_local_after_a_builtin() {
    let built = build("const coin = 23.25;\nconst clearance = 0.6;\nreturn box(coin + clearance, 10, 10);")
        .expect("a local may shadow a DSL name");
    assert!(!built.graph.is_null());

    let error = build("const coin = 23.25;\nconst clearance = clearance(\"M5\");\nreturn box(10, 10, clearance);")
        .err()
        .expect("clearance is read before the script's own is set");
    // QuickJS puts no line on an uninitialised read, a plain variable's included.
    assert!(error.starts_with("the script threw"), "{error}");
    assert!(error.contains("This script declares its own `clearance`, which hides parcad's for the whole script"), "{error}");
}

/// `checks: [...]` as a statement is a label: the list is built and
/// dropped, and the part used to build with no checks and no word of it.
/// A Haiku 5.5 field run wrote it that way before `return part;`.
#[test]
fn checks_written_as_a_label_is_refused_with_the_fix() {
    let error = build("const part = box(10, 10, 10);\nchecks: [{ size: { is: [10, 10, 10] } }];\nreturn part;")
        .err()
        .expect("the label drops the checks");
    assert!(error.starts_with("`checks:` at line 2 is a JavaScript label"), "{error}");
    assert!(error.contains("return { bodies: { part }, checks: [...] }"), "{error}");

    let kept = build(
        "// checks: [1] in a comment, \"checks:\" in a string\nconst s = \"checks: [1]\";\nreturn {\n  part: box(10, 10, 10),\n  checks: [\n    { size: { is: [10, 10, 10] } },\n  ],\n};",
    )
    .expect("the key of the returned object is not a label");
    assert_eq!(kept.graph["checks"], serde_json::json!([{ "size": { "is": [10, 10, 10] } }]));
}

/// An error is read at the moment of need; the selector refusal names
/// the tool that parses one without building anything, and only here,
/// where that tool exists.
#[test]
fn a_selector_refusal_names_check_selector_with_the_selector() {
    let error = build("return box(20, 20, 20).edges(\">Z and not |Z\").fillet(1);")
        .err()
        .expect("not is not in the grammar");
    assert!(error.contains("invalid edge-selector term \"not |Z\""), "{error}");
    assert!(
        error.contains("check_selector with selector: \">Z and not |Z\" parses one without building anything."),
        "{error}"
    );
}

/// Overpass's own glyphs with CFF outlines (app/fonts/cubic-fixture.py).
const CUBIC_FIXTURE: &[u8] = include_bytes!("../../../eval/scripts/cubic-fixture.otf");

fn cubic_entries(graph: &serde_json::Value) -> usize {
    graph["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .filter_map(|node| node["profile"].as_array())
        .flatten()
        .filter(|entry| entry["bezier"].as_array().is_some_and(|poles| poles.len() == 2))
        .count()
}

#[test]
fn a_part_lays_out_the_font_in_its_own_folder_and_builds_again_when_the_file_changes() {
    crate::projects::tests::scoped(|root| {
        let script = "return text(\"AVo\", 10, 2, { font: \"Fixture.otf\" });";
        crate::projects::write("Labels/plate", script).expect("a scratch parts folder");
        let missing = build_in(script, Some("Labels/plate")).err().expect("no font in the folder yet");
        assert!(missing.contains("text's font \"Fixture.otf\" is not in"), "{missing}");
        assert!(missing.contains("put the .ttf or .otf file there"), "{missing}");

        std::fs::write(root.join("Labels/plate.parcad/Fixture.otf"), CUBIC_FIXTURE).expect("the font beside part.js");
        let built = build_in(script, Some("Labels/plate")).expect("builds once the font is there");
        assert!(!built.reused, "a font that was missing is read again");
        assert!(cubic_entries(&built.graph) > 0, "a CFF font's curves are cubic beziers");
        assert!(build_in(script, Some("Labels/plate")).expect("builds").reused, "the same file reuses the build");

        std::fs::write(root.join("Labels/plate.parcad/Fixture.otf"), b"<svg/>").expect("replaced");
        let broken = build_in(script, Some("Labels/plate")).err().expect("not a font any more");
        assert!(broken.contains("is not a TrueType or OpenType font"), "{broken}");

        std::fs::write(root.join("Labels/plate.parcad/Fixture.otf"), CUBIC_FIXTURE).expect("restored");
        let lacking = build_in("return text(\"AVx\", 10, 2, { font: \"Fixture.otf\" });", Some("Labels/plate"))
            .err()
            .expect("the fixture draws no x");
        assert!(lacking.contains("text has no glyph for \"x\" (U+0078) in Fixture.otf"), "{lacking}");

        let unsaved = build(script).err().expect("a script sent whole has no folder");
        assert!(unsaved.contains("this script is not a saved part"), "{unsaved}");
    });
}

#[test]
fn an_imported_part_reads_the_font_in_its_own_folder() {
    crate::projects::tests::scoped(|root| {
        crate::projects::write("Labels/tag", "return text(\"VA\", 6, 1, { font: \"Tag.otf\" });").expect("saved");
        std::fs::write(root.join("Labels/tag.parcad/Tag.otf"), CUBIC_FIXTURE).expect("the tag's own font");
        crate::projects::write("plate", "return box(40, 20, 3).union(importPart(\"Labels/tag\").at(0, 0, 2));").expect("saved");
        let built = build_in(&crate::projects::read("plate").unwrap(), Some("plate")).expect("the tag's font is beside the tag");
        assert!(cubic_entries(&built.graph) > 0);
    });
}

const SPACER: &str = "const p = partParams({ od: 8, height: 10 });\n\
                      note(\"height\", p.height);\n\
                      return cylinder(p.od / 2, p.height).tag(\"spacer\");";

#[test]
fn an_imported_part_takes_the_importer_s_values_and_reports_the_importer_s_line() {
    crate::projects::tests::scoped(|_| {
        crate::projects::write("Fasteners/spacer", SPACER).expect("a scratch parts folder");
        let script = build(
            "const plate = box(40, 20, 4);\n\
             const tall = importPart(\"Fasteners/spacer\", { height: 12 });\n\
             return plate.union(tall.at(0, 0, 8), importPart(\"Fasteners/spacer\").at(10, 0, 7));",
        )
        .expect("builds");
        let heights: Vec<f64> = script.graph["nodes"]
            .as_array()
            .expect("nodes")
            .iter()
            .filter(|node| node["op"] == "cylinder")
            .map(|node| node["h"].as_f64().expect("a height"))
            .collect();
        assert_eq!(heights, [12.0, 10.0]);
        let cylinder = script.graph["nodes"]
            .as_array()
            .expect("nodes")
            .iter()
            .position(|node| node["op"] == "cylinder")
            .expect("a cylinder");
        assert_eq!(script.lines[cylinder].as_ref().map(|at| at.line), Some(2), "made inside the import, reported at its call");
        let notes = serde_json::to_string(&script.notes).expect("notes");
        assert!(notes.contains("Fasteners/spacer: height"), "{notes}");
    });
}

const PLATE_LIB: &str = "// shared by the plate's bodies\n\
    /** A plate with a hole through its middle. */\n\
    export function plate(w, d, t = 3) {\n\
      return box(w, d, t).cut(cylinder(2, t + 2));\n\
    }\n\
    export const W = 40, D = 30;\n";

#[test]
fn a_project_s_part_imports_a_module_beside_it() {
    crate::projects::tests::scoped(|_| {
        crate::projects::write("plate", "import { plate, W, D } from \"./lib.js\";\nreturn plate(W, D);").unwrap();
        crate::projects::write_file("plate", "lib.js", PLATE_LIB).unwrap();
        let script = build_in(&crate::projects::read("plate").unwrap(), Some("plate")).expect("builds");
        let nodes = script.graph["nodes"].as_array().expect("nodes");
        assert_eq!(nodes[0]["size"]["x"], 40.0);
        let cylinder = nodes.iter().position(|node| node["op"] == "cylinder").expect("a cylinder");
        assert_eq!(
            script.lines[cylinder],
            Some(NodeLine { line: 4, file: Some("lib.js".into()) }),
            "made by the module's line, in the module"
        );

        // An edit to the module the build reads is a different build: the cache re-reads it.
        crate::projects::write_file("plate", "lib.js", &PLATE_LIB.replace("W = 40", "W = 44")).unwrap();
        let rebuilt = build_in(&crate::projects::read("plate").unwrap(), Some("plate")).expect("builds");
        assert!(!rebuilt.reused, "the module changed under the cached build");
        assert_eq!(rebuilt.graph["nodes"][0]["size"]["x"], 44.0);

        // And a module held in memory stands in for the saved one.
        let held = BTreeMap::from([("lib.js".to_string(), PLATE_LIB.replace("W = 40", "W = 50"))]);
        let edited = build_with(&crate::projects::read("plate").unwrap(), Some("plate"), &held, None, BACKSTOP).expect("builds");
        assert_eq!(edited.graph["nodes"][0]["size"]["x"], 50.0);
    });
}

#[test]
fn a_failure_in_a_module_names_its_file_line_and_the_line_that_called_it() {
    crate::projects::tests::scoped(|_| {
        crate::projects::write("plate", "// two files\nimport { plate } from \"./lib.js\";\nreturn plate(40, null.d);").unwrap();
        crate::projects::write_file("plate", "lib.js", PLATE_LIB).unwrap();
        let threw = build_in(&crate::projects::read("plate").unwrap(), Some("plate")).err().expect("refused");
        assert!(threw.starts_with("the script threw at line 3:"), "{threw}");

        let broken = PLATE_LIB.replace("return box(w, d, t)", "return box(w, d, t).nope()");
        crate::projects::write_file("plate", "lib.js", &broken).unwrap();
        crate::projects::write("plate", "// two files\nimport { plate } from \"./lib.js\";\nreturn plate(40, 30);").unwrap();
        let threw = build_in(&crate::projects::read("plate").unwrap(), Some("plate")).err().expect("refused");
        assert!(threw.starts_with("the script threw at line 4 of lib.js:"), "{threw}");
        assert!(threw.contains("called from line 3 of part.js"), "{threw}");

        crate::projects::write("plate", "import { plat } from \"./lib.js\";\nreturn plat(40, 30);").unwrap();
        let missing = build_in(&crate::projects::read("plate").unwrap(), Some("plate")).err().expect("refused");
        assert!(missing.contains("at line 1:") && missing.contains("./lib.js has no export plat; did you mean plate?"), "{missing}");

        crate::projects::write("plate", "import { plate } from \"./lbi.js\";\nreturn plate(40, 30);").unwrap();
        let absent = build_in(&crate::projects::read("plate").unwrap(), Some("plate")).err().expect("refused");
        assert!(absent.contains("there is no lbi.js in plate; its files are lib.js"), "{absent}");

        crate::projects::write_file("plate", "a.js", "import { B } from \"./b.js\";\nexport const A = 1;\n").unwrap();
        crate::projects::write_file("plate", "b.js", "import { A } from \"./a.js\";\nexport const B = A + 1;\n").unwrap();
        crate::projects::write("plate", "import { A } from \"./a.js\";\nreturn box(A, 1, 1);").unwrap();
        let cycle = build_in(&crate::projects::read("plate").unwrap(), Some("plate")).err().expect("refused");
        assert!(cycle.contains("at line 1 of b.js") && cycle.contains("b.js and a.js import each other (a.js → b.js → a.js)"), "{cycle}");
    });
}

#[test]
fn an_import_names_the_line_of_the_part_that_failed_and_the_keys_it_takes() {
    crate::projects::tests::scoped(|_| {
        crate::projects::write("Fasteners/spacer", SPACER).expect("a scratch parts folder");
        crate::projects::write("broken", "const w = 10;\nreturn box(w, w, w).cut(holeFor(\"M99\", 3));")
            .expect("saved");
        let error = build_graph("const pad = 1;\nreturn importPart(\"broken\");").expect_err("M99 is not a size");
        assert!(error.starts_with("the script threw at line 2:\nbroken threw at line 2: no fastener data for M99"), "{error}");

        let error = build_graph("return importPart(\"Fasteners/spacer\", { heigth: 12 });").expect_err("a typo");
        assert!(error.contains("was given heigth, which Fasteners/spacer does not take; it takes od (default 8) and height (default 10)"), "{error}");

        let error = build_graph("return importPart(\"nowhere\");").expect_err("nothing saved there");
        assert!(error.contains("importPart(\"nowhere\"): no project at"), "{error}");

        crate::projects::write("a", "return importPart(\"b\");").expect("saved");
        crate::projects::write("b", "return importPart(\"a\");").expect("saved");
        let error = build_graph("return importPart(\"a\");").expect_err("a cycle");
        assert!(error.contains("would import a part into itself: a → b → a"), "{error}");
    });
}

#[test]
fn a_cached_build_is_dropped_when_a_part_it_imports_changes() {
    crate::projects::tests::scoped(|_| {
        crate::projects::write("Fasteners/spacer", SPACER).expect("a scratch parts folder");
        let importer = "return importPart(\"Fasteners/spacer\").at(0, 0, 1);";
        assert!(!build(importer).expect("builds").reused);
        assert!(build(importer).expect("builds").reused, "nothing changed");
        crate::projects::write("Fasteners/spacer", &SPACER.replace("height: 10", "height: 11")).expect("saved");
        let rebuilt = build(importer).expect("builds");
        assert!(!rebuilt.reused, "the spacer changed under it");
        assert!(rebuilt.graph.to_string().contains("\"h\":11"), "{}", rebuilt.graph);
    });
}

#[test]
fn a_syntax_error_names_the_script_rather_than_the_sandbox() {
    let error = build_graph("return box(").expect_err("this does not parse");
    assert!(
        error.contains("did not parse"),
        "unhelpful refusal: {error}"
    );
}
