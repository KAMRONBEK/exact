//! Every example in the guides compiles (LLP 1086 D10): each fenced
//! `contract` block in `docs/*.md`, `docs/recipes/*.md` (LLP 1116 D3),
//! `game/recipes/*.md` and `README.md` compiles with no errors. Examples in the
//! README, recipes and start-here guides compile without warnings. Each
//! `contract-test` block parses. A deliberately partial block is fenced
//! `text`. A `forma` block is checked as a design, and is the design of
//! the `contract` blocks after it in its section (LLP 1121 D2). Every
//! failure is reported in one run. Starter patterns compile too
//! (`docs/patterns/<name>/`, LLP 1116.001 D3), and the async lane
//! verifies an app `exact new` made, untouched and with each pattern
//! written into it.

use crate::scratch::Scratch;
use crate::source::{boxed, Read};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

#[derive(Clone)]
struct Companion {
    line: usize,
    body: String,
}

pub(crate) const ENTRY: &str = "app.contract";

/// One fenced block: its document, the line of its opening fence, its info
/// string, its body, and the nearest `contract` block before it in the same
/// section (the one a `ts` block's types come from).
pub(crate) struct Block {
    pub(crate) doc: PathBuf,
    pub(crate) line: usize,
    pub(crate) info: String,
    pub(crate) body: String,
    pub(crate) contract: Option<String>,
    /// The nearest `forma` block before it in the same section: the app's
    /// design (`app.forma`, LLP 1121 D2), which a `contract` block names.
    pub(crate) design: Option<String>,
    /// The `<!-- check: … -->` marker on the line before the fence, if any:
    /// `app`, `route <name>` or `file`. Marked blocks are parts of one app
    /// and are compiled assembled, not one by one.
    pub(crate) check: Option<String>,
    /// Companion files shown before this block in the same section, with the
    /// path after the fence language (for example, `contract feature/ui.contract`).
    files: BTreeMap<PathBuf, Companion>,
}

impl Block {
    pub(crate) fn at(&self) -> String {
        self.at_line(self.line)
    }

    fn at_line(&self, line: usize) -> String {
        format!("{}:{line}", self.doc.display())
    }

    fn at_diagnostic(&self, dir: &Path, diagnostic: &contract::CompileError) -> String {
        // The compiler may report a canonical path even when the fixture is under a symlink.
        let canonical = dir.canonicalize().unwrap();
        let fence = diagnostic
            .file
            .as_deref()
            .map(|path| {
                path.strip_prefix(dir)
                    .or_else(|_| path.strip_prefix(&canonical))
                    .unwrap_or(path)
            })
            .filter(|path| *path != Path::new(ENTRY))
            .and_then(|path| self.files.get(path))
            .map_or(self.line, |file| file.line);
        self.at_line(fence + diagnostic.span.line as usize)
    }

    pub(crate) fn write_files(&self, dir: &Path, generated: &[&Path]) -> Vec<String> {
        let entry = Path::new(ENTRY);
        debug_assert!(generated.contains(&entry));
        // The selected Contract supplies the entry even if an earlier fence names it.
        let companions = self
            .files
            .iter()
            .filter(|(name, _)| name.as_path() != entry);
        let mut failures = Vec::new();
        for (name, file) in companions.clone() {
            let at = self.at_line(file.line);
            for parent in name.ancestors().skip(1).filter(|path| *path != entry) {
                if let Some(other) = self.files.get(parent) {
                    failures.push(format!(
                        "{at}: companion file `{}` conflicts with companion file `{}` at {}",
                        name.display(),
                        parent.display(),
                        self.at_line(other.line)
                    ));
                }
            }
            for path in generated {
                if name.starts_with(path) || path.starts_with(name) {
                    failures.push(format!(
                        "{at}: companion file `{}` conflicts with fixture file `{}`",
                        name.display(),
                        path.display()
                    ));
                }
            }
        }
        if failures.is_empty() {
            for (name, file) in companions {
                if let Err(error) = write_fixture_file(dir, name, file.body.as_bytes()) {
                    failures.push(format!(
                        "{}: could not write companion file `{}`: {error}",
                        self.at_line(file.line),
                        name.display()
                    ));
                }
            }
        }
        failures
    }

