//! Names and specifiers that the bundle of a session actor or of a page answers with staged
//! modules. esbuild takes them as options. Bun's command line has no such option, so the staged
//! modules that use them import them while Bun reads the stage.
use crate::maps::{MapWriter, SourceMap};
use crate::{bundle_error, BuildError};
use oxc_allocator::Allocator;
use oxc_ast::ast::{
    Argument, CallExpression, ExportAllDeclaration, ExportFromDeclaration, Expression,
    ImportDeclaration, ImportExpression, ObjectExpression, ObjectPropertyKind, PropertyKey,
    StaticMemberExpression, StringLiteral,
};
use oxc_ast_visit::{walk, Visit};
use oxc_parser::{Parser, ParserReturn};
use oxc_semantic::SemanticBuilder;
use oxc_span::{SourceType, Span};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// The one property that a page's modules read from a staged module.
const STORAGE: &str = "import.meta.storage";
const STORAGE_LOCAL: &str = "__exact_web_storage";
/// Staged for what the `browser` field of a package sets to `false`. Bun's own answer to such an
/// import has no default export.
pub(super) const EMPTY: &str = "__exact_empty.cjs";

#[derive(Default)]
pub(crate) struct Bindings {
    /// Staged modules. Each export answers the free uses of its name in the other modules.
    pub inject: Vec<&'static str>,
    /// Specifiers, each with the staged module that answers it.
    pub alias: Vec<(&'static str, &'static str)>,
}

