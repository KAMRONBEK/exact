//! Target-host plan-admission diagnostics with source ranges for native checks and builds.

use exact_core_plan::AdmissionSite;
use exact_diag::{ids, Applicability, Diagnostic, Fix, Range};
use exact_op::Outcome;
use exact_plan::Plan;
use exact_schema::StyleId;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(super) struct AdmissionContext<'a> {
    pub plan: &'a Plan,
    pub map: &'a contract::SourceMap,
    pub cwd: &'a Path,
    pub host: &'a str,
}

pub(super) type Sites = BTreeMap<String, BTreeSet<AdmissionSite>>;

pub(super) fn read_entry(root: &Path) -> std::io::Result<String> {
    let path = root.join("app.ts").canonicalize()?;
    if !path.starts_with(root) || !path.is_file() {
        return Err(std::io::Error::other(
            "keep app.ts inside the app directory",
        ));
    }
    std::fs::read_to_string(path)
}

/// Check grants before invoking the compiler so a refusal keeps its source
/// range even on a machine without the TypeScript tools.
pub(super) fn app_module(ctx: &AdmissionContext<'_>, verb: &str) -> Option<Diagnostic> {
    if !matches!(ctx.host, "ios" | "android" | "preview")
        || !exact_core_plan::has_app_sources(ctx.plan)
    {
        return None;
    }
    let root = ctx.map.compiled_app_root();
    let entry = root.join("app.ts");
    if !entry.is_file() {
        return None;
    }
    let file = rel_display(ctx.cwd, &entry.to_string_lossy());
    let source = match read_entry(root) {
        Ok(source) => source,
        Err(e) => return Some(Diagnostic::new(ids::CHECK_FINDING, format!("{file}: {e}"))),
    };
    if let Err(error) = exact_js_ts_build::check_app_grants(&source) {
        let range = Range::in_text(file, &source, error.range.start, error.range.end);
        return Some(
            Diagnostic::new(ids::CHECK_FINDING, error.message)
                .actual("contract-ts-grants")
                .range(range),
        );
    }
    // `check_standalone` already requires the compiler for a data actor.
    if ctx.host != "ios"
        || verb != "check"
        || ctx
            .map
            .admitted_manifest()
            .is_some_and(|(m, _)| !m.data_actor().is_empty())
    {
        return None;
    }
    if let Err(e) = exact_js_ts_build::Tools::resolve() {
        let message = format!(
            "Skipped compiling app.ts. The standalone iOS build requires the TypeScript tools. {e}"
        );
        return Some(Diagnostic::new(ids::CHECK_WARNING, message).actual(e.code()));
    }
    let message = exact_apple_tool::build::actor::check(ctx.plan, ctx.map).err()?;
    Some(Diagnostic::new(ids::CHECK_FINDING, message))
}

pub(super) fn check_source_fix(host: &str) -> Fix {
    Fix::command(
        "Check the source for this host",
        Applicability::None,
        ["exact", "check", host, "--json"],
    )
}

pub(super) fn source_finding(host: &str, message: String) -> Outcome {
    Outcome::refused(vec![
        Diagnostic::new(ids::CHECK_FINDING, message).fix(check_source_fix(host))
    ])
}

pub(super) const FIXED_REPAIR: &str = r#"`position="fixed"` is drawn on the web only. Pin the box with `position="absolute"` directly inside a viewport-sized root and put the scrolling content in a `scroll` beside it."#;

pub(super) const FORMAT_REPAIR: &str = "Remove `format` here and edit the Markdown source directly, or keep formatting commands in an entry for the web, iOS or macOS.";

