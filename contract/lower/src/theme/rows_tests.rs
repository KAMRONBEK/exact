use super::*;

/// A check uses its own isolated `LowerCx` and carries no cross-call state.
#[test]
fn a_check_is_isolated_with_no_shared_state() {
    let design = forma::parse("forma t\n\ntheme\n  gap = 10px\n").unwrap();
    let folded = forma::check_design(design.clone(), &super::super::vocab()).unwrap();
    let row = Row {
        attr: Attr {
            name: "padding".into(),
            value: Expr::Str("gap".into(), Span::default()),
            span: Span::default(),
            written: true,
        },
        places: vec![Place::plain(Span::default())],
        fonts: None,
        computed: None,
        within: None,
    };
    let broken = check(&[row], &["gap"], &design, &folded, || None, &[], &[]);
    assert!(broken.is_empty());
}

/// A style's row is keyed by the element applying it too: one already failing where one
/// element applies it doesn't hide it newly broken where another does; and broken at
/// several, it is one refusal (condition 2). (Here the two elements' rows differ in their
/// literal; in an app, in what lowering judges them with, their fonts.)
#[test]
fn a_style_row_is_judged_per_element_and_refused_once() {
    let row = Span::at(2, 3, 9, 0);
    let at = |element: u32, value: &str| Row {
        attr: Attr {
            name: "padding".into(),
            value: Expr::Str(value.into(), row),
            span: row,
            written: true,
        },
        places: vec![Place {
            element: element as usize,
            ..Place::plain(row)
        }],
        fonts: None,
        computed: None,
        within: None,
    };
    let design = |gap: &str| {
        forma::parse(&format!(
            "forma t\n\ntheme\n  gap = {gap}\n  wide = {gap}\n  bad = #222222\n"
        ))
        .unwrap()
    };
    let after = design("#333333");
    let folded = forma::check_design(after.clone(), &super::super::vocab()).unwrap();
    // `bad` fails before and after at one element; `gap` passes before at
    // the other and fails after: refused, by its element's key.
    let rows = [at(6, "bad"), at(8, "gap")];
    let broken = check(
        &rows,
        &["gap"],
        &after,
        &folded,
        || Some(design("8px")),
        &[],
        &[],
    );
    assert_eq!(broken.len(), 1, "{broken:?}");
    assert!(broken[0].error.message.contains("\"gap\""), "{broken:?}");
    // Newly broken at two elements, in other words at each: one refusal,
    // at the row, the first element's (the one the build lowers first).
    let rows = [at(8, "wide"), at(6, "gap")];
    let broken = check(
        &rows,
        &["gap", "wide"],
        &after,
        &folded,
        || Some(design("8px")),
        &[],
        &[],
    );
    assert_eq!(broken.len(), 1, "{broken:?}");
    assert_eq!(broken[0].row.span, row);
    assert!(broken[0].error.message.contains("\"gap\""), "{broken:?}");
}

/// A written shorthand's longhand is typed as `expr::compile` types it: a nested choice
/// of a number and strings is a string, its arms unified, a choice of a number and a
/// string not known.
#[test]
fn a_written_values_type_is_the_compilers() {
    use contract_types::Ty;
    let s = |t: &str| Expr::Str(t.into(), Span::default());
    let n = |v: f64| Expr::Number(v, Span::default());
    let c = |a: Expr, b: Expr| {
        Expr::Ternary(Box::new(s("c")), Box::new(a), Box::new(b), Span::default())
    };
    assert_eq!(literal_ty(&n(1.0)), Ty::Number);
    assert_eq!(literal_ty(&c(s("8px"), s("auto"))), Ty::String);
    assert_eq!(literal_ty(&c(c(n(8.0), s("auto")), s("auto"))), Ty::String);
    assert_eq!(literal_ty(&c(n(1.0), s("auto"))), Ty::Unknown);
}

