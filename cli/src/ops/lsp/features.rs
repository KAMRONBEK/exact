mod completion;
mod help;
mod palette;
use super::*;
use contract_syntax::{lex_raw, Span};
use serde::Deserialize;

#[derive(Deserialize)]
struct Symbols {
    definitions: Vec<Symbol>,
    references: Vec<Symbol>,
}

#[derive(Deserialize)]
struct Symbol {
    name: String,
    kind: String,
    file: PathBuf,
    line: u32,
    col: u32,
    end_col: u32,
    to: Option<usize>,
    owner: Option<String>,
    component: Option<String>,
    #[serde(rename = "type")]
    ty: Option<String>,
}

impl Symbol {
    fn provider(&self) -> bool {
        matches!(self.kind.as_str(), "provide" | "slot")
    }

    fn site(&self) -> (&Path, u32, u32) {
        (&self.file, self.line, self.col)
    }

    fn offsets(&self, text: &str) -> Option<(usize, usize)> {
        contract::edits::span_byte_range(text, Span::at(self.line, self.col, self.end_col, 0))
    }
}

fn position(p: &Value) -> (Option<u64>, Option<u64>) {
    (p["line"].as_u64(), p["character"].as_u64())
}

impl Server {
    fn action(&self, cwd: &Path, fix: &exact_diag::Fix) -> Option<Value> {
        let exact_diag::Action::Edit { files } = &fix.action else {
            return None;
        };
        if fix.applicability != exact_diag::Applicability::MachineApplicable {
            return None;
        }
        let mut changes = BTreeMap::new();
        for edit in files {
            let file = canonical(&cwd.join(&edit.file))?;
            let text = self.text(&file)?;
            if exact_diag::revision(text.as_bytes()) != edit.revision {
                return None;
            }
            let edits: Vec<_> = edit
                .replacements
                .iter()
                .map(|r| json!({"range":self.range(&text,r.start,r.end),"newText":r.text}))
                .collect();
            changes.insert(self.uri(&file)?, edits);
        }
        Some(json!({"title":fix.title,"kind":"quickfix","edit":{"changes":changes}}))
    }

    pub(super) fn feature(
        &mut self,
        method: &str,
        p: &Value,
        file: &Path,
        cwd: &Path,
    ) -> Option<Value> {
        let live = matches!(
            method,
            "textDocument/rename" | "textDocument/formatting" | "textDocument/codeAction"
        );
        let source = |d: &Buffer| {
            if live {
                d.text.clone()
            } else {
                d.parsed.clone()
            }
        };
        self.compiler
            .set_contract_overlays(self.docs.iter().map(|(path, d)| (path, source(d))));
        self.overlay_design(&self.root(file));
        let result = self.query(method, p, file, cwd);
        if !live {
            self.compiler
                .set_contract_overlays(self.docs.iter().map(|(path, d)| (path, d.text.clone())));
        }
        result
    }

