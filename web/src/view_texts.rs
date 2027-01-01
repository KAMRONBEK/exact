//! The texts of each view of a split page, in files of their own (LLP 1172.011, "Localized text").
//!
//! A file has the texts that one view reads, in one language, with the base text of each message
//! that the language lacks. The page loads it together with the view's module, so a view never
//! draws before its texts. The name of a file is a digest of its keys and their placeholders. A
//! page that stays open across a publication can therefore read a corrected text, and it gets a
//! 404 instead of a table that lacks one of its keys.
use crate::control_emission::choose;
use crate::resource::quote;
use crate::{census::Census, plan::Plan};
use oxc_ast::AstKind;
use std::collections::{BTreeMap, BTreeSet};

/// The least base table that repays the requests. A smaller one stays in the script.
const LEAST: usize = 4_096;

/// Stands for the texts that no view has alone.
pub(crate) const START: &str = "";

/// Where the script of a page has its texts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Form {
    /// One table per language. The script embeds the base table when a separate file would cost more.
    Whole,
    /// The boot loads the texts before the activation. The data split chooses between this and
    /// `Whole` once it knows which documents it splits (`parts`).
    Boot,
    /// The script has the base texts of its own page, which activates at once.
    Page,
}

/// `boots` says that the data split can take the document.
pub(crate) fn form(plan: &Plan, boots: bool) -> Form {
    if !heavy(plan) {
        Form::Whole
    } else if boots {
        Form::Boot
    } else if plan.facts.tx_split {
        Form::Page
    } else {
        Form::Whole
    }
}

/// Whether the base table is worth leaving out of the script of a page that can change its language.
/// A development build has one file for each language, from which an open page takes a saved word.
pub(crate) fn heavy(plan: &Plan) -> bool {
    let bytes = |row: &exact_plan::LocalesRow| -> usize {
        let rows = &plan.texts[row.texts.start as usize..][..row.texts.len as usize];
        rows.iter()
            .map(|t| plan.str(t.key).len() + plan.str(t.text).len())
            .sum()
    };
    !plan.facts.development
        && crate::texts::loads(plan)
        && (plan.locales.first().is_some_and(|row| bytes(row) >= LEAST)
            || !plan.texts.is_empty() && crate::texts::requested(plan))
}

