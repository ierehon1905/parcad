//! What the window in a tab asks for as it draws a part.

use super::*;

#[test]
fn the_window_draws_first_and_measures_after_in_a_tab_too() {
    // A step of measuring gets three times a call's budget; compiled for a tab, whose own default is as long, once.
    let patience_ms = 60_000;
    in_tab(|_| {
        let paused = call(Input::Route {
            method: "POST".into(),
            path: "evaluate".into(),
            body: json!({"graph": graph(13), "measure_later": true}),
        });
        let drawn = through_kernel(paused, |request| {
            assert!(request.drawing, "only what drawing needs");
            let mut drawn = cube(13.0);
            if let Response::Ok(success) = &mut drawn {
                success.drawing = true;
            }
            drawn
        });
        let Reply::Meshed(bytes) = drawn else { panic!("{drawn:?}") };
        let json_len = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
        let evaluated: Value = serde_json::from_slice(&bytes[16..16 + json_len]).unwrap();
        assert_eq!(evaluated["measuring"], json!([{"field": "volume_mm3"}, {"field": "print_check"}]));
        assert!(evaluated["snapshot"].get("print_check").is_none());

        let measure = || {
            call(Input::Route {
                method: "POST".into(),
                path: "measure".into(),
                body: json!({"graph": graph(13)}),
            })
        };
        let finished = through_kernel_within(patience_ms, measure(), |request| {
            assert!(!request.drawing && request.perceive.is_none(), "the bodies finished: {request:?}");
            cube(13.0)
        });
        let Reply::Json(finished) = finished else { panic!("{finished:?}") };
        assert_eq!(finished["measuring"], json!([{"field": "print_check"}]));
        let measured = through_kernel_within(patience_ms, measure(), |request| {
            assert!(request.perceive.is_some(), "only the sweep: the build is kept: {request:?}");
            no_thin_walls()
        });
        let Reply::Json(measured) = measured else { panic!("{measured:?}") };
        assert!(measured.get("measuring").is_none(), "{measured}");
        assert_eq!(measured["snapshot"]["print_check"]["verdict"], "passed", "{measured}");
        assert_eq!(measured["snapshot"]["volume_mm3"], evaluated["snapshot"]["volume_mm3"]);
    })
}

#[test]
fn a_photo_is_set_up_in_a_tab_for_the_page_to_trace() {
    in_tab(|_| {
        let offered = call(Input::Route { method: "GET".into(), path: "photo".into(), body: Value::Null });
        let Reply::Json(offered) = offered else { panic!("{offered:?}") };
        assert_eq!(offered["in_page"], true);
        let paused = call(Input::Route {
            method: "POST".into(),
            path: "photo/scene".into(),
            body: json!({"graph": graph(14), "scene": "window", "layer_lines": true}),
        });
        let Reply::Json(photo) = through_kernel(paused, |_| cube(14.0)) else { panic!("no photo") };
        assert_eq!(photo["format"], "parcad-photo/2");
        assert!(photo["scene"].as_str().is_some_and(|scene| !scene.is_empty()));
        assert!(photo["offers"]["scenes"].as_array().is_some_and(|scenes| scenes.contains(&json!("dark"))));
    })
}
