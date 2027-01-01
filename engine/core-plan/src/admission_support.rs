use super::*;

/// A refused boot's detail: a solver's refusal by its public name, which the host maps to
/// its fix, and any other by its verdict.
pub(crate) fn boot_refused(e: exact_core::CoreVerdict) -> String {
    use exact_core::{CoreFault, CoreVerdict, RefusalCause};
    match e {
        CoreVerdict::Refused(RefusalCause::Fault(CoreFault::LayoutRefused(key))) => {
            key.key().into()
        }
        e => format!("core boot refused: {e:?}"),
    }
}

/// A resource or fetch declaration needs a work book independently of action bodies.
pub fn needs_data(plan: &Plan) -> bool {
    !plan.resources.is_empty() || !plan.fetches.is_empty()
}

/// The work book is also needed when a decoded action sends to an app source.
pub fn uses_data(plan: &Plan, used: &Counts) -> bool {
    // A local package links its public siblings, including calls an update
    // can activate from an artifact that currently uses only a widget.
    needs_data(plan)
        || used.contains_key("opcode.Send")
        || plan
            .views
            .iter()
            .any(|row| plan.str(row.package).starts_with("local/"))
}

/// Link transport diagnostics only for plans that inspect failure records.
pub fn needs_failure_records<const SELECT: u32>(plan: &Plan, used: &Counts) -> bool {
    plan.handles_failures()
        || (SELECT & MUTATION_OWNERS != 0 && plan.reads_local_failure())
        || used.contains_key("opcode.FailureMutation")
        || used.contains_key("opcode.FailureResource")
        || used.contains_key("opcode.FailureMoreResource")
}

/// The unsupported keys, with the repair for a product's list selection.
pub fn require_supported<const SELECT: u32>(admission: &Admission) -> Result<(), String> {
    admission.require_supported().map_err(|mut reason| {
        let gaps = &admission.missing;
        if SELECT & LISTS == 0 && gaps.contains_key("node.List") {
            reason.push_str(". Regenerate the product links with the list entry");
        }
        if SELECT & LISTS != 0 {
            lists::repair::<SELECT>(gaps, &mut reason);
        }
        reason
    })
}

pub(super) fn inspect_selected<const DATA: bool, const SELECT: u32, const DOCUMENT: bool>(
    input: exact_plan::input::PlanView<'_>,
    lookup: impl Fn(&str) -> Option<Lower>,
    host: impl FnOnce(Links) -> AdmissionHost,
    scan: &mut code::Scan,
    links: Links,
    site: impl FnMut(AdmissionSite, &str),
) -> Result<Admission, String> {
    let p = (links.decoder.validate)(input, links.admits_pages::<SELECT>())
        .map_err(|e| format!("invalid format-7 plan: {e}"))?;
    #[cfg(exact_core_product)]
    p.check_page_target(exact_plan::page::HOST_PLATFORM)?;
    if p.kernel_schema_digest != catalog::KERNEL_DIGEST {
        return Err("kernel schema digest differs; recompile the plan".into());
    }
    theme::in_batch(&links, p, || {
        let admission =
            inspection::inspect_rows::<DATA, SELECT, DOCUMENT>(p, lookup, host, scan, links, site)?;
        #[cfg(any(exact_update_kinds, not(exact_core_product)))]
        let mut admission = admission;
        #[cfg(exact_update_kinds)]
        if let Some(own) = links.decoder.kinds {
            kinds::refuse_others(p, own, &mut admission);
        }
        #[cfg(not(exact_core_product))]
        links.drop_inert(&mut admission);
        Ok(admission)
    })
}

/// A plan row responsible for a development admission finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum AdmissionSite {
    Node(exact_plan::NodesId),
    Handler(exact_plan::NodesId, exact_plan::HandlersId),
    ModuleSource(exact_plan::StrId),
    Send(exact_plan::StrId),
    Binding(exact_plan::BindingsId),
    NodeBinding(exact_plan::NodesId, exact_plan::BindingsId),
    Resource(exact_plan::ResourcesId),
    Action(exact_plan::ActionsId),
}

