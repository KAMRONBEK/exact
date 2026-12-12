//! A box's `clip-path` under `transition` through the kernel (LLP 1003.003
//! D6): what the kernel sends the engine at each commit, and what the engine
//! presents.

use exact_kernel::{motion_node, Kernel, NodeType, Op, StyleId, StyleProps, StyleValue};
use exact_motion::{Engine, Property};

const ROOT: u32 = 1;
const PARENT: u32 = 2;
const BOX: u32 = 3;
const OTHER: u32 = 4;

fn path_clip(tip: u32) -> String {
    format!("path('M0 0 H120 V40 H0 Z M104 40 L120 40 L120 {tip} Z')")
}

fn clip(tip: u32, transition: Option<&str>) -> Box<StyleProps> {
    let mut s = StyleProps::default();
    s.set_dynamic(StyleId::ClipPath, &StyleValue::Text(path_clip(tip).into()))
        .unwrap();
    if let Some(t) = transition {
        s.set_dynamic(StyleId::Transition, &StyleValue::Text(t.into()))
            .unwrap();
    }
    Box::new(s)
}

fn display(none: bool) -> Box<StyleProps> {
    let mut s = StyleProps::default();
    s.set_dynamic(
        StyleId::Display,
        &StyleValue::Text(if none { "none" } else { "flex" }.into()),
    )
    .unwrap();
    Box::new(s)
}

/// A root holding a parent and another box, the parent holding the box,
/// whose clip `tip` is 48 and whose `transition` is `transition`.
fn mounted(transition: Option<&str>) -> (Kernel, Engine, u64) {
    let mut kernel = Kernel::with_monospace();
    let view = |id| Op::CreateView {
        id,
        node_type: NodeType::View,
    };
    let ops = [
        view(ROOT),
        view(PARENT),
        view(BOX),
        view(OTHER),
        Op::SetChildren {
            id: ROOT,
            children: vec![PARENT, OTHER],
        },
        Op::SetChildren {
            id: PARENT,
            children: vec![BOX],
        },
        Op::SetStyle {
            id: BOX,
            patch: clip(48, transition),
        },
        Op::AttachRoot { id: ROOT },
    ];
    let receipt = kernel.apply(0, 1, &ops).unwrap();
    let mut engine = Engine::new();
    kernel.motion_sync(&receipt).apply(&mut engine).unwrap();
    let node = motion_node(kernel.node(BOX).unwrap().key);
    (kernel, engine, node)
}

fn commit(kernel: &mut Kernel, engine: &mut Engine, batch: u64, ops: &[Op]) {
    let receipt = kernel.apply(0, batch, ops).unwrap();
    kernel.motion_sync(&receipt).apply(engine).unwrap();
}

fn tip(engine: &Engine, node: u64) -> Option<f64> {
    match engine.presented_clip(node)? {
        exact_motion::ClipValue::Path { path, .. } => Some(path.0[7].args[1]),
        _ => None,
    }
}

/// CSS Transitions §3 starts from the before-change value: a box whose clip
/// no declaration covered, given `transition: clip-path` and a new clip in
/// one commit, moves from the clip it had.
#[test]
fn a_clip_moves_from_the_clip_before_its_commit() {
    exact_motion::link_transitions();
    let (mut kernel, mut engine, node) = mounted(None);
    commit(
        &mut kernel,
        &mut engine,
        2,
        &[Op::SetStyle {
            id: BOX,
            patch: clip(40, Some("clip-path 1s linear")),
        }],
    );
    engine.advance(0.5).unwrap();
    assert_eq!(tip(&engine, node), Some(44.0), "half way from 48 to 40");
}

