use super::{has_prop, Plan, PropId};
use crate::control_emission::{pick, select_template};
use crate::expr::{self, Scope};
use crate::projection::escape;
use crate::resource::quote;
use exact_core_engine::{DevStyleSnapshot, SsrNode};
use exact_kernel_style::{NodeType, StyleId, StyleValue};
use exact_plan::{ArmsId, BindingKind, Code, EventKind, NodesId, NodesRow, Opcode};
use exact_scene::Role;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) enum SymbolControl {
    Outside,
    Inside,
    ByRole(Vec<(NodesId, Code)>),
}

pub(crate) fn is_symbol(plan: &Plan, source: &str) -> bool {
    source.starts_with("symbol:") || plan.facts.templates.contains_key(source)
}

/// The kinds of source an image can select.
#[derive(Clone, Default)]
pub(crate) struct Sources {
    template: bool,
    url: bool,
    /// Some names exist only at run time.
    open: bool,
    /// Take a name that a row or a state holds as one that exists only at run time.
    live: bool,
    /// The refusal for a listed symbol without web artwork.
    missing: Option<String>,
    symbols: BTreeSet<String>,
}

impl Sources {
    fn of(plan: &Plan, node: &NodesRow, code: Code) -> Self {
        // Only cache checks made after the template names are known. Each
        // enclosing arm gives a row expression its own scope.
        let key = (node.arm, code);
        let cache = &plan.facts.image_sources;
        if let Some(found) = cache.borrow().get(&key) {
            return found.clone();
        }
        let mut found = Self::default();
        found.read(plan, node.arm, code, &mut BTreeSet::new());
        if !plan.facts.templates.is_empty() {
            cache.borrow_mut().insert(key, found.clone());
        }
        found
    }

    /// Whether the image takes a name from data and not from a choice in its own source.
    fn in_data(plan: &Plan, node: &NodesRow, code: Code) -> bool {
        let mut found = Self {
            live: true,
            ..Self::default()
        };
        found.read(plan, node.arm, code, &mut BTreeSet::new());
        found.open
    }

    fn read(&mut self, plan: &Plan, arm: Option<ArmsId>, code: Code, props: &mut BTreeSet<u32>) {
        if let Ok(Some(source)) = crate::lowering::text(plan, code) {
            return self.add(plan, &source);
        }
        // A component compiled once reads the argument of each of its uses.
        if let Some((Opcode::LoadDerive, id)) = crate::bindings::stops::direct_read(plan, code) {
            if let Some((def, prop)) = plan.component_prop(id) {
                if props.insert(id) {
                    for site in plan.component_uses.iter().filter(|site| site.def == def) {
                        let arg = site.args.iter().nth(prop as usize);
                        let arg = plan.arg(arg.expect("a use has every argument"));
                        self.read(plan, plan.caller_arm(site), arg.expr, props);
                    }
                }
                return;
            }
        }
        // Image arguments share the plan scans. The proof has no templates
        // or symbols in data, so its writer cannot ask for these sources again.
        let open = plan.with_argument_proof(|probe| {
            let mut scope = Scope::at_arm(probe, arm);
            scope.finite_items = !self.live;
            scope.string_choices = !self.live;
            scope.validate_only = !self.live;
            expr::finite(probe, code, &scope, &mut |value| {
                self.add(plan, value.as_str().unwrap_or_default());
                Ok(String::new())
            })
            .is_err()
        });
        self.open |= open;
    }

    fn add(&mut self, plan: &Plan, source: &str) {
        if plan.facts.templates.contains_key(source) {
            self.template = true;
        } else if source.starts_with("symbol:") {
            self.missing = self.missing.take().or(symbol(plan, source).err());
            self.symbols.insert(source.into());
        } else {
            self.url = true;
        }
    }
}

/// Whether an image can show a declared template.
pub(crate) fn templated(plan: &Plan, node: &NodesRow) -> bool {
    !plan.facts.templates.is_empty()
        && node.node_type == NodeType::Image as u8
        && crate::plan::first_prop(plan, node, PropId::ImageSource).is_some_and(|b| {
            let sources = Sources::of(plan, node, b.expr);
            sources.template || sources.open
        })
}

