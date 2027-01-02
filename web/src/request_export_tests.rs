use super::*;

#[test]
fn request_export_refuses_a_scalar_split_and_a_cached_only_publication() {
    let source = r#"routes nav:
  home "/"
  second "/second/:id" render=request
component App:
  state n = 0
  action step:
    n = n + 1
  view:
    column:
      if top(nav).name == "home":
        link "Second" href="/second/item"
      if top(nav).name == "second":
        link "Home" href="/"
      button `Step ${n}` press=step
"#;
    let cached = FIXTURE.replace("render=request", "render=cached");
    for (source, word) in [(source, "regions"), (cached.as_str(), "render=cached")] {
        let app = app_of(MANIFEST, source, &[("app.ts", APP)]);
        let site = release_at(app.path(), app.path().join("site"));
        let result = build_public(&site, None, &[]);
        assert_ne!(result.exit_code, 0);
        assert!(
            result.findings[0].message.contains(word),
            "{:?}",
            result.findings
        );
        assert!(!site.out.exists());
    }
}

#[test]
fn request_export_leaves_editors_on_the_client_route() {
    let source = edit(&[
        ("routes nav:", "atom mention prefix=\"@\"\nroutes nav:"),
        (
            "render=request",
            "render=request\n    compose \"/compose\" render=client",
        ),
        ("component App:", "component App:\n  state draft = \"\""),
        (
            "      else:",
            r#"      elif route.name == "compose":
        textarea aria-label="Draft" bind=draft markup="markdown" atoms="mention"
      else:"#,
        ),
    ]);
    let server = export_editor_app(MANIFEST, &source);
    seven(&server);
    assert!(render_public(&server, "/compose", LIMITS, no_get, |_| panic!()).is_none());
}

#[test]
fn request_export_with_root_handles() {
    let source = edit(&[
        ("render=build", "render=client"),
        ("component App:", "component App:\n  state draft = \"\""),
        (
            "      else:",
            r#"      else:
        textarea aria-label="Draft" bind=draft markup="markdown" -exact-block-handles=true"#,
        ),
    ]);
    let mut manifest: serde_json::Value = serde_json::from_str(MANIFEST).unwrap();
    manifest["web_routes"] = json!({"client_shell":true});
    let app = app_of(&manifest.to_string(), &source, &[("app.ts", APP)]);
    check_answered_markup(app.path());
}

fn export_editor_app(manifest: &str, source: &str) -> Server {
    let app = app_of(manifest, source, &[("app.ts", APP)]);
    let site = release_at(app.path(), app.path().join("site"));
    let built = build_public(&site, None, &["lookup"]);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let archive = &built.result["request_server"];
    let file = Path::new(archive["path"].as_str().unwrap());
    let pin = archive["sha256"].as_str().unwrap();
    load_public(&site.out, file, pin, &["lookup"]).unwrap()
}

