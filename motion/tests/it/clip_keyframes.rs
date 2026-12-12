//! A box's `clip-path` in `@keyframes` (LLP 1003.003, expo/exact#3616): each
//! interval moves between two clips that interpolate (CSS Shapes 1,
//! "Interpolation of Basic Shapes") and flips half way between two that do
//! not (Web Animations 1, the discrete animation type); an undeclared `0%`
//! or `100%` is the clip below, the row's or an earlier animation's; fill,
//! direction and iterations are CSS Animations 1's; a running transition is
//! above the animation (CSS Cascade 5 §6.1).

use exact_motion::{
    AnimationError, Animations, ClipLength, ClipRadius, ClipValue, Easing, Engine, Keyframes,
    ListValue, ParseError, PathCommand, PathValue, Property, Transitions, MAX_KEYFRAMES,
    MAX_PATH_COMMANDS, MAX_POLYGON_POINTS,
};

const NODE: u64 = 5;

/// The issue's reveal, left to right.
const REVEAL: &str = "from{clip-path:inset(0 100% 0 0)}to{clip-path:inset(0 0 0 0)}";

fn clip(css: &str) -> ClipValue {
    ClipValue::parse(css).unwrap_or_else(|| panic!("`{css}` parses"))
}

fn row(shorthand: &str, frames: &str) -> Animations {
    exact_motion::link_animations();
    exact_motion::link_transitions();
    let rule = Keyframes::parse(frames).unwrap_or_else(|e| panic!("{frames}: {e:?}"));
    let mut a = Animations::parse(shorthand).unwrap();
    assert!(a.resolve(|_| Some(&rule)).is_empty());
    a
}

/// An engine playing `shorthand` over `frames` on a box whose row is `clip`.
fn playing(shorthand: &str, frames: &str, clip: ClipValue) -> Engine {
    let mut e = Engine::new();
    e.observe_clip(NODE, Some(clip), true);
    e.set_animations(NODE, &row(shorthand, frames)).unwrap();
    e
}

fn shown_at(e: &mut Engine, seconds: f64) -> Option<String> {
    e.advance(seconds).unwrap();
    e.presented_clip(NODE).map(|c| c.to_css())
}

fn repaints(e: &mut Engine) -> bool {
    (e.frame().iter()).any(|p| p.node == NODE && p.property == Property::ClipPath)
}

/// expo/exact#3616: `reveal 600ms ease-out` on a box with no clip of its own
/// moves the right inset each frame, and with no fill the box is whole from
/// the frame its animation ends.
#[test]
fn the_reveal_moves_its_right_inset_and_ends_on_the_row() {
    let mut e = playing("reveal 600ms ease-out", REVEAL, ClipValue::None);
    for ms in [0.0, 150.0, 300.0, 450.0] {
        e.advance(ms / 1000.0).unwrap();
        let Some(ClipValue::Inset { edges, rx, ry }) = e.presented_clip(NODE) else {
            panic!("{ms} ms: an inset");
        };
        let right = 100.0 * (1.0 - Easing::EaseOut.progress(ms / 600.0));
        assert!((edges[1].pct - right).abs() < 1e-9, "{ms} ms: {edges:?}");
        assert_eq!([edges[0], edges[2], edges[3]], [ClipLength::ZERO; 3]);
        assert_eq!((rx, ry), ([ClipLength::ZERO; 4], [ClipLength::ZERO; 4]));
        assert!(repaints(&mut e), "{ms} ms: the frame repaints the clip");
    }
    assert_eq!(shown_at(&mut e, 0.6), None, "fill `none`: the row");
    assert!(repaints(&mut e), "the frame that ends it shows the row");
    e.advance(0.7).unwrap();
    e.frame();
    assert!(e.quiescent());
    e.advance(0.8).unwrap();
    assert!(!repaints(&mut e), "nothing at rest");
}

