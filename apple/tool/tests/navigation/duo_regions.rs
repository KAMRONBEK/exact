//! The strips beside the controller, and the regions that the system reserves in a page.
use super::*;

pub(in super::super) fn strips_follow_the_controller() -> Result<()> {
    let steps = [
        json!({"scroll":"end","wait-for-clock":"settle","check-strip":"yes"}),
        json!({"open":"/safe-areas/carousel","wait-for-clock":"settle"}),
        json!({"rail":"end","wait-for-clock":"settle"}),
        json!({"rail":"start","wait-for-clock":"settle"}),
    ];
    let states = duo_presentations("Strips", "/safe-areas/strip", &steps)?;
    assert_eq!(states.len(), steps.len() + 1);
    for (i, state) in states.iter().enumerate() {
        let strip = i < 2;
        let name = if strip { "strip" } else { "carousel" };
        let stack = &state["stack"];
        let page = frame(&stack["frame"]);
        let guide = frame(&stack["contentFrame"]);
        let port = &state[if strip {
            "strip-scroll"
        } else {
            "carousel-rail"
        }];
        let bounds = frame(&port["frame"]);
        assert_eq!(port["automatic"], true);
        assert!(
            close(bounds[0], page[0]) && close(bounds[2], page[2]),
            "step {i}: {port} vs {page:?}"
        );
        if strip {
            let scroll: ContentScroll = serde_json::from_value(state["contentScroll"].clone())?;
            check_guide(i, &state["stack"]["contentFrame"], &port["accessible"]);
            if i == 0 {
                assert!(scroll.follows_guide(page, guide, 0.));
                assert!(first_row(
                    guide,
                    frame(&label(state, "strip-intro")["frame"])
                ));
                assert!(clears_sides(
                    frame(&state["strip-row"]),
                    [-16., -16.],
                    guide
                ));
            } else {
                assert!(scroll.offset > 0.);
            }
        } else {
            assert!(
                clears_sides(
                    bounds,
                    serde_json::from_value(port["sides"].clone())?,
                    guide
                ),
                "step {i}: {port} vs {guide:?}"
            );
            assert!(bounds[1] >= guide[1] && close(bounds[1] + bounds[3], guide[1] + guide[3]));
            let end = i == 3;
            assert_eq!(port["x"].as_f64().unwrap() > 0., end);
            assert_eq!(
                state[if end {
                    "carousel-name-11"
                } else {
                    "carousel-name-0"
                }],
                true
            );
            // UIKit can leave the default frame unset until accessibility is active.
            // An extended rail always supplies an explicit visible frame.
            let accessible = frame(&port["accessible"]);
            if !close(page[2], guide[2]) || accessible != [0.; 4] {
                check_guide(
                    i,
                    &json!([guide[0], bounds[1], guide[2], bounds[3]]),
                    &port["accessible"],
                );
            }
            let [x, _, w, h] = frame(
                &state[if end {
                    "carousel-card-11"
                } else {
                    "carousel-card-0"
                }],
            );
            assert!(w > 0. && h > 0.);
            assert!(
                if end {
                    close(x + w, guide[0] + guide[2])
                } else {
                    close(x, guide[0])
                },
                "step {i}: {x} {w} vs {guide:?}"
            );
        }
        let extra = if strip { "row-observes" } else { "rail" };
        for edge in [
            "root-top",
            "root-left",
            "root-right",
            "root-bottom",
            &format!("{extra}-left"),
            &format!("{extra}-right"),
        ] {
            let id = format!("{name}-{edge}-verdict");
            assert_eq!(label(state, &id)["text"], "holds", "step {i}: {id}");
        }
    }
    Ok(())
}

