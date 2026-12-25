use std::path::Path;

fn publish(attrs: &str, stateful: bool) -> Result<String, String> {
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/hello/app.json"),
        dir.path().join("app.json"),
    )
    .unwrap();
    let state = if stateful {
        "  state source: string = \"/hero.png\"\n  action swap\n    source = \"/next.png\"\n"
    } else {
        ""
    };
    let source = if stateful { "source" } else { "\"/hero.png\"" };
    let button = if stateful {
        "\n      button press=swap\n        text \"Swap\""
    } else {
        ""
    };
    std::fs::write(
        dir.path().join("app.contract"),
        format!(
            "component Hints\n{state}  view\n    column\n      image {source} alt=\"Hero\" {attrs}{button}\n"
        ),
    )
    .unwrap();
    let result =
        crate::build_unmeasured(&crate::tests::options(dir.path(), &dir.path().join("site")));
    if result.exit_code != 0 {
        return Err(format!("{:?}", result.findings));
    }
    Ok(std::fs::read_to_string(dir.path().join("site/index.html")).unwrap())
}

fn accepts(html: &str, loading: &str, priority: Option<&str>) -> bool {
    let image = html
        .split("<img")
        .nth(1)
        .unwrap()
        .split('>')
        .next()
        .unwrap();
    image.matches(" loading=").count() == 1
        && image.contains(&format!(" loading=\"{loading}\""))
        && image.contains(" decoding=\"async\"")
        && match priority {
            Some(p) => {
                image.matches(" fetchpriority=").count() == 1
                    && image.contains(&format!(" fetchpriority=\"{p}\""))
            }
            None => !image.contains("fetchpriority="),
        }
}

#[test]
#[ignore = "hourly: authored image hints and defaults"]
fn authored_image_hints_and_defaults() {
    for stateful in [false, true] {
        for loading in ["lazy", "eager"] {
            for priority in ["high", "low", "auto"] {
                let html = publish(
                    &format!("loading=\"{loading}\" fetchpriority=\"{priority}\""),
                    stateful,
                )
                .unwrap();
                assert!(accepts(&html, loading, Some(priority)), "{html}");
            }
        }
        assert!(accepts(&publish("", stateful).unwrap(), "lazy", None));
    }
}

