//! Layout steps of one test. The session and a browser page both supply readings.
use contract_syntax::{LayoutBox, LayoutOperand, StateComparison, Step, LAYOUT_MEASURES};
use std::collections::BTreeMap;

/// Test IDs, each with a measure of its box.
type Measures = Vec<(String, String)>;
/// One value for each of the measures, or why a box has no such reading.
type Reading = Result<Vec<f64>, String>;

/// Every measure of a box. A box without text has no baseline, and a browser cannot read some.
/// Only a check of the baseline reports that.
type Kept<E> = BTreeMap<&'static str, Result<Reading, E>>;

/// Why a layout step ends its test.
#[derive(Clone)]
pub(super) enum Stop {
    Failed(String),
    /// The test ignores a style that can move the box.
    Unknown(String),
}

impl From<String> for Stop {
    fn from(why: String) -> Self {
        Self::Failed(why)
    }
}

/// The boxes that a test remembers, by name.
pub(crate) struct Layouts<E>(BTreeMap<String, Kept<E>>);

impl<E> Default for Layouts<E> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<E: Clone + From<String>> Layouts<E> {
    /// Run a layout step and return why it fails. `read` measures live boxes.
    pub(crate) fn run(
        &mut self,
        step: &Step,
        mut read: impl FnMut(Measures) -> Result<Reading, E>,
    ) -> Result<Option<String>, E> {
        let Step::RememberLayout { target, name, .. } = step else {
            let measures = live(step);
            let read = if measures.is_empty() {
                Ok(Vec::new())
            } else {
                read(measures)?
            };
            return self.compare(step, read);
        };
        let (baseline, frame) = LAYOUT_MEASURES.split_last().expect("a box has measures");
        let ask = |measures: &[&str]| -> Measures {
            let measure = |m: &&str| (target.clone(), m.to_string());
            measures.iter().map(measure).collect()
        };
        let values = match read(ask(frame))? {
            Ok(values) => values,
            Err(why) => return Ok(Some(why)),
        };
        let values = values.into_iter().map(|value| Ok(Ok(vec![value])));
        let mut kept: Kept<E> = frame.iter().copied().zip(values).collect();
        kept.insert(baseline, read(ask(&[baseline])));
        self.0.insert(name.clone(), kept);
        Ok(None)
    }

    fn compare(&self, step: &Step, read: Reading) -> Result<Option<String>, E> {
        let Step::ExpectLayout {
            target,
            dimension,
            comparison,
            value,
            tolerance,
            ..
        } = step
        else {
            unreachable!("only a layout check compares measurements")
        };
        let mut live = match read {
            Ok(values) => values.into_iter(),
            Err(why) => return Ok(Some(why)),
        };
        let incomplete = || E::from("the layout measurement is incomplete".into());
        let mut measured = Vec::new();
        for (target, dimension) in operands(step) {
            let value = match target {
                LayoutBox::Live(_) => live.next(),
                LayoutBox::Remembered(name) => {
                    let kept = self.0.get(name).and_then(|b| b.get(dimension.as_str()));
                    match kept.ok_or_else(incomplete)?.clone()? {
                        Ok(values) => values.first().copied(),
                        Err(why) => return Ok(Some(format!("{target}: {why}"))),
                    }
                }
            };
            measured.push(value.ok_or_else(incomplete)?);
        }
        // Compare the measured gap to the offset so a small offset is not
        // lost when added to a large viewport coordinate.
        let (actual, expected) = match value {
            LayoutOperand::Points(wanted) => (measured[0], *wanted),
            LayoutOperand::BoxMeasure { offset, .. } => {
                (measured[0] - measured[1], offset.unwrap_or(0.))
            }
        };
        let within = tolerance.unwrap_or(0.);
        let (holds, sign) = match comparison {
            StateComparison::Equal => (
                expected >= actual - within && expected <= actual + within,
                "==",
            ),
            StateComparison::AtLeast => (actual + within >= expected, ">="),
            StateComparison::AtMost => (actual - within <= expected, "<="),
            StateComparison::In | StateComparison::NotEqual => {
                return Err(E::from("layout requires a numeric comparison".into()))
            }
        };
        if holds {
            return Ok(None);
        }
        let left = match value {
            LayoutOperand::Points(_) => format!("{target} {dimension}"),
            LayoutOperand::BoxMeasure {
                target: other,
                dimension: measure,
                ..
            } => format!("the gap from {other} {measure} to {target} {dimension}"),
        };
        Ok(Some(format!(
            "expected {left} {sign} {expected} within {within} points, measured {actual}"
        )))
    }
}

/// The boxes and measures that a layout check compares, left side first.
fn operands(step: &Step) -> impl Iterator<Item = (&LayoutBox, &String)> {
    let Step::ExpectLayout {
        target,
        dimension,
        value,
        ..
    } = step
    else {
        unreachable!("only a layout check measures boxes")
    };
    let other = match value {
        LayoutOperand::BoxMeasure {
            target, dimension, ..
        } => Some((target, dimension)),
        LayoutOperand::Points(_) => None,
    };
    std::iter::once((target, dimension)).chain(other)
}

fn live(step: &Step) -> Measures {
    operands(step)
        .filter_map(|(target, dimension)| match target {
            LayoutBox::Live(target) => Some((target.clone(), dimension.clone())),
            LayoutBox::Remembered(_) => None,
        })
        .collect()
}
