//! Check that a local image request reaches a file the host can serve as an image.
use super::{local_asset, Plan};
use crate::{census::Census, diagnostic, routes::codec::pattern_literals};
use exact_route::canonical;
use std::collections::{BTreeMap, BTreeSet};

fn non_image(path: &str) -> Option<&'static str> {
    static TYPES: std::sync::LazyLock<BTreeMap<&str, &str>> = std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!("../serve/content-types.json")).unwrap()
    });
    let file = path.rsplit('/').next()?;
    let dot = file.rfind('.')?;
    let ext = &file[dot..];
    let kind = *TYPES
        .get(ext)
        .or_else(|| TYPES.get(ext.to_ascii_lowercase().as_str()))?;
    (!kind.starts_with("image/")).then_some(kind)
}

pub(crate) fn request(plan: &Plan, source: Option<&str>) -> Option<String> {
    let source = source?;
    if let Some((name, suffix)) = local_asset(source) {
        if let Some(published) = plan.facts.asset_urls.get(name) {
            non_image(published)?;
            return Some(canonical(&format!("/{published}{suffix}")));
        }
        return Some(canonical(source));
    }
    // Other URLs can be supplied by a sibling site. Only follow local paths
    // whose extension indicates a conflicting content type.
    if source.starts_with("//") || source.split(['/', '?', '#']).next()?.contains(':') {
        return None;
    }
    let path = source.split(['?', '#']).next()?;
    non_image(&exact_location::decode_url(path, false))?;
    // A document-relative path depends on the page. Report it as written.
    Some(if source.starts_with('/') {
        canonical(source)
    } else {
        source.into()
    })
}

// Use the emitted rows, including concrete pages, head entries and generated
// aliases. Their priority is the static host's (web/serve/static-publication.mjs).
#[derive(Default)]
struct Routes<'a> {
    literal: BTreeMap<String, String>,
    documents: BTreeSet<String>,
    // Of the concrete pages, only an enumerated one can share a redirect's path, and it
    // answers no query. The publisher refuses entries and links there and under `/assets/`.
    pages: BTreeSet<String>,
    patterns: Vec<Pattern<'a>>,
}

struct Pattern<'a> {
    shape: Vec<Option<String>>,
    source: String,
    target: Option<&'a str>,
    mapping: &'a str,
}

enum Failure {
    Missing,
    WrongType(&'static str),
}

impl<'a> Routes<'a> {
    fn read(rows: &'a [serde_json::Value]) -> Self {
        let mut rules = Self::default();
        for row in rows {
            if let Some(url) = row["url"].as_str() {
                rules.pages.insert(exact_location::decode_url(url, false));
                continue;
            }
            let Some(source) = row["pattern"].as_str() else {
                continue;
            };
            let target = row["redirect"].as_str();
            let path = canonical(source);
            if path.contains("/:") {
                rules.patterns.push(Pattern {
                    shape: pattern_literals(&path),
                    source: path,
                    target,
                    mapping: row["param_map"].as_str().unwrap_or_default(),
                });
            } else if let Some(target) = target {
                let target = canonical(target);
                if path != target {
                    rules.literal.insert(path, target);
                }
            } else {
                rules
                    .documents
                    .insert(exact_location::decode_url(&path, false));
            }
        }
        rules
    }