/// Whether a changing image can show a browser URL.
pub(crate) fn address(plan: &Plan, site: usize, code: Code) -> bool {
    let sources = Sources::of(plan, &plan.node(NodesId(site as u32)), code);
    sources.url || sources.open
}

/// Whether an update can change more than this image's URL and alternative.
pub(crate) fn redraws(plan: &Plan, site: usize, node: &NodesRow) -> bool {
    let name = changing(plan, node)
        .then(|| crate::plan::first_prop(plan, node, PropId::ImageSource))
        .flatten();
    node.node_type == NodeType::Image as u8
        && role_inputs(plan, NodesId(site as u32))
            .chain(name.map(|b| b.expr))
            .any(|code| crate::active::depends(plan, code))
}

fn widget(role: &str) -> bool {
    matches!(Role::authored(role), Ok(Some(role)) if role.control())
}

// Fold choices before selecting the row's inputs. Switching between two
// non-widget roles must not make a retained image depend on the switch.
fn fixed_kind(plan: &Plan, code: Code, test: impl Fn(&str) -> bool + Copy) -> Option<bool> {
    use crate::lowering::Expr;
    fn kind(expr: &Expr, test: impl Fn(&str) -> bool + Copy) -> Option<bool> {
        match expr {
            Expr::Text(s) => Some(test(s)),
            Expr::Choose(_, a, b) => {
                let first = kind(a, test)?;
                (first == kind(b, test)?).then_some(first)
            }
            _ => None,
        }
    }
    kind(&crate::lowering::lower(plan, code).ok()?.value, test)
}

// A second button closes the first one and its open descendants. A second
// anchor closes the earlier anchor. Sites follow source order within a view.
fn control_ancestors<'a>(plan: &'a Plan, site: NodesId) -> impl Iterator<Item = NodesId> + 'a {
    let path = crate::mode::ancestry(plan, crate::mode::parent(plan, &plan.node(site)));
    let link = move |id: NodesId| has_prop(plan, id.0 as usize, PropId::Href);
    let mut closed = 0;
    path.collect::<Vec<_>>()
        .into_iter()
        .rev()
        .filter(move |&id| {
            if id.0 < closed {
                return false;
            }
            if plan.node(id).node_type != NodeType::Pressable as u8 {
                return true;
            }
            let anchor = link(id);
            let next = (id.0 + 1..site.0).map(NodesId).rfind(|&other| {
                plan.node(other).node_type == NodeType::Pressable as u8 && link(other) == anchor
            });
            if let Some(other) = next {
                if !anchor {
                    closed = other.0;
                }
                return false;
            }
            true
        })
}

// V11 checks literal widget roles. A bound role can also appear on an
// otherwise unnamed container, so look for a source of its name.
fn has_name_source(plan: &Plan, id: NodesId) -> bool {
    use PropId::*;
    let names = |node: &NodesRow| {
        [AccessibilityLabel, AccessibilityLabelledBy, Title, Text]
            .into_iter()
            .any(|prop| {
                crate::plan::first_prop(plan, node, prop).is_some_and(|b| {
                    crate::mode::literal(plan, b.expr).is_none_or(|s| !s.trim().is_empty())
                })
            })
    };
    let node = plan.node(id);
    names(&node) || crate::plan::descendants(plan, Some(id), node.arm, 0, &|child, _| names(child))
}

/// A symbol with its own semantics or focus target needs its own alternative.
/// For a bound role, the current instance determines whether the ancestor is a widget.
pub(crate) fn symbol_control(plan: &Plan, site: NodesId) -> SymbolControl {
    use PropId::*;
    use SymbolControl::*;
    let node = plan.node(site);
    if node.node_type != NodeType::Image as u8
        || [
            AccessibilityRole,
            AccessibilityLabel,
            AccessibilityLabelledBy,
            AccessibilityElementsHidden,
            Title,
            TabIndex,
        ]
        .into_iter()
        .any(|id| has_prop(plan, site.0 as usize, id))
    {
        return Outside;
    }
    if crate::plan::first_prop(plan, &node, ImageSource)
        .and_then(|b| fixed_kind(plan, b.expr, |s| is_symbol(plan, s)))
        == Some(false)
    {
        return Outside;
    }
    let mut roles = Vec::new();
    for id in control_ancestors(plan, site) {
        let parent = plan.node(id);
        if matches!(
            NodeType::from_wire(parent.node_type),
            Some(NodeType::Pressable | NodeType::Control)
        ) {
            return Inside;
        }
        if let Some(role) = crate::plan::first_prop(plan, &parent, AccessibilityRole) {
            match fixed_kind(plan, role.expr, widget) {
                Some(false) => {}
                _ if !has_name_source(plan, id) => {}
                Some(true) => return Inside,
                None => roles.push((id, role.expr)),
            }
        }
    }
    if roles.is_empty() {
        Outside
    } else {
        ByRole(roles)
    }
}

