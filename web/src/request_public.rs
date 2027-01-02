//! Reads of `app.ts` that a host answers in its own process (LLP 1153.004 §9).
use super::{app_read, Call, CallFailure, Capability, Instant, Json, Plan, Refusal, Reply};
use exact_engine_api::CallFailureKind;
use exact_js_value::{from_json_text, mended, project_json, to_json, PlanShapes, Shape};
use exact_plan::launch_set::{Launch, LaunchSet};
use exact_plan::{bytecode::js_number, SourcesRow, Value};
use std::collections::{BTreeMap, BTreeSet};

/// One read of a source that [`prepare_public`](super::prepare_public) names.
pub struct Ask<'a> {
    pub source: &'a str,
    /// The arguments in declared order, as `app.ts` receives them.
    pub args: &'a [Json],
    pub resource: &'a str,
    /// An answer after this time counts as a failure with the code `timeout`.
    pub deadline: Instant,
}

/// Answers the reads of one request. The document holds the declared fields of an answer and the
/// code of a failure, but never the failure's message.
pub type Resolve<'a> = dyn Fn(Ask<'_>) -> Result<Json, CallFailure> + Sync + 'a;

/// A read that the engine has released, with its arguments as JSON.
pub(super) struct Asked {
    pub capability: Capability,
    pub target: String,
    pub key: String,
    pub(super) source: String,
    args: Vec<Json>,
}

impl Asked {
    pub(super) fn new(plan: &exact_plan::Plan, call: Call<Capability>) -> Result<Self, String> {
        let declared = row(plan, &call.source)?;
        let values = Value::from_bytes(&call.args).map_err(|e| e.to_string())?;
        let Value::List(values) = &values else {
            return Err("Expected a list of arguments".into());
        };
        let mut shapes = PlanShapes::new(plan);
        let mut key = String::from("[");
        for (i, (value, param)) in values.iter().zip(declared.params.iter()).enumerate() {
            if i > 0 {
                key.push(',');
            }
            let ty = plan.source_params[param.0 as usize].ty;
            stringify(value, &shapes.shape(ty)?, &mut key)?;
        }
        key.push(']');
        Ok(Self {
            args: serde_json::from_str(&key).map_err(|e| e.to_string())?,
            capability: call.capability,
            target: call.target,
            source: call.source,
            key,
        })
    }

    /// The answer as JSON text with the declared fields alone, so that no other field of the
    /// host's record can reach the document.
    pub(super) fn answer(
        &self,
        plan: &exact_plan::Plan,
        resolve: &Resolve<'_>,
        deadline: Instant,
    ) -> Result<String, CallFailure> {
        let answer = resolve(Ask {
            source: &self.source,
            args: &self.args,
            resource: &self.target,
            deadline,
        })?;
        let fit = || {
            let declared = row(plan, &self.source)?;
            let shape = Shape::from_plan(plan, declared.ty)?;
            let value = mended::answer(plan, declared, &answer, |answer| {
                let value = project_json(answer, &shape)?;
                match value.conforms(plan, declared.ty) {
                    true => Ok(value),
                    false => Err(exact_plan::mismatch(plan, &value, declared.ty)),
                }
            })?;
            Ok(to_json(&value, &shape)?.to_string())
        };
        fit().map_err(|why: String| failure("shape", format!("{}: {why}", self.source)))
    }

    /// The reply that the engine takes for the text of [`Self::answer`].
    pub(super) fn reply(&self, plan: &exact_plan::Plan, text: &[u8]) -> Result<Reply, String> {
        let text = std::str::from_utf8(text).map_err(|e| e.to_string())?;
        let shape = Shape::from_plan(plan, row(plan, &self.source)?.ty)?;
        Ok(Reply::Called(Ok(from_json_text(text, &shape)?.to_bytes())))
    }
}

pub(super) fn failure(code: &str, message: String) -> CallFailure {
    CallFailure::with_source_code(CallFailureKind::Unavailable, message, Some(code.into()))
}

fn row<'a>(plan: &'a exact_plan::Plan, source: &str) -> Result<&'a SourcesRow, String> {
    let mut rows = plan.sources.iter();
    rows.find(|row| plan.str(row.name) == source)
        .ok_or_else(|| format!("{source} is not declared"))
}

/// Writes what `JSON.stringify` gives for an argument in the browser, which names its answer by
/// that text: the fields are in declared order, and a number is spelled as JavaScript does.
fn stringify(value: &Value, shape: &Shape, out: &mut String) -> Result<(), String> {
    match (shape.without_default(), value) {
        // `JSON.stringify(-0)` is `0`.
        (Shape::Number, Value::Number(n)) => out.push_str(&js_number(n + 0.0)),
        (Shape::Option(inner), Value::Option(Some(value))) => stringify(value, inner, out)?,
        (Shape::List(inner), Value::List(items)) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                stringify(item, inner, out)?;
            }
            out.push(']');
        }
        (Shape::Record(fields), Value::Record(values)) => {
            out.push('{');
            for (i, ((name, shape), value)) in fields.iter().zip(values.iter()).enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&Json::from(name.as_str()).to_string());
                out.push(':');
                stringify(value, shape, out)?;
            }
            out.push('}');
        }
        (shape, value) => out.push_str(&to_json(value, shape)?.to_string()),
    }
    Ok(())
}

/// Checks that each name is a function of `app.ts` that a host can answer with one value.
pub(super) fn check(plan: &Plan, public: &BTreeSet<String>) -> Result<(), String> {
    for name in public {
        let reads = plan.resources.iter();
        let mut reads = reads.filter(|row| plan.str(row.source) == name).peekable();
        if reads.peek().is_none() {
            return Err(format!("No resource reads the public source {name}()"));
        }
        let one = crate::app_data::client::answers_once(plan, name);
        if !one || !reads.all(|row| app_read(plan, row)) {
            return Err(format!(
                "A host can answer only a function of app.ts that returns one value, unlike {name}()"
            ));
        }
    }
    Ok(())
}

/// The reads of package operations, each with its resource, its source and its gate at launch. A
/// guard can redirect before the read, so an app with guards leaves every gate to the request engine.
pub(super) fn package_reads(plan: &exact_plan::Plan) -> Vec<(&str, &str, Launch)> {
    if plan.modules.is_empty() || !plan.route_guards.is_empty() {
        return Vec::new();
    }
    let gates = LaunchSet::<String>::derive(plan).refused.into_iter();
    let mut gates: BTreeMap<_, _> = gates.map(|(name, _, gate)| (name, gate)).collect();
    let reads = plan.resources.iter().filter_map(|row| {
        let source = plan.str(row.source);
        plan.module_named(source)?;
        let gate = gates.remove(plan.str(row.name))??;
        (row.each.is_empty() && row.initial.len == 0).then_some((plan.str(row.name), source, gate))
    });
    reads.collect()
}

/// Why no document can be rendered for `route`: it asks for a package operation at every address.
pub(super) fn required_package(
    plan: &Plan,
    reads: &[(&str, &str, Launch)],
    route: usize,
) -> Option<Refusal> {
    let mut reads = reads.iter();
    let (resource, source, _) =
        reads.find(|(.., gate)| crate::routes::requests::holds(plan, gate, route))?;
    let why = package_refusal(source, plan.str(plan.routes[route].name));
    Some(Refusal::resource(resource, why))
}

pub(super) fn package_refusal(source: &str, route: &str) -> String {
    format!("{route} needs {source}(). Only the browser can run this package operation. Serve the published shell for this route.")
}
