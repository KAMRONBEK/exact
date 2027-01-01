use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Gesture {
    Drag,
    Swipe,
    Height,
    /// Recognizers that need every contact.
    Photo,
}

pub fn gesture_spec(dataset: &str) -> Option<(Gesture, String)> {
    let mut values: std::collections::BTreeMap<String, String> =
        serde_json::from_str(dataset).ok()?;
    let spec = values.remove("exact-gesture")?;
    values.is_empty().then_some((gesture_kind(&spec)?, spec))
}

/// Whether a pan along each axis shares every drag of the element, alone or beside the
/// recognizers of a zoomable photo. The relations decide between them as on every host.
fn pages_and_dismisses(clauses: &[exact_motion::gesture::GestureClause]) -> bool {
    use exact_motion::gesture::{
        GestureClause::{Program, Recognizer},
        GestureProgram::TransformPair,
        GestureSpec::{Pan, Pinch, Tap},
        PanAxes,
        ScrollPolicy::{BlockScroll, DirectionalLock},
    };
    let mut seen = [0; 5];
    for clause in clauses {
        let kind = match clause {
            // A third finger ends the gesture here.
            Recognizer {
                spec:
                    Pan {
                        axes,
                        min_pointers: ..=2,
                        ..
                    },
                scroll: DirectionalLock,
            } if *axes != PanAxes::Any => usize::from(*axes == PanAxes::Vertical),
            Program(TransformPair(pair)) if pair.scroll == BlockScroll => 2,
            Recognizer {
                spec: Pinch { .. },
                scroll: BlockScroll | DirectionalLock,
            } => 3,
            Recognizer {
                spec: Tap {
                    required_taps: 2, ..
                },
                scroll: DirectionalLock,
            } => 4,
            _ => return false,
        };
        seen[kind] += 1;
    }
    seen[..2] == [1, 1] && seen[2..].iter().all(|&n| n <= 1)
}

pub(super) fn gesture_kind(text: &str) -> Option<Gesture> {
    use exact_motion::gesture::{
        parse_gesture_dsl, DslRelation, GestureClause, GestureProgram, GestureSpec,
        InputChannel::{PanX, PanY},
        ReleaseRule::{CommitThreshold, SnapDetents},
        ScrollPolicy::{BlockScroll, DirectionalLock, HandoffScroll},
        SequenceMode,
    };
    let dsl = parse_gesture_dsl(text).ok()?;
    if pages_and_dismisses(&dsl.clauses) {
        return Some(Gesture::Photo);
    }
    if dsl.relations == [DslRelation::Simultaneous(0, 1)] {
        return matches!(dsl.clauses.as_slice(), [
            GestureClause::Program(GestureProgram::TransformPair(pair)),
            GestureClause::Recognizer { spec: GestureSpec::Tap { required_taps: 2, .. }, scroll: DirectionalLock }
        ] if pair.scroll == BlockScroll).then_some(Gesture::Photo);
    }
    if matches!(
        dsl.relations.as_slice(),
        [DslRelation::Sequence {
            first: 0,
            second: 1,
            mode: SequenceMode::OnFirstBegan
        }]
    ) {
        return matches!(dsl.clauses.as_slice(), [
            GestureClause::Recognizer { spec: GestureSpec::LongPress {min_duration_s, ..}, scroll: BlockScroll },
            GestureClause::Recognizer { spec: GestureSpec::Pan { min_pointers: 1, max_pointers: 1, .. }, scroll: DirectionalLock }
        ] if *min_duration_s * 1000. <= f64::from(u32::MAX)).then_some(Gesture::Drag);
    }
    let [GestureClause::Program(GestureProgram::Single(single))] = dsl.clauses.as_slice() else {
        return None;
    };
    if !dsl.relations.is_empty() {
        return None;
    }
    use exact_motion::Property::{Height, Translate};
    match (
        single.property,
        single.channel,
        single.scroll,
        &single.release,
    ) {
        (Translate, PanX, DirectionalLock, CommitThreshold { .. }) => Some(Gesture::Swipe),
        (Height, PanY, BlockScroll, SnapDetents { .. }) => Some(Gesture::Height),
        (Translate, PanY, HandoffScroll, SnapDetents { .. }) => Some(Gesture::Drag),
        _ => None,
    }
}

pub(super) fn sheet_transitions(p: &Plan) -> Result<std::collections::BTreeSet<u32>, String> {
    use exact_core_plan::presentation;
    use exact_motion::{Property, TimingFunction, TransitionProperty, Transitions};
    let mut accepted = std::collections::BTreeSet::new();
    if !p
        .bindings
        .iter()
        .any(|b| b.kind == BindingKind::Prop && b.id == PropId::HeightDragFor as u16)
    {
        return Ok(accepted);
    }
    if let Some((node, name)) = presentation::invalid_handles(p).next() {
        return Err(format!("invalid Linux {name} on node {node}"));
    }
    for &(site, ref row) in presentation::resolve(p).iter() {
        if !row.target {
            continue;
        }
        let node = p.node(exact_plan::NodesId(site));
        let style = |key: StyleId| {
            node.bindings.iter().find(|&id| {
                let b = p.binding(id);
                b.kind == BindingKind::Style && b.id == key as u16
            })
        };
        let literal =
            |key| style(key).and_then(|id| exact_core_plan::literal_value(p, &p.binding(id)));
        let sizing = literal(StyleId::BoxSizing);
        let border = sizing == Some(exact_plan::Value::str("border-box"))
            || sizing
                == Some(exact_plan::Value::Number(
                    exact_schema::BoxSizing::BorderBox as u8 as f64,
                ));
        if NodeType::from_wire(node.node_type) != Some(NodeType::View)
            || !border
            || style(StyleId::Height).is_none()
            || literal(StyleId::Height).is_some_and(
                |v| !matches!(v,exact_plan::Value::Number(n) if n>=0. && n.is_finite()),
            )
        {
            return Err("Linux sheets need a border-box container with a numeric height".into());
        }
        let Some(id) = style(StyleId::Transition) else {
            continue;
        };
        let expr = p.binding(id).expr;
        let timing = exact_core_plan::direct(p.code(expr), exact_plan::Opcode::Str)
            .and_then(|s| Transitions::parse(p.str(exact_plan::StrId(s))).ok());
        let supported = timing.is_some_and(|t| {
            let [one] = t.0.as_slice() else { return false };
            one.property == TransitionProperty::Property(Property::Height)
                && !matches!(&one.timing, TimingFunction::Spring(s) if s.damping <= 0.)
        });
        if !supported {
            return Err("Linux sheets need one literal height transition that settles".into());
        }
        accepted.insert(id.0);
    }
    Ok(accepted)
}
