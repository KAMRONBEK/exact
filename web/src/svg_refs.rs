//! What the `url(#id)` or the `href="#id"` of a drawing means.
//!
//! A browser takes the first element of the document with the id. A component or a row that draws
//! its own gradient has the same id in each copy, so a copy publishes an id of its own and its
//! references follow. A reference means the nearest definition around it.
use crate::expr::Scope;
use crate::plan::Plan;
use crate::projection::props::{self, idref};
use crate::resource::quote;
use cssparser::{Parser, ParserInput, ToCss, Token};
use exact_kernel_style::{NodeType, PropId, StyleId};
use exact_plan::{ArmsId, BindingKind, BindingsRow, NodesId, RegionKind, Value};
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(crate) struct Definitions {
    /// The elements inside an `svg` with a literal id, by that id.
    named: BTreeMap<String, Vec<Place>>,
    /// The site whose number stands in the id of a copy. The branches of one choice share it.
    leaders: BTreeMap<usize, usize>,
    /// The leaders that a reference means and that can show beside an earlier element with the id.
    copies: BTreeSet<usize>,
    /// The ids that an element outside a drawing has too.
    shared: BTreeSet<String>,
    /// Each id that a `clip-path` names, and whether it means a `clipPath` in every place.
    clips: BTreeMap<String, bool>,
    /// A reference can name a local definition, even if a condition hides it.
    local_references: bool,
    /// [`rows`], which reads every reference.
    rows: OnceCell<bool>,
}

/// An element, with the elements and the arms around it from the outside in.
struct Place {
    site: usize,
    nodes: Vec<NodesId>,
    arms: Vec<ArmsId>,
}

impl Place {
    fn new(plan: &Plan, site: usize) -> Self {
        let node = plan.node(NodesId(site as u32));
        let around = crate::mode::parent(plan, &node);
        let mut nodes: Vec<_> = crate::mode::ancestry(plan, around).collect();
        nodes.reverse();
        let arms = idref::arms(plan, site);
        Self { site, nodes, arms }
    }
}

fn definitions<'a>(plan: &'a Plan) -> &'a Definitions {
    plan.facts.svg_definitions.get_or_init(|| find(plan))
}

fn drawn(plan: &Plan, site: usize) -> bool {
    NodeType::from_wire(plan.node(NodesId(site as u32)).node_type)
        .is_some_and(NodeType::is_svg_element)
}

fn find(plan: &Plan) -> Definitions {
    let mut sites = BTreeMap::<_, Vec<_>>::new();
    for site in 0..plan.nodes.len() {
        if let Some(name) = props::literal(plan, site, PropId::Id) {
            sites.entry(name).or_default().push(site);
        }
    }
    let mut copies = BTreeSet::new();
    for sites in sites.values() {
        let mut plain = Vec::new();
        for &site in sites.iter().filter(|&&s| !idref::repeated_site(plan, s)) {
            if drawn(plan, site) && plain.iter().any(|&other| together(plan, other, site)) {
                copies.insert(site);
            } else {
                plain.push(site);
            }
        }
    }
    let mut found = Definitions::default();
    for (name, mut sites) in sites {
        let all = sites.len();
        sites.retain(|&site| drawn(plan, site));
        if !sites.is_empty() {
            if sites.len() < all {
                found.shared.insert(name.clone());
            }
            let places = sites.iter().map(|&site| Place::new(plan, site));
            found.named.insert(name, places.collect());
        }
    }
    if !found.named.is_empty() {
        let mut open = BTreeSet::new();
        for (from, style, name) in references(plan) {
            let near = found.nearest(plan, from, &name);
            if style == Some(StyleId::ClipPath) {
                let is_clip = |&site: &usize| {
                    plan.node(NodesId(site as u32)).node_type == NodeType::SvgClipPath as u8
                };
                let clips = match &near {
                    Ok(sites) => sites.iter().all(is_clip),
                    // The browser can choose any of them.
                    Err(_) => {
                        !found.shared.contains(&name)
                            && (found.named.get(&name)).is_some_and(|places| {
                                places.iter().all(|place| is_clip(&place.site))
                            })
                    }
                };
                *found.clips.entry(name).or_insert(true) &= clips;
            }
            match near {
                Ok(sites) => {
                    for site in &sites {
                        let leader = found.leaders.entry(*site).or_insert(sites[0]);
                        *leader = sites[0].min(*leader);
                    }
                }
                Err(sites) => open.extend(sites),
            }
        }
        let leaders = |sites: BTreeSet<usize>| -> BTreeSet<usize> {
            let leaders = sites.iter().filter_map(|site| found.leaders.get(site));
            leaders.copied().collect()
        };
        found.local_references = !found.leaders.is_empty() || !open.is_empty();
        // The browser still chooses between definitions that come and go around a reference.
        found.copies = &leaders(copies) - &leaders(open);
    }
    found
}