    fn indexed_text<'a>(&'a self, path: &Path) -> Option<std::borrow::Cow<'a, str>> {
        if let Some(text) = self.compiler.contract_overlay(path) {
            Some(text.into())
        } else {
            Some(std::fs::read_to_string(path).ok()?.into())
        }
    }

    fn symbols<'a>(
        &mut self,
        file: &'a Path,
        app: &'a Path,
        hover: bool,
        rename: bool,
    ) -> Option<(&'a Path, Symbols)> {
        let mut root = app;
        loop {
            let graph = if hover {
                self.compiler.editor_symbols_json(root, None)
            } else {
                self.compiler.symbols_json(root, None)
            };
            let graph = match graph {
                Ok(json) => json,
                Err(partial) if !rename => partial.json,
                Err(_) => return None,
            };
            let symbols: Symbols = serde_json::from_str(&graph).ok()?;
            let mut sites = symbols.definitions.iter().chain(&symbols.references);
            if root == file || sites.any(|s| s.file == file) {
                return Some((root, symbols));
            }
            // The app does not use this file, so read it as its own entry.
            root = file;
        }
    }

    fn query(&mut self, method: &str, p: &Value, file: &Path, cwd: &Path) -> Option<Value> {
        match method {
            "textDocument/completion" => return self.complete(file, &p["position"]),
            "textDocument/signatureHelp" => return self.signature(file, &p["position"]),
            _ => {}
        }
        let doc = self.docs.get(file)?;
        if method == "textDocument/codeAction" {
            let requested = &p["range"];
            let actions = doc
                .fixes
                .iter()
                .filter(|(range, _)| {
                    position(&range["start"]) <= position(&requested["end"])
                        && position(&range["end"]) >= position(&requested["start"])
                })
                .filter_map(|(_, fix)| self.action(cwd, fix))
                .collect();
            return Some(Value::Array(actions));
        }
        if method == "textDocument/formatting" {
            let new = self.compiler.format_source(file, &doc.text).ok()?;
            return Some(json!([{"range":self.range(&doc.text,0,doc.text.len()),"newText":new}]));
        }

        let hover = method == "textDocument/hover";
        let rename = method == "textDocument/rename";
        let app = self.root(file);
        let (root, symbols) = self.symbols(file, &app, hover, rename)?;
        let doc = &self.docs[file];
        let location = |s: &Symbol| {
            let text = self.indexed_text(&s.file)?;
            let (start, end) = s.offsets(&text)?;
            Some(json!({"uri":self.uri(&s.file)?,"range":self.range(&text,start,end)}))
        };
        if method == "textDocument/documentSymbol" {
            let mut list = Vec::new();
            for s in symbols.definitions.iter().filter(|s| s.file == file) {
                let kind = match s.kind.as_str() {
                    "component" | "store" => 5,
                    "shape" => 23,
                    "action" | "fn" => 12,
                    "prop" => 7,
                    "field" => 8,
                    _ => 13,
                };
                list.push(json!({"name":s.name,"kind":kind,"location":location(s)?}));
            }
            return Some(Value::Array(list));
        }
        let at = position(&p["position"]);
        let hit = |s: &Symbol| {
            if s.file != file || Some(s.line as u64) != at.0.and_then(|n| n.checked_add(1)) {
                return false;
            }
            if !Arc::ptr_eq(&doc.parsed, &doc.text) && !rename {
                let Some((a, b)) = s.offsets(&doc.parsed) else {
                    return false;
                };
                let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-');
                if doc.text.get(a..b) != doc.parsed.get(a..b)
                    || doc.text[..a].ends_with(word)
                    || doc.text[b..].starts_with(word)
                {
                    return false;
                }
            }
            location(s).is_some_and(|loc| {
                position(&loc["range"]["start"]) <= at && at < position(&loc["range"]["end"])
            })
        };
        // A bare provider both names the binding and reads its value.
        // Follow the read as in an explicit `count = count` binding.
        let declaration = symbols.definitions.iter().position(hit);
        let index = declaration
            .filter(|&i| !symbols.definitions[i].provider())
            .or_else(|| symbols.references.iter().find(|s| hit(s))?.to)
            .or(declaration);
        if index.is_none() && (hover || method == "textDocument/definition") {
            return self.vocabulary(file, &p["position"], hover);
        }
        let index = index?;
        let def = symbols.definitions.get(index)?;
        if hover {
            return self.describe(def);
        }
        if method == "textDocument/definition" {
            return location(def);
        }
        let refs = symbols.references.iter().filter(|s| s.to == Some(index));
        if !rename {
            let mut locations: Vec<_> = refs.filter_map(location).collect();
            if p["context"]["includeDeclaration"] == true {
                locations.push(location(def)?);
            }
            return Some(Value::Array(locations));
        }
        // A file outside the app cannot see the app's other uses of an imported name.
        if root != app && def.file != file {
            return None;
        }
        let new = p["newName"].as_str()?;
        if !matches!(lex_raw::scan_raw(new).as_slice(), [t] if t.kind == lex_raw::RawKind::Ident) {
            return None;
        }
        // Preserve the name that children inject when renaming the value.
        let providers: BTreeSet<_> = symbols
            .definitions
            .iter()
            .filter(|s| s.provider() && s.name == def.name)
            .map(Symbol::site)
            .collect();
        let explicit = format!("{} = {new}", def.name);
        let mut edits = BTreeMap::<_, Vec<_>>::new();
        for s in std::iter::once(def).chain(refs) {
            if !s.file.is_absolute() || !check::overlays::contract_path(&s.file) {
                return None;
            }
            edits.entry(&s.file).or_default().push(s);
        }
        // A rejected edit must leave the editor's compiler session untouched.
        let mut draft = contract::CompileSession::new();
        draft.set_contract_overlays(self.docs.iter().map(|(path, d)| (path, d.text.clone())));
        let mut changes = BTreeMap::<_, Vec<_>>::new();
        for (path, sites) in edits {
            let mut text = self.text(path)?.to_string();
            // Keep local aliases when the exported name changes. Decline a
            // rename at the alias itself, whose declaration has no symbol.
            let mut spans = BTreeSet::new();
            for s in sites {
                let (start, end) = s.offsets(&text)?;
                if text.get(start..end)? == def.name {
                    let bare = s.to.is_some() && providers.contains(&s.site());
                    spans.insert((start, end, bare));
                } else if s.to.is_none()
                    || hit(s)
                    || !matches!(def.kind.as_str(), "component" | "store" | "shape")
                {
                    return None;
                }
            }
            for (start, end, bare) in spans.into_iter().rev() {
                let new = if bare { explicit.as_str() } else { new };
                let range = self.range(&text, start, end);
                changes
                    .entry(self.uri(path)?)
                    .or_default()
                    .push(json!({"range":range,"newText":new}));
                text.replace_range(start..end, new);
            }
            draft.set_contract_overlay(path, text);
        }
        // A valid spelling can still capture a reference or collide with another declaration.
        let after: Symbols = serde_json::from_str(&draft.symbols_json(root, None).ok()?).ok()?;
        if after.definitions.get(index)?.name != new
            || after
                .references
                .iter()
                .map(|r| r.to)
                .ne(symbols.references.iter().map(|r| r.to))
        {
            return None;
        }
        Some(json!({"changes":changes}))
    }
}
