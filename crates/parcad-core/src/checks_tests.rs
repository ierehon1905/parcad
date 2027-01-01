use super::*;

fn read(json: serde_json::Value) -> Check {
    serde_json::from_value(json).unwrap()
}

fn named<'a>(bodies: &[&'a str]) -> Names<'a> {
    Names { bodies: bodies.to_vec(), several: Vec::new() }
}

#[test]
fn a_check_reads_one_head_key() {
    let check = read(serde_json::json!({ "clear": ["top", "stacks"], "atLeast": 0.2, "why": "coins" }));
    assert_eq!(check.kind(), Ok(CheckKind::Clear));
    assert_eq!(check.sentence(), "clear top↔stacks atLeast 0.2");
    let none = read(serde_json::json!({ "why": "nothing" }));
    assert!(none.kind().unwrap_err().contains("names nothing to check"));
    let two = read(serde_json::json!({ "clear": ["a", "b"], "wall": { "min": 1 } }));
    assert!(two.kind().unwrap_err().contains("clear and wall at once"));
}

#[test]
fn an_unknown_key_is_refused_by_serde_and_its_synonym_is_known() {
    let err = serde_json::from_value::<Check>(serde_json::json!({ "clear": ["a", "b"], "clearance": 0.2 }))
        .unwrap_err()
        .to_string();
    assert!(err.contains("unknown field `clearance`"), "{err}");
    assert_eq!(meant("clearance"), Some("atLeast"));
    assert_eq!(meant("thickness"), Some("wall"));
    assert_eq!(meant("stands_on"), Some("standsOn"));
    assert_eq!(meant("lattice"), None);
}

#[test]
fn a_depth_and_a_contact_belong_to_the_kinds_that_measure_them() {
    let bodies = ["coin", "arm"];
    let catch = read(serde_json::json!({ "interferes": ["coin", "arm"], "deeperThan": 0.3 }));
    catch.validate(1, &named(&bodies), &[], &[]).unwrap();
    assert_eq!(catch.sentence(), "interferes coin↔arm deeperThan 0.3");
    let seat = read(serde_json::json!({ "touching": ["coin", "arm"], "contactAtLeast": 20 }));
    seat.validate(1, &named(&bodies), &[], &[]).unwrap();
    let wrong = read(serde_json::json!({ "clear": ["coin", "arm"], "deeperThan": 0.3 }));
    assert!(wrong.validate(1, &named(&bodies), &[], &[]).unwrap_err().contains("only interferes and a motion with catches read"));
    let also = read(serde_json::json!({ "interferes": ["coin", "arm"], "contactAtLeast": 1 }));
    assert!(also.validate(1, &named(&bodies), &[], &[]).unwrap_err().contains("only touching reads"));
    assert_eq!(meant("depth"), Some("deeperThan"));
    assert_eq!(meant("contact_mm2"), Some("contactAtLeast"));
}

#[test]
fn a_gap_beside_a_contact_belongs_to_touching() {
    let bodies = ["lid", "base"];
    let seated = read(serde_json::json!({ "touching": ["lid", "base"], "gapAtLeast": 0.2, "gapAtMost": 0.5 }));
    seated.validate(1, &named(&bodies), &[], &[]).unwrap();
    assert_eq!(seated.sentence(), "touching lid↔base gapAtLeast 0.2 gapAtMost 0.5");
    let apart = read(serde_json::json!({ "clear": ["lid", "base"], "gapAtMost": 0.5 }));
    assert!(apart.validate(1, &named(&bodies), &[], &[]).unwrap_err().contains("only touching reads: the gap beside a contact"));
    let crossed = read(serde_json::json!({ "touching": ["lid", "base"], "gapAtLeast": 0.5, "gapAtMost": 0.2 }));
    assert!(crossed.validate(1, &named(&bodies), &[], &[]).unwrap_err().contains("gapAtLeast 0.5 is above gapAtMost 0.2"));
}

