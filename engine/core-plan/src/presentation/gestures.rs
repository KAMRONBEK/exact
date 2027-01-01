//! What the text of a gesture asks for: cues, cancelled presses and the axes of a drag.
#[cfg(any(not(exact_core_product), exact_core_dynamic))]
use super::{gesture_spec, may_have_gesture, node_bindings, BindingKey, GESTURE};
#[cfg(any(not(exact_core_product), exact_core_dynamic))]
use exact_motion::Property;
#[cfg(any(not(exact_core_product), exact_core_dynamic))]
use exact_plan::{BindingsRow, NodesId, NodesRow, Opcode, Plan, StrId};
#[cfg(any(not(exact_core_product), exact_core_dynamic))]
use exact_schema::PropId;

/// The admission key of `haptic` in a gesture.
pub const SWIPE_HAPTIC: &str = "prop.gesture.haptic";

/// What follows each `option=` in `text`, a gesture or a piece of one.
fn option_values<'a>(text: &'a str, option: &'a str) -> impl Iterator<Item = &'a str> {
    text.split(option)
        .skip(1)
        .filter_map(|rest| rest.trim_start().strip_prefix('='))
        .map(str::trim_start)
}

/// Whether `text` is a gesture, or a piece of one, with `cancel-press=`.
pub fn cancels_presses(text: &str) -> bool {
    option_values(text, "cancel-press").next().is_some()
}

/// Whether `text` is a gesture, or a piece of one, with `haptic=`.
pub fn swipe_haptic(text: &str) -> bool {
    option_values(text, "haptic").next().is_some()
}

/// Whether such a text can ask for a cue. `haptic=none` cannot.
#[cfg(any(not(exact_core_product), exact_core_dynamic))]
pub(crate) fn swipe_cue(text: &str) -> bool {
    option_values(text, "haptic").any(|value| {
        !value
            .strip_prefix("none")
            .map(str::trim_start)
            .is_some_and(|rest| {
                // A piece can end here. What follows it can only end the word.
                rest.is_empty() || rest.starts_with([',', ')'])
            })
    })
}

/// The code of a computed dataset after its gesture key.
#[cfg(any(not(exact_core_product), exact_core_dynamic))]
fn gesture_code<'a>(
    p: &'a Plan,
    b: &BindingsRow,
) -> impl Iterator<Item = exact_plan::bytecode::Instruction> + 'a {
    exact_plan::bytecode::instructions_of(p.read_code_at(b.expr).0)
        .flatten()
        .skip_while(|i| i.op != Opcode::Str || p.str(StrId(i.args[0] as u32)) != GESTURE)
        .skip(1)
}

/// The gesture in a computed dataset. One string, before the next key or the end of the record,
/// is the whole gesture.
#[cfg(any(not(exact_core_product), exact_core_dynamic))]
fn whole_gesture<'a>(p: &'a Plan, b: &BindingsRow) -> Option<&'a str> {
    let mut code = gesture_code(p, b);
    let first = code.next().filter(|i| i.op == Opcode::Str)?;
    code.next()
        .is_some_and(|i| matches!(i.op, Opcode::Str | Opcode::NativeProps))
        .then(|| p.str(StrId(first.args[0] as u32)))
}

/// Whether the gesture of an element can move it along the x axis, or else the y axis. A gesture
/// that reads a value can.
#[cfg(any(not(exact_core_product), exact_core_dynamic))]
pub fn may_drag_along(p: &Plan, node: &NodesRow, x: bool) -> bool {
    use exact_motion::gesture::{GestureClause, GestureProgram, InputChannel};
    may_have_gesture(p, node)
        && known_gesture(p, node).is_none_or(|dsl| {
            dsl.clauses.iter().any(|clause| match clause {
                GestureClause::Program(GestureProgram::Single(program)) => {
                    program.property == Property::Translate
                        && match program.channel {
                            InputChannel::PanX => x,
                            InputChannel::PanY => !x,
                            _ => true,
                        }
                }
                GestureClause::Program(GestureProgram::TransformPair(_)) => true,
                GestureClause::Recognizer { .. } => false,
            })
        })
}