/// Only expand the link refusal the presenter actually returned. An earlier
/// packaging error (for example an invalid app id) keeps its own diagnostic.
pub(super) fn linux_findings(
    ctx: &AdmissionContext<'_>,
    message: &str,
    findings: &mut Vec<Diagnostic>,
) -> bool {
    use exact_linux_api as linux;
    let plan = ctx.plan;
    let has_video = exact_core_link::plan_uses_video(plan);
    let mut video = linux::VIDEO_REFUSAL.to_owned();
    if message != video {
        let links = [
            linux::desktop_links(),
            linux::providers::links(plan),
            linux::account::links(plan),
            linux::delivery::live_links(),
        ];
        let Some((mut missing, sites)) = links.into_iter().find_map(|links| {
            let mut sites = Sites::new();
            let missing = links
                .admit_with_sites(plan, |id, key| {
                    sites.entry(key.to_owned()).or_default().insert(id);
                })
                .ok()?
                .missing;
            (!missing.is_empty() && linux::unsupported(plan, &missing) == message)
                .then_some((missing, sites))
        }) else {
            return false;
        };
        if has_video {
            // The player and its picture-in-picture controls have one repair.
            let controls = missing
                .extract_if(.., |key, _| picture_in_picture(key))
                .map(|(key, _)| key)
                .collect::<Vec<_>>();
            if !controls.is_empty() {
                video.push_str(&format!(" Remove {} with the player.", controls.join(", ")));
            }
        }
        push_admission_missing(
            ctx,
            &missing,
            &sites,
            |key, _, _| {
                binding_repair(key)
                    .is_none()
                    .then(|| format!("Remove `{key}` from the Linux entry."))
            },
            findings,
        );
        if !has_video {
            return true;
        }
    }
    let key = "node.video";
    findings.push(host_finding(
        video,
        Some(key.into()),
        Some("Omit the player and its controls from the Linux entry.".into()),
        refusal_ranges(ctx, Some(key), &BTreeSet::new()),
    ));
    true
}

fn picture_in_picture(key: &str) -> bool {
    matches!(
        key,
        "command.requestPictureInPicture"
            | "command.exitPictureInPicture"
            | "handlers.event.enterpictureinpicture"
            | "handlers.event.leavepictureinpicture"
            | "handlers.event.pictureinpictureerror"
    )
}

/// A target may supply a more specific repair for the same binding.
fn binding_repair(key: &str) -> Option<&'static str> {
    Some(match key {
        "select.options" => "For a changing list, put a button for each choice in a column.",
        "select.child" => "Return only option elements inside a select.",
        _ if picture_in_picture(key) => "Keep the video inline on this host. Remove the picture-in-picture commands and listeners.",
        "command.requestFullscreen" | "handlers.event.fullscreenchange" => "Remove this use from the native entry. Only the web can show an individual element full screen.",
        "command.exitFullscreen" => "Remove this call from this entry. Only the web and macOS support it.",
        "handlers.event.compositionend" => "Use submit on a single-line input.",
        "command.format" => FORMAT_REPAIR,
        "command.showModal.target" => "Give this id to a `dialog` for `showModal`. To open this popover, use a button with `popovertarget`.",
        "style.fit" => "Omit `text-fit`. `white-space=\"nowrap\" overflow=\"hidden\" text-overflow=\"ellipsis\"` cuts off a long line at its font size.",
        "value.style.fit" => exact_apple_tool::admit::TEXT_FIT_HINT,
        "style.writing_mode" => "Remove `writing-mode` for horizontal text or target web.",
        "layout.position.fixed" => FIXED_REPAIR,
        "style.field_sizing" => "Omit `field-sizing`. For a fixed-height textarea set `rows` to the desired line count.",
        "value.style.control_size" => exact_apple_tool::admit::CONTROL_SIZE_HINT,
        "style.control_size" => "Omit `-exact-control-size` to use the default size for this control.",
        "handlers.event.paste" => "Use `input` or `change` to read the updated field value, including pasted text.",
        "prop.decorations" => "Omit `decorations` to keep the plain editable text on this host.",
        "value.SwipeActions" => "Use explicit action buttons on this host. SwipeActions requires iOS or macOS.",
        "node.Audio" => "Omit audio from this entry. Use audio on the web, on Android or in a standalone iOS app. On Android, omit its event handlers and `currentTime`.",
        "prop.audiovisualBackgroundPlaybackPolicy" => "Remove audiovisualBackgroundPlaybackPolicy from this entry. Background video playback requires the web or a standalone iOS or Android app.",
        "prop.wakelock" => "Omit `wakelock`. This target cannot keep the screen awake on request.",
        "prop.orientationlock" => "Omit `orientationlock`. This target cannot change the orientation policy for a mounted view.",
        _ => return exact_core_plan::locale_repair(key).or_else(|| exact_core_plan::lists::repair_for(key)),
    })
}