/// A commit that changes the clip and starts keyframes that move it starts
/// no transition, and neither does one that changes it and stops them, as
/// in Chromium: the animation stands over the clip before and after.
#[test]
fn a_commit_that_starts_or_stops_clip_keyframes_starts_no_transition() {
    exact_motion::link_transitions();
    exact_motion::link_animations();
    let (mut kernel, mut engine, node) = mounted(Some("clip-path 1s linear"));
    let with_animation = |tip: u32, shorthand: &str| {
        let hold = path_clip(10);
        let rule = format!("from{{clip-path:{hold}}}to{{clip-path:{hold}}}");
        let rule = exact_motion::Keyframes::parse(&rule).unwrap();
        let mut row = exact_motion::Animations::parse(shorthand).unwrap();
        row.resolve(|_| Some(&rule));
        let mut patch = clip(tip, Some("clip-path 1s linear"));
        patch.animation = row.into();
        patch.mask.set(StyleId::Animation);
        patch
    };
    let starts = with_animation(30, "hold 600ms linear");
    commit(
        &mut kernel,
        &mut engine,
        2,
        &[Op::SetStyle {
            id: BOX,
            patch: starts,
        }],
    );
    engine.advance(0.5).unwrap();
    assert_eq!(
        tip(&engine, node),
        Some(10.0),
        "the animation, not 39 on the way to 30"
    );
    assert_eq!(engine.clip_ends(node), None, "no transition runs");
    let stops = with_animation(20, "none");
    commit(
        &mut kernel,
        &mut engine,
        3,
        &[Op::SetStyle {
            id: BOX,
            patch: stops,
        }],
    );
    assert_eq!(engine.clip_ends(node), None, "nor when it stops");
    assert_eq!(tip(&engine, node), None, "the row shows");
}

/// A clip that changes while no declaration covers it settles at once, and
/// `transition: none` mid-run stops it.
#[test]
fn an_uncovered_clip_settles_at_once_and_none_stops_a_run() {
    exact_motion::link_transitions();
    let (mut kernel, mut engine, node) = mounted(None);
    commit(
        &mut kernel,
        &mut engine,
        2,
        &[Op::SetStyle {
            id: BOX,
            patch: clip(40, None),
        }],
    );
    assert_eq!(tip(&engine, node), None);
    commit(
        &mut kernel,
        &mut engine,
        3,
        &[Op::SetStyle {
            id: BOX,
            patch: clip(48, Some("clip-path 1s linear")),
        }],
    );
    assert!(engine.is_active(node, Property::ClipPath));
    commit(
        &mut kernel,
        &mut engine,
        4,
        &[Op::SetStyle {
            id: BOX,
            patch: clip(48, Some("none")),
        }],
    );
    assert!(!engine.is_active(node, Property::ClipPath));
}

/// CSS Transitions 2 §3: a box that stops being rendered cancels its run,
/// though the commit never touched it (its parent took `display: none`),
/// and shown again with a new clip it takes it at once.
#[test]
fn a_hidden_parent_cancels_its_childs_run() {
    exact_motion::link_transitions();
    let (mut kernel, mut engine, node) = mounted(Some("clip-path 1s linear"));
    commit(
        &mut kernel,
        &mut engine,
        2,
        &[Op::SetStyle {
            id: BOX,
            patch: clip(40, Some("clip-path 1s linear")),
        }],
    );
    assert!(engine.is_active(node, Property::ClipPath));
    commit(
        &mut kernel,
        &mut engine,
        3,
        &[Op::SetStyle {
            id: PARENT,
            patch: display(true),
        }],
    );
    assert!(
        !engine.is_active(node, Property::ClipPath),
        "not rendered: cancelled"
    );
    commit(
        &mut kernel,
        &mut engine,
        4,
        &[
            Op::SetStyle {
                id: PARENT,
                patch: display(false),
            },
            Op::SetStyle {
                id: BOX,
                patch: clip(48, Some("clip-path 1s linear")),
            },
        ],
    );
    assert!(
        !engine.is_active(node, Property::ClipPath),
        "rendered again: at once"
    );
}