/// CSS Animations 1 §3: `backwards` holds the first keyframe through the
/// delay, `forwards` the last after the end, `both` each, `none` neither.
#[test]
fn fill_holds_the_ends_it_names() {
    let first = Some("inset(0px 100% 0px 0px)");
    let last = Some("inset(0px 0px 0px 0px)");
    for (fill, delay, end) in [
        ("none", None, None),
        ("forwards", None, last),
        ("backwards", first, None),
        ("both", first, last),
    ] {
        let mut e = playing(
            &format!("reveal 1s linear 1s {fill}"),
            REVEAL,
            ClipValue::None,
        );
        assert_eq!(shown_at(&mut e, 0.5).as_deref(), delay, "{fill}: delay");
        let half = shown_at(&mut e, 1.5);
        assert_eq!(half.as_deref(), Some("inset(0px 50% 0px 0px)"), "{fill}");
        assert_eq!(shown_at(&mut e, 3.0).as_deref(), end, "{fill}: after");
    }
}

/// CSS Animations 1 §3: `reverse` plays from `to`; `alternate` turns back
/// each second iteration; the iteration count ends it.
#[test]
fn direction_and_iterations_play_as_css_says() {
    let mut e = playing("reveal 1s linear reverse", REVEAL, ClipValue::None);
    assert_eq!(
        shown_at(&mut e, 0.25).as_deref(),
        Some("inset(0px 25% 0px 0px)")
    );
    let mut e = playing("reveal 1s linear 2 alternate", REVEAL, ClipValue::None);
    assert_eq!(
        shown_at(&mut e, 0.25).as_deref(),
        Some("inset(0px 75% 0px 0px)")
    );
    assert_eq!(
        shown_at(&mut e, 1.25).as_deref(),
        Some("inset(0px 25% 0px 0px)"),
        "the second iteration runs back"
    );
    assert_eq!(shown_at(&mut e, 2.0), None, "two iterations, then the row");
}

/// Web Animations 1: each interval interpolates when its two clips do
/// and otherwise shows the first until half way through its eased progress;
/// a keyframe that leaves `0%` or `100%` out takes the row's clip there.
#[test]
fn each_interval_interpolates_or_flips_half_way() {
    let frames = "from{clip-path:inset(10px)}50%{clip-path:circle(10px at 50% 50%)}to{clip-path:circle(30px at 50% 50%)}";
    let mut e = playing("k 1s linear", frames, ClipValue::None);
    let flip = [
        (0.2, "inset(10px 10px 10px 10px)"),
        (0.3, "circle(10px at 50% 50%)"),
        (0.75, "circle(20px at 50% 50%)"),
    ];
    for (t, css) in flip {
        assert_eq!(shown_at(&mut e, t).as_deref(), Some(css), "{t}");
    }
    let counts = "from{clip-path:polygon(0 0, 10px 0, 0 10px)}to{clip-path:polygon(0 0, 20px 0, 20px 20px, 0 20px)}";
    let mut e = playing("k 1s linear", counts, ClipValue::None);
    assert_eq!(
        shown_at(&mut e, 0.4).as_deref(),
        Some("polygon(0px 0px, 10px 0px, 0px 10px)")
    );
    assert_eq!(
        shown_at(&mut e, 0.6).as_deref(),
        Some("polygon(0px 0px, 20px 0px, 20px 20px, 0px 20px)"),
        "three points do not move to four"
    );
    let to = "to{clip-path:inset(30px)}";
    let mut e = playing("k 1s linear", to, clip("inset(10px)"));
    assert_eq!(
        shown_at(&mut e, 0.5).as_deref(),
        Some("inset(20px 20px 20px 20px)"),
        "from the row's inset"
    );
    let mut e = playing("k 1s linear", to, ClipValue::None);
    assert_eq!(shown_at(&mut e, 0.4).as_deref(), Some("none"));
    assert_eq!(
        shown_at(&mut e, 0.6).as_deref(),
        Some("inset(30px 30px 30px 30px)"),
        "`none` and a shape flip half way"
    );
}

