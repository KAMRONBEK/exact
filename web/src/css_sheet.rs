//! Build-time CSS normalization, shorthand collapsing, JS style literal folding,
//! and publication-wide static CSS class deduplication.
use crate::events::Template;
use crate::{plan::Plan, projection::styles, viewport_pointer};
use exact_kernel_style::StyleId;
use exact_plan::{BindingKind, NodesId};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

pub(crate) fn fixed_ancestors<'a>(plan: &'a Plan) -> &'a BTreeSet<NodesId> {
    plan.facts.view.fixed_ancestors.get_or_init(|| {
        plan.ancestors_of(plan.view_nodes().filter_map(|(_, node)| {
            plan.count_shared_visits(1);
            crate::plan::bindings(plan, &node)
                .any(|b| exact_core_plan::fixed_position(plan, &b))
                .then_some((node.parent, node.arm))
        }))
    })
}

pub(crate) fn fixed_context(plan: &Plan, site: NodesId) -> &'static str {
    if fixed_ancestors(plan).contains(&site)
        && exact_core_plan::fixed_boundary(plan, &plan.node(site))
    {
        "will-change:transform;"
    } else {
        ""
    }
}

/// Whether a pane around a fixed box is presented on some visits only. Those visits
/// carry an attribute, so a rule marks the pane there and leaves the others alone.
pub(crate) fn fixed_in_presented(plan: &Plan) -> bool {
    let property = exact_kernel_style::PropId::NavigationPresentation;
    fixed_ancestors(plan).iter().any(|id| {
        let site = id.0 as usize;
        crate::routes::split::owns_modal_presentation(plan, site)
            && crate::projection::props::literal(plan, site, property).is_none()
    })
}

/// Format a CSS numeric value without `f32 -> f64` widening noise or `-0`.
pub(crate) fn fmt_css_num(n: impl Into<f64>) -> String {
    let n = n.into();
    if n == 0.0 {
        return "0".into();
    }
    let f = n as f32;
    if f64::from(f) == n {
        format!("{f}")
    } else {
        format!("{n}")
    }
}

fn css_literal(part: &str) -> Option<Cow<'_, str>> {
    let part = part.trim_matches([' ', '\t', '\r', '\n']);
    let inner = part.strip_prefix('"')?.strip_suffix('"')?;
    if inner.bytes().any(|b| b < 0x20 || matches!(b, b'\\' | b'"')) {
        return serde_json::from_str(part).ok().map(Cow::Owned);
    }
    Some(Cow::Borrowed(inner))
}

fn literal_css(parts: &[String]) -> Option<String> {
    parts.iter().map(|part| css_literal(part)).collect()
}

/// Quote adjacent literals together, including an explicit empty string.
fn style_expression(parts: Vec<String>, mut pending: Option<String>) -> String {
    let mut terms = Vec::new();
    for part in parts {
        if let Some(lit) = css_literal(&part) {
            pending.get_or_insert_default().push_str(&lit);
        } else {
            if let Some(css) = pending.take() {
                terms.push(crate::resource::quote(&css));
            }
            terms.push(part);
        }
    }
    if let Some(css) = pending {
        terms.push(crate::resource::quote(&css));
    }
    terms.join("+")
}

/// A split template can remount a row in a document without the original page's class rule.
pub(crate) fn can_share_class(plan: &Plan, site: NodesId, census: &crate::census::Census) -> bool {
    census.css_sheet.enabled
        && !crate::output::holds_size(plan, site)
        && census.inline_ground != Some(site)
        && !crate::mode::boundary(plan, site)
        && !(census.split_regions && plan.node(site).arm.is_some())
}

#[derive(PartialEq)]
pub(crate) enum Hoist {
    None,
    Site,
    Prefix,
}

/// The animation shorthand resets both longhands. Keep them in the ordered
/// suffix when the shorthand can change or development keeps source order.
pub(crate) fn follows_animation(plan: &Plan, site: usize, style: StyleId) -> bool {
    matches!(style, StyleId::AnimationTimeline | StyleId::AnimationRange)
        && crate::mode::style(plan, &plan.node(NodesId(site as u32)), StyleId::Animation)
            .is_some_and(|b| {
                plan.facts.development || !exact_plan::bytecode::is_literal(plan, plan.code(b.expr))
            })
}