/// A subtree detached mid-run is cancelled, and attached again it takes its
/// clip at once; a box moved between rendered parents keeps its run, as
/// DOM's `moveBefore()` keeps state, and one moved under a hidden parent
/// is cancelled.
#[test]
fn a_detached_box_is_cancelled_and_a_moved_one_keeps_its_run() {
    exact_motion::link_transitions();
    let (mut kernel, mut engine, node) = mounted(Some("clip-path 1s linear"));
    commit(
        &mut kernel,
        &mut engine,
        2,
        &[Op::SetStyle {
            id: BOX,
            patch: clip(40, Some("clip-path 1s linear")),
        }],
    );
    commit(
        &mut kernel,
        &mut engine,
        3,
        &[Op::SetChildren {
            id: PARENT,
            children: vec![],
        }],
    );
    assert!(
        !engine.is_active(node, Property::ClipPath),
        "detached: cancelled"
    );
    commit(
        &mut kernel,
        &mut engine,
        4,
        &[Op::SetChildren {
            id: PARENT,
            children: vec![BOX],
        }],
    );
    assert!(
        !engine.is_active(node, Property::ClipPath),
        "attached again: no run"
    );
    assert_eq!(tip(&engine, node), None);

    commit(
        &mut kernel,
        &mut engine,
        5,
        &[Op::SetStyle {
            id: BOX,
            patch: clip(48, Some("clip-path 1s linear")),
        }],
    );
    assert!(engine.is_active(node, Property::ClipPath));
    commit(
        &mut kernel,
        &mut engine,
        6,
        &[Op::SetChildren {
            id: OTHER,
            children: vec![BOX],
        }],
    );
    assert!(
        engine.is_active(node, Property::ClipPath),
        "moved under another rendered parent: it runs on"
    );
    commit(
        &mut kernel,
        &mut engine,
        7,
        &[Op::SetStyle {
            id: PARENT,
            patch: display(true),
        }],
    );
    commit(
        &mut kernel,
        &mut engine,
        8,
        &[Op::SetChildren {
            id: PARENT,
            children: vec![BOX],
        }],
    );
    assert!(
        !engine.is_active(node, Property::ClipPath),
        "moved under a hidden parent: cancelled"
    );
}

/// A box under a hidden parent, moved in one commit into a wrapper the
/// commit makes and attached where it renders, is observed then: its next
/// compatible change moves.
#[test]
fn a_box_attached_through_a_new_wrapper_is_observed() {
    exact_motion::link_transitions();
    let (mut kernel, mut engine, node) = mounted(Some("clip-path 1s linear"));
    commit(
        &mut kernel,
        &mut engine,
        2,
        &[Op::SetStyle {
            id: PARENT,
            patch: display(true),
        }],
    );
    commit(
        &mut kernel,
        &mut engine,
        3,
        &[
            Op::CreateView {
                id: 9,
                node_type: NodeType::View,
            },
            Op::SetChildren {
                id: 9,
                children: vec![BOX],
            },
            Op::SetChildren {
                id: ROOT,
                children: vec![PARENT, OTHER, 9],
            },
        ],
    );
    commit(
        &mut kernel,
        &mut engine,
        4,
        &[Op::SetStyle {
            id: BOX,
            patch: clip(40, Some("clip-path 1s linear")),
        }],
    );
    assert!(
        engine.is_active(node, Property::ClipPath),
        "observed as it showed, so the change moves"
    );
}

/// A parent hidden and its child detached in one commit: the child is not
/// rendered, so its run is cancelled, though the display walk no longer
/// finds it under the parent.
#[test]
fn a_child_detached_as_its_parent_hides_is_cancelled() {
    exact_motion::link_transitions();
    let (mut kernel, mut engine, node) = mounted(Some("clip-path 1s linear"));
    commit(
        &mut kernel,
        &mut engine,
        2,
        &[Op::SetStyle {
            id: BOX,
            patch: clip(40, Some("clip-path 1s linear")),
        }],
    );
    assert!(engine.is_active(node, Property::ClipPath));
    commit(
        &mut kernel,
        &mut engine,
        3,
        &[
            Op::SetStyle {
                id: PARENT,
                patch: display(true),
            },
            Op::SetChildren {
                id: PARENT,
                children: vec![],
            },
        ],
    );
    assert!(!engine.is_active(node, Property::ClipPath));
}

