use super::*;

fn visits(depth: usize) -> usize {
    let mut source = String::from("component App\n  view\n    column\n");
    for level in 0..depth {
        source += &format!("{}Twice()\n", "  ".repeat(level + 3));
    }
    source += &format!("{}text \"x\"\n", "  ".repeat(depth + 3));
    source += "component Twice()\n  slot\n  view\n    column\n      children\n      children\n";
    let file = contract_syntax::parse(&source).unwrap();
    let checked = contract_types::check(&file, crate::is_module_tag).unwrap();
    assert!(!checked.expanded.unexpanded.is_empty());
    let repeats = Repeats::of(&checked.expanded.root.view, checked.expanded.repeats);
    let names = Names::read(&file, &checked.expanded, &repeats);
    assert!(names.out.is_empty());
    names.visits
}

#[test]
fn the_children_of_nested_calls_are_read_once() {
    let (half, full) = (visits(12), visits(24));
    assert!(full <= 2 * half, "{half} visits, then {full}");
}
