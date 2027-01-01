//! The views of the served site that load apart, and whether an open page can take the ones of a
//! new build without a reload (LLP 1243.001 D6).

use super::server::same_tree;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::Path,
};

/// Each view's address by the name that the page's loader knows.
#[derive(Clone, Debug)]
pub(super) struct Views {
    paths: BTreeMap<String, String>,
    revision: String,
    /// The first revision since which every published page differs from the served one in these
    /// addresses at most.
    since: String,
}

/// The run that published a revision, and its number in that run.
fn published(revision: &str) -> Option<(&str, u64)> {
    let (run, generation) = revision.rsplit_once('-')?;
    Some((run, generation.parse().ok()?))
}

impl Views {
    /// The views in the result of the build that published `revision`.
    pub(super) fn read(result: &serde_json::Value, revision: &str) -> Option<Self> {
        let regions = &result["regions"];
        let paths = if let Some(sites) = result["development_sites"].as_str() {
            BTreeMap::from([("$sites".to_owned(), sites.to_owned())])
        } else {
            if regions["client_shell"] != true {
                return None;
            }
            // The documents name a view as their import map resolves it, without the first slash.
            regions["templates"]
                .as_object()?
                .iter()
                .map(|(name, path)| {
                    let path = path.as_str()?.trim_start_matches('/');
                    Some((name.clone(), path.to_owned()))
                })
                .collect::<Option<_>>()?
        };
        Some(Self {
            paths,
            revision: revision.to_owned(),
            since: revision.to_owned(),
        })
    }

    /// The same views in the site of `revision`.
    pub(super) fn at(&self, revision: &str) -> Self {
        Self {
            paths: self.paths.clone(),
            revision: revision.to_owned(),
            since: revision.to_owned(),
        }
    }

    /// Whether an open page can take nothing but new source positions.
    pub(super) fn only_sites(&self) -> bool {
        self.paths.len() == 1 && self.paths.contains_key("$sites")
    }

    /// Take over the open pages of `before` if the site at `to` differs from the one at `from` only
    /// in its views. A page with one of the changed views reloads by itself.
    pub(super) fn follow(&mut self, before: &Self, from: &Path, to: &Path) {
        if self.paths.keys().eq(before.paths.keys())
            && same_but_views((from, &before.paths), (to, &self.paths), &UNREAD).unwrap_or(false)
        {
            self.since.clone_from(&before.since);
        }
    }

    /// The addresses for a page that shows `revision`, unless that page has to reload.
    pub(super) fn answer(&self, revision: &str) -> Option<String> {
        let (run, generation) = published(revision)?;
        let (this_run, first) = published(&self.since)?;
        let (_, newest) = published(&self.revision)?;
        (run == this_run && (first..=newest).contains(&generation)).then(|| {
            serde_json::json!({"revision": self.revision, "paths": self.paths}).to_string()
        })
    }
}

/// The documents name every file under `regions`. No page reads the provenance.
const UNREAD: [&str; 2] = ["regions", "provenance.json"];

type Site<'a> = (&'a Path, &'a BTreeMap<String, String>);

/// A page with a document of its own, as for its own head, has it in a folder.
fn same_but_views(from: Site<'_>, to: Site<'_>, unread: &[&str]) -> io::Result<bool> {
    if !from.0.is_dir() || !to.0.is_dir() {
        return if from.0.extension().is_some_and(|kind| kind == "html") {
            Ok(without_views(from)? == without_views(to)?)
        } else {
            same_tree(from.0, to.0)
        };
    }
    let names = |dir: &Path| -> io::Result<BTreeSet<_>> {
        let mut names = fs::read_dir(dir)?
            .map(|entry| Ok(entry?.file_name()))
            .collect::<io::Result<BTreeSet<_>>>()?;
        names.retain(|name| !unread.iter().any(|other| name == other));
        Ok(names)
    };
    let files = names(from.0)?;
    let mut same = files == names(to.0)?;
    for name in files {
        let (a, b) = (from.0.join(&name), to.0.join(&name));
        same = same && same_but_views((&a, from.1), (&b, to.1), &[])?;
    }
    Ok(same)
}

/// The document with the names of its views in place of their addresses, and without the markup of
/// the page that it opens with. An open page has drawn its own rows, and the shared script changes
/// with what every page draws.
fn without_views((file, paths): Site<'_>) -> io::Result<String> {
    // The site can give the tag more attributes, before or after this one.
    const MAP: &str = r#"type="importmap""#;
    let mut page = fs::read_to_string(file)?;
    // A file of the app that names no view draws what it holds.
    if !paths.values().any(|path| page.contains(path)) {
        return Ok(page);
    }
    // A whole page can take new positions, but its opening markup must still match.
    if paths.len() == 1 {
        if let Some(sites) = paths.get("$sites") {
            return Ok(page.replace(
                &format!(r#"<meta name="exact-sites" content="{sites}">"#),
                "",
            ));
        }
    }
    let end_of = |page: &str, start: &str, end: &str| {
        let from = page.find(start)? + start.len();
        Some(from..from + page[from..].find(end)?)
    };
    if let Some(tag) = end_of(&page, "<body", ">") {
        // A shell can install its input listener before the opening markup.
        // Keep that script in the comparison along with the scripts after it.
        let mut start = tag.end + 1;
        while page[start..].starts_with("<script") {
            let Some(end) = page[start..].find("</script>") else {
                break;
            };
            start += end + "</script>".len();
        }
        if let Some(length) = page[start..].find("<script") {
            page.replace_range(start..start + length, "");
        }
    }
    // The map lists the digests in the order of the addresses, which an edit changes.
    if let Some(mut range) = end_of(&page, MAP, "</script>") {
        range.start += page[range.clone()].find('>').map_or(0, |at| at + 1);
        let mut map: serde_json::Value = serde_json::from_str(&page[range.clone()])?;
        if let Some(digests) = map["integrity"].as_object_mut() {
            let views: BTreeSet<_> = paths.values().map(String::as_str).collect();
            digests.retain(|address, _| !views.contains(address.trim_start_matches('/')));
        }
        page.replace_range(range, &map.to_string());
    }
    for (name, path) in paths {
        page = page.replace(path, name);
    }
    Ok(page)
}

#[cfg(test)]
#[path = "views_tests.rs"]
mod tests;
