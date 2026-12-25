//! The program for one platform (LLP 1258.003 D4): the view without the arms that an `if` on
//! `exactPage().platform` never shows there.
//!
//! A condition is judged at its place in the tree, by the names bound there. Its span does not
//! identify it: a fragment called twice puts one span under two scopes.

use crate::ast::{BinOp, Component, Expr, File, Node};
use std::collections::BTreeSet;

/// The source that answers with the page's facts.
const PAGE: &str = "exactPage";

struct Platform<'a> {
    name: &'a str,
    known: &'a [&'a str],
}

/// A merged program before normalization, with only the arms for `platform`. `None` if no `if` of a
/// view compares the device's platform with one of the `known` names, so nothing can be left out.
///
/// An `@section` guard stays: normalization turns it into an `if` later. So does a condition that
/// can change or that another source answers.
pub fn select_platform(file: &File, platform: &str, known: &[&str]) -> Option<File> {
    let fragments = file.names.vnext().map(|vnext| &vnext.fragments);
    let mut views = (file.components.iter().map(|c| &c.view))
        .chain(fragments.into_iter().flatten().map(|(_, f)| &f.body));
    let compares =
        |node: &Node| matches!(node, Node::When { cond, .. } if platform_read(cond).is_some());
    // A module or an app source of that name answers instead of the device.
    let taken = file.modules.iter().any(|module| module.name == PAGE)
        || file.sources.iter().any(|source| source.name == PAGE);
    if taken || !known.contains(&platform) || !views.any(|view| Node::walk(view).any(compares)) {
        return None;
    }
    let mut selected = file.clone();
    // The whole program is normalized too, and reports a fragment that cannot expand.
    crate::normalize_vnext::expand_local_fragments(&mut selected).ok()?;
    let platform = Platform {
        name: platform,
        known,
    };
    let mut changed = false;
    for component in &mut selected.components {
        let pages = pages(component);
        changed |= !pages.is_empty() && platform.select(&mut component.view, &pages);
    }
    changed.then_some(selected)
}

/// The names of `component` that always hold the device's answer. A gate or a placeholder can
/// replace it.
fn pages(component: &Component) -> BTreeSet<String> {
    let resources = component.resources.iter();
    resources
        .filter(|r| r.source == PAGE && crate::inline::reads_device(r))
        .map(|r| r.name.clone())
        .collect()
}

impl Platform<'_> {
    /// Replace each decided `if` by its arm. Whether there was one.
    fn select(&self, nodes: &mut Vec<Node>, pages: &BTreeSet<String>) -> bool {
        let mut changed = false;
        let mut at = 0;
        while at < nodes.len() {
            if let Node::When {
                cond,
                then,
                otherwise,
                ..
            } = &mut nodes[at]
            {
                if let Some(holds) = self.answer(cond, pages) {
                    let arm = std::mem::take(if holds { then } else { otherwise });
                    nodes.splice(at..=at, arm);
                    changed = true;
                    continue;
                }
            }
            for (list, bound) in nodes[at].scoped_child_lists_mut() {
                changed |= if bound.iter().any(|name| pages.contains(name)) {
                    let mut visible = pages.clone();
                    visible.retain(|name| !bound.contains(name));
                    self.select(list, &visible)
                } else {
                    self.select(list, pages)
                };
            }
            at += 1;
        }
        changed
    }

    fn answer(&self, cond: &Expr, pages: &BTreeSet<String>) -> Option<bool> {
        let (page, name, equal) = platform_read(cond)?;
        let decided = pages.contains(page) && self.known.contains(&name);
        decided.then_some((name == self.name) == equal)
    }
}