#[test]
fn the_widest_gap_belongs_to_a_pair_held_at_one_pose() {
    let bodies = ["hub", "shaft"];
    let fit = read(serde_json::json!({ "clear": ["hub", "shaft"], "atLeast": 0.05, "atMost": 0.2 }));
    fit.validate(1, &named(&bodies), &[], &[]).unwrap();
    assert_eq!(fit.sentence(), "clear hub↔shaft atLeast 0.05 atMost 0.2");
    read(serde_json::json!({ "touching": ["hub", "shaft"], "atMost": 0.2 })).validate(1, &named(&bodies), &[], &[]).unwrap();
    let refused = |check: serde_json::Value| read(check).validate(1, &named(&bodies), &[], &[]).unwrap_err();
    assert!(refused(serde_json::json!({ "interferes": ["hub", "shaft"], "atMost": 0.2 })).contains("only clear and touching read"));
    assert!(refused(serde_json::json!({ "clear": ["hub", "shaft"], "atLeast": 0.3, "atMost": 0.2 })).contains("atLeast 0.3 is above atMost 0.2"));
    assert!(refused(serde_json::json!({ "clear": ["hub", "shaft"], "atMost": 0 })).contains("above 0 mm"));
}

#[test]
fn a_request_reads_as_size_holes_and_a_feature() {
    let size = read(serde_json::json!({ "size": { "is": [80, 50, 6] } }));
    size.validate(1, &Names::default(), &[], &[]).unwrap();
    assert_eq!(size.sentence(), "size is 80×50×6");
    let both = read(serde_json::json!({ "size": { "is": [80, 50, 6], "max": [100, 60, 10] } }));
    assert_eq!(both.sentence(), "size is 80×50×6 max 100×60×10");
    let neither = read(serde_json::json!({ "size": {} }));
    assert!(neither.validate(1, &Names::default(), &[], &[]).unwrap_err().contains("size: { is: [80, 50, 6] }"));

    let holes = read(serde_json::json!({ "holes": { "diameter": 6, "through": true, "at": [[-30, -15], [30, 15]] } }));
    holes.validate(1, &Names::default(), &[], &[]).unwrap();
    assert_eq!(holes.kind(), Ok(CheckKind::Holes));
    assert_eq!(holes.sentence(), "holes Ø6 ×2 through along z at (-30, -15) (30, 15)");
    let counted = read(serde_json::json!({ "holes": { "diameter": 3.4, "count": 4, "axis": "x" } }));
    assert_eq!(counted.sentence(), "holes Ø3.4 ×4 along x");
    let disagree = read(serde_json::json!({ "holes": { "diameter": 6, "count": 4, "at": [[0, 0]] } }));
    assert!(disagree.validate(1, &Names::default(), &[], &[]).unwrap_err().contains("count is 4 but at lists 1 places"));
    let radius = serde_json::from_value::<Check>(serde_json::json!({ "holes": { "radius": 3 } })).unwrap_err();
    assert!(radius.to_string().contains("unknown field `radius`"), "{radius}");
    assert_eq!(meant("hole"), Some("holes"));

    let d_bore = read(serde_json::json!({ "holes": { "across": [5.5, 6], "through": true } }));
    d_bore.validate(1, &Names::default(), &[], &[]).unwrap();
    assert_eq!(d_bore.sentence(), "holes 5.5×6 across through along z");
    let refused = |holes: serde_json::Value| read(serde_json::json!({ "holes": holes })).validate(1, &Names::default(), &[], &[]).unwrap_err();
    assert!(refused(serde_json::json!({ "diameter": 6, "across": [5.5, 6] })).contains("one check for each size"));
    assert!(refused(serde_json::json!({ "across": [5.5, 0] })).contains("two positive widths"));
    assert!(refused(serde_json::json!({ "count": 2 })).contains("holes says no size; write diameter: 6"));

    let notch = read(serde_json::json!({ "feature": { "tag": "notch", "size": [10, 8, 6], "center": [0, 21, 0] } }));
    notch.validate(1, &Names::default(), &["notch"], &[]).unwrap();
    assert_eq!(notch.sentence(), "feature notch size 10×8×6 center (0, 21, 0)");
    let untagged = notch.validate(1, &Names::default(), &["plate"], &[]).unwrap_err();
    assert!(untagged.contains("names a tag \"notch\" nothing in the part writes"), "{untagged}");
    let empty = read(serde_json::json!({ "feature": { "tag": "notch" } }));
    assert!(empty.validate(1, &Names::default(), &["notch"], &[]).unwrap_err().contains("its size: [x, y, z], its center"));
}

