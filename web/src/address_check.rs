//! Build-time address sinks for credential values (LLP 1172.007.000 D5).
use crate::{diagnostic, plan::Plan, projection::props, provenance, visit_writes};
use exact_data_seam::fetch_template::{self, Part};
use exact_diag::{Diagnostic, Range};
use exact_kernel_style::PropId;
use exact_plan::{Stdlib, StrId, LOAD_MODEL_SEND, OPEN_HERE, SHARE_SEND};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Sink {
    Route {
        action: usize,
        pc: usize,
    },
    Command {
        action: usize,
        pc: usize,
        name: StrId,
    },
    Resource(usize),
    Mutation {
        action: usize,
        mutation: usize,
        source: StrId,
    },
    Property {
        site: usize,
        property: PropId,
    },
}

// The kernel represents these addresses as strings. The first two have web
// attribute printers. The others name request destinations or media metadata.
pub(crate) const PROPERTIES: [PropId; 9] = [
    PropId::Href,
    PropId::ImageSource,
    PropId::Src,
    PropId::Poster,
    PropId::ImagePlaceholder,
    PropId::MediaArtwork,
    PropId::Action,
    PropId::HeadImage,
    PropId::HeadCanonical,
];

pub(crate) fn url_arguments(plan: &Plan) -> Result<BTreeMap<StrId, Vec<usize>>, String> {
    let names = plan.sources.iter().map(|s| s.name);
    let own = names.filter(|name| matches!(plan.str(*name), SHARE_SEND | LOAD_MODEL_SEND));
    let mut arguments: BTreeMap<_, _> = own.map(|name| (name, vec![2])).collect();
    for fetch in &plan.fetches {
        let source = plan.source(fetch.source).name;
        let params: BTreeMap<_, _> = plan
            .fetch_parts(fetch.params)
            .enumerate()
            .map(|(i, (name, _))| (name, i))
            .collect();
        let mut positions = BTreeSet::new();
        fetch_template::expand(plan.str(fetch.url), |part| {
            if let Part::Param(name) = part {
                positions.insert(*params.get(name)?);
            }
            Some(String::new())
        })
        .ok_or_else(|| format!("The URL template of source `{}` needs balanced braces and declared parameter names", plan.str(source)))?;
        if !positions.is_empty() {
            arguments.insert(source, positions.into_iter().collect());
        }
    }
    Ok(arguments)
}

pub(crate) fn carries(function: Stdlib) -> bool {
    use Stdlib::*;
    match function {
        Length | IsEmpty | Depth | Includes | StartsWith | EndsWith | IndexOf => false,
        ScrollMetrics => false,
        PerformanceNow | FormatShortcut | FormatTime | ToString | Floor | Max | Min | Open
        | Push | Replace | ReplaceCovered | Back | Select | Go | Reset | Stack | Top | Params
        | SearchParam | EncodeURIComponent | EncodeRouteSegment | Trim | First | T | Map
        | Filter | Join | FormatDate | FormatDateRange | FormatDuration | RelativeTime
        | FormatNumber | Frame | Measure | At | Slice | ReplaceAll | EscapeHtml | ToLowerCase
        | Concat | Split | ElementFromPoint | ElementsFromPoint | QuerySelectorAll
        | ParseNumber | Ceil | Round | CalendarDiff | CalendarAdd | UtcOffsetAt | TimestampAt
        | ToFixed | FormatDecimal | FormatDay | Sin | Cos | Sqrt | Cbrt | Atan2 | Exp | Log
        | Pow | FirstGraphemes | CanonicalLocale | LangOf | Normalize | FoldAccents
        | FoldLatinAccents | Graphemes | IsIdeographic | Sum | SortBy | ToUpperCase | Range
        | Flat | RangeFrame | SharedFiles | Fragment => true,
    }
}

pub(crate) fn diagnostics(
    plan: &exact_plan::Plan,
    map: &contract::SourceMap,
    app: &Path,
) -> Result<Vec<Diagnostic>, String> {
    let leaks = visit_writes::addresses(plan)?;
    let mut findings = Vec::with_capacity(leaks.len());
    let mut mutations = BTreeSet::new();
    for (field, sink) in leaks {
        if let Sink::Mutation {
            mutation, source, ..
        } = sink
        {
            if !mutations.insert((field, mutation, source)) {
                continue;
            }
        }
        let (sink, sink_range) = sink.describe(plan, map, app);
        let source_range = provenance::range(map, field, app).ok();
        let field = match &source_range {
            Some(at) => format!("at {}:{}:{}", at.file, at.line, at.column),
            None => props::literal(&Plan::new(plan), field, PropId::AccessibilityLabel)
                .map_or_else(
                    || format!("at site {field}"),
                    |label| format!("{label:?} at site {field}"),
                ),
        };
        let mut finding = diagnostic::refusal(
            diagnostic::CREDENTIAL_ADDRESS,
            format!(
                "The credential field {field} reaches {sink}. A value typed into a password, \
                 payment or one-time-code field must stay out of addresses because addresses \
                 are kept in history and sent in requests."
            ),
            "Send the credential in a request body or keep it out of the address. Give the credential field its own action and a slot of its own.",
        );
        finding.range = sink_range;
        if let Some(range) = source_range {
            finding = finding.related(range, "The credential field is declared here.");
        }
        findings.push(finding);
    }
    Ok(findings)
}

impl Sink {
    fn describe(
        self,
        plan: &exact_plan::Plan,
        map: &contract::SourceMap,
        app: &Path,
    ) -> (String, Option<Range>) {
        let declared = |name| provenance::declared(map, name, app).ok().flatten();
        match self {
            Self::Route { action, pc } => {
                let name = plan.str(plan.actions[action].name);
                (
                    format!("the router's address in action `{name}`"),
                    provenance::write(map, action, pc, app).or_else(|| declared(name)),
                )
            }
            Self::Command { action, pc, name } => (
                format!(
                    "the URL passed to `{}`",
                    match plan.str(name) {
                        OPEN_HERE => "openURL",
                        name => name,
                    }
                ),
                provenance::command(map, exact_plan::ActionsId(action as u32), pc, app),
            ),
            Self::Resource(id) => {
                let row = &plan.resources[id];
                let name = plan.str(row.name);
                let source = plan.str(row.source);
                (
                    format!("the request URL of resource `{name}` from `{source}`"),
                    declared(name),
                )
            }
            Self::Mutation {
                action,
                mutation,
                source,
            } => {
                let action = plan.str(plan.actions[action].name);
                let name = plan.str(plan.mutations[mutation].name);
                let sink = match plan.str(source) {
                    SHARE_SEND => format!("the URL passed to `share` in action `{action}`"),
                    source => format!(
                        "the request URL of mutation `{name}` from `{}` in action `{action}`",
                        source.trim_start_matches('@')
                    ),
                };
                (sink, declared(name).or_else(|| declared(action)))
            }
            Self::Property { site, property } => (
                format!("the node's URL property `{}`", property.name()),
                provenance::range(map, site, app).ok(),
            ),
        }
    }
}
