use super::exercise_list_fixture;

#[test]
#[ignore = "moves the pointer over drawings, pictures and text in an offscreen AppKit window"]
fn pointer_over_leaves_on_appkit() {
    exercise_list_fixture(
        false,
        "Leaves",
        include_str!("leaves.contract"),
        include_str!("LeavesWindow.swift"),
    );
}
