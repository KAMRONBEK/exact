//! The installed package that implements an interface for the web.

use super::{source_interface, ProviderIdentity, SelectedDeclaration, WebProvider};
use crate::{plan_digest, resolve, sources::Sources};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The web provider of each loaded interface, selected once during admission:
/// its requirements are checked and the same record is published and bundled.
pub(crate) fn source_web_providers(
    app: &Path,
    manifest: &crate::Manifest,
    sources: &Sources,
    indices: impl IntoIterator<Item = usize>,
    mut observed: Option<&mut Vec<PathBuf>>,
) -> BTreeMap<usize, Result<WebProvider, String>> {
    indices
        .into_iter()
        .filter_map(|index| {
            let (_, interface) = source_interface(sources, index)?;
            Some((
                index,
                select_web_provider(app, manifest, &interface, observed.as_deref_mut())?,
            ))
        })
        .collect()
}

impl WebProvider {
    pub(crate) fn identity(&self) -> ProviderIdentity {
        self.identity.clone()
    }

    pub(crate) fn requirements(&self) -> Result<crate::preflight::PackageRequirements, String> {
        crate::preflight::PackageRequirements::provider(&self.declaration)
    }
}

pub(super) fn select_web_provider(
    app: &Path,
    manifest: &crate::Manifest,
    interface: &SelectedDeclaration,
    mut observed: Option<&mut Vec<PathBuf>>,
) -> Option<Result<WebProvider, String>> {
    let name = &interface.name;
    let covers = |json: &Value| {
        json["kind"] == "implementation"
            && json["implements"]
                .as_str()
                .is_some_and(|specifier| implemented(specifier).0 == name)
            && json["targets"]
                .as_array()
                .is_some_and(|targets| targets.iter().any(|target| target == "web"))
    };
    // A workspace member selects only what its own manifest declares.
    let installed = |specifier: &str| {
        let mut discarded = Vec::new();
        let consulted = observed.as_deref_mut().unwrap_or(&mut discarded);
        let resolved = resolve::resolve_view(specifier, app, consulted, true).ok()?;
        if resolved.key.file_name()? != "exact.json" {
            return None;
        }
        let text = resolved.read(app).ok()?;
        let declaration = serde_json::from_str(&text).ok()?;
        covers(&declaration).then(|| WebProvider {
            identity: ProviderIdentity {
                name: specifier.into(),
                digest: plan_digest(text.as_bytes()),
            },
            file: resolved.key,
            declaration,
        })
    };
    let selected = select_installed_provider(app, manifest, interface, &covers, installed)?;
    Some(selected.and_then(|provider| with_entry(provider, observed)).and_then(|provider| {
        let implements = provider.declaration["implements"].as_str().unwrap_or_default();
        let range = implemented(implements).1.trim();
        if range.is_empty() {
            return Err(format!(
                "bake-implementation-mismatch: {} implements `{implements}`, which names no version range of {name}; write `{name}@<range>`",
                provider.identity.name
            ));
        }
        if interface.version.is_empty() {
            return Ok(provider);
        }
        match satisfies(&interface.version, range) {
            Ok(true) => Ok(provider),
            Ok(false) => Err(format!(
                "bake-implementation-mismatch: {} implements {implements}, and the installed {name} is {}",
                provider.identity.name, interface.version
            )),
            Err(error) => Err(format!(
                "bake-implementation-mismatch: {} implements {implements}, which is not a version range of {name} ({error})",
                provider.identity.name
            )),
        }
    }))
}

/// A selected provider's declared JavaScript entry, beside its declaration,
/// is a file: every selection is refused without it, whether or not the plan
/// reaches an extension the bundle would load it for.
fn with_entry(
    provider: WebProvider,
    observed: Option<&mut Vec<PathBuf>>,
) -> Result<WebProvider, String> {
    let Some(file) = provider.declaration["sources"]["javascript"][0].as_str() else {
        return Ok(provider);
    };
    let entry = provider.file.parent().unwrap_or(Path::new("")).join(file);
    if let Some(paths) = observed {
        paths.push(entry.clone());
    }
    if entry.is_file() {
        return Ok(provider);
    }
    let name = &provider.identity.name;
    Err(format!(
        "bake-implementation-missing: {name} declares {file} as its web JavaScript, and {} is not a file; restore it or reinstall {name}",
        entry.display()
    ))
}