/// Whether two elements outside rows can show at once: no condition chooses between them.
fn together(plan: &Plan, a: usize, b: usize) -> bool {
    let (a, b) = (idref::arms(plan, a), idref::arms(plan, b));
    a.iter()
        .zip(&b)
        .find(|(a, b)| a != b)
        .is_none_or(|(a, b)| plan.arm(*a).region != plan.arm(*b).region)
}

fn refers(plan: &Plan, site: usize, b: &BindingsRow) -> bool {
    use StyleId::*;
    match b.kind {
        BindingKind::Style => matches!(
            StyleId::from_bit(b.id.into()),
            Some(Fill | Stroke | MarkerStart | MarkerMid | MarkerEnd | SvgMask | ClipPath | Filter)
        ),
        BindingKind::Prop => b.id == PropId::Href as u16 && drawn(plan, site),
    }
}

/// Every id that a drawing refers to, with the element and the style that do.
fn references(plan: &Plan) -> Vec<(usize, Option<StyleId>, String)> {
    let mut found = Vec::new();
    for (site, node) in plan.nodes.iter().enumerate() {
        for b in crate::plan::bindings(plan, &node).filter(|b| refers(plan, site, b)) {
            let style = (b.kind == BindingKind::Style)
                .then(|| StyleId::from_bit(b.id.into()))
                .flatten();
            let names = names(plan, site, &b).into_iter();
            found.extend(names.map(|name| (site, style, name)));
        }
    }
    found
}

fn names(plan: &Plan, site: usize, b: &BindingsRow) -> Vec<String> {
    let mut names = Vec::new();
    let mut scope = Scope::at_arm(plan, plan.node(NodesId(site as u32)).arm);
    scope.string_choices = true;
    scope.optional_style = true;
    scope.validate_only = true;
    // A value that is not a choice between literals is refused where it is printed.
    let _ = crate::expr::finite(plan, b.expr, &scope, &mut |value| {
        let value = match value {
            Value::Option(Some(value)) => value.as_ref(),
            value => value,
        };
        if let Some(text) = value.as_str() {
            match b.kind {
                BindingKind::Prop => names.extend(text.strip_prefix('#').map(str::to_owned)),
                _ => names.extend(urls(text).into_iter().map(|(_, name)| name)),
            }
        }
        Ok(String::new())
    });
    names
}