impl Bindings {
    pub fn esbuild_args(&self) -> impl Iterator<Item = String> + '_ {
        let alias = self.alias.iter();
        let alias = alias.map(|(from, to)| format!("--alias:{from}=./{to}"));
        alias.chain(self.inject.iter().map(|file| format!("--inject:./{file}")))
    }

    /// Writes the imports into the modules in `stage`. The caller puts the modules back with
    /// [`Linked::restore`], because a later pass checks and bundles them again.
    pub fn link(&self, stage: &Path, hide_browser: bool) -> Result<Linked, BuildError> {
        let mut linked = Linked::default();
        if let Err(error) = self.write(stage, hide_browser, &mut linked) {
            linked.restore()?;
            return Err(error);
        }
        Ok(linked)
    }

    fn write(
        &self,
        stage: &Path,
        hide_browser: bool,
        linked: &mut Linked,
    ) -> Result<(), BuildError> {
        let mut packages = BTreeMap::new();
        if hide_browser {
            linked.hide_browser_entries(stage)?;
        } else {
            packages = TurnedOff::read(stage)?;
            if TurnedOff::any(&packages) {
                fs::write(stage.join(EMPTY), "module.exports = {};\n")?;
            }
        }
        let mut names = BTreeMap::new();
        for &file in &self.inject {
            let text = fs::read_to_string(stage.join(file))?;
            let arena = Allocator::default();
            let parsed = Parser::new(&arena, &text, SourceType::mjs()).parse();
            for entry in &parsed.module_record.local_export_entries {
                if let Some(span) = entry.export_name.span() {
                    // A name that is no identifier has quotes.
                    let name = span.source_text(&text).trim_matches(['\'', '"']);
                    names.insert(name.to_owned(), file);
                }
            }
        }
        let mut files = Vec::new();
        staged(stage, &mut files, &|path| {
            SourceType::from_path(path).is_ok_and(|ty| !ty.is_typescript_definition())
        })?;
        for path in files {
            let rel = path.strip_prefix(stage).expect("a staged path");
            let rel = rel.to_string_lossy().replace('\\', "/");
            if self.inject.contains(&rel.as_str()) {
                continue;
            }
            let text = fs::read_to_string(&path)?;
            let used = |name: &str| text.contains(name.rsplit('.').next().unwrap());
            let dirs = path.ancestors().skip(1);
            let package = dirs.map(|dir| Some((dir, packages.get(dir)?)));
            let package = package.flatten().next();
            if !names.keys().any(|name| used(name))
                && !self.alias.iter().any(|(id, _)| used(id))
                && package.is_none()
            {
                continue;
            }
            let off = |id: &str| package.is_some_and(|(dir, package)| package.has(dir, &path, id));
            match self.rewrite(&path, &rel, &text, &names, &off) {
                Ok(Some((source, map))) => {
                    linked.replace(path, text, source)?;
                    linked.maps.extend(map.map(|map| (rel, map)));
                }
                Ok(None) => {}
                // The stage has every entry of a package, also those that no import reaches.
                Err(error) => {
                    linked.unread.insert(rel, error);
                }
            }
        }
        Ok(())
    }

    fn rewrite(
        &self,
        path: &Path,
        rel: &str,
        text: &str,
        names: &BTreeMap<String, &'static str>,
        off: &dyn Fn(&str) -> bool,
    ) -> Result<Option<(String, Option<SourceMap>)>, BuildError> {
        let up = "../".repeat(rel.matches('/').count());
        let address = |file: &str| match up.as_str() {
            "" => serde_json::json!(format!("./{file}")).to_string(),
            up => serde_json::json!(format!("{up}{file}")).to_string(),
        };
        let arena = Allocator::default();
        let parsed = parse(&arena, path, text);
        if let Some(error) = parsed.diagnostics.first() {
            return Err(bundle_error(format!("{rel}: {error}")));
        }
        let mut uses = Uses {
            alias: &self.alias,
            off,
            storage: names.contains_key(STORAGE),
            found: Vec::new(),
        };
        uses.visit_program(&parsed.program);
        let mut storage = STORAGE_LOCAL.to_owned();
        while text.contains(&storage) {
            storage.push('_');
        }
        let mut edits: Vec<_> = uses
            .found
            .into_iter()
            .map(|(span, to)| {
                let range = span.start as usize..span.end as usize;
                (range, to.map_or_else(|| storage.clone(), &address))
            })
            .collect();
        let mut wanted: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
        for name in free_names(&parsed) {
            if let Some((name, file)) = names.get_key_value(&name) {
                wanted.entry(*file).or_default().insert(name.clone());
            }
        }
        // An import has effect in the whole module, so its place at the end moves no column.
        let module = parsed.program.source_type.is_module();
        let mut imports = String::new();
        if edits.iter().any(|(_, to)| *to == storage) {
            let from = address(names[STORAGE]);
            imports += &format!("\nimport {{ \"{STORAGE}\" as {storage} }} from {from};");
        }
        for (file, names) in wanted {
            let names = names.into_iter().collect::<Vec<_>>().join(", ");
            let from = address(file);
            imports += &match module {
                true => format!("\nimport {{ {names} }} from {from};"),
                false => format!("var {{ {names} }} = require({from});"),
            };
        }
        if edits.is_empty() && imports.is_empty() {
            return Ok(None);
        }
        if !module && !imports.is_empty() {
            // A CommonJS module binds the names before its first statement.
            let program = &parsed.program;
            let after = match (program.directives.last(), &program.hashbang) {
                (Some(directive), _) => {
                    imports.insert(0, ';');
                    directive.span.end
                }
                (None, Some(line)) => {
                    imports.insert(0, '\n');
                    line.span.end
                }
                (None, None) => 0,
            } as usize;
            edits.push((after..after, std::mem::take(&mut imports)));
        }
        edits.sort_by_key(|(range, _)| range.start);
        let mut map = MapWriter::default();
        let mut source = String::with_capacity(text.len() + imports.len());
        let mut at = 0;
        for (range, to) in &edits {
            source += &text[at..range.start];
            source += to;
            map.copy(&text[at..range.start]);
            map.remove(&text[range.clone()]);
            map.insert(to);
            at = range.end;
        }
        source += &text[at..];
        source += &imports;
        let map = (!edits.is_empty()).then(|| {
            map.copy(&text[at..]);
            map.insert(&imports);
            map.finish(rel)
        });
        Ok(Some((source, map)))
    }
}

/// Whether a `package.json` in `stage` makes [`Bindings::link`] write into the modules.
pub(crate) fn turns_off(stage: &Path) -> Result<bool, BuildError> {
    Ok(TurnedOff::any(&TurnedOff::read(stage)?))
}

/// What the `browser` field of a package sets to `false`.
struct TurnedOff {
    names: BTreeSet<String>,
    main: String,
}