#[test]
fn a_motion_names_its_body_its_axis_and_what_it_moves_against() {
    let bodies = ["base", "lid", "object"];
    let fold = read(serde_json::json!({
        "turns": { "body": "lid", "about": "x", "at": [0, -28, 16.2], "degrees": [0, -170] },
        "clearOf": ["base", "object"], "atLeast": 0.3
    }));
    fold.validate(1, &named(&bodies), &[], &[]).unwrap();
    assert_eq!(fold.kind(), Ok(CheckKind::Turns));
    assert_eq!(fold.sentence(), "turns lid about x at (0, -28, 16.2) 0° to -170° clearOf base,object atLeast 0.3");
    assert_eq!(fold.against(&named(&bodies)), vec!["base", "object"]);
    assert_eq!(fold.turns.as_ref().unwrap().about.as_ref().unwrap().unit().unwrap(), [1.0, 0.0, 0.0]);

    let latch = read(serde_json::json!({
        "turns": { "body": "lid", "about": "-x", "at": [0, -28, 16.2], "degrees": [-170, -180] },
        "catches": "base", "deeperThan": 0.2
    }));
    latch.validate(2, &named(&bodies), &[], &[]).unwrap();
    assert_eq!(latch.sentence(), "turns lid about -x at (0, -28, 16.2) -170° to -180° catches base deeperThan 0.2");
    assert_eq!(latch.against(&named(&bodies)), vec!["base"]);
    assert_eq!(latch.turns.as_ref().unwrap().about.as_ref().unwrap().unit().unwrap(), [-1.0, 0.0, 0.0]);

    let drawer = read(serde_json::json!({ "slides": { "body": "lid", "along": [0, 2, 0], "mm": [0, 60] }, "clearOf": "base" }));
    drawer.validate(3, &named(&bodies), &[], &[]).unwrap();
    assert_eq!(drawer.kind(), Ok(CheckKind::Slides));
    assert_eq!(drawer.sentence(), "slides lid along (0, 2, 0) 0 mm to 60 mm clearOf base");
    assert_eq!(drawer.slides.as_ref().unwrap().along.as_ref().unwrap().unit().unwrap(), [0.0, 1.0, 0.0]);

    let unnamed = read(serde_json::json!({ "slides": { "body": "lid", "along": "y", "mm": [0, 60] }, "atLeast": 0.5 }));
    unnamed.validate(4, &named(&bodies), &[], &[]).unwrap();
    assert_eq!(unnamed.against(&named(&bodies)), vec!["base", "object"]);
    assert_eq!(unnamed.sentence(), "slides lid along y 0 mm to 60 mm atLeast 0.5");

    // Symbolic frame-backed turns and slides checks validate cleanly.
    let sym_turn = read(serde_json::json!({
        "turns": { "body": "lid", "frame": { "kind": "of_face", "shape": 0, "selector": { "facing": "+x" } }, "degrees": [0, 90] },
        "clearOf": ["base"], "atLeast": 0.2
    }));
    sym_turn.validate(1, &named(&bodies), &[], &[]).unwrap();
    assert!(sym_turn.sentence().contains("turns lid about frame 0° to 90°"));

    let sym_slide = read(serde_json::json!({
        "slides": { "body": "lid", "frame": { "kind": "anchor", "shape": 0, "name": "rail" }, "mm": [0, 40] },
        "clearOf": ["base"]
    }));
    sym_slide.validate(1, &named(&bodies), &[], &[]).unwrap();
    assert!(sym_slide.sentence().contains("slides lid along frame 0 mm to 40 mm"));

    let err = |json: serde_json::Value| read(json).validate(5, &named(&bodies), &[], &[]).unwrap_err();
    let turn = |extra: serde_json::Value| {
        let mut check = serde_json::json!({ "turns": { "body": "lid", "about": "x", "at": [0, -28, 16.2], "degrees": [0, -170] } });
        for (k, v) in extra.as_object().unwrap() {
            check[k] = v.clone();
        }
        check
    };
    assert!(err(turn(serde_json::json!({ "clearOf": ["base"], "catches": "base" }))).contains("both clearOf and catches"));
    assert!(err(turn(serde_json::json!({ "catches": "base" }))).contains("catches needs deeperThan"));
    assert!(err(turn(serde_json::json!({ "clearOf": ["lid"] }))).contains("against itself"));
    assert!(err(turn(serde_json::json!({ "clearOf": ["hinge"] }))).contains("names a body \"hinge\""));
    assert!(err(turn(serde_json::json!({ "catches": "base", "deeperThan": 0.2, "atLeast": 0.3 }))).contains("has atLeast"));
    assert!(err(turn(serde_json::json!({ "clearOf": ["base"], "deeperThan": 0.2 }))).contains("has deeperThan"));
    let screw = err(serde_json::json!({ "turns": { "body": "lid", "about": "x", "at": [0, 0, 0], "degrees": [0, 720] } }));
    assert!(screw.contains("more than one revolution"), "{screw}");
    let still = err(serde_json::json!({ "slides": { "body": "lid", "along": "y", "mm": [5, 5] } }));
    assert!(still.contains("is one pose"), "{still}");
    let nowhere = err(serde_json::json!({ "slides": { "body": "lid", "along": [0, 0, 0], "mm": [0, 5] } }));
    assert!(nowhere.contains("points nowhere"), "{nowhere}");
    let diagonal = err(serde_json::json!({ "turns": { "body": "lid", "about": "xy", "at": [0, 0, 0], "degrees": [0, 90] } }));
    assert!(diagonal.contains("\"xy\" is not an axis"), "{diagonal}");
    let missing = err(serde_json::json!({ "turns": { "body": "pin", "about": "x", "at": [0, 0, 0], "degrees": [0, 90] } }));
    assert!(missing.contains("names a body \"pin\" the part does not return"), "{missing}");
    let alone = read(serde_json::json!({ "turns": { "body": "lid", "about": "x", "at": [0, 0, 0], "degrees": [0, 90] } }));
    assert!(alone.validate(1, &Names::default(), &[], &[]).unwrap_err().contains("the part returns one shape"));
    let only = read(serde_json::json!({ "turns": { "body": "lid", "about": "x", "at": [0, 0, 0], "degrees": [0, 90] } }));
    assert!(only.validate(1, &named(&["lid"]), &[], &[]).unwrap_err().contains("no body to read \"lid\" against"));
    let stray = err(serde_json::json!({ "clear": ["base", "lid"], "clearOf": ["object"] }));
    assert!(stray.contains("has clearOf, which only turns and slides read"), "{stray}");
    assert_eq!(meant("rotates"), Some("turns"));
    assert_eq!(meant("latches"), Some("catches"));
    assert_eq!(meant("clear_of"), Some("clearOf"));
    let flat = serde_json::from_value::<Check>(serde_json::json!({ "turns": "lid", "about": "x" })).unwrap_err().to_string();
    assert!(flat.contains("unknown field `about`") || flat.contains("invalid type"), "{flat}");
}