impl Definitions {
    /// The definition that `name` means at `from`, with one site for each branch of a choice that
    /// always has it. Otherwise, those that it can mean at different times.
    fn nearest(&self, plan: &Plan, from: usize, name: &str) -> Result<Vec<usize>, Vec<usize>> {
        let Some(places) = self.named.get(name) else {
            return Err(Vec::new());
        };
        let here = Place::new(plan, from);
        let shared = |place: &Place| {
            let nodes = common(&here.nodes, &place.nodes);
            (nodes, common(&here.arms, &place.arms))
        };
        let depth = places.iter().map(shared).max();
        let near: Vec<_> = places
            .iter()
            .filter(|place| Some(shared(place)) == depth)
            .collect();
        let sites = near.iter().map(|place| place.site).collect();
        if depth.is_some_and(|(_, arms)| always(plan, &near, arms)) {
            return Ok(sites);
        }
        // One that a condition or another row holds is not always there.
        let held = near.iter().any(|place| !here.arms.starts_with(&place.arms));
        // The callers of a shared component can stand anywhere in the document.
        let apart = depth.is_some_and(|(nodes, _)| nodes == 0);
        if held || apart && body(plan, &here.arms) {
            return Err(sites);
        }
        let before = sites.iter().rfind(|&&site| site < from);
        Ok(before.or(sites.first()).into_iter().copied().collect())
    }
}

/// Whether exactly one of the places, which share `depth` arms, shows at any time.
fn always(plan: &Plan, places: &[&Place], depth: usize) -> bool {
    let Some(&arm) = places.first().and_then(|place| place.arms.get(depth)) else {
        return places.len() == 1;
    };
    let id = plan.arm(arm).region;
    let region = plan.region(id);
    let within = |place: &&Place| {
        let arm = place.arms.get(depth);
        arm.is_some_and(|arm| plan.arm(*arm).region == id)
    };
    region.kind != RegionKind::Each
        && region.arms.iter().count() == 2
        && places.iter().all(within)
        && region.arms.iter().all(|arm| {
            let held = |place: &&&Place| place.arms.get(depth) == Some(&arm);
            let held: Vec<_> = places.iter().filter(held).copied().collect();
            !held.is_empty() && always(plan, &held, depth + 1)
        })
}

fn common<T: PartialEq>(a: &[T], b: &[T]) -> usize {
    a.iter().zip(b).take_while(|(a, b)| a == b).count()
}

fn body(plan: &Plan, arms: &[ArmsId]) -> bool {
    let root = arms.first();
    root.is_some_and(|&arm| {
        plan.fill_call(arm).is_some() || plan.component_defs.iter().any(|def| def.arm == arm)
    })
}

/// `clip-path: url(#name)`, which has to mean a `clipPath` with that literal id.
pub(crate) fn clip(plan: &Plan, name: &str) -> Result<String, String> {
    if definitions(plan).clips.get(name) == Some(&true) {
        return Ok(url(name));
    }
    Err(format!(
        "clip-path names {name:?}, but the nearest element with that id is not a clipPath. Give one clipPath that literal id."
    ))
}

/// Whether rows give this element of a drawing an id each.
fn in_rows(plan: &Plan, site: usize) -> bool {
    drawn(plan, site) && idref::repeated_site(plan, site)
}

/// Whether a drawing refers to this element.
pub(crate) fn referred(plan: &Plan, site: usize) -> bool {
    definitions(plan).leaders.contains_key(&site)
}

/// Whether a drawing refers to one of several definitions with the id of `site`, so that the
/// authored id alone does not tell them apart.
pub(crate) fn one_of_several(plan: &Plan, site: usize) -> bool {
    referred(plan, site)
        && props::literal(plan, site, PropId::Id)
            .is_some_and(|name| definitions(plan).named[&name].len() > 1)
}

/// Whether a copy outside rows publishes an id of its own.
pub(crate) fn copies(plan: &Plan) -> bool {
    !definitions(plan).copies.is_empty()
}

/// A light DOM mount gives even a single drawing its own ids.
pub(crate) fn local_references(plan: &Plan) -> bool {
    definitions(plan).local_references
}

