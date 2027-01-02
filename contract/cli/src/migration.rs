//! Migrate one file, including type-checked record copies, and report what needs an edit by hand.
use contract_syntax::lex_raw::scan_raw;
use contract_syntax::migrate::{converted, migrate};
use contract_syntax::{Span, SyntaxError};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Render refusals with the same character columns as the structured findings.
pub fn migration_refusals(file: &str, source: &str, errors: Vec<SyntaxError>) -> Vec<String> {
    let mut locate = crate::edits::diagnostic_ranges(file.into(), source);
    errors
        .into_iter()
        .map(|error| {
            let site = match locate(error.span) {
                Some(r) => format!("{file}:{}:{}", r.line, r.column),
                None => format!("{file}:"),
            };
            format!("{site} [{}] {}", error.id, error.message)
        })
        .collect()
}

impl crate::CompileSession {
    /// Locate child tasks that need a root timer. Resolve imports
    /// against the proposed (path, original, migrated) edits for this walk only.
    pub fn migration_task_warnings(
        &mut self,
        input: &Path,
        edits: impl IntoIterator<Item = (PathBuf, String, String)>,
    ) -> Vec<String> {
        let input = crate::cx::contract_key(input);
        let (root, selected) = if input.is_dir() {
            (input, None)
        } else {
            let Ok(root) = crate::app_root(&input) else {
                return Vec::new();
            };
            (root, Some(input))
        };
        let entry = root.join("app.contract");
        let selected = selected.as_deref();
        let entry = selected.filter(|_| !entry.exists()).unwrap_or(&entry);
        self.with_cx(|cx| {
            let mut originals = BTreeMap::new();
            for (path, before, after) in edits {
                let path = crate::cx::contract_key(&path);
                if before != after {
                    originals.insert(path.clone(), before);
                }
                cx.contract_overlays.insert(path, after.into());
            }
            let Ok(source) = crate::sources::read_entry_source(cx, &root, entry) else {
                return Vec::new();
            };
            let Ok((file, sources)) = crate::sources::load_partial_in(
                cx,
                entry,
                &source.text,
                &root,
                &mut Default::default(),
            ) else {
                return Vec::new();
            };
            let Some((app, children)) = file.components.split_first() else {
                return Vec::new();
            };
            if children.iter().all(|c| c.tasks.is_empty()) {
                return Vec::new();
            }
            // Resources and mutations share the task placement diagnostic.
            // Omit them here so a refusal cannot flag a valid task or hide nested uses.
            let mut placement = file.clone();
            for child in placement.components.iter_mut().skip(1) {
                child.mutations.clear();
                child.resources.clear();
            }
            // Use the inliner's placement decision, including regions around slot fills.
            // Several refused uses still require just one edit per declaration.
            let (expanded, errors) = contract_syntax::inline::expand_checked(&placement, true);
            let mut sites: BTreeSet<_> = errors
                .iter()
                .filter(|e| e.id == "syntax-child-request-place")
                .map(|e| e.span)
                .collect();
            let misplaced = |sites: &BTreeSet<Span>| -> BTreeSet<_> {
                expanded
                    .instances
                    .iter()
                    .filter(|i| i.span.is_some_and(|span| sites.contains(&span)))
                    .map(|i| &i.component)
                    .collect()
            };
            // A known placement error would stop type checking before other rows
            // reach the frame checks. Omit only the tasks already diagnosed.
            if !expanded.task_frames.is_empty() {
                let known = misplaced(&sites);
                let mut check = std::borrow::Cow::Borrowed(&file);
                if !known.is_empty() {
                    for child in check.to_mut().components.iter_mut().skip(1) {
                        if known.contains(&child.name) {
                            child.tasks.clear();
                        }
                    }
                }
                if let Err(errors) = crate::compile_file_output(
                    &check,
                    None,
                    None,
                    true,
                    contract_lower::Profile::Web,
                ) {
                    sites.extend(
                        errors
                            .into_iter()
                            .filter(|e| {
                                e.id == "syntax-child-request-place"
                                    && expanded.instances.iter().any(|i| {
                                        i.span == Some(e.span)
                                            && expanded.task_frames.contains_key(&i.component)
                                    })
                            })
                            .map(|e| e.span),
                    );
                }
            }
            let misplaced = misplaced(&sites);
            let mut warnings = Vec::new();
            for child in children.iter().filter(|c| misplaced.contains(&c.name)) {
                for task in &child.tasks {
                    let id = task.span.source_id as usize;
                    let path = sources.path(task.span);
                    if sources.origins[id] != crate::resolve::Origin::App
                        || selected.is_some_and(|file| file != path)
                    {
                        continue;
                    }
                    let Ok(relative) = path.strip_prefix(&root) else {
                        continue;
                    };
                    let mut warning =
                        task_warning(app.declared_name(), child.declared_name(), task);
                    let text = if let Some(before) = originals.get(path) {
                        match authored_task(before, &sources.texts[id], task) {
                            Some(span) => warning.span = span,
                            None => warning = converted(&sources.texts[id], warning),
                        }
                        before.as_str()
                    } else {
                        &sources.texts[id]
                    };
                    let file = relative.to_string_lossy().replace('\\', "/");
                    let site =
                        match crate::edits::diagnostic_ranges(file.clone(), text)(warning.span) {
                            Some(r) => format!("{file}:{}:{}", r.line, r.column),
                            None => file,
                        };
                    warnings.push(format!(
                        "{site}: warning [{}] {}",
                        warning.id, warning.message
                    ));
                }
            }
            warnings
        })
    }