#[test]
fn request_export_guarded_editor() {
    let source = edit(&[
        ("render=request", "render=request\n    compose \"/compose\" render=request:\n      when allowed else redirect list"),
        ("component App:", "component App:\n  state draft = \"\"\n  resource allowed = access() as shape bool else empty()"),
        ("      else:", r#"      elif route.name == "compose":
        textarea aria-label="Draft" bind=draft markup="markdown" -exact-block-handles=true
      else:"#),
    ]);
    let code =
        format!("{APP}export async function access(): Promise<boolean> {{ return true; }}\n");
    let app = app_of(MANIFEST, &source, &[("app.ts", &code)]);
    let site = release_at(app.path(), app.path().join("site"));
    let built = build_public(&site, None, &["lookup"]);
    assert_ne!(built.exit_code, 0);
    assert_eq!(
        built.findings[0].message,
        "--request-server cannot export live Markdown"
    );
}

#[test]
fn request_export_covered_editor() {
    let source = FIXTURE
        .split_once("  view:")
        .unwrap()
        .0
        .replace("render=build", "render=client")
        + r#"  state draft = ""
  view:
    main height="100%" navigationKey=`${top(nav).id}` navigate=follow:
      for visit in stack(nav) key=visit.id:
        column navigationKey=`${visit.id}` height="100%":
          if visit.name == "list":
            textarea aria-label="Draft" bind=draft markup="markdown"
          else:
            scroll document scrollTop=300 flex=1 min-height=0:
              text item.title
"#;
    let app = app_of(MANIFEST, &source, &[("app.ts", APP)]);
    let site = release_at(app.path(), app.path().join("site"));
    let built = build_public(&site, None, &["lookup"]);
    assert_ne!(built.exit_code, 0);
    assert_eq!(
        built.findings[0].message,
        "--request-server cannot export live Markdown"
    );
    assert!(!site.out.exists());
}

#[test]
fn request_export_no_data_editor() {
    let source = r#"routes nav:
  list "/" render=build:
    compose "/compose" render=request
component App:
  state draft = ""
  view:
    textarea aria-label="Draft" bind=draft markup="markdown"
"#;
    let app = app_of(MANIFEST, source, &[]);
    let site = release_at(app.path(), app.path().join("site"));
    let built = build_public(&site, None, &[]);
    assert_ne!(built.exit_code, 0);
    assert!(!site.out.exists());
    assert_eq!(
        built.findings[0].message,
        "--request-server cannot export live Markdown"
    );
}

#[test]
fn request_export_names_unsupported_features_before_publishing() {
    let source = include_str!("../tests/request-adoption/app.contract");
    let surface = r#"canvas surface=meter() height=80 aria-label="Meter""#;
    let cases = [
        (
            "text fields with atoms",
            json!({}),
            r#"textarea bind=draft atoms="mention" aria-label="Draft""#,
        ),
        (
            "live Markdown",
            json!({"web_live_markdown":true}),
            r#"text item.name markup="markdown""#,
        ),
        (
            "live Markdown",
            json!({}),
            r#"if item.name == "Seven":
          textarea bind=draft markup="markdown" aria-label="Draft""#,
        ),
        (
            "server-driven surfaces",
            json!({}),
            "remote-surface:\n          text \"Slot\"",
        ),
        (
            "game surfaces",
            json!({"surfaces":{"meter":"m::Meter"}}),
            surface,
        ),
    ];
    for (name, mut manifest, view) in cases {
        manifest["app"] = json!({"id":"dev.exact.web.export","name":"Export"});
        let source = source.replace(
            "        SaveButton()",
            &format!("        {view}\n        SaveButton()"),
        );
        let source = if view.contains("textarea") {
            source.replace(
                "component App:",
                "atom mention prefix=\"@\"\ncomponent App:\n  state draft = \"\"",
            )
        } else {
            source
        };
        let app = app_of(&manifest.to_string(), &source, &[]);
        let site = release_at(app.path(), app.path().join("site"));
        let recording = crate::build_record::Recording {
            toolchain: "test",
            previous: None,
            app_source_maps: false,
            surfaces: Some(|_, _, _, _| crate::SurfaceModule {
                files: Ok([("surface.wasm".into(), b"compiled".to_vec())].into()),
                sources: Vec::new(),
            }),
        };
        let result = build_public(&site, Some(&recording), &[]);
        assert_ne!(result.exit_code, 0, "{name}");
        assert_eq!(
            result.findings[0].message,
            format!("--request-server cannot export {name}")
        );
        assert!(!site.out.exists());
        assert!(app.path().read_dir().unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("exact-request-")
        }));
    }
}