/// A transition running when keyframes start is above them, as CSS cascades
/// transitions over animations; the animation, whose clock ran on, shows
/// when the transition ends. A picture hold shows the transition at its end,
/// the row, and leaves the animation playing.
#[test]
fn a_running_transition_wins_and_the_animation_shows_after_it() {
    exact_motion::link_transitions();
    let mut e = Engine::new();
    e.observe_clip(NODE, Some(clip("inset(0px)")), true);
    e.set_transitions(NODE, Transitions::parse("clip-path 1s linear").unwrap())
        .unwrap();
    e.observe_clip(NODE, Some(clip("inset(20px)")), false);
    e.advance(0.5).unwrap();
    e.set_animations(NODE, &row("reveal 4s linear", REVEAL))
        .unwrap();
    assert_eq!(
        shown_at(&mut e, 0.75).as_deref(),
        Some("inset(15px 15px 15px 15px)"),
        "the transition, three quarters through"
    );
    e.set_picture_hold(true);
    assert_eq!(e.presented_clip(NODE), None, "held: the transition's end");
    e.set_picture_hold(false);
    assert_eq!(
        shown_at(&mut e, 1.5).as_deref(),
        Some("inset(0px 75% 0px 0px)"),
        "the animation, a second into its four"
    );
    e.set_picture_hold(true);
    assert_eq!(
        e.presented_clip(NODE).map(|c| c.to_css()).as_deref(),
        Some("inset(0px 75% 0px 0px)"),
        "a hold leaves an animation playing"
    );
}

/// A row change under keyframes that move the clip starts no transition,
/// as in Chromium: the clip before and after it is the animation's.
#[test]
fn a_change_under_clip_keyframes_starts_no_transition() {
    let hold = "from{clip-path:inset(40px)}to{clip-path:inset(40px)}";
    let mut e = playing("hold 2s linear", hold, clip("inset(0px)"));
    e.set_transitions(NODE, Transitions::parse("clip-path 1s linear").unwrap())
        .unwrap();
    e.observe_clip(NODE, Some(clip("inset(20px)")), false);
    assert_eq!(
        shown_at(&mut e, 0.5).as_deref(),
        Some("inset(40px 40px 40px 40px)"),
        "the animation, not a transition"
    );
    assert_eq!(e.clip_ends(NODE), None, "no transition runs");
    assert_eq!(shown_at(&mut e, 2.5), None, "it ended: the row shows");
}

/// A row change under keyframes leaves a running transition as it was, as
/// in Chromium: it ends when and where it would have, then the animation
/// shows, and keyframes that start later move from the new row.
#[test]
fn a_change_under_clip_keyframes_leaves_a_running_transition_as_it_was() {
    exact_motion::link_transitions();
    let mut e = Engine::new();
    e.observe_clip(NODE, Some(clip("inset(0px)")), true);
    e.set_transitions(NODE, Transitions::parse("clip-path 1s linear").unwrap())
        .unwrap();
    e.observe_clip(NODE, Some(clip("inset(20px)")), false);
    e.advance(0.25).unwrap();
    let hold = "from{clip-path:inset(40px)}to{clip-path:inset(40px)}";
    e.set_animations(NODE, &row("hold 1s linear", hold))
        .unwrap();
    e.advance(0.5).unwrap();
    e.observe_clip(NODE, Some(clip("inset(60px)")), false);
    assert_eq!(
        shown_at(&mut e, 0.75).as_deref(),
        Some("inset(15px 15px 15px 15px)"),
        "the transition, on its curve"
    );
    assert_eq!(
        shown_at(&mut e, 1.0).as_deref(),
        Some("inset(40px 40px 40px 40px)"),
        "it ended on time: the animation"
    );
    assert_eq!(shown_at(&mut e, 1.5), None, "the animation ended");
    let grow = "to{clip-path:inset(80px)}";
    e.set_animations(NODE, &row("grow 1s linear", grow))
        .unwrap();
    assert_eq!(
        shown_at(&mut e, 2.0).as_deref(),
        Some("inset(70px 70px 70px 70px)"),
        "from the new row's 60px"
    );
}

/// CSS's composite order (Web Animations 1, "The effect stack"): a later
/// animation's missing `0%` is what the one below it makes, not the row's
/// clip, and the clock wakes for it each frame.
#[test]
fn a_later_animation_moves_from_the_one_below_it() {
    exact_motion::link_animations();
    let hold = Keyframes::parse("from{clip-path:inset(40px)}to{clip-path:inset(40px)}").unwrap();
    let grow = Keyframes::parse("to{clip-path:inset(80px)}").unwrap();
    let mut both = Animations::parse("hold 1s linear, grow 1s linear").unwrap();
    let rules = |name: &str| match name {
        "hold" => Some(&hold),
        "grow" => Some(&grow),
        _ => None,
    };
    assert!(both.resolve(rules).is_empty());
    let mut e = Engine::new();
    e.observe_clip(NODE, Some(clip("inset(80px)")), true);
    e.set_animations(NODE, &both).unwrap();
    assert_eq!(
        shown_at(&mut e, 0.25).as_deref(),
        Some("inset(50px 50px 50px 50px)"),
        "from the 40px below it, not the row's 80px"
    );
    assert_eq!(e.next_change(), Some(0.25), "it moves every frame");
}

