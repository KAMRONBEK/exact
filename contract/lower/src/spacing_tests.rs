use exact_kernel_style::PropId;
use exact_plan::{BindingKind, Opcode, Plan, StrId};

/// Five views, each with an element that has a test id. `added` stands in the third.
fn source(added: &str, select: impl Fn(usize) -> String) -> String {
    let mut routes = String::from("routes nav:\n  home \"/\"\n");
    let mut views = String::new();
    for page in 1..6 {
        routes += &format!("  page{page} \"/page{page}\"\n");
        views += &format!(
            "      if {}:\n        column testId=\"view{page}\":\n          text `Page {page} ${{n}}`\n",
            select(page)
        );
        if page == 3 {
            views += added;
        }
    }
    format!("{routes}component App:\n  state n = 0\n  derive page = top(nav).name\n  derive third = page == \"page3\"\n  view:\n    column:\n{views}      text \"After\" testId=\"after\"\n")
}

fn lowered(source: &str, spaced_views: bool) -> Plan {
    let file = contract_syntax::parse(source).unwrap();
    let checked = contract_types::check(&file, crate::is_module_tag).unwrap();
    let analysis = contract_analyze::check(&checked).unwrap();
    let options = crate::LowerOptions {
        spaced_views,
        ..Default::default()
    };
    let (plan, _) = crate::lower_all_with_options(
        &checked,
        &analysis,
        None,
        false,
        crate::Profile::Web,
        None,
        crate::ComponentTier::default(),
        options,
        None,
    )
    .unwrap();
    plan
}

/// The numbers of the element with `id`, of its first binding and of the region that holds it.
fn numbers(plan: &Plan, id: &str) -> (usize, u32, Option<u32>) {
    let text = (plan.strings.iter().position(|s| s == id)).expect("the test id") as u32;
    assert_eq!(plan.str(StrId(text)), id);
    let mut code = vec![Opcode::Str as u8];
    code.extend(text.to_le_bytes());
    for (at, node) in plan.nodes.iter().enumerate() {
        for binding in node.bindings.iter() {
            let row = plan.bindings.get(binding.0 as usize).unwrap();
            if row.kind == BindingKind::Prop
                && row.id == PropId::TestId as u16
                && plan.read_code(plan.code(row.expr)).0.starts_with(&code)
            {
                let first = node.bindings.iter().next().unwrap().0;
                let region = node.arm.map(|arm| plan.arm(arm).region.0);
                return (at, first, region);
            }
        }
    }
    panic!("no element {id}");
}

const ADDED: [&str; 3] = [
    "          text \"One\" padding=4\n",
    "          row testId=\"row\":\n            text \"One\"\n            text \"Two\"\n",
    "          if n > 2:\n            text \"Above\"\n",
];

#[test]
fn an_element_added_to_a_view_leaves_the_numbers_of_the_later_ones() {
    type Select = fn(usize) -> String;
    let selects: [Select; 2] = [
        |page| format!("top(nav).name == \"page{page}\""),
        |page| match page {
            3 => "third".into(),
            _ => format!("page == \"page{page}\""),
        },
    ];
    for select in selects {
        for added in ADDED {
            let places = |spaced| {
                ["", added].map(|added| {
                    let plan = lowered(&source(added, select), spaced);
                    ["view1", "view2", "view3", "view4", "view5", "after"]
                        .map(|id| numbers(&plan, id))
                })
            };
            let [before, after] = places(true);
            assert_eq!(before, after, "{added}");
            // Without fillers the same edit moves the later views.
            let [before, after] = places(false);
            assert_eq!(before[..3], after[..3]);
            assert!((3..6).all(|i| before[i] != after[i]), "{added}");
        }
    }
}

/// Two components that are compiled once, each used often enough to be. `added` stands in the first.
#[test]
fn an_element_added_to_a_shared_component_leaves_the_numbers_of_the_next_one() {
    let source = |added: &str| {
        let uses: String = (0..9)
            .map(|n| format!("      First(n={n})\n      Second(n={n})\n"))
            .collect();
        let component = |name: &str, added: &str| {
            format!("component {name}(n: number):\n  view:\n    column:\n      text `{name} ${{n}}` testId=\"{name}\"\n{added}")
        };
        format!(
            "routes nav:\n  home \"/\"\ncomponent App:\n  view:\n    column:\n{uses}{}{}",
            component("First", added),
            component("Second", "")
        )
    };
    let places = |spaced| {
        ["", "      text \"One\" padding=4\n"].map(|added| {
            let plan = lowered(&source(added), spaced);
            assert_eq!(plan.component_defs.len(), 2);
            numbers(&plan, "Second")
        })
    };
    let [before, after] = places(true);
    assert_eq!(before, after);
    let [before, after] = places(false);
    assert_ne!(before, after);
}

#[test]
fn only_a_view_of_a_route_gets_room() {
    let local = source("", |page| format!("n == {page}"));
    assert_eq!(
        lowered(&local, true).nodes.len(),
        lowered(&local, false).nodes.len()
    );
}

/// A view of hundreds of elements has more free rows than a small one, and few beside its own.
#[test]
fn a_large_view_gets_more_room() {
    let select = |page| format!("page == \"page{page}\"");
    let rows = |n| "          text `Row ${n}` padding=4\n".repeat(n);
    let last = |n| numbers(&lowered(&source(&rows(n), select), true), "view4");
    assert_eq!(last(520), last(600));
    assert_ne!(last(520), last(800));
    let nodes = |spaced| lowered(&source(&rows(2000), select), spaced).nodes.len();
    assert!(nodes(true) - nodes(false) < 400);
}