    pub(crate) fn write_generated(
        &self,
        dir: &Path,
        name: &Path,
        body: &[u8],
    ) -> Result<(), String> {
        write_fixture_file(dir, name, body).map_err(|error| {
            format!(
                "{}: could not write fixture file `{}`: {error}",
                self.at(),
                name.display()
            )
        })
    }
}

fn write_fixture_file(dir: &Path, name: &Path, body: &[u8]) -> std::io::Result<()> {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(path, body)
}

fn companion_path(name: &str) -> Option<PathBuf> {
    let path = Path::new(name);
    let path = path.strip_prefix(".").unwrap_or(path);
    if path.as_os_str().is_empty() || !path.components().all(|c| matches!(c, Component::Normal(_)))
    {
        return None;
    }
    // Pushing a component on its own can reinterpret it as a Windows drive prefix.
    Some(path.to_path_buf())
}

/// `README.md`, `docs/*.md` and the recipes in `docs/recipes` and `game/recipes`.
pub(crate) fn documents() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut docs: Vec<PathBuf> = ["docs", "docs/recipes", "game/recipes"]
        .iter()
        .flat_map(|dir| std::fs::read_dir(root.join(dir)).unwrap())
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "md"))
        .collect();
    docs.sort();
    docs.insert(0, root.join("README.md"));
    docs
}

/// Whether a document's examples are ones a builder copies into an app:
/// `README.md`'s, a recipe's and the start-here guides'.
fn copied(doc: &Path) -> bool {
    doc == Path::new("README.md")
        || doc.parent().is_some_and(|dir| dir.ends_with("recipes"))
        || doc
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("start-here"))
}

