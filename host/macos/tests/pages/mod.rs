use super::*;

/// Pages in the flow of their outlet, without `position="absolute"`.
#[test]
#[ignore = "builds a macOS app with an outlet and opens a page offscreen"]
fn a_page_opens_where_the_page_below_it_began() {
    let ws = workspace_root();
    let out = ws.join("target/macos-pages-window");
    let home = exercise_window(
        &ws.join("host/macos/tests/pages"),
        &out,
        "Pages",
        include_str!("PagesWindow.swift"),
        false,
    );
    for name in ["home.png", "far.png", "cover.png"] {
        fs::copy(home.path().join(name), out.join(name)).unwrap();
    }
}
