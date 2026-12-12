//! expo/exact#3616 in an artifact that links `animations` and not `effects`
//! (LLP 1047 D2): keyframes that move a box's `clip-path` cross the wire,
//! play, and resolve to the clip a host draws, with no `clip-path` grammar
//! linked. A binary of its own, because what is linked is the process's.

use exact_kernel::clip::ClipPath;
use exact_kernel::{
    motion_node, wire, Kernel, MonospaceMeasurer, NodeType, Op, StyleId, StyleProps, StyleValue,
};
use exact_motion::{Animations, Easing, Engine, Keyframes};

#[test]
fn the_reveal_plays_and_draws_without_the_clip_path_grammar() {
    exact_kernel::style::link_animations();
    let mut kernel = Kernel::by_use(Box::new(MonospaceMeasurer::default()));
    let clip_row = StyleValue::Text("inset(1px)".into());
    assert!(
        (StyleProps::default().set_dynamic(StyleId::ClipPath, &clip_row)).is_err(),
        "no `effects`: a `clip-path` row is refused"
    );
    let rule = "from{clip-path:inset(0 100% 0 0)}to{clip-path:inset(0 0 0 0)}";
    let rule = Keyframes::parse(rule).unwrap();
    let mut reveal = Animations::parse("reveal 600ms ease-out").unwrap();
    assert!(reveal.resolve(|_| Some(&rule)).is_empty());
    let mut style = StyleProps::default();
    style.animation = reveal.into();
    style.mask.set(StyleId::Animation);
    let ops = [
        Op::CreateView {
            id: 1,
            node_type: NodeType::View,
        },
        Op::SetStyle {
            id: 1,
            patch: Box::new(style),
        },
        Op::AttachRoot { id: 1 },
    ];
    let ops = wire::frame::decode(&wire::encode(0, 1, &ops)).unwrap().ops;
    let receipt = kernel.apply(0, 1, &ops).unwrap();
    let mut engine = Engine::new();
    kernel.motion_sync(&receipt).apply(&mut engine).unwrap();
    let node = motion_node(kernel.node(1).unwrap().key);
    engine.advance(0.3).unwrap();
    let presented = engine.presented_clip(node).expect("half way: a clip");
    let drawn = ClipPath::from_motion(&presented).expect("drawn from the value");
    let right = (drawn.resolved(200.0, 100.0).commands().iter())
        .flat_map(|(_, v)| v.chunks(2).map(|p| p[0]))
        .fold(f32::MIN, f32::max);
    let shown = 200.0 * Easing::EaseOut.progress(0.5) as f32;
    assert!((right - shown).abs() < 1e-3, "{right} wide, not {shown}");
    engine.advance(0.7).unwrap();
    assert_eq!(engine.presented_clip(node), None, "ended: the row's `none`");
}
