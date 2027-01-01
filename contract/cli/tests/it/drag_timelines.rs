//! Android and Linux follow a drag that an element makes with its own gesture, over a range of two
//! lengths.

fn check(target: &str, card: &str, mark: &str) -> [Vec<contract::CompileError>; 2] {
    let source = format!(
        r#"keyframes show:
  from opacity=0
  to opacity=1
component App:
  state end = "20"
  view:
    column timeline-scope="--grade":
      column {card} width=80 height=40
      column animation="show 1s linear both" {mark} width=8 height=8
"#
    );
    let path = std::path::Path::new("app.contract");
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, source.as_str());
    let checked = session.check_target(path, Some(target), &mut Default::default());
    let saved =
        contract::check_plan_target(&contract::compile(&source).unwrap(), target, None, path);
    [
        checked.map(|_| ()).err().unwrap_or_default(),
        saved.err().unwrap_or_default(),
    ]
}

const DRAG: &str = r#"gesture="swipe(right, knee=64)" -exact-drag-timeline="--grade x""#;
const MARK: &str = r#"animation-timeline="--grade" animation-range="0px 64px""#;

#[test]
fn a_drag_timeline_that_would_stand_still_or_has_no_lengths_is_named() {
    for target in ["android", "linux"] {
        names_what_cannot_follow(target);
    }
}

fn names_what_cannot_follow(target: &str) {
    for errors in check(target, DRAG, MARK) {
        assert!(errors.is_empty(), "{errors:?}");
    }
    let still = "No gesture on this element";
    let range = "needs an `animation-range` of two lengths";
    for (card, mark, line, said) in [
        (&*DRAG.replace("--grade x", "--grade y"), MARK, 8, still),
        (r#"-exact-drag-timeline="--grade x""#, MARK, 8, still),
        (DRAG, r#"animation-timeline="--grade""#, 9, range),
        (DRAG, &MARK.replace("64px", "50%"), 9, range),
        (
            DRAG,
            &format!(r#"{MARK} {}"#, DRAG.replace("right", "both")),
            9,
            "An element cannot animate on its own drag",
        ),
    ] {
        let [checked, saved] = check(target, card, mark);
        assert_eq!(checked.len(), 1, "{card} {mark}: {checked:?}");
        assert_eq!(checked[0].span.line, line, "{card} {mark}");
        assert_eq!(saved.len(), 1, "{card} {mark}: {saved:?}");
        for error in checked.iter().chain(&saved) {
            assert!(error.message.contains(said), "{}", error.message);
        }
    }
}

#[test]
fn only_a_swipe_gives_a_drag_a_knee() {
    for target in ["android", "linux"] {
        let mark = MARK.replace("0px 64px", "knee 0% knee -20%");
        for errors in check(target, &DRAG.replace("64", "25%"), &mark) {
            assert!(errors.is_empty(), "{errors:?}");
        }
        for card in [
            "",
            r#"gesture="detents(translate, 0, 100)" -exact-drag-timeline="--grade y""#,
        ] {
            for errors in check(target, card, &mark) {
                assert!(
                    errors
                        .iter()
                        .any(|e| e.message.contains("knee") && e.message.contains("swipe")),
                    "{errors:?}"
                );
            }
        }
    }
}

#[test]
fn an_interpolated_knee_range_still_needs_a_swipe() {
    for target in ["android", "linux"] {
        for range in ["knee 0% knee ${end}%", "KNEE -${end}% KNEE ${end}%"] {
            let mark = format!(r#"animation-timeline="--grade" animation-range=`{range}`"#);
            for errors in check(target, "", &mark) {
                assert!(
                    errors
                        .iter()
                        .any(|e| e.message.contains("knee") && e.message.contains("swipe")),
                    "{target}: {errors:?}"
                );
            }
        }
        let mark = r#"animation-timeline="--grade" animation-range=(end == "knee" ? "0% 100%" : `0% ${end}%`)"#;
        for errors in check(target, "", mark) {
            assert!(
                !errors.iter().any(|e| e.message.contains("knee")),
                "{errors:?}"
            );
        }
    }
}