/// LLP 1003.003 D6: what a commit leaves rendered decides, whatever order
/// its ops take a box there in: hiding or detaching its parent, then moving
/// it to a box that is not rendered, cancels its run.
#[test]
fn a_box_moved_from_a_parent_the_commit_hid_or_detached_is_cancelled() {
    exact_motion::link_transitions();
    let start = |kernel: &mut Kernel, engine: &mut Engine, node| {
        commit(
            kernel,
            engine,
            3,
            &[Op::SetStyle {
                id: BOX,
                patch: clip(40, Some("clip-path 1s linear")),
            }],
        );
        assert!(engine.is_active(node, Property::ClipPath));
    };
    // Hidden, then moved under a box already hidden
    let (mut kernel, mut engine, node) = mounted(Some("clip-path 1s linear"));
    commit(
        &mut kernel,
        &mut engine,
        2,
        &[Op::SetStyle {
            id: OTHER,
            patch: display(true),
        }],
    );
    start(&mut kernel, &mut engine, node);
    commit(
        &mut kernel,
        &mut engine,
        4,
        &[
            Op::SetStyle {
                id: PARENT,
                patch: display(true),
            },
            Op::SetChildren {
                id: OTHER,
                children: vec![BOX],
            },
        ],
    );
    assert!(!engine.is_active(node, Property::ClipPath));
    commit(
        &mut kernel,
        &mut engine,
        5,
        &[Op::SetStyle {
            id: OTHER,
            patch: display(false),
        }],
    );
    assert!(
        !engine.is_active(node, Property::ClipPath),
        "shown again, at its clip"
    );
    commit(
        &mut kernel,
        &mut engine,
        6,
        &[Op::SetStyle {
            id: BOX,
            patch: clip(48, Some("clip-path 1s linear")),
        }],
    );
    assert!(
        engine.is_active(node, Property::ClipPath),
        "and moves from it"
    );
    // Detached, then moved under a box no root reaches
    let (mut kernel, mut engine, node) = mounted(Some("clip-path 1s linear"));
    start(&mut kernel, &mut engine, node);
    commit(
        &mut kernel,
        &mut engine,
        4,
        &[
            Op::SetChildren {
                id: ROOT,
                children: vec![OTHER],
            },
            Op::CreateView {
                id: 5,
                node_type: NodeType::View,
            },
            Op::SetChildren {
                id: 5,
                children: vec![BOX],
            },
        ],
    );
    assert!(!engine.is_active(node, Property::ClipPath));
}

/// Hiding or detaching a parent (or hiding the box itself) cancels a child's
/// active clip transition even when the child's authored `clip-path` row was
/// changed to `none` under clip keyframes.
#[test]
fn hiding_or_detaching_cancels_active_clip_track_whose_row_is_none() {
    exact_motion::link_transitions();
    exact_motion::link_animations();
    let hold = path_clip(10);
    let rule =
        exact_motion::Keyframes::parse(&format!("from{{clip-path:{hold}}}to{{clip-path:{hold}}}"))
            .unwrap();
    let none_under_keyframes = || {
        let mut row = exact_motion::Animations::parse("hold 500ms linear").unwrap();
        row.resolve(|_| Some(&rule));
        let mut s = StyleProps::default();
        s.set_dynamic(StyleId::ClipPath, &StyleValue::Text("none".into()))
            .unwrap();
        s.set_dynamic(
            StyleId::Transition,
            &StyleValue::Text("clip-path 2s linear".into()),
        )
        .unwrap();
        s.animation = row.into();
        s.mask.set(StyleId::Animation);
        Box::new(s)
    };
    let setup = || {
        let (mut kernel, mut engine, node) = mounted(Some("clip-path 2s linear"));
        commit(
            &mut kernel,
            &mut engine,
            2,
            &[Op::SetStyle {
                id: BOX,
                patch: clip(40, Some("clip-path 2s linear")),
            }],
        );
        engine.advance(0.25).unwrap();
        commit(
            &mut kernel,
            &mut engine,
            3,
            &[Op::SetStyle {
                id: BOX,
                patch: none_under_keyframes(),
            }],
        );
        assert!(engine.is_active(node, Property::ClipPath));
        (kernel, engine, node)
    };

    // Hide parent, then show parent again: restarted keyframes end at 0.75s
    // and the old path transition must be gone.
    let (mut kernel, mut engine, node) = setup();
    commit(
        &mut kernel,
        &mut engine,
        4,
        &[Op::SetStyle {
            id: PARENT,
            patch: display(true),
        }],
    );
    assert!(
        !engine.is_active(node, Property::ClipPath),
        "hiding parent cancels active clip transition even when row is none"
    );
    commit(
        &mut kernel,
        &mut engine,
        5,
        &[Op::SetStyle {
            id: PARENT,
            patch: display(false),
        }],
    );
    engine.advance(1.0).unwrap();
    assert_eq!(
        tip(&engine, node),
        None,
        "no stale transitioning path after keyframes end"
    );

    // Detach parent, then reattach: active clip transition must be cancelled.
    let (mut kernel, mut engine, node) = setup();
    commit(
        &mut kernel,
        &mut engine,
        4,
        &[Op::SetChildren {
            id: ROOT,
            children: vec![OTHER],
        }],
    );
    assert!(
        !engine.is_active(node, Property::ClipPath),
        "detaching parent cancels active clip transition even when row is none"
    );

    // Hide the box itself: active clip transition must be cancelled.
    let (mut kernel, mut engine, node) = setup();
    let mut hide_self = none_under_keyframes();
    hide_self
        .set_dynamic(StyleId::Display, &StyleValue::Text("none".into()))
        .unwrap();
    commit(
        &mut kernel,
        &mut engine,
        4,
        &[Op::SetStyle {
            id: BOX,
            patch: hide_self,
        }],
    );
    assert!(
        !engine.is_active(node, Property::ClipPath),
        "hiding self cancels active clip transition even when row is none"
    );
}