#[cfg(any(not(exact_core_product), exact_core_dynamic))]
fn known_gesture(p: &Plan, node: &NodesRow) -> Option<exact_motion::gesture::GestureDsl> {
    let spec = node_bindings(p, node)
        .filter(|b| b.is_prop(PropId::Dataset))
        .find_map(|b| match crate::native_tables::literal_string(p, b.expr) {
            Some(json) => gesture_spec(json),
            None => whole_gesture(p, &b).map(str::to_owned),
        });
    exact_motion::gesture::parse_gesture_dsl(&spec?).ok()
}

/// Whether a gesture of this plan can be a `photo-transform`, also one that the app puts together.
#[cfg(any(not(exact_core_product), exact_core_dynamic))]
pub fn scales_photos(plan: &Plan) -> bool {
    use exact_motion::gesture::{GestureClause, GestureProgram};
    let named = |text: &str| text.contains("photo-transform");
    plan.strings.iter().any(named)
        && plan.nodes.iter().any(|node| {
            may_have_gesture(plan, &node)
                && known_gesture(plan, &node).is_none_or(|dsl| {
                    dsl.clauses.iter().any(|clause| {
                        matches!(
                            clause,
                            GestureClause::Program(GestureProgram::TransformPair(_))
                        )
                    })
                })
        })
}

/// The share of the initial distance a trackpad pinch must cross before it reports.
pub fn pinch_threshold(spec: &str) -> Option<f64> {
    use exact_motion::gesture::{parse_gesture_dsl, GestureClause, GestureSpec};
    parse_gesture_dsl(spec)
        .ok()?
        .clauses
        .into_iter()
        .find_map(|clause| match clause {
            GestureClause::Recognizer {
                spec: GestureSpec::Pinch { min_scale_delta },
                ..
            } => Some(min_scale_delta),
            _ => None,
        })
}

/// The clauses AppKit tracks with the primary button, in order of swipe, pan and long press.
pub fn appkit_clauses(spec: &str) -> (bool, bool, bool) {
    exact_motion::gesture::parse_gesture_dsl(spec)
        .map(classify_pointer)
        .unwrap_or_default()
}

/// AppKit moves a box only for a swipe. A standalone pan reports its travel.
#[cfg(any(not(exact_core_product), exact_core_dynamic))]
pub fn may_swipe(plan: &Plan, node: &NodesRow) -> bool {
    may_have_gesture(plan, node)
        && known_gesture(plan, node).is_none_or(|dsl| classify_pointer(dsl).0)
}

/// A computed gesture may gain a pan after launch.
#[cfg(any(not(exact_core_product), exact_core_dynamic))]
pub fn may_recognize_pan(plan: &Plan, node: &NodesRow) -> bool {
    super::has_gesture(plan, node)
        && known_gesture(plan, node).is_none_or(|dsl| classify_pointer(dsl).1)
}

fn classify_pointer(dsl: exact_motion::gesture::GestureDsl) -> (bool, bool, bool) {
    use exact_motion::gesture::{GestureClause, GestureProgram, GestureSpec, ReleaseRule};
    let mut swipe = false;
    let mut pan = false;
    let mut hold = false;
    for clause in dsl.clauses {
        match clause {
            GestureClause::Program(GestureProgram::Single(p)) => {
                swipe |= matches!(p.release, ReleaseRule::CommitThreshold { .. });
            }
            GestureClause::Recognizer {
                spec: GestureSpec::Pan { .. },
                ..
            } => pan = true,
            GestureClause::Recognizer {
                spec: GestureSpec::LongPress { .. },
                ..
            } => hold = true,
            _ => {}
        }
    }
    (swipe, pan, hold)
}

