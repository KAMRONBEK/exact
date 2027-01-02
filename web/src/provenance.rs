use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};

use contract_syntax::Span;
use exact_diag::{Diagnostic, Range};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Provenance {
    pub version: u32,
    pub inputs_sha256: String,
    /// Each element's declaration, from its first token through its last, children included.
    pub elements: BTreeMap<String, Range>,
}

pub fn why(site: &Path, element: &str) -> Result<Range, String> {
    let bytes = std::fs::read(site.join("provenance.json"))
        .map_err(|e| format!("Cannot read provenance: {e}; build this site with --dev"))?;
    let table: Provenance = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if table.version != 1 {
        return Err("Unsupported provenance version; rebuild this site with --dev".into());
    }
    table
        .elements
        .get(element)
        .cloned()
        .ok_or_else(|| format!("No emitted element at {element}; use its path from the route root"))
}

pub(crate) fn range(map: &contract::SourceMap, node: usize, app: &Path) -> Result<Range, String> {
    let (file, at) = node_span(map, node)?;
    location(map, file, at, app)
}

fn node_span(map: &contract::SourceMap, node: usize) -> Result<(&Path, [u32; 4]), String> {
    let (file, spans) = map
        .node(node)
        .ok_or_else(|| format!("Node {node} has no compiler source range"))?;
    Ok((file, coordinates(spans)))
}

/// The file and line of an element, and the word that opens it there.
pub(crate) fn element<'a>(
    map: &'a contract::SourceMap,
    node: usize,
    app: &Path,
) -> Option<(String, &'a str)> {
    let (file, [line, col, ..]) = node_span(map, node).ok()?;
    let text = source(map, file).ok()?.lines().nth(line as usize - 1)?;
    let text = text.get(col as usize - 1..)?;
    let end = text.find(|c: char| !c.is_alphanumeric() && c != '-');
    let place = format!("{}:{line}", display(file, app).ok()?);
    Some((place, &text[..end.unwrap_or(text.len())]))
}

fn coordinates((first, last): (Span, Span)) -> [u32; 4] {
    [first.line, first.col, last.line, last.end_col]
}

pub(crate) fn span(
    map: &contract::SourceMap,
    (file, at): (&Path, Span),
    app: &Path,
) -> Result<Range, String> {
    location(map, file, coordinates((at, at)), app)
}

pub(crate) fn write(
    map: &contract::SourceMap,
    action: usize,
    pc: usize,
    app: &Path,
) -> Option<Range> {
    let (file, spans) = map.write(((action as u64) << 32) | pc as u64)?;
    location(map, file, coordinates(spans), app).ok()
}

pub(crate) fn declared(
    map: &contract::SourceMap,
    name: &str,
    app: &Path,
) -> Result<Option<Range>, String> {
    map.declared(name).map(|at| span(map, at, app)).transpose()
}

pub(crate) fn binding<'a>(
    map: &'a contract::SourceMap,
    node: usize,
    binding: &exact_plan::BindingsRow,
    app: &Path,
) -> Option<(&'a str, Range)> {
    let (file, span) = map.binding_source(node, binding.kind, binding.id)?;
    let text = source(map, file).ok()?;
    let (start, end) = contract::edits::span_byte_range(text, span)?;
    Some((
        text.get(start..end)?,
        Range::in_text(display(file, app).ok()?, text, start, end),
    ))
}

/// The first line of a declaration, without the colon that opens its block.
pub(crate) fn first_line<'a>(
    map: &'a contract::SourceMap,
    (file, spans): (&Path, (Span, Span)),
    app: &Path,
) -> Option<(&'a str, Range)> {
    let declared = location(map, file, coordinates(spans), app).ok()?;
    let text = source(map, file).ok()?;
    let line = text.get(declared.start..declared.end)?.lines().next()?;
    let line = line.trim_end().trim_end_matches(':');
    let end = declared.start + line.len();
    Some((
        line,
        Range::in_text(declared.file, text, declared.start, end),
    ))
}

pub(crate) fn command(
    map: &contract::SourceMap,
    action: exact_plan::ActionsId,
    pc: usize,
    app: &Path,
) -> Option<Range> {
    span(map, map.command(action, pc)?, app).ok()
}