pub(crate) fn role_inputs(plan: &Plan, site: NodesId) -> impl Iterator<Item = Code> {
    let roles = match symbol_control(plan, site) {
        SymbolControl::ByRole(roles) => roles,
        _ => Vec::new(),
    };
    roles.into_iter().map(|(_, code)| code)
}

impl SymbolControl {
    pub(crate) fn initial(self, runner: &DevStyleSnapshot, node: SsrNode<'_>) -> bool {
        match self {
            Self::Outside => false,
            Self::Inside => true,
            Self::ByRole(roles) => {
                let parent = |n: &SsrNode<'_>| n.parent.and_then(|id| runner.view_node(id));
                std::iter::successors(parent(&node), parent).any(|ancestor| {
                    roles
                        .iter()
                        .any(|(id, _)| Some(*id) == runner.view_site(ancestor.id))
                        && ancestor
                            .props
                            .str(PropId::AccessibilityRole)
                            .is_some_and(widget)
                })
            }
        }
    }

    fn live(self, plan: &Plan, scope: &Scope) -> Result<Option<String>, String> {
        let roles = match self {
            Self::Outside => return Ok(None),
            Self::Inside => return Ok(Some("true".into())),
            Self::ByRole(roles) => roles,
        };
        let mut tests = Vec::new();
        for (id, code) in roles {
            let mut owner = scope.owner(plan, plan.node(id).arm)?.typed_choices();
            owner.finite_items = true;
            let (mut widget_role, mut other) = (false, false);
            let (test, _) = expr::finite(plan, code, &owner, &mut |value| {
                let control = value.as_str().is_some_and(widget);
                widget_role |= control;
                other |= !control;
                Ok(control.to_string())
            })?;
            if widget_role && !other {
                return Ok(Some("true".into()));
            }
            if widget_role {
                tests.push(test);
            }
        }
        Ok((!tests.is_empty()).then(|| tests.join("||")))
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct Symbol {
    view_box: String,
    pub content: String,
    mask: Option<(Retry, String)>,
}

/// A template needs both the mask and the original image retried.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub(crate) enum Retry {
    Mask,
    Template,
}

pub(crate) fn hide_when_empty(plan: &Plan, site: usize) -> bool {
    !has_prop(plan, site, PropId::AccessibilityRole)
        && !has_prop(plan, site, PropId::AccessibilityElementsHidden)
}

impl Symbol {
    /// A CSS mask keeps the ink of the surrounding text.
    pub(crate) fn atom_mask(&self) -> String {
        use base64::Engine;
        if let Some((_, mask)) = &self.mask {
            return mask.replace("var(--exact-mask-size)", "contain");
        }
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{}">{}</svg>"#,
            self.view_box, self.content
        );
        let data = base64::engine::general_purpose::STANDARD.encode(svg);
        format!("url(data:image/svg+xml;base64,{data}) center/contain no-repeat")
    }

    pub(crate) fn at_site(mut self, plan: &Plan, site: NodesId) -> Self {
        if let Some((retry @ Retry::Template, _)) = &mut self.mask {
            if fixed_tint(plan, &plan.node(site)) {
                *retry = Retry::Mask;
                self.content = TEMPLATE_INK.into();
            }
        }
        self
    }

    pub(crate) fn note_retry(&self, retry: &mut Option<Retry>) {
        *retry = (*retry).max(self.mask.as_ref().map(|(kind, _)| *kind));
    }