#[test]
fn validation_names_the_body_and_the_tag_it_cannot_find() {
    let bodies = ["top", "stacks"];
    let check = read(serde_json::json!({ "clear": ["top", "stack"] }));
    let err = check.validate(1, &named(&bodies), &[], &[]).unwrap_err();
    assert_eq!(
        err,
        "check 1 (clear top↔stack) names a body \"stack\" the part does not return; its bodies are \"top\", \"stacks\""
    );
    let wall = read(serde_json::json!({ "wall": { "min": 1 }, "on": ["cups"] }));
    let err = wall.validate(2, &named(&bodies), &["lip"], &[]).unwrap_err();
    assert!(err.starts_with("check 2 (wall min 1 on cups) scopes the wall to a tag \"cups\" nothing in the part writes; its tags are \"lip\""), "{err}");
    let feather = read(serde_json::json!({ "wall": { "min": 1 }, "ignore": ["feather"] }));
    feather.validate(3, &named(&bodies), &[], &[]).unwrap();
    let one = read(serde_json::json!({ "clear": ["top", "stacks"] }));
    assert!(one.validate(1, &Names::default(), &[], &[]).unwrap_err().contains("the part returns one shape"));
    let least = read(serde_json::json!({ "touching": ["top", "stacks"], "atLeast": 1 }));
    assert!(least.validate(1, &named(&bodies), &[], &[]).unwrap_err().contains("only clear, interferes, moves and a motion with clearOf read"));
    let open = read(serde_json::json!({ "watertight": false }));
    assert!(open.validate(1, &Names::default(), &[], &[]).unwrap_err().contains("watertight: true is the only value"));
}

