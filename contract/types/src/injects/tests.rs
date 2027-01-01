//! The walk reads each body once for the providers it can see, and answers as the walk of every
//! path does.
use super::*;
use std::fmt::Write;

/// Run with each check of a file: the walk of every path gives the same answer.
pub(super) fn same_as_every_path<'a>(
    checked: &Result<(), TypeError>,
    nodes: &'a [Node],
    provides: &'a [Binding],
    scope: &Scope,
    types: &Types,
    file: &'a File,
    unexpanded: &'a BTreeSet<String>,
) {
    let mut cache = InjectCache::new(file, unexpanded);
    cache.every_path = true;
    let every = check_paths(nodes, provides, scope, types, file, &mut cache);
    assert_eq!(*checked, every);
}

/// The nodes that a check of the page reads, once each and on every path.
fn visits(source: &str) -> (usize, usize) {
    let file = contract_syntax::parse(source).unwrap();
    let checked = crate::check(&file, |_| false).unwrap_or_else(|e| panic!("{e:?}\n{source}"));
    let (types, root) = (&checked.types, &checked.expanded.root);
    let scope = types.component_scope(root, &types.components[0]);
    let count = |every_path| {
        let mut cache = InjectCache::new(&file, &checked.expanded.unexpanded);
        cache.every_path = every_path;
        let root = &file.components[0];
        check_paths(&root.view, &root.provides, &scope, types, &file, &mut cache).unwrap();
        cache.visits
    };
    (count(false), count(true))
}

const LEAF: &str = "component Leaf:\n  inject:\n    tone: string\n  view:\n    text tone\n";

fn app(calls: &str) -> String {
    format!("component App:\n  state a = false\n  provide:\n    tone = \"app\"\n  view:\n    column:\n{calls}{LEAF}")
}

fn nested(depth: usize, call: impl Fn(usize) -> String) -> String {
    let mut out = String::new();
    for i in 0..depth {
        writeln!(out, "{}{}:", "  ".repeat(3 + i), call(i)).unwrap();
    }
    out + &"  ".repeat(3 + depth) + "Leaf()\n"
}

/// `depth` calls within each other, of a wrapper that draws `children` in two arms.
fn wrappers(depth: usize) -> String {
    app(&nested(depth, |_| "Wrap(a=a)".into()))
        + "component Wrap(a: bool):\n  slot\n  inject:\n    tone: string\n  view:\n    column(aria-label=tone, role=\"group\"):\n      if a:\n        children\n      else:\n        children\n"
}

/// `depth` wrappers that are each written with the next, which forward `children` from two places.
fn layers(depth: usize) -> String {
    let mut out = app("      Layer0(a=a):\n        Leaf()\n");
    for i in 0..depth {
        let next = format!("Layer{}(a=a):\n          children\n", i + 1);
        write!(out, "component Layer{i}(a: bool):\n  slot\n  inject:\n    tone: string\n  view:\n    column(aria-label=tone, role=\"group\"):\n      if a:\n        {next}      else:\n        {next}").unwrap();
    }
    out + &format!("component Layer{depth}(a: bool):\n  slot\n  inject:\n    tone: string\n  view:\n    column(aria-label=tone, role=\"group\"):\n      children\n")
}

/// `depth` components that each draw the next under one of two providers of the same name.
fn themes(depth: usize) -> String {
    let mut out = app("      Step0()\n");
    for i in 0..depth {
        let next = match i + 1 == depth {
            true => "Leaf".to_owned(),
            false => format!("Step{}", i + 1),
        };
        write!(
            out,
            "component Step{i}:\n  view:\n    column:\n      Light{i}()\n      Dark{i}()\n"
        )
        .unwrap();
        for theme in ["Light", "Dark"] {
            write!(out, "component {theme}{i}:\n  provide:\n    tone = \"{theme}\"\n  view:\n    {next}()\n").unwrap();
        }
    }
    out
}

#[test]
fn visits_grow_with_the_text_and_not_with_the_paths() {
    for (name, page) in [
        ("wrappers", wrappers as fn(usize) -> String),
        ("layers", layers),
        ("themes", themes),
    ] {
        let [(once6, _), (once8, every8), (once10, every10)] = [6, 8, 10].map(|d| visits(&page(d)));
        let all = format!("{name}: {once6}, {once8} of {every8}, {once10} of {every10}");
        assert!(every10 > 3 * every8, "{all}");
        // Each level adds as many visits, and in layers as many more again as there are levels.
        let step = once8 - once6;
        assert!(once10 - once8 <= step + step / 2, "{all}");
        assert!(once10 < every10 / 10, "{all}");
    }
}