    pub(crate) fn attributes(
        &self,
        plan: &Plan,
        site: usize,
        decorative: bool,
        node: SsrNode<'_>,
    ) -> String {
        let role = has_prop(plan, site, PropId::AccessibilityRole);
        let props = node.props;
        let empty_label = has_prop(plan, site, PropId::AccessibilityLabel)
            && props
                .str(PropId::AccessibilityLabel)
                .is_none_or(str::is_empty)
            && hide_when_empty(plan, site);
        let mark = props
            .str(PropId::ImageSource)
            .and_then(|source| crate::grouped::symbol_mark(plan, site, source))
            .map(|(name, value)| format!(" {name}=\"{value}\""))
            .unwrap_or_default();
        let mask = self
            .mask
            .as_ref()
            .map(|(_, m)| super::html_attribute("mask", m))
            .unwrap_or_default();
        format!(
            " viewBox=\"{}\" width=\"1em\" height=\"1em\"{mask}{}{}{mark}",
            escape(&self.view_box),
            pick(!role && !decorative, " role=\"img\""),
            pick(empty_label || decorative, " aria-hidden=\"true\"")
        )
    }
}

pub(super) fn live(
    plan: &Plan,
    site: usize,
    source: &str,
    scope: &Scope,
    census: &mut crate::census::Census,
) -> Result<String, String> {
    let art = symbol(plan, source)?.at_site(plan, NodesId(site as u32));
    art.note_retry(&mut plan.facts.live_rows.borrow_mut().file_mask);
    let hidden = symbol_control(plan, NodesId(site as u32)).live(plan, scope)?;
    let role = match hidden.as_deref() {
        Some("true") => ",'aria-hidden':true".into(),
        // The keyed writer sets only the listed attributes. Write false as well
        // as true so a widget that becomes a group exposes the image again.
        Some(test) => format!(",role:'img','aria-hidden':{test}"),
        None if has_prop(plan, site, PropId::AccessibilityRole) => String::new(),
        None => ",role:'img'".into(),
    };
    let mark = crate::grouped::symbol_mark(plan, site, source)
        .map(|(name, value)| format!(",'{name}':'{value}'"))
        .unwrap_or_default();
    let mask = art
        .mask
        .as_ref()
        .map(|(_, m)| format!(",mask:{}", quote(m)))
        .unwrap_or_default();
    let fields = format!(
        "viewBox:{},width:'1em',height:'1em','data-symbol':{}{mask}",
        quote(&art.view_box),
        quote(&art.content)
    );
    // Split templates can travel without the view's declarations.
    if scope.turns && !census.development && !census.region_template && !census.split_regions {
        let shared = census.view_functions.literal(&format!("{{{fields}}}"));
        Ok(format!("...{shared}{role}{mark}"))
    } else {
        Ok(format!("{fields}{role}{mark}"))
    }
}

/// WebKit can join the two writes of the mask, so the script reads the style between them.
/// Firefox loads the same address again only after the attribute was detached.
pub(crate) fn mask_retry(retry: Retry) -> String {
    select_template(
        include_str!("retry-masks.js"),
        "templates",
        retry == Retry::Template,
    )
}

// The image can fail before the first input starts the session.
pub(crate) fn emit_mask_retry(retry: Retry, html: &mut Vec<u8>, fragment: Option<&str>) {
    html.extend_from_slice(b"<script>(()=>{");
    if let Some(id) = fragment {
        let root = crate::embed_build::fragment_root(id);
        html.extend_from_slice(format!("const r={root};").as_bytes());
    } else {
        html.extend_from_slice(b"const r=document.body;");
    }
    html.extend_from_slice(b"document.currentScript?.remove();");
    html.extend_from_slice(mask_retry(retry).as_bytes());
    html.extend_from_slice(b"})();</script>");
}