/// One-based `[line, col, end_line, end_col]` of `file` as bytes, the end exclusive.
pub(crate) fn location(
    map: &contract::SourceMap,
    file: &Path,
    at: [u32; 4],
    app: &Path,
) -> Result<Range, String> {
    let text = source(map, file)?;
    let offset = |line: u32, col: u32| {
        let lines = text
            .split_inclusive('\n')
            .take(line.saturating_sub(1) as usize);
        lines.map(str::len).sum::<usize>() + col.saturating_sub(1) as usize
    };
    let (start, end) = (offset(at[0], at[1]), offset(at[2], at[3]));
    Ok(Range::in_text(display(file, app)?, text, start, end))
}

fn source<'a>(map: &'a contract::SourceMap, file: &Path) -> Result<&'a str, String> {
    map.compiled_sources()
        .find(|(path, _)| *path == file)
        .map(|(_, text)| text)
        .ok_or_else(|| {
            "The source range is outside the compiled source set; recompile the current inputs"
                .into()
        })
}

pub(crate) fn key(file: &Path) -> Cow<'_, str> {
    let name = file.to_string_lossy();
    if cfg!(windows) && name.contains(std::path::MAIN_SEPARATOR) {
        return name.replace(std::path::MAIN_SEPARATOR, "/").into();
    }
    name
}

fn display<'a>(file: &'a Path, app: &Path) -> Result<Cow<'a, str>, String> {
    if file.to_str().is_some_and(|s| s.starts_with("exact:")) {
        return Ok(file.to_string_lossy());
    }
    file.strip_prefix(app.parent().unwrap_or(app))
        .map(key)
        .map_err(|_| format!("Source {} lies outside the app tree", file.display()))
}

/// Each projected document uses the same compiler snapshot for every node.
pub(crate) struct NodeRanges<'a> {
    map: &'a contract::SourceMap,
    files: BTreeMap<&'a Path, Lines<'a>>,
}

impl<'a> NodeRanges<'a> {
    pub(crate) fn new(map: &'a contract::SourceMap) -> Self {
        Self {
            map,
            files: BTreeMap::new(),
        }
    }

    pub(crate) fn range(&mut self, node: usize, app: &Path) -> Result<Range, String> {
        let (file, at) = node_span(self.map, node)?;
        self.at(file, at, app)
    }

    pub(crate) fn binding(
        &mut self,
        node: usize,
        binding: &exact_plan::BindingsRow,
        app: &Path,
    ) -> Option<Range> {
        let (file, span) = self.map.binding_source(node, binding.kind, binding.id)?;
        self.at(file, coordinates((span, span)), app).ok()
    }

    pub(crate) fn resource(&mut self, id: exact_plan::ResourcesId, app: &Path) -> Option<Range> {
        let (file, span) = self.map.resource_source(id)?;
        self.at(file, coordinates((span, span)), app).ok()
    }

    fn at(&mut self, file: &'a Path, at: [u32; 4], app: &Path) -> Result<Range, String> {
        use std::collections::btree_map::Entry;
        let lines = match self.files.entry(file) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => e.insert(Lines::new(source(self.map, file)?)),
        };
        Ok(lines.range(display(file, app)?, at))
    }
}

struct Lines<'a> {
    text: &'a str,
    starts: Vec<usize>,
}

impl<'a> Lines<'a> {
    fn new(text: &'a str) -> Self {
        let starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        Self { text, starts }
    }

    fn range(&self, file: impl Into<String>, [line, col, end_line, end_col]: [u32; 4]) -> Range {
        let start_line = (line.saturating_sub(1) as usize).min(self.starts.len() - 1);
        let base = self.starts[start_line];
        let offset = |line: u32, col: u32| {
            self.starts
                .get(line.saturating_sub(1) as usize)
                .copied()
                .unwrap_or(self.text.len())
                + col.saturating_sub(1) as usize
        };
        // Preserve the diagnostic reader's UTF-8 clamping and character columns
        // without scanning all preceding lines for each endpoint.
        let mut range = Range::in_text(
            file,
            &self.text[base..],
            offset(line, col) - base,
            offset(end_line, end_col).saturating_sub(base),
        );
        range.start += base;
        range.end += base;
        range.line += start_line;
        range
    }
}