/// Remove only the computed bindings for which UIKit gives a specific repair.
pub(super) fn prefer_style_refusals(
    plan: &Plan,
    missing: &mut BTreeMap<String, usize>,
    sites: &mut Sites,
    refusals: &mut Vec<exact_apple_tool::IosAdmissionRefusal>,
) {
    use exact_apple_tool::admit::collect_paint_refusals;
    use exact_core_link::{refused_filter, unlinked_uikit_paint, COMPUTED, FILTER_VALUE};
    use AdmissionSite::{Binding, NodeBinding};
    let mut covered = sites.get(FILTER_VALUE).cloned().unwrap_or_default();
    if missing.get(FILTER_VALUE) == Some(&covered.len()) {
        let gaps = covered.iter().map(|&site| (FILTER_VALUE, site));
        if collect_paint_refusals(plan, gaps, [], refusals) {
            missing.remove(FILTER_VALUE);
        }
    }
    // A rejected filter can stop link generation before it reports other open paints.
    if refused_filter(plan, |key| sites.get(key)) {
        let other = unlinked_uikit_paint(plan, missing);
        collect_paint_refusals(plan, other, sites.values().flatten().copied(), refusals);
    }
    let (Some(count), Some(ids)) = (missing.get_mut(COMPUTED), sites.get_mut(COMPUTED)) else {
        return;
    };
    let styles = refusals
        .iter()
        .filter(|r| r.key.as_deref().and_then(host_style).is_some())
        .flat_map(exact_apple_tool::IosAdmissionRefusal::sites);
    covered.extend(styles);
    let before = ids.len();
    let mut shared = BTreeSet::new();
    for &site in &covered {
        let NodeBinding(_, id) = site else { continue };
        if ids.remove(&Binding(id)) {
            shared.insert(Binding(id));
        }
    }
    for (owner, id) in contract::binding_declarations(plan, shared) {
        ids.insert(owner.map_or(Binding(id), |n| NodeBinding(n, id)));
    }
    ids.retain(|site| !covered.contains(site));
    *count = count.saturating_sub(before) + ids.len();
    if *count == 0 {
        missing.remove(COMPUTED);
    }
}

fn ios_module_refusal(
    plan: &Plan,
    ids: &BTreeSet<AdmissionSite>,
    ranges: Vec<Range>,
) -> Diagnostic {
    let mut calls = BTreeSet::new();
    for row in &plan.modules {
        let source = plan.sources[row.source.0 as usize].name;
        if ids.contains(&AdmissionSite::ModuleSource(source)) {
            let (name, package) = (plan.str(row.declared), plan.str(row.package));
            calls.insert(format!("`{name}` from `{package}`"));
        }
    }
    let calls = calls.into_iter().collect::<Vec<_>>().join(", ");
    let repair = "Create an app-owned module with `exact module new <slug>`. Implement the operation in `modules/<slug>/ios/` and import it from `local/<slug>`.";
    let message = format!(
        "The iOS host has no linked provider for {calls}. Grants cannot add a provider. {repair}"
    );
    host_finding(
        message,
        Some("modules.send".into()),
        Some(repair.into()),
        ranges,
    )
    .fix(super::help::step(
        "module",
        "Show how to create an app-owned module",
    ))
}