/// WebKit paints the whole rectangle if the mask is on the rectangle itself.
/// Apply it to the outer SVG so the image scales with the symbol box.
fn file_symbol(plan: &Plan, file: &str, view_box: &str) -> Result<Symbol, String> {
    let published = plan.facts.asset_urls.get(file).ok_or_else(|| {
        format!("Supply the declared icon file {file} under the app's assets directory")
    })?;
    let url = crate::assets::encoded_path(published);
    let root = crate::embed_build::root(plan);
    // The external image applies its own viewBox origin.
    let size = view_box
        .splitn(3, ' ')
        .nth(2)
        .ok_or("An icon needs a viewBox with a width and height")?;
    Ok(Symbol {
        view_box: format!("0 0 {size}"),
        content: r#"<rect width="100%" height="100%" fill="currentColor"></rect>"#.into(),
        mask: Some((
            Retry::Mask,
            format!("url({root}{url}) center/contain no-repeat"),
        )),
    })
}

const TEMPLATE_INK: &str =
    r#"<rect width="100%" height="100%" fill="var(--exact-template,transparent)"></rect>"#;

// A hidden SVG image still loads. Only omit it when no later turn can clear the tint.
fn fixed_tint(plan: &Plan, node: &NodesRow) -> bool {
    crate::mode::style(plan, node, StyleId::TintColor).is_some_and(|b| {
        fixed_kind(plan, b.expr, |s| {
            StyleValue::text_unsets(s, StyleId::TintColor)
        }) == Some(false)
    })
}

/// WebKit needs the mask on the outer SVG. Without a tint the missing size
/// resets the mask to none, preserving the original alpha even at soft edges.
pub(crate) fn template(url: &str, (width, height): (u32, u32)) -> Symbol {
    Symbol {
        view_box: format!("0 0 {width} {height}"),
        mask: Some((
            Retry::Template,
            format!("url({url}) center/var(--exact-mask-size) no-repeat"),
        )),
        content: format!(
            r#"<image href="{url}" crossorigin="" width="100%" height="100%" display="var(--exact-original,inline)"></image>{TEMPLATE_INK}"#
        ),
    }
}

/// Fill a template with its tint. `css` is the tint's own declaration, or empty
/// when the tint is the text color. A template keeps the value itself because a
/// live `color` on the same image can replace that declaration.
pub(crate) fn tint(css: &str) -> String {
    let ink = css
        .strip_prefix("color:")
        .and_then(|css| css.strip_suffix(';'))
        .unwrap_or("currentColor");
    format!("--exact-original:none;--exact-template:{ink};--exact-mask-size:contain;")
}

/// Portable web artwork is declared in the schema under the repository's MIT licence.
/// Opaque platform names with no web row remain a named build refusal.
pub(crate) fn symbol(plan: &Plan, source: &str) -> Result<Symbol, String> {
    if let Some(template) = plan.facts.templates.get(source) {
        return Ok(template.clone());
    }
    let icon = exact_core_plan::icons::resolve_source(plan, source);
    let source = icon.as_deref().unwrap_or(source);
    let name = source
        .strip_prefix("symbol:")
        .ok_or("symbol source needs its namespace")?;
    if let Some(icon) = exact_kernel_style::Icon::parse(name) {
        if let Some(file) = crate::assets::icon_file(icon) {
            return file_symbol(plan, &file, icon.view_box);
        }
    }
    let art = exact_kernel_style::symbol_path(name).ok_or_else(|| {
        format!("imageSource {source} has no licensed portable web glyph; supply application SVG art or a browser image URL")
    })?;
    let paint = if art.filled {
        format!(
            "fill=\"currentColor\" fill-rule=\"{}\"",
            if art.even_odd { "evenodd" } else { "nonzero" }
        )
    } else {
        "fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"".into()
    };
    Ok(Symbol {
        view_box: art.view_box.into(),
        mask: None,
        content: art
            .d
            .split(';')
            .map(|d| format!("<path d=\"{}\" {paint}></path>", escape(d)))
            .collect(),
    })
}

/// Whether live data can give this image a symbol, an icon or a template. Literal sources, and
/// choices among literals, still go through the static symbol and URL checks.
pub(crate) fn dynamic(plan: &Plan, node: &NodesRow) -> bool {
    crate::plan::first_prop(plan, node, PropId::ImageSource).is_some_and(|b| {
        // A row can hold a name even when its list has finitely many choices.
        // Keep this answer separate from the list of sources for a template.
        let live = || {
            let key = (node.arm, b.expr);
            let cache = &plan.facts.live_images;
            if let Some(&answer) = cache.borrow().get(&key) {
                return answer;
            }
            #[cfg(test)]
            crate::census::record_visit(&plan.facts.publication_work.live_image_proofs);
            let answer = Sources::in_data(plan, node, b.expr);
            cache.borrow_mut().insert(key, answer);
            answer
        };
        let artwork = !plan.icons.is_empty() || !plan.facts.templates.is_empty();
        (artwork || plan.facts.data_symbols)
            && !matches!(crate::lowering::text(plan, b.expr), Ok(Some(_)))
            && (!plan.icons.is_empty()
                || templated(plan, node)
                || plan.facts.data_symbols && live())
    })
}

