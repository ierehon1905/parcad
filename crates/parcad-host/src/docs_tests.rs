use super::*;

/// Exports the reference leaves out on purpose: `@internal` in the source,
/// and nothing a script would call. Adding a name here is a decision, which
/// is the point — the alternative is an export quietly missing from the one
/// document that claims to list all of them.
// The `__parcad` exports are the compilers' own helpers — the editor's
// treatment locator, the block a part runs in, the proof of which builtin
// a script shadowed or which `checks:` it wrote as a label — named so that
// no part would reach for them.
const NOT_IN_THE_LANGUAGE: [&str; 24] = [
    // The call saved parts state their brief by; `Brief` is the entry, and a key of what the part returns.
    "brief",
    "__parcadTreatmentSource",
    "__parcadPartBody",
    "__parcadShadowedBuiltins",
    "__parcadShadowedBuiltinMessage",
    "__parcadLabelledPartKeys",
    "__parcadTakeNotes",
    "__parcadReadPartsWith",
    "__parcadReadFontsWith",
    // A project's files: what the rewritten import and export lines call,
    // and how a runner compiles them and words their failures.
    "__parcadReadFilesWith",
    "__parcadUsesModules",
    "__parcadFileUrl",
    "__parcadCompile",
    "__parcadFileBody",
    "__parcadFrames",
    "__parcadModuleExports",
    "__parcadStarExports",
    "__parcadImport",
    "__parcadFailure",
    // How a runner runs a part again: with a brief that comes after the
    // holes it sizes, and to trace which primitives those holes became.
    "__parcadRunPart",
    "__parcadRunsAgain",
    "__parcadTakeHoles",
    "__parcadTakeVariants",
    // What printedTogether returns, read by the graph builder; a script
    // only ever passes it into the returned object.
    "PrintedTogether",
];

/// Members the classes carry for the editor rather than for a script.
const NOT_CALLABLE: [&str; 18] = [
    "constructor",
    "treatmentCall",
    "tagName",
    "roundIndex",
    "holeCutter",
    "materialSpec",
    "referenceBody",
    "printedUpDirection",
    "steppedUpDirection",
    "steppedByName",
    "madeProcess",
    "boughtName",
    "children",
    "materialChildren",
    "toNode",
    "filletVertices",
    "chamferVertices",
    // What `smooth` was also called: saved scripts still run, and a model reads of one way.
    "squircle",
];

/// The guard this module exists for.
///
/// The two lists come from *different* readings of the DSL: the reference
/// parses the TypeScript, and this asks the running sandbox which names it
/// actually hands a script. A form the parser does not understand — a new
/// export style, a method written another way — shows up as a missing
/// heading rather than as a silently shorter document.
#[test]
fn every_name_a_script_can_call_is_in_the_reference() {
    let reference = reference();
    let surface = crate::script::surface().expect("the DSL bundle should load");
    assert!(surface.exports.len() >= 24, "{:?}", surface.exports);

    for name in &surface.exports {
        if NOT_IN_THE_LANGUAGE.contains(&name.as_str()) {
            continue;
        }
        assert!(
            reference.contains(&format!("\n### {name}\n")),
            "the DSL exports {name} and the reference does not document it. \
             Every export is a name every script sees, so a caller meets it \
             whether or not it is written down. Fix the parser in docs.rs, or add \
             it to NOT_IN_THE_LANGUAGE and say why."
        );
    }

    for (class, methods) in &surface.methods {
        for method in methods {
            if NOT_CALLABLE.contains(&method.as_str()) {
                continue;
            }
            assert!(
                reference.contains(&format!("\n### {class}.{method}\n")),
                "{class}.{method} is callable on a shape and is not in the reference"
            );
        }
    }
}

/// The other way round: a helper the DSL's own files export to each other is
/// not a name a script has, and listing it offers a call that throws.
#[test]
fn every_function_in_the_reference_is_one_a_script_can_call() {
    let surface = crate::script::surface().expect("the DSL bundle should load");
    let uncallable: Vec<String> = parse(DSL_SOURCE)
        .into_iter()
        .filter(|item| matches!(item.kind, Kind::Function | Kind::Value))
        .map(|item| item.name)
        .filter(|name| !surface.exports.contains(name))
        .collect();
    assert!(uncallable.is_empty(), "documented, and no script has them; mark each `@internal`: {uncallable:?}");
}

