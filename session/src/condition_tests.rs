use super::*;

#[test]
fn seeded_non_boolean_admission_is_refused() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/notes");
    let accepts = |boolean| match compile_checked(Default::default(), &app, "draft", boolean) {
        Err(message) if message.contains("boolean") && message.contains("record") => Ok(()),
        _ => Err("non-boolean admission"),
    };
    assert_eq!(accepts(true), Ok(()));
    assert_eq!(accepts(false), Err("non-boolean admission"));
    eprintln!("seed non-boolean admission: refused");
}

#[test]
fn a_refusal_names_the_place_that_is_wrong() {
    const APP: &str =
        "component App:\n  state n = 1\n  state pick: number? = none\n  view:\n    text `${n}`\n";
    let app = tempfile::tempdir().unwrap();
    let path = app.path().join("app.contract");
    let refusal = |source: &str, expression: &str| {
        std::fs::write(&path, source).unwrap();
        compile(Default::default(), app.path(), expression)
            .err()
            .unwrap_or_else(|| panic!("`{expression}` compiles"))
    };
    for (expression, place) in [
        (
            "zz == 2",
            "--state:1:1 [type-unknown-name] unknown name `zz`",
        ),
        ("n == zz", "--state:1:6 [type-unknown-name]"),
        ("  ((\"\u{e9}\" == zz))", "--state:1:12 [type-unknown-name]"),
        ("(n == 1\n  && zz)", "--state:2:6 [type-unknown-name]"),
        ("n ==", "--state:1:5 [syntax-expected-expression]"),
        ("(n == 1", "--state:1:8 [syntax-expected]"),
        ("n = 1", "--state:1:3 [syntax-expected-newline]"),
        (
            "(n == 1\n  && )",
            "--state:2:6 [syntax-expected-expression]",
        ),
        ("", "no expression"),
        ("// comment", "no expression"),
        (
            "n == 1\n  view:\n    text \"b\"",
            "--state:2:3 [syntax-duplicate-declaration]",
        ),
        (
            "n == 1\ncomponent B:\n  view:\n    text \"b\"",
            "give one Contract expression",
        ),
    ] {
        let refused = refusal(APP, expression);
        assert!(refused.starts_with(place), "{expression:?}: {refused}");
    }
    for expression in ["none", "[]"] {
        let message = refusal(APP, expression);
        assert!(
            message.contains(expression) && !message.contains("sessionWaitObservation"),
            "{message}"
        );
    }
    for expression in ["none == none", "[] == []"] {
        let message = refusal(APP, expression);
        assert!(
            message.contains(&format!("left operand of `{expression}`"))
                && !message.contains("sessionWaitObservation"),
            "{message}"
        );
    }
    for (wrong, place) in [
        (APP.replace("${n}", "${zz}"), "5:13 [type-unknown-name]"),
        (
            APP.replace("  view:", "  state n = 2\n  view:"),
            "4:3 [type-duplicate-name] `n` is declared twice in `App` (first on line 2)",
        ),
        (
            APP.replace("n = 1", "n = ="),
            "2:13 [syntax-expected-expression]",
        ),
    ] {
        let refused = refusal(&wrong, "n == 1");
        let place = format!("{}:{place}", path.display());
        assert!(refused.starts_with(&place), "{refused}");
    }
}

#[test]
fn seeded_stale_state_is_refused() {
    let acceptance = |current: bool| {
        let seen = observation(
            "draft == \"ready\"",
            vec![current.to_string(), "\"ready\"".into(), "\"ready\"".into()],
        );
        match seen {
            Ok(text) if text.contains("true") => Ok(()),
            _ => Err("stale state"),
        }
    };
    assert_eq!(acceptance(true), Ok(()));
    assert_eq!(acceptance(false), Err("stale state"));
    eprintln!("seed expression answered from stale state: refused");
}

#[test]
fn seeded_applied_without_presentation_is_refused() {
    let acceptance = |use_applied| {
        let seen = presented(7, 7, if use_applied { 7 } else { 6 }, 7, false);
        match seen {
            Err(text) if text.contains("presented 6") => Ok(()),
            _ => Err("applied is not presented"),
        }
    };
    assert_eq!(acceptance(false), Ok(()));
    assert_eq!(acceptance(true), Err("applied is not presented"));
    eprintln!("seed host holds at applied before presentation: refused");
}

#[test]
fn seeded_nameless_miss_is_refused() {
    let acceptance = |erase| {
        let mut missed = observation(
            "draft == \"ready\"",
            vec!["false".into(), "\"\"".into(), "\"ready\"".into()],
        )
        .unwrap_err();
        if erase {
            missed.clear();
        }
        if ["false", "left", "right", "ready"]
            .iter()
            .all(|word| missed.contains(word))
        {
            Ok(())
        } else {
            Err("nameless miss")
        }
    };
    assert_eq!(acceptance(false), Ok(()));
    assert_eq!(acceptance(true), Err("nameless miss"));
    eprintln!("seed miss names nothing: refused");
}

#[test]
fn empty_operands_keep_the_comparison_type() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(app.path().join("app.contract"),
        "component App:\n  state pick: number? = none\n  state rows: number[] = []\n  view:\n    text \"Test\"\n").unwrap();
    for (expression, value) in [
        ("pick == none", "null"),
        ("none == pick", "null"),
        ("rows == []", "[]"),
        ("[] == rows", "[]"),
    ] {
        let until = compile(Default::default(), app.path(), expression).unwrap();
        let actual = values(&until, Ok(vec![value.into()])).unwrap();
        assert_eq!(actual, ["true", value, value], "{expression}");
    }
}