#[test]
fn request_export_refuses_event_streams_without_markdown() {
    // A router that replaces the page refuses streams before export sees them.
    let source = r#"routes nav:
  stock "/" render=build
source updates() -> number:
  url "https://shop.example/updates"
component App:
  state count = 0
  resource shelf = updates()
  action record:
    count = shelf
  view:
    text count.toString()
"#;
    let manifest = json!({
        "app":{"id":"dev.exact.web.export","name":"Export"},
        "event_streams":{"shelf":{"on_event":"record"}}
    });
    let app = app_of(&manifest.to_string(), source, &[]);
    let parent = tempfile::tempdir().unwrap();
    let site = release_at(app.path(), parent.path().join("dist"));
    let result = build_public(&site, None, &[]);
    assert_ne!(result.exit_code, 0);
    assert_eq!(
        result.findings[0].message,
        "--request-server cannot export event streams"
    );
    assert_eq!(parent.path().read_dir().unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn request_export_refuses_non_utf8_paths_before_publishing() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let app = app_of(MANIFEST, FIXTURE, &[("app.ts", APP)]);
    let temp = tempfile::tempdir().unwrap();
    let invalid = temp.path().join(OsStr::from_bytes(b"build-\xff"));
    for site in [
        release_at(app.path(), invalid.join("dist")),
        release_at(app.path(), invalid.clone()),
        release_at(&invalid, temp.path().join("dist")),
    ] {
        let result = build_public(&site, None, &["lookup"]);
        assert_ne!(result.exit_code, 0);
        assert_eq!(result.findings[0].id, "web.usage");
        assert!(
            result.findings[0].message.contains("UTF-8"),
            "{:?}",
            result.findings
        );
        assert_eq!(temp.path().read_dir().unwrap().count(), 0);
    }
}

// An Apple file system creates no such name.
#[cfg(target_os = "linux")]
#[test]
fn a_build_refuses_non_utf8_paths_by_name_before_writing() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let app = app_of(MANIFEST, FIXTURE, &[("app.ts", APP)]);
    let temp = tempfile::tempdir().unwrap();
    // The app exists, so only its name can be refused.
    let odd = temp.path().join(OsStr::from_bytes(b"app-\xff"));
    std::fs::create_dir(&odd).unwrap();
    for name in ["app.contract", "app.json", "app.ts"] {
        std::fs::copy(app.path().join(name), odd.join(name)).unwrap();
    }
    let link = temp.path().join("link");
    std::os::unix::fs::symlink(&odd, &link).unwrap();
    let out = temp.path().join("dist");
    let odd_out = temp.path().join(OsStr::from_bytes(b"site-\xff"));
    for (site, place, name) in [
        (release_at(&odd, out.clone()), "app", "app-\u{fffd}"),
        (release_at(&link, out.clone()), "app", "app-\u{fffd}"),
        (release_at(app.path(), odd_out), "output", "site-\u{fffd}"),
    ] {
        let results = [
            crate::build(&site),
            crate::build_dev(&site, &mut crate::DevSession::default()),
        ];
        for result in results {
            assert_ne!(result.exit_code, 0);
            let finding = &result.findings[0];
            assert_eq!(finding.id, "web.usage");
            let start = format!("The {place} path is not UTF-8: ");
            assert!(finding.message.starts_with(&start), "{finding:?}");
            assert!(finding.message.contains(name), "{finding:?}");
        }
        assert_eq!(temp.path().read_dir().unwrap().count(), 2);
        assert_eq!(odd.read_dir().unwrap().count(), 3);
    }
}

#[cfg(unix)]
#[test]
fn request_export_rollback_leaves_a_completed_sibling_loadable() {
    use sha2::{Digest, Sha256};
    let app = app_of(MANIFEST, FIXTURE, &[("app.ts", APP)]);
    let parent = tempfile::tempdir().unwrap();
    let site = |name: &str| release_at(app.path(), parent.path().join(name));
    let first = site("blocked");
    let second = site("dist");
    std::os::unix::fs::symlink("absent", &first.out).unwrap();

    // Pause the first build after staging its private file, before the directory rename.
    let mut census = Census::default();
    census.offline = true;
    census.prepare_requests = Some(Preparation::for_export(&["lookup"]));
    let prepared = crate::prepare_recorded(&first, &mut census).unwrap();
    let digests = prepared
        .files
        .iter()
        .map(|(name, data)| (name.clone(), format!("{:x}", Sha256::digest(data))))
        .collect();
    let archive = prepared
        .server
        .unwrap()
        .archive(&census, &prepared.plan)
        .unwrap();
    let pending = archive
        .stage(parent.path(), &digests, &prepared.files)
        .unwrap();
    let built = build_public(&second, None, &["lookup"]);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let error = output::publish_with_measure(&first.out, prepared.files, crate::Measure::RawOnly)
        .err()
        .unwrap();
    assert!(
        error.message.contains("publish staging directory"),
        "{error:?}"
    );
    drop(pending);

    let private = &built.result["request_server"];
    let file = Path::new(private["path"].as_str().unwrap());
    let pin = private["sha256"].as_str().unwrap();
    seven(&load_public(&second.out, file, pin, &["lookup"]).unwrap());
    assert_eq!(parent.path().read_dir().unwrap().count(), 4);
}