/// A signature with no parameters in it is a parser that gave up, and it
/// would read as a language whose calls take nothing.
#[test]
fn a_signature_survives_being_written_across_several_lines() {
    let reference = reference();
    for expected in [
        "`box(x: number, y: number, z: number): Shape`",
        "`grid(cols: number, rows: number, dx: number, dy: number): [number, number][]`",
        "`mirror(axis: Vec3 | \"x\" | \"y\" | \"z\"): Shape`",
    ] {
        assert!(reference.contains(expected), "expected {expected} in:\n{reference}");
    }
}

/// The facts one modelling session had to reverse-engineer, one of which it
/// got wrong in a way no example part could have shown it. They live in
/// `dsl.ts`; this asserts they reach a reader who only ever sees this tool.
#[test]
fn the_reference_answers_what_a_session_had_to_guess() {
    let reference = reference();
    for fact in [
        "pitch",                           // grid: not the overall span
        "anticlockwise",                   // rotate: which way a positive angle turns
        "union(half, half.mirror(\"x\"))", // mirror exists at all, and its idiom
        "centred on the origin in Z",      // extrude: not sitting on z = 0
    ] {
        assert!(
            reference.contains(fact),
            "the reference never says {fact:?}; that fact is back to being \
             reverse-engineered from an example"
        );
    }
}

/// An overloaded method is one entry carrying each form a caller may write,
/// and never the implementation's signature, which no caller can.
#[test]
fn an_overloaded_method_is_one_entry_with_each_signature() {
    let reference = reference();
    assert_eq!(reference.matches("\n### Frame.toLocal\n").count(), 1, "{reference}");
    assert!(
        reference.contains(
            "toLocal(point: [number, number, number]): [number, number, number]\ntoLocal(frame: Frame): LocalFrame\n"
        ),
        "expected both forms of toLocal, one per line"
    );
    assert!(!reference.contains("toLocal(target:"), "the implementation's signature leaked into the reference");
}

/// "Signatures read most" lists each form of an overloaded name as a
/// signature of its own, never the fence its entry is written in.
#[test]
fn the_signatures_read_most_are_each_form_of_an_overload() {
    let listed = Document::from_dsl(DSL_SOURCE, false).signatures(&["Shape.fillet", "box"]);
    let lines: Vec<&str> = listed.lines().filter(|l| !l.is_empty()).collect();
    assert_eq!(lines.len(), 3, "{listed}");
    assert!(lines[0].starts_with("- Shape.fillet: `fillet(radius: number, selector: EdgeSelector"), "{listed}");
    assert!(lines[1].starts_with("- Shape.fillet: `fillet(selector: EdgeSelector, radius: number"), "{listed}");
    assert_eq!(lines[2], "- box: `box(x: number, y: number, z: number): Shape`");
    assert!(!listed.contains("```"), "{listed}");
}

/// An overload's entry carries the first form's comment only, so a comment
/// above a later form would never reach a reader. One comment, above the
/// first, covers every form.
#[test]
fn only_the_first_form_of_an_overload_carries_a_comment() {
    let stray: Vec<String> = overload_runs(declarations(DSL_SOURCE))
        .iter()
        .filter(|run| run.len() > 1)
        .flat_map(|run| run.iter().skip(1).filter(|item| !item.doc.is_empty()).map(|item| item.name.clone()))
        .collect();
    assert!(
        stray.is_empty(),
        "a comment sits above a later form of {}: move what it says into the comment above \
         the first form in app/src/dsl.ts, which is the one the reference shows.",
        stray.join(", ")
    );
}