/// A replaced animation suppresses transitions across its own commit's
/// `motion_sync` and `paint_sync`, but not in a second distinct commit at the
/// same clock timestamp (with or without `frame()` between commits).
#[test]
fn replaced_animation_scopes_to_one_commit_including_paint() {
    use exact_kernel::motion::PaintMotion;
    exact_motion::link_transitions();
    exact_motion::link_animations();
    let rule = exact_motion::Keyframes::parse(
        "from{clip-path:inset(40px);background-color:#ff0000}to{clip-path:inset(40px);background-color:#ff0000}",
    )
    .unwrap();
    let styled = |clip_css: &str, color_css: &str, anim: bool| {
        let mut s = StyleProps::default();
        s.set_dynamic(StyleId::ClipPath, &StyleValue::Text(clip_css.into()))
            .unwrap();
        s.set_dynamic(
            StyleId::BackgroundColor,
            &StyleValue::Text(color_css.into()),
        )
        .unwrap();
        s.set_dynamic(
            StyleId::Transition,
            &StyleValue::Text("clip-path 1s linear, background-color 1s linear".into()),
        )
        .unwrap();
        if anim {
            let mut row = exact_motion::Animations::parse("hold 1s linear").unwrap();
            row.resolve(|_| Some(&rule));
            s.animation = row.into();
        }
        s.mask.set(StyleId::Animation);
        Box::new(s)
    };

    let mut k = Kernel::with_monospace();
    let mut e = Engine::new();
    let mut paint = PaintMotion::default();
    let r1 = k
        .apply(
            0,
            1,
            &[
                Op::CreateView {
                    id: ROOT,
                    node_type: NodeType::View,
                },
                Op::CreateView {
                    id: BOX,
                    node_type: NodeType::View,
                },
                Op::SetStyle {
                    id: BOX,
                    patch: styled("inset(0px)", "#0000ff", true),
                },
                Op::SetChildren {
                    id: ROOT,
                    children: vec![BOX],
                },
                Op::AttachRoot { id: ROOT },
            ],
        )
        .unwrap();
    k.motion_sync(&r1).apply(&mut e).unwrap();
    paint.sync(&k, &r1, &mut e);
    let _ = e.frame();
    let node = motion_node(k.node(BOX).unwrap().key);

    // Same commit removes animation AND changes clip/color -> paint_sync still
    // sees the replaced animation and suppresses the background-color transition.
    e.advance(0.25).unwrap();
    let r2 = k
        .apply(
            0,
            2,
            &[Op::SetStyle {
                id: BOX,
                patch: styled("inset(100px)", "#00ff00", false),
            }],
        )
        .unwrap();
    k.motion_sync(&r2).apply(&mut e).unwrap();
    paint.sync(&k, &r2, &mut e);
    assert!(
        !e.is_active(node, Property::ClipPath),
        "same commit removing animation suppresses clip transition"
    );
    assert!(
        !e.is_active(node, Property::BackgroundColor),
        "same commit's paint_sync still sees replaced animation and suppresses background-color transition"
    );
    let _ = e.frame();

    // Commit A removes animation at 0.75s; Commit B at the SAME 0.75s
    // timestamp (without even calling `frame()`) changes clip-path and color.
    e.advance(0.5).unwrap();
    let r3 = k
        .apply(
            0,
            3,
            &[Op::SetStyle {
                id: BOX,
                patch: styled("inset(100px)", "#00ff00", true),
            }],
        )
        .unwrap();
    k.motion_sync(&r3).apply(&mut e).unwrap();
    paint.sync(&k, &r3, &mut e);
    let _ = e.frame();

    e.advance(0.75).unwrap();
    let r4 = k
        .apply(
            0,
            4,
            &[Op::SetStyle {
                id: BOX,
                patch: styled("inset(100px)", "#00ff00", false),
            }],
        )
        .unwrap();
    k.motion_sync(&r4).apply(&mut e).unwrap();
    paint.sync(&k, &r4, &mut e);
    // Distinct paint-only commit at the exact same 0.75s timestamp (empty
    // primary `motion_sync`, no advance, no frame): must still start the
    // background-color transition.
    let mut color_only = StyleProps::default();
    color_only
        .set_dynamic(
            StyleId::BackgroundColor,
            &StyleValue::Text("#0000ff".into()),
        )
        .unwrap();
    let r5 = k
        .apply(
            0,
            5,
            &[Op::SetStyle {
                id: BOX,
                patch: Box::new(color_only),
            }],
        )
        .unwrap();
    k.motion_sync(&r5).apply(&mut e).unwrap();
    paint.sync(&k, &r5, &mut e);
    assert!(
        e.is_active(node, Property::BackgroundColor),
        "paint-only second commit at same timestamp must start background-color transition"
    );

    // Distinct clip commit at the same 0.75s timestamp also starts its clip transition.
    let r6 = k
        .apply(
            0,
            6,
            &[Op::SetStyle {
                id: BOX,
                patch: styled("inset(0px)", "#0000ff", false),
            }],
        )
        .unwrap();
    k.motion_sync(&r6).apply(&mut e).unwrap();
    paint.sync(&k, &r6, &mut e);
    assert!(
        e.is_active(node, Property::ClipPath),
        "second commit at same timestamp must start clip transition"
    );
}