#[cfg(not(exact_core_no_std))]
impl AdmissionSite {
    pub fn binding(self, plan: &Plan) -> Option<exact_plan::BindingsRow> {
        match self {
            Self::Binding(id) | Self::NodeBinding(_, id) => Some(plan.binding(id)),
            _ => None,
        }
    }
}

pub(super) fn check_derives<'a>(
    p: &Plan,
    scan: &mut code::Scan,
    code_at: &impl Fn(exact_plan::Code) -> exact_plan::CodeSlice<'a>,
    record: &mut impl FnMut(&str, usize),
) {
    for row in &p.derives {
        let body = code_at(row.body);
        let alias = state::direct(&body, Opcode::LoadSlot).map(SlotsId);
        if row.unsettled && row.owner.is_none() {
            scan.walk(&body, |i| {
                if matches!(
                    i.op,
                    Opcode::LoadItem | Opcode::LoadIndex | Opcode::LoadBound
                ) {
                    record("derives.computed-or-scoped", 1);
                }
            });
        } else if !row.unsettled && alias.is_some_and(|slot| p.slot(slot).ty != row.ty) {
            record("derives.alias-type", 1);
        }
    }
}

impl AdmissionSite {
    pub fn update_style_refusal(location: &str) -> String {
        format!("The installed app cannot read {location}.")
    }

    /// An update has no source map. Identify the element in the plan instead.
    pub fn style_location(self, plan: &Plan) -> Option<String> {
        let (property, offset) = self.style_property(plan)?;
        Some(format!("{property} at offset {offset}"))
    }

    /// Repeated reader failures on one element count once, at the first offset.
    pub fn style_property(self, plan: &Plan) -> Option<(String, u32)> {
        let binding = match self {
            Self::Binding(id) | Self::NodeBinding(_, id) => id,
            _ => return None,
        };
        let row = plan.binding(binding);
        let style = row.style_id()?;
        let name = catalog::name(catalog::STYLE_ALIASES, style as u16)
            .map(String::from)
            .unwrap_or_else(|| style.name().replace('_', "-"));
        let property = match self.style_element(plan) {
            Some(element) => format!("{element}, {name}"),
            None => name,
        };
        Some((property, row.expr.offset))
    }

    pub fn style_element(self, plan: &Plan) -> Option<String> {
        let index = match self {
            Self::NodeBinding(id, _) => id.0 as usize,
            Self::Binding(binding) => plan
                .nodes
                .iter()
                .position(|n| n.bindings.iter().any(|id| id == binding))?,
            _ => return None,
        };
        let element = plan.node(exact_plan::NodesId(index as u32));
        let tag = vocab::NodeType::from_wire(element.node_type)?.name();
        Some(format!("{tag} element {index}"))
    }
}

impl Links {
    /// Check the same selection as session creation, retaining the first missing style's site.
    pub fn admit_update<const DATA: bool, const SELECT: u32>(
        self,
        host: AdmissionHost,
        plan: &Plan,
    ) -> Result<Admission, String> {
        let mut sites = alloc::collections::BTreeMap::new();
        let report = self.admit_linked_on::<DATA, SELECT>(host, plan, |site, key| {
            if matches!(
                site,
                AdmissionSite::Binding(_) | AdmissionSite::NodeBinding(_, _)
            ) {
                sites.entry(String::from(key)).or_insert(site);
            }
        })?;
        require_supported::<SELECT>(&report).map_err(|reason| {
            // A missing row can have a count alone, with no value diagnostic.
            let location = report.missing.keys().find_map(|key| {
                if let Some(location) = sites.get(key).and_then(|site| site.style_location(plan)) {
                    return Some(location);
                }
                let style = vocab::StyleId::from_name(key.strip_prefix("style.")?)?;
                let index = plan.bindings.iter().position(|row| row.is_style(style))?;
                AdmissionSite::Binding(exact_plan::BindingsId(index as u32)).style_location(plan)
            });
            match location {
                Some(location) => {
                    let why = AdmissionSite::update_style_refusal(&location);
                    format!("{why} {reason}. Remove the style or change its value.")
                }
                None => reason,
            }
        })?;
        Ok(report)
    }
}