#[test]
fn a_mechanism_check_reads_its_pairs_and_refuses_what_it_cannot_prove() {
    let bodies = ["box", "lever", "pusher", "lift", "glasses"];
    let linkage = serde_json::from_value::<crate::mechanism::Mechanism>(serde_json::json!({ "joints": [
        { "body": "lever", "turns": { "about": "y", "at": [-30, 0, 42] }, "knots": [[0, 0], [1, -18]] },
        { "body": "pusher", "slides": { "along": "x" }, "knots": [[0, 0], [1, 12]] },
        { "body": "lift", "slides": { "along": "z" }, "knots": [[0, 0], [1, 7]] },
        { "body": "glasses", "on": "lift" }
    ] }))
    .unwrap()
    .resolve()
    .unwrap();
    let all = read(serde_json::json!({ "moves": "all", "atLeast": 0.3 }));
    all.validate(1, &named(&bodies), &[], std::slice::from_ref(&linkage)).unwrap();
    assert_eq!(all.kind(), Ok(CheckKind::Moves));
    assert_eq!(all.sentence(), "moves all atLeast 0.3");
    let push = read(serde_json::json!({ "pushes": ["lever", "pusher"], "within": 0.15 }));
    push.validate(2, &named(&bodies), &[], std::slice::from_ref(&linkage)).unwrap();
    assert_eq!(push.kind(), Ok(CheckKind::Pushes));
    assert_eq!(push.sentence(), "pushes lever↔pusher within 0.15");
    let checks = [all.clone(), push.clone()];
    let pairs = all.moving_pairs(&linkage, &named(&bodies), &checks);
    assert!(!pairs.contains(&["lever", "pusher"]), "a pushed pair is meant to touch");
    assert!(!pairs.contains(&["lift", "glasses"]), "riding together");
    assert!(pairs.contains(&["box", "lever"]) && pairs.contains(&["pusher", "glasses"]));
    assert_eq!(pairs.len(), 8);
    let some = read(serde_json::json!({ "moves": ["glasses"], "atLeast": 0.3 }));
    some.validate(3, &named(&bodies), &[], std::slice::from_ref(&linkage)).unwrap();
    assert_eq!(some.sentence(), "moves glasses atLeast 0.3");
    assert_eq!(some.moving_pairs(&linkage, &named(&bodies), &checks), [["box", "glasses"], ["lever", "glasses"], ["pusher", "glasses"]]);

    let err = |json: serde_json::Value| read(json).validate(4, &named(&bodies), &[], std::slice::from_ref(&linkage)).unwrap_err();
    assert!(all.validate(1, &named(&bodies), &[], &[]).unwrap_err().contains("declares none"));
    assert!(err(serde_json::json!({ "moves": "lever" })).contains("write moves: [\"lever\"]"));
    assert!(err(serde_json::json!({ "moves": [] })).contains("names no body"));
    assert!(err(serde_json::json!({ "moves": ["pin"] })).contains("names a body \"pin\""));
    assert!(err(serde_json::json!({ "pushes": ["lever", "lever"], "within": 0.1 })).contains("same body twice"));
    let rigid = err(serde_json::json!({ "pushes": ["lift", "glasses"], "within": 0.1 }));
    assert!(rigid.contains("never move relative to each other"), "{rigid}");
    assert!(err(serde_json::json!({ "pushes": ["lever", "pusher"] })).contains("pushes needs within"));
    assert!(err(serde_json::json!({ "pushes": ["lever", "pusher"], "within": 0 })).contains("above 0, not 0"));
    assert!(err(serde_json::json!({ "clear": ["lever", "pusher"], "within": 0.1 })).contains("has within, which only pushes reads"));
    assert!(err(serde_json::json!({ "moves": "all", "deeperThan": 0.1 })).contains("has deeperThan"));
    assert_eq!(meant("during"), Some("moves"));
    assert_eq!(meant("moving"), Some("moves"));
    assert_eq!(meant("drives"), Some("pushes"));
    assert_eq!(meant("contacts"), Some("pushes"));
    assert_eq!(meant("tolerance"), Some("within"));
}