/// Read the same plan-bound compiler table installed by the engine's development host.
#[derive(Default)]
pub(crate) struct Selections {
    program: Option<std::sync::Arc<exact_plan::Plan>>,
    // Both walks inspect the selection program. A route can leave out
    // the app module, which changes whether the program needs turns.
    module: crate::app_data::esm::AppModule,
    transactional: std::cell::OnceCell<bool>,
    reached: crate::plan::ReachCache,
    analysis: Arc<crate::plan::Analysis>,
    rows: std::sync::Arc<BTreeMap<usize, serde_json::Map<String, serde_json::Value>>>,
}

impl Selections {
    pub(crate) fn worker(&self) -> impl Fn() -> Self + Send + Sync + use<> {
        let program = self.program.clone();
        let module = self.module.clone();
        let transactional = self.transactional.get().copied();
        let reached = self.reached.clone();
        let analysis = self.analysis.clone();
        let rows = std::sync::Arc::clone(&self.rows);
        move || {
            let t = std::cell::OnceCell::new();
            if let Some(v) = transactional {
                let _ = t.set(v);
            }
            Self {
                program: program.clone(),
                module: module.clone(),
                transactional: t,
                reached: reached.clone(),
                analysis: analysis.clone(),
                rows: std::sync::Arc::clone(&rows),
            }
        }
    }
}

pub(crate) fn site_css(id: exact_kernel_style::StyleId) -> bool {
    use exact_kernel_style::StyleId::*;
    matches!(
        id,
        BoxShadow | PressHaptic | MaskImage | PositionArea | PositionTryFallbacks
    )
}

/// Workers change only the fields a view decides. The source ranges and
/// origins are the same for every document of a publication.
#[derive(Clone, Default)]
pub(crate) struct Site {
    source: Option<Arc<Source>>,
    /// What the emission chose for a site of the inspector. Each worker has a copy of the whole
    /// table, and most of them leave this empty.
    patch: Option<Box<Patch>>,
}

enum Source {
    Node(Node),
    Document(Json),
}

struct Node {
    at: contract::DevelopmentLocation,
    origins: Origins,
    declaration: Option<usize>,
    selections: Json,
    style_css: Json,
}

#[derive(Clone, Default)]
pub(crate) struct Patch {
    pub button_layout: Option<Option<&'static str>>,
    pub tuple: Option<String>,
    pub tokens: Option<Vec<(&'static str, String)>>,
}

impl Site {
    pub fn patch(&mut self) -> &mut Patch {
        self.patch.get_or_insert_default()
    }

    pub fn take_patch(&mut self) -> Patch {
        self.patch
            .take()
            .map_or_else(Patch::default, |patch| *patch)
    }

    pub fn tuple(&self) -> Option<&str> {
        self.patch.as_ref()?.tuple.as_deref()
    }

    fn node(&self) -> Option<&Node> {
        match self.source.as_deref()? {
            Source::Node(node) => Some(node),
            Source::Document(_) => None,
        }
    }

    pub fn has_selections(&self) -> bool {
        self.node().is_some_and(|node| !node.selections.is_null())
    }

    pub fn omitted(&self) -> Option<(&contract::DevelopmentLocation, &Json)> {
        let node = self.node()?;
        (!node.origins.omitted.is_null()).then_some((&node.at, &node.origins.omitted))
    }
}

// Keep the field order of the sorted JSON maps in the inspector script and its digest.
impl Serialize for Site {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        if let Some(Source::Document(document)) = self.source.as_deref() {
            return document.serialize(serializer);
        }
        let node = self.node();
        let (button_layout, tokens) = match &self.patch {
            Some(patch) => (patch.button_layout, patch.tokens.as_deref()),
            None => (None, None),
        };
        if node.is_none() && tokens.is_none() {
            return serializer.serialize_none();
        }
        let mut row = serializer.serialize_map(None)?;
        if let Some(layout) = button_layout {
            row.serialize_entry("button_layout", &layout)?;
        }
        let mut site = serde_json::json!({"tokens":tokens.unwrap_or_default()});
        if let Some(node) = node {
            row.serialize_entry("file", &node.at.path)?;
            row.serialize_entry("origins", &node.origins)?;
            row.serialize_entry("position", &node.at.position)?;
            if !node.selections.is_null() {
                row.serialize_entry("selections", &node.selections)?;
            }
            let [start, end] = node.at.range;
            site["source"] = serde_json::json!({"file":0,"start":start,"end":end});
            if let Some(id) = node.declaration {
                site["declaration"] = id.into();
            }
        }
        row.serialize_entry("site", &site)?;
        if let Some(node) = node.filter(|n| !n.style_css.is_null()) {
            row.serialize_entry("style_css", &node.style_css)?;
        }
        if let Some(tuple) = self.tuple() {
            row.serialize_entry("tuple", tuple)?;
        }
        row.end()
    }
}

