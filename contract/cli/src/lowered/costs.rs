//! A build replaces the provisional decisions with those of the selected plan
//! and its encoded size. The last complete file survives an interrupted write.
use crate::{
    publication::{output_error, write_output},
    sources::Sources,
    CompileError,
};
use contract_lower::{CostOutput, LoweredPlan, Sites};
use contract_syntax::File;
use exact_plan::*;
use serde_json::json;
use std::{
    collections::BTreeMap,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

pub(super) struct Report {
    pub output: Arc<CostOutput>,
    pub rows: Vec<u8>,
    path: PathBuf,
}

impl Report {
    pub(super) fn new(path: PathBuf, root: &Path, sources: &Sources) -> Self {
        let files = sources
            .paths()
            .iter()
            .map(|p| {
                p.strip_prefix(root)
                    .unwrap_or(p)
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        let destination = path.clone();
        let write = Box::new(move |rows: &[u8]| replace(&destination, rows));
        Self {
            output: Arc::new(CostOutput { files, write }),
            rows: Vec::new(),
            path,
        }
    }

    pub(super) fn measure(
        mut self,
        file: &File,
        lowered: &LoweredPlan,
        sites: &Sites,
    ) -> Box<Self> {
        let plan = match lowered {
            LoweredPlan::Ordinary(plan) => plan,
            LoweredPlan::Collection(plan, _) => plan.plan(),
        };
        let bytes = plan.encode().len();
        let mut sizes = sizes(plan, sites);
        // A copied wrapper can forward a child without contributing a single row.
        for inst in &sites.instances {
            let name = inst.component.as_str();
            if !sizes.contains_key(&(name, "shared")) && inst.parent.is_some() {
                sizes.entry((name, "copied")).or_default();
            }
        }
        let declarations: BTreeMap<_, _> = file
            .components
            .iter()
            .map(|c| (c.name.as_str(), c))
            .collect();
        let mut append = |row| {
            serde_json::to_writer(&mut self.rows, &row).unwrap();
            self.rows.push(b'\n');
        };
        let mut attributed = 0;
        for ((id, body), cost) in sizes {
            let Some(c) = declarations.get(id) else {
                continue;
            };
            let size = cost.rows + cost.code + cost.calls;
            attributed += size;
            append(json!({"kind":"size","id":id, "name":c.declared_name(),
                "file":self.output.files.get(c.span.source_id as usize), "line":c.span.line,
                "body":body,"nodes":cost.nodes, "bytes":size, "code_bytes":cost.code,
                "call_bytes":cost.calls}));
        }
        append(json!({"kind":"overhead", "bytes":bytes-attributed}));
        append(json!({"kind":"total","bytes":bytes, "nodes":plan.nodes.len()}));
        Box::new(self)
    }

    pub(super) fn publish(&self) -> Result<(), Vec<CompileError>> {
        (self.output.write)(&self.rows).map_err(|message| error(&self.path, message))
    }
}

pub(crate) fn begin() -> Result<(), Vec<CompileError>> {
    if let Some(path) = crate::costs_path() {
        replace(&path, CostOutput::HEADER).map_err(|message| error(&path, message))?;
    }
    Ok(())
}

fn error(path: &Path, message: String) -> Vec<CompileError> {
    vec![output_error(path, message)]
}

fn replace(path: &Path, rows: &[u8]) -> Result<(), String> {
    let name = path.to_string_lossy();
    // A typo in an output path must never replace the app or one of its imports.
    if let Ok(meta) = path.symlink_metadata() {
        let mut existing = [0; CostOutput::HEADER.len()];
        if !meta.is_file()
            || meta.len() != 0
                && (std::fs::File::open(path)
                    .and_then(|mut f| f.read_exact(&mut existing))
                    .is_err()
                    || existing != CostOutput::HEADER)
        {
            return Err(format!(
                "Choose a new --costs file. {name} is not a component cost report."
            ));
        }
    }
    write_output(path, rows).map_err(|e| format!("Cannot write --costs {name}. {}", e.message))
}

#[derive(Default)]
struct Cost {
    nodes: usize,
    rows: usize,
    calls: usize,
    code: usize,
}

type Owner<'a> = (&'a str, &'static str);
type Claims<'a> = BTreeMap<ArgsId, BTreeMap<Owner<'a>, bool>>;

/// Note who uses each of these argument rows, and whether its first use is in a call.
fn claim<'a>(
    args: &mut Claims<'a>,
    rows: impl Iterator<Item = ArgsId>,
    (owner, call): (Owner<'a>, bool),
) {
    for row in rows {
        args.entry(row).or_default().entry(owner).or_insert(call);
    }
}

fn sizes<'a>(plan: &'a Plan, sites: &'a Sites) -> BTreeMap<Owner<'a>, Cost> {
    let owner = |index: u32| {
        let instance = &sites.instances[index as usize];
        let body = if index == 0 {
            "root"
        } else if instance.parent.is_none() {
            "shared"
        } else {
            "copied"
        };
        (instance.component.as_str(), body)
    };
    let shared = |id: ComponentDefsId| {
        let region = plan.arm(plan.component_def(id).arm).region;
        owner(sites.regions[region.0 as usize])
    };
    let mut costs = BTreeMap::<_, Cost>::new();
    // Interned instructions used by more than one owner belong to the common pool.
    // Shape compression also stores its operands separately from their instructions.
    let mut code = BTreeMap::new();
    // Equal argument lists share one run of rows, which can serve calls and handlers of several
    // owners. The flag marks the arguments of a call.
    let mut args = BTreeMap::new();
    let mut add = |key, body: Code| {
        if body.len != 0 && !plan.shares_code_shapes() {
            let entry = code.entry((body.offset, body.len)).or_insert(Some(key));
            if *entry != Some(key) {
                *entry = None;
            }
        }
    };
    for (i, node) in plan.nodes.iter().enumerate() {
        let key = owner(sites.nodes[i].instance);
        let cost = costs.entry(key).or_default();
        cost.nodes += 1;
        cost.rows += NodesRow::WIRE_BYTES + node.bindings.len as usize * BindingsRow::WIRE_BYTES;
        for b in node.bindings.iter() {
            add(key, plan.binding(b).expr);
        }
        if let Some(id) = node.surface {
            let args = plan.surface(id).args;
            cost.rows += SurfacesRow::WIRE_BYTES + args.len as usize * SurfaceArgsRow::WIRE_BYTES;
            for a in args.iter() {
                add(key, plan.surface_arg(a).expr);
            }
        }
        for h in node.handlers.iter() {
            cost.rows += HandlersRow::WIRE_BYTES;
            claim(&mut args, plan.handler(h).args.iter(), (key, false));
        }
    }
    for look in &plan.looks {
        let key = owner(sites.nodes[look.node.0 as usize].instance);
        costs.entry(key).or_default().rows +=
            LooksRow::WIRE_BYTES + look.bindings.len as usize * BindingsRow::WIRE_BYTES;
        for b in look.bindings.iter() {
            add(key, plan.binding(b).expr);
        }
    }
    for (region, &index) in plan.regions.iter().zip(&sites.regions) {
        let key = owner(index);
        costs.entry(key).or_default().rows +=
            RegionsRow::WIRE_BYTES + region.arms.len as usize * ArmsRow::WIRE_BYTES;
        add(key, region.subject);
        add(key, region.key);
    }
    for (slot, at) in plan.slots.iter().zip(&sites.slots) {
        let key = owner(at.instance);
        costs.entry(key).or_default().rows += SlotsRow::WIRE_BYTES;
        add(key, slot.init);
    }
    for (derive, at) in plan.derives.iter().zip(&sites.derives) {
        let key = owner(at.instance);
        costs.entry(key).or_default().rows += DerivesRow::WIRE_BYTES;
        add(key, derive.body);
    }
    for (resource, at) in plan.resources.iter().zip(&sites.resources) {
        let key = owner(at.instance);
        costs.entry(key).or_default().rows += ResourcesRow::WIRE_BYTES;
        for run in [resource.args, resource.each, resource.gate] {
            claim(&mut args, run.iter(), (key, false));
        }
    }
    for (action, at) in plan.actions.iter().zip(&sites.actions) {
        let key = owner(at.instance);
        costs.entry(key).or_default().rows += ActionsRow::WIRE_BYTES;
        add(key, action.body);
    }
    for i in 0..plan.component_defs.len() {
        costs
            .entry(shared(ComponentDefsId(i as u32)))
            .or_default()
            .rows += ComponentDefsRow::WIRE_BYTES;
    }
    for frame in &plan.component_def_frames {
        costs.entry(shared(frame.def)).or_default().rows += ComponentDefFramesRow::WIRE_BYTES;
    }
    for slot in &plan.component_slots {
        costs.entry(shared(slot.def)).or_default().rows += ComponentSlotsRow::WIRE_BYTES;
    }
    for call in &plan.component_uses {
        let key = shared(call.def);
        costs.entry(key).or_default().calls += ComponentUsesRow::WIRE_BYTES;
        claim(&mut args, call.args.iter(), (key, true));
    }
    for frame in &plan.component_use_frames {
        let key = shared(plan.component_use(frame.use_id).def);
        costs.entry(key).or_default().calls += ComponentUseFramesRow::WIRE_BYTES
            + frame.action_args.len as usize * ComponentUseActionsRow::WIRE_BYTES;
        for action in frame.action_args.iter() {
            let curried = plan.component_use_action(action).curried;
            claim(&mut args, curried.iter(), (key, true));
        }
    }
    for (id, claims) in args {
        let expr = plan.arg(id).expr;
        for &key in claims.keys() {
            add(key, expr);
        }
        let mut claims = claims.into_iter();
        if let (Some((key, call)), None) = (claims.next(), claims.next()) {
            let cost = costs.entry(key).or_default();
            *(if call {
                &mut cost.calls
            } else {
                &mut cost.rows
            }) += ArgsRow::WIRE_BYTES;
        }
    }
    for ((_, len), key) in code {
        if let Some(key) = key {
            costs.entry(key).or_default().code += len as usize;
        }
    }
    costs
}