fn module_consequence(
    plan: &Plan,
    key: &str,
    sites: &Sites,
    refused: &BTreeSet<AdmissionSite>,
) -> bool {
    let missing = |name| refused.contains(&AdmissionSite::ModuleSource(name));
    // A completion can also belong to a resource. Keep mixed findings independent.
    if matches!(key, "send.modules" | "completion.modules") {
        return sites.get(key).is_some_and(|uses| {
            uses.iter()
                .all(|site| matches!(site, AdmissionSite::Send(name) if missing(*name)))
        });
    }
    key.strip_prefix("command.")
        .and_then(|name| plan.module_named(name))
        .is_some_and(|row| missing(plan.sources[row.source.0 as usize].name))
}

fn occurrences(n: usize) -> String {
    let plural = if n == 1 { "" } else { "s" };
    format!("{n} occurrence{plural}")
}

fn push_percentage_repair(
    ctx: &AdmissionContext<'_>,
    key: &str,
    repair: contract::percentages::Repair,
    findings: &mut Vec<Diagnostic>,
) {
    let (hint, mut ranges) = repair.advice();
    for r in &mut ranges {
        let file = ctx.map.compiled_app_root().join(&r.file);
        r.file = rel_display(ctx.cwd, &file.to_string_lossy());
    }
    let host = ctx.host;
    let uses = occurrences(ranges.len().max(1));
    let message = format!("The percentage is too precise for `{host}` ({uses}). {hint}");
    let mut finding = host_finding(message, Some(key.to_owned()), Some(hint), ranges);
    // Literal shorthands have a separate capability key for each side.
    if let Some(root) = findings.iter_mut().find(|d| {
        d.range.is_some()
            && d.range == finding.range
            && d.related
                .iter()
                .map(|r| &r.range)
                .eq(finding.related.iter().map(|r| &r.range))
            && d.expected == finding.expected
    }) {
        finding.message = format!("The same declaration also sets `{key}`.");
        finding.expected = None;
        root.consequences.push(finding);
    } else {
        findings.push(finding);
    }
}

/// Keep repeated uses together, but never suggest a blur for a sibling style.
fn push_mixed_filter_repairs(
    ctx: &AdmissionContext<'_>,
    sites: &BTreeSet<AdmissionSite>,
    findings: &mut Vec<Diagnostic>,
) -> bool {
    use exact_core_link::{paint_refusal, COMPUTED};
    use exact_core_plan::BindingKey;
    let mut groups = BTreeMap::<_, BTreeSet<_>>::new();
    for &site in sites {
        let Some(style) = site.binding(ctx.plan).and_then(|b| b.style_id()) else {
            return false;
        };
        groups.entry(style).or_default().insert(site);
    }
    if groups.len() < 2 || !groups.contains_key(&StyleId::Filter) {
        return false;
    }
    for group in groups.into_values() {
        let gaps: Vec<_> = group.iter().map(|&site| (COMPUTED, site)).collect();
        let (message, repair) = paint_refusal(ctx.plan, &gaps);
        findings.push(host_finding(
            message,
            Some(COMPUTED.into()),
            Some(repair.into()),
            mapped_ranges(ctx, &group),
        ));
    }
    true
}