#[test]
fn a_body_that_passed_is_read_again_below_another_provider() {
    let source = app("      Middle()\n      Wrong()\n")
        + "component Wrong:\n  provide:\n    tone = 1\n  view:\n    Middle()\n"
        + "component Middle:\n  view:\n    Pass():\n      Leaf()\n"
        + "component Pass:\n  slot\n  view:\n    children\n";
    let file = contract_syntax::parse(&source).unwrap();
    let error = crate::check(&file, |_| false).err().unwrap();
    assert_eq!(error.id, "type-provide", "{error:?}");
}

/// Pages of wrappers that call each other, with providers of a right and of a wrong type.
struct Pages(u64);

impl Pages {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }

    fn tone(&mut self) -> &'static str {
        ["1", "\"x\"", "\"y\"", "\"z\""][self.below(4) as usize]
    }

    /// Nodes in the view of wrapper `of`, or of the page, which is after all the wrappers.
    fn nodes(&mut self, out: &mut String, of: u64, indent: usize, deep: u64) {
        for _ in 0..=self.below(2) {
            let pad = "  ".repeat(indent);
            match self.below(if deep == 0 { 3 } else { 8 }) {
                0 => writeln!(out, "{pad}text \"t\"").unwrap(),
                1 => writeln!(out, "{pad}Leaf()").unwrap(),
                2 if of < WRAPPERS => {
                    let slot = ["children", "@foot"][self.below(2) as usize];
                    writeln!(out, "{pad}{slot}").unwrap();
                }
                2 => writeln!(out, "{pad}Leaf()").unwrap(),
                3 => {
                    writeln!(out, "{pad}if a:").unwrap();
                    self.nodes(out, of, indent + 1, deep - 1);
                    writeln!(out, "{pad}else:").unwrap();
                    self.nodes(out, of, indent + 1, deep - 1);
                }
                4 => {
                    let columns = [1, 1, 100][self.below(3) as usize];
                    for i in 0..columns {
                        writeln!(out, "{}column:", "  ".repeat(indent + i)).unwrap();
                    }
                    self.nodes(out, of, indent + columns, deep - 1);
                }
                _ if of == 0 => writeln!(out, "{pad}children").unwrap(),
                _ => {
                    writeln!(out, "{pad}Wrap{}(a=a):", self.below(of)).unwrap();
                    self.nodes(out, of, indent + 1, deep - 1);
                    if self.below(2) == 0 {
                        writeln!(out, "{pad}  @foot:").unwrap();
                        self.nodes(out, of, indent + 2, deep - 1);
                    }
                }
            }
        }
    }

    fn page(&mut self) -> String {
        let mut out = format!(
            "component App:\n  state a = false\n  provide:\n    tone = {}\n  view:\n    column:\n",
            ["\"x\"", "\"y\""][self.below(2) as usize]
        );
        self.nodes(&mut out, WRAPPERS, 3, 4);
        for i in 0..WRAPPERS {
            writeln!(out, "component Wrap{i}(a: bool, @foot?: view):").unwrap();
            match self.below(3) {
                0 => write!(out, "  slot:\n    hint = {}\n", self.tone()).unwrap(),
                _ => out += "  slot\n",
            }
            if self.below(3) == 0 {
                write!(out, "  provide:\n    tone = {}\n", self.tone()).unwrap();
            }
            out += "  view:\n    column:\n";
            self.nodes(&mut out, i, 3, 2);
            out += "      children\n      @foot\n";
        }
        out + "component Leaf:\n  inject:\n    tone: string\n    hint: string = \"\"\n  view:\n    text tone\n"
    }
}

const WRAPPERS: u64 = 5;

/// `same_as_every_path` compares the first error of each page, and the pages reach each kind.
#[test]
fn pages_are_refused_as_on_every_path() {
    let mut pages = Pages(7);
    let (mut passed, mut provide, mut deep) = (0, 0, 0);
    for _ in 0..240 {
        let source = pages.page();
        let file = contract_syntax::parse(&source).unwrap_or_else(|e| panic!("{e:?}\n{source}"));
        match crate::check_all(&file, false, |_| false, None) {
            Ok(_) => passed += 1,
            Err(errors) => {
                provide += usize::from(errors.iter().any(|e| e.id == "type-provide"));
                deep += usize::from(errors.iter().any(|e| e.id == "syntax-inline-depth"));
            }
        }
    }
    assert!(
        passed > 50 && provide > 50 && deep >= 10,
        "{passed} {provide} {deep}"
    );
}