impl TurnedOff {
    /// The packages in `stage` with an object in their `browser` field, by their directories. It
    /// holds for the files below, up to the next such package.
    fn read(stage: &Path) -> Result<BTreeMap<PathBuf, Self>, BuildError> {
        let mut files = Vec::new();
        staged(stage, &mut files, &|path| path.ends_with("package.json"))?;
        let mut packages = BTreeMap::new();
        for path in files {
            let package: serde_json::Value =
                serde_json::from_slice(&fs::read(&path)?).unwrap_or_default();
            let Some(entries) = package["browser"].as_object() else {
                continue;
            };
            let off = entries
                .iter()
                .filter(|(_, to)| **to == serde_json::json!(false));
            let off = off.map(|(name, _)| name.trim_start_matches("./").to_owned());
            let main = package["main"].as_str().unwrap_or("index.js");
            packages.insert(
                path.parent().unwrap_or(stage).to_owned(),
                Self {
                    names: off.collect(),
                    main: main.trim_start_matches("./").to_owned(),
                },
            );
        }
        Ok(packages)
    }

    fn any(packages: &BTreeMap<PathBuf, Self>) -> bool {
        packages.values().any(|package| !package.names.is_empty())
    }

    /// Whether `file` of the package in `dir` gets nothing for its import `id`.
    fn has(&self, dir: &Path, file: &Path, id: &str) -> bool {
        if !id.starts_with('.') {
            return self.names.contains(id);
        }
        let Ok(from) = file.parent().unwrap_or(dir).strip_prefix(dir) else {
            return false;
        };
        let mut parts: Vec<_> = from.iter().map(|part| part.to_string_lossy()).collect();
        for part in id.split('/') {
            match part {
                "" | "." => {}
                ".." if parts.pop().is_none() => return false,
                ".." => {}
                part => parts.push(part.into()),
            }
        }
        let name = match parts.is_empty() {
            true => self.main.clone(),
            false => parts.join("/"),
        };
        let ends = ["", ".js", ".json", ".mjs", ".cjs", "/index.js"];
        ends.iter()
            .any(|end| self.names.contains(&format!("{name}{end}")))
    }
}

#[derive(Default)]
pub(crate) struct Linked {
    originals: Vec<(PathBuf, String)>,
    maps: BTreeMap<String, SourceMap>,
    /// Modules whose syntax hides which names they use, with the reason.
    unread: BTreeMap<String, BuildError>,
}

impl Linked {
    fn replace(
        &mut self,
        path: PathBuf,
        original: String,
        source: String,
    ) -> Result<(), BuildError> {
        self.originals.push((path.clone(), original));
        Ok(fs::write(path, source)?)
    }

    /// Makes Bun choose the entry of a package that esbuild chooses for a native bundle. Bun
    /// bundles only for a browser, for Node or for itself.
    fn hide_browser_entries(&mut self, stage: &Path) -> Result<(), BuildError> {
        let mut files = Vec::new();
        staged(stage, &mut files, &|path| path.ends_with("package.json"))?;
        for path in files {
            let text = fs::read_to_string(&path)?;
            let arena = Allocator::default();
            let parsed = Parser::new(&arena, &text, SourceType::mjs()).parse_expression();
            let Ok(Expression::ObjectExpression(package)) = &parsed else {
                continue;
            };
            let mut keys = Vec::new();
            browser_keys(package, true, &mut keys);
            if keys.is_empty() {
                continue;
            }
            // Replace keys in place to keep the order of the other conditions. Work
            // backwards because an escaped key can be longer than its replacement.
            let mut hidden = text.clone();
            for key in keys.into_iter().rev() {
                hidden.replace_range(key.start as usize..key.end as usize, "\"-rowser\"");
            }
            self.replace(path, text, hidden)?;
        }
        Ok(())
    }

