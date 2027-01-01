use super::*;
use crate::diagnostic::{self, input_error, invalid, refusal, INPUT, IO};
use std::collections::BTreeSet;

pub(super) enum OpenStage {
    Admit,
    Routes,
    Project(usize, usize),
    Assemble,
    Publish,
}

impl OpenStage {
    pub(super) fn report(
        self,
        options: &Build,
        census: &census::Census,
    ) -> Result<(), Box<Diagnostic>> {
        // The opening host owns the directory containing its publication.
        let Some(dir) = options.out.parent().filter(|_| census.session_selection) else {
            return Ok(());
        };
        let progress;
        let name = match self {
            Self::Admit => "admit web plan",
            Self::Routes => "select routes",
            Self::Project(index, total) => {
                progress = format!("project document {index} of {total}");
                &progress
            }
            Self::Assemble => "assemble documents",
            Self::Publish => "publish",
        };
        exact_session_host::stage::advance(dir, name).map_err(|why| {
            diagnostic::refusal(diagnostic::IO, why, "Check the web session directory").into()
        })
    }
}

pub(super) fn admit<'a>(
    options: &Build,
    census: &mut census::Census,
    map: &'a contract::SourceMap,
    reading: Option<std::time::Instant>,
) -> Result<(&'a contract::Manifest, &'a [u8], &'a str), Box<Diagnostic>> {
    OpenStage::Admit.report(options, census)?;
    let (admitted, manifest_bytes) = map
        .admitted_manifest()
        .expect("publication holds its admitted manifest");
    if !admitted.declared {
        return Err(refusal(
            IO,
            "Cannot read app.json",
            "Provide the app manifest with its name",
        )
        .into());
    }
    let manifest = &admitted.json;
    admission::authored_account(manifest)?;
    census.edit_scheme = match manifest["userInterfaceStyle"].as_str() {
        Some("light") => "light",
        Some("dark") => "dark",
        _ => "light dark",
    };
    let title = manifest["name"]
        .as_str()
        .filter(|v| !v.is_empty())
        .unwrap_or(&admitted.name);
    census.lang = match manifest.get("lang") {
        None => None,
        Some(serde_json::Value::String(tag)) if !tag.is_empty() => Some(tag.clone()),
        Some(_) => {
            return Err(refusal(
                INPUT,
                "Manifest lang must be a nonempty string",
                "Set lang to the document language",
            )
            .into());
        }
    };
    census.title = title.into();
    finish_edit(
        reading,
        "select admitted manifest",
        || json!({"bytes":manifest_bytes.len()}),
    );
    Ok((admitted, manifest_bytes, title))
}

/// Keep the compiler's canonical watch paths. Only the publication copy uses
/// the installed names, for both receipt keys and development source ranges.
pub(super) fn installed_sources(
    app: &Path,
    map: &contract::SourceMap,
    graph: &mut contract::SourceGraph,
) -> Result<Option<contract::SourceMap>, Box<Diagnostic>> {
    let mut moves = Vec::new();
    for package in &graph.packages {
        if package.root.starts_with(app) {
            continue;
        }
        let link = package.workspace_link(app).ok_or_else(|| invalid(
            format!("Package `{}` is outside the app directory", package.name),
            "Install it in the app or declare it as a direct dependency and symlink its directory under the app's node_modules to a member of the same workspace",
        ))?;
        moves.push((package.root.clone(), link));
    }
    if moves.is_empty() {
        return Ok(None);
    }
    moves.sort_by_key(|(root, _)| std::cmp::Reverse(root.components().count()));
    for path in graph
        .sources
        .iter_mut()
        .map(|s| &mut s.path)
        .chain(&mut graph.consulted)
    {
        if let Some((root, link)) = moves.iter().find(|(root, _)| path.starts_with(root)) {
            // The resolver watches both the written and folded paths. A link
            // before `..` can change which file the written path reaches.
            if path
                .components()
                .any(|part| part == std::path::Component::ParentDir)
            {
                *path = resolve_input(path)
                    .map_err(|e| invalid(e.to_string(), "Restore the linked package input"))?;
            }
            let relative = path.strip_prefix(root).map_err(|_| {
                invalid(
                    "Invalid workspace input path",
                    "Keep package inputs inside the package",
                )
            })?;
            *path = link.join(relative);
        }
    }
    moves.push((app.to_owned(), app.to_owned()));
    let mut published = map.clone();
    published
        .relocate_sources_through(&moves)
        .map_err(input_error(
            "Keep sources inside the app or a linked workspace dependency",
        ))?;
    Ok(Some(published))
}

fn resolve_input(path: &Path) -> std::io::Result<PathBuf> {
    match path.canonicalize() {
        // An absent platform sibling still has a parent to check for containment.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let (Some(dir), Some(file)) = (path.parent(), path.file_name()) else {
                return Err(e);
            };
            Ok(dir.canonicalize()?.join(file))
        }
        result => result,
    }
}

pub(super) struct Sources<'a> {
    pub(super) inputs: BTreeMap<String, Vec<u8>>,
    pub(super) editable_inputs: BTreeSet<&'a Path>,
}

pub(super) fn read<'a>(
    app: &Path,
    map: &'a contract::SourceMap,
    manifest_bytes: &[u8],
    compiled_text: &BTreeMap<&'a Path, &str>,
    graph: &'a contract::SourceGraph,
    editable: bool,
) -> Result<Sources<'a>, Box<Diagnostic>> {
    if !graph.errors.is_empty() {
        return Err(invalid(
            "The compiler source graph did not resolve",
            "Repair its unresolved source",
        ));
    }
    let selected_design = map.compiled_design();
    let mut editable_inputs = BTreeSet::new();
    let mut inputs = BTreeMap::from([("app.json".to_string(), manifest_bytes.to_vec())]);
    let non_app: BTreeSet<_> = graph
        .sources
        .iter()
        .filter(|s| {
            matches!(
                s.origin,
                contract::Origin::Builtin | contract::Origin::Pinned(_)
            )
        })
        .map(|s| s.path.as_path())
        .collect();
    for path in graph
        .sources
        .iter()
        .map(|s| s.path.as_path())
        .chain(compiled_text.keys().copied())
        .filter(|path| !non_app.contains(path))
    {
        let name = provenance::input(app, path)?;
        if editable
            && (path.extension().is_some_and(|ext| ext == "contract")
                || Some(path) == selected_design)
        {
            editable_inputs.insert(name);
        }
        let name = provenance::key(name).into_owned();
        if let std::collections::btree_map::Entry::Vacant(input) = inputs.entry(name) {
            let bytes = match compiled_text.get(path) {
                Some(text) => text.as_bytes().to_vec(),
                None => provenance::read_input(path, input.key())?,
            };
            input.insert(bytes);
        }
    }
    for path in provenance::web_watches(app, &graph.consulted) {
        let Some(name) = provenance::consulted_input(app, path)? else {
            continue;
        };
        if !compiled_text.contains_key(path.as_path()) {
            editable_inputs.remove(name);
        }
        let name = provenance::key(name).into_owned();
        if let std::collections::btree_map::Entry::Vacant(input) = inputs.entry(name) {
            let bytes = provenance::read_input(path, input.key())?;
            input.insert(bytes);
        }
    }
    Ok(Sources {
        inputs,
        editable_inputs,
    })
}