/// A part comment that cites a document is a promise the document can be
/// read. `pillow-block.js` carried one while nothing on the agent surface
/// could open it, which is how a crash-avoidance rule became unreachable.
#[test]
fn every_document_a_seeded_part_cites_can_be_read() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut parts = Vec::new();
    collect(&root, &mut parts);
    assert!(parts.len() > 10, "no seed parts under {}", root.display());

    for part in parts {
        let text = std::fs::read_to_string(&part).expect("a seed part should be readable");
        for cited in citations(&text) {
            assert!(
                TOPICS.iter().any(|t| t.source == cited),
                "{} cites {cited}, which read_docs cannot serve. A shipped part \
                 comment pointing at a document its reader cannot open is the \
                 dangling pointer this tool exists to close: add the document to \
                 TOPICS, or stop citing it.",
                part.display()
            );
        }
    }
}

fn collect(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("the examples folder should exist") {
        let path = entry.expect("a readable directory entry").path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().is_some_and(|e| e == "js") {
            out.push(path);
        }
    }
}

/// Every `docs/SOMETHING.md` mentioned in a file, however it is punctuated.
fn citations(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (at, _) in text.match_indices("docs/") {
        let path: String = text[at..]
            .chars()
            .take_while(|c| c.is_alphanumeric() || "_-./".contains(*c))
            .collect();
        if path.ends_with(".md") {
            found.push(path);
        }
    }
    found
}

/// The `topic` and `section` of every hit a search lists.
fn hits(reply: &Reference) -> Vec<(String, String)> {
    reply
        .text
        .lines()
        .filter_map(|l| l.strip_prefix("- topic `"))
        .filter_map(|l| l.split_once("`, section `"))
        .filter_map(|(topic, rest)| rest.split_once("`:").map(|(section, _)| (topic.to_string(), section.to_string())))
        .collect()
}

/// Haiku 5.5 called read_docs with `query` eight times in two trials of
/// the competitor bench, before the tool took one.
#[test]
fn a_query_finds_the_entry_and_every_hit_reads_back() {
    let found = search(None, "countersink").unwrap();
    let listed = hits(&found);
    assert_eq!(listed.first().map(|(t, _)| t.as_str()), Some("dsl"), "{}", found.text);
    assert!(listed[0].1.to_lowercase().contains("countersink"), "{}", found.text);

    for query in ["countersink", "blend union touching", "mirror", "shell offset", "Shape.fillet radius"] {
        let reply = search(None, query).unwrap();
        let listed = hits(&reply);
        assert!(!listed.is_empty() && listed.len() <= SEARCH_HITS, "{query}: {}", reply.text);
        for (topic, section) in listed {
            read(Some(&topic), Some(&section), false)
                .unwrap_or_else(|e| panic!("{query}: the hit {topic}/{section} does not read back: {e}"));
        }
        let sent = serde_json::to_value(&reply).unwrap().to_string().chars().count();
        assert!(sent <= 4_000, "{query}: a search reply of {sent} characters");
    }
}

#[test]
fn a_query_in_one_topic_stays_in_it_and_an_empty_one_names_the_fix() {
    let gotchas = search(Some("gotchas"), "blend").unwrap();
    assert!(hits(&gotchas).iter().all(|(t, _)| t == "gotchas"), "{}", gotchas.text);
    assert!(search(None, " ? ").unwrap_err().contains("countersink"));
    assert!(search(Some("nope"), "blend").unwrap_err().contains("gotchas"));
    let none = search(None, "zzqxv").unwrap();
    assert!(hits(&none).is_empty() && none.text.contains("Nothing"), "{}", none.text);
}

#[test]
fn an_unknown_topic_is_refused_by_name_with_the_alternatives() {
    let error = read(Some("readme"), None, false).expect_err("there is no such document");
    assert!(error.contains("gaps") && error.contains("gotchas"), "{error}");
}

#[test]
fn the_prose_documents_arrive_whole() {
    let gaps = replies("gaps");
    let served: usize = gaps.iter().skip(1).map(|r| r.text.len()).sum();
    assert!(served > 20_000, "truncated: {served} bytes");
    assert_eq!(gaps[0].source, "docs/DSL_GAPS.md");
    assert_eq!(gaps[0].topics.len(), TOPICS.len());
}

fn replies(topic: &str) -> Vec<Reference> {
    let mut all = Vec::new();
    for detail in [false, true] {
        let first = read(Some(topic), None, detail).expect("every listed topic can be read");
        all.extend(
            first
                .sections
                .iter()
                .map(|s| read(Some(topic), Some(s), detail).expect("every listed section can be read")),
        );
        all.insert(all.len() - first.sections.len(), first);
    }
    all
}