/// Detaching an ancestor cancels descendant animations and reattaching restarts
/// them from 0% (matching Chromium), even when the descendant's own style did
/// not change.
#[test]
fn detaching_and_reattaching_parent_cancels_and_restarts_descendant_animation() {
    exact_motion::link_animations();
    let rule = exact_motion::Keyframes::parse(
        "from{clip-path:inset(0 100% 0 0)}to{clip-path:inset(0 0 0 0)}",
    )
    .unwrap();
    let mut anim = exact_motion::Animations::parse("reveal 600ms linear").unwrap();
    anim.resolve(|_| Some(&rule));
    let mut chart_style = StyleProps::default();
    chart_style.animation = anim.into();
    chart_style.mask.set(StyleId::Animation);

    let mut k = Kernel::with_monospace();
    let view = |id| Op::CreateView {
        id,
        node_type: NodeType::View,
    };
    let r1 = k
        .apply(
            0,
            1,
            &[
                view(ROOT),
                view(PARENT),
                view(BOX),
                Op::SetStyle {
                    id: BOX,
                    patch: Box::new(chart_style),
                },
                Op::SetChildren {
                    id: PARENT,
                    children: vec![BOX],
                },
                Op::SetChildren {
                    id: ROOT,
                    children: vec![PARENT],
                },
                Op::AttachRoot { id: ROOT },
            ],
        )
        .unwrap();
    let mut e = Engine::new();
    k.motion_sync(&r1).apply(&mut e).unwrap();
    let node = motion_node(k.node(BOX).unwrap().key);

    let right_pct = |e: &Engine| match e.presented_clip(node) {
        Some(exact_motion::ClipValue::Inset { edges, .. }) => Some(edges[1].pct),
        _ => None,
    };

    // 200 ms into the 600 ms linear reveal: right inset is 2/3 (66.67%).
    e.advance(0.2).unwrap();
    let mid = right_pct(&e).expect("reveal active at 200 ms");
    assert!((mid - 200.0 / 3.0).abs() < 1e-4, "mid={mid}");

    // Detach PARENT (without touching BOX's own style).
    commit(
        &mut k,
        &mut e,
        2,
        &[Op::SetChildren {
            id: ROOT,
            children: vec![],
        }],
    );
    assert!(
        e.animation_plays(node).is_empty(),
        "detaching ancestor must cancel descendant animation"
    );

    // Advance past the original 600 ms end while detached, then reattach PARENT.
    e.advance(0.8).unwrap();
    commit(
        &mut k,
        &mut e,
        3,
        &[Op::SetChildren {
            id: ROOT,
            children: vec![PARENT],
        }],
    );
    assert_eq!(
        e.animation_plays(node).len(),
        1,
        "reattaching ancestor must restart descendant animation"
    );
    assert_eq!(
        right_pct(&e),
        Some(100.0),
        "reattached chart must restart reveal at 100% right inset"
    );
    e.advance(1.1).unwrap();
    let half = right_pct(&e).expect("restarted reveal halfway at +300 ms");
    assert!((half - 50.0).abs() < 1e-4, "half={half}");
}