pub(in super::super) fn check_regions(s: &Value, name: &str, i: usize, prefix: &str, source: &str) {
    let expected: Vec<String> = serde_json::from_value(s[source].clone()).unwrap();
    let labels = s["labels"].as_array().unwrap();
    let count = if expected == ["Unavailable"] {
        "Unavailable".to_owned()
    } else {
        expected.len().to_string()
    };
    assert!(
        labels
            .iter()
            .any(|label| label["testId"] == format!("{prefix}-regions")
                && label["text"] == format!("Reserved regions {count}")),
        "{name} {i} {source}"
    );
    let mut actual: Vec<_> = labels
        .iter()
        .filter(|l| {
            l["testId"]
                .as_str()
                .is_some_and(|id| id.starts_with(&format!("{prefix}-region-")))
        })
        .map(|l| {
            let words: Vec<_> = l["text"].as_str().unwrap().split_whitespace().collect();
            format!("{} {}", words[0], words[2])
        })
        .collect();
    actual.sort();
    if expected == ["Unavailable"] {
        assert!(actual.is_empty());
    } else {
        assert_eq!(actual, expected, "{name} {i} {source}");
    }
}

pub(in super::super) fn regions_follow_the_controller() -> Result<()> {
    let steps = [
        json!({"open":"/safe-areas/segments","check-regions":"yes","check-panes":"yes","check-margins":"yes","check-ancestors":"yes","wait-for-clock":"settle"}),
        json!({"open":"/safe-areas/panes","wait-for-clock":"settle"}),
        json!({"press":"250 pt","wait-for-clock":"settle"}),
        json!({"press":"200 pt","wait-for-clock":"settle"}),
        json!({"open":"/safe-areas/margins","wait-for-clock":"settle"}),
        json!({"press":"Swap margins","wait-for-clock":"settle"}),
        json!({"press":"Swap margins","wait-for-clock":"settle"}),
        json!({"open":"/safe-areas/ancestors","wait-for-clock":"settle"}),
        json!({"press":"Show sheet","check-safe-frame":"sa-anc-sheet-scroll","wait-for-clock":"settle"}),
        json!({"outer-insets":"17","check-safe-frame":"sa-anc-sheet-scroll","wait-for-clock":"settle"}),
        json!({"outer-insets":"0","check-safe-frame":"sa-anc-sheet-scroll","wait-for-clock":"settle"}),
        json!({"press":"Close sheet","check-safe-frame":"sa-anc-scroll","wait-for-clock":"settle"}),
    ];
    let states = duo_presentations("Regions", "/safe-areas/camera", &steps)?;
    assert_eq!(states.len(), steps.len() + 1);
    fitted_panes(&states[2..5]);
    check_ancestors(&states[8..]);
    for state in &states[5..8] {
        view_margins(state);
    }
    let guide = |i: usize| frame(&states[i]["viewRegions"]["sa-margins-guide"]);
    assert_ne!(guide(5), guide(6), "directional margins stayed fixed");
    assert_eq!(guide(5), guide(7), "original guide did not return");
    for (i, name) in ["camera", "segments"].into_iter().enumerate() {
        let state = &states[i];
        check_regions(state, name, i, name, "pageRegions");
        for edge in ["top", "left", "bottom", "right"] {
            let key = format!("{name}-root-{edge}-verdict");
            assert_eq!(label(state, &key)["text"], "holds", "{key}");
        }
    }
    let regions = states[0]["pageRegions"].as_array().unwrap();
    let expected = if regions == &[json!("Unavailable")] {
        "unavailable"
    } else if regions
        .iter()
        .any(|r| r.as_str().unwrap().starts_with("occlusion "))
    {
        "listed"
    } else {
        "not listed"
    };
    assert_eq!(
        label(&states[0], "camera-occlusion-value")["text"],
        expected
    );
    if !states[1]["pageRegions"]
        .as_array()
        .unwrap()
        .contains(&json!("division active"))
    {
        for name in ["first-end", "second-start"] {
            assert_eq!(
                label(&states[1], &format!("segments-{name}-value"))["text"],
                "7"
            );
        }
    }
    for name in ["first-end", "second-start"] {
        assert_eq!(
            label(&states[1], &format!("segments-{name}-verdict"))["text"],
            "holds"
        );
    }
    Ok(())
}