/// Claude Code shows a longer reply as a 2 KB preview of a file the model
/// may have no tool to open; the whole reference went that way for months.
#[test]
fn every_reply_fits_in_what_a_client_shows() {
    for topic in TOPICS {
        for reply in replies(topic.name) {
            let sent = serde_json::to_value(&reply).unwrap().to_string().chars().count();
            // Beside the text, every reply carries the topic's section list and
            // the first the topic list: about 2,800 characters for gotchas,
            // whose 49 sections are each a name in the list.
            let allowed = SECTION_BUDGET_CHARS + 3_000;
            assert!(
                sent <= allowed && allowed <= CLIENT_RESULT_LIMIT_CHARS,
                "read_docs {} section {:?} is {sent} characters, over {allowed}. \
                 Give the entry or contents that will not split a heading, or \
                 shorten what it says.",
                topic.name,
                reply.section
            );
        }
    }
}

/// The default reply is what a caller writing a part needs: a sentence,
/// the rules, an example. Why a rule exists goes under `@remarks`, which
/// `detail` serves; an entry longer than this is carrying that inline.
#[test]
fn every_entry_leads_with_what_a_caller_needs() {
    // Code (signatures, an interface's fields, examples) is the entry; prose
    // around it is what grows. `Check`, every check kind's fields, is the largest.
    const PROSE: usize = 700;
    const WHOLE: usize = 3_450;
    let long: Vec<String> = Document::from_dsl(DSL_SOURCE, false)
        .chapters
        .iter()
        .flat_map(|c| &c.entries)
        .filter_map(|e| {
            let whole = e.text.chars().count();
            let prose = prose_len(&e.text);
            (prose > PROSE || whole > WHOLE).then(|| format!("{} ({prose} prose, {whole} in all)", e.title))
        })
        .collect();
    assert!(
        long.is_empty(),
        "these entries run past {PROSE} characters of prose or {WHOLE} in all without \
         `detail`: {}. Keep the sentence, the rules and one example; move the reasons \
         and history under `@remarks` in app/src/dsl.ts.",
        long.join(", ")
    );
}

/// Characters outside code: fences, indented blocks and `@example` lines.
fn prose_len(text: &str) -> usize {
    let mut fenced = false;
    text.lines()
        .filter(|line| {
            if line.starts_with("```") {
                fenced = !fenced;
                return false;
            }
            !(fenced || line.starts_with("    ") || line.starts_with("@example") || line.starts_with('`'))
        })
        .map(|line| line.chars().count() + 1)
        .sum()
}

/// An example is the part of an entry a model copies, so each one must run
/// as written: a script, or an expression that is one. It is checked in the
/// sandbox, which catches a wrong call; whether it builds is the corpus's job.
#[test]
fn every_example_runs() {
    // `importPart`'s example imports a saved part, so one is saved: the
    // template `partParams`'s own example is.
    crate::projects::tests::scoped(|_| {
        let template = parse(DSL_SOURCE)
            .into_iter()
            .find(|item| item.name == "partParams")
            .and_then(|item| examples(&item.doc).into_iter().next())
            .expect("partParams has an example");
        crate::projects::write("spacer", &template).expect("a scratch parts folder");
        every_example_runs_against_the_saved_parts();
    });
}

fn every_example_runs_against_the_saved_parts() {
    let mut ran = 0;
    for item in parse(DSL_SOURCE) {
        for example in examples(&item.doc) {
            let script = if example.contains("return") {
                example.clone()
            } else {
                format!("return {example}")
            };
            if let Err(error) = crate::script::build_graph(&script) {
                panic!(
                    "the example on {} does not run: {error}\n{example}\n\
                     Make it self-contained: every name it uses is defined in it.",
                    item.name
                );
            }
            ran += 1;
        }
    }
    assert!(ran >= 10, "only {ran} examples found; is the @example parser reading dsl.ts?");
}

