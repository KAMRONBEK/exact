#![cfg(target_os = "macos")]
//! The uniform renderer in an iOS app (LLP 1172.023.007).

#[path = "navigation_forms/observer.rs"]
mod observer;

use exact_apple_tool::{build, simulator::Simulator, Result};
use std::fs;

/// UIKit's views say where a label is, and the screen what the renderer drew beside it: in a list
/// and over it, on a page that a push brings in and that could scroll, in a part of it that is always
/// dark, on a page with a navigation bar, in a list of many groups, in a dialog, while a button is
/// held, and after a press on the page. UIKit selects in a text that a person may select, and follows
/// its links, a copied picture of an element has what it shows, and a button that UIKit turns off is
/// fainter. A second app does not extend under the system's bars: there UIKit moves what is beside the
/// pages, and a page that a list fills, for the navigation's bar. A third app keeps its rows in a
/// collection.
#[test]
#[ignore = "builds a UIKit product and drives it on a fresh simulator"]
fn the_drawing_is_where_the_views_are() -> Result<()> {
    let device = Simulator::fresh_named("uniform")?;
    let scoped = |text: &str| text.replace("{scope}", "@exact");
    for (checks, needs, source) in [
        (
            "pages",
            r#""data":["markdown-links"],"packages":["{scope}/clipboard"],"grants":["clipboard.read","clipboard.write"],"#,
            include_str!("uniform/app.contract"),
        ),
        ("bar", "", include_str!("uniform/bar.contract")),
        ("notes", "", include_str!("uniform/notes.contract")),
    ] {
        let test = include_str!("uniform/Observe.swift").replace("CHECKS", checks);
        drive(&device, &scoped(needs), &scoped(source), &test)?;
    }
    Ok(())
}

/// UIKit moves a row that is dragged and the rows that make room for it, lifts what a menu is for, and
/// shows an element for as long as it takes to leave. Each has its drawing with it.
#[test]
#[ignore = "builds a UIKit product and drives it on a fresh simulator"]
fn what_uikit_moves_has_its_drawing() -> Result<()> {
    let device = Simulator::fresh_named("uniform-moves")?;
    let page = include_str!("uniform/moves.contract");
    drive(&device, "", page, include_str!("uniform/Moves.swift"))
}

fn drive(device: &Simulator, needs: &str, source: &str, test: &str) -> Result<()> {
    let fixture = tempfile::tempdir().map_err(|e| e.to_string())?;
    let entry = fixture.path().join("app.contract");
    fs::write(
        fixture.path().join("app.json"),
        format!(
            r#"{{"app":{{"id":"org.example.uniform","name":"Uniform"}},{needs}"renderer":"uniform"}}"#
        ),
    )
    .map_err(|e| e.to_string())?;
    fs::write(&entry, source).map_err(|e| e.to_string())?;
    let options = build::Options {
        simulator: true,
        development: false,
        reference: false,
    };
    let product = build::build_app_from(options, "uniform", &entry)?;
    let program = fs::read(&product.executable).map_err(|e| e.to_string())?;
    let name = b"the uniform renderer";
    assert!(program.windows(name.len()).any(|part| part == name));
    observer::install(&device.id, &product.bundle)?;
    let test = test.replace("BUNDLE_ID", &product.identifier);
    observer::observe(&device.id, fixture.path(), &test, "UniformTests").map(drop)
}
