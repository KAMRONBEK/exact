//! Field hints are compared with independently configured UIKit controls.
#[path = "fields/completed.rs"]
mod completed;
#[path = "fields/formats.rs"]
mod formats;
#[path = "hourly/mod.rs"]
mod hourly;
#[path = "fields/xctest.rs"]
mod xctest;
use exact_apple_tool::{
    build::{self, Options},
    root,
    simulator::Simulator,
    Result,
};
use serde_json::Value;
use std::fs;
use xctest::run_field_xctest;
#[test]
fn field_fixture_compiles_and_selects_hints() {
    let plan = contract::compile_path(&root().join("apps/apple-fields/app.contract")).unwrap();
    assert!(exact_apple_tool::selection::native_hints(&plan));
    for app in ["hello", "notes"] {
        let plan =
            contract::compile_path(&root().join(format!("apps/{app}/app.contract"))).unwrap();
        assert!(!exact_apple_tool::selection::native_hints(&plan), "{app}");
    }
}

#[test]
fn text_content_edges_select_the_native_catalogue_only_on_the_text() {
    let selected = |body: &str| {
        let plan = contract::compile(&format!("component App:\n  view:\n    {body}\n")).unwrap();
        exact_apple_tool::selection::native_hints(&plan)
    };
    assert!(!selected(r#"text "Caption""#));
    assert!(!selected("column padding=12:\n      text \"Caption\""));
    assert!(selected(r#"text "Caption" padding-top=12"#));
    assert!(selected(
        r#"text "Caption" border-style="solid" border-left-width=2"#
    ));
}

#[test]
fn padding_alone_selects_the_native_field_insets() {
    let fixture = |padding: &str| {
        contract::compile(&format!(
            r#"component App:
  state query = ""
  action edit(text: string):
    query = text
  view:
    input appearance="none" value=query input=edit aria-label="Search"{padding}
"#,
        ))
        .unwrap()
    };
    assert!(!exact_apple_tool::selection::native_hints(&fixture("")));
    assert!(exact_apple_tool::selection::native_hints(&fixture(
        " padding=14"
    )));
}

#[test]
fn standalone_search_input_selects_native_hints_without_other_hints() {
    let compile = |attrs: &str| {
        contract::compile(&format!(
            r#"component App:
  state query = ""
  state isSearch = true
  action edit(text: string):
    query = text
  view:
    input {attrs} value=query input=edit aria-label="Query"
"#,
        ))
        .unwrap()
    };
    assert!(
        !exact_apple_tool::selection::native_hints(&compile(r#"type="text""#)),
        "ordinary text input without hints stays off native_hints"
    );
    assert!(exact_apple_tool::selection::native_hints(&compile(
        r#"type="number""#
    )));
    let pw_toggle = compile(r#"type=(isSearch ? "text" : "password")"#);
    assert!(
        !exact_apple_tool::selection::search_field(&pw_toggle)
            && !exact_apple_tool::selection::native_hints(&pw_toggle),
        "closed password/text toggle must not trigger search_field or native_hints"
    );
    let search_toggle = compile(r#"type=(isSearch ? "text" : "search")"#);
    assert!(
        exact_apple_tool::selection::search_field(&search_toggle)
            && exact_apple_tool::selection::native_hints(&search_toggle),
        "closed text/search toggle selects search_field and native_hints"
    );
    assert!(
        exact_apple_tool::selection::native_hints(&compile(r#"type="search""#)),
        "bare standalone input type=search selects native_hints"
    );
    assert!(
        exact_apple_tool::selection::native_hints(&compile(
            r#"type="search" enterkeyhint="done" inputmode="numeric""#
        )),
        "overridden standalone input type=search selects native_hints"
    );
}

#[test]
#[ignore = "reorders a composing editor and presents UIKit sheets and alerts"]
fn field_focus_during_stacking_and_sheet_presentation() -> Result<()> {
    let mut device = Simulator::named("field-focus")?;
    for (development, fixture) in [
        (true, "apps/apple-fields/focus.contract"),
        (false, "apple/tool/tests/fields/focus.contract"),
    ] {
        let product = build::build_app_core_from(
            Options {
                simulator: true,
                development,
                reference: false,
            },
            "apple-fields",
            &root().join(fixture),
        )?;
        let map = exact_apple_tool::ledger::product_link_map(&product)?;
        assert_eq!(
            String::from_utf8_lossy(&map).contains("FieldChecks"),
            development
        );
        if !development {
            continue;
        }
        device.install(&product)?;
        for (mode, comparisons, mutation, failure) in [
            ("--stack", 7, "detach-wrapper", "lost edit"),
            ("--sheet", 4, "late-blur", "blur after presenting Pick"),
        ] {
            for seed in ["", mutation] {
                let report = device.documents(&product)?.join("fields.json");
                if report.exists() {
                    fs::remove_file(report)?;
                }
                let pid =
                    device.start(&product, &["--fields-suite", mode, "--applier-seed", seed])?;
                let row = device.tree(&product, "fields.json", pid);
                device.stop(pid)?;
                let row = row?;
                let failures = row["failures"].as_array().ok_or("missing failures")?;
                if seed.is_empty() {
                    assert!(failures.is_empty(), "{mode}: {row}");
                    assert_eq!(row["comparisons"], comparisons, "{mode}: {row}");
                } else {
                    assert!(
                        failures
                            .iter()
                            .any(|f| f.as_str().is_some_and(|s| s.starts_with(failure))),
                        "{seed}: {row}"
                    );
                }
            }
        }
    }
    device.delete()
}

#[test]
#[ignore = "switches between Kana and English on a fresh iOS simulator"]
fn keyboard_context_restores_each_role_on_the_next_card() -> Result<()> {
    hourly::catalogue(true)?;
    let product = build::build_app(
        Options {
            simulator: true,
            development: true,
            reference: false,
        },
        "apple-fields",
    )?;
    let mut device = Simulator::fresh_named(&format!("keyboard-roles-{}", std::process::id()))?;
    let result = (|| {
        use exact_apple_tool::simulator::simctl;
        // The simulator installs the keyboards for its preferred languages at boot.
        simctl(&[
            "spawn",
            &device.id,
            "defaults",
            "write",
            "NSGlobalDomain",
            "AppleLanguages",
            "-array",
            "en-US",
            "ja-US",
        ])?;
        simctl(&["shutdown", &device.id])?;
        simctl(&["bootstatus", &device.id, "-b"])?;
        device.install(&product)?;
        xctest::ui::run_xctest(
            &device,
            "testKeyboardRoles",
            &include_str!("fields/Burst.swift").replace("FIELD_IDENTIFIER", &product.identifier),
        )
    })();
    device.delete()?;
    result
}

#[test]
#[ignore = "moves the focus between fields and a box in two builds on an owned simulator"]
fn each_uikit_focus_event_names_the_other_element() -> Result<()> {
    let source = root().join("apple/tool/tests/fields/focus-fullscreen.contract");
    let products = [false, true].map(|development| {
        let options = Options {
            simulator: true,
            development,
            reference: false,
        };
        build::build_app_core_from(options, "focus-pairs", &source)
    });
    let mut device =
        Simulator::named_for_automation(&format!("focus-pairs-{}", std::process::id()))?;
    let result = products.into_iter().try_for_each(|product| {
        let product = product?;
        // A reused simulator can restore the fullscreen route from the last run.
        let _ =
            exact_apple_tool::simulator::simctl(&["uninstall", &device.id, &product.identifier]);
        device.install(&product)?;
        let test = include_str!("fields/FocusPairs.swift")
            .replace("PRODUCT_IDENTIFIER", &product.identifier);
        xctest::ui::run_xctest(&device, "testFocusPairs", &test)
    });
    device.delete()?;
    result
}

#[test]
#[ignore = "presents fields and independent UIKit controls on an owned simulator"]
fn fields_match_uikit_and_refuse_trait_mutations() -> Result<()> {
    hourly::catalogue(true)?;
    let product = build::build_app(
        Options {
            simulator: true,
            development: true,
            reference: false,
        },
        "apple-fields",
    )?;
    let mut device = Simulator::named(&format!("native-fields-{}", std::process::id()))?;
    let result = (|| -> Result<()> {
        device.install(&product)?;
        for direction in ["--ltr", "--rtl"] {
            for seed in [
                "control",
                "keeps-class",
                "field-drops-insets",
                "field-placeholder",
                "field-placeholder-colour",
                "field-capitalization",
                "field-content",
                "field-correction",
                "field-return",
                "field-keyboard",
            ] {
                let report = device.documents(&product)?.join("fields.json");
                let _ = fs::remove_file(&report);
                let pid = device.start(
                    &product,
                    &["--fields-suite", "--applier-seed", seed, direction],
                )?;
                let row = device.tree(&product, "fields.json", pid);
                device.stop(pid)?;
                let row = row?;
                let failures = row["failures"].as_array().ok_or("missing failures")?;
                if seed == "control" {
                    assert_eq!(row["comparisons"], 65, "{row}");
                    assert!(failures.is_empty(), "{row}");
                } else if seed == "keeps-class" {
                    assert!(
                        failures.iter().any(|f| f == "stage 1 wrong editor class"),
                        "{row}"
                    );
                } else if seed == "field-drops-insets" {
                    for stage in [0, 1] {
                        for kind in ["text", "editing"] {
                            let prefix = format!("stage {stage} {kind} rect ");
                            assert!(
                                failures.iter().any(|failure| failure
                                    .as_str()
                                    .is_some_and(|s| s.starts_with(&prefix))),
                                "lost insets escaped the {kind} comparison at stage {stage}: {row}"
                            );
                        }
                    }
                } else {
                    assert!(!failures.is_empty(), "native seed {seed} escaped: {row}");
                }
                eprintln!(
                    "{direction} {seed}: {} comparisons; {} refusals",
                    row["comparisons"],
                    failures.len()
                );
            }
        }
        Ok(())
    })();
    let deleted = device.delete();
    result?;
    deleted
}

#[test]
fn the_queue_question_immediately_follows_the_take_entry() {
    let source = include_str!("../../swift/ApplierTake.swift");
    let field = include_str!("../../swift/Field.swift");
    let guard = concat!(
        "guard acknowledgement == nil, let session, !deferForSheetLayout(self) else {\n",
        "      drainImmediateCommands()\n",
        "      rearmWakeIfClock()\n",
        "      return\n",
        "    }"
    );
    let helper = "func fieldEditsQueued(_ session: UnsafeMutableRawPointer) -> Set<UInt32> {\n";
    let follows_take = |source: &str, field: &str| {
        source.contains(guard)
            && source.contains(concat!(
                "let taken = exact_canvas_take(session)\n",
                "    #else\n",
                "      let taken = exact_session_take(session)\n",
                "    #endif\n",
                "    #if FIELD\n",
                "      let queuedEdits = fieldEditsQueued(session)\n",
                "    #endif\n",
                "    let error = taken == nil ? sessionError() : \"\"\n"
            ))
            && field.split_once(helper).is_some_and(|(_, body)| {
                body.starts_with(concat!(
                    "    var queued = Set<UInt32>()\n",
                    "    for id in dirtyFields.keys {\n",
                    "      worked(\"field-answer\", id)\n",
                    "      if let generation = snapshot?.node(id)?.generation,\n",
                    "        exact_session_field_edit_queued(session, id, generation)\n",
                ))
            })
    };
    assert!(
        follows_take(source, field),
        "take must ask about deferred fields before another session call"
    );
    assert_eq!(source.matches(guard).count(), 1);
    let seed = source.replace(
        guard,
        &guard.replace(
            "return",
            "if let session { _ = fieldEditsQueued(session) }; return",
        ),
    );
    assert!(
        !follows_take(&seed, field),
        "a blocked take never asks about fields"
    );
    let anchor = "      let queuedEdits = fieldEditsQueued(session)";
    assert_eq!(source.matches(anchor).count(), 1);
    let seed = source.replace(anchor, &format!("      _ = sessionError()\n{anchor}"));
    assert!(
        !follows_take(&seed, field),
        "an intervening session call invalidates the take's queue question"
    );
    assert_eq!(field.matches(helper).count(), 1);
    let seed = field.replace(helper, &format!("{helper}    _ = sessionError()\n"));
    assert!(
        !follows_take(source, &seed),
        "an intervening session call inside the queue helper invalidates the take's question"
    );
}

#[test]
#[ignore = "stamps and launches the resident host for two UIKit Return policies"]
fn resident_keyboard_return_uses_the_stamped_plan() -> Result<()> {
    let device = Simulator::named("resident-field-return")?;
    let fixture = include_str!("navigation/field_lifetime.contract");
    let action = "    submitted = value";
    assert_eq!(fixture.matches(action).count(), 1);
    let fixture = fixture.replacen(
        action,
        "    submitted = submitted + \"[\" + value + \"]\"",
        1,
    );
    let handler = " submit=submit";
    assert_eq!(fixture.matches(handler).count(), 1);
    let no_handler = fixture.replacen(handler, "", 1);
    let out = build::product_directory("resident-field-return");
    let mut cache_keys = Vec::new();
    for (session, fixture) in [("with-submit", &fixture), ("without-submit", &no_handler)] {
        let directory = out.join(session).join("source");
        fs::create_dir_all(&directory).unwrap();
        let source = directory.join("app.contract");
        fs::write(&source, fixture).unwrap();
        fs::copy(
            root().join("apps/hello/app.json"),
            directory.join("app.json"),
        )
        .unwrap();
        let product =
            build::build_resident_from(session, &out.join(session).join("publication"), &source)?;
        let plist = fs::read_to_string(product.bundle.join("Info.plist")).unwrap();
        for forbidden in [
            "ExactFieldSubmit",
            "ExactTestIdentifiers",
            "ExactDialogFeatures",
            "ExactAuthoredInert",
        ] {
            assert!(
                !plist.contains(forbidden),
                "resident Info.plist must not contain private key {forbidden}"
            );
        }
        cache_keys.push(
            product
                .build()
                .publication
                .as_ref()
                .unwrap()
                .cache_key
                .clone(),
        );
        device.install(&product)?;
    }
    assert_eq!(
        cache_keys[0], cache_keys[1],
        "one resident executable serves both plans"
    );
    run_field_xctest(&device, "testResidentKeyboardReturn")
}

#[test]
#[ignore = "links a field-only simulator product that shares the image fixture's name"]
fn a_product_name_does_not_select_the_image_field_probe() -> Result<()> {
    build::prebuild(true)?;
    let directory = build::product_directory("field-product-name");
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let source = directory.join("app.contract");
    fs::write(&source, include_str!("fields/field_submit.contract"))
        .map_err(|error| error.to_string())?;
    let product = build::build_app_from(
        Options {
            simulator: true,
            development: false,
            reference: false,
        },
        "phase-image-field",
        &source,
    )?;
    let entries = fs::read_to_string(product.bundle.parent().unwrap().join("Links.h"))
        .map_err(|error| error.to_string())?;
    assert!(entries.contains("exact_clock_shown_field_edit_queued"));
    assert!(!entries.contains("exact_images_clock_shown_field_edit_queued"));
    Ok(())
}

#[test]
#[ignore = "links the Markdown editor into a simulator core product"]
fn markdown_editor_links_its_commands_in_a_core_product() -> Result<()> {
    let directory = build::product_directory("markdown-editor-source");
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let source = directory.join("app.contract");
    fs::write(
        &source,
        r#"component App:
  state note = "A note"
  view:
    textarea bind=note markup="markdown" aria-label="Note"
"#,
    )
    .map_err(|error| error.to_string())?;
    let product = build::build_app_core_from(
        Options {
            simulator: true,
            development: false,
            reference: false,
        },
        "markdown-editor",
        &source,
    )?;
    let header = fs::read_to_string(product.bundle.parent().unwrap().join("Links.h"))
        .map_err(|error| error.to_string())?;
    for name in ["exact_mac_markdown(", "exact_mac_markdown_free("] {
        assert_eq!(header.matches(name).count(), 1, "{name}");
    }
    Ok(())
}

/// Run one of the fixtures that checks itself, and return its report.
fn run_checks(name: &str, suite: &str, source: &str, assets: &[(&str, &[u8])]) -> Result<Value> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("app.contract");
    fs::write(&path, source)?;
    fs::write(
        dir.path().join("app.json"),
        format!(r#"{{"app":{{"id":"dev.exact.{suite}","name":"{suite}"}}}}"#),
    )?;
    for (name, bytes) in assets {
        fs::create_dir_all(dir.path().join("assets"))?;
        fs::write(dir.path().join("assets").join(name), bytes)?;
    }
    let options = Options {
        simulator: true,
        development: false,
        reference: false,
    };
    let app = if matches!(name, "measured" | "inline-keyboard" | "pointer-tips") {
        build::build_app_core_from(options, name, &path)?
    } else {
        build::build_app_from(options, name, &path)?
    };
    let mut device = if name == "pointer-tips" {
        Simulator::pad(name)?
    } else {
        Simulator::named(name)?
    };
    device.install(&app)?;
    let file = format!("{suite}.json");
    let report = device.documents(&app)?.join(&file);
    if report.exists() {
        fs::remove_file(report)?;
    }
    let pid = device.start(&app, &[&format!("--{suite}-suite")])?;
    let result = device.tree(&app, &file, pid);
    device.stop(pid)?;
    device.delete()?;
    let result = result?;
    eprintln!("{result}");
    assert_eq!(result["failures"], serde_json::json!([]));
    Ok(result)
}

#[test]
#[ignore = "runs the generated field editor on the iOS simulator"]
fn decorations_follow_live_edits_and_assignments() -> Result<()> {
    let source = include_str!("fields/decorations.contract");
    let source = format!("routes nav:\n  home \"/\"\n{source}").replace(
        "    column padding=48:",
        r#"    main padding=48 navigationKey=`${top(nav).id}`:
      header:
        input type="search" value=line input=editLine aria-label="Find" decorations=TextDecorations(value=line, spans=[TextDecorationSpan(name="mention", start=3, end=line.length)])"#,
    );
    let source = source.replace(
        "  view:",
        r#"  derive shown = "The quick brown fox"
  derive found = TextDecorationSpan(name="tag", start=4, end=9)
  derive paint = TextDecorations(value=shown, spans=step == 0 ? [found] : [])
  view:"#,
    );
    let source = format!(
        r#"{source}
      column user-select="text" testId="group":
        text shown decorations=paint testId="plain"
      text "The **qui**ck brown fox" markup="markdown" text-transform="uppercase" decorations=paint testId="styled"
      text "The **qui**ck brown fox" user-select="text" markup="markdown" decorations=paint
"#
    );
    let result = run_checks("field-decorations", "decorations", &source, &[])?;
    assert_eq!(result["steps"], 19);
    Ok(())
}

#[test]
#[ignore = "draws inline atoms on the iOS simulator"]
fn atoms_draw_speak_and_copy_as_one_item() -> Result<()> {
    let source = include_str!("fields/atoms.contract");
    let card = include_bytes!("list/row_recycle/assets/card.png");
    run_checks("inline-atoms", "atoms", source, &[("card.png", card)]).map(drop)
}

#[test]
#[ignore = "measures, presses and copies padded runs on the iOS simulator"]
fn padding_stands_beside_the_text_of_an_inline_element() -> Result<()> {
    let source = include_str!("fields/runs.contract");
    run_checks("inline-runs", "runs", source, &[]).map(drop)
}

#[test]
#[ignore = "draws shrunk paragraphs on the iOS simulator"]
fn a_text_that_wraps_is_drawn_at_the_largest_size_that_fits() -> Result<()> {
    let source = include_str!("fields/fitting.contract");
    run_checks("fitting-text", "fitting", source, &[]).map(drop)
}

#[test]
#[ignore = "draws, measures and reads texts whose language changes on the iOS simulator"]
fn a_text_is_drawn_and_spoken_in_its_language() -> Result<()> {
    let options = Options {
        simulator: true,
        development: true,
        reference: false,
    };
    let contract = root().join("apple/tool/tests/fields/languages.contract");
    let app = build::build_app_core_from(options, "languages", &contract)?;
    let mut device = Simulator::named("languages")?;
    let result = (|| -> Result<()> {
        device.install(&app)?;
        let mut read = |seed: &str| -> Result<Vec<String>> {
            let path = device.documents(&app)?.join("languages.json");
            let _ = fs::remove_file(path);
            let pid = device.start(&app, &["--languages-suite", "--applier-seed", seed])?;
            let report = device.tree(&app, "languages.json", pid);
            device.stop(pid)?;
            Ok(serde_json::from_value(report?["failures"].take()).unwrap())
        };
        assert_eq!(read("control")?, [""; 0]);
        for (seed, faults) in [
            (
                "keeps-first-language",
                [
                    "one shows ja(骨Reads直。「はい」)",
                    "wrapped is 167",
                    "one is 205",
                ],
            ),
            (
                "keeps-first-spoken",
                [
                    "one says zh-Hans(骨Reads",
                    "rich says zh-Hans(骨 東京",
                    "wrapped says zh-Hans(東京",
                ],
            ),
        ] {
            let stale = read(seed)?;
            for fault in faults {
                assert!(
                    stale.iter().any(|told| told.starts_with(fault)),
                    "{seed}: {stale:?}"
                );
            }
        }
        Ok(())
    })();
    device.delete()?;
    result
}

#[test]
#[ignore = "opens and closes the keyboard on the iOS simulator"]
fn the_page_follows_the_keyboard_of_a_field_that_leaves() -> Result<()> {
    let source = include_str!("fields/leaving.contract");
    run_checks("leaving-field", "leaving", source, &[]).map(drop)
}

#[test]
#[ignore = "focuses the last field with a docked and a floating keyboard"]
fn inline_keyboard_without_viewport() -> Result<()> {
    let source = r#"component App:
  state first = ""
  state last = ""
  view:
    scroll testId="form" height="100%":
      input bind=first aria-label="First" testId="high" height=44
      text "Body" height=650
      input bind=last aria-label="Last" testId="low" height=44
      text "Footer" height=600
"#;
    run_checks("inline-keyboard", "leaving", source, &[]).map(drop)
}

#[test]
#[ignore = "touches a selectable paragraph without a command on the iOS simulator"]
fn a_paragraph_of_elements_takes_the_touches_that_select_it() -> Result<()> {
    let source = include_str!("fields/selected-runs.contract");
    run_checks("selected-runs", "selected-runs", source, &[]).map(drop)
}

#[test]
#[ignore = "measures ranges of fields and a scroller on the iOS simulator"]
fn fields_and_scrollers_answer_where_they_are() -> Result<()> {
    let source = include_str!("fields/measured.contract");
    run_checks("measured", "measured", source, &[]).map(drop)
}

#[test]
#[ignore = "formats a Markdown field on the iOS simulator"]
fn seeded_format_waits_for_a_composition_and_logs_each_refusal() -> Result<()> {
    run_checks("formats", "formats", &formats::app(), &[]).map(drop)
}

#[test]
#[ignore = "presses inline atoms on the iOS simulator"]
fn a_press_on_an_atom_runs_its_action() -> Result<()> {
    let source = include_str!("fields/press-atoms.contract");
    run_checks("press-atoms", "press-atoms", source, &[]).map(drop)
}

#[test]
#[ignore = "edits the inline atoms of a Markdown field on the iOS simulator"]
fn a_field_edits_each_atom_as_one_character() -> Result<()> {
    let source = include_str!("fields/field-atoms.contract");
    let card = include_bytes!("list/row_recycle/assets/card.png");
    run_checks("field-atoms", "field-atoms", source, &[("card.png", card)]).map(drop)
}

#[test]
#[ignore = "submits a wrapping input on an iOS simulator"]
fn vertical_input_submits_once() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("app.contract");
    fs::write(&path, include_str!("fields/vertical_input.contract"))?;
    let product = build::build_app_core_from(
        Options {
            simulator: true,
            development: false,
            reference: false,
        },
        "vertical-input",
        &path,
    )?;
    let device = Simulator::named("vertical-input")?;
    device.install(&product)?;
    run_field_xctest(&device, "testVerticalInput")
}

#[test]
fn the_submit_ratchet_uses_only_a_line_field() {
    let plan = contract::compile(include_str!("fields/field_submit.contract")).unwrap();
    assert!(!exact_apple_tool::selection::textarea(&plan));
}

#[test]
#[ignore = "edits italic comments on the iOS simulator"]
fn comment_fonts_on_uikit() -> Result<()> {
    // The shared decoration checks also exercise a navigation search field.
    let source = include_str!("fields/comment.contract");
    let source = format!("routes nav:\n  home \"/\"\n{source}").replace(
        "    textarea",
        r#"    main navigationKey=`${top(nav).id}`:
      header:
        input type="search" value=draft input=edit aria-label="Find"
      textarea"#,
    );
    let assets = [
        (
            "Exeter-Regular.ttf",
            include_bytes!("../../../fonts/exeter/Exeter-Regular.ttf").as_slice(),
        ),
        (
            "Exeter-Italic.ttf",
            include_bytes!("../../../fonts/exeter/Exeter-Italic.ttf").as_slice(),
        ),
        (
            "Exeter-BoldItalic.ttf",
            include_bytes!("../../../fonts/exeter/Exeter-BoldItalic.ttf").as_slice(),
        ),
    ];
    run_checks("field-decorations", "decorations", &source, &assets).map(drop)
}

#[test]
#[ignore = "rests an indirect pointer over adjacent days on an iPad simulator"]
fn pointer_titles_follow_the_day_under_the_pointer() -> Result<()> {
    let source = include_str!("fields/pointer-tips.contract");
    run_checks("pointer-tips", "pointer-tips", source, &[]).map(drop)
}