/// The code of each `@example`: the rest of its line, or the block indented
/// under it.
fn examples(doc: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut lines = doc.lines().peekable();
    while let Some(line) = lines.next() {
        let Some(rest) = line.strip_prefix("@example") else {
            continue;
        };
        if !rest.trim().is_empty() {
            out.push(rest.trim().to_string());
            continue;
        }
        let mut block = Vec::new();
        while let Some(code) = lines.peek().and_then(|l| l.strip_prefix("    ")) {
            block.push(code);
            lines.next();
        }
        out.push(block.join("\n"));
    }
    out
}

#[test]
fn remarks_arrive_only_when_asked_for() {
    let doc = "Rounds it.\n\n@remarks\nBecause of history.";
    assert_eq!(shown(doc, false), "Rounds it.");
    assert_eq!(shown(doc, true), "Rounds it.\n\nBecause of history.");
    let block = "export interface A {\n  /**\n   * Short.\n   *\n   * @remarks\n   * Long.\n   */\n  a: number;\n}";
    assert_eq!(
        without_remarks(block, false),
        "export interface A {\n  /**\n   * Short.\n   */\n  a: number;\n}"
    );
    assert!(without_remarks(block, true).contains("Long."));
}

/// Claude Code checks every reply against the tool's output schema and
/// shows the model an error instead of the text when a required field is
/// missing; `sections` was, on every topic that arrives whole.
#[test]
fn every_reply_carries_what_its_schema_requires() {
    let schema = serde_json::to_value(schemars::schema_for!(Reference)).unwrap();
    let required: Vec<&str> = schema["required"]
        .as_array()
        .expect("the reply schema lists required fields")
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    for topic in TOPICS {
        for reply in replies(topic.name) {
            let sent = serde_json::to_value(&reply).unwrap();
            for field in &required {
                assert!(
                    sent.get(field).is_some(),
                    "read_docs {} section {:?} leaves out {field}, which its output \
                     schema requires; the client will refuse the reply",
                    topic.name,
                    reply.section
                );
            }
        }
    }
}

/// Serving a topic in pieces must not lose a line of it.
#[test]
fn the_sections_add_up_to_the_whole_document() {
    for topic in TOPICS {
        let document = match topic.text {
            Some(text) => Document::from_markdown(text),
            None => Document::from_dsl(DSL_SOURCE, true),
        };
        let sections = document.sections();
        let pieces: String = sections.iter().map(|s| document.render(s)).collect();
        let pieces = format!("{}{pieces}", document.preamble);
        let original = topic.text.map_or_else(reference_in_full, str::to_string);
        for line in original.lines().filter(|l| !l.trim().is_empty()) {
            assert!(pieces.contains(line), "{}: lost {line:?}", topic.name);
        }
        assert!(!sections.is_empty(), "{} has no sections", topic.name);
    }
}

#[test]
fn the_reference_answers_with_its_contents_and_then_each_name() {
    let contents = read(Some("dsl"), None, false).unwrap();
    assert_eq!(contents.section.as_deref(), Some("contents"));
    assert!(contents.sections.len() > 1, "{:?}", contents.sections);
    for name in ["box, ", "Shape.mirror, ", "SectionEntry"] {
        assert!(contents.text.contains(name), "the contents never lists {name:?}");
    }

    let entry = read(Some("dsl"), Some("mirror"), false).unwrap();
    assert!(entry.text.contains("\n### Shape.mirror\n"), "{}", entry.text);
    assert!(entry.text.contains("union(half, half.mirror(\"x\"))"));

    let section = read(Some("dsl"), Some(&contents.sections[0]), false).unwrap();
    assert!(section.text.contains("\n### box\n"), "{}", section.text);

    let error = read(Some("dsl"), Some("gearbox"), false).expect_err("no such entry");
    assert!(error.contains(&contents.sections[0]), "{error}");
}

#[test]
fn a_topic_that_fits_still_arrives_whole() {
    let style = read(Some("style-field-instrument"), None, false).unwrap();
    assert!(style.section.is_none() && style.sections.is_empty());
    let heading = read(Some("gotchas"), None, false).unwrap().sections[0].clone();
    let part = read(Some("gotchas"), Some(&heading), false).unwrap();
    assert!(part.text.starts_with("\n## "), "{}", part.text);
}