pub(crate) fn sites(
    plan: &crate::plan::Plan,
    map: &contract::SourceMap,
    app: &Path,
    session_selection: bool,
) -> Result<(Vec<Site>, Selections), String> {
    #[cfg(test)]
    crate::census::record_visit(&plan.facts.publication_work.selection_tables);
    let table = &{
        let encoded = plan.encode();
        let bytes = map.selection_table(&encoded, app)?;
        exact_style::SelectionTable::read(&bytes, &encoded)?
    };
    let mut document = serde_json::Value::Null;
    for (i, token) in plan.theme.iter().enumerate() {
        let links: Vec<_> = (0..)
            .map_while(|n| table.get(6, ((i as u64) << 32) | n))
            .map(style_range)
            .collect();
        document["tokens"][plan.str(token.name)] = links.into();
    }
    if crate::mode::retained(plan) {
        let count = exact_plan_kernel_helpers::bridge::tuples(plan);
        for (id, token) in plan.theme.iter().enumerate() {
            let tuples = (0..count)
                .filter_map(|n| {
                    let light = table.token_selection(id, n as usize, false)?;
                    let dark = table.token_selection(id, n as usize, true)?;
                    let words = crate::mode::words(plan, n).join(" ");
                    Some((words, serde_json::json!([light, dark])))
                })
                .collect::<serde_json::Map<_, _>>();
            if !tuples.is_empty() {
                document["modes"][plan.str(token.name)] = tuples.into();
            }
        }
    }
    let mut selection_rows: BTreeMap<usize, serde_json::Map<String, serde_json::Value>> =
        BTreeMap::new();
    let mut sites = plan
        .nodes
        .iter()
        .enumerate()
        .map(|(id, node)| {
            if !plan.baked_site(&node) {
                return Ok(Site::default());
            }
            let at = table
                .get(0, id as u64)
                .ok_or("A node has no development site; rebuild the mapped plan")?;
            let css = crate::plan::bindings(plan, &node)
                .filter(|b| b.kind == exact_plan::BindingKind::Style)
                .filter_map(|b| exact_kernel_style::StyleId::from_bit(b.id.into()))
                .filter(|&id| site_css(id))
                .map(|id| (id.name(), crate::projection::styles::css_name(id)))
                .collect::<BTreeMap<_, _>>();
            let node = Node {
                at: at.clone(),
                origins: style_origins(table, map, id),
                declaration: session_selection.then_some(id),
                selections: Json::Null,
                style_css: if css.is_empty() {
                    Json::Null
                } else {
                    serde_json::json!(css)
                },
            };
            Ok(Site {
                source: Some(Arc::new(Source::Node(node))),
                ..Default::default()
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    for key in map.selection_keys() {
        let id = (key >> 32) as usize;
        let Some(source) = sites.get_mut(id).and_then(|s| s.source.as_mut()) else {
            continue;
        };
        let Source::Node(site) = Arc::get_mut(source).expect("workers start after selection")
        else {
            unreachable!("document metadata follows selection");
        };
        let style = exact_kernel_style::StyleId::from_bit(key as u32)
            .ok_or("Unknown style in the selection table. Rebuild the mapped plan")?;
        let record = table.selection(key).ok_or("missing style selection")?;
        site.selections[style.name()] = serde_json::json!({"candidates":record["candidates"]});
        selection_rows
            .entry(id)
            .or_default()
            .insert(style.name().into(), record.clone());
    }
    // Document metadata follows the node ordinals through publication and live edits.
    if session_selection && !plan.component_uses.is_empty() {
        let uses = (0..plan.component_uses.len())
            .map(|id| {
                let at = table
                    .component_use(exact_plan::ComponentUsesId(id as u32))
                    .ok_or("A component use has no source range; rebuild the mapped plan")?;
                Ok::<_, String>(serde_json::json!([at.path, at.range[0], at.range[1]]))
            })
            .collect::<Result<Vec<_>, _>>()?;
        document["uses"] = uses.into();
    }
    if !document.is_null() {
        sites.push(Site {
            source: Some(Arc::new(Source::Document(document))),
            ..Default::default()
        });
    }
    let programs = Selections {
        program: table.selection_program()?.map(std::sync::Arc::new),
        rows: std::sync::Arc::new(selection_rows),
        ..Default::default()
    };
    Ok((sites, programs))
}

/// An input's name within the app directory, which holds every static input.
pub(crate) fn input<'a>(app: &Path, path: &'a Path) -> Result<&'a Path, Box<Diagnostic>> {
    path.strip_prefix(app).map_err(|_| {
        crate::diagnostic::refusal(
            crate::diagnostic::INPUT,
            format!(
                "Static input `{}` is outside the app directory",
                path.display()
            ),
            "Keep this static app's sources inside its directory",
        )
        .into()
    })
}

// The compiler watches providers for every host. The web receipt covers only
// the web adapter and shared declarations (LLP 1172.008.003 D3).
pub(crate) fn web_watches<'a>(
    app: &Path,
    paths: &'a [PathBuf],
) -> impl Iterator<Item = &'a PathBuf> {
    use exact_module_schema::Target;
    let modules = app.join("modules");
    let mut native = BTreeSet::new();
    for root in paths
        .iter()
        .filter(|file| file.ends_with("module.contract"))
        .filter_map(|file| file.parent())
        .filter(|dir| dir.parent() == Some(&modules))
    {
        native.insert(modules.join("Package.resolved"));
        native.insert(root.join("apple"));
        for target in Target::ALL {
            if target != Target::Web {
                native.insert(root.join(target.as_str()));
            }
        }
    }
    paths.iter().filter(move |path| {
        native.is_empty()
            || !path.starts_with(&modules)
            || !path.ancestors().any(|p| native.contains(p))
    })
}

