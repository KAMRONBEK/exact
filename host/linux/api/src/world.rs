//! The games that the toolchain provides. A HUD can read a game's record and send
//! the commands in its versioned description (LLP 1231.000 D14). The app's own games
//! are [`crate::surfaces`].
use super::*;
use exact_plan::{
    bytecode, ActionsId, ArgsId, ComponentUsesId, ComponentUsesRow, Opcode, TypeKind, TypesId,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum World {
    #[serde(rename = "chronobounce")]
    ChronoBounce,
    #[serde(rename = "exact-game-vector-swarm")]
    VectorSwarm,
    #[serde(rename = "exact-game-plant-life")]
    PlantLife,
    #[serde(rename = "exact-game-animated-preview")]
    AnimatedPreview,
}

impl World {
    pub fn files(self) -> &'static [&'static str] {
        match self {
            Self::PlantLife => &["world.so", "world.vulkan", "world.assets"],
            _ => &["world.so", "world.vulkan"],
        }
    }

    pub fn runner(self) -> &'static str {
        match self {
            Self::ChronoBounce => "exact-linux-chronobounce",
            Self::VectorSwarm => "exact-linux-vector-swarm",
            Self::PlantLife => "exact-linux-plant-life",
            Self::AnimatedPreview => "exact-linux-animated-preview",
        }
    }

    fn data(self) -> &'static [u8] {
        match self {
            Self::ChronoBounce => include_bytes!("../chronobounce.json"),
            Self::VectorSwarm => include_bytes!("../vector-swarm.json"),
            Self::PlantLife => include_bytes!("../plant-life.json"),
            Self::AnimatedPreview => include_bytes!("../animated-preview.json"),
        }
    }

    pub fn descriptor(self) -> Descriptor {
        serde_json::from_slice(self.data()).expect("compiled Linux world descriptor")
    }

    pub(super) fn protocol(self) -> String {
        format!("world-{:x}", Sha256::digest(self.data()))
    }
}