/// Compute the same class boundary for initial HTML and live templates.
/// Even omitted rows can prevent a shorthand from absorbing a live edge.
pub(crate) fn class_split(
    plan: &Plan,
    site: usize,
    tag: &str,
    pointer: &viewport_pointer::Sheet,
) -> (BTreeSet<StyleId>, Hoist) {
    let mut excluded = BTreeSet::new();
    let mut hoist = Hoist::Site;
    let node = plan.node(NodesId(site as u32));
    for id in node.bindings.iter() {
        let b = plan.binding(id);
        if b.kind != BindingKind::Style || crate::mode::pin(&b) {
            continue;
        }
        let Some(style) = StyleId::from_bit(b.id.into()) else {
            continue;
        };
        if pointer.binding(id.0) {
            excluded.insert(style);
            continue;
        }
        if exact_plan::bytecode::is_literal(plan, plan.code(b.expr))
            && !follows_animation(plan, site, style)
            && !crate::svg_refs::follows_row(plan, site, &b)
        {
            continue;
        }
        excluded.insert(style);
        if !crate::projection::nodes::keep_style(tag, b.id, b.written) {
            continue;
        }
        if !b.written && crate::resource::link_color(plan, &b, tag) {
            hoist = Hoist::None;
        } else if hoist == Hoist::Site {
            hoist = Hoist::Prefix;
        }
    }
    (excluded, hoist)
}

fn split_declarations(css: &str) -> Vec<(&str, &str)> {
    let mut depth = 0u32;
    let mut quote = None;
    let mut escaped = false;
    css.split(|ch| {
        if let Some(end) = quote {
            if !escaped && ch == end {
                quote = None;
            }
            escaped = !escaped && ch == '\\';
        } else {
            match ch {
                '\'' | '"' => quote = Some(ch),
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                ';' => return depth == 0,
                _ => {}
            }
        }
        false
    })
    .filter_map(|decl| decl.split_once(':'))
    .map(|(key, value)| (key.trim(), value.trim()))
    .collect()
}

fn four_edge_short(t: &str, r: &str, b: &str, l: &str) -> String {
    if t == r && r == b && b == l {
        t.into()
    } else if t == b && r == l {
        format!("{t} {r}")
    } else if r == l {
        format!("{t} {r} {b}")
    } else {
        format!("{t} {r} {b} {l}")
    }
}

fn prop_order(prop: &str) -> usize {
    styles::STYLES
        .iter()
        .position(|(_, css_name, _)| *css_name == prop)
        .unwrap_or(usize::MAX)
}

/// Normalize static CSS declarations: keep `prefix` (RESET / default_css) verbatim
/// in front, collapse complete static 4-edge shorthands and equal `row-gap`+`column-gap`
/// in `body` (skipping any `excluded` dynamic/pointer-owned properties), and order
/// authored declarations canonically by `StyleId` bit order so SSR HTML and live JS
/// always emit byte-identical CSS strings.
pub(crate) fn normalize_css(prefix: &str, body: &str, excluded: &BTreeSet<StyleId>) -> String {
    if body.is_empty() {
        return prefix.into();
    }
    use contract_lower::{style_names::STYLE_NAMES, tags::AttrTarget};
    use exact_kernel_style::StyleId::*;
    use std::borrow::Cow;

    // Each shorthand takes the position of its first longhand in Contract's expansion.
    const GROUPS: [(&str, [StyleId; 4], [&str; 4]); 6] = {
        let mut groups = [("", [Width; 4], [""; 4]); 6];
        let mut names = STYLE_NAMES;
        let mut n = 0;
        while let [(name, _, target), rest @ ..] = names {
            names = rest;
            if !matches!(
                name.as_bytes(),
                b"padding"
                    | b"margin"
                    | b"border-radius"
                    | b"border-width"
                    | b"border-style"
                    | b"border-color"
            ) {
                continue;
            }
            let AttrTarget::Styles([a, b, c, d]) = target else {
                panic!("expected four edge styles")
            };
            let ids = [*a, *b, *c, *d];
            let mut keys = [""; 4];
            let mut edge = 0;
            while edge < 4 {
                keys[edge] = styles::css_name(ids[edge]);
                edge += 1;
            }
            groups[n] = (name, ids, keys);
            n += 1;
        }
        assert!(n == groups.len());
        groups
    };

    fn last<'a>(decls: &[(&str, &'a str)], key: &str) -> Option<&'a str> {
        decls.iter().rev().find(|(k, _)| *k == key).map(|&(_, v)| v)
    }

    let mut decls = split_declarations(body);
    let mut collapsed: Vec<(usize, &str, Cow<'_, str>)> = Vec::with_capacity(decls.len());
    // The last declaration wins for a collapsed longhand. Keep duplicates in
    // source order when a group stays expanded.
    for (name, ids, keys) in GROUPS {
        if decls.len() < 4 {
            break;
        }
        if ids.iter().any(|id| excluded.contains(id)) {
            continue;
        }
        let [top, right, bottom, left] = keys;
        let Some(t) = last(&decls, top) else {
            continue;
        };
        let [Some(r), Some(b), Some(l)] = [right, bottom, left].map(|key| last(&decls, key)) else {
            continue;
        };
        // A CSS-wide keyword must be the shorthand's only value.
        let edges = [t, r, b, l];
        if edges != [t; 4] && edges.iter().any(|v| styles::CSS_WIDE_KEYWORDS.contains(v)) {
            continue;
        }
        if name == "border-radius" && edges.iter().any(|v| v.contains('/')) {
            continue;
        }
        decls.retain(|(k, _)| !keys.contains(k));
        collapsed.push((prop_order(top), name, four_edge_short(t, r, b, l).into()));
    }
    if !excluded.contains(&RowGap) && !excluded.contains(&ColumnGap) {
        let keys = ["row-gap", "column-gap"];
        if let [Some(row), Some(column)] = keys.map(|key| last(&decls, key)) {
            if row == column {
                decls.retain(|(k, _)| !keys.contains(k));
                collapsed.push((prop_order(keys[0]), "gap", row.into()));
            }
        }
    }
    for (k, v) in decls {
        collapsed.push((prop_order(k), k, v.into()));
    }
    collapsed.sort_by_key(|(ord, _, _)| *ord);

    let mut out = String::with_capacity(prefix.len() + body.len());
    out.push_str(prefix);
    for (_, k, v) in collapsed {
        out.push_str(k);
        out.push(':');
        out.push_str(&v);
        out.push(';');
    }
    out
}