/// Emit ranged per-construct diagnostics for a `core-plan` admission refusal.
pub(super) fn push_admission_missing(
    ctx: &AdmissionContext<'_>,
    missing: &BTreeMap<String, usize>,
    admission_sites: &Sites,
    guidance_for: impl Fn(&str, usize, Option<&BTreeSet<AdmissionSite>>) -> Option<String>,
    findings: &mut Vec<Diagnostic>,
) {
    let sources: BTreeMap<&Path, &str> = ctx.map.compiled_sources().collect();
    let mut module = admission_sites
        .get("modules.send")
        .filter(|_| ctx.host == "ios" && missing.contains_key("modules.send"))
        .map(|ids| {
            let ranges = mapped_ranges(ctx, ids);
            (ids, ios_module_refusal(ctx.plan, ids, ranges))
        });
    for (key, &total) in missing {
        let mut count = total;
        if key == "modules.send" && module.is_some() {
            continue;
        }
        let host = ctx.host;
        let mut sites = admission_sites.get(key);
        let remaining;
        if let Some(ids) = sites.filter(|_| contract::percentages::applies(key)) {
            if let Some(repair) = contract::percentages::repair(ctx.plan, ctx.map, ids) {
                count -= repair.covered.len();
                remaining = ids - &repair.covered;
                push_percentage_repair(ctx, key, repair, findings);
                if count == 0 {
                    continue;
                }
                sites = Some(&remaining);
            }
        }
        if host == "ios"
            && key == exact_core_link::COMPUTED
            && count > 1
            && sites.is_some_and(|ids| {
                ids.len() == count && push_mixed_filter_repairs(ctx, ids, findings)
            })
        {
            continue;
        }
        if host == "preview" && key == "node.SvgFe" {
            let mut filters = BTreeMap::<_, BTreeSet<_>>::new();
            for (i, node) in ctx.plan.nodes.iter().enumerate() {
                if node.node_type == exact_schema::NodeType::SvgFe as u8 {
                    if let Some(tag) =
                        exact_core_plan::literal_text(ctx.plan, &node, exact_schema::PropId::Fe)
                    {
                        filters
                            .entry(tag)
                            .or_default()
                            .insert(AdmissionSite::Node(exact_plan::NodesId(i as u32)));
                    }
                }
            }
            if filters.values().map(BTreeSet::len).sum::<usize>() == count {
                for (tag, ids) in filters {
                    let hint = "Remove the inline filter and its references or target web.";
                    findings.push(host_finding(
                        format!("The preview cannot draw SVG `{tag}`. {hint}"),
                        Some(format!("node.{tag}")),
                        Some(hint.into()),
                        mapped_ranges(ctx, &ids),
                    ));
                }
                continue;
            }
        }
        if key == "regions.container" {
            push_regions(ctx, &sources, sites, findings);
            continue;
        }
        let ranges = match sites {
            Some(ids) => mapped_ranges(ctx, ids),
            None => ranges_for_key(ctx, &sources, key),
        };
        let uses = occurrences(count);
        let (msg, hint) = if let Some(repair) =
            exact_core_plan::native_tables::video_repair(key, host)
        {
            let message =
                format!("The `{host}` player cannot apply this setting ({uses}). {repair}");
            (message, Some(repair))
        } else if host == "ios" && key == "value.style.user_select" && sites.is_some_and(|ids| ids.iter().any(|site| {
            matches!(site, AdmissionSite::NodeBinding(id, _) if exact_core_plan::paragraph_context_menu(ctx.plan, &ctx.plan.node(*id)))
        })) {
            let hint = "Keep `user-select=\"text\"` and put the action on a separate button on iOS. macOS and the web support both on the same paragraph.";
            (format!("On iOS, a context menu (`contextmenu` or `contextPopover`) and `user-select=\"text\"` need the same long press to open the context menu and the edit menu. {hint}"), Some(hint.into()))
        } else if host == "ios" && key == "handlers.event.paste" {
            let repair = format!("{} For attachments from Files, use a separate image picker (`input type=\"file\" accept=\"image/*\" change=picked`).", binding_repair(key).unwrap_or_default());
            let message = format!("iOS does not support `paste=` handlers ({uses}). {repair}");
            (message, Some(repair))
        } else {
            let hint = guidance_for(key, count, sites).or_else(|| binding_repair(key).map(String::from));
            let mut msg = format!("{host} host does not admit `{key}` ({uses})");
            if let Some(h) = &hint {
                msg.push_str("; fix: ");
                msg.push_str(h);
            }
            (msg, hint)
        };
        let finding = host_finding(msg, Some(key.clone()), hint, ranges);
        if let Some((ids, root)) = &mut module {
            if module_consequence(ctx.plan, key, admission_sites, ids) {
                root.consequences.push(finding);
                continue;
            }
        }
        findings.push(finding);
    }
    if let Some((_, root)) = module {
        findings.push(root);
    }
}