/// A check reads a pair it names, a group each of its bodies, a motion the
/// bodies it is swept against, and `moves: "all"` every pair.
#[test]
fn a_check_says_which_pairs_it_reads() {
    let doc = crate::envelope::parse_doc(serde_json::json!({ "units": "mm", "root": 1, "nodes": [
        { "op": "cuboid", "size": { "x": 1, "y": 1, "z": 1 } },
        { "op": "bodies", "bodies": [
            { "name": "knob", "child": 0 }, { "name": "shaft", "child": 0 },
            { "name": "case", "child": 0, "group": ["shell"] }, { "name": "lid", "child": 0, "group": ["shell"] }
        ] }
    ], "mechanism": { "joints": [
        { "body": "knob", "turns": { "about": "z", "at": [0, 0, 0] }, "knots": [[0, 0], [1, 90]] }, { "body": "shaft", "on": "knob" }
    ] } }))
    .unwrap();
    let linkages = doc.linkages().unwrap();
    let pairs = |check: serde_json::Value| {
        let check = read(check);
        check.pairs_read(&doc.names(), &linkages, std::slice::from_ref(&check))
    };
    let named = |pairs: &[[&str; 2]]| pairs.iter().map(|pair| pair.map(str::to_owned)).collect::<Vec<_>>();
    assert_eq!(pairs(serde_json::json!({ "touching": ["shaft", "knob"] })), named(&[["shaft", "knob"]]));
    assert_eq!(pairs(serde_json::json!({ "clear": ["shaft", "shell"] })), named(&[["shaft", "case"], ["shaft", "lid"]]));
    let turns = serde_json::json!({ "turns": { "body": "knob", "about": "z", "degrees": [0, 90] }, "clearOf": ["case"] });
    assert_eq!(pairs(turns), named(&[["knob", "case"]]));
    assert_eq!(
        pairs(serde_json::json!({ "moves": "all" })),
        named(&[["knob", "case"], ["knob", "lid"], ["shaft", "case"], ["shaft", "lid"]]),
        "what rides on one link is not swept"
    );
    assert!(pairs(serde_json::json!({ "bodies": 3 })).is_empty());
}

/// Over several movements a check is held in each by itself: `moves` names
/// bodies, never a movement, and a push is one drive's.
#[test]
fn a_check_reads_each_movement_by_itself() {
    let bodies = ["base", "key0", "puck0", "key1", "puck1"];
    let press = |name: &str, key: &str, puck: &str| {
        serde_json::from_value::<crate::mechanism::Mechanism>(serde_json::json!({ "name": name, "drive": [0, 4], "joints": [
            { "body": puck, "slides": { "along": "-z" }, "knots": [[0, 0], [4, 4]] },
            { "body": key, "turns": { "about": "x", "at": [0, 0, 0] }, "knots": [[0, 0], [4, 8.8]] }
        ] }))
        .unwrap()
        .resolve()
        .unwrap()
    };
    let linkages = [press("left key", "key0", "puck0"), press("right key", "key1", "puck1")];
    let names = named(&bodies);
    let push = read(serde_json::json!({ "pushes": ["key0", "puck0"], "within": 0.1 }));
    push.validate(1, &names, &[], &linkages).unwrap();
    let some = read(serde_json::json!({ "moves": ["key0"], "atLeast": 0.3 }));
    some.validate(2, &names, &[], &linkages).unwrap();
    let checks = [push, some.clone()];
    assert_eq!(some.moving_pairs(&linkages[0], &names, &checks), [["base", "key0"], ["key0", "key1"], ["key0", "puck1"]]);
    assert_eq!(some.moving_pairs(&linkages[1], &names, &checks), [["key0", "key1"], ["key0", "puck1"]]);

    let err = |json: serde_json::Value| read(json).validate(3, &names, &[], &linkages).unwrap_err();
    let apart = err(serde_json::json!({ "pushes": ["key0", "puck1"], "within": 0.1 }));
    assert!(apart.contains("move in two movements, \"left key\" and \"right key\"") && apart.contains("put both in one movement"), "{apart}");
    let movement = err(serde_json::json!({ "moves": ["left key"], "atLeast": 0.3 }));
    assert!(movement.contains("\"left key\" is a movement") && movement.contains("write moves: [\"puck0\", \"key0\"]"), "{movement}");
}