    fn resolve(
        &self,
        plan: &Plan,
        url: &str,
        file: impl Fn(&str) -> Option<bool>,
    ) -> Result<(), Failure> {
        let (path, search) = url.split_at(url.find('?').unwrap_or(url.len()));
        let mut path = path.to_owned();
        // Fetch follows at most 20 redirects, including aliases made by URL normalization.
        for _ in 0..=20 {
            if path.starts_with("//") {
                return Err(Failure::Missing);
            }
            if let Some(target) = self.literal.get(&path) {
                path.clone_from(target);
                continue;
            }
            if crate::routes::external(plan, &path) {
                return Ok(());
            }
            // Empty literal segments are significant in redirect sources.
            for part in path.split('/').filter(|part| part.contains('%')) {
                if exact_location::url::web_path_key(&format!("/{part}"), false).is_none() {
                    return Err(Failure::Missing);
                }
            }
            let decoded = exact_location::decode_url(&path, false);
            if self.documents.contains(&decoded)
                || search.is_empty() && self.pages.contains(&decoded)
            {
                return Err(Failure::Missing);
            }
            if let Some(asset) = file(&decoded[1..]) {
                if let Some(kind) = non_image(&decoded) {
                    return Err(Failure::WrongType(kind));
                }
                // webRequestURL checks the whole request target before serving a file.
                return (asset && !search.contains('\\') && !search.contains("%00"))
                    .then_some(())
                    .ok_or(Failure::Missing);
            }
            if self.patterns.is_empty() || path.ends_with('/') {
                return Err(Failure::Missing);
            }
            let parts: Vec<_> = decoded.split('/').collect();
            let Some(rule) = self.patterns.iter().find(|r| r.matches(&parts)) else {
                return Err(Failure::Missing);
            };
            let Some(target) = rule.destination(&parts) else {
                return Err(Failure::Missing);
            };
            path = target;
        }
        Err(Failure::Missing)
    }
}

impl Pattern<'_> {
    fn matches(&self, parts: &[&str]) -> bool {
        self.shape.len() == parts.len()
            && self
                .shape
                .iter()
                .zip(parts)
                .all(|(literal, part)| literal.as_deref().map_or(!part.is_empty(), |s| s == *part))
    }

    fn destination(&self, parts: &[&str]) -> Option<String> {
        use std::fmt::Write;
        let mut path = String::new();
        for part in exact_location::parts(self.target?) {
            path.push('/');
            let Some(name) = part.strip_prefix(':') else {
                path.push_str(part);
                continue;
            };
            let (_, from) = self
                .mapping
                .split(',')
                .filter_map(|pair| pair.split_once('='))
                .find(|(to, _)| *to == name)?;
            let index = self
                .source
                .split('/')
                .position(|s| s.strip_prefix(':') == Some(from))?;
            for b in parts.get(index)?.bytes() {
                if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                    path.push(b as char);
                } else {
                    write!(path, "%{b:02X}").unwrap();
                }
            }
        }
        Some(canonical(&path))
    }
}

pub(crate) fn check(
    plan: &Plan,
    routed: bool,
    files: &BTreeMap<String, Vec<u8>>,
    refused: &BTreeMap<String, String>,
    census: &mut Census,
) {
    // Snapshots contain a document map and no redirect rows.
    let rows: Vec<serde_json::Value> = if routed {
        serde_json::from_slice(&files["routes.json"]).expect("publisher wrote the route rows")
    } else {
        Vec::new()
    };
    let routes = Routes::read(&rows);
    let assets: BTreeSet<_> = plan.facts.asset_urls.values().map(String::as_str).collect();
    let file = |name: &str| {
        // Routed HTML is only served through a document row. A capture
        // redirect can still answer the same spelling.
        if files.contains_key("routes.json")
            && name.rsplit_once('.').is_some_and(|(_, ext)| {
                ext.eq_ignore_ascii_case("htm") || ext.eq_ignore_ascii_case("html")
            })
        {
            return None;
        }
        if assets.contains(name) {
            return Some(true);
        }
        // Modules and game bundles can publish their own image files.
        // Generated documents and sidecars shadow captures but supply no image.
        files
            .contains_key(name)
            .then(|| name.starts_with("exact-app-modules/") || name.starts_with("worlds/"))
    };
    for (url, site) in std::mem::take(&mut census.image_requests) {
        // The error of the file itself says why the site lacks it.
        if local_asset(&url).is_some_and(|(name, _)| refused.contains_key(name)) {
            continue;
        }
        let rooted = if url.starts_with('/') {
            url.clone()
        } else {
            canonical(&url)
        };
        if let Err(failure) = routes.resolve(plan, &rooted, file) {
            let path = url.split(['?', '#']).next().unwrap();
            let kind = match failure {
                Failure::WrongType(kind) => Some(kind),
                Failure::Missing => non_image(&exact_location::decode_url(path, false)),
            };
            let (reason, fix) = match kind {
                Some(kind) => (
                    format!("This image requests {path}, which has type {kind}"),
                    "Choose an image file such as a PNG or SVG.",
                ),
                None => (
                    format!("This image requests {path}, which does not resolve to a published asset"),
                    "Use a complete literal path for each local image. Choose among those paths with a conditional or a list.",
                ),
            };
            let finding = diagnostic::refusal(diagnostic::INPUT, reason, fix);
            census.record_refusal(format!("node:{site}"), finding);
        }
    }
}