fn base36_class(n: usize) -> String {
    let mut name = if n < 36 {
        String::from("e")
    } else {
        base36_class(n / 36)
    };
    name.push(char::from_digit((n % 36) as u32, 36).unwrap());
    name
}

struct Entry {
    css: Arc<str>,
    uses: usize,
    docs: BTreeSet<usize>,
    class_name: Option<String>,
    live_range: bool,
}

/// The name and the declarations of a shared class.
pub(crate) type Class = (String, Arc<str>);

/// Publication-wide static CSS class table.
#[derive(Default)]
pub(crate) struct Sheet {
    pub(crate) enabled: bool,
    pub(crate) inline_direction: bool,
    mark: String,
    slot: String,
    finalized: bool,
    named: bool,
    current_doc: usize,
    index: BTreeMap<Arc<str>, usize>,
    entries: Vec<Entry>,
    /// Token ids from sheets projected on other threads (`merge`).
    workers: Arc<AtomicUsize>,
    base: u128,
    aliases: BTreeMap<u128, usize>,
}

/// Pages can choose different classes for the same script. Only the classes
/// the script itself uses distinguish its resolved copies.
#[derive(Default)]
struct ScriptStyles {
    counts: BTreeMap<usize, usize>,
    live: BTreeSet<usize>,
    variants: BTreeMap<BTreeSet<usize>, Arc<String>>,
}

impl Sheet {
    // HTML escapes the ampersand and JSON escapes the control, including
    // in values such as snapshot replies that never enter the plan.
    const MARKS: &str = "\x1d\x1e\x1f\x1c\x01\x02\x03\x04";

    pub(crate) fn init_for_build(
        &mut self,
        plan: &Plan,
        options: &crate::Build,
        embed: bool,
        edit_only: bool,
        has_paint: bool,
    ) {
        let eligible = !options.development
            && options.fragment.is_none()
            && !embed
            && !crate::expr::dataset::has_custom_properties(plan)
            && !crate::grouped::selected(plan)
            && !crate::routes::split::selected(plan)
            && !edit_only
            && !has_paint;
        *self = Self::default();
        if !eligible {
            return;
        }
        if let Some(mark) = Self::MARKS
            .chars()
            .find(|&c| !plan.strings.iter().any(|s| s.contains(c)))
        {
            self.enabled = true;
            self.mark = format!("&{mark}");
            self.slot = format!("{}S{}", self.mark, self.mark);
        }
    }

    pub(crate) fn apply_doc(
        &mut self,
        layout_css: &mut String,
        covered: bool,
        has_drag_style: bool,
        has_sites: bool,
        has_paint: bool,
    ) {
        if covered || has_drag_style || has_sites || has_paint {
            self.enabled = false;
        }
        if self.enabled {
            layout_css.push_str(&self.slot);
        }
    }

