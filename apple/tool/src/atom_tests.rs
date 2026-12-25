use super::*;

const SOURCE: &str = include_str!("../tests/fields/atoms.contract");

#[test]
fn each_atom_kind_links_its_measures_and_its_colours() {
    let source = format!("theme:\n  ink=\"light-dark(#112233, #ddeeff)\"\n\n{SOURCE}")
        .replace(r#"color="light-dark(#112233, #ddeeff)""#, r#"color="ink""#);
    let (app, plan) = compile_ios_plan(&source);
    admit_ios_plan(&plan, app.path(), false).unwrap();
    let links = link::emit_uikit(&plan, false, false, true, false).unwrap();
    let [ink, dark, white, edge] = [0x112233ffu32, 0xddeeffff, 0xffffffff, 0x777777ff];
    for row in [
        "\"rank\") => Some(exact_core_plan::AtomRoom { padding: Some([0.0, 0.0]), icon: Some([0.0, 0.9]), gap: Some([0.0, 0.0]), border: 0.0 })".into(),
        "\"rank\") => Some(exact_core_plan::AtomPaint { ink: None, fill: Some([0, 0]), border: None, radius: None, underline: false })".into(),
        "\"who\") => Some(exact_core_plan::AtomRoom { padding: None, icon: None, gap: None, border: 1.0 })".into(),
        format!("\"who\") => Some(exact_core_plan::AtomPaint {{ ink: Some([{ink}, {dark}]), fill: Some([{white}, {white}]), border: Some([{edge}, {edge}]), radius: None, underline: false }})"),
        // `inf` is no Rust literal.
        "\"huge\") => Some(exact_core_plan::AtomRoom { padding: None, icon: Some([3.4028235e38, 0.0]), gap: None, border: 0.0 })".into(),
        // A face can name a fixed colour of the theme.
        format!("\"ink\" => Some([{ink}, {dark}])"),
    ] {
        assert!(links.contains(&row), "{row}\n{links}");
    }
    // A face can give the pill another ink, which such a border follows.
    let (_, plan) =
        compile_ios_plan(&source.replace("1px solid #777777", "1px solid currentcolor"));
    let links = link::emit_uikit(&plan, false, false, true, false).unwrap();
    assert!(
        links.contains("border: None, radius: None, underline: false }),\n"),
        "{links}"
    );
    assert!(!links.contains("border: Some(["), "{links}");
    let (_, plain) = compile_ios_plan("component App:\n  view:\n    text \"Hi\"\n");
    let links = link::emit_uikit(&plain, false, false, true, false).unwrap();
    assert!(!links.contains("atoms:"));
}

#[test]
fn an_atom_ios_cannot_draw_names_its_repair() {
    let who = r##"color="light-dark(#112233, #ddeeff)" background-color="#ffffff" border="1px solid #777777""##;
    assert!(SOURCE.contains(who));
    for (paint, words) in [
        (r##"outline="1px solid #777777""##, ["atom who", "`border`"]),
        (
            r##"color="#112233" background-color="currentcolor""##,
            ["atom who", "`background-color`"],
        ),
    ] {
        let (app, plan) = compile_ios_plan(&SOURCE.replace(who, paint));
        for links in [false, true] {
            let errors = check_ios_plan(&plan, app.path(), false, links).unwrap_err();
            let named = |e: &IosAdmissionRefusal| words.iter().all(|w| e.message.contains(w));
            assert!(errors.iter().any(named), "{errors:?}");
        }
    }
    let heading = "      text \"Another title\" text-wrap=\"balance\"\n";
    let (app, plan) = compile_ios_plan(&format!("{SOURCE}{heading}"));
    let errors = admit_ios_plan(&plan, app.path(), false).unwrap_err();
    let named = |e: &IosAdmissionRefusal| e.message.contains("Tier-2 text cannot draw");
    assert!(errors.iter().any(named), "{errors:?}");
}

#[test]
fn a_markdown_and_a_plain_field_draw_their_atoms() {
    for markup in ["markup=\"markdown\"", "markup=\"none\"", ""] {
        let (app, plan) = compile_ios_plan(&format!(
            "{SOURCE}      textarea aria-label=\"To\" value=\"[Kim](who:2)\" atoms=\"who\" atomFaces=faces {markup}\n"
        ));
        admit_ios_plan(&plan, app.path(), false).unwrap();
        assert!(exact_core_plan::field_atoms(&plan), "{markup}");
        assert!(crate::selection::markdown_editor(&plan), "{markup}");
    }
    let (_, plan) = compile_ios_plan(SOURCE);
    assert!(!exact_core_plan::field_atoms(&plan));
}
