//! `contextmenu` on iOS: which element takes it, and the character that it names.
use super::*;

#[test]
#[ignore = "holds, presses and clicks elements on an owned iPad simulator"]
fn a_context_click_runs_the_nearest_handler_once() -> exact_apple_tool::Result<()> {
    check_fixture_on(
        exact_apple_tool::simulator::Simulator::pad,
        "context-click",
        "context_click/app.contract",
        "testContextClicks",
        include_str!("../context_click/Observe.swift"),
    )
}

#[test]
#[ignore = "holds each character of system and engine-shaped text on an owned iOS simulator"]
fn a_context_click_names_its_character() -> exact_apple_tool::Result<()> {
    let own = repo_root().join("apple/tool/tests/character_range");
    let source = fs::read_to_string(own.join("app.contract")).unwrap();
    // One balanced text and the engine shapes the text of the whole app.
    let shaped = source.replace(
        "testId=\"plain\"",
        "text-wrap-style=\"balance\" testId=\"plain\"",
    );
    for (name, contract) in [("characters", source), ("shaped-characters", shaped)] {
        let app = tempfile::tempdir().unwrap();
        fs::copy(own.join("app.json"), app.path().join("app.json")).unwrap();
        fs::write(app.path().join("app.contract"), contract).unwrap();
        check_native_fixture(
            name,
            app.path().join("app.contract").to_str().unwrap(),
            "testCharacterRanges",
            include_str!("../character_range/Observe.swift"),
        )?;
    }
    Ok(())
}