    pub(crate) fn classes(&self) -> impl Iterator<Item = Class> + '_ {
        self.entries
            .iter()
            .filter_map(|e| Some((e.class_name.clone()?, e.css.clone())))
    }

    /// The classes that a published document declares.
    pub(crate) fn classes_in(&self, head: &str) -> Vec<Class> {
        self.classes()
            .filter(|(name, _)| head.contains(&format!(".{name}{{")))
            .collect()
    }

    /// A finished table, for markup that joins a published document.
    pub(crate) fn of(classes: &[Class]) -> Self {
        let mut sheet = Self {
            enabled: !classes.is_empty(),
            finalized: true,
            named: true,
            ..Self::default()
        };
        for (name, css) in classes {
            let id = sheet.record(css, 0, []);
            sheet.entries[id].class_name = Some(name.clone());
        }
        sheet
    }

    pub(crate) fn next_doc(&mut self) {
        self.current_doc += 1;
    }

    /// A publication shares one counter across all levels of projection.
    /// Leave a full word for the entry index, even on a 32-bit builder.
    pub(crate) fn for_thread(&self) -> Self {
        let worker = self.workers.fetch_add(1, Ordering::Relaxed) + 1;
        Self {
            enabled: self.enabled,
            mark: self.mark.clone(),
            slot: self.slot.clone(),
            workers: self.workers.clone(),
            base: (worker as u128) << usize::BITS,
            ..Self::default()
        }
    }

    /// Adds the entries of a sheet projected on another thread, whose documents
    /// follow `doc_offset` documents, so its tokens resolve without rewriting.
    pub(crate) fn merge(&mut self, other: Self, doc_offset: usize) {
        self.inline_direction |= other.inline_direction;
        self.enabled &= other.enabled;
        for (local, entry) in other.entries.into_iter().enumerate() {
            let docs = entry.docs.into_iter().map(|doc| doc_offset + doc);
            let id = self.record(&entry.css, entry.uses, docs);
            self.entries[id].live_range |= entry.live_range;
            self.aliases.insert(other.base + local as u128, id);
        }
        for (token, local_id) in other.aliases {
            let id = self.aliases[&(other.base + local_id as u128)];
            self.aliases.insert(token, id);
        }
        self.current_doc = self.current_doc.max(doc_offset + other.current_doc);
    }

    fn entry_id(&self, token: u128) -> usize {
        usize::try_from(token).unwrap_or_else(|_| self.aliases[&token])
    }

    fn intern(&mut self, css: &str) -> Option<u128> {
        if !self.enabled
            || css.is_empty()
            || css.contains("revert-layer")
            || css.contains(&self.mark)
        {
            return None;
        }
        let id = self.record(css, 1, [self.current_doc]);
        Some(self.base + id as u128)
    }

    fn record(&mut self, css: &str, uses: usize, docs: impl IntoIterator<Item = usize>) -> usize {
        if let Some(&id) = self.index.get(css) {
            self.entries[id].uses += uses;
            self.entries[id].docs.extend(docs);
            return id;
        }
        let id = self.entries.len();
        let css = Arc::<str>::from(css);
        self.index.insert(css.clone(), id);
        self.entries.push(Entry {
            css,
            uses,
            docs: docs.into_iter().collect(),
            class_name: None,
            live_range: false,
        });
        id
    }

    pub(crate) fn html_attr(&mut self, css: &str) -> String {
        self.attr(b'H', css, None)
    }

    pub(crate) fn html_prefix_attr(&mut self, css: &str) -> String {
        self.attr(b'P', css, None)
    }

    fn attr(&mut self, kind: u8, css: &str, used: Option<&mut BTreeSet<usize>>) -> String {
        if kind == b'H' && css.is_empty() {
            return String::new();
        }
        let mut out = String::new();
        let name = if self.finalized {
            self.index.get(css).and_then(|&id| {
                let name = self.entries[id].class_name.as_deref()?;
                if let Some(used) = used {
                    used.insert(id);
                }
                Some(name)
            })
        } else if let Some(id) = self.intern(css) {
            return format!("{}{}{id}{}", self.mark, char::from(kind), self.mark);
        } else {
            None
        };
        Self::write_attr(&mut out, kind, css, name);
        out
    }

    // Finalized templates and placeholders resolved in a document use the same spelling.
    fn write_attr(out: &mut String, kind: u8, css: &str, name: Option<&str>) {
        match (kind, name) {
            (b'H' | b'P', Some(name)) => {
                out.push_str(" class=\"");
                out.push_str(name);
                out.push('"');
                out.push_if(kind == b'P', " style=\"");
            }
            (b'H' | b'P', None) => {
                out.push_str(" style=\"");
                out.push_str(&styles::html_css(css, styles::HtmlCss::Attribute));
                if kind == b'H' {
                    out.push('"');
                }
            }
            (_, Some(name)) => {
                out.push_str("class:'");
                out.push_str(name);
                out.push('\'');
                out.push_if(kind == b'Q', ",style:");
            }
            (_, None) => {
                out.push_str("style:");
                out.push_str(&crate::resource::quote(css));
                if kind == b'Q' {
                    out.push('+');
                }
            }
        }
    }

    pub(crate) fn emit_js_style_attrs(
        plan: &Plan,
        id: usize,
        tag: &str,
        census: &mut crate::census::Census,
        mut styles: Vec<String>,
        style_prefix_len: usize,
        live_styles: Vec<String>,
        attrs: &mut Vec<String>,
    ) {
        let literals = || {
            let (prefix, body) = styles.split_at(style_prefix_len);
            Some((literal_css(prefix)?, literal_css(body)?))
        };
        let mut attribute = "style:".to_owned();
        let mut pending = None;
        if let Some((prefix, body)) = (!census.development).then(literals).flatten() {
            let (excluded, hoist) = class_split(plan, id, tag, &census.pointer);
            let normalized = normalize_css(&prefix, &body, &excluded);
            styles.clear();
            if !normalized.is_empty() {
                // A plain row can precede the first property or replace a row that had one.
                if census.sdui_document && crate::expr::dataset::has_custom_properties(plan) {
                    attrs.push(format!(
                        "[$staticLength]:{}",
                        normalized.encode_utf16().count()
                    ));
                }
                let share = can_share_class(plan, NodesId(id as u32), census);
                let mut attr = |kind| {
                    census
                        .css_sheet
                        .attr(kind, &normalized, census.css_sheet_used.as_mut())
                };
                match (share, hoist, live_styles.is_empty()) {
                    (true, Hoist::Site | Hoist::Prefix, true) => {
                        attrs.push(attr(b'J'));
                        return;
                    }
                    (true, Hoist::Prefix, false) => {
                        attribute = attr(b'Q');
                        // One template can rewrite this inline style on every item every turn.
                        if plan.node(NodesId(id as u32)).arm.is_some()
                            && crate::resource::range_rows::passive_views(plan, 0)
                        {
                            if let Some(&entry) = census.css_sheet.index.get(normalized.as_str()) {
                                census.css_sheet.entries[entry].live_range = true;
                            }
                        }
                    }
                    // A split template or a shared row can live outside the view's declarations.
                    _ if plan.facts.release_single_session
                        && !plan.facts.tx_split
                        && !census.data_regions
                        && plan.facts.shapes.get().is_none_or(|s| s.site(id).is_none()) =>
                    {
                        let css = crate::resource::quote(&normalized);
                        styles.push(census.view_functions.literal(&css));
                    }
                    _ => pending = Some(normalized),
                }
            }
        }
        if !census.development
            && styles.is_empty()
            && pending.is_none()
            && !live_styles.is_empty()
            && plan.node(NodesId(id as u32)).arm.is_some()
        {
            if let Some(values) =
                crate::resource::range_rows::position_values(plan, &live_styles, census)
            {
                attrs.push(attribute + &values);
                return;
            }
        }
        styles.extend(live_styles);
        if pending.is_some() || !styles.is_empty() {
            attrs.push(attribute + &style_expression(styles, pending));
        } else if crate::output::holds_size(plan, NodesId(id as u32)) {
            attrs.push("style:''".into());
        }
    }

    /// Lets documents projected again take the classes of the finalized table.
    pub(crate) fn resume(&mut self) {
        self.finalized = false;
    }

    pub(crate) fn finalize(&mut self) {
        self.finalized = true;
        if !self.enabled || std::mem::replace(&mut self.named, true) {
            return;
        }
        let mut candidates: Vec<(usize, usize)> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.live_range || e.uses > e.docs.len())
            .filter(|(_, e)| {
                !self.inline_direction
                    || !(e.css.starts_with("direction:") || e.css.contains(";direction:"))
            })
            .map(|(id, e)| (id, (e.uses - e.docs.len()) * e.css.len()))
            .collect();
        candidates.sort_by(|(a_id, a_save), (b_id, b_save)| {
            b_save
                .cmp(a_save)
                .then_with(|| self.entries[*a_id].css.cmp(&self.entries[*b_id].css))
        });
        let mut rank = 0usize;
        for (id, _) in candidates {
            let name = base36_class(rank);
            let e = &self.entries[id];
            let docs = e.docs.len().max(1);
            let inline_cost = e.uses * (e.css.len() + 9);
            let hoisted_cost = docs * (e.css.len() + 4 + name.len()) + e.uses * (9 + name.len());
            if e.live_range || hoisted_cost < inline_cost {
                self.entries[id].class_name = Some(name);
                rank += 1;
            }
        }
    }

    fn tokens<'a>(
        &'a self,
        text: &'a str,
    ) -> impl Iterator<Item = (std::ops::Range<usize>, u8, usize)> + 'a {
        let mut marks = text.match_indices(&self.mark);
        std::iter::from_fn(move || {
            let (start, mark) = marks.next()?;
            let (end, _) = marks.next()?;
            Some((start..end + mark.len(), &text[start + mark.len()..end]))
        })
        .filter_map(|(range, token)| {
            let kind @ (b'H' | b'J' | b'P' | b'Q') = *token.as_bytes().first()? else {
                return None;
            };
            Some((range, kind, self.entry_id(token[1..].parse().ok()?)))
        })
    }

    pub(crate) fn snapshot_uses(&self) -> Vec<usize> {
        if !self.enabled || self.finalized {
            return Vec::new();
        }
        self.entries.iter().map(|e| e.uses).collect()
    }

    pub(crate) fn diff_uses(&self, prev: &[usize]) -> Vec<(Arc<str>, usize)> {
        if !self.enabled || self.finalized {
            return Vec::new();
        }
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(id, e)| {
                let before = prev.get(id).copied().unwrap_or(0);
                (e.uses > before).then(|| (e.css.clone(), e.uses - before))
            })
            .collect()
    }

    pub(crate) fn replay_uses(&mut self, deltas: &[(Arc<str>, usize)]) {
        if !self.enabled || self.finalized {
            return;
        }
        for (css, count) in deltas {
            if let Some(&id) = self.index.get(css.as_ref()) {
                self.entries[id].uses += count;
                self.entries[id].docs.insert(self.current_doc);
            } else if *count > 0 {
                let id = self.entries.len();
                let mut docs = BTreeSet::new();
                docs.insert(self.current_doc);
                self.entries.push(Entry {
                    css: css.clone(),
                    uses: *count,
                    docs,
                    class_name: None,
                    live_range: false,
                });
                self.index.insert(css.clone(), id);
            }
        }
    }

    fn count_styles(
        &self,
        text: &str,
        counts: &mut BTreeMap<usize, usize>,
        live: &mut BTreeSet<usize>,
    ) {
        for (_, kind, id) in self.tokens(text) {
            if kind == b'Q' && self.entries.get(id).is_some_and(|e| e.live_range) {
                live.insert(id);
            }
            *counts.entry(id).or_insert(0usize) += 1;
        }
    }

    fn doc_allowed(&self, html: &str, script: Option<&ScriptStyles>) -> BTreeSet<usize> {
        if !self.enabled {
            return BTreeSet::new();
        }
        let (mut counts, mut allowed) = script
            .map(|s| (s.counts.clone(), s.live.clone()))
            .unwrap_or_default();
        self.count_styles(html, &mut counts, &mut allowed);
        let mut saved = 0;
        for (id, uses) in counts {
            if uses < 2 {
                continue;
            }
            let Some(entry) = self.entries.get(id) else {
                continue;
            };
            let Some(name) = &entry.class_name else {
                continue;
            };
            let inline_cost = uses * (entry.css.len() + 9);
            let hoisted_cost = (entry.css.len() + 4 + name.len()) + uses * (9 + name.len());
            if hoisted_cost + 32 < inline_cost {
                allowed.insert(id);
                saved += inline_cost - hoisted_cost;
            }
        }
        // Brotli can copy the repeated style attribute. A lone class on a static
        // page adds a selector and a new attribute even when it saves raw bytes.
        if allowed.len() == 1 && saved < 128 && script.is_none() && !html.contains("<script") {
            allowed.clear();
        }
        allowed
    }

    /// Resolve all placeholder tokens in `text`, recording any hoisted class IDs used
    /// and, for scripts with recorded edits, breakpoints for remapping byte offsets.
    fn resolve_mapped(
        &self,
        text: &str,
        allowed: &BTreeSet<usize>,
        used: &mut BTreeSet<usize>,
        record_offsets: bool,
    ) -> (String, Vec<(usize, usize)>) {
        if !text.contains(&self.mark) {
            return (text.to_owned(), Vec::new());
        }
        let mut out = String::with_capacity(text.len());
        let mut map = Vec::new();
        let mut pos = 0usize;
        for (range, kind, id) in self.tokens(text) {
            let Some(entry) = self.entries.get(id) else {
                continue;
            };
            out.push_str(&text[pos..range.start]);
            let name = entry
                .class_name
                .as_deref()
                .filter(|_| self.enabled && allowed.contains(&id));
            if name.is_some() {
                used.insert(id);
            }
            Self::write_attr(&mut out, kind, &entry.css, name);
            pos = range.end;
            if record_offsets {
                map.push((pos, out.len()));
            }
        }
        out.push_str(&text[pos..]);
        (out, map)
    }

    /// Resolve all placeholder tokens in `text`, recording any hoisted class IDs used.
    fn resolve(&self, text: &str, allowed: &BTreeSet<usize>, used: &mut BTreeSet<usize>) -> String {
        self.resolve_mapped(text, allowed, used, false).0
    }

    fn install(&self, mut html: String, used: &BTreeSet<usize>) -> String {
        if let Some(start) = html.find(&self.slot) {
            let rules = crate::sanitize::escape_inline_style(&self.rules_css(used));
            html.replace_range(start..start + self.slot.len(), &rules);
        }
        html
    }

    /// Documents and lazy route templates install rules in the same order.
    pub(crate) fn rules_pairs(&self, used: &BTreeSet<usize>) -> Vec<(&str, &str)> {
        if !self.enabled || used.is_empty() {
            return Vec::new();
        }
        let mut rows: Vec<(&str, &str)> = used
            .iter()
            .filter_map(|&id| {
                let e = self.entries.get(id)?;
                Some((e.class_name.as_deref()?, e.css.as_ref()))
            })
            .collect();
        rows.sort_by_key(|(name, _)| (name.len(), *name));
        rows
    }

    fn rules_css(&self, used: &BTreeSet<usize>) -> String {
        let mut css = String::new();
        for (name, body) in self.rules_pairs(used) {
            css.push('.');
            css.push_str(name);
            css.push('{');
            css.push_str(styles::html_css(body, styles::HtmlCss::StyleElement).as_ref());
            css.push('}');
        }
        css
    }

    /// Finalize the publication CSS table and resolve every document's tokens and
    /// inline `<style>` sheet slot while keeping `region_scripts` byte ranges exact.
    pub(crate) fn finalize_files(
        &mut self,
        documents: &BTreeSet<String>,
        files: &mut BTreeMap<String, Vec<u8>>,
        region_scripts: &mut BTreeMap<String, crate::regions::Document>,
        activations: &mut BTreeMap<String, std::ops::Range<usize>>,
        boots: &mut BTreeMap<String, crate::tx_lazy::Boot>,
        mut detached: Option<&mut crate::route_documents::Modules>,
    ) {
        fn offset(map: &[(usize, usize)], old: usize) -> usize {
            let i = map.partition_point(|&(end, _)| end <= old);
            let (before, after) = map[..i].last().copied().unwrap_or_default();
            after + (old - before)
        }
        self.finalize();
        // A later document can disable sharing after earlier documents emitted tokens.
        let Some(control) = self.mark.as_bytes().last() else {
            return;
        };
        let mut scripts = BTreeMap::new();
        for file in documents {
            let bytes = files.get_mut(file).expect("a published document exists");
            let script = detached
                .as_deref_mut()
                .and_then(|modules| modules.get_mut(file));
            let script = script.map(|script| {
                let styles = scripts.entry(Arc::as_ptr(script)).or_insert_with(|| {
                    let mut styles = ScriptStyles::default();
                    self.count_styles(script, &mut styles.counts, &mut styles.live);
                    styles
                });
                (script, styles)
            });
            let marked = bytes.contains(control);
            if !marked
                && script
                    .as_ref()
                    .is_none_or(|(_, styles)| styles.counts.is_empty())
            {
                continue;
            }
            let html = std::str::from_utf8(bytes).expect("generated document");
            let mut used = BTreeSet::new();
            let allowed = self.doc_allowed(html, script.as_ref().map(|(_, styles)| &**styles));
            if let Some((script, styles)) = script {
                if !styles.counts.is_empty() {
                    let classes: BTreeSet<_> = allowed
                        .iter()
                        .copied()
                        .filter(|id| styles.counts.contains_key(id))
                        .collect();
                    used.extend(&classes);
                    let resolved = styles
                        .variants
                        .entry(classes)
                        .or_insert_with(|| Arc::new(self.resolve(script, &allowed, &mut used)));
                    *script = resolved.clone();
                }
            }
            if !marked {
                continue;
            }
            let resolved = if let Some(doc) = region_scripts.get_mut(file) {
                let act_start = doc.activation.start.min(html.len());
                let act_end = doc.activation.end.min(html.len());
                let shape_start = act_start.saturating_sub(doc.shape_bytes);
                let head_and_markup = self.resolve(&html[..shape_start], &allowed, &mut used);
                let shape = self.resolve(&html[shape_start..act_start], &allowed, &mut used);
                let (act, act_map) =
                    self.resolve_mapped(&html[act_start..act_end], &allowed, &mut used, true);
                let tail = self.resolve(&html[act_end..], &allowed, &mut used);
                doc.remap_ranges(
                    |old| offset(&act_map, old),
                    |text| {
                        if text.contains(&self.mark) {
                            *text = self.resolve(text, &allowed, &mut used);
                        }
                    },
                );
                let head_and_markup = self.install(head_and_markup, &used);
                let new_act_start = head_and_markup.len() + shape.len();
                let new_act_end = new_act_start + act.len();
                doc.shape_bytes = shape.len();
                doc.activation = new_act_start..new_act_end;
                format!("{head_and_markup}{shape}{act}{tail}")
            } else if let Some(range) = activations.get_mut(file) {
                let act_start = range.start.min(html.len());
                let act_end = range.end.min(html.len());
                let head_and_markup = self.resolve(&html[..act_start], &allowed, &mut used);
                let act = self.resolve(&html[act_start..act_end], &allowed, &mut used);
                let tail = self.resolve(&html[act_end..], &allowed, &mut used);
                let head_and_markup = self.install(head_and_markup, &used);
                let new_act_start = head_and_markup.len();
                *range = new_act_start..new_act_start + act.len();
                format!("{head_and_markup}{act}{tail}")
            } else if let Some(boot) = boots.get_mut(file).filter(|b| b.cold) {
                let (resolved, map) = self.resolve_mapped(html, &allowed, &mut used, true);
                if let Some((_, start, _, _)) = crate::tx_lazy::find_main_iife_span(html) {
                    let root = start + boot.root;
                    let remap = |n| offset(&map, root + n) - offset(&map, root);
                    boot.session = remap(boot.session);
                    boot.remove = boot.remove.map(remap);
                    boot.root = offset(&map, root) - offset(&map, start);
                }
                self.install(resolved, &used)
            } else {
                let resolved = self.resolve(html, &allowed, &mut used);
                self.install(resolved, &used)
            };
            *bytes = resolved.into_bytes();
        }
    }
}

