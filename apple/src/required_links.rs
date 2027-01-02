//! Registry rows selected by a standalone plan or an origin collection.
use exact_core_plan::BindingKey;
use exact_plan::{bytecode::instructions_of, Plan};
use exact_schema::{NodeType, PropId};
include!("../link_table.rs");

pub(crate) fn account_update(bytes: &[u8]) -> Result<Plan, String> {
    use exact_plan::collection::{Admission, CollectionPlan};
    CollectionPlan::decode_account(bytes, Admission::Open, CollectionPlan::decode_extended)
        .map(|(opened, _)| opened.into_plan())
        .map_err(|e| e.to_string())
}

pub(crate) fn account_links(plan: &Plan) -> exact_core_plan::Links {
    exact_core_link::development(plan, exact_core_plan::StyleColumn::Web, true)
        .with_clipboard_writer(exact_core_plan::clipboard_writer_required(plan))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RequestFlag(pub(crate) bool);
impl RequestFlag {
    pub(crate) fn classifies_accounts(self) -> bool {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ListFlag(pub(crate) bool);
impl ListFlag {
    pub(crate) fn has_seek(self) -> bool {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RequiredLinks {
    pub(crate) requests: Option<RequestFlag>,
    pub(crate) transport: Option<()>,
    pub(crate) router: Option<()>,
    pub(crate) settings: Option<()>,
    pub(crate) lists: Option<ListFlag>,
    pub(crate) canvas: Option<()>,
    pub(crate) format: Option<()>,
    pub(crate) geometry: Option<()>,
    pub(crate) surface_answer: Option<()>,
    pub(crate) keyframes: Option<()>,
    pub(crate) components: Option<()>,
}

pub(crate) fn has_node(plan: &Plan, kind: NodeType) -> bool {
    plan.nodes.iter().any(|n| n.node_type == kind as u8)
}

pub(crate) fn required_plan_links(plan: &Plan) -> RequiredLinks {
    scan_required_links(plan, false)
}

pub(crate) fn scan_required_links(
    units: &impl exact_plan::units::Units,
    origin: bool,
) -> RequiredLinks {
    use exact_plan::{Opcode, Stdlib, StrId};
    use Stdlib::*;

    let plan = units.plan();
    let node = |kind| has_node(plan, kind);
    // FormatTime alone uses the built-in formatter unless the plan selects a locale.
    let mut format = plan.format.is_some();
    let mut geometry = false;
    let mut seek = false;
    let resource = |name: &str| plan.resources.iter().any(|r| plan.str(r.source) == name);
    let transport = !plan.sequences.is_empty() || resource("exactTransport");
    let surface_answer = resource("exactSurface");
    units.each_unit(&mut |code| {
        for instruction in instructions_of(plan.read_code_at(code).0).flatten() {
            let args = instruction.args;
            match instruction.op {
                Opcode::Command => {
                    seek |= args[1] == 7 && plan.str(StrId(args[0] as u32)) == "scrollIntoView";
                }
                Opcode::Call => match Stdlib::from_wire(args[0] as u8) {
                    Some(
                        FormatDate | FormatDateRange | FormatDuration | RelativeTime | FormatNumber
                        | ToFixed | FormatDecimal | FormatDay,
                    ) => format = true,
                    Some(
                        Frame | Measure | RangeFrame | ElementFromPoint | ElementsFromPoint
                        | QuerySelectorAll | ScrollMetrics | LangOf,
                    ) => geometry = true,
                    _ => {}
                },
                _ => {}
            }
        }
    });
    let lists = node(NodeType::List);
    if lists && !seek {
        seek = [PropId::ReorderGroup, PropId::ReorderFor]
            .into_iter()
            .all(|prop| plan.bindings.iter().any(|row| row.is_prop(prop)));
    }
    let external = |name| !origin || plan.str(name) != "exactTime";
    let requests = !plan.fetches.is_empty()
        || !plan.mutations.is_empty()
        || plan.sources.iter().any(|s| external(s.name))
        || plan.resources.iter().any(|r| external(r.source));
    let components = !plan.component_defs.is_empty()
        || !plan.route_params.is_empty()
        || !plan.redirects.is_empty()
        || !plan.route_guards.is_empty()
        || !plan.route_splits.is_empty()
        || !plan.route_windows.is_empty();
    RequiredLinks {
        requests: requests.then(|| RequestFlag(units.needs_account_classification())),
        transport: transport.then_some(()),
        router: plan.router.is_some().then_some(()),
        settings: (!origin && plan.root_settings_required()).then_some(()),
        lists: lists.then_some(ListFlag(seek)),
        canvas: node(NodeType::Canvas).then_some(()),
        format: format.then_some(()),
        geometry: geometry.then_some(()),
        surface_answer: surface_answer.then_some(()),
        keyframes: (!plan.keyframes.is_empty()).then_some(()),
        components: components.then_some(()),
    }
}
pub(crate) fn required_rows(required: &RequiredLinks) -> Vec<&'static str> {
    macro_rules! select {
        ($($name:ident => $field:ident [$($selection:tt)*]),*) => {
            [$(apple_links!(@required required, $field [$($selection)*]).then_some(stringify!($name))),*]
        };
    }
    apple_links!(select).into_iter().flatten().collect()
}

pub(crate) fn registry_kinds(plan: &Plan) -> impl Iterator<Item = String> {
    required_rows(&required_plan_links(plan))
        .into_iter()
        .map(|row| format!("registry.{row}"))
}

/// Delivery always links paged code, shapes, HTTP rereads and shared answers.
/// Sharing derives only caches results. Match every field so a new archive
/// switch requires a decision here, for both the installed app and the record.
pub(crate) fn account_flags(
    code: exact_plan::code_links::Archive,
) -> impl Iterator<Item = (&'static str, bool)> {
    macro_rules! readers {
        ($($field:ident => $name:literal),+ $(,)?) => {{
            let exact_plan::code_links::Archive {
                paged: _, code_shapes: _, rereads: _, shared_answers: _, shared_derives: _,
                $($field,)+
            } = code;
            [$( (concat!("archive.", $name), $field) ),+].into_iter()
        }};
    }
    readers! {
        scalars => "scalars",
        dates => "dates",
        full_dates => "full-dates",
        file_sizes => "file-sizes",
        first_day => "first-day",
        send_keys => "send-keys",
        action_calls => "action-calls",
        resource_pages => "resource-pages",
        defaults => "defaults",
        functions => "functions",
        live => "live",
        timeouts => "timeouts",
        locale_choice => "locale-choice",
        route_results => "route-results",
        skipped_lists => "skipped-lists",
        run_room => "run-room",
        font_leading => "font-leading",
        text_language => "text-language",
        text_size_limit => "text-size-limit",
        decoration_ink => "decoration-ink",
        numerals => "numerals",
        accent_roles => "accent-roles",
        theme_modes => "theme-modes",
        dials => "dials",
        confirm_leave => "confirm-leave",
        visit_visible => "visit-visible",
        visit_status => "visit-status",
        swipe_groups => "swipe-groups",
        pointer_capture => "pointer-capture",
        bottom_bar => "bottom-bar",
        fenced_sends => "fenced-sends",
        inline_flex => "inline-flex",
    }
}

pub(crate) fn account_readers(
    code: exact_plan::code_links::Archive,
) -> impl Iterator<Item = &'static str> {
    account_flags(code).filter_map(|(name, needed)| needed.then_some(name))
}