fn select_installed_provider(
    app: &Path,
    manifest: &crate::Manifest,
    interface: &SelectedDeclaration,
    covers: impl Fn(&Value) -> bool,
    mut installed: impl FnMut(&str) -> Option<WebProvider>,
) -> Option<Result<WebProvider, String>> {
    let name = &interface.name;
    let dependencies = crate::package_views::read(&app.join("package.json")).unwrap_or_default();
    if let Some(named) = manifest.json["implementations"][name]["web"].as_str() {
        // A workspace member selects only what its own manifest declares,
        // before any installation, local or hoisted, is read.
        let scoped = usize::from(named.starts_with('@'));
        let package = named
            .match_indices('/')
            .nth(scoped)
            .map_or(named, |(at, _)| &named[..at]);
        if !resolve::member_declares(app, package) {
            return Some(Err(format!(
                "bake-implementation-missing: app.json names {named} for {name} on web, and {} does not declare `{package}`; add it to dependencies",
                app.join("package.json").display()
            )));
        }
        return Some(installed(named).ok_or_else(|| format!(
            "bake-implementation-missing: app.json names {named} for {name} on web; install a provider that implements it for web"
        )));
    }
    let mut direct = dependencies["dependencies"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(dependency, _)| *dependency != name)
        .filter_map(|(dependency, _)| installed(dependency));
    if let Some(selected) = direct.next() {
        if let Some(other) = direct.next() {
            return Some(Err(format!(
                "bake-implementation-ambiguous: {} and {} each implement {name} for web; name one in app.json implementations",
                selected.identity.name, other.identity.name,
            )));
        }
        return Some(Ok(selected));
    }
    let mut endorsed = interface.endorsed.iter().filter(|row| covers(&row.json));
    let Some(selected) = endorsed.next() else {
        // An interface that carries no implementation of itself is answered by
        // its substitutes; one that carries some, none for web, has no web provider.
        let targets: BTreeSet<&str> = interface
            .endorsed
            .iter()
            .filter(|row| {
                row.json["implements"]
                    .as_str()
                    .is_some_and(|specifier| implemented(specifier).0 == name.as_str())
            })
            .flat_map(|row| row.json["targets"].as_array().into_iter().flatten())
            .filter_map(Value::as_str)
            .collect();
        return (!targets.is_empty()).then(|| Err(format!(
            "bake-implementation-missing: {name} carries implementations for {}, none for web; install a provider that implements {name} for web and name it in app.json implementations",
            targets.into_iter().collect::<Vec<_>>().join(", ")
        )));
    };
    if let Some(other) = endorsed.next() {
        return Some(Err(format!(
            "bake-implementation-ambiguous: {name}/{} and {name}/{} each implement {name} for web; name one in app.json implementations",
            selected.subpath, other.subpath,
        )));
    }
    Some(Ok(WebProvider {
        identity: ProviderIdentity {
            name: format!("{name}/{}", selected.subpath),
            digest: selected.digest.clone(),
        },
        file: selected.file.clone(),
        declaration: selected.json.clone(),
    }))
}

/// An `implements` value's interface and range: `@scope/name@range`.
fn implemented(specifier: &str) -> (&str, &str) {
    let scoped = usize::from(specifier.starts_with('@'));
    match specifier[scoped..].find('@') {
        Some(at) => (&specifier[..scoped + at], &specifier[scoped + at + 1..]),
        None => (specifier, ""),
    }
}

/// Whether `version` is in an npm range: `||` alternatives of space-separated
/// comparators (an operator may stand apart from its version), a hyphen
/// range, or a partial version as an x-range.
fn satisfies(version: &str, range: &str) -> Result<bool, semver::Error> {
    let version = semver::Version::parse(version.trim().trim_start_matches(['v', '=']))?;
    for alternative in range.split("||") {
        let mut words: Vec<String> = Vec::new();
        for word in alternative.split_whitespace() {
            match words.last_mut() {
                Some(last) if last.chars().all(|c| "<>=~^".contains(c)) => last.push_str(word),
                _ => words.push(word.to_owned()),
            }
        }
        let comparators = match words.as_slice() {
            [] => vec!["*".to_owned()],
            // A partial upper bound is inclusive of its whole range, as `<=` reads it.
            [low, dash, high] if dash == "-" => vec![
                format!(">={}", low.trim_start_matches(['v', '='])),
                format!("<={}", high.trim_start_matches(['v', '='])),
            ],
            words => words.iter().map(|word| partial(word)).collect(),
        };
        if semver::VersionReq::parse(&comparators.join(", "))?.matches(&version) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// An npm bare version is exact, and a partial one an x-range. A `v` after
/// an operator is dropped.
fn partial(word: &str) -> String {
    let operator = &word[..word.len() - word.trim_start_matches(['<', '>', '=', '~', '^']).len()];
    let bare = word[operator.len()..].trim_start_matches('v');
    let core = bare.split(['-', '+']).next().unwrap_or(bare);
    if (!operator.is_empty() && operator != "=") || core.contains(['x', 'X', '*']) {
        return format!("{operator}{bare}");
    }
    if !bare.starts_with(|c: char| c.is_ascii_digit()) {
        return word.to_owned();
    }
    match core.split('.').count() {
        1 | 2 => format!("{core}.*"),
        _ => format!("={bare}"),
    }
}

#[cfg(test)]
mod tests;