pub(super) fn host_finding(
    message: String,
    key: Option<String>,
    hint: Option<String>,
    mut ranges: Vec<Range>,
) -> Diagnostic {
    let mut diag = Diagnostic::new(ids::CHECK_FINDING, message);
    diag.actual = key;
    diag.expected = hint;
    // Compare the displayed paths so a Windows prefix cannot change the primary site.
    ranges.sort_unstable_by(|x, y| (&x.file, x.start, x.end).cmp(&(&y.file, y.start, y.end)));
    let mut ranges = ranges.into_iter();
    if let Some(range) = ranges.next() {
        diag = diag.range(range);
        for range in ranges {
            let key = diag.actual.as_deref().unwrap_or("this construct");
            let note = format!("Another authored use of `{key}`.");
            diag = diag.related(range, note);
        }
    }
    diag
}

pub(super) fn refusal_ranges(
    ctx: &AdmissionContext<'_>,
    key: Option<&str>,
    sites: &BTreeSet<AdmissionSite>,
) -> Vec<Range> {
    if sites.is_empty() {
        return key
            .map(|key| ranges_for_key(ctx, &ctx.map.compiled_sources().collect(), key))
            .unwrap_or_default();
    }
    mapped_ranges(ctx, sites)
}

fn host_style(key: &str) -> Option<(usize, &str)> {
    let (index, name) = key.strip_prefix("host.ios.node.")?.split_once(".style.")?;
    Some((index.parse().ok()?, name))
}

/// UIKit and the engine can reject the same authored style independently.
pub(super) fn reported_host_style(
    previous: &[Diagnostic],
    key: Option<&str>,
    ranges: &[Range],
) -> bool {
    let Some((_, name)) = key.and_then(host_style) else {
        return false;
    };
    let [range] = ranges else { return false };
    previous.iter().any(|diag| {
        let key = diag.actual.as_deref().unwrap_or("");
        key.strip_prefix("value.")
            .unwrap_or(key)
            .strip_prefix("style.")
            == Some(name)
            && (diag.range.as_ref() == Some(range)
                || diag.related.iter().any(|loc| &loc.range == range))
    })
}

fn push_regions(
    ctx: &AdmissionContext<'_>,
    sources: &BTreeMap<&Path, &str>,
    sites: Option<&BTreeSet<AdmissionSite>>,
    findings: &mut Vec<Diagnostic>,
) {
    let key = "regions.container";
    let move_region = "Move the conditional or loop to a container such as a `column`.";
    let mut report = |ranges: Vec<Range>, hint: &str| {
        let uses = occurrences(ranges.len().max(1));
        findings.push(host_finding(
            format!("{} host does not admit `{key}` ({uses}). {hint}", ctx.host),
            Some(key.into()),
            Some(hint.into()),
            ranges,
        ));
    };
    let Some(ids) = sites else {
        let ranges = ranges_for_key(ctx, sources, key);
        let hint = if (exact_core_plan::REGIONS.interval)(ctx.plan).is_none() && !ranges.is_empty()
        {
            "Wrap the root `svg` in a `column`. The conditional selects whole drawings and needs a stable parent."
        } else {
            move_region
        };
        return report(ranges, hint);
    };
    // Admission marks a leaf that received a region, or the offending run inside a paragraph.
    let parents: BTreeSet<_> = exact_core_plan::mount_parents(ctx.plan)
        .map(AdmissionSite::Node)
        .filter(|id| ids.contains(id))
        .collect();
    if !parents.is_empty() {
        let mut ranges = region_ranges(ctx, sources, |id| {
            parents.contains(&AdmissionSite::Node(id))
        });
        if ranges.is_empty() {
            ranges = mapped_ranges(ctx, &parents);
        }
        report(ranges, move_region);
    }
    let runs = ids - &parents;
    if !runs.is_empty() {
        report(mapped_ranges(ctx, &runs), "Keep only text runs inside the paragraph. Move other elements to a surrounding `column`.");
    }
}