/// The fenced blocks of every document, in order. A heading outside a fence
/// ends a section, so a `ts` block never pairs with an earlier section's
/// Contract. A `ts` block after a split app's marked blocks pairs with the
/// app they assemble, not with the last fragment.
pub(crate) fn blocks() -> (Vec<Block>, Vec<String>) {
    let mut out = Vec::new();
    let mut failures = Vec::new();
    for doc in documents() {
        let text = std::fs::read_to_string(&doc).unwrap();
        let shown = doc
            .strip_prefix(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .unwrap_or(&doc);
        collect_blocks(shown, &text, &mut out, &mut failures);
    }
    (out, failures)
}

fn collect_blocks(doc: &Path, text: &str, out: &mut Vec<Block>, failures: &mut Vec<String>) {
    let mut open: Option<(usize, String, String)> = None;
    let mut contract: Option<String> = None;
    let mut design: Option<String> = None;
    let mut marker: Option<String> = None;
    let mut pending: Option<String> = None;
    let mut files = BTreeMap::new();
    let mut split: Vec<(String, String)> = Vec::new();
    let mut after_split = false;
    for (index, line) in text.lines().enumerate() {
        match &mut open {
            Some((start, info, body)) => {
                if line.trim() == "```" {
                    let mut block = Block {
                        doc: doc.to_path_buf(),
                        line: *start,
                        info: std::mem::take(info),
                        body: std::mem::take(body),
                        contract: contract.clone(),
                        design: design.clone(),
                        check: pending.take(),
                        files: files.clone(),
                    };
                    if let Some(("contract" | "ts" | "json", name)) =
                        block.info.split_once(char::is_whitespace)
                    {
                        let name = name.trim();
                        if let Some(path) = companion_path(name) {
                            files.insert(
                                path,
                                Companion {
                                    line: block.line,
                                    body: block.body.clone(),
                                },
                            );
                        } else {
                            failures.push(format!(
                                "{}: companion file name `{name}` must stay relative inside the fixture",
                                block.at()
                            ));
                        }
                    }
                    if block.info == "ts" && after_split {
                        let parts: Vec<(&str, &str)> = split
                            .iter()
                            .map(|(c, b)| (c.as_str(), b.as_str()))
                            .collect();
                        block.contract = Some(assemble(&parts).0);
                    }
                    if block.info == "forma" {
                        design = Some(block.body.clone());
                    }
                    if block.info == "contract" {
                        contract = Some(block.body.clone());
                        after_split = block.check.is_some();
                        if let Some(check) = &block.check {
                            split.push((check.clone(), block.body.clone()));
                        }
                    }
                    out.push(block);
                    open = None;
                } else {
                    body.push_str(line);
                    body.push('\n');
                }
            }
            None => {
                if let Some(info) = line.strip_prefix("```") {
                    pending = marker.take();
                    open = Some((index + 1, info.trim().to_string(), String::new()));
                } else {
                    marker = line
                        .trim()
                        .strip_prefix("<!-- check:")
                        .and_then(|rest| rest.strip_suffix("-->"))
                        .map(|m| m.trim().to_string());
                    if line.starts_with('#') {
                        contract = None;
                        design = None;
                        files.clear();
                        after_split = false;
                    }
                }
            }
        }
    }
    if let Some((line, ..)) = open {
        failures.push(format!("{}:{line}: unclosed fence", doc.display()));
    }
}

#[test]
fn companion_fences_keep_the_latest_file_and_its_diagnostic_location() {
    let text = r#"```contract ./feature/ui.contract
first version
```
```json ../escape.json
{}
```
```ts /outside.ts
export {};
```
```contract feature/ui.contract
component Feature
  view
    text "new version" width=100
```
```contract app.contract
an earlier entry
```
```contract
use Feature from "./feature/ui.contract"
component App
  view
    Feature()
```
"#;
    let mut blocks = Vec::new();
    let mut failures = Vec::new();
    collect_blocks(Path::new("example.md"), text, &mut blocks, &mut failures);
    assert_eq!(
        failures,
        [
            "example.md:4: companion file name `../escape.json` must stay relative inside the fixture",
            "example.md:7: companion file name `/outside.ts` must stay relative inside the fixture",
        ]
    );
    let app = blocks.last().unwrap();
    assert_eq!(app.files.len(), 2);
    let dir = Scratch::new(format!("exact-companion-fences-{}", std::process::id()));
    let entry = dir.join(ENTRY);
    let entry_path = Path::new(ENTRY);
    assert!(app.write_files(&dir, &[entry_path]).is_empty());
    assert!(!entry.exists());
    app.write_generated(&dir, entry_path, app.body.as_bytes())
        .unwrap();
    let (result, warnings) = contract::compile_path_all_warned(&entry, false);
    result.unwrap();
    let warning = warnings
        .iter()
        .find(|e| e.id == "lower-text-px-width")
        .unwrap();
    assert_eq!(app.at_diagnostic(&dir, warning), "example.md:13");

    let companion = dir.join("feature/ui.contract");
    let broken = std::fs::read_to_string(&companion)
        .unwrap()
        .replace("width=100", "width=true");
    std::fs::write(companion, broken).unwrap();
    let Err(errors) = contract::compile_path_all(&entry, false) else {
        panic!("invalid companion compiled");
    };
    assert_eq!(errors[0].id, "lower-attr-value");
    assert_eq!(app.at_diagnostic(&dir, &errors[0]), "example.md:13");
}

#[test]
fn conflicting_companion_paths_report_every_conflict() {
    let text = r#"```ts feature.ts
export {};
```
```ts feature.ts/./data.ts
export {};
```
```ts other.ts/data.ts
export {};
```
```ts other.ts
export {};
```
```ts app.ts/data.ts
export {};
```
```ts app.contract.d.ts
export {};
```
```json assets
{}
```
```contract
component App
  view
    text "ok"
```
"#;
    let mut blocks = Vec::new();
    let mut failures = Vec::new();
    collect_blocks(Path::new("example.md"), text, &mut blocks, &mut failures);
    assert!(failures.is_empty(), "{failures:?}");
    let dir = Scratch::new(format!("exact-companion-conflict-{}", std::process::id()));
    let generated = [ENTRY, "app.ts", "app.contract.d.ts", "assets/icon.svg"].map(Path::new);
    let errors = blocks.last().unwrap().write_files(&dir, &generated);
    assert_eq!(
        errors,
        [
            "example.md:16: companion file `app.contract.d.ts` conflicts with fixture file `app.contract.d.ts`",
            "example.md:13: companion file `app.ts/data.ts` conflicts with fixture file `app.ts`",
            "example.md:19: companion file `assets` conflicts with fixture file `assets/icon.svg`",
            "example.md:4: companion file `feature.ts/./data.ts` conflicts with companion file `feature.ts` at example.md:1",
            "example.md:7: companion file `other.ts/data.ts` conflicts with companion file `other.ts` at example.md:10",
        ]
    );
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
}

#[test]
fn the_paging_columns_recipe_ignores_leave_and_loads_until_the_last_page() {
    use exact_kernel::{Kernel, Offer};
    use exact_plan::Value;
    use exact_runner::{Event, Runner};

    let source = blocks()
        .0
        .into_iter()
        .find(|block| {
            block.doc.ends_with("recipes/responsive-columns.md")
                && block.info == "contract"
                && block.body.starts_with("component Feed\n")
        })
        .expect("paging columns example")
        .body;
    let mut runner = Runner::boot(
        contract::compile(&source).unwrap(),
        boxed(()),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    runner
        .act(
            "loadMore",
            vec![Value::record(vec![Value::Bool(false), Value::Number(0.0)])],
        )
        .unwrap();
    let cards = |count| Value::list((0..count).map(|n| Value::Number(n as f64)).collect());
    assert_eq!(runner.slot("cards"), Some(&cards(3)));
    for count in [6, 9, 12] {
        let root = runner.kernel().roots()[0];
        runner
            .kernel_mut()
            .compute_layout(root, Offer::definite(390.0, 844.0))
            .unwrap();
        let due = runner.intersect_due();
        assert_eq!(due.len(), 1, "one marker after all columns");
        let entry = &due[0];
        assert!(entry.is_intersecting);
        assert!(runner.intersect_delivered(entry));
        runner
            .dispatch(
                entry.view,
                Event::Intersect {
                    is_intersecting: entry.is_intersecting,
                    intersection_ratio: entry.intersection_ratio,
                },
            )
            .unwrap();
        assert_eq!(runner.slot("cards"), Some(&cards(count)));
    }
    assert!(runner.intersect_due().is_empty());
    assert!(runner.kernel().find_by_test_id("load-more").is_empty());
}

#[test]
fn the_long_list_recipe_appends_pages_and_stops_at_the_last() {
    use exact_kernel::Kernel;
    use exact_plan::Value;
    use exact_runner::{DataError, DataSource, Runner};

    struct Pager(usize);
    impl DataSource for Pager {
        fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
            match source {
                "loadCatalog" => Ok(Value::record(vec![
                    Value::list(
                        (0..self.0 * 10)
                            .map(|row| {
                                Value::record(vec![
                                    Value::str(&(row * 2 + 1).to_string()),
                                    Value::list(
                                        (row * 2 + 1..=row * 2 + 2)
                                            .map(|id| {
                                                Value::record(vec![
                                                    Value::str(&id.to_string()),
                                                    Value::str(&format!("Product {id}")),
                                                ])
                                            })
                                            .collect(),
                                    ),
                                ])
                            })
                            .collect(),
                    ),
                    Value::Bool(self.0 < 3),
                ])),
                "nextPage" => {
                    self.0 += 1;
                    Ok(Value::record(vec![Value::Bool(true)]))
                }
                _ => Err(DataError::UnknownSource(source.into())),
            }
        }
    }
    let source = blocks()
        .0
        .into_iter()
        .find(|b| b.doc.ends_with("recipes/long-lists.md") && b.info == "contract")
        .expect("long list example")
        .body;
    let mut runner = Runner::boot(
        contract::compile(&source).unwrap(),
        boxed(Pager(1)),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    assert_eq!(runner.collections()[0].count, 10);
    for pages in [2, 3, 3] {
        runner.act("loadMore", vec![]).unwrap();
        assert_eq!(runner.source::<Pager>().0, pages);
        assert_eq!(runner.collections()[0].count, pages * 10);
    }
}

#[test]
fn every_contract_example_in_the_guides_compiles_and_every_test_parses() {
    let root = Scratch::new(format!("exact-docs-{}", std::process::id()));
    let packages = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages");
    for (name, from, files) in [
        (
            "@exact/app-icon",
            "app-icon",
            &["package.json", "exact.json", "apple/exact.json"][..],
        ),
        (
            "@exact/model-viewer",
            "model-viewer",
            &["package.json", "exact.json"][..],
        ),
        (
            "@exact/in-app-browser",
            "in-app-browser",
            &[
                "package.json",
                "exact.json",
                "apple/exact.json",
                "android/exact.json",
                "web/exact.json",
            ][..],
        ),
        (
            "@fixture/camera-calibration",
            "fixtures/camera-calibration",
            &[
                "package.json",
                "exact.json",
                "apple/exact.json",
                "android/exact.json",
            ][..],
        ),
    ] {
        let package = root.join("node_modules").join(name);
        for file in files {
            std::fs::create_dir_all(package.join(file).parent().unwrap()).unwrap();
            std::fs::copy(packages.join(from).join(file), package.join(file)).unwrap();
        }
    }
    let (mut compiled, mut parsed) = (0, 0);
    let (blocks, mut failures) = blocks();
    let sound = wav();
    for block in blocks {
        match block.info.as_str() {
            "contract" if block.check.is_some() => {}
            "contract" => {
                compiled += 1;
                // Package lookup reaches the common install above each example.
                let dir = root.join(compiled.to_string());
                std::fs::create_dir(&dir).unwrap();
                let path = dir.join(ENTRY);
                let mut generated = vec![(PathBuf::from(ENTRY), block.body.as_bytes())];
                // A declared sound the example names is a short WAV here
                // (LLP 1096 D1: the compiler reads it).
                for line in block.body.lines() {
                    if let Some(src) = line
                        .strip_prefix("sound \"")
                        .and_then(|r| r.strip_suffix('"'))
                    {
                        generated.push((PathBuf::from(src), sound.as_slice()));
                    }
                }
                // A design shown before it in its section is the app's.
                if let Some(design) = &block.design {
                    generated.push((PathBuf::from("app.forma"), design.as_bytes()));
                    // An icon's SVG the design names is a one-colour
                    // triangle here (the compiler reads it).
                    for src in design.split("svg \"").skip(1) {
                        let file = Path::new("assets").join(src.split('"').next().unwrap());
                        generated.push((file, ICON_SVG.as_bytes()));
                    }
                }
                let paths: Vec<&Path> = generated.iter().map(|(name, _)| name.as_path()).collect();
                let errors = block.write_files(&dir, &paths);
                if !errors.is_empty() {
                    failures.extend(errors);
                    continue;
                }
                let before = failures.len();
                for (name, body) in generated {
                    failures.extend(block.write_generated(&dir, &name, body).err());
                }
                if failures.len() != before {
                    continue;
                }
                if let Err(all) = contract::compile_path_source_all(&path, &block.body, false) {
                    for e in all {
                        failures.push(format!(
                            "{}: [{}] {}",
                            block.at_diagnostic(&dir, &e),
                            e.id,
                            e.message
                        ));
                    }
                }
                // `verify` counts a warning as a problem, so an example a
                // builder copies as written must draw none; information it
                // only says. The reference guides show some warnings on purpose.
                if copied(&block.doc) {
                    let warnings = contract::compile_path_all_warned(&path, false).1;
                    for e in warnings.iter().filter(|w| !contract::information(w)) {
                        failures.push(format!(
                            "{}: [{}] {}",
                            block.at_diagnostic(&dir, e),
                            e.id,
                            e.message
                        ));
                    }
                }
            }
            "forma" => {
                parsed += 1;
                if let Err(all) = exact_forma::check(&block.body, &contract_lower::forma_vocab()) {
                    for d in all {
                        let at = block.at_line(block.line + d.line as usize);
                        failures.push(format!("{at}: [{}] {}", d.id, d.message));
                    }
                }
            }
            "contract-test" => {
                parsed += 1;
                if let Err(e) = contract::tests(&block.body) {
                    failures.push(format!(
                        "{}: [{}] {}",
                        block.at_line(block.line + e.span.line as usize),
                        e.id,
                        e.message
                    ));
                }
            }
            _ => {}
        }
    }
    assert!(compiled > 0 && parsed > 0, "no examples found");
    assert!(
        failures.is_empty(),
        "{} of {compiled} contract and {parsed} contract-test blocks fail; fence a deliberately partial block as `text`:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Blocks marked `<!-- check: app -->`, `<!-- check: route <name> -->` and
/// `<!-- check: file -->` are one app split across a guide (LLP 1115 D7;
/// docs/recipes/navigation-stack.md): the `app` blocks in order, each `route` block in
/// place of the placeholder under `if e.name == "<name>"`, and each `file`
/// block appended. The assembled app compiles with no diagnostics.
#[test]
fn every_split_app_in_the_guides_compiles_assembled() {
    let dir = Scratch::new(format!("exact-docs-app-{}", std::process::id()));
    let path = dir.join("app.contract");
    let mut docs: Vec<(PathBuf, Vec<Block>)> = Vec::new();
    let (blocks, mut failures) = blocks();
    for block in blocks {
        if block.info != "contract" || block.check.is_none() {
            continue;
        }
        match docs.last_mut() {
            Some((doc, list)) if *doc == block.doc => list.push(block),
            _ => docs.push((block.doc.clone(), vec![block])),
        }
    }
    assert!(
        !docs.is_empty(),
        "no split apps found (docs/recipes/navigation-stack.md has one)"
    );
    for (doc, list) in &docs {
        let parts: Vec<(&str, &str)> = list
            .iter()
            .map(|b| (b.check.as_deref().unwrap_or(""), b.body.as_str()))
            .collect();
        let (app, wrong) = assemble(&parts);
        for (i, why) in wrong {
            failures.push(format!("{}: {why}", list[i].at()));
        }
        if let Err(all) = contract::compile_path_source_all(&path, &app, false) {
            let lines: Vec<&str> = app.lines().collect();
            for e in all {
                let at = lines
                    .get(e.span.line.saturating_sub(1) as usize)
                    .copied()
                    .unwrap_or("");
                failures.push(format!(
                    "{} (assembled line {}: `{}`): [{}] {}",
                    doc.display(),
                    e.span.line,
                    at.trim(),
                    e.id,
                    e.message
                ));
            }
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(
        failures.is_empty(),
        "{} failures in assembled guide apps:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// The starter patterns (LLP 1116.001 D3): each directory under
/// `docs/patterns` holding an `app.contract`, by path from the repo root.
pub(crate) fn patterns() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/patterns");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|dir| dir.join("app.contract").is_file())
        .collect();
    dirs.sort();
    dirs
}

/// Every pattern compiles with only its documented diagnostics, and its tests parse.
#[test]
fn every_pattern_compiles_with_expected_diagnostics_and_its_tests_parse() {
    let mut failures = Vec::new();
    let all = patterns();
    assert!(all.len() >= 5, "docs/patterns has {} patterns", all.len());
    for dir in &all {
        let path = dir.join("app.contract");
        let name = dir.file_name().unwrap().to_string_lossy().to_string();
        let at = |e: &contract::CompileError| {
            format!(
                "{name}/app.contract:{}: [{}] {}",
                e.span.line, e.id, e.message
            )
        };
        if let Err(all) = contract::compile_path_all(&path, false) {
            failures.extend(all.iter().map(at));
        }
        let warnings = contract::compile_path_all_warned(&path, false).1;
        failures.extend(warnings.iter().map(at));
        match std::fs::read_to_string(dir.join("app.test.contract")) {
            Ok(tests) => match contract::tests(&tests) {
                Ok(decls) if decls.is_empty() => {
                    failures.push(format!("{name}/app.test.contract: no tests"))
                }
                Ok(_) => {}
                Err(e) => failures.push(format!(
                    "{name}/app.test.contract:{}: [{}] {}",
                    e.span.line, e.id, e.message
                )),
            },
            Err(e) => failures.push(format!("{name}/app.test.contract: {e}")),
        }
        if !dir.join("app.ts").is_file() {
            failures.push(format!("{name}: no app.ts"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} failures in docs/patterns:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// The app `exact new` makes, untouched, and each pattern, written by `bun
/// exact.mjs pattern <name>` into it, end `verify: clean` on the web, as
/// `exact new` says an app is done: `verify --strict` fails on a test, on
/// a finding (the largest text size's too) and on a compiler warning, and
/// runs the pattern's server (rest's, site's) for its tests. The app's
/// name is a long word, which a bar's title must fit beside its button.
#[test]
#[ignore = "async lane: makes an app with Bun and Cargo and verifies it and every pattern in Chrome; bun scripts/async.mjs runs it"]
fn the_new_app_and_every_pattern_verify_clean_on_the_web() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let parent = Scratch::new(format!("exact-patterns-{}", std::process::id()));
    let app = parent.join("groceries");
    let run = |cwd: &Path, args: &[&str]| {
        let output =
            std::process::Command::new(std::env::var_os("BUN").unwrap_or_else(|| "bun".into()))
                .args(args)
                .current_dir(cwd)
                .env_remove("EXACT_APP_DIR")
                .output()
                .expect("bun runs");
        let said = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        (output.status.success(), said)
    };
    let script = root.join("scripts/exact.mjs");
    let (made, said) = run(
        &root,
        &[script.to_str().unwrap(), "new", app.to_str().unwrap()],
    );
    assert!(made, "exact new: {said}");
    let mut failures = Vec::new();
    let (clean, said) = run(&app, &["exact.mjs", "verify", "--strict"]);
    if !clean {
        failures.push(format!("the new app (verify):\n{said}"));
    }
    for dir in patterns() {
        let name = dir.file_name().unwrap().to_string_lossy().to_string();
        let (wrote, said) = run(&app, &["exact.mjs", "pattern", &name, "--force"]);
        if !wrote {
            failures.push(format!("pattern {name}: {said}"));
            continue;
        }
        let (clean, said) = run(&app, &["exact.mjs", "verify", "--strict"]);
        if !clean {
            failures.push(format!("{name} (verify):\n{said}"));
        }
    }
    let _ = std::fs::remove_dir_all(&parent);
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// A recipe builders copy carries no tells (LLP 1116 D3 §6.5): `no-tells`
/// passes over every recipe's `contract` blocks and start-here's, over
/// every pattern's (LLP 1116.001 D3), and over `README.md`'s, the first
/// Contract a reader meets (Charlie, 2026-10-12).
#[test]
#[ignore = "async lane: launches Bun for scripts/no-tells.mjs; bun scripts/async.mjs runs it"]
fn the_readme_the_recipes_and_start_here_say_no_literal_colour_size_or_weight() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let readme = root.join("README.md");
    let guides: Vec<PathBuf> = documents()
        .into_iter()
        .filter(|doc| {
            *doc == readme
                || doc.parent().is_some_and(|dir| dir.ends_with("recipes"))
                || doc.ends_with("start-here.md")
        })
        .collect();
    assert!(guides.contains(&readme), "README.md is not a guide");
    assert!(guides.len() > 2, "no recipes found under docs/recipes");
    let output =
        std::process::Command::new(std::env::var_os("BUN").unwrap_or_else(|| "bun".into()))
            .arg(root.join("scripts/no-tells.mjs"))
            .args(&guides)
            .args(patterns().iter().map(|dir| dir.join("app.contract")))
            .output()
            .expect("bun runs scripts/no-tells.mjs");
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// The app a guide's marked blocks make, in order: the `app` blocks, each
/// `route <name>` block in place of its placeholder, each `file` block
/// appended; and what is wrong with a part, by its index.
pub(crate) fn assemble(parts: &[(&str, &str)]) -> (String, Vec<(usize, String)>) {
    let mut wrong = Vec::new();
    let mut app = String::new();
    for (_, body) in parts.iter().filter(|(check, _)| *check == "app") {
        app.push_str(body);
    }
    let mut filled = std::collections::HashSet::new();
    for (i, (check, body)) in parts.iter().enumerate() {
        let known = *check == "app"
            || *check == "file"
            || check
                .strip_prefix("route ")
                .is_some_and(|n| !n.trim().is_empty());
        if !known {
            wrong.push((
                i,
                format!("unknown check marker `{check}` (use `app`, `file` or `route <name>`)"),
            ));
            continue;
        }
        if let Some(name) = check.strip_prefix("route ") {
            let name = name.trim();
            if !filled.insert(name.to_string()) {
                wrong.push((i, format!("route `{name}` is filled twice")));
                continue;
            }
            match fill_route(&app, name, body) {
                Some(filled) => app = filled,
                None => wrong.push((
                    i,
                    format!("no `if e.name == \"{name}\"` placeholder in the app blocks"),
                )),
            }
        }
    }
    for (_, body) in parts.iter().filter(|(check, _)| *check == "file") {
        app.push('\n');
        app.push_str(body);
    }
    (app, wrong)
}

/// The app with the route's block in place of the lines under
/// `if e.name == "<name>"` (the placeholder screen and its comment).
fn fill_route(app: &str, name: &str, route: &str) -> Option<String> {
    let lines: Vec<&str> = app.lines().collect();
    let head = format!("if e.name == \"{name}\"");
    let at = lines.iter().position(|l| l.trim() == head)?;
    let depth = lines[at].len() - lines[at].trim_start().len();
    let mut end = at + 1;
    while end < lines.len() {
        let l = lines[end];
        if !l.trim().is_empty() && l.len() - l.trim_start().len() <= depth {
            break;
        }
        end += 1;
    }
    let pad = " ".repeat(depth + 2);
    let mut out: Vec<String> = lines[..=at].iter().map(|l| l.to_string()).collect();
    for l in route.lines() {
        out.push(if l.trim().is_empty() {
            String::new()
        } else {
            format!("{pad}{l}")
        });
    }
    out.extend(lines[end..].iter().map(|l| l.to_string()));
    let mut s = out.join("\n");
    s.push('\n');
    Some(s)
}

/// A one-colour icon: one filled path under its viewBox.
const ICON_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M8 5v14l11-7z"/></svg>"#;

/// A 10 ms, 48 kHz, 16-bit mono WAV of silence.
fn wav() -> Vec<u8> {
    let data = 480u32 * 2;
    let mut b = b"RIFF".to_vec();
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&[1, 0, 1, 0]);
    b.extend_from_slice(&48_000u32.to_le_bytes());
    b.extend_from_slice(&96_000u32.to_le_bytes());
    b.extend_from_slice(&[2, 0, 16, 0]);
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    b.resize(b.len() + data as usize, 0);
    b
}

#[test]
fn content_design_readout_has_no_width_ceiling_warning() {
    let block = blocks()
        .0
        .into_iter()
        .find(|b| b.doc.ends_with("recipes/content-design.md") && b.info == "contract")
        .expect("content design readout");
    let dir = Scratch::new(format!("exact-content-design-{}", std::process::id()));
    let path = dir.join("app.contract");
    std::fs::write(&path, block.body).unwrap();
    let (result, warnings) = contract::compile_path_all_warned(&path, false);
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(result.is_ok(), "{:?}", result.err());
    assert!(warnings.is_empty(), "{warnings:?}");
}
