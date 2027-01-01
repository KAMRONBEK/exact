//! An authored call names a tool, never an arbitrary action or a caller-supplied index.
use super::*;
use exact_js_value::{from_json, from_json_text, to_json, Shape};
use exact_plan::{ToolsRow, Value};

fn declared<'a>(plan: &'a Plan, name: &str) -> Result<&'a ToolsRow, String> {
    plan.tools
        .iter()
        .find(|t| plan.str(t.name) == name)
        .ok_or_else(|| {
            format!("no declared tool {name:?}. Use the name after `tool` on the root component.")
        })
}

// A JSON map would discard earlier members with the same name.
pub(super) fn unique_members(json: &str) -> Result<(), crate::request_json::Error> {
    if json.contains('{') {
        crate::request_json::Body::parse(json)?;
    }
    Ok(())
}

pub(crate) fn arguments(plan: &Plan, name: &str, json: &str) -> Result<Vec<Value>, String> {
    let tool = declared(plan, name)?;
    unique_members(json).map_err(|why| format!("tool {name:?}: {why}"))?;
    let mut object: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(json).map_err(|_| format!("give tool {name:?} a JSON object"))?;
    let mut args = Vec::new();
    for id in plan.action(tool.action).params.iter() {
        let param = plan.param(id);
        let key = plan.str(param.name);
        let field = object
            .remove(key)
            .ok_or_else(|| format!("tool {name:?} is missing argument {key:?}"))?;
        let shape = Shape::from_plan(plan, param.ty)?;
        let value = from_json(&field, &shape)
            .map_err(|why| format!("tool {name:?} argument {key:?}: {why}"))?;
        if !value.conforms(plan, param.ty) {
            return Err(format!(
                "tool {name:?} argument {key:?} must match its declared type"
            ));
        }
        args.push(value);
    }
    if let Some(key) = object.keys().next() {
        return Err(format!("remove extra argument {key:?} from tool {name:?}"));
    }
    Ok(args)
}

pub(crate) fn check(
    engine: &CoreEngine,
    name: &str,
    failed: bool,
    returns: Option<&str>,
) -> Result<(), String> {
    let plan = engine.plan();
    let tool = declared(plan, name)?;
    let read = |id| {
        engine
            .derive_by_name(plan.str(plan.derive(id).name))
            .ok_or_else(|| format!("cannot read the outcome of tool {name:?}"))
    };
    let actual = match tool.fails {
        Some(id) => read(id)?
            .as_bool()
            .ok_or("expected a boolean failure condition")?,
        None => false,
    };
    if actual != failed {
        return Err(if actual {
            format!("tool {name:?} failed. Add `expect failure` if intended.")
        } else {
            format!("tool {name:?} succeeded. Remove `expect failure`.")
        });
    }
    if let Some(expected) = returns {
        let id = tool.returns.ok_or_else(|| {
            format!("tool {name:?} has no `returns` clause. Remove the value check.")
        })?;
        let shape = Shape::from_plan(plan, plan.derive(id).ty)?;
        let value = read(id)?;
        unique_members(expected).map_err(|why| format!("tool {name:?} returns: {why}"))?;
        if *value
            != from_json_text(expected, &shape)
                .map_err(|why| format!("tool {name:?} returns: {why}"))?
        {
            return Err(format!(
                "tool {name:?} returned {}, expected {expected}",
                to_json(value, &shape)?
            ));
        }
    }
    Ok(())
}

/// An observed mismatch can be replayed. A session error cannot.
pub(super) fn run(
    client: &Client,
    name: &str,
    arguments: &str,
    failed: bool,
    returns: Option<&str>,
) -> Result<Option<String>, String> {
    let op = Op::TestTool {
        name: name.into(),
        arguments: arguments.into(),
    };
    match call(client, op)? {
        Answer::Verdict(Verdict::Accepted) => settle(client)?,
        Answer::Verdict(Verdict::Dropped) => {
            return Ok(Some(format!(
                "tool {name:?} is unavailable. Check its `available when` condition."
            )))
        }
        _ => return Err(format!("the action of tool {name:?} was refused")),
    }
    let op = Op::TestToolResult {
        name: name.into(),
        failed,
        returns: returns.map(str::to_owned),
    };
    match call(client, op)? {
        Answer::TestMatches(result) => Ok(result.err()),
        _ => Err(format!("cannot check tool {name:?}")),
    }
}
