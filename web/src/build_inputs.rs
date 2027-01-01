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

pub(super) struct Publication {
    pub(super) graph: contract::SourceGraph,
    members: Vec<(PathBuf, PathBuf)>,
    aliases: Vec<(PathBuf, PathBuf)>,
}

impl Publication {
    pub(super) fn new(map: &contract::SourceMap) -> Self {
        Self {
            graph: map.publication_graph(),
            members: Vec::new(),
            aliases: Vec::new(),
        }
    }

    fn verify(&self) -> Result<(), Box<Diagnostic>> {
        for (root, link) in self.members.iter().chain(&self.aliases) {
            if link.canonicalize().as_ref().ok() != Some(root) {
                return Err(invalid(
                    "Workspace link changed during publication",
                    "Rebuild with the original package links",
                ));
            }
        }
        Ok(())
    }

    fn bytes(&self, path: &Path, name: &str) -> Result<Vec<u8>, Box<Diagnostic>> {
        let Some((root, relative)) = self.members.iter().find_map(|(root, link)| {
            path.strip_prefix(link)
                .ok()
                .map(|relative| (root, relative))
        }) else {
            return provenance::read_input(path, name);
        };
        // Open the canonical tree without following replacement links.
        let read = || -> std::io::Result<Vec<u8>> {
            let dir = exact_filesystem::Directory::root(
                root.to_str()
                    .ok_or_else(|| exact_filesystem::refuse("Invalid workspace path"))?,
                false,
            )?;
            let (parent, leaf) = dir.parent(&provenance::key(relative), false)?;
            parent.read(&leaf)
        };
        read().map_err(|e| {
            invalid(
                format!("Cannot read input {name}: {e}"),
                "Restore the linked package input",
            )
        })
    }

    fn admit_alias(&mut self, index: usize) -> Result<(), Box<Diagnostic>> {
        let package = &self.graph.packages[index];
        let outside = || {
            invalid(
                format!("Package `{}` is outside the app directory", package.name),
                "Install it in the app or declare it as a direct dependency and symlink its \
                 directory under the app's node_modules to a member of the same workspace",
            )
        };
        let (root, _) = member(&self.members, &package.root).ok_or_else(outside)?;
        // Match the written install to the canonical package the compiler read.
        let suffix = Path::new("node_modules").join(&package.name);
        let mut found = false;
        for dir in self
            .graph
            .consulted
            .iter()
            .filter(|path| path.ends_with("package.json"))
            .filter_map(|path| path.parent())
            .filter(|dir| dir.ends_with(&suffix))
        {
            // The resolver also watches nearer installs that do not exist yet.
            if !dir.is_symlink() && matches!(dir.join("package.json").try_exists(), Ok(false)) {
                continue;
            }
            let target = dir.canonicalize().map_err(|_| outside())?;
            if target != package.root {
                // A different importer can have its own copy under the same name.
                if self
                    .graph
                    .packages
                    .iter()
                    .any(|other| other.name == package.name && other.root == target)
                {
                    continue;
                }
                return Err(outside());
            }
            if !dir.starts_with(root) {
                return Err(outside());
            }
            self.aliases.push((package.root.clone(), dir.to_owned()));
            found = true;
        }
        if !found {
            return Err(outside());
        }
        Ok(())
    }

    /// Keep the compiler's canonical watch paths. Only the publication copy uses
    /// the installed names, for both receipt keys and development source ranges.
    pub(super) fn installed_sources(
        &mut self,
        app: &Path,
        map: &contract::SourceMap,
    ) -> Result<Option<contract::SourceMap>, Box<Diagnostic>> {
        let mut nested = Vec::new();
        for (index, package) in self.graph.packages.iter().enumerate() {
            if package.root.starts_with(app) {
                continue;
            }
            if let Some(link) = package.workspace_link(app) {
                self.members.push((package.root.clone(), link));
            } else {
                nested.push(index);
            }
        }
        self.members
            .sort_by_key(|(root, _)| std::cmp::Reverse(root.components().count()));
        for index in nested {
            self.admit_alias(index)?;
        }
        if self.members.is_empty() {
            return Ok(None);
        }
        let graph = &mut self.graph;
        let package_aliases = self.aliases.len();
        let mut install = |path: &mut PathBuf, optional: bool| -> Result<bool, Box<Diagnostic>> {
            if member(&self.members, path).is_none() {
                return Ok(true);
            }
            let resolved = match path.canonicalize() {
                Ok(resolved) => resolved,
                // Absent lookup candidates belong only to the compiler's watch list.
                Err(e) if optional && e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
                Err(e) => return Err(invalid(e.to_string(), "Restore the linked package input")),
            };
            let (root, link) = member(&self.members, &resolved)
                .filter(|_| {
                    self.aliases[..package_aliases]
                        .iter()
                        .all(|(target, alias)| {
                            !path.starts_with(alias) || resolved.starts_with(target)
                        })
                })
                .ok_or_else(|| {
                    invalid(
                        "Invalid workspace input path",
                        "Keep package inputs inside a linked workspace dependency",
                    )
                })?;
            let installed = link.join(resolved.strip_prefix(root).unwrap());
            if resolved != *path {
                self.aliases.push((resolved, path.clone()));
            }
            *path = installed;
            Ok(true)
        };
        for source in &mut graph.sources {
            install(&mut source.path, false)?;
        }
        for mut path in std::mem::take(&mut graph.consulted) {
            if install(&mut path, true)? {
                graph.consulted.push(path);
            }
        }
        let mut moves = self.members.clone();
        moves.push((app.to_owned(), app.to_owned()));
        let mut published = map.clone();
        published
            .relocate_sources_through(&moves)
            .map_err(input_error(
                "Keep sources inside the app or a linked workspace dependency",
            ))?;
        Ok(Some(published))
    }
}

fn member<'a>(members: &'a [(PathBuf, PathBuf)], path: &Path) -> Option<&'a (PathBuf, PathBuf)> {
    members.iter().find(|(root, _)| path.starts_with(root))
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
    publication: &'a Publication,
    editable: bool,
) -> Result<Sources<'a>, Box<Diagnostic>> {
    publication.verify()?;
    let graph = &publication.graph;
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
                None => publication.bytes(path, input.key())?,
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
            let bytes = publication.bytes(path, input.key())?;
            input.insert(bytes);
        }
    }
    publication.verify()?;
    Ok(Sources {
        inputs,
        editable_inputs,
    })
}