#[cfg(unix)]
#[test]
fn request_export_removes_only_its_own_private_file_on_failure() {
    use std::{
        fs,
        os::unix::fs::{symlink, PermissionsExt},
    };
    let app = app_of(MANIFEST, FIXTURE, &[("app.ts", APP)]);
    let temp = tempfile::tempdir().unwrap();
    let publish = |out| {
        build_public(
            &release_at(app.path(), temp.path().join(out)),
            None,
            &["lookup"],
        )
    };
    // The destination appears absent until rename tries to replace a link with a directory.
    symlink("absent", temp.path().join("blocked")).unwrap();
    let failed = || {
        let result = publish("blocked");
        assert_ne!(result.exit_code, 0);
        assert!(
            result.findings[0]
                .message
                .contains("publish staging directory"),
            "{:?}",
            result.findings
        );
    };
    failed();
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);

    let built = publish("dist");
    let private = Path::new(built.result["request_server"]["path"].as_str().unwrap());
    let bytes = fs::read(private).unwrap();
    failed();
    assert_eq!(fs::read(private).unwrap(), bytes);
    fs::set_permissions(private, fs::Permissions::from_mode(0o644)).unwrap();
    let again = publish("second");
    assert_eq!(again.exit_code, 0, "{:?}", again.findings);
    let other = Path::new(again.result["request_server"]["path"].as_str().unwrap());
    assert_ne!(other, private);
    assert_eq!(
        again.result["request_server"]["sha256"],
        built.result["request_server"]["sha256"]
    );
    assert_eq!(fs::read(other).unwrap(), bytes);
    assert_eq!(
        fs::metadata(other).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[test]
fn request_export_restores_the_file_picker_and_managed_frame_display() {
    let picker = format!("{APP}\nexport function pickFiles(files: File[]) {{ return []; }}");
    let frames = MANIFEST.replacen(
        '{',
        r#"{"web_previews":{"origin":"https://preview.example"},"#,
        1,
    );
    let frame = edit(&[
        (
            "  derive route",
            "  state url = \"https://preview.example/view\"\n  derive route",
        ),
        (
            "        SaveButton()",
            r#"        SaveButton()
        iframe src=url sandbox="" frame-sizing="content-height" display="block" max-height=240"#,
        ),
    ]);
    let file = edit(&[(
        "        SaveButton()",
        r#"        input type="file" aria-label="Import""#,
    )]);
    for (manifest, source, ts) in [
        (OWNED, file, picker.as_str()),
        (frames.as_str(), frame, APP),
    ] {
        let app = app_of(manifest, &source, &[("app.ts", ts)]);
        check_answered_markup(app.path());
    }
}

#[test]
fn request_export_keeps_the_published_element_and_its_styles() {
    let cases = [
        (
            "media players",
            json!({}),
            r#"video src="/movie.mp4" aria-label="Movie""#,
        ),
        (
            "module views",
            json!({"modules":["map-view"]}),
            "map-view width=200 height=120",
        ),
        (
            "pointer",
            json!({}),
            r#"text "Touch" padding=(device.pointer == "coarse" ? 20 : 10)"#,
        ),
        (
            "size",
            json!({}),
            r#"text "Size" padding=(device.width >= 840 ? 20 : 10)"#,
        ),
    ];
    for (name, mut manifest, view) in cases {
        manifest["app"] = json!({"id":"dev.exact.web.export","name":"Export"});
        let mut source = FIXTURE.replace(
            "        SaveButton()",
            &format!("        {view}\n        SaveButton()"),
        );
        let mut files = vec![("app.ts", APP)];
        match name {
            "module views" => files.push(("modules/web/index.js", r#"
                export const abi = 1;
                export const roster = {'map-view': {}};
                export function create() {}
                export function setProps() {}
                export function destroy() {}
            "#)),
            "pointer" | "size" => source = source.replace(
                "component App:",
                "type Device = { pointer: string, width: number }\ncomponent App:\n  resource device = exactViewport() as shape Device",
            ),
            _ => {}
        }
        let app = app_of(&manifest.to_string(), &source, &files);
        check_answered_markup(app.path());
    }
}

fn check_answered_markup(app: &Path) {
    let site = release_at(app, app.join("dist"));
    let resolve = |s: &Server| ask(s, LIMITS, |_| Ok(json!({"title":"Seven"})));
    let expected = resolve(&prepare_public(app, &["lookup"]).unwrap());
    assert_eq!(expected.status, 200, "{:?}", expected.refusal);
    let built = build_public(&site, None, &["lookup"]);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let private = &built.result["request_server"];
    let file = Path::new(private["path"].as_str().unwrap());
    let pin = private["sha256"].as_str().unwrap();
    let answer = resolve(&load_public(&site.out, file, pin, &["lookup"]).unwrap());
    assert_eq!(answer.status, 200, "{:?}", answer.refusal);
    assert_eq!(answer.html, expected.html);
}

/// Pages that read their query, so the published scripts find each row by its whole path.
#[test]
fn a_list_with_a_query_answers_with_the_row_keys_of_the_published_page() {
    let source = include_str!("../../apps/web-fixture/app.contract");
    let edits = [
        (
            "type Product = {",
            "type Detail = {\n  title: string,\n}\ntype Product = {",
        ),
        (
            "  derive current = top(nav)\n",
            "  derive current = top(nav)\n  resource item = lookup(\"7\") as shape Detail else empty()\n",
        ),
        (
            "            h1 \"Objects for an invented room\"\n",
            "            h1 \"Objects for an invented room\"\n            text item.title\n",
        ),
        // Two rows with one key differ by their ordinals.
        ("id=\"loop-tray\"", "id=\"fold-box\""),
    ];
    let source = edits.iter().fold(source.to_owned(), |source, (from, to)| {
        assert_eq!(source.matches(from).count(), 1, "{from}");
        source.replacen(from, to, 1)
    });
    let article = include_str!("../../apps/web-fixture/article.contract");
    let picture = include_str!("../../apps/web-fixture/assets/object.svg");
    let files = [
        ("app.ts", APP),
        ("article.contract", article),
        ("assets/hero.svg", picture),
        ("assets/object.svg", picture),
    ];
    let manifest = include_str!("../../apps/web-fixture/app.json");
    let app = app_of(manifest, &source, &files);
    let parent = tempfile::tempdir().unwrap();
    let site = release_at(app.path(), parent.path().join("dist"));
    let built = build_public(&site, None, &["lookup"]);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let private = &built.result["request_server"];
    let file = Path::new(private["path"].as_str().unwrap());
    let pin = private["sha256"].as_str().unwrap();
    let loaded = load_public(&site.out, file, pin, &["lookup"]).unwrap();
    let prepared = prepare_public(app.path(), &["lookup"]).unwrap();
    for server in [&prepared, &loaded] {
        assert_eq!(server.refusals().count(), 0);
        for (url, rows) in [
            (
                "/products",
                &["fold-box:0", "fold-box:1", "paper-lamp:0"][..],
            ),
            ("/products?category=light", &["paper-lamp:0"]),
            ("/products?category=absent", &[]),
            ("/products/fold-box", &["fold-box:0", "fold-box:1"]),
        ] {
            let page = render_public(server, url, LIMITS, no_get, |_| {
                Ok(json!({"title": "From the host"}))
            })
            .unwrap();
            assert_eq!((page.status, &page.refusal), (200, &None), "{url}");
            for row in ["fold-box:0", "fold-box:1", "paper-lamp:0"] {
                let (id, ordinal) = row.split_once(':').unwrap();
                let key = format!("&quot;\\&quot;{id}\\&quot;:{ordinal}&quot;]]\"");
                assert_eq!(page.html.contains(&key), rows.contains(&row), "{url} {row}");
            }
        }
    }
}

#[test]
fn request_markup_keeps_the_row_targets_of_the_published_script() {
    let source = edit(&[
        (
            "  action again:",
            r#"  action edit:
    focus("entry")
    showPopover("tip", source="anchor")
  action again:"#,
        ),
        (
            "        SaveButton()",
            r#"        for key in ["a", "b"] key=key:
          button key id="anchor" press=edit
          input id="entry" aria-label="Entry"
          column id="tip" popover="manual":
            text key"#,
        ),
    ]);
    let page = ask(&server(&source), LIMITS, |_| Ok(json!({"title":"Lamp"})));
    assert_eq!((page.status, &page.refusal), (200, &None));
    for name in ["entry", "anchor", "tip"] {
        assert_eq!(page.html.matches(&format!(r#"id="{name}@"#)).count(), 2);
    }
}

#[test]
fn request_export_checks_the_staged_server_before_publishing() {
    let app = app_of(MANIFEST, FIXTURE, &[("app.ts", APP)]);
    let parent = tempfile::tempdir().unwrap();
    let site = release_at(app.path(), parent.path().join("site"));
    let mut census = Census::default();
    census.offline = true;
    census.prepare_requests = Some(Preparation::for_export(&["lookup"]));
    let mut prepared = crate::prepare_recorded(&site, &mut census).unwrap();
    let server = prepared
        .server
        .unwrap()
        .archive(&census, &prepared.plan)
        .unwrap();

    // The file's digest will match. Only projecting the archived plan can catch this change.
    let html = prepared.files.get_mut("routes/1.html").unwrap();
    let original = std::str::from_utf8(html).unwrap();
    *html = original.replacen("<main ", "<main hidden ", 1).into_bytes();
    let error = output::publish_recorded(
        &site.out,
        prepared.files,
        prepared.receipt,
        &mut prepared.assets,
        crate::Measure::RawOnly,
        Some(server),
    )
    .err()
    .expect("a mismatched document was published");
    assert!(error.message.contains("routes/1.html"), "{error:?}");
    assert_eq!(parent.path().read_dir().unwrap().count(), 0);
}

#[test]
fn a_deployed_server_logs_where_the_app_declares_what_it_refused() {
    let source = edit(&[(
        "link href=\"/\" testId=\"back\"",
        "link href=item.title testId=\"back\"",
    )]);
    let app = app_of(MANIFEST, &source, &[("app.ts", APP)]);
    let site = release_at(app.path(), app.path().join("site"));
    let built = build_public(&site, None, &["lookup"]);
    let private = &built.result["request_server"];
    let file = Path::new(private["path"].as_str().unwrap());
    let places = file.with_extension("places");
    let bytes = std::fs::read(&places).unwrap();
    let second = app_of(MANIFEST, &format!("\n{source}"), &[("app.ts", APP)]);
    let built_again = build_public(
        &release_at(second.path(), second.path().join("site")),
        None,
        &["lookup"],
    );
    let sibling = &built_again.result["request_server"]["places"];
    let load = || {
        load_public(
            &site.out,
            file,
            private["sha256"].as_str().unwrap(),
            &["lookup"],
        )
        .unwrap()
    };
    let refuse = |server: &Server| ask(server, LIMITS, |_| Ok(json!({"title": "/vault"})));
    let server = load();
    let valid = ask(&server, LIMITS, |_| Ok(json!({"title": "/"})));
    assert_eq!(valid.status, 200);
    std::fs::copy(sibling.as_str().unwrap(), &places).unwrap();
    assert_ne!(std::fs::read(&places).unwrap(), bytes);
    let unavailable = "source locations unavailable";
    assert!(refuse(&server).log.unwrap().contains(unavailable));
    std::fs::remove_file(&places).unwrap();
    let missing = load();
    assert!(refuse(&missing).log.unwrap().contains(unavailable));
    std::fs::write(&places, bytes).unwrap();
    assert!(refuse(&missing).log.unwrap().contains(unavailable));
    assert!(refuse(&server).log.unwrap().contains(unavailable));
    let server = load();
    let page = refuse(&server);
    std::fs::remove_file(&places).unwrap();
    assert_eq!(refuse(&server).log, page.log);
    assert_eq!(page.status, 500, "{page:?}");
    let line = source.lines().position(|l| l.contains("\"back\"")).unwrap();
    let place = format!("app.contract:{}:14: web.static-required", line + 1);
    let log = page.log.unwrap();
    assert!(log.starts_with("Cannot serve /details/:id: "), "{log}");
    assert!(log.ends_with(&place), "{log} {place}");
    assert!(!page.html.contains("vault"));
}