/// The parts of a data document's script that depend on whether the document was split.
pub(crate) fn parts(split: bool) -> [(&'static str, bool); 2] {
    [("split-texts", split), ("whole-texts", !split)]
}

/// The files of a publication's views.
pub(crate) struct Texts<'a> {
    plan: &'a Plan<'a>,
    tables: Vec<(&'a str, BTreeMap<&'a str, &'a str>)>,
    pub(crate) files: BTreeMap<String, Vec<u8>>,
    /// The file of each view by name, the same in every language.
    pub(crate) ids: BTreeMap<String, String>,
    keys: BTreeMap<String, BTreeSet<&'a str>>,
    edition: Option<String>,
}

impl<'a> Texts<'a> {
    pub(crate) fn new(plan: &'a Plan<'a>) -> Self {
        let rows = plan.locales.iter();
        Self {
            plan,
            tables: rows
                .map(|row| (plan.str(row.name), crate::texts::table(plan, row)))
                .collect(),
            files: BTreeMap::new(),
            ids: BTreeMap::new(),
            keys: BTreeMap::new(),
            edition: crate::texts::requested(plan).then(|| crate::web_keep::plan_digest12(plan)),
        }
    }

    fn base(&self) -> &BTreeMap<&'a str, &'a str> {
        &self.tables[0].1
    }

    /// The keys that `source` can read. The compiler admits only literal keys, so each of them
    /// stands in the script as a string. Another string that is equal to a key counts as well.
    pub(crate) fn keys(&self, source: &str) -> Result<BTreeSet<&'a str>, String> {
        let allocator = oxc_allocator::Allocator::default();
        let parsed = oxc_parser::Parser::new(&allocator, source, oxc_span::SourceType::mjs())
            .with_options(oxc_parser::ParseOptions {
                allow_return_outside_function: true,
                ..Default::default()
            })
            .parse();
        if let Some(error) = parsed.diagnostics.first() {
            return Err(format!("A script with texts does not parse: {error:?}"));
        }
        let built = oxc_semantic::SemanticBuilder::new()
            .with_build_nodes(true)
            .build(&parsed.program);
        let nodes = built.semantic.nodes().iter();
        let read = nodes.filter_map(|node| match node.kind() {
            AstKind::StringLiteral(text) => self.base().get_key_value(text.value.as_str()?),
            _ => None,
        });
        Ok(read.map(|(key, _)| *key).collect())
    }

    /// Publishes the file of the view `name` in every language. The start's file also has the
    /// format record of its language.
    pub(crate) fn add(&mut self, name: &str, keys: &BTreeSet<&'a str>) {
        let plan = self.plan;
        let formats = (name == START && !crate::formats::used(plan).is_empty())
            .then(|| crate::formats::key(plan));
        if keys.is_empty() && formats.is_none() {
            self.ids.remove(name);
            return;
        }
        let mut shape = format!("{formats:?}");
        if let Some(edition) = &self.edition {
            shape.push_str(edition);
        }
        for key in keys {
            let text = self.base()[key];
            let names: BTreeSet<_> = exact_plan::strings::placeholders(text).collect();
            shape.push_str(&format!("{key:?}{names:?}"));
        }
        // Without an escape in any message, the script has no code to read one.
        let mut texts = self.tables.iter().flat_map(|(_, table)| table.values());
        shape.push_str(choose(texts.any(|t| t.contains('\\')), "\\", ""));
        let id = crate::chunk_api::digest(shape.as_bytes())[..12].to_owned();
        for (i, (tag, table)) in self.tables.iter().enumerate() {
            let text = |key: &&'a str| *table.get(key).unwrap_or(&self.base()[key]);
            let mut file: BTreeMap<&str, serde_json::Value> =
                keys.iter().map(|key| (*key, text(key).into())).collect();
            if let Some(key) = formats.as_ref().filter(|_| i > 0) {
                let record = crate::formats::record(plan, &plan.locales[i]);
                file.insert(key, record.into());
            }
            let path = format!("{}/{tag}/{id}.json", crate::texts::DIR);
            self.files.insert(path, serde_json::to_vec(&file).unwrap());
        }
        self.ids.insert(name.to_owned(), id);
        self.keys.insert(name.to_owned(), keys.clone());
    }

    /// Puts the files into the publication.
    pub(crate) fn publish(&mut self, files: &mut BTreeMap<String, Vec<u8>>) {
        drop_whole(files, self.tables.iter().map(|(tag, _)| *tag));
        files.append(&mut self.files);
    }

    /// The object that loads the files (`view-texts.js`), which knows those of `names`. A page
    /// that activates at once has the base texts for `own`, the keys of its start.
    pub(crate) fn object<'n>(
        &self,
        names: impl IntoIterator<Item = &'n str>,
        own: Option<&BTreeSet<&'a str>>,
        census: &Census,
    ) -> Result<String, String> {
        // The start's file already has what the page's own view reads.
        let known = |name: &&str| {
            own.zip(self.keys.get(*name))
                .is_some_and(|(own, keys)| keys.is_subset(own))
        };
        let ids: BTreeMap<_, _> = names
            .into_iter()
            .filter(|name| !known(name))
            .filter_map(|name| Some((name, self.ids.get(name)?)))
            .collect();
        let ids = serde_json::to_string(&ids).unwrap();
        let base = quote(self.tables[0].0);
        let (mut tables, mut loads) = ("{}".to_owned(), "{}".to_owned());
        let mut first = base.clone();
        if let Some(own) = own {
            let table: BTreeMap<_, _> = own.iter().map(|key| (key, self.base()[key])).collect();
            let table = quote(&serde_json::to_string(&table).unwrap());
            tables = format!("{{[{base}]:Object.assign(Object.create(null),JSON.parse({table}))}}");
            if let Some(id) = self.ids.get(START) {
                loads = format!("{{[{base}+{}]:true}}", quote(&format!("/{id}")));
            }
        } else {
            first = crate::texts::opening_choice(self.plan, census)?;
        }
        let js = crate::routes::select_template(
            include_str!("view-texts.js"),
            "fallback",
            self.edition.is_none(),
        );
        let js = crate::routes::select_template(&js, "open", own.is_none());
        let js = js
            .replace("/*lookup*/", &crate::texts::lookup(self.plan))
            .replace("/*first*/", &first)
            .replace("/*base*/", &base)
            .replace("/*loads*/", &loads)
            .replace("/*ids*/", &ids)
            .replace("/*tables*/", &tables);
        Ok(crate::events::compact_script(&js))
    }
}

/// Removes the one file of each language, unless the script of a page that no splitter took asks
/// for it.
fn drop_whole<'t>(files: &mut BTreeMap<String, Vec<u8>>, tags: impl Iterator<Item = &'t str>) {
    let ask = crate::texts::ask_whole("/");
    let mut pages = files.iter().filter(|(name, _)| name.ends_with(".html"));
    if !pages.any(|(_, page)| String::from_utf8_lossy(page).contains(&ask)) {
        for tag in tags {
            files.remove(&format!("{}/{tag}.json", crate::texts::DIR));
        }
    }
}

#[cfg(test)]
#[path = "view_texts_tests.rs"]
mod tests;