    /// Refuses a bundle with an unread module, whose globals would be missing when it runs.
    pub fn check<'a>(
        &mut self,
        mut inputs: impl Iterator<Item = &'a String>,
    ) -> Result<(), BuildError> {
        let unread = inputs.find_map(|path| self.unread.remove(path));
        unread.map_or(Ok(()), Err)
    }

    pub fn restore(&self) -> Result<(), BuildError> {
        for (path, text) in &self.originals {
            fs::write(path, text)?;
        }
        Ok(())
    }

    /// Makes the bundler's map at `path` name the places in the original modules. Each of its
    /// sources starts with `prefix`, the way from the map to the stage.
    pub fn finish_map(&self, path: &Path, prefix: &str) -> Result<(), BuildError> {
        if self.maps.is_empty() {
            return Ok(());
        }
        let map = SourceMap::read(path)?;
        let map = map.through(|source| self.maps.get(source.strip_prefix(prefix)?))?;
        // The original module keeps the name that the bundler gave it.
        let sources = map.sources.iter().map(|source| {
            let own = self.maps.contains_key(source);
            own.then(|| format!("{prefix}{source}"))
                .unwrap_or_else(|| source.clone())
        });
        let sources = sources.collect();
        let map = serde_json::json!(SourceMap { sources, ..map });
        Ok(fs::write(path, map.to_string())?)
    }
}

fn staged(
    dir: &Path,
    files: &mut Vec<PathBuf>,
    wanted: &dyn Fn(&Path) -> bool,
) -> Result<(), BuildError> {
    for entry in fs::read_dir(dir)? {
        let (kind, path) = entry.and_then(|e| Ok((e.file_type()?, e.path())))?;
        if kind.is_dir() {
            staged(&path, files, wanted)?;
        } else if wanted(&path) {
            files.push(path);
        }
    }
    Ok(())
}

/// The `browser` field of a package, and the condition of that name in its `exports` and `imports`.
fn browser_keys(object: &ObjectExpression<'_>, top: bool, keys: &mut Vec<Span>) {
    for property in &object.properties {
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            continue;
        };
        let PropertyKey::StringLiteral(key) = &property.key else {
            continue;
        };
        if key.value == "browser" {
            keys.push(key.span);
        } else if !top || key.value == "exports" || key.value == "imports" {
            conditions(&property.value, keys);
        }
    }
}

fn conditions(value: &Expression<'_>, keys: &mut Vec<Span>) {
    match value {
        Expression::ObjectExpression(object) => browser_keys(object, false, keys),
        Expression::ArrayExpression(list) => {
            let entries = list.elements.iter().filter_map(|e| e.as_expression());
            entries.for_each(|entry| conditions(entry, keys));
        }
        _ => {}
    }
}

fn parse<'a>(arena: &'a Allocator, path: &Path, text: &'a str) -> ParserReturn<'a> {
    let ty = SourceType::from_path(path).unwrap_or_default();
    let parsed = Parser::new(arena, text, ty).parse();
    if parsed.diagnostics.is_empty() || !ty.is_javascript() || ty.is_module() {
        return parsed;
    }
    // Only CommonJS returns from the top level.
    let common = Parser::new(arena, text, SourceType::cjs().with_jsx(ty.is_jsx())).parse();
    if common.diagnostics.is_empty() {
        return common;
    }
    parsed
}

/// The names that the module reads as values and does not declare, except to the type checker.
fn free_names(parsed: &ParserReturn<'_>) -> Vec<String> {
    let semantic = SemanticBuilder::new().build(&parsed.program).semantic;
    let scoping = semantic.scoping();
    let free = scoping.root_unresolved_references().iter();
    let free = free
        .filter(|(_, uses)| uses.iter().any(|&id| scoping.get_reference(id).is_value()))
        .map(|(name, _)| name.to_string());
    let declared = scoping.symbol_ids().filter(|&id| {
        scoping.symbol_flags(id).is_ambient()
            && scoping.symbol_scope_id(id) == scoping.root_scope_id()
            && scoping.get_resolved_references(id).any(|r| r.is_value())
    });
    let declared = declared.map(|id| scoping.symbol_name(id).to_owned());
    free.chain(declared).collect()
}

struct Uses<'b> {
    alias: &'b [(&'static str, &'static str)],
    off: &'b dyn Fn(&str) -> bool,
    storage: bool,
    /// Each place, with the staged module of an alias or nothing for the page's storage.
    found: Vec<(Span, Option<&'static str>)>,
}