/// The sheet that several light DOM mounts share, with a custom property in place of each URL of a
/// local definition, and the JavaScript that gives the mount `r` its own value for each.
pub(crate) fn shared_sheet(plan: &Plan, css: &str) -> (String, String) {
    let (mut sheet, mut names) = (String::new(), Vec::new());
    let mut end = 0;
    let local = &definitions(plan).named;
    for (range, name) in urls(css) {
        if !local.contains_key(&name) {
            continue;
        }
        let index = names.iter().position(|n| *n == name).unwrap_or_else(|| {
            names.push(name);
            names.len() - 1
        });
        sheet.push_str(&css[end..range.start]);
        sheet.push_str(&format!("var(--exact-url-{index})"));
        end = range.end;
    }
    sheet.push_str(&css[end..]);
    let values = crate::control_emission::optional(!names.is_empty(), || {
        let names: Vec<_> = names.iter().map(|name| quote(name)).collect();
        format!(
            "[{}].forEach((id,n)=>{{const name='--exact-url-'+n,url=__url(id);\
             if(r.style.getPropertyValue(name)!==url)r.style.setProperty(name,url);}});\n",
            names.join(",")
        )
    });
    (sheet, values)
}

/// Whether a drawing refers to a definition that each row has.
pub(crate) fn rows(plan: &Plan) -> bool {
    let definitions = definitions(plan);
    let named = || {
        references(plan).iter().any(|(from, _, name)| {
            let target = definitions.nearest(plan, *from, name);
            target.is_ok_and(|sites| in_rows(plan, sites[0]))
        })
    };
    !definitions.named.is_empty() && *definitions.rows.get_or_init(named)
}

/// The id of a copy outside rows. A copy in a row takes its id from the row.
pub(crate) fn own_id(plan: &Plan, site: usize) -> Option<String> {
    if !drawn(plan, site) {
        return None;
    }
    let leader = leader(plan, site);
    let copy = definitions(plan).copies.contains(&leader);
    let name = copy.then(|| props::literal(plan, site, PropId::Id))?;
    name.map(|name| format!("{name}@{leader}:"))
}

/// The site whose number stands in the published id of `site`.
pub(crate) fn leader(plan: &Plan, site: usize) -> usize {
    let leaders = &definitions(plan).leaders;
    leaders.get(&site).copied().unwrap_or(site)
}

/// Whether a style of `site` means a definition that each row has.
pub(crate) fn follows_row(plan: &Plan, site: usize, b: &BindingsRow) -> bool {
    refers(plan, site, b)
        && plan.repeated(plan.node(NodesId(site as u32)).arm)
        && !definitions(plan).named.is_empty()
        && names(plan, site, b).iter().any(|name| {
            let target = definitions(plan).nearest(plan, site, name);
            target.is_ok_and(|sites| in_rows(plan, sites[0]))
        })
}

/// Each `url(#id)` of a style or a sheet, and where it stands.
fn urls(css: &str) -> Vec<(std::ops::Range<usize>, String)> {
    let mut found = Vec::new();
    if !css.contains('#') {
        return found;
    }
    let mut input = ParserInput::new(css);
    collect_urls(&mut Parser::new(&mut input), &mut found);
    found
}

fn collect_urls(parser: &mut Parser, found: &mut Vec<(std::ops::Range<usize>, String)>) {
    loop {
        let start = parser.position().byte_index();
        let url = match parser.next_including_whitespace() {
            Err(_) => return,
            Ok(Token::UnquotedUrl(url)) => Some(url.to_string()),
            Ok(Token::Function(name)) if name.eq_ignore_ascii_case("url") => parser
                .parse_nested_block(|p| {
                    let url = p.expect_string().map(|url| url.to_string());
                    url.map_err(cssparser::ParseError::<()>::from)
                })
                .ok(),
            Ok(
                Token::Function(_)
                | Token::ParenthesisBlock
                | Token::SquareBracketBlock
                | Token::CurlyBracketBlock,
            ) => {
                let _ = parser.parse_nested_block(|p| {
                    collect_urls(p, found);
                    Ok::<_, cssparser::ParseError<()>>(())
                });
                None
            }
            Ok(_) => None,
        };
        if let Some(name) = url.as_deref().and_then(|url| url.strip_prefix('#')) {
            found.push((start..parser.position().byte_index(), name.to_owned()));
        }
    }
}

