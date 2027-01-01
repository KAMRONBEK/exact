use super::{expand_checked, expand_checked_selective, Expanded};
use crate::SyntaxError;
use std::collections::BTreeSet;

const WRAPS: &str = "
type Page = { name: string }
component Two(a: bool)
  slot
  view
    if a
      row
        children
    else
      column
        children
component Mixed(rows: string[])
  slot
  view
    column
      children
      for row in rows key=row
        children
component Twice
  slot
  view
    column
      children
      children
component Lists(a: bool)
  slot
  view
    if a
      for row in [1, 2] key=row
        children
    else
      for row in [3] key=row
        children
component Count
  state n = 0
  action add
    n = n + 1
  view
    button press=add
      text `${n}`
component Ask
  resource page = load() as shape Page
  view
    text page.name
component Work
  state n = 0
  action add
    n = n + 1
  task count mount
    every(1000, add)
  view
    text `${n}`
";

fn page(view: &str) -> String {
    format!("component App\n  view\n    column\n{view}{WRAPS}")
}

fn expand(source: &str) -> [(Expanded, Vec<SyntaxError>); 2] {
    let file = crate::parse(source).unwrap();
    let shared = expand_checked_selective(&file, true, &BTreeSet::new(), true);
    [expand_checked(&file, false), shared]
}

/// The nodes as written, without the numbers that tell expansions apart.
fn written(expanded: &Expanded) -> String {
    let mut text = format!("{:?}", expanded.root.view);
    for number in ["#", "instance: ", "tag: "] {
        let mut parts = text.split(number);
        let first = parts.next().unwrap().to_owned();
        text = parts.fold(first, |text, part| {
            text + number + part.trim_start_matches(|c: char| c.is_ascii_digit())
        });
    }
    text
}

#[test]
fn places_that_repeat_a_fill_read_the_same_nodes() {
    for (view, held) in [
        ("      Two(a=true)\n        Count()\n", 3),
        (
            "      Two(a=true)\n        Two(a=false)\n          Two(a=true)\n            Count()\n",
            5,
        ),
        // The second call has a fill of its own.
        (
            "      Two(a=true)\n        Count()\n      Two(a=true)\n        Count()\n",
            5,
        ),
    ] {
        let source = page(view);
        let [(copies, errors), (shared, none)] = expand(&source);
        assert!(errors.is_empty() && none.is_empty(), "{errors:?} {none:?}");
        assert_eq!(written(&copies), written(&shared), "{view}");
        assert!(shared.repeats && !copies.repeats, "{view}");
        assert_eq!(shared.instances.len(), held, "{view}");
        let places: usize = (0..held).map(|at| shared.times(at)).sum();
        assert_eq!(places, copies.instances.len(), "{view}");
    }
}

#[test]
fn a_place_that_differs_for_the_fill_expands_it() {
    for view in [
        "      Mixed(rows=[\"a\"])\n        Count()\n",
        "      Twice()\n        Count()\n",
        "      Lists(a=true)\n        Count()\n",
        "      Two(a=true)\n        Ask()\n",
        "      Two(a=true)\n        Work()\n",
    ] {
        let [(copies, before), (shared, after)] = expand(&page(view));
        assert_eq!(before, after, "{view}");
        assert!(!shared.repeats, "{view}");
        assert_eq!(copies.root.view, shared.root.view, "{view}");
        assert_eq!(copies.instances.len(), shared.instances.len(), "{view}");
    }
}

/// Nested calls double the copies. The refusal comes at the same place with the same words.
#[test]
fn a_repeated_fill_counts_toward_the_copy_limit() {
    for (depth, refused) in [(12, false), (13, true)] {
        let mut view = String::new();
        for level in 0..depth {
            view += &format!("{}Two(a=true)\n", "  ".repeat(3 + level));
        }
        view += &format!("{}Count()\n", "  ".repeat(3 + depth));
        let [(_, before), (_, after)] = expand(&page(&view));
        assert_eq!(before, after, "{depth}");
        assert_eq!(!before.is_empty(), refused, "{depth}: {before:?}");
    }
}
