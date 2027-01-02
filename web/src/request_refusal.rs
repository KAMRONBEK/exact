//! What the visitor and the server's log get when a request route has no page (LLP 1153.004 §5).
use super::{Answer, Plan};
use crate::{diagnostic, provenance::NodeRanges};
use exact_diag::{Diagnostic, Range};
use exact_plan::{BindingsId, ResourcesId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

fn page(lang: Option<&str>, status: u16) -> String {
    let tag = lang.unwrap_or("en");
    let language = tag
        .split('-')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let text = match language.as_str() {
        "fr" => "Page indisponible",
        "es" => "Página no disponible",
        "de" => "Seite nicht verfügbar",
        "it" => "Pagina non disponibile",
        "pt" => "Página indisponível",
        "ja" => "ページを表示できません",
        "zh" => "页面暂时无法显示",
        "ko" => "페이지를 표시할 수 없습니다",
        "ar" => "الصفحة غير متاحة",
        "ur" => "صفحہ دستیاب نہیں ہے",
        "he" => "הדף אינו זמין",
        "ru" => "Страница недоступна",
        "hi" => "पेज उपलब्ध नहीं है",
        "en" => "This route cannot be served",
        _ => return page(None, status),
    };
    let tag = crate::sanitize::escape(tag);
    let dir = if matches!(language.as_str(), "ar" | "ur" | "he") {
        r#" dir="rtl""#
    } else {
        ""
    };
    format!(
        r#"<!doctype html><html lang="{tag}"{dir}><meta charset="utf-8"><title>{status}</title><h1>{text}</h1>"#
    )
}

#[derive(Clone, Debug)]
pub(super) struct Refusal {
    /// It can quote a parameter or a reply when a request caused it.
    pub why: String,
    pub cause: Cause,
}

#[derive(Clone, Debug)]
pub(super) struct Cause {
    code: String,
    /// The part of the plan: `node:3`, `handler:3` or `binding:7`, as the census names it, or
    /// `resource:item`.
    site: String,
}

impl Refusal {
    pub fn at(site: String, refusal: impl Into<Self>) -> Self {
        let mut refusal = refusal.into();
        refusal.cause.site = site;
        refusal
    }

    pub fn resource(name: &str, refusal: impl Into<Self>) -> Self {
        Self::at(format!("resource:{name}"), refusal)
    }

    /// A fault of the machine or the host, and not of the app.
    pub fn environment(why: impl Into<String>) -> Self {
        Diagnostic::new(diagnostic::IO, why).into()
    }
}

impl From<Diagnostic> for Refusal {
    fn from(d: Diagnostic) -> Self {
        Self {
            why: d.message,
            cause: Cause {
                code: d.id,
                site: String::new(),
            },
        }
    }
}

impl From<String> for Refusal {
    fn from(why: String) -> Self {
        Diagnostic::new(diagnostic::STATIC, why).into()
    }
}

impl From<&str> for Refusal {
    fn from(why: &str) -> Self {
        why.to_owned().into()
    }
}

/// The file, line and column of a declaration. The file is an index into [`Places::files`].
type Place = (usize, usize, usize);

/// Where the app declares each part of the plan that a refusal can name. A deployed server has
/// no sources, so the build computes it.
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Places {
    #[serde(skip)]
    pub(super) external: Option<(std::path::PathBuf, String)>,
    #[serde(skip)]
    loaded: std::sync::OnceLock<Option<Box<Places>>>,
    root: Option<String>,
    files: Vec<String>,
    nodes: Vec<Option<Place>>,
    bindings: Vec<Option<Place>>,
    resources: BTreeMap<String, Place>,
}

impl Places {
    pub fn new(plan: &Plan) -> Self {
        let mut places = Self::default();
        let Some((map, app)) = plan.places else {
            return places;
        };
        places.root = map.root_component_name().map(str::to_owned);
        let mut ranges = NodeRanges::new(map);
        places.bindings = vec![None; plan.bindings.len()];
        for (site, node) in plan.nodes.iter().enumerate() {
            let declared = ranges.range(site, app).ok();
            let declared = declared.map(|range| places.place(range));
            places.nodes.push(declared);
            for id in node.bindings.iter() {
                if places.bindings[id.0 as usize].is_none() {
                    let binding = plan.binding(BindingsId(id.0));
                    let written = ranges.binding(site, &binding, app);
                    let written = written.map(|range| places.place(range));
                    places.bindings[id.0 as usize] = written.or(declared);
                }
            }
        }
        for (i, row) in plan.resources.iter().enumerate() {
            if let Some(range) = ranges.resource(ResourcesId(i as u32), app) {
                let place = places.place(range);
                places.resources.insert(plan.str(row.name).into(), place);
            }
        }
        places
    }

    fn place(&mut self, range: Range) -> Place {
        let known = self.files.iter().position(|file| *file == range.file);
        let file = known.unwrap_or_else(|| {
            self.files.push(range.file);
            self.files.len() - 1
        });
        (file, range.line, range.column)
    }

    fn find(&self, site: &str) -> Option<String> {
        let (kind, id) = site.split_once(':')?;
        let row = |rows: &[Option<Place>]| {
            let index: usize = id.split(':').next()?.parse().ok()?;
            *rows.get(index)?
        };
        let (file, line, column) = match kind {
            "node" | "handler" => row(&self.nodes),
            "binding" => row(&self.bindings),
            "resource" => self.resources.get(id).copied(),
            _ => None,
        }?;
        Some(format!("{}:{line}:{column}", self.files.get(file)?))
    }

    fn location(&self, site: &str) -> Option<String> {
        if let Some((path, pin)) = &self.external {
            return match self
                .loaded
                .get_or_init(|| super::archive::read_places(path, pin).map(Box::new))
            {
                Some(places) => places.location(site),
                None => Some("source locations unavailable".into()),
            };
        }
        let root = self.root.as_ref();
        self.find(site)
            .or_else(|| root.map(|name| format!("component {name}")))
    }

    pub fn explain(
        &self,
        answer: &mut Answer,
        pattern: &str,
        prepared: bool,
        lang: Option<&str>,
        elapsed_ms: u128,
    ) {
        let Some(cause) = answer.cause.take() else {
            return;
        };
        let mut parts = Vec::new();
        let gateway = matches!(answer.status, 502 | 504);
        if gateway {
            parts.push(format!("{} in {elapsed_ms} ms", answer.status));
            if let Some(name) = cause.site.strip_prefix("resource:") {
                parts.push(format!("resource {name}"));
            }
        }
        parts.extend(self.location(&cause.site));
        if !gateway {
            parts.push(cause.code);
        }
        // Only preparation and fixed gateway messages are independent of request data.
        if prepared || gateway {
            parts.extend(answer.refusal.clone());
        }
        answer.html = page(lang, answer.status);
        let line = format!("Cannot serve {pattern}: {}", parts.join(": "));
        answer.log = Some(line.replace(['\r', '\n'], " "));
    }
}

#[cfg(test)]
mod tests {
    use super::page;

    #[test]
    fn every_language_has_a_page_of_its_own() {
        let english = page(None, 502);
        let mut pages = vec![english.clone()];
        for language in [
            "fr", "es", "de", "it", "pt", "ja", "zh", "ko", "ar", "ur", "he", "ru", "hi",
        ] {
            let html = page(Some(&format!("{language}-X")), 502);
            assert!(html.contains(&format!(r#"lang="{language}-X""#)), "{html}");
            let rtl = ["ar", "ur", "he"].contains(&language);
            assert_eq!(html.contains(r#" dir="rtl""#), rtl, "{html}");
            let text = html.split("<h1>").nth(1).unwrap().to_owned();
            assert!(!pages.iter().any(|page| page.ends_with(&text)), "{html}");
            pages.push(html);
        }
        assert_eq!(page(Some("tlh"), 502), english);
    }
}