/// `css` with each reference to a copy under its published id. `row` gives the text for one that
/// stands in rows.
fn retarget(
    plan: &Plan,
    from: usize,
    css: &str,
    mut row: impl FnMut(&[usize], &str) -> Option<String>,
) -> Option<String> {
    let mut out = String::new();
    let mut end = 0;
    for (range, name) in urls(css) {
        let Ok(sites) = definitions(plan).nearest(plan, from, &name) else {
            continue;
        };
        let url = if in_rows(plan, sites[0]) {
            row(&sites, &name)
        } else {
            own_id(plan, sites[0]).map(|id| url(&id))
        };
        if let Some(url) = url {
            out.push_str(&css[end..range.start]);
            out.push_str(&url);
            end = range.end;
        }
    }
    (end > 0).then(|| out + &css[end..])
}

fn url(id: &str) -> String {
    Token::UnquotedUrl(format!("#{id}").into()).to_css_string()
}

/// Whether a style of `from` means a definition with another published id than the authored one.
pub(crate) fn names_copy(plan: &Plan, from: usize, css: &str) -> bool {
    retarget(plan, from, css, |_, _| Some(String::new())).is_some()
}

/// The styles of a published element. `row` names the copy of a definition in the element's row.
pub(crate) fn published(
    plan: &Plan,
    from: usize,
    css: String,
    mut row: impl FnMut(&[usize], &str) -> Option<String>,
) -> String {
    retarget(plan, from, &css, |sites, name| {
        row(sites, name).map(|id| url(&id))
    })
    .unwrap_or(css)
}

/// A style of the live view as JavaScript.
pub(crate) fn live(plan: &Plan, from: usize, css: &str) -> String {
    let mut keys = Vec::new();
    let css = retarget(plan, from, css, |sites, name| {
        let (id, key) = idref::row_id(plan, from, sites[0], name);
        keys.push(key);
        // The key can hold characters that end a URL without quotes.
        let mut url = Token::QuotedString(format!("#{id}").into()).to_css_string();
        url.pop();
        Some(format!("url({url}\0\")"))
    })
    .unwrap_or_else(|| css.to_owned());
    let mut parts = css.split('\0');
    let mut js = quote(parts.next().unwrap());
    for (key, part) in keys.iter().zip(parts) {
        js.push_str(&format!("+{key}+{}", quote(part)));
    }
    js
}

/// The published `href` of an element of a drawing, when it means a copy.
pub(crate) fn published_href(
    plan: &Plan,
    from: usize,
    href: &str,
    row: impl FnOnce(&[usize], &str) -> Option<String>,
) -> Option<String> {
    let name = href.strip_prefix('#')?;
    let sites = definitions(plan).nearest(plan, from, name).ok()?;
    let id = if in_rows(plan, sites[0]) {
        row(&sites, name)
    } else {
        own_id(plan, sites[0])
    };
    id.map(|id| format!("#{id}"))
}

/// The live `href` of an element of a drawing, when one of its choices means a copy.
pub(crate) fn live_href(
    plan: &Plan,
    from: usize,
    code: exact_plan::Code,
    scope: &Scope,
) -> Option<String> {
    let mut follows = false;
    let mut scope = scope.clone();
    scope.string_choices = true;
    let js = crate::expr::finite(plan, code, &scope, &mut |value| {
        let href = value.as_str().ok_or("href needs text")?;
        let mut key = None;
        let copy = published_href(plan, from, href, |sites, name| {
            let (id, suffix) = idref::row_id(plan, from, sites[0], name);
            key = Some(suffix);
            Some(id)
        });
        follows |= copy.is_some();
        let js = quote(copy.as_deref().unwrap_or(href));
        Ok(key.map_or_else(|| js.clone(), |key| format!("{js}+{key}")))
    });
    js.ok().filter(|_| follows).map(|(js, _)| js)
}

#[cfg(test)]
#[path = "svg_refs_tests.rs"]
mod tests;
