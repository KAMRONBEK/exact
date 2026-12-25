//! When the frames that a walk recorded follow the UIKit guide, with the samples that must be refused.
pub(super) type Frame = [f64; 4];
pub(super) type GuideSample = [Frame; 2];

pub(super) fn matches_guide([guide, frame]: GuideSample) -> bool {
    let edges = |[x, y, w, h]: Frame| [x, y, x + w, y + h];
    guide[2] > 0.
        && guide[3] > 0.
        && edges(guide)
            .into_iter()
            .zip(edges(frame))
            .all(|(a, b)| (a - b).abs() < 0.5)
}

pub(super) fn check_guide(index: usize, scroll: &super::Value, guide: &super::Value) {
    let actual: [f64; 4] = serde_json::from_value(scroll.clone()).unwrap();
    let expected: [f64; 4] = serde_json::from_value(guide.clone()).unwrap();
    assert!(actual[2] > 0. && actual[3] > 0.);
    assert!(
        actual
            .into_iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() <= 0.5),
        "step {index}: {scroll} vs {guide}"
    );
}

pub(super) fn follows_guide(tops: &[[f64; 2]], end: f64) -> bool {
    tops.last()
        .is_some_and(|[guide, _]| (guide - end).abs() < 0.5)
        && tops
            .iter()
            .all(|[guide, button]| (guide - button).abs() < 0.5)
}

#[test]
fn status_bar_samples_refuse_a_late_or_missing_move() {
    assert!(follows_guide(&[[20., 20.], [0., 0.]], 0.));
    assert!(follows_guide(&[[62., 62.]], 62.));
    assert!(!follows_guide(&[[20., 20.], [0., 20.], [0., 0.]], 0.));
    assert!(!follows_guide(&[[0., 0.], [20., 0.], [20., 20.]], 20.));
    assert!(!follows_guide(&[[20., 20.]], 0.));
    assert!(!follows_guide(&[[0., 62.], [0., 0.]], 0.));
    assert!(!follows_guide(&[], 20.));
}

pub(super) fn follows_resize(frames: &[GuideSample], from: Frame, to: Frame) -> bool {
    frames.iter().copied().all(matches_guide)
        && frames.iter().any(|[guide, _]| {
            guide[3] > from[3].min(to[3]) + 0.5 && guide[3] < from[3].max(to[3]) - 0.5
        })
        && frames
            .last()
            .is_some_and(|[guide, _]| matches_guide([to, *guide]))
}

#[test]
fn sheet_resize_rejects_a_jump_or_a_lagging_edge() {
    let small = [0., 0., 402., 300.];
    let middle = [0., 0., 402., 519.];
    let large = [0., 0., 402., 778.];
    let end = [large, large];
    assert!(follows_resize(&[[middle, middle], end], small, large));
    assert!(follows_resize(
        &[[middle, middle], [small, small]],
        large,
        small
    ));
    assert!(!follows_resize(&[[small, small], end], small, large));
    assert!(!follows_resize(&[[middle, middle]], small, large));
    for edge in 0..4 {
        let mut late = middle;
        late[edge] += 1.;
        assert!(!follows_resize(&[[middle, late], end], small, large));
    }
}

// Samples belong to the step that started the transition. Read the endpoint
// in controller coordinates since a floating sheet can scale in the window.
pub(super) fn guide_at(state: &super::Value) -> Frame {
    let guide = if state["sheetGuide"].is_array() {
        &state["sheetGuide"]
    } else {
        &state["stack"]["guide"]
    };
    serde_json::from_value(guide.clone()).unwrap()
}

pub(super) fn check_scroll_transitions(states: &[super::Value]) {
    for (i, pair) in states.windows(2).enumerate() {
        let frames: Vec<GuideSample> =
            serde_json::from_value(pair[0]["safeFrames"].clone()).unwrap_or_default();
        let end = guide_at(&pair[1]);
        assert!(
            frames.iter().copied().all(matches_guide)
                && frames
                    .last()
                    .is_some_and(|[guide, _]| matches_guide([end, *guide])),
            "step {i}: expected {end:?}, observed {frames:?}"
        );
    }
}

pub(super) fn follows_page_drag(samples: &[[Frame; 4]], start: Frame, document: Frame) -> bool {
    samples
        .iter()
        .any(|[_, _, sheet, _]| sheet[1] > start[1] + 20.)
        && samples
            .last()
            .is_some_and(|[_, _, sheet, _]| matches_guide([start, *sheet]))
        && samples.iter().all(|[guide, port, _, bounds]| {
            matches_guide([*guide, *port]) && matches_guide([document, *bounds])
        })
}

#[test]
fn a_cancelled_page_drag_requires_motion_and_stable_document_bounds() {
    let page = [8., 8., 459., 661.];
    let moved = [8., 98., 459., 661.];
    let document = [0., 0., 951., 669.];
    let guide = [0., 74., 459., 553.];
    let still = [guide, guide, page, document];
    let drag = [guide, guide, moved, document];
    let accepts = |middle| follows_page_drag(&[still, middle, still], page, document);
    assert!(accepts(drag));
    assert!(!accepts(still));
    assert!(!follows_page_drag(&[still, drag], page, document));
    assert!(!accepts([guide, page, moved, document]));
    assert!(!accepts([guide, guide, moved, page]));
}

pub(super) fn follows_content_swipe(
    frames: &[GuideSample],
    start: Frame,
    end: Frame,
    peak_offset: f64,
    expands: bool,
) -> bool {
    if expands {
        peak_offset < 0.5 && follows_resize(frames, start, end)
    } else {
        peak_offset > 50.
            && matches_guide([start, end])
            && !frames.is_empty()
            && frames.iter().all(|&[guide, frame]| {
                matches_guide([guide, frame]) && matches_guide([start, guide])
            })
    }
}

#[test]
fn sheet_swipes_reject_double_motion_and_no_motion() {
    let low = [0., 0., 402., 300.];
    let mid = [0., 0., 402., 500.];
    let high = [0., 0., 402., 778.];
    let fixed = [[low, low]];
    let move_sheet = [[mid, mid], [high, high]];
    assert!(follows_content_swipe(&fixed, low, low, 120., false));
    assert!(follows_content_swipe(&move_sheet, low, high, 0., true));
    assert!(!follows_content_swipe(&fixed, low, low, 0., false));
    assert!(!follows_content_swipe(&move_sheet, low, high, 120., true));
    assert!(!follows_content_swipe(
        &[[mid, mid], [low, low]],
        low,
        low,
        120.,
        false
    ));
}