/// A box whose clip the engine forgets (it stops being rendered, or takes a
/// `url()`) or hears of anew repaints keyframes whose missing end read it.
#[test]
fn a_forgotten_clip_repaints_the_animation_that_read_it() {
    let paused = "k 1s linear paused";
    let mut e = playing(paused, "to{clip-path:inset(30px)}", clip("inset(10px)"));
    assert_eq!(
        e.presented_clip(NODE).map(|c| c.to_css()).as_deref(),
        Some("inset(10px 10px 10px 10px)")
    );
    e.frame();
    e.observe_clip(NODE, None, false);
    assert!(repaints(&mut e), "its `0%` is `none` now");
    assert_eq!(
        e.presented_clip(NODE).map(|c| c.to_css()).as_deref(),
        Some("none")
    );
    e.observe_clip(NODE, Some(clip("inset(10px)")), true);
    assert!(repaints(&mut e), "its `0%` is the new clip");
}

/// A keyframe takes `clip-path` as the row does and refuses what no host
/// draws in one: `url()`, `d` and `filter` (until their keyframes are
/// drawn) and `height`. The text the compiler stores parses back to the
/// same keyframes. A value past the bounds a wire row or a plan may carry
/// is refused by name.
#[test]
fn a_keyframe_takes_a_box_clip_and_refuses_the_rest() {
    exact_motion::link_animations();
    let frames = "from{clip-path:path(evenodd, 'm0 0h10v10z')}50%{clip-path:circle(closest-side at left top)}to{clip-path:ellipse(1px 2% at 3px 4%);opacity:0.5}";
    let k = Keyframes::parse(frames).unwrap();
    assert_eq!(Keyframes::parse(&k.css()).unwrap(), k);
    assert_eq!(
        k.properties(),
        [Property::Opacity, Property::ClipPath],
        "a list joins the properties the engine marks"
    );
    for refused in [
        "to{clip-path:url(#c)}",
        "to{clip-path:inset(1em)}",
        "to{d:path('M0 0H1')}",
        "to{filter:blur(2px)}",
        "to{height:10px}",
    ] {
        assert!(Keyframes::parse(refused).is_err(), "{refused}");
    }
    let validate = |list: ListValue| {
        let mut frame = k.0[0].clone();
        frame.lists = vec![list];
        Keyframes(vec![frame].into()).validate()
    };
    let points = vec![[ClipLength::ZERO; 2]; MAX_POLYGON_POINTS + 1];
    assert_eq!(
        validate(ListValue::Clip(ClipValue::Polygon {
            even_odd: false,
            points,
        })),
        Err(AnimationError::TooManyPolygonPoints)
    );
    let line = PathCommand {
        verb: b'L',
        args: [1.0; 7],
    };
    let mut commands = vec![line; MAX_PATH_COMMANDS];
    commands[0].verb = b'M';
    let path = |commands: Vec<PathCommand>| {
        ListValue::Clip(ClipValue::Path {
            even_odd: false,
            path: PathValue(commands),
        })
    };
    assert_eq!(validate(path(commands.clone())), Ok(()));
    commands.push(line);
    assert_eq!(
        validate(path(commands)),
        Err(AnimationError::TooManyPathCommands)
    );
    assert_eq!(
        validate(path(vec![line])),
        Err(AnimationError::InvalidClip),
        "a path begins with a move"
    );
    // CSS Shapes 1 refuses a negative radius, and Apple reads `[-1, 0]` and
    // `[-2, 0]` as `closest-side` and `farthest-side`.
    let px = |px: f64| ClipLength { px, pct: 0.0 };
    let centre = [ClipLength::pct(50.0); 2];
    let mut corners = [ClipLength::ZERO; 4];
    corners[2] = px(-5.0);
    for negative in [
        ClipValue::Circle {
            center: centre,
            radius: ClipRadius::Length(px(-1.0)),
        },
        ClipValue::Ellipse {
            center: centre,
            radii: [ClipRadius::Closest, ClipRadius::Length(px(-2.0))],
        },
        ClipValue::Inset {
            edges: [ClipLength::ZERO; 4],
            rx: [ClipLength::ZERO; 4],
            ry: corners,
        },
    ] {
        let css = negative.to_css();
        let refused = validate(ListValue::Clip(negative));
        assert_eq!(refused, Err(AnimationError::InvalidClip), "{css}");
    }
    let outset = clip("inset(-5px)");
    assert_eq!(validate(ListValue::Clip(outset)), Ok(()), "an edge may be");
}