/// Required inputs come from the source list. Absent watch paths in `consulted`
/// (such as missing package designs or uninstalled dependency manifests) supplied
/// no bytes to the build.
pub(crate) fn consulted_input<'a>(
    app: &Path,
    path: &'a Path,
) -> Result<Option<&'a Path>, Box<Diagnostic>> {
    let name = input(app, path)?;
    if matches!(path.try_exists(), Ok(false)) {
        return Ok(None);
    }
    Ok(Some(name))
}

pub(crate) fn read_input(path: &Path, name: &str) -> Result<Vec<u8>, Box<Diagnostic>> {
    std::fs::read(path).map_err(|e| {
        crate::diagnostic::refusal(
            crate::diagnostic::IO,
            format!("Cannot read input {name}: {e}"),
            "Restore the named input",
        )
        .into()
    })
}

#[cfg(test)]
#[path = "provenance_tests.rs"]
mod tests;

fn style_range(s: &contract::DevelopmentLocation) -> serde_json::Value {
    serde_json::json!({"file":s.path,"start":s.range[0],"end":s.range[1],"line":s.position[0],"col":s.position[1],"end_line":s.position[2],"end_col":s.position[3]})
}

#[derive(Serialize)]
struct Origins {
    // A binding has several nested ranges. Only the inspector reads them.
    bindings: Box<serde_json::value::RawValue>,
    #[serde(skip_serializing_if = "Json::is_null")]
    omitted: Json,
    tokens: BTreeMap<String, Json>,
}

fn style_origins(
    table: &exact_style::SelectionTable,
    map: &contract::SourceMap,
    site: usize,
) -> Origins {
    use serde_json::json;
    let mut bindings = json!({});
    let mut omitted = Json::Null;
    for row in map.style_rows(site) {
        let key = ((site as u64) << 32) | row as u64;
        match table.omitted(key) {
            Ok(Some(record)) => {
                omitted[row.name()] = json!({"record":record});
            }
            Err(refused) => {
                omitted[row.name()] = json!({"refused":refused});
            }
            Ok(None) => {}
        }
        let origin = if let Some(s) = table.get(3, key) {
            json!({"kind":"authored","range":style_range(s)})
        } else if let Some(s) = table.get(4, key) {
            json!({"kind":"shared","declaration":style_range(s),"applying":style_range(table.get(7,key).expect("a shared binding has an applying site"))})
        } else if let Some(s) = table.get(5, key) {
            json!({"kind":"component_default","range":style_range(s)})
        } else {
            continue;
        };
        bindings[row.name()] = origin;
    }
    Origins {
        bindings: serde_json::value::to_raw_value(&bindings).unwrap(),
        omitted,
        tokens: BTreeMap::new(),
    }
}