/// The provided game that `worlds` names alone, as "world". The build makes any other from its
/// package.
pub fn provided(manifest: &Value) -> Result<Option<World>, String> {
    let Some(worlds) = manifest.get("worlds") else {
        return Ok(None);
    };
    let named = |game: &Value| game.as_str().is_some_and(|name| !name.trim().is_empty());
    let worlds = worlds
        .as_object()
        .filter(|worlds| worlds.values().all(named))
        .ok_or(
            "worlds must name a game's package for each canvas, as in {\"arena\": \"my-game\"}",
        )?;
    let world = worlds.get("world").filter(|_| worlds.len() == 1);
    Ok(world.and_then(|name| serde_json::from_value(name.clone()).ok()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Descriptor {
    pub world: String,
    pub abi: u32,
    pub save: u32,
    commands: Vec<String>,
    numbers: BTreeMap<String, u32>,
    /// Absent for a game that publishes none.
    #[serde(default)]
    record: Option<Value>,
    /// Whether the game reserves places for `loadModel` and `unloadModel`.
    #[serde(default)]
    pub models: bool,
}

fn literal(p: &Plan, expr: exact_plan::Code) -> Option<&str> {
    let s = exact_core_plan::direct(p.code(expr), Opcode::Str)?;
    Some(p.str(exact_plan::StrId(s)))
}

// Descend only through fields named by the bounded provider schema.
fn compatible(p: &Plan, id: TypesId, expected: &Value) -> bool {
    let ty = p.type_(id);
    match (ty.kind, expected) {
        (TypeKind::String, Value::String(s)) => s == "string",
        (TypeKind::Bool, Value::String(s)) => s == "bool",
        (TypeKind::Number, Value::String(s)) => s == "number",
        (TypeKind::List, Value::Array(items)) => {
            items.len() == 1 && ty.elem.is_some_and(|e| compatible(p, e, &items[0]))
        }
        (TypeKind::Record, Value::Object(fields)) => {
            ty.fields.len as usize == fields.len()
                && ty.fields.iter().all(|f| {
                    let f = p.field(f);
                    fields
                        .get(p.str(f.name))
                        .is_some_and(|expected| compatible(p, f.ty, expected))
                })
        }
        _ => false,
    }
}

impl Descriptor {
    pub fn accepts(&self, text: &str) -> bool {
        self.commands.iter().any(|line| line == text)
            || text.split_once(' ').is_some_and(|(verb, n)| {
                self.numbers.get(verb).is_some_and(|max| {
                    n.bytes().all(|v| v.is_ascii_digit())
                        && n.parse::<u32>().is_ok_and(|v| v <= *max)
                })
            })
    }

    pub(super) fn takes_send(&self, source: &str) -> bool {
        use exact_plan::{LOAD_MODEL_SEND, PERMISSION_SEND, UNLOAD_MODEL_SEND};
        source == PERMISSION_SEND
            || self.models && [LOAD_MODEL_SEND, UNLOAD_MODEL_SEND].contains(&source)
    }

    pub(super) fn admit(&self, p: &Plan) -> Result<(), String> {
        if self.abi != 1 || !p.timers.is_empty() || !p.sequences.is_empty() {
            return Err("the Linux game provider supports direct HUD actions".into());
        }
        let [surface] = &*p.surfaces else {
            return Err("a Linux game needs one surface".into());
        };
        if p.str(surface.name) != "world" {
            return Err("name the game's canvas surface=world()".into());
        }
        if surface.args.len != 0 {
            return Err("surface \"world\" is a game, which takes no arguments. Write surface=world(), and send each value with postMessage(text, \"world\").".into());
        }
        let mut canvases = p
            .nodes
            .iter()
            .filter(|n| n.node_type == NodeType::Canvas as u8);
        let canvas = canvases.next().ok_or("missing game canvas")?;
        if canvases.next().is_some()
            || canvas.surface.is_none()
            || canvas.arm.is_some()
            || p.nodes.iter().filter(|n| n.surface.is_some()).count() != 1
        {
            return Err("use one unconditional world canvas".into());
        }
        let mut ancestor = Some(canvas);
        while let Some(node) = ancestor {
            for side in [StyleId::Width, StyleId::Height] {
                if !node.bindings.iter().map(|b| p.binding(b)).any(|b| {
                    b.kind == BindingKind::Style
                        && b.id == side as u16
                        && literal(p, b.expr) == Some("100%")
                }) {
                    return Err("the game canvas and its parents must fill the window".into());
                }
            }
            ancestor = node.parent.map(|id| p.node(id));
        }
        for (index, action) in p.actions.iter().enumerate() {
            self.action(p, index, action)?;
        }
        let Some(expected) = &self.record else {
            return p.resources.is_empty().then_some(()).ok_or_else(|| {
                format!("{} publishes no record. Remove exactSurface().", self.world)
            });
        };
        let [record] = &*p.resources else {
            return Err("read the world with one exactSurface resource".into());
        };
        if p.str(record.source) != "exactSurface"
            || record.args.len != 1
            || record
                .args
                .iter()
                .any(|id| literal(p, p.arg(id).expr) != Some("world"))
            || !compatible(p, record.ty, expected)
        {
            return Err(format!("the HUD record does not match {}", self.world));
        }
        Ok(())
    }

    fn action(
        &self,
        p: &Plan,
        index: usize,
        action: &exact_plan::ActionsRow,
    ) -> Result<(), String> {
        let code = bytecode::instructions(p.code(action.body))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "invalid HUD action")?;
        let asks =
            |i: &bytecode::Instruction| self.takes_send(p.str(exact_plan::StrId(i.args[1] as u32)));
        if code.iter().any(|i| i.op == Opcode::Send && !asks(i)) {
            let models = if self.models {
                ", loadModel and unloadModel"
            } else {
                ""
            };
            return Err(format!(
                "In {} a Linux game can send only requestPermission(\"accelerometer\", \"world\"){models}",
                p.str(action.name)
            ));
        }
        if !code.iter().any(|i| i.op == Opcode::Command) {
            return Ok(());
        }
        let fail = || {
            format!(
                "{} requires a declared postMessage command for world",
                p.str(action.name)
            )
        };
        let string = |i: &bytecode::Instruction| {
            (i.op == Opcode::Str).then(|| p.str(exact_plan::StrId(i.args[0] as u32)))
        };
        let [payload @ .., target, send, end] = code.as_slice() else {
            return Err(fail());
        };
        if end.op != Opcode::Return
            || send.op != Opcode::Command
            || p.str(exact_plan::StrId(send.args[0] as u32)) != "postMessage"
            || send.args[1] != 2
            || string(target) != Some("world")
        {
            return Err(fail());
        }
        let param = |i: &bytecode::Instruction| i.op == Opcode::LoadParam && i.args[0] == 0;
        let kind = match payload {
            [one] if string(one).is_some_and(|s| self.accepts(s)) => return Ok(()),
            [one] if param(one) => TypeKind::String,
            [prefix, value, call, concat]
                if param(value)
                    && call.op == Opcode::Call
                    && call.args[0] == exact_plan::Stdlib::ToString as u64
                    && concat.op == Opcode::Concat
                    && string(prefix)
                        .and_then(|s| s.strip_suffix(' '))
                        .is_some_and(|verb| self.numbers.contains_key(verb)) =>
            {
                TypeKind::Number
            }
            _ => return Err(fail()),
        };
        if action.params.len != 1
            || action
                .params
                .iter()
                .any(|id| p.type_(p.param(id).ty).kind != kind)
        {
            return Err(fail());
        }
        self.supplied(p, ActionsId(index as u32), kind)
            .then_some(())
            .ok_or_else(fail)
    }

    /// Whether each run of `action` sends a command that the game can take.
    /// A component that takes the action can supply the argument where it is called, in a
    /// handler or from an action of its own (LLP 1243.002 D2).
    fn supplied(&self, p: &Plan, action: ActionsId, kind: TypeKind) -> bool {
        // Each entry has the number of arguments bound so far, and the component calls
        // that passed the action on.
        let mut pending = vec![(action, 0, Vec::new())];
        let mut seen = BTreeSet::new();
        while let Some(entry) = pending.pop() {
            if !seen.insert(entry.clone()) {
                continue;
            }
            let (action, bound, uses) = entry;
            let argument =
                |id: ArgsId| kind == TypeKind::Number || self.sends(p, p.arg(id).expr, &uses);
            // `then` supplies the answer to a request for motion, which is always this one here.
            if bound == 0
                && !self.accepts("unavailable")
                && p.mutations.iter().any(|m| m.then == Some(action))
            {
                return false;
            }
            // Another event would supply its own value, such as the text of a field.
            for handler in p.handlers.iter().filter(|h| h.action == action) {
                if handler.event != exact_plan::EventKind::Press
                    || bound + handler.args.len != 1
                    || !handler.args.iter().all(argument)
                {
                    return false;
                }
            }
            for frame in &p.component_use_frames {
                let Some(def) = p.def_frame(p.component_use(frame.use_id).def) else {
                    continue;
                };
                for (prop, given) in def.action_props.iter().zip(frame.action_args.iter()) {
                    let given = p.component_use_action(given);
                    if given.target == action {
                        if uses.contains(&frame.use_id) || !given.curried.iter().all(argument) {
                            return false;
                        }
                        let uses = [&uses[..], &[frame.use_id]].concat();
                        pending.push((prop, bound + given.curried.len, uses));
                    }
                }
            }
            for (caller, row) in p.actions.iter().enumerate() {
                let steps: Vec<_> = bytecode::instructions(p.code(row.body)).flatten().collect();
                let calls = |i: &bytecode::Instruction| {
                    i.op == Opcode::CallActionProp && i.args[0] == u64::from(action.0)
                };
                match steps.as_slice() {
                    steps if !steps.iter().any(calls) => {}
                    [call, _] if calls(call) && bound == 1 => {}
                    [value, call, _] if calls(call) && bound == 0 => {
                        if value.op == Opcode::LoadParam {
                            pending.push((ActionsId(caller as u32), 0, uses.clone()));
                        } else if kind == TypeKind::String && !self.sends_value(p, value, &uses) {
                            return false;
                        }
                    }
                    _ => return false,
                }
            }
        }
        true
    }

    /// Whether an expression is one value that is a command of the game.
    fn sends(&self, p: &Plan, expr: exact_plan::Code, uses: &[ComponentUsesId]) -> bool {
        let mut steps = bytecode::instructions(p.code(expr)).flatten();
        let (value, end) = (steps.next(), steps.next());
        end.is_some_and(|i| i.op == Opcode::Return)
            && value.is_some_and(|i| self.sends_value(p, &i, uses))
    }

    /// A component can read the command from a prop: then the call in `uses` must supply
    /// one, or every call when none of `uses` is of that component.
    fn sends_value(
        &self,
        p: &Plan,
        value: &bytecode::Instruction,
        uses: &[ComponentUsesId],
    ) -> bool {
        let id = value.args[0] as u32;
        match value.op {
            Opcode::Str => self.accepts(p.str(exact_plan::StrId(id))),
            Opcode::LoadDerive => p.component_prop(id).is_some_and(|(def, prop)| {
                let supplies = |u: &ComponentUsesRow| {
                    let arg = u.args.iter().nth(prop as usize);
                    arg.is_some_and(|id| self.sends(p, p.arg(id).expr, uses))
                };
                match uses
                    .iter()
                    .map(|id| p.component_use(*id))
                    .find(|u| u.def == def)
                {
                    Some(call) => supplies(call),
                    None => p
                        .component_uses
                        .iter()
                        .filter(|u| u.def == def)
                        .all(supplies),
                }
            }),
            _ => false,
        }
    }
}