/// Whether a changing image can show a symbol. The markup of a symbol is more than an address.
pub(crate) fn drawn(plan: &Plan, node: &NodesRow, source: &crate::lowering::Expr) -> bool {
    use crate::lowering::Expr;
    fn listed(source: &Expr) -> bool {
        match source {
            Expr::Text(text) => text.starts_with("symbol:"),
            Expr::Choose(_, yes, no) => listed(yes) || listed(no),
            Expr::Parameter(value, _) | Expr::Temporary(_, value) => listed(value),
            _ => false,
        }
    }
    listed(source) || dynamic(plan, node)
}

/// Whether a string that the app keeps or computes names a symbol. An image that lists its
/// symbols, itself or in the arguments of its component, draws them without the page's table.
pub(crate) fn data_symbols(plan: &Plan) -> bool {
    let symbol = |id: usize| plan.strings[id].starts_with("symbol:");
    if !(0..plan.strings.len()).any(symbol) {
        return false;
    }
    // Only code that names a symbol can require the page's table. Most
    // images read a URL or a template, so avoid proving all their choices.
    let mut candidates = BTreeSet::new();
    plan.each_code(&mut |body| {
        if exact_plan::bytecode::instructions(plan.code(body))
            .flatten()
            .any(|op| op.op == Opcode::Str && symbol(op.args[0] as usize))
        {
            candidates.insert(body.offset);
        }
    });
    for id in plan.component_uses.iter().flat_map(|site| site.args.iter()) {
        candidates.remove(&plan.arg(id).expr.offset);
    }
    // The compiler asks in a tint whether the source is a symbol.
    for b in plan.bindings.iter() {
        if b.kind == BindingKind::Style {
            candidates.remove(&b.expr.offset);
        }
    }
    for (_, node) in plan.view_nodes() {
        if candidates.is_empty() {
            return false;
        }
        if node.node_type != NodeType::Image as u8 {
            continue;
        }
        if let Some(b) = crate::plan::first_prop(plan, &node, PropId::ImageSource) {
            if candidates.contains(&b.expr.offset) && !Sources::in_data(plan, &node, b.expr) {
                candidates.remove(&b.expr.offset);
            }
        }
    }
    !candidates.is_empty()
}

pub(super) fn live_source(
    plan: &Plan,
    site: usize,
    code: Code,
    scope: &Scope,
    value: String,
) -> Result<String, String> {
    let src = format!("$symbolSource({value})");
    let id = NodesId(site as u32);
    if !plan.facts.templates.is_empty() {
        let node = plan.node(id);
        let sources = Sources::of(plan, &node, code);
        if sources.template || sources.open {
            let retry = if fixed_tint(plan, &node) {
                Retry::Mask
            } else {
                Retry::Template
            };
            let mut rows = plan.facts.live_rows.borrow_mut();
            rows.file_mask = rows.file_mask.max(Some(retry));
        }
        // The page checks an icon name that is built from live data.
        let listed = plan.icons.is_empty();
        if crate::plan::first_style(plan, &node, StyleId::TintColor).is_some()
            && (sources.url || sources.open && listed)
        {
            return Err(super::RASTER_TINT.into());
        }
        if let Some(why) = sources.missing.filter(|_| listed) {
            return Err(why);
        }
    }
    let hidden = symbol_control(plan, id).live(plan, scope)?;
    let files = plan.facts.live_rows.borrow().file_mask.is_none()
        && crate::assets::icon_files(plan).next().is_some();
    if hidden.is_some() || files {
        let mut artwork = false;
        let mut mask = false;
        let finite = expr::finite(plan, code, scope, &mut |v| {
            if let Some(s) = v.as_str().filter(|s| is_symbol(plan, s)) {
                artwork = true;
                mask |= files && symbol(plan, s).is_ok_and(|art| art.mask.is_some());
            }
            Ok(String::new())
        });
        if files && (mask || finite.is_err()) {
            plan.facts.live_rows.borrow_mut().file_mask = Some(Retry::Mask);
        }
        if let Some(test) = hidden.filter(|_| artwork || finite.is_err()) {
            return Ok(format!(
                "...((src,h)=>Array.isArray(src)?{{src,'aria-hidden':h}}:{{src}})({src},{test})"
            ));
        }
    }
    Ok(format!("src:{src}"))
}