/// Read a compiler decision through the page's expression emitter.
pub(crate) fn selection_expression(
    page: &crate::plan::Plan,
    selections: &mut Selections,
    id: usize,
    scope: &crate::expr::Scope,
) -> Result<Option<String>, String> {
    let Some(records) = selections.rows.get(&id) else {
        return Ok(None);
    };
    let plan = selections
        .program
        .as_deref()
        .ok_or("missing selection program")?;
    let mut projected = crate::plan::Plan::with_facts(plan, selections.analysis.isolated());
    if selections.module == page.facts.app_module {
        projected.facts.app_module = std::mem::take(&mut selections.module);
        projected.facts.transactional = std::mem::take(&mut selections.transactional);
        projected.facts.reached = std::mem::take(&mut selections.reached);
    } else {
        projected.facts.app_module = page.facts.app_module.clone();
    }
    // Both plans start from the compiled plan's derives, and the page's own come after them. A
    // selection can therefore call the page's function for a derive by the same id. These facts
    // decide which arguments that function takes. The record evaluates conditions that the page
    // skips, so its own text leaves `development` off and counts no list steps.
    projected.facts.test_hooks = true;
    projected.facts.joined = crate::routes::joined(page).into();
    projected
        .facts
        .derive_cache
        .set(page.facts.derive_cache.get());
    let derives = crate::derive::Pending::default();
    let mut scope = scope.clone();
    scope.pending_derives = Some(derives.clone());
    let lower = |code: &serde_json::Value| {
        let pair: [u32; 2] = serde_json::from_value(code.clone()).map_err(|e| e.to_string())?;
        crate::expr::lower(
            &projected,
            exact_plan::Code {
                offset: pair[0],
                len: pair[1],
            },
            &scope,
        )
    };
    let mut rows = vec![];
    for (property, record) in records {
        let winner = lower(&record["winner"])?;
        let mut inputs = vec![];
        for i in record["inputs"]
            .as_array()
            .ok_or("missing selection inputs")?
        {
            let value = lower(&i["code"])?;
            let pair: [u32; 2] =
                serde_json::from_value(i["code"].clone()).map_err(|e| e.to_string())?;
            let reads = exact_style::SelectionTable::selection_reads(
                plan,
                exact_plan::Code {
                    offset: pair[0],
                    len: pair[1],
                },
            )?;
            inputs.push(format!(
                "{{kind:{},name:{},value:{value},reads:{}}}",
                serde_json::json!(if i["name"].is_null() {
                    "condition"
                } else {
                    "state"
                }),
                i["name"],
                serde_json::json!(reads)
            ));
        }
        let guards = record["guards"]
            .as_array()
            .ok_or("missing declaration guards; rebuild development sites")?
            .iter()
            .map(&lower)
            .collect::<Result<Vec<_>, _>>()?;
        rows.push(format!(
            "{}:{{winner:{winner},inputs:[{}],guards:[{}]}}",
            serde_json::json!(property),
            inputs.join(","),
            guards.join(",")
        ));
    }
    let helpers = &page.facts.expr_helpers;
    helpers.set(helpers.get().union(projected.facts.expr_helpers.get()));
    selections.module = projected.facts.app_module;
    selections.transactional = projected.facts.transactional;
    selections.reached = projected.facts.reached;
    let mut js = format!("JSON.stringify({{{}}})", rows.join(","));
    let calls = crate::derive::flush_pending_in_js(page, &derives, &js)?;
    // Only calls into the page can charge the inspector for list steps.
    // Workers do not inherit the helper flags of the outlet or other arms.
    let counts_steps = if crate::component_factories::may_split_view(page) {
        calls
            .into_iter()
            .any(|id| crate::derive::list_steps(page, page.derives[id as usize].body))
    } else {
        crate::expr::Helper::ListSteps.needed(page)
    };
    if counts_steps {
        helpers.set(helpers.get().with_uncounted_steps());
        js = format!("$uncounted(()=>{js})");
    }
    Ok(Some(js))
}