#[test]
fn seeded_eager_hero_emitted_lazy_and_unsaid_priority_are_refused() {
    let hero = publish("loading=\"eager\" fetchpriority=\"high\"", false).unwrap();
    assert!(accepts(&hero, "eager", Some("high")));
    assert!(
        hero.contains(r#"<link rel="preload" as="image" href="/hero.png" fetchpriority="high">"#),
        "literal fetchpriority=high hero image must emit head preload: {hero}"
    );
    assert!(!accepts(
        &hero.replace("loading=\"eager\"", "loading=\"lazy\""),
        "eager",
        Some("high")
    ));
    // LLP 1240.006 D2: fetchpriority="high" without explicit loading defaults to loading="eager"
    // in both static HTML and stateful live VDOM JS; fetchpriority="low" stays loading="lazy".
    for stateful in [false, true] {
        let inferred = publish("fetchpriority=\"high\"", stateful).unwrap();
        assert!(
            accepts(&inferred, "eager", Some("high")),
            "stateful={stateful}: {inferred}"
        );
        if !stateful {
            assert!(
                inferred.contains(
                    r#"<link rel="preload" as="image" href="/hero.png" fetchpriority="high">"#
                ),
                "static hero must emit head preload: {inferred}"
            );
        }
        let low = publish("fetchpriority=\"low\"", stateful).unwrap();
        assert!(
            accepts(&low, "lazy", Some("low")),
            "stateful={stateful}: {low}"
        );
        assert!(
            !low.contains(r#"rel="preload""#),
            "low priority must not preload: {low}"
        );
    }
    // Verify live VDOM JS emission (`props::expression_scoped`) also derives loading:'eager'
    // when fetchpriority="high" is authored without explicit loading on a transactional/routed view.
    {
        let dir = tempfile::tempdir().unwrap();
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/hello/app.json"),
            dir.path().join("app.json"),
        )
        .unwrap();
        std::fs::write(
            dir.path().join("app.contract"),
            "routes nav\n  home \"/\" render=build\ncomponent LiveHero\n  state show: bool = true\n  action toggle\n    show = !show\n  view\n    column\n      if show\n        image \"/hero.png\" alt=\"Hero\" fetchpriority=\"high\"\n      button press=toggle\n        text \"Toggle\"\n",
        )
        .unwrap();
        let res =
            crate::build_unmeasured(&crate::tests::options(dir.path(), &dir.path().join("site")));
        assert_eq!(res.exit_code, 0, "{:?}", res.findings);
        let html = std::fs::read_to_string(dir.path().join("site/index.html")).unwrap();
        assert!(
            html.contains("loading:'eager'"),
            "live VDOM must emit loading:'eager': {html}"
        );
    }
    let unsaid = publish("", false).unwrap();
    assert!(accepts(&unsaid, "lazy", None));
    assert!(!unsaid.contains(r#"rel="preload""#));
    assert!(!accepts(
        &unsaid.replace("<img", "<img fetchpriority=\"auto\""),
        "lazy",
        None
    ));
}

#[test]
fn seeded_invalid_image_hint_does_not_compile() {
    for (name, allowed) in [
        ("loading", ["lazy", "eager"].as_slice()),
        ("fetchpriority", ["high", "low", "auto"].as_slice()),
        ("decoding", ["sync", "async", "auto"].as_slice()),
    ] {
        let error = publish(&format!("{name}=\"invalid\""), false).unwrap_err();
        assert!(allowed.iter().all(|v| error.contains(v)), "{error}");
    }
}

#[test]
fn image_decoding_and_native_edges_preserve_source_and_loading() {
    for value in ["sync", "async", "auto"] {
        let html = publish(
            &format!(
                r#"decoding="{value}" -exact-safe-area-extend="top start end" object-fit="cover""#
            ),
            true,
        )
        .unwrap();
        let tag = html
            .split_once("<img ")
            .unwrap()
            .1
            .split('>')
            .next()
            .unwrap();
        assert_eq!(tag.matches("decoding=").count(), 1, "{tag}");
        assert!(tag.contains(&format!(r#"decoding="{value}""#)), "{tag}");
        assert!(
            tag.contains("src=\"/hero.png\"") && tag.contains("loading=\"lazy\""),
            "{tag}"
        );
        assert!(!tag.contains("safe-area-extend"));
        assert!(!html.contains("decoding:'async'"), "duplicate live default");
    }
    for bad in ["", "sideways", "top top", "top none"] {
        let error = publish(&format!(r#"-exact-safe-area-extend="{bad}""#), false).unwrap_err();
        assert!(error.contains("safe-area-extend"), "{error}");
    }
}

#[test]
fn image_alternatives_are_required_before_publication() {
    let source = r#"component App:
  view:
    main:
      image "/image.svg"
      image "symbol:add"
      image "/photo.png" aria-hidden=false
      Badge()
      Badge()
component Badge:
  view:
    image "symbol:star"
"#;
    let (_temp, request) = crate::regressions_tests::fixture(source);
    let findings = crate::check_source(&request.app.join("app.contract"), source);
    let expected = [(4, 7), (5, 7), (6, 7), (11, 5)];
    assert_eq!(findings.len(), expected.len(), "{findings:?}");
    for (location, finding) in expected.into_iter().zip(findings) {
        assert_eq!(finding.id, "web.input-invalid");
        if location == (11, 5) {
            let uses: Vec<_> = finding
                .related
                .iter()
                .map(|r| (r.range.file.as_str(), r.range.line))
                .collect();
            assert_eq!(uses, [("app.contract", 7), ("app.contract", 8)]);
        }
        let range = finding.range.unwrap();
        assert_eq!(range.file, "app.contract");
        assert_eq!((range.line, range.column), location);
        assert!(source[range.start..range.end].starts_with("image"));
        let fix = &finding.fixes[0].title;
        assert!(fix.contains(r#"alt="…""#) && fix.contains(r#"alt="""#));
    }
    let built = crate::build_unmeasured(&request);
    assert_eq!(built.exit_code, 1, "{:?}", built.findings);
    assert!(!request.out.exists());
}

#[test]
fn image_alternatives_can_be_decorative_or_bound() {
    let source = r#"component App:
  state label = "Sunrise"
  action change:
    label = "Sunset"
  view:
    main:
      image "/image.svg" alt=""
      image "symbol:add" alt=""
      image "/sky.png" alt=label
      image "symbol:star" aria-label="Favorite"
      image "symbol:close" aria-hidden=true
      text "Sunset" id="caption"
      image "/sunset.png" aria-labelledby="caption"
      button press=change buttonStyle="bordered-prominent" aria-label="Change":
        image "symbol:checkmark"
"#;
    let html = crate::expr_tests::build(source).unwrap();
    let images = |tag| {
        html.split(tag)
            .skip(1)
            .map(|s| s.split('>').next().unwrap())
            .collect::<Vec<_>>()
    };
    let files = images("<img ");
    let symbols = images("<svg ");
    assert!(files[0].contains(r#"alt="""#));
    assert!(files[1].contains(r#"alt="Sunrise""#));
    assert!(symbols[0].contains(r#"aria-hidden="true""#));
    assert!(symbols[1].contains(r#"aria-label="Favorite""#));
    assert!(symbols[2].contains(r#"aria-hidden="true""#));
    assert!(symbols[3].contains(r#"aria-hidden="true""#));
    assert!(images("<button ")[0].contains(r#"aria-label="Change""#));
}

#[test]
fn decorative_images_cannot_request_focus_or_exposure() {
    let source = r#"component App:
  view:
    column:
      image "symbol:add" alt="   "
      image "symbol:star" alt="" role="img"
      image "symbol:star" alt="" aria-hidden=false
      image "/image.svg" alt="" tabindex=0
      image "symbol:add" alt="" tabindex=-1
"#;
    let (_temp, request) = crate::regressions_tests::fixture(source);
    let mut findings = crate::check_source(&request.app.join("app.contract"), source);
    findings.sort_by_key(|f| f.range.as_ref().unwrap().line);
    let repairs = ["whitespace", "role", "aria-hidden", "tabindex", "tabindex"];
    assert_eq!(findings.len(), repairs.len(), "{findings:?}");
    for (index, (finding, remove)) in findings.iter().zip(repairs).enumerate() {
        assert_eq!(finding.id, "web.input-invalid");
        assert_eq!(finding.range.as_ref().unwrap().line as usize, index + 4);
        assert!(finding.fixes[0].title.contains(remove), "{finding:?}");
    }
    let built = crate::build_unmeasured(&request);
    assert_eq!(built.exit_code, 1);
    assert!(!request.out.exists());
}

#[test]
fn named_buttons_hide_only_their_decorative_symbols() {
    let source = r#"component App:
  view:
    column:
      button aria-label="Save":
        image "symbol:star"
      button appearance="none" aria-label="Save":
        image ("symbol:" + "star")
      for name in ["symbol:add", "symbol:star"] key=name:
        button aria-label="Save":
          image name
      button:
        text "Save"
        image "symbol:star"
"#;
    let html = crate::expr_tests::build(source).unwrap();
    assert_eq!(html.matches(r#"aria-hidden="true""#).count(), 5);
    let files = r#"component App:
  state photo = "/image.svg"
  action clear:
    photo = ""
  view:
    column:
      button aria-label="Save":
        image "/image.svg"
        image photo
        image (photo == "" ? "symbol:star" : "/image.svg")
        image (photo == "" ? "/image.svg" : "symbol:star")
      for name in ["symbol:star", "/image.svg"] key=name:
        button aria-label="Save":
          image name
      button "Clear" press=clear
"#;
    let (_temp, request) = crate::regressions_tests::fixture(files);
    let findings = crate::check_source(&request.app.join("app.contract"), files);
    assert_eq!(findings.len(), 5, "{findings:?}");
    assert!(findings
        .iter()
        .all(|f| f.message.contains("no text alternative")));
}

#[test]
fn a_symbol_that_can_leave_a_control_needs_its_own_name() {
    let source = r#"component App:
  state on = true
  action toggle:
    on = !on
  view:
    column:
      button "Toggle" press=toggle
      if on:
        text "Changed"
      row role=(on ? "button" : "group") aria-label="Save":
        image "symbol:add"
"#;
    let (_temp, request) = crate::regressions_tests::fixture(source);
    let findings = crate::check_source(&request.app.join("app.contract"), source);
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert!(findings[0].message.contains("no text alternative"));
    let always_named = source.replace("\"group\"", "\"link\"");
    crate::expr_tests::build(&always_named).unwrap();
}