fn region_ranges(
    ctx: &AdmissionContext<'_>,
    sources: &BTreeMap<&Path, &str>,
    rejected: impl Fn(exact_plan::NodesId) -> bool,
) -> Vec<Range> {
    ctx.plan
        .regions
        .iter()
        .enumerate()
        .filter(|(_, r)| r.parent.is_some_and(&rejected))
        .filter_map(|(i, _)| ctx.map.region(i))
        .filter_map(|(file, (start, _))| span_to_range(ctx.cwd, sources, file, start))
        .collect()
}

fn ranges_for_key(
    ctx: &AdmissionContext<'_>,
    sources: &BTreeMap<&Path, &str>,
    key: &str,
) -> Vec<Range> {
    let to_range = |(file, span)| span_to_range(ctx.cwd, sources, file, span);
    if let Some(mut range) = exact_macos::admit::declaration_range(ctx.map, key) {
        range.file = rel_display(ctx.cwd, &range.file);
        return vec![range];
    }
    if key == "regions.container" {
        if let Some(span) = (exact_core_plan::REGIONS.interval)(ctx.plan) {
            let leaves = region_ranges(ctx, sources, |id| {
                exact_schema::NodeType::from_wire(ctx.plan.node(id).node_type)
                    .is_some_and(|kind| !kind.can_hold_children())
            });
            if !leaves.is_empty() {
                return leaves;
            }
            return region_ranges(ctx, sources, |id| id == span.parent);
        }
    }
    if key == "table.tools" {
        return ctx.map.tool_names().filter_map(to_range).collect();
    }
    if matches!(key, "stdlib.t" | "table.texts") {
        return ctx.map.translation_calls().filter_map(to_range).collect();
    }
    if matches!(key, "header.locale" | "header.format" | "table.locales") {
        let directory = ctx.map.compiled_app_root().join("strings");
        return ctx
            .plan
            .locales
            .iter()
            .map(|table| {
                // The catalog filename declares the locale, including for a data-only catalog.
                let path = directory.join(format!("{}.json", ctx.plan.str(table.name)));
                let file = rel_display(ctx.cwd, &path.to_string_lossy());
                Range::in_text(&file, "", 0, 0)
            })
            .collect();
    }
    if let Some((index, name)) = host_style(key) {
        return ctx
            .map
            .named_binding_source(index, name)
            .and_then(to_range)
            .into_iter()
            .collect();
    }
    relative_ranges(ctx, ctx.map.admission_key_ranges(ctx.plan, ctx.host, key))
}

fn mapped_ranges(ctx: &AdmissionContext<'_>, ids: &BTreeSet<AdmissionSite>) -> Vec<Range> {
    relative_ranges(ctx, ctx.map.admission_ranges(ctx.plan, ids))
}

fn relative_ranges(ctx: &AdmissionContext<'_>, mut ranges: Vec<Range>) -> Vec<Range> {
    for range in &mut ranges {
        range.file = rel_display(ctx.cwd, &range.file);
    }
    ranges
}

pub(super) fn rel_display(cwd: &Path, file: &str) -> String {
    let relative = |path: &Path, dir: &Path| {
        let rel = path.strip_prefix(dir).ok()?;
        Some(
            rel.to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/"),
        )
    };
    let path = Path::new(file);
    relative(path, cwd)
        .or_else(|| relative(&path.canonicalize().ok()?, &cwd.canonicalize().ok()?))
        .unwrap_or_else(|| file.to_string())
}

fn span_to_range(
    cwd: &Path,
    sources: &BTreeMap<&Path, &str>,
    file: &Path,
    span: contract_syntax::Span,
) -> Option<Range> {
    let text = sources.get(file).copied()?;
    let (start, end) = contract::edits::span_byte_range(text, span)?;
    let display = rel_display(cwd, &file.to_string_lossy());
    Some(Range::in_text(&display, text, start, end))
}

#[test]
fn select_repairs_distinguish_host_support_from_invalid_children() {
    assert!(binding_repair("select.options")
        .unwrap()
        .contains("button for each choice"));
    assert!(binding_repair("select.child")
        .unwrap()
        .contains("only option"));
}