#[cfg(test)]
#[path = "css_sheet_tests.rs"]
mod tests;

/// The repeated rows that hold an `anchor-name`, when a popover uses `position-anchor`.
fn anchor_rows<'a>(plan: &'a Plan) -> Option<&'a BTreeSet<exact_plan::ArmsId>> {
    use exact_kernel_style::PropId;
    let rows = plan.facts.anchor_rows.get_or_init(|| {
        crate::plan::has_prop(plan.view_bindings(), PropId::PositionAnchor).then(|| {
            plan.view_nodes()
                .filter(|(site, _)| {
                    crate::projection::props::has_prop(plan, *site, PropId::AnchorName)
                })
                .flat_map(|(_, node)| plan.arm_path(node.arm))
                .filter(|(_, region)| plan.region(*region).kind == exact_plan::RegionKind::Each)
                .map(|(arm, _)| arm)
                .collect()
        })
    });
    rows.as_ref()
}

pub(crate) fn named_positions(plan: &Plan) -> bool {
    anchor_rows(plan).is_some()
}

pub(crate) fn names_anchors(plan: &Plan) -> bool {
    crate::plan::has_prop(plan.view_bindings(), exact_kernel_style::PropId::AnchorName)
}

/// Whether the node is the root of a row that holds an anchor. `anchor-scope` hides the names
/// outside it, so a row without an anchor of its own has no scope.
pub(crate) fn anchor_scope(plan: &Plan, id: NodesId) -> bool {
    let node = plan.node(id);
    let Some(rows) = anchor_rows(plan).filter(|_| node.parent.is_none()) else {
        return false;
    };
    for (arm, region) in plan.arm_path(node.arm) {
        let region = plan.region(region);
        if region.kind == exact_plan::RegionKind::Each {
            return rows.contains(&arm);
        }
        if region.parent.is_some() {
            break;
        }
    }
    false
}