/// Whether an image can go from one icon to another, or to a browser URL.
fn changing(plan: &Plan, node: &NodesRow) -> bool {
    node.node_type == NodeType::Image as u8 && dynamic(plan, node)
}

/// SVG elements have no `click()`. Shared modules may also replace artwork
/// during activation, so the recorder needs its control before the modules load.
#[derive(Clone, Copy, Default)]
pub(crate) struct Pressed {
    pub any: bool,
    pub target: bool,
    pub in_control: bool,
    pub redrawn: bool,
    pub fallback: bool,
}

fn under_control(plan: &Plan, parent: Option<NodesId>, arm: Option<ArmsId>) -> bool {
    crate::mode::ancestry(plan, crate::mode::dom_parent(plan, parent, arm)).any(|id| {
        let node = plan.node(id);
        let button = matches!(
            NodeType::from_wire(node.node_type),
            Some(NodeType::Pressable | NodeType::Control)
        );
        (button || plan.events(&node).any(|event| event == EventKind::Press))
            && !has_prop(plan, id.0 as usize, PropId::Href)
    })
}

// A shared body can have callers both inside and outside controls. Follow each
// body and slot fill once, even when a component repeats another component.
fn control_arms(plan: &Plan) -> BTreeSet<ArmsId> {
    let slots: BTreeSet<_> = plan
        .component_slots
        .iter()
        .filter(|slot| under_control(plan, slot.parent, slot.arm))
        .map(|slot| slot.def)
        .collect();
    let bodies = plan
        .component_uses
        .iter()
        .map(|site| (plan.component_def(site.def).arm, site, false));
    let fills = plan.component_use_frames.iter().filter_map(|frame| {
        let site = plan.component_use(frame.use_id);
        Some((frame.slot_arm?, site, slots.contains(&site.def)))
    });
    let mut nested = BTreeMap::<_, Vec<_>>::new();
    let mut pending = Vec::new();
    for (arm, site, in_slot) in bodies.chain(fills) {
        let caller = plan.caller_arm(site);
        if !plan.baked_path(caller) {
            continue;
        }
        if in_slot || under_control(plan, site.parent, caller) {
            pending.push(arm);
        } else if let Some((owner, _)) = plan.arm_path(caller).last() {
            nested.entry(owner).or_default().push(arm);
        }
    }
    let mut reached = BTreeSet::new();
    while let Some(arm) = pending.pop() {
        reached.insert(arm);
        if let Some(children) = nested.remove(&arm) {
            pending.extend(children);
        }
    }
    reached
}

pub(crate) fn pressed(plan: &Plan) -> Pressed {
    use crate::projection::nodes::{disposition, plan_element_in, Disposition, SVG};
    let probe = std::cell::LazyCell::new(|| plan.unselected());
    let svg = |node: &NodesRow| {
        if node.node_type != NodeType::Image as u8 {
            return NodeType::from_wire(node.node_type)
                .is_some_and(|kind| matches!(disposition(kind), Disposition::Element(_, SVG)));
        }
        let mut scope = Scope::at_arm(&probe, node.arm);
        scope.finite_items = true;
        plan_element_in(&probe, node, Some(&scope)).is_ok_and(|(_, space)| space == SVG)
    };
    let shared = std::cell::LazyCell::new(|| control_arms(plan));
    let mut drawings = Pressed::default();
    for (_, node) in plan.view_nodes() {
        let redrawn = changing(plan, &node);
        if !redrawn && !svg(&node) {
            continue;
        }
        drawings.any = true;
        // A role can match the recorder even when the press bubbles to a parent.
        let target = plan.events(&node).any(|event| event == EventKind::Press)
            || crate::plan::first_prop(plan, &node, PropId::AccessibilityRole)
                .is_some_and(|role| fixed_kind(plan, role.expr, widget) != Some(false));
        let in_component = plan
            .arm_path(node.arm)
            .last()
            .is_some_and(|(arm, _)| shared.contains(&arm));
        if target || in_component || under_control(plan, node.parent, node.arm) {
            drawings.fallback |= redrawn || in_component;
            drawings.target |= target;
            drawings.in_control = true;
            drawings.redrawn |= redrawn;
        }
    }
    drawings
}

