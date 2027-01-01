//! Map authored input to the same typed message a local provider sends.
use super::*;
use exact_plan::ActionsId;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct View {
    name: Option<String>,
    tap: Option<Binding>,
    down: Option<Binding>,
    #[serde(rename = "move")]
    movement: Option<Binding>,
    up: Option<Binding>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Binding {
    pub(super) event: String,
    args: Vec<Json>,
}

pub(super) fn packages(plan: &Plan) -> impl Iterator<Item = (&str, &str)> {
    plan.views.iter().filter_map(|view| {
        let package = plan.str(view.package);
        let slug = package.strip_prefix("local/")?;
        contract::app_owned_module(package).then_some((package, slug))
    })
}

pub(super) fn load(map: &SourceMap, plan: &Plan) -> Result<BTreeMap<String, View>, String> {
    let mut fixtures = BTreeMap::new();
    const LIMIT: usize = 64 * 1024;
    for (package, slug) in packages(plan).collect::<BTreeSet<_>>() {
        let path = format!("modules/{slug}/views.test.json");
        let at = |why: String| format!("{path}: {why}");
        // The folder can be a link to a shared module. The file cannot.
        let folder = contract::module_folder(map.compiled_app_root(), slug, None).map_err(at)?;
        let module = contract::WorkspacePolicy::new(folder, LIMIT, LIMIT);
        let read = module.and_then(|module| module.read_relative_file("views.test.json", LIMIT));
        let text = match read {
            Ok((_, _, text)) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => {
                return Err(at(format!(
                    "use a regular file of at most 64 KiB without symlinks ({e})"
                )))
            }
        };
        let file: BTreeMap<String, View> =
            serde_json::from_str(&text).map_err(|e| at(e.to_string()))?;
        for (name, fixture) in file {
            let view = map
                .local_view(package, &name)
                .ok_or_else(|| at(format!("use a view declared in {package}, found {name:?}")))?;
            fixture
                .check(&view.declared.props, &view.declared.events)
                .map_err(|why| at(format!("{name}: {why}")))?;
            fixtures.insert(view.tag.clone(), fixture);
        }
    }
    Ok(fixtures)
}

impl View {
    fn check(
        &self,
        props: &BTreeMap<String, String>,
        events: &BTreeMap<String, Vec<String>>,
    ) -> Result<(), String> {
        if let Some(prop) = &self.name {
            if !matches!(
                props.get(prop).map(String::as_str),
                Some("string" | "option<string>")
            ) {
                return Err(format!("name needs a declared string prop, found {prop:?}"));
            }
        }
        let drag = [&self.down, &self.movement, &self.up];
        if drag.iter().any(|b| b.is_some()) && drag.iter().any(|b| b.is_none()) {
            return Err("supply down, move and up together for a drag".into());
        }
        for binding in std::iter::once(&self.tap).chain(drag).flatten() {
            let name = &binding.event;
            let types = events
                .get(name)
                .ok_or_else(|| format!("use a declared event, found {name:?}"))?;
            if binding.args.len() != types.len() {
                return Err(format!(
                    "{name} argument count must be {}, got {}",
                    types.len(),
                    binding.args.len()
                ));
            }
        }
        Ok(())
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    fn view_fixture(&self, id: SlotId) -> Option<&View> {
        let views = self.inspect.dev.as_ref()?.views.as_ref()?;
        let props = self.session.as_ref()?.reader().get(id)?.properties;
        let set = props.carried()?;
        let tag = carried::column_text(set.as_ref(), PropId::NativeViewModuleName)?;
        tag.with_str(|name| views.get(name))
    }

    pub(super) fn view_name(
        &self,
        id: SlotId,
        scene: &exact_scene::Snapshot,
        node: u32,
    ) -> Option<String> {
        let prop = self.view_fixture(id)?.name.as_ref()?;
        if let Some((_, label)) = scene.row::<exact_scene::Label>(node) {
            return Some(label.clone());
        }
        let props = self.session.as_ref()?.reader().get(id)?.properties;
        let set = props.carried()?;
        let json = carried::column_text(set.as_ref(), PropId::NativeViewProps)?;
        let values = json.with_str(|s| serde_json::from_str::<Json>(s).ok())?;
        values[prop].as_str().map(str::to_owned)
    }

    pub(super) fn view_binding(&self, id: SlotId, kind: EventKind) -> Option<&Binding> {
        let view = self.view_fixture(id)?;
        match kind {
            EventKind::Press if self.session.as_ref()?.handler(id, kind).is_none() => {
                view.tap.as_ref()
            }
            EventKind::Pointerdown => view.down.as_ref(),
            EventKind::Pointermove => view.movement.as_ref(),
            EventKind::Pointerup => view.up.as_ref(),
            _ => None,
        }
    }

    pub(super) fn view_handler(&self, id: SlotId, event: &str) -> Option<ActionsId> {
        let session = self.session.as_ref()?;
        let site = session.node_site(id)?;
        self.plan.node(site).handlers.iter().find_map(|index| {
            let handler = self.plan.handler(index);
            (self.plan.view_event_name(handler) == Some(event)).then_some(handler.action)
        })
    }

    pub(super) fn deliver_view_message(
        &mut self,
        id: SlotId,
        kind: EventKind,
        offset: Option<[f64; 2]>,
        writes: &mut Vec<Write>,
    ) -> Option<Verdict> {
        let binding = self.view_binding(id, kind)?;
        let mut args = Json::from(binding.args.clone());
        if let Some(point) = offset {
            coordinates(&mut args, point);
        }
        let event = binding.event.clone();
        Some(self.send_view_event(id, &event, args, writes))
    }

    fn send_view_event(
        &mut self,
        id: SlotId,
        event: &str,
        args: Json,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let Some(action) = self.view_handler(id, event) else {
            self.log.refused.push((
                self.log.next_index(),
                refusal::Reason::Named("Bind the declared view event to a typed action."),
            ));
            return Verdict::CommitRefused;
        };
        let wire = serde_json::json!({"exact:event": event, "args": args});
        let payload = Value::str(&wire.to_string());
        let kind = EventKind::Message;
        let sample = self.prepare_input(Some(id));
        let session = self.session.as_mut().expect("mounted view");
        let result = session.dispatch_at(id, kind, Some(payload), sample);
        self.finish_input(id, kind, Some(action), result, writes)
    }

    /// The generation of a mounted view that listens for `event`.
    pub fn view_mount(&self, node: u32, event: &str) -> Result<u32, String> {
        self.mounted_node(node)
            .filter(|&(_, id)| self.authored_test() && self.view_handler(id, event).is_some())
            .and_then(|(_, id)| self.slot_generation(id))
            .ok_or_else(|| format!("the mounted node listens for no view event {event:?}"))
    }

    /// A native bridge names the mount that sent the message, so a late one meets this rule.
    pub(crate) fn authored_view_event(
        &mut self,
        sent: &exact_engine_api::ViewEvent,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        if !self.authored_test() {
            return Verdict::AppRefused;
        }
        let payload = sent.payload.as_deref().map(serde_json::from_str::<Json>);
        let Ok(payload) = payload.transpose() else {
            return Verdict::AppRefused;
        };
        let target = exact_scene::Target::new(0, sent.node, sent.generation);
        let Some(id) = self.live_native_slot(target, true) else {
            return Verdict::Dropped;
        };
        let args = payload.into_iter().collect();
        self.send_view_event(id, &sent.event, args, writes)
    }

    pub(super) fn module_handler(&self, event: &str) -> Option<ActionsId> {
        let mut heard = self.plan.module_events.iter();
        Some(heard.find(|e| self.plan.str(e.declared) == event)?.action)
    }

    pub(super) fn tool(&self, name: &str) -> Option<&exact_plan::ToolsRow> {
        self.plan
            .tools
            .iter()
            .find(|t| self.plan.str(t.name) == name)
    }

    pub(crate) fn authored_tool(
        &mut self,
        name: &str,
        arguments: &[u8],
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let Some(tool) = self.tool(name).filter(|_| self.authored_test()) else {
            return Verdict::AppRefused;
        };
        let Some(root) = self.view.sites.roots.first().copied() else {
            return Verdict::AppRefused;
        };
        let Ok(Value::List(args)) = Value::from_bytes(arguments) else {
            return Verdict::AppRefused;
        };
        let action = tool.action;
        let params = self.plan.action(action).params;
        if args.len() != params.len as usize
            || args
                .iter()
                .zip(params.iter())
                .any(|(v, p)| !v.conforms(&self.plan, self.plan.param(p).ty))
        {
            return Verdict::AppRefused;
        }
        let available = tool.available;
        let sample = self.prepare_input(None);
        let session = self.session.as_mut().expect("mounted app");
        if available.is_some_and(|id| session.derive(id) != Some(&Value::Bool(true))) {
            return Verdict::Dropped;
        }
        let result = session.authored_tool_at(action, &args, sample);
        self.finish_input(root, EventKind::Message, Some(action), result, writes)
    }

    /// The person did not cause it, so its action runs as a timer's does.
    pub(crate) fn authored_module_event(
        &mut self,
        event: &str,
        payload: &str,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let action = self.module_handler(event).filter(|_| self.authored_test());
        let Some((action, root)) = action.zip(self.view.sites.roots.first().copied()) else {
            return Verdict::AppRefused;
        };
        // An action can leave out the event's argument.
        let param = self.plan.action(action).params.iter().next();
        let args = param.map(|p| {
            let ty = self.plan.param(p).ty;
            exact_plan_observe::decode(&self.plan, ty, payload.as_bytes())
        });
        let Some(args) = args.into_iter().collect::<Option<Vec<_>>>() else {
            return Verdict::AppRefused;
        };
        let sample = self.prepare_input(None);
        let session = self.session.as_mut().expect("mounted app");
        let result = session.module_event_at(action, &args, sample);
        self.finish_input(root, EventKind::Message, Some(action), result, writes)
    }
}

fn coordinates(value: &mut Json, point: [f64; 2]) {
    match value {
        Json::String(s) if s == "$x" => *value = point[0].into(),
        Json::String(s) if s == "$y" => *value = point[1].into(),
        Json::Array(items) => items.iter_mut().for_each(|v| coordinates(v, point)),
        Json::Object(fields) => fields.values_mut().for_each(|v| coordinates(v, point)),
        _ => {}
    }
}