/// A rule's size is bounded as it is read: a value past its bound before
/// its selectors copy it, and a keyframe past [`MAX_KEYFRAMES`] before it is
/// made.
#[test]
fn a_rule_past_its_bounds_is_refused_as_it_is_read() {
    exact_motion::link_animations();
    let refused = |frames: &str| match Keyframes::parse(frames) {
        Err(ParseError::InvalidAnimation(e)) => e,
        other => panic!("{other:?}"),
    };
    let points = vec!["0 0"; MAX_POLYGON_POINTS + 1].join(",");
    let wide = format!("0%,50%{{clip-path:polygon({points})}}");
    assert_eq!(refused(&wide), AnimationError::TooManyPolygonPoints);
    let selectors: Vec<String> = (0..=MAX_KEYFRAMES).map(|i| format!("{i}%")).collect();
    let many = format!("{}{{clip-path:inset(1px)}}", selectors.join(","));
    assert_eq!(refused(&many), AnimationError::TooManyKeyframes);
}

/// After an overlapping animation ends, restyling a box whose row diverged
/// under the animation retargets the running clip transition from its current
/// position to the row, matching Chromium.
#[test]
fn restyle_after_overlapping_animation_ends_retargets_clip_transition() {
    exact_motion::link_transitions();
    exact_motion::link_animations();
    let mut e = Engine::new();
    e.set_transitions(NODE, Transitions::parse("clip-path 1s linear").unwrap())
        .unwrap();
    e.observe_clip(NODE, Some(clip("inset(0px)")), true);
    e.observe_clip(NODE, Some(clip("inset(100px)")), false);
    e.advance(0.1).unwrap();
    let hold = "from{clip-path:inset(40px)}to{clip-path:inset(40px)}";
    e.set_animations(NODE, &row("hold 200ms linear", hold))
        .unwrap();
    e.observe_clip(NODE, Some(clip("inset(80px)")), false);
    // Animation ends at 0.3s; at 0.5s the original transition is at 50px.
    e.advance(0.5).unwrap();
    assert_eq!(
        e.presented_clip(NODE).map(|c| c.to_css()).as_deref(),
        Some("inset(50px 50px 50px 50px)")
    );
    // Restyling with the unchanged 80px row retargets 50px -> 80px over 1s.
    e.observe_clip(NODE, Some(clip("inset(80px)")), false);
    assert_eq!(
        shown_at(&mut e, 1.0).as_deref(),
        Some("inset(65px 65px 65px 65px)"),
        "halfway from 50px to 80px, not jumped to 80px"
    );
    assert_eq!(shown_at(&mut e, 1.5), None, "settled at 80px at 1.5s");
}

/// Stopping a clip animation, removing its node, and reusing that node id at
/// the same sample time must not suppress the replacement's first transition.
#[test]
fn removing_a_node_clears_its_replaced_animation_records() {
    exact_motion::link_transitions();
    exact_motion::link_animations();
    let mut e = Engine::new();
    let hold = "from{clip-path:inset(40px)}to{clip-path:inset(40px)}";
    e.set_animations(NODE, &row("hold 1s linear", hold))
        .unwrap();
    e.set_animations(NODE, &Animations::NONE).unwrap();
    e.remove(NODE);
    e.set_transitions(NODE, Transitions::parse("clip-path 1s linear").unwrap())
        .unwrap();
    e.observe_clip(NODE, Some(clip("inset(0px)")), true);
    e.observe_clip(NODE, Some(clip("inset(100px)")), false);
    assert!(
        e.is_active(NODE, Property::ClipPath),
        "reused node must start its first clip transition"
    );
    assert_eq!(
        shown_at(&mut e, 0.5).as_deref(),
        Some("inset(50px 50px 50px 50px)")
    );
}