impl Uses<'_> {
    fn specifier(&mut self, id: &StringLiteral<'_>) {
        let alias = self.alias.iter().find(|(from, _)| id.value == *from);
        let to = alias.map(|(_, to)| *to);
        let to = to.or_else(|| id.value.as_str().is_some_and(self.off).then_some(EMPTY));
        self.found.extend(to.map(|to| (id.span, Some(to))));
    }
}

impl<'a> Visit<'a> for Uses<'_> {
    fn visit_import_declaration(&mut self, it: &ImportDeclaration<'a>) {
        self.specifier(&it.source);
    }

    fn visit_export_from_declaration(&mut self, it: &ExportFromDeclaration<'a>) {
        self.specifier(&it.source);
    }

    fn visit_export_all_declaration(&mut self, it: &ExportAllDeclaration<'a>) {
        self.specifier(&it.source);
    }

    fn visit_import_expression(&mut self, it: &ImportExpression<'a>) {
        if let Expression::StringLiteral(source) = &it.source {
            self.specifier(source);
        }
        walk::walk_import_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if matches!(&it.callee, Expression::Identifier(callee) if callee.name == "require") {
            if let Some(Argument::StringLiteral(source)) = it.arguments.first() {
                self.specifier(source);
            }
        }
        walk::walk_call_expression(self, it);
    }

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        if self.storage
            && !it.optional
            && it.property.name == "storage"
            && matches!(it.object, Expression::ImportMeta(_))
        {
            self.found.push((it.span, None));
            return;
        }
        walk::walk_static_member_expression(self, it);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_link_leaves_the_originals_for_the_next_check() {
        let dir = tempfile::tempdir().unwrap();
        let stage = dir.path();
        let bindings = Bindings {
            alias: vec![("exact:fetch", "reader.mjs")],
            ..Default::default()
        };
        let package = r#"{"browser":"./browser.js"}"#;
        fs::write(stage.join("package.json"), package).unwrap();
        let good = b"import { fetch } from 'exact:fetch';";
        // Either file can come first in a directory listing, and no link reads the invalid one.
        for (a, b) in [(&good[..], &b"\xff"[..]), (b"\xff", good)] {
            fs::write(stage.join("a.ts"), a).unwrap();
            fs::write(stage.join("b.ts"), b).unwrap();
            assert!(bindings.link(stage, true).is_err());
            assert_eq!(
                fs::read_to_string(stage.join("package.json")).unwrap(),
                package
            );
            assert_eq!(fs::read(stage.join("a.ts")).unwrap(), a);
            assert_eq!(fs::read(stage.join("b.ts")).unwrap(), b);
        }
    }

    #[test]
    fn only_a_bundle_with_the_unread_module_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let bindings = Bindings {
            alias: vec![("exact:fetch", "reader.mjs")],
            ..Default::default()
        };
        fs::write(dir.path().join("a.js"), "import 'exact:fetch'; const x = ;").unwrap();
        let mut linked = bindings.link(dir.path(), false).unwrap();
        linked.check(["b.js".to_owned()].iter()).unwrap();
        let error = linked.check(["a.js".to_owned()].iter()).unwrap_err();
        assert!(error.message.starts_with("a.js: "), "{error}");
    }

    #[test]
    fn a_native_package_hides_browser_conditions_but_keeps_subpaths() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("package.json");
        let package = r##"{
          "\u0062rowser": {"./browser": "./shim.js"},
          "exports": {"./browser": [{"browser": "./b.js", "default": "./d.js"}]},
          "imports": {"#browser": {"browser": "./b.js", "default": "./d.js"}}
        }"##;
        fs::write(&path, package).unwrap();
        let linked = Bindings::default().link(dir.path(), true).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let changed: serde_json::Value = serde_json::from_str(&text).expect(&text);
        assert!(changed.get("browser").is_none());
        for condition in [
            &changed["exports"]["./browser"][0],
            &changed["imports"]["#browser"],
        ] {
            assert!(condition.get("browser").is_none());
            assert_eq!(condition["default"], "./d.js");
        }
        linked.restore().unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), package);
    }
}