/// CSS has no HTML attribute for `speak-as`, so a rule reads the one that carries the word.
pub(crate) fn speech(plan: &Plan) {
    use exact_kernel_style::PropId;
    if crate::plan::has_prop(plan.view_bindings(), PropId::AccessibilitySpeakAs) {
        let mut rules = plan.facts.part_rules.borrow_mut();
        rules.extend(
            ["normal", "spell-out", "literal-punctuation"]
                .map(|word| format!("[data-exact-speak-as={word}]{{speak-as:{word}}}")),
        );
    }
}

/// A browser gives everything in a drag region to the window. The controls in one stay controls,
/// as on macOS.
pub(crate) fn window_regions(plan: &Plan) {
    use exact_kernel_style::PropId;
    if crate::plan::has_prop(plan.view_bindings(), PropId::AppRegion) {
        const CONTROLS: &str =
            "a,button,input,select,textarea,summary,iframe,[tabindex],[contenteditable]";
        plan.facts.part_rules.borrow_mut().extend([
            "[data-exact-app-region=drag]{app-region:drag}".to_owned(),
            format!("[data-exact-app-region=no-drag],[data-exact-app-region] :is({CONTROLS}):not([data-exact-app-region]){{app-region:no-drag}}"),
        ]);
    }
}

pub(crate) fn anchors(plan: &Plan, root: &str) -> Option<String> {
    use exact_kernel_style::PropId;
    if !named_positions(plan) && !names_anchors(plan) {
        return None;
    }
    let mut rules = plan.facts.part_rules.borrow_mut();
    for (site, _) in plan.view_nodes() {
        for (id, attr, css) in [
            (PropId::AnchorName, "anchor", "anchor-name"),
            (PropId::PositionAnchor, "position", "position-anchor"),
        ] {
            if let Some(name) = crate::projection::props::direct(plan, site, id) {
                let mut ident = String::new();
                cssparser::serialize_identifier(name, &mut ident).unwrap();
                rules.insert(format!("[data-exact-{attr}={ident}]{{{css}:{ident}}}"));
            }
        }
    }
    if !named_positions(plan) {
        return None;
    }
    rules.insert("[data-exact-anchor-row]{anchor-scope:all}".into());
    let source =
        crate::routes::select_template(include_str!("anchors.js"), "dev", plan.facts.development);
    Some(crate::events::compact_script(
        &source.replace("/*root*/null", root),
    ))
}