/// A computed gesture may acquire a cue after launch.
#[cfg(any(not(exact_core_product), exact_core_dynamic))]
pub fn gesture_cues(plan: &Plan) -> bool {
    use exact_motion::gesture::{CrossingDirection, GestureClause, GestureProgram, GestureSpec};
    plan.nodes.iter().any(|node| {
        may_have_gesture(plan, &node)
            && known_gesture(plan, &node).is_none_or(|dsl| {
                dsl.clauses.iter().any(|clause| match clause {
                    GestureClause::Program(GestureProgram::Single(program)) => program
                        .haptics
                        .iter()
                        .any(|cue| cue.direction != CrossingDirection::Never),
                    GestureClause::Recognizer {
                        spec: GestureSpec::LongPress { .. },
                        ..
                    } => true,
                    _ => false,
                })
            })
    })
}

/// A state slot or an interpolation can draw the swipe text from elsewhere in the plan.
/// A choice between literal gestures needs only the clauses in its own arms.
#[cfg(any(not(exact_core_product), exact_core_dynamic))]
pub fn changes_swipes(plan: &Plan) -> bool {
    let swipe = |text: &str| text.contains("swipe");
    if !plan.strings.iter().any(swipe) {
        return false;
    }
    plan.bindings.unique_iter().any(|b| {
        if !b.is_prop(PropId::Dataset)
            || crate::native_tables::literal_string(plan, b.expr).is_some()
            || whole_gesture(plan, &b).is_some()
        {
            return false;
        }
        let mut join = 0;
        let mut literal = false;
        for i in gesture_code(plan, &b) {
            // The next key or the end of the record follows the last arm.
            if i.pc == join && matches!(i.op, Opcode::Str | Opcode::NativeProps) {
                return !literal;
            }
            match i.op {
                Opcode::Jump if !literal => return true,
                Opcode::Jump | Opcode::JumpIfFalse | Opcode::JumpIfNone => {
                    join = join.max(i.args[0] as usize);
                }
                Opcode::Str if swipe(plan.str(StrId(i.args[0] as u32))) => return true,
                Opcode::NativeProps => return true,
                _ => {}
            }
            literal = i.op == Opcode::Str;
        }
        false
    })
}

/// Only explicit cues play on a trackpad.
#[cfg(any(not(exact_core_product), exact_core_dynamic))]
pub fn trackpad_swipe_cues(plan: &Plan) -> bool {
    let mut found = false;
    gesture_option_sites(plan, swipe_cue, |_| found = true);
    found
}

/// Report the site of each gesture whose text `has` an option, or `None` when a gesture that
/// reads a value can take the option from text elsewhere in the plan.
#[cfg(any(not(exact_core_product), exact_core_dynamic))]
pub(crate) fn gesture_option_sites(
    p: &Plan,
    has: fn(&str) -> bool,
    mut report: impl FnMut(Option<crate::AdmissionSite>),
) {
    if !p.strings.iter().any(has) {
        return;
    }
    let (mut named, mut reads) = (false, false);
    for (i, node) in p.nodes.iter().enumerate() {
        if !may_have_gesture(p, &node) {
            continue;
        }
        let held = node.bindings.iter().find(|&id| {
            let b = p.binding(id);
            if !b.is_prop(PropId::Dataset) {
                return false;
            }
            if let Some(json) = crate::native_tables::literal_string(p, b.expr) {
                return gesture_spec(json).is_some_and(|spec| has(&spec));
            }
            if let Some(spec) = whole_gesture(p, &b) {
                return has(spec);
            }
            reads = true;
            gesture_code(p, &b).any(|i| i.op == Opcode::Str && has(p.str(StrId(i.args[0] as u32))))
        });
        if let Some(id) = held {
            named = true;
            report(Some(crate::AdmissionSite::NodeBinding(
                NodesId(i as u32),
                id,
            )));
        }
    }
    if reads && !named {
        report(None);
    }
}
