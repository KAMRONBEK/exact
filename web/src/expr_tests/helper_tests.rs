pub(super) fn helper_rows() -> Vec<(&'static str, String)> {
    use crate::expr::Helper;
    Helper::ALL
        .iter()
        .filter_map(|helper| {
            let name = match helper {
                Helper::Trig => "$trig",
                Helper::High => "$high",
                Helper::ExpKernel => "$expPoly",
                _ => helper.example()?.0,
            };
            Some((name, helper.published().into_owned()))
        })
        .collect()
}

/// The helpers a page defines and never calls outside their definitions.
pub(super) fn unused(html: &str) -> Vec<&'static str> {
    let uses = |script: &str, name: &str| match name {
        "$trig" => script.contains(name),
        _ => script.contains(&format!("{name}(")),
    };
    let helpers = helper_rows();
    let bare = helpers
        .iter()
        .fold(html.to_owned(), |h, (_, s)| h.replace(s, ""));
    let mut read = helpers
        .iter()
        .filter(|(name, _)| uses(&bare, name))
        .map(|(name, _)| *name)
        .collect::<std::collections::BTreeSet<_>>();
    loop {
        let before = read.len();
        for (name, source) in &helpers {
            if read.contains(name) {
                for (child, _) in &helpers {
                    if uses(source, child) {
                        read.insert(child);
                    }
                }
            }
        }
        if read.len() == before {
            break;
        }
    }
    helpers
        .iter()
        .filter(|(name, source)| html.contains(source) && !read.contains(name))
        .map(|(name, _)| *name)
        .collect()
}

#[test]
fn helper_uses_include_reachable_helper_dependencies_only() {
    use crate::expr::{Helper::Parsed, Helpers};
    let page = Helpers::default()
        .with(Parsed)
        .definitions(&crate::plan::Plan::new(&Default::default()), false, false)
        .unwrap();
    assert!(unused(&format!("{page}$parsed([],0)")).is_empty());
    assert_eq!(unused(&page), vec!["$num", "$parsed"]);
}

#[test]
fn unused_trig_helpers_are_refused() {
    use crate::expr::{Helper::*, Helpers};
    let all = Helpers::default()
        .with(Sin)
        .with(Cos)
        .definitions(&crate::plan::Plan::new(&Default::default()), false, false)
        .unwrap();
    assert_eq!(unused(&all), ["$trig", "$sin", "$cos"]);
    assert_eq!(unused(&format!("{all}$sin(0)")), ["$cos"]);
    assert_eq!(unused(&format!("{all}$cos(0)")), ["$sin"]);
}