/// `page.platform == "name"` as the page, the name and whether it is `==`, with the operands in
/// either order.
fn platform_read(cond: &Expr) -> Option<(&str, &str, bool)> {
    let Expr::Binary(op @ (BinOp::Eq | BinOp::Ne), left, right, _) = cond else {
        return None;
    };
    let (read, name) = match (&**left, &**right) {
        (read, Expr::Str(name, _)) | (Expr::Str(name, _), read) => (read, name),
        _ => return None,
    };
    match read {
        Expr::Member(page, field, _) if field == "platform" => match &**page {
            Expr::Ident(page, _) => Some((page, name, *op == BinOp::Eq)),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KNOWN: [&str; 3] = ["ios", "android", "web"];
    const DEVICE: &str = "  resource page = exactPage() as shape Page\n";

    fn parse(body: &str) -> File {
        let source = format!("type Page = {{ platform: string }}\n\ncomponent App:\n{body}");
        crate::parse(&source).expect("parses")
    }

    /// The texts and the undecided `if`s of the app for `platform`.
    fn shown(file: &File, platform: &str) -> Option<String> {
        let selected = select_platform(file, platform, &KNOWN)?;
        let view = &selected.components[0].view;
        let words = Node::walk(view).filter_map(|node| match node {
            Node::Element { positional, .. } => match positional.first() {
                Some(Expr::Str(text, _)) => Some(text.clone()),
                _ => None,
            },
            Node::When { .. } => Some("if".into()),
            _ => None,
        });
        Some(words.collect::<Vec<_>>().join(" "))
    }

    #[test]
    fn an_if_on_the_platform_becomes_its_arm() {
        let file = parse(&format!(
            "{DEVICE}  view:
    column:
      if page.platform == \"web\":
        text \"web\"
      elif \"ios\" != page.platform:
        text \"other\"
      else:
        text \"ios\"
      text \"end\"
"
        ));
        for (platform, texts) in [
            ("web", "web end"),
            ("android", "other end"),
            ("ios", "ios end"),
        ] {
            assert_eq!(shown(&file, platform).as_deref(), Some(texts));
        }
        assert_eq!(shown(&file, "watch"), None);
    }

    #[test]
    fn each_call_of_a_fragment_reads_the_page_of_its_own_place() {
        // The row's `page` is app data, under the span that the outer calls have too.
        let file = parse(&format!(
            "{DEVICE}  state rows: Page[] = [Page(platform=\"ios\")]
  fragment label():
    if page.platform == \"web\":
      text \"web\"
    else:
      text \"other\"
  view:
    column:
      label()
      for page in rows key=page.platform:
        label()
      label()
"
        ));
        assert_eq!(shown(&file, "web").as_deref(), Some("web if web other web"));
        assert_eq!(
            shown(&file, "ios").as_deref(),
            Some("other if web other other")
        );
    }

    #[test]
    fn a_condition_that_the_device_does_not_settle_keeps_both_arms() {
        for (declared, condition) in [
            ("  state page = Page(platform=\"ios\")\n", "page.platform == \"web\""),
            (
                "  state on = true\n  resource page = exactPage() when on as shape Page else empty()\n",
                "page.platform == \"web\"",
            ),
            ("  resource page = facts() as shape Page\n", "page.platform == \"web\""),
            (DEVICE, "page.platform == \"wbe\""),
            (DEVICE, "page.platform == \"web\" || true"),
            (DEVICE, "page.shell == \"web\""),
        ] {
            let file = parse(&format!(
                "{declared}  view:\n    column:\n      if {condition}:\n        text \"a\"\n"
            ));
            assert_eq!(shown(&file, "web"), None, "{declared}{condition}");
        }
    }

    #[test]
    fn a_module_that_answers_as_exact_page_is_not_the_device() {
        let mut file = parse(&format!(
            "{DEVICE}  view:\n    column:\n      if page.platform == \"web\":\n        text \"a\"\n"
        ));
        assert_eq!(shown(&file, "web").as_deref(), Some("a"));
        let source = "source exactPage() -> Page:\n  get \"/page\"\n";
        file.sources = crate::parse(source).expect("parses").sources;
        assert_eq!(file.sources.len(), 1);
        assert_eq!(shown(&file, "web"), None);
    }
}