/// Two distinct commits at the same clock timestamp: removing a clip animation
/// and presenting the box's row in the first commit must not suppress a clip
/// transition started by the second commit at the same time.
#[test]
fn two_commits_at_the_same_timestamp_do_not_share_replaced_animation() {
    exact_motion::link_transitions();
    exact_motion::link_animations();
    let mut e = Engine::new();
    let hold = "from{clip-path:inset(40px)}to{clip-path:inset(40px)}";
    e.set_transitions(NODE, Transitions::parse("clip-path 1s linear").unwrap())
        .unwrap();
    e.observe_clip(NODE, Some(clip("inset(0px)")), true);
    e.set_animations(NODE, &row("hold 1s linear", hold))
        .unwrap();
    let _ = e.frame();

    // Commit 1 at 250 ms: remove the animation and present the `inset(0px)` row.
    e.advance(0.25).unwrap();
    e.set_animations(NODE, &Animations::NONE).unwrap();
    e.observe_clip(NODE, Some(clip("inset(0px)")), false);
    let _ = e.frame();
    assert_eq!(e.presented_clip(NODE), None);

    // Commit 2 at the same 250 ms timestamp: change clip-path to `inset(100px)`.
    e.observe_clip(NODE, Some(clip("inset(100px)")), false);
    assert!(
        e.is_active(NODE, Property::ClipPath),
        "second commit at the same timestamp must start a clip transition"
    );
    assert_eq!(
        shown_at(&mut e, 0.75).as_deref(),
        Some("inset(50px 50px 50px 50px)")
    );
}

/// With `engine::still()` active (native live-design scrub), list-valued
/// observations (`clip-path`, `d`, `filter`) settle immediately on the scrubbed
/// value instead of starting or continuing a transition.
#[test]
fn still_settles_list_transitions_immediately() {
    use exact_motion::{FilterKind, FilterStep, FilterValue, PathCommand, PathValue};
    exact_motion::link_transitions();
    exact_motion::link_animations();
    let line = |x: f64| {
        PathValue(vec![
            PathCommand {
                verb: b'M',
                args: [0.0; 7],
            },
            PathCommand {
                verb: b'L',
                args: [x, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            },
        ])
    };
    let blur = |r: f64| FilterValue(vec![FilterStep::new(FilterKind::Blur, r)]);
    let mut e = Engine::new();
    e.set_transitions(
        NODE,
        Transitions::parse("clip-path 1s linear, d 1s linear, filter 1s linear").unwrap(),
    )
    .unwrap();
    e.observe_clip(NODE, Some(clip("inset(0px)")), true);
    e.observe_path(NODE, Some(line(10.0)));
    e.observe_filter(NODE, Some(blur(0.0)), true);

    {
        let _still = exact_motion::engine::still();
        e.observe_clip(NODE, Some(clip("inset(100px)")), false);
        e.observe_path(NODE, Some(line(20.0)));
        e.observe_filter(NODE, Some(blur(10.0)), false);
    }

    assert!(
        !e.is_active(NODE, Property::ClipPath),
        "clip-path must not start a transition under engine::still()"
    );
    assert_eq!(e.presented_clip(NODE), None);
    assert!(!e.is_active(NODE, Property::D));
    assert_eq!(e.presented_path(NODE), None);
    assert!(!e.is_active(NODE, Property::Filter));
    assert_eq!(e.presented_filter(NODE), None);

    // Start a real clip transition, then interrupt it under `still()`: the
    // running curve must stop and settle on the scrubbed target.
    e.observe_clip(NODE, Some(clip("inset(0px)")), false);
    assert!(e.is_active(NODE, Property::ClipPath));
    e.advance(0.25).unwrap();
    assert_eq!(
        e.presented_clip(NODE).map(|c| c.to_css()).as_deref(),
        Some("inset(75px 75px 75px 75px)")
    );
    {
        let _still = exact_motion::engine::still();
        e.observe_clip(NODE, Some(clip("inset(20px)")), false);
    }
    assert!(
        !e.is_active(NODE, Property::ClipPath),
        "still() must stop a running clip transition immediately"
    );
    assert_eq!(e.presented_clip(NODE), None);
    // A subsequent non-still transition must start from the scrubbed `20px`.
    e.observe_clip(NODE, Some(clip("inset(60px)")), false);
    assert_eq!(
        shown_at(&mut e, 0.75).as_deref(),
        Some("inset(40px 40px 40px 40px)")
    );
}
