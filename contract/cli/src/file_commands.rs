//! Check native file commands and prepare their folder grants for the host.
use exact_grants::{Grant, GrantSet, PathPrefix};
use exact_plan::{Plan, StrId};

/// The read grants for an app that calls `showFile` (LLP 1069.012).
pub fn show_file(plan: &Plan, config: &serde_json::Value) -> Result<Vec<String>, String> {
    let calls = literal_calls(plan, "showFile").ok_or(
        "Cannot read the arguments of `showFile` in this plan. Rebuild the app from source.",
    )?;
    let folders = folders(config, "fs.read")?;
    let mut paths = calls.iter().filter_map(|[path, _]| *path);
    if let Some(path) = paths.clone().find(|path| !contract_lower::app_file(path)) {
        return Err(format!(
            "`showFile` cannot read {path}. Name a file under app:/data, app:/cache or app:/tmp, \
             without `%`, `\\` or an empty, `.` or `..` part."
        ));
    }
    if let Some((path, grant)) = paths.find_map(|p| ungranted(p, &folders, "fs.read")) {
        return Err(format!(
            "No grant in app.json lets `showFile` read {path}. Add {grant} to `grants`."
        ));
    }
    if folders.is_empty() {
        return Err("`showFile` needs a grant for the folder of the file. Add \"fs.read app:/data\" to `grants` in app.json.".into());
    }
    Ok(staged(&folders))
}

/// The folders as the host compares them with a path.
pub fn staged(folders: &[PathPrefix]) -> Vec<String> {
    let folders = folders.iter().map(|folder| folder.components().join("/"));
    folders.collect()
}

/// A path that no folder covers, with the quoted grant that covers it.
pub fn ungranted<'a>(
    path: &'a str,
    folders: &[PathPrefix],
    verb: &str,
) -> Option<(&'a str, serde_json::Value)> {
    if folders.iter().any(|folder| folder.covers(path)) {
        return None;
    }
    let folder = path.rsplit_once('/').map_or(path, |(folder, _)| folder);
    let folder = PathPrefix::new(folder).map_or(folder.into(), |f| f.to_string());
    Some((path, format!("{verb} {folder}").into()))
}

/// The folders of the app that its grants of `fs.read` or `fs.write` cover.
pub fn folders(config: &serde_json::Value, verb: &str) -> Result<Vec<PathPrefix>, String> {
    let grants = config["grants"].as_array().into_iter().flatten();
    let lines = grants
        .filter_map(|grant| grant.as_str())
        // A macOS provider's bare approval grants no path to a file command.
        .filter(|grant| *grant != "fs.write" && grant.starts_with(verb));
    let lines: Vec<_> = lines.collect();
    let set = GrantSet::parse(&lines.join("\n"))?;
    let folder = |grant: &Grant| {
        let (Grant::FsRead(path) | Grant::FsWrite(path)) = grant else {
            return None;
        };
        let (namespace, parts) = path.components().split_first()?;
        let app_root = parts
            .first()
            .is_none_or(|root| matches!(root.as_str(), "data" | "cache" | "tmp"));
        (namespace == "app:" && app_root).then(|| path.clone())
    };
    Ok(set.iter().filter_map(folder).collect())
}

#[test]
fn mac_provider_writes_grant_no_folders_to_file_commands() {
    let writes = |grants: &[&str]| {
        let config = serde_json::json!({"grants": grants});
        staged(&folders(&config, "fs.write").unwrap())
    };
    assert!(writes(&["fs.write"]).is_empty());
    assert_eq!(writes(&["fs.write", "fs.write app:/tmp"]), ["app:/tmp"]);
}

/// The first two arguments of each call of a command, where the source writes them as literals.
///
/// Command statements start with an empty stack. The two bottom operands are these arguments,
/// even when a later one reads host geometry.
pub fn literal_calls<'a>(plan: &'a Plan, command: &str) -> Option<Vec<[Option<&'a str>; 2]>> {
    use exact_plan::{bytecode::instructions_of, Opcode as Op, Stdlib, TypesId};
    use std::collections::BTreeMap;

    #[derive(Clone, Copy, Default)]
    struct Stack<'a> {
        depth: usize,
        literals: [Option<&'a str>; 2],
    }

    impl Stack<'_> {
        fn join(&mut self, other: Self) {
            for (value, incoming) in self.literals.iter_mut().zip(other.literals) {
                if *value != incoming {
                    *value = None;
                }
            }
        }
    }

    let mut calls = Vec::new();
    for action in plan.actions.iter() {
        let mut stack = Stack::default();
        let mut jumps = BTreeMap::<usize, Stack>::new();
        let mut skip_to = 0;
        let mut falls_through = true;
        for step in instructions_of(plan.code_at(action.body)) {
            let step = step.ok()?;
            if step.pc < skip_to {
                continue;
            }
            if let Some(mut incoming) = jumps.remove(&step.pc) {
                if falls_through {
                    incoming.join(stack);
                }
                stack = incoming;
                falls_through = true;
            } else if !falls_through {
                continue;
            }
            let arg = step.args[0] as usize;
            let pop = match step.op {
                Op::Command | Op::CallActionProp | Op::Send | Op::Return => {
                    if step.op == Op::Command && plan.str(StrId(arg as u32)) == command {
                        calls.push(stack.literals);
                    }
                    stack = Stack::default();
                    continue;
                }
                Op::Jump | Op::JumpIfFalse | Op::JumpIfNone => {
                    if step.op == Op::JumpIfFalse {
                        stack.depth = stack.depth.checked_sub(1)?;
                    }
                    jumps
                        .entry(arg)
                        .and_modify(|saved| saved.join(stack))
                        .or_insert(stack);
                    falls_through = step.op != Op::Jump;
                    continue;
                }
                Op::BindLocal | Op::Pop | Op::StoreSlot | Op::SendKey => {
                    stack.depth = stack.depth.checked_sub(1)?;
                    continue;
                }
                Op::Map | Op::Filter => {
                    skip_to = arg;
                    1
                }
                Op::Call => Stdlib::from_wire(arg as u8)?.arity(),
                Op::CallFn => plan.functions.get(arg)?.arity as usize,
                Op::PendingKey => 1,
                Op::List => arg,
                Op::NativeProps => 2 * arg,
                Op::Record => plan.type_(TypesId(arg as u32)).fields.len as usize,
                op => match exact_core_eval::fixed_inputs(op) {
                    Some(n) => n,
                    None => continue,
                },
            };
            stack.depth = stack.depth.checked_sub(pop)?;
            if let Some(value) = stack.literals.get_mut(stack.depth) {
                *value = (step.op == Op::Str).then(|| plan.str(StrId(arg as u32)));
            }
            stack.depth += 1;
        }
    }
    Some(calls)
}