/// A font file the build read that has changed since leaves the font rows to the build:
/// `body` made `700` over a family whose faces the build read as 400 alone is refused
/// while the file is as it was, and not once it changes (it may be variable now).
#[test]
fn a_changed_font_file_leaves_font_rows_to_the_build() {
    let file = std::env::temp_dir().join(format!("exact-rows-font-{}", std::process::id()));
    std::fs::write(&file, b"static").unwrap();
    let m = std::fs::metadata(&file).unwrap();
    let fonts = [(
        "F".to_string(),
        DeclaredFont {
            faces: vec![(400, false)],
        },
    )];
    let declared = Arc::new(Declared::new(
        fonts.into_iter().collect(),
        vec![(
            file.clone(),
            file.canonicalize().unwrap(),
            m.len(),
            m.modified().ok(),
        )],
    ));
    let parse = |t: &str| forma::parse(t).unwrap();
    let before = "forma t\n\ntheme\n  body = 400 1rem \"F\"\n";
    let after = parse("forma t\n\ntheme\n  body = 700 1rem \"F\"\n");
    let folded = forma::check_design(after.clone(), &super::super::vocab()).unwrap();
    let row = Row {
        attr: Attr {
            name: "font".into(),
            value: Expr::Str("body".into(), Span::default()),
            span: Span::default(),
            written: true,
        },
        places: vec![Place::plain(Span::default())],
        fonts: Some(Fonts {
            attrs: Vec::new(),
            children: false,
            declared,
        }),
        computed: None,
        within: None,
    };
    let rows = [row];
    let check = || {
        check(
            &rows,
            &["body"],
            &after,
            &folded,
            || Some(parse(before)),
            &[],
            &[],
        )
    };
    let broken = check();
    assert_eq!(broken.len(), 1, "{broken:?}");
    assert_eq!(broken[0].error.id, "lower-font-face");
    std::fs::write(&file, b"variable now").unwrap();
    assert!(check().is_empty());
    let _ = std::fs::remove_file(&file);
}

/// A font path the app names that a link resolves: retargeted to another file, the old
/// one untouched, the font rows are the build's too.
#[cfg(unix)]
#[test]
fn a_retargeted_font_link_leaves_font_rows_to_the_build() {
    let dir = std::env::temp_dir().join(format!("exact-rows-link-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (old, new, link) = (
        dir.join("static.ttf"),
        dir.join("variable.ttf"),
        dir.join("face.ttf"),
    );
    std::fs::write(&old, b"static").unwrap();
    std::fs::write(&new, b"variable").unwrap();
    std::os::unix::fs::symlink(&old, &link).unwrap();
    let m = std::fs::metadata(&old).unwrap();
    let declared = Declared::new(
        Default::default(),
        vec![(
            link.clone(),
            link.canonicalize().unwrap(),
            m.len(),
            m.modified().ok(),
        )],
    );
    assert!(!declared.stale());
    std::fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&new, &link).unwrap();
    assert!(declared.stale());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A `font` row naming no type token isn't judged here, so it never counts as having
/// passed: `font="choice"` with `choice = 1` (a shorthand the build refuses another way),
/// whose token a write makes a family, is not the write's to refuse.
#[test]
fn a_font_row_not_judged_here_never_passed() {
    let parse = |t: &str| forma::parse(t).unwrap();
    let before = "forma t\n\ntheme\n  choice = 1\n";
    let after = parse("forma t\n\ntheme\n  choice: family = Georgia\n");
    let folded = forma::check_design(after.clone(), &super::super::vocab()).unwrap();
    let row = Row {
        attr: Attr {
            name: "font".into(),
            value: Expr::Str("choice".into(), Span::default()),
            span: Span::default(),
            written: true,
        },
        places: vec![Place::plain(Span::default())],
        fonts: Some(Fonts {
            attrs: Vec::new(),
            children: false,
            declared: Default::default(),
        }),
        computed: None,
        within: None,
    };
    let broken = check(
        &[row],
        &["choice"],
        &after,
        &folded,
        || Some(parse(before)),
        &[],
        &[],
    );
    assert!(broken.is_empty(), "{broken:?}");
}
