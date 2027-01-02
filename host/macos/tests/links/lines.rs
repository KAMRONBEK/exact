use super::parity_source;

#[test]
fn appkit_font_leading() {
    check_line_mutations(
        "checkFontLeading()",
        &[(
            "let loose = bits & 0x8000 != 0",
            "let loose = false",
            "leading at",
        )],
    );
}

#[test]
fn appkit_editors_raise_only_the_lines_with_taller_glyphs() {
    check_line_mutations(
        "checkEditorLines()\ncheckEditorMarks()",
        &[
            ("ceil(ink.maxY) + headroom", "box.above", "editor ink"),
            (
                "editorFallback(textLayoutManager, fallback)",
                "editorFallback(textLayoutManager, fallback && grows)",
                "fixed editor lost a tall line at zero",
            ),
            ("glyphs.length -= 1", "glyphs.length -= 0", "editor fit"),
            (
                "fixed == nil && (grows || authored == nil)",
                "fixed == nil",
                "fixed editor overrode authored height",
            ),
            (
                "guard box != own else { return }",
                "guard box != own, row.length == text.length else { return }",
                "wrapped editor of",
            ),
            (
                "CTTypesetterSuggestLineBreak(typesetter, start, limit)",
                "text.length - start",
                "wrapped editor of",
            ),
        ],
    );
}

fn check_line_mutations(check: &str, mutations: &[(&str, &str, &str)]) {
    let (source, flags) = parity_source(check);
    let run = |source: &str| {
        let tmp = tempfile::tempdir().unwrap();
        let (main, bin) = (tmp.path().join("main.swift"), tmp.path().join("main"));
        std::fs::write(&main, source).unwrap();
        let mut compile = std::process::Command::new("xcrun");
        compile.arg("swiftc").arg(&main).arg("-o").arg(&bin);
        assert!(compile.args(&flags).status().unwrap().success());
        let output = std::process::Command::new(&bin).output().unwrap();
        let errors = String::from_utf8_lossy(&output.stderr).into_owned();
        (output.status.success(), errors)
    };
    let (passed, errors) = run(&source);
    assert!(passed, "{errors}");
    for &(find, replace, expected) in mutations {
        assert_eq!(source.matches(find).count(), 1, "{find}");
        let (passed, errors) = run(&source.replace(find, replace));
        assert!(!passed && errors.contains(expected), "{find}: {errors}");
    }
}

#[test]
fn a_distance_or_an_underlined_parent_links_the_painter() {
    use super::{emit_links, select_for_plan, MacosAppConfig};
    let config = MacosAppConfig::defaults_for("Lines");
    for (body, linked) in [
        (
            r#"text "Under" user-select="text" text-decoration="underline #245c46""#,
            false,
        ),
        (
            r#"text "Under" user-select="text" text-decoration="underline" text-underline-offset=4"#,
            true,
        ),
        (
            r#"column text-decoration="underline":
      text "Under" user-select="text" font-size=30 text-decoration="underline""#,
            true,
        ),
    ] {
        let plan = contract::compile(&format!("component App:\n  view:\n    {body}\n")).unwrap();
        let (_, links) = emit_links(&select_for_plan(&plan, &config, true));
        assert_eq!(links.contains("func drawUnderlines("), linked);
        assert_eq!(links.contains("func underlineReader("), linked);
    }
}