/// `return { cable, wires: { red, black }, face: { ring, dial: { hand } } }`.
fn grouped() -> Names<'static> {
    Names {
        bodies: vec!["cable", "red", "black", "ring", "hand"],
        several: vec![("wires", vec!["red", "black"]), ("face", vec!["ring", "hand"]), ("dial", vec!["hand"])],
    }
}

#[test]
fn a_group_stands_for_every_body_in_it() {
    let names = grouped();
    let clear = read(serde_json::json!({ "clear": ["cable", "wires"], "atLeast": 2 }));
    clear.validate(1, &names, &[], &[]).unwrap();
    assert_eq!(clear.sentence(), "clear cable↔wires atLeast 2", "said as written");
    assert_eq!(clear.pairs(&names), [["cable", "red"], ["cable", "black"]]);
    let two = read(serde_json::json!({ "clear": ["wires", "face"] }));
    assert_eq!(two.pairs(&names).len(), 4);
    // Something in a group against the group is that against the rest, whichever is written first.
    for pair in [["ring", "face"], ["face", "ring"], ["dial", "face"]] {
        let read = read(serde_json::json!({ "clear": pair })).pairs(&names);
        assert!(read.len() == 1 && read[0].contains(&"ring".to_string()) && read[0].contains(&"hand".to_string()), "{read:?}");
    }
    let turn = |clear_of: serde_json::Value| {
        read(serde_json::json!({ "turns": { "body": "ring", "about": "z", "at": [0, 0, 0], "degrees": [0, 90] }, "clearOf": clear_of }))
    };
    assert_eq!(turn(serde_json::json!(["wires", "red", "face"])).against(&names), ["red", "black", "hand"], "each once, and never itself");
    turn(serde_json::json!(["face"])).validate(1, &names, &[], &[]).unwrap();
    assert!(turn(serde_json::json!(["ring"])).validate(1, &names, &[], &[]).unwrap_err().contains("against itself"));
}

#[test]
fn a_group_is_refused_where_one_body_is_read() {
    let names = grouped();
    for check in [
        serde_json::json!({ "touching": ["cable", "wires"] }),
        serde_json::json!({ "interferes": ["wires", "cable"] }),
        serde_json::json!({ "slides": { "body": "wires", "along": "z", "mm": [0, 5] }, "clearOf": ["cable"] }),
        serde_json::json!({ "slides": { "body": "cable", "along": "z", "mm": [0, 5] }, "catches": "wires", "deeperThan": 1 }),
    ] {
        let why = read(check.clone()).validate(1, &names, &[], &[]).unwrap_err();
        assert!(why.contains("reads one body, and \"wires\" is a group; name one of \"red\", \"black\""), "{check}: {why}");
    }
    let why = read(serde_json::json!({ "clear": ["cable", "wire"] })).validate(1, &names, &[], &[]).unwrap_err();
    assert!(why.contains("does not return; its bodies are \"cable\"") && why.contains("in the groups \"wires\", \"face\", \"dial\""), "{why}");
    let same = read(serde_json::json!({ "clear": ["dial", "hand"] }));
    assert!(same.validate(1, &names, &[], &[]).unwrap_err().contains("are the same bodies"));
}