pub(crate) fn wrap(plan: &Plan, node: &NodesRow, row: String) -> String {
    if !changing(plan, node) {
        return row;
    }
    let tinted = if !plan.facts.templates.is_empty() && fixed_tint(plan, node) {
        "'fixed'"
    } else if crate::mode::style(plan, node, StyleId::TintColor).is_some() {
        "true"
    } else {
        "false"
    };
    format!("$symbolRow({row},{tinted})")
}

pub(crate) const METHODS: &str = concat!(
    "const $art={make(){return document.createElementNS(this.ns,this.tag)},",
    "paint(n){$paintSymbol(n,this.attrs['data-symbol'])}};"
);

pub(crate) fn namespace(ns: &str, node: &NodesRow, deferred: bool) -> String {
    let methods = pick(
        deferred && node.node_type == NodeType::Image as u8,
        ",...$art",
    );
    format!(",ns:{}{methods}", quote(ns))
}

pub(crate) fn symbol_name(s: &str) -> Option<&str> {
    s.strip_prefix("symbol:")
        .or_else(|| exact_kernel_style::generated::symbol_role(s).map(|_| s))
}

/// Only declared portable art reaches data-symbol. A live string selects an
/// entry or takes the normal guarded browser URL path.
pub(crate) fn runtime(plan: &Plan, deferred: bool) -> String {
    let mut sources = BTreeMap::new();
    let mut masks = false;
    let keys = plan
        .icons
        .iter()
        .map(|icon| plan.str(icon.name))
        .chain(plan.strings.iter().filter_map(symbol_name));
    let symbols = keys.map(|name| format!("symbol:{name}"));
    // A choice beside a template can build a symbol name that is no literal of the app.
    let mut built = BTreeSet::new();
    let mut fixed = false;
    if !plan.facts.templates.is_empty() {
        for (_, node) in plan.view_nodes() {
            if node.node_type == NodeType::Image as u8 {
                if let Some(b) = crate::plan::first_prop(plan, &node, PropId::ImageSource) {
                    let mut sources = Sources::of(plan, &node, b.expr);
                    fixed |= (sources.template || sources.open) && fixed_tint(plan, &node);
                    built.append(&mut sources.symbols);
                }
            }
        }
    }
    let templates = plan.facts.templates.keys().cloned();
    for source in symbols.chain(templates).chain(built) {
        if let Ok(art) = symbol(plan, &source) {
            masks |= art.mask.is_some();
            let mut row = vec![art.view_box, art.content];
            row.extend(art.mask.map(|(_, mask)| mask));
            sources.insert(source, row);
        }
    }
    // A row that switches back to a path must clear its previous image mask.
    let mask = if masks { "mask:src[2]||'none'," } else { "" };
    let urls = serde_json::to_string(&sources).unwrap();
    // The helper prefixes a symbol row's key because the keyed writer must replace an HTML
    // image when its namespace changes. It ships as written, so the reason stays here.
    format!(
        "const $symbols={};{}{}",
        crate::sanitize::escape_inline_script(&urls),
        pick(
            fixed,
            format!("const $templateInk={};", quote(TEMPLATE_INK))
        ),
        include_str!("symbol.js")
            .replace(
                "/*ink*/",
                pick(
                    fixed,
                    "tinted==='fixed'&&src[1].endsWith($templateInk)?$templateInk:"
                )
            )
            .replace("/*mask*/", mask)
            .replace("/*methods*/", pick(deferred, "Object.assign(row,$art);"))
    )
}
