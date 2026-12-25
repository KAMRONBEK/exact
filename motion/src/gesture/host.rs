//! Native gesture registration and style observation (LLP 1215.002).

use super::{GestureDsl, GestureError, GestureRuntime, ProgramId};
use crate::{
    Change, Engine, Property, TimingFunction, Transition, TransitionProperty, Transitions, Value,
};

/// Apply a host style sample without moving the motion clock backwards.
pub fn observe_style(
    engine: &mut Engine,
    node: u64,
    property: Property,
    value: Value,
    time_s: f64,
) -> bool {
    if engine.advance(time_s.max(engine.now())).is_err() {
        return false;
    }
    let change = Change {
        node,
        property,
        value,
        velocity: None,
    };
    if engine.observe(change).is_err() {
        return false;
    }
    let _ = engine.frame();
    true
}

impl GestureRuntime {
    /// Seed the pose and install the platform spring. The host can inspect the declaration
    /// that produced these programs without parsing the gesture a second time.
    pub fn register_host(
        &mut self,
        engine: &mut Engine,
        node: u64,
        dsl: &str,
    ) -> Result<(Vec<ProgramId>, GestureDsl), GestureError> {
        let now = engine.now();
        for property in [
            Property::Translate,
            Property::Scale,
            Property::Rotate,
            Property::Opacity,
        ] {
            if engine.value(node, property).is_none() {
                if let Some(value) = property.identity() {
                    observe_style(engine, node, property, value, now);
                }
            }
        }
        if let Some(feel) = self.platform_feel() {
            let spring = Transition::new(
                TransitionProperty::All,
                0.0,
                TimingFunction::Spring(feel.spring),
            );
            let _ = engine.set_transitions(node, Transitions(vec![spring]));
        }
        self.register_dsl_with_clauses(node, dsl)
    }
}