    /// Migrate one file in memory, resolving record shapes under this session's import policy.
    pub fn migrate_path_source(
        &mut self,
        path: &Path,
        source: &str,
    ) -> Result<String, Vec<SyntaxError>> {
        let (mut after, standalone) = match migrate(source) {
            Ok(after) => (after, None),
            Err(errors) => {
                let raw = contract_syntax::parse_source_partial_raw(source, 0);
                let file = match &raw {
                    Ok(file) => Some(file),
                    Err(partial) => partial.file.as_deref(),
                };
                if file.is_none_or(|f| f.members.is_none()) {
                    return Err(errors);
                }
                (
                    contract_syntax::migrate::migrate_members(source)?,
                    Some(errors),
                )
            }
        };
        let members = standalone.is_some();
        if !members && !after.contains('(') && !after.contains("with") {
            return Ok(after);
        }
        let Ok(mut root) = crate::app_root(path) else {
            return standalone.map_or(Ok(after), Err);
        };
        if let Some(policy) = self.workspace_policy() {
            if !root.starts_with(policy.root()) {
                root = policy.root().to_owned();
            }
        }
        // A repaired inner copy lets the type checker validate its enclosing call.
        self.with_cx(|cx| {
            let mut tables = None;
            let mut tried_tables = false;
            let mut refused = standalone;
            let key = crate::cx::contract_key(path);
            let load = |cx: &mut _, text: &str| {
                let app = members.then(|| crate::formatting::load_in_app(cx, &key, text));
                app.flatten().unwrap_or_else(|| {
                    crate::sources::load_in(cx, path, text, &root).map(|(file, _)| (file, 0))
                })
            };
            while let Ok((file, id)) = load(cx, &after) {
                refused = None;
                let Err(errors) = crate::sources::check_source_types(&file, tables.clone()) else {
                    break;
                };
                if !tried_tables && errors.iter().any(|e| e.id == "type-strings-missing") {
                    tried_tables = true;
                    tables = crate::strings::load_in(&root, path, cx.policy.as_mut())
                        .ok()
                        .flatten();
                    if tables.is_some() {
                        continue;
                    }
                }
                let copies = errors.iter().filter(|e| {
                    e.span.source_id == id
                        && matches!(e.id, "type-legacy-record-copy" | "type-record-base")
                });
                let edits = copies
                    .clone()
                    .filter(|e| e.id == "type-legacy-record-copy")
                    .filter_map(|e| crate::edits::record_copy_replacement(&after, e.span))
                    .collect();
                if crate::edits::apply_replacements(&mut after, edits) == 0 {
                    let refused: Vec<_> = copies
                        .map(|e| {
                            let error = SyntaxError {
                                id: e.id,
                                message: e.message.clone(),
                                span: e.span,
                            };
                            if source == after {
                                error
                            } else {
                                converted(&after, error)
                            }
                        })
                        .collect();
                    if !refused.is_empty() {
                        return Err(refused);
                    }
                    break;
                }
            }
            refused.map_or(Ok(()), Err)
        })?;
        Ok(after)
    }
}

fn task_warning(root: &str, child: &str, task: &contract_syntax::Task) -> SyntaxError {
    let name = &task.name;
    SyntaxError {
        id: "syntax-child-request-place",
        span: task.span,
        message: format!(
            "Move `task {name}`, its action and state from `{child}` to the root `{root}`. \
             Gate it on the condition that shows `{child}` (`task {name} when visible:`). \
             Combine visibility with any existing condition using `&&` and keep the key. \
             Pass values and actions as props. Independent timers need separate state and a root task per instance."
        ),
    }
}

/// The authored place of a declaration found in converted text. Conversion keeps
/// the file's task declarations in order.
fn authored_task(before: &str, after: &str, task: &contract_syntax::Task) -> Option<Span> {
    let declarations = |text: &str| -> Vec<Span> {
        let raw = scan_raw(text);
        let tokens: Vec<_> = raw.iter().filter(|t| !t.is_trivia()).collect();
        tokens
            .windows(2)
            .filter(|pair| pair[0].text(text) == "task" && pair[1].text(text) == task.name)
            .map(|pair| Span::at(pair[0].line, pair[0].col, pair[0].col + 4, 0))
            .collect()
    };
    let index = declarations(after)
        .iter()
        .position(|at| (at.line, at.col) == (task.span.line, task.span.col))?;
    declarations(before).get(index).copied()
}
