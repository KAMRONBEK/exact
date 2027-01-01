//! A declaration's range runs from its first token through its last, its children included,
//! on one line or several; the development table and the compiler's map say the same.
use super::*;
use crate::{build, regressions_tests::fixture};

#[test]
fn nested_inputs_use_their_publication_names() {
    let nested = Path::new("assets").join("one.svg");
    assert_eq!(key(&nested), "assets/one.svg");
    assert_eq!(key(Path::new("app.contract")), "app.contract");
    #[cfg(unix)]
    assert_ne!(key(Path::new(r"assets\one.svg")), key(&nested));
}

/// A one-line declaration, one over three lines, and one nested with a child of its own.
const SOURCE: &str = "component App\n  view\n    column testId=\"outer\"\n      text \"one\"\n      text \"three\"\n        testId=\"three\"\n        aria-label=\"Three lines\"\n      column\n        text \"inner\"\n";

/// Each element's path, and the source text its declaration covers.
const DECLARED: [(&str, &str); 5] = [
    ("/#0", "column testId=\"outer\"\n      text \"one\"\n      text \"three\"\n        testId=\"three\"\n        aria-label=\"Three lines\"\n      column\n        text \"inner\""),
    ("/#0/0", "text \"one\""),
    ("/#0/1", "text \"three\"\n        testId=\"three\"\n        aria-label=\"Three lines\""),
    ("/#0/2", "column\n        text \"inner\""),
    ("/#0/2/0", "text \"inner\""),
];

/// Every element whose place does not cover exactly its declaration, by path.
fn wrong(table: &Provenance) -> Vec<String> {
    let mut out = vec![];
    for (path, text) in DECLARED {
        let Some(at) = table.elements.get(path) else {
            out.push(format!("{path}: no place"));
            continue;
        };
        let covered = SOURCE.get(at.start..at.end).unwrap_or_default();
        if covered != text {
            out.push(format!("{path}: covers {covered:?}"));
        }
    }
    out
}

#[test]
fn source_paths_in_a_site_use_slashes_on_every_host() {
    let app = Path::new("apps").join("shop");
    let file = app.join("views").join("cart.contract");
    assert_eq!(display(&file, &app).unwrap(), "shop/views/cart.contract");
}

fn built() -> Provenance {
    let (_temp, request) = fixture(SOURCE);
    let result = build(&request);
    assert_eq!(
        result.verdict,
        exact_op::Verdict::Pass,
        "{:?}",
        result.findings
    );
    let bytes = std::fs::read(request.out.join("provenance.json")).unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[test]
#[ignore = "hourly: a declaration covers its last token on one line and several"]
fn a_declaration_covers_its_last_token_on_one_line_and_several() {
    assert_eq!(wrong(&built()), Vec::<String>::new());
}

/// Seed: a range one token short, ending before the last attribute.
#[test]
fn seeded_a_range_one_token_short_is_refused() {
    let mut table = built();
    let at = table.elements.get_mut("/#0/1").unwrap();
    at.end = SOURCE.find("aria-label").unwrap() + "aria-label=".len();
    assert_eq!(wrong(&table).len(), 1, "{:?}", wrong(&table));
}

/// Seed: a multiline range that ends on its first line.
#[test]
fn seeded_a_multiline_range_ending_on_its_first_line_is_refused() {
    let mut table = built();
    let at = table.elements.get_mut("/#0/1").unwrap();
    at.end = SOURCE.find("text \"three\"").unwrap() + "text \"three\"".len();
    assert_eq!(wrong(&table).len(), 1, "{:?}", wrong(&table));
}

fn release_omission_law(records: usize) -> Result<(), &'static str> {
    if records == 0 {
        Ok(())
    } else {
        Err("release lowering collected omission records")
    }
}

#[test]
fn release_lowering_collects_zero_omission_records() {
    let mut failures = vec![];
    for count in [8, 64, 512] {
        let mut source = String::from("component App\n  view\n    column\n");
        for _ in 0..count {
            source.push_str("      text \"Child\" color=\"control.accent\"\n");
        }
        let (_temp, mut request) = fixture(&source);
        std::fs::write(
            request.app.join("app.forma"),
            include_str!("../../apps/forma-starter/app.forma"),
        )
        .unwrap();
        for (development, seed) in [(false, false), (true, false), (false, true)] {
            request.development = development;
            let mut census = crate::census::Census::default();
            census.seed_release_omissions = seed;
            let start = std::time::Instant::now();
            crate::prepare_recorded(&request, &mut census).unwrap_or_else(|findings| {
                panic!("{count} omitted rows, development={development}, seed={seed}: {findings:?}")
            });
            let records = census.omitted_records;
            eprintln!("omitted rows={count} development={development} seed={seed} records={records} elapsed={:?}",start.elapsed());
            if seed {
                assert_eq!(records, count);
                assert_eq!(
                    release_omission_law(records),
                    Err("release lowering collected omission records")
                );
            } else if development {
                assert_eq!(
                    records, count,
                    "all offered omission records reached lowering"
                );
            } else if let Err(reason) = release_omission_law(records) {
                failures.push(format!("{count} omitted rows: {reason} ({records})"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn token_edits_keep_the_publications_omission_selection() {
    for (before, changed, same_selection) in [
        ("#123456", "accent", "#765432"),
        ("accent", "#123456", "accent"),
    ] {
        let (_temp, request) = fixture(
            "component App\n  view\n    column\n      text \"Child\" color=\"control.accent\"\n",
        );
        let design = format!(
            "forma test\n\ndials\n  accent: color = inherit\n\ntheme\n  unused = accent\n  control.accent = {before}\n"
        );
        let path = request.app.join("app.forma");
        std::fs::write(&path, &design).unwrap();
        let host = crate::Design::read(&request.app).unwrap();
        let refusal = host
            .prepare_token_edit("control.accent", changed)
            .err()
            .expect("the token edit must refuse");
        assert!(
            refusal.contains("changes omitted style readers"),
            "{refusal}"
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), design);
        host.prepare_token_edit("control.accent", same_selection)
            .unwrap();
    }
}

#[test]
fn indexed_positions_match_diagnostic_ranges_at_every_byte() {
    for text in ["", "\n", "a\r\n🐦é\n\nlast", "a\r\n🐦é\n\nlast\n"] {
        let lines = Lines::new(text);
        let offset = |line: u32, col: u32| {
            text.split_inclusive('\n')
                .take(line.saturating_sub(1) as usize)
                .map(str::len)
                .sum::<usize>()
                + col.saturating_sub(1) as usize
        };
        for line in 0..=6 {
            for col in 0..=text.len() as u32 + 1 {
                for (end_line, end_col) in [(line, col + 1), (line + 1, 2), (1, 1)] {
                    assert_eq!(
                        lines.range("source", [line, col, end_line, end_col]),
                        Range::in_text(
                            "source",
                            text,
                            offset(line, col),
                            offset(end_line, end_col)
                        ),
                        "{text:?} {line}:{col}..{end_line}:{end_col}"
                    );
                }
            }
        }
    }
}

#[test]
fn mapped_style_choices_stay_with_their_node_in_both_profiles() {
    use contract_lower::CaptureSites;
    let (_dir, app) = fixture(
        "component App\n  state busy = true\n  state waiting = false\n  view\n    column\n      button \"Pick\" appearance=\"none\" disabled=busy\n        :disabled\n          opacity=0.5\n      text \"Child\"\n      button \"Wait\" appearance=\"none\" disabled=waiting\n        :disabled\n          opacity=0.25\n",
    );
    for capture in [
        CaptureSites::Publication { omissions: true },
        CaptureSites::Selection,
    ] {
        let (plan, map) =
            contract::SourceMap::compile_path_capturing(&app.app.join("app.contract"), capture)
                .unwrap();
        let (sites, mut choices) = sites(
            &crate::plan::Plan::new(&plan),
            &map.unwrap(),
            &app.app,
            matches!(capture, CaptureSites::Selection),
        )
        .unwrap();
        let sites = serde_json::to_value(sites).unwrap();
        assert!(sites[0].get("selections").is_none());
        assert!(sites[1]["selections"]["opacity"]["candidates"].is_array());
        assert!(sites[2].get("selections").is_none());
        assert_eq!(choices.rows.len(), 2);
        assert!(choices.rows[&1].contains_key("opacity"));
        let mut page = crate::plan::Plan::new(&plan);
        let lower = |choices: &mut Selections, id| {
            selection_expression(&page, choices, id, &Default::default())
                .unwrap()
                .unwrap()
        };
        assert!(lower(&mut choices, 1).contains(r#"reads:["busy"]"#));
        let reached = choices.reached.get().unwrap().clone();
        let next = *choices.rows.keys().next_back().unwrap();
        assert!(lower(&mut choices, next).contains(r#"reads:["waiting"]"#));
        assert!(std::sync::Arc::ptr_eq(
            choices.reached.get().unwrap(),
            &reached
        ));
        page.facts.app_module.asset_path = "app.mjs".into();
        selection_expression(&page, &mut choices, 1, &Default::default()).unwrap();
        assert_eq!(choices.transactional.get(), Some(&true));
        assert!(choices
            .reached
            .get()
            .is_none_or(|r| !std::sync::Arc::ptr_eq(r, &reached)));
    }
}

#[test]
fn disabled_style_selection_reads_the_current_app_source() {
    let (_temp, request) = fixture(
        r##"component App:
  resource book = lookup() as shape string
  state chosen = ""
  action choose:
    chosen = book
  view:
    column:
      button "Choose" appearance="none" press=choose disabled=!current(book):
        :disabled:
          background-color="#999999"
      text chosen
"##,
    );
    std::fs::write(
        request.app.join("app.json"),
        r#"{"app":{"id":"dev.exact.test","name":"Test"},"modules":["app-sources"]}"#,
    )
    .unwrap();
    let module = request.app.join("modules/web");
    std::fs::create_dir_all(&module).unwrap();
    std::fs::write(
        module.join("index.mjs"),
        "export function implementation() { return { lookup: async () => 'Book' }; }",
    )
    .unwrap();
    let result = build(&request);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(request.out.join("index.html")).unwrap();
    assert!(html.contains("data-selection"));
    assert!(html.contains(r#"reads:["book"]"#));
}

/// Each derive reads the one before it twice, so the text of the last one in full holds the first
/// 32,768 times.
#[test]
fn a_style_selection_calls_the_derives_that_it_reads() {
    let mut source =
        String::from("component App:\n  state count = 1\n  derive d0 = count + count\n");
    for i in 1..16 {
        source += &format!("  derive d{i} = d{0} + d{0}\n", i - 1);
    }
    source += r#"  action more:
    count = count + 1
  view:
    button "More" appearance="none" press=more disabled=(d15 > 100):
      :disabled:
        opacity=0.5
"#;
    let (_temp, request) = fixture(&source);
    let result = build(&request);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(request.out.join("index.html")).unwrap();
    let selection = html.split("'data-selection':").nth(1).unwrap();
    let selection = &selection[..selection.find("}})").unwrap()];
    assert!(selection.len() < 1_000, "{}", selection.len());
    assert!(selection.contains(r#"reads:["count"]"#), "{selection}");
}

/// Both styles give the same opacity, so only the selection reads `other`.
#[test]
fn a_page_defines_the_derives_that_only_a_style_selection_reads() {
    let (_temp, request) = fixture(
        r#"style On:
  opacity=0.5
style Off:
  opacity=0.5
component App:
  state count = 1
  derive shown = count > 5
  derive other = count > 3
  action more:
    count = count + 1
  view:
    column:
      button "More" press=more
      text `${shown}` class=(other ? On : Off)
"#,
    );
    let result = build(&request);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(request.out.join("index.html")).unwrap();
    assert!(html.contains("winner:(d1('')?0:1)"), "{html}");
    assert!(html.contains("function d1("), "{html}");
}

/// The row's derive reads no row, but on a development page its function still takes the rows.
#[test]
fn a_style_selection_gives_a_row_derive_the_arguments_of_its_function() {
    let (_temp, request) = fixture(
        r#"style On:
  opacity=0.5
style Off:
  opacity=0.5
routes nav:
  home "/" Home:
    other "/other" Other
  notfound render=build
component App:
  state count = 1
  state extra = 0
  derive total = extra + count
  action follow(url: string):
    nav = go(nav, url)
  action more:
    count = count + 1
  view:
    main navigationKey=`${top(nav).id}` navigate=follow:
      button "More" press=more
      text total.toString()
      for row in [10, 20] key=row:
        let hot = count > 3
        text row.toString() class=(hot ? On : Off)
      outlet
component Home:
  view:
    text "Home"
component Other:
  view:
    text "Other"
"#,
    );
    let result = build(&request);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(request.out.join("index.html")).unwrap();
    assert!(html.contains("function d1(k,items)"), "{html}");
    assert!(html.contains("winner:(d1(k,items)?0:1)"), "{html}");
}

/// Both styles give the same opacity, so only the selection makes a range.
#[test]
fn a_page_defines_the_helpers_that_only_a_style_selection_calls() {
    let (_temp, request) = fixture(
        r#"style On:
  opacity=0.5
style Off:
  opacity=0.5
component App:
  state count = 1
  action more:
    count = count + 1
  view:
    column:
      button "More" press=more
      text count.toString() class=(range(count).filter(n => n > 1).length > 1 ? On : Off)
"#,
    );
    let result = build(&request);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(request.out.join("index.html")).unwrap();
    assert!(html.contains("winner:($range(s0).some("), "{html}");
    assert!(html.contains("const $range="), "{html}");
}

/// A page never counts the steps of a condition that it skips, but the record evaluates it.
#[test]
fn a_style_selection_does_not_count_list_steps() {
    let (_temp, request) = fixture(
        r#"style Few:
  opacity=0.3
style Many:
  opacity=0.6
style Some:
  opacity=0.9
component App:
  state count = 1
  action more:
    count = count + 1
  view:
    column:
      button "More" press=more
      text count.toString() class=(count < 9 ? Few : ([1, 2, 3].filter(n => n > count).length > 1 ? Many : Some))
"#,
    );
    let result = build(&request);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(request.out.join("index.html")).unwrap();
    let selection = html.split("'data-selection':").nth(1).unwrap();
    let (selection, binding) = selection.split_once("}})").unwrap();
    assert!(selection.contains("[1,2,3].some("), "{selection}");
    assert!(!selection.contains("$each("), "{selection}");
    assert!(binding.contains("$each("), "{html}");
}

/// The function of a row's derive counts its steps. The page skips this one, but the record reads it.
#[test]
fn a_style_selection_reads_list_derives_uncounted() {
    let (_temp, request) = fixture(
        r#"style Few:
  opacity=0.3
style Many:
  opacity=0.6
style Some:
  opacity=0.9
component App:
  state count = 1
  action more:
    count = count + 1
  view:
    column:
      button "More" press=more
      for row in [10, 20] key=row:
        let big = [1, 2, 3].filter(n => n > count + row).length
        text `${row} ${count}` class=(count < 9 ? Few : (big > 1 ? Many : Some))
"#,
    );
    let result = build(&request);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(request.out.join("index.html")).unwrap();
    assert!(html.contains("value:(d0(k,v)>1)"), "{html}");
    assert!(html.contains("const $uncounted="), "{html}");
    assert!(
        html.contains("'data-selection':$uncounted(()=>JSON"),
        "{html}"
    );
}

#[test]
fn consulted_inputs_skip_absent_watches_and_refuse_outside_app() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let app = root.join("apps/demo");
    let outside = root.join("outside.txt");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(app.join("app.contract"), "component App\n").unwrap();
    std::fs::write(&outside, "secret").unwrap();

    let app_file = app.join("app.contract");
    assert_eq!(
        consulted_input(&app, &app_file).unwrap(),
        Some(Path::new("app.contract"))
    );
    let absent_manifest = app.join("node_modules/tiny/package.json");
    assert_eq!(consulted_input(&app, &absent_manifest).unwrap(), None);
    let absent_design = app.join("node_modules/ui/ui.forma");
    assert_eq!(consulted_input(&app, &absent_design).unwrap(), None);

    let err = consulted_input(&app, &outside).unwrap_err();
    assert!(err.message.contains("outside the app directory"), "{err:?}");
    let absent_outside = root.join("node_modules/tiny/package.json");
    let err = consulted_input(&app, &absent_outside).unwrap_err();
    assert!(err.message.contains("outside the app directory"), "{err:?}");
}

#[test]
fn watch_filter_keeps_shared_inputs_and_unrelated_directories() {
    let app = Path::new("app");
    let paths = [
        "modules/meter/module.contract",
        "modules/meter/web/index.mjs",
        "modules/meter/types/base.ts",
        "modules/other/apple/variables.json",
        "modules/web/ios/logo.svg",
        "app.ts",
        "modules/meter/android/meter.jar",
        "modules/meter/apple/Meter.swift",
        "modules/Package.resolved",
    ]
    .map(|name| app.join(name));
    assert_eq!(
        web_watches(app, &paths).collect::<Vec<_>>(),
        paths[..6].iter().collect::<Vec<_>>()
    );
}

#[test]
#[cfg(unix)]
fn web_receipts_ignore_native_provider_watches_and_versioned_framework_aliases() {
    use std::{fs, os::unix::fs::symlink};
    let (_dir, request) = fixture(
        r#"use read from "local/meter"
component App:
  mutation result as shape string
  action measure:
    send result = read()
  view:
    button "Read" press=measure
"#,
    );
    fs::write(
        request.app.join("app.json"),
        r#"{"app":{"id":"dev.exact.test","name":"Test"},"packages":["local/meter"]}"#,
    )
    .unwrap();
    let module = request.app.join("modules/meter");
    fs::create_dir_all(module.join("web")).unwrap();
    fs::write(
        module.join("module.contract"),
        "module:\n  async read() -> string\n",
    )
    .unwrap();
    let provider = module.join("web/index.mjs");
    fs::write(&provider, "export async function read(){return 'one'}").unwrap();
    let receipt = |output: &str| {
        let result = build(&crate::Build {
            out: request.out.with_file_name(output),
            ..request.clone()
        });
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        result.receipt.input["inputs_sha256"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    fs::create_dir_all(module.join("apple")).unwrap();
    fs::write(module.join("apple/Meter.swift"), "// initial").unwrap();
    let baseline = receipt("baseline");
    fs::write(module.join("apple/Meter.swift"), "// updated").unwrap();
    fs::write(request.app.join("modules/Package.resolved"), "{}").unwrap();
    let framework = module.join("macos/Frameworks/macosx/Meter.framework");
    fs::create_dir_all(framework.join("Versions/A/Headers")).unwrap();
    fs::write(framework.join("Versions/A/Meter"), "binary").unwrap();
    symlink("A", framework.join("Versions/Current")).unwrap();
    symlink("Versions/Current/Headers", framework.join("Headers")).unwrap();
    symlink("Versions/Current/Meter", framework.join("Meter")).unwrap();
    assert_eq!(receipt("with-mac"), baseline);
    fs::write(&provider, "export async function read(){return 'two'}").unwrap();
    assert_ne!(receipt("changed-web"), baseline);
}

#[cfg(unix)]
#[test]
fn linked_contract_inputs_keep_the_installed_name_and_hash_member_edits() {
    use std::{fs, os::unix::fs::symlink};
    let (dir, mut request) = fixture(
        "use Label from \"ui/src/label.contract\"\ncomponent App:\n  view:\n    column:\n      Label()\n",
    );
    let workspace = dir.path().join("workspace");
    let app = workspace.join("apps/example");
    let ui = workspace.join("packages/ui");
    fs::create_dir_all(app.parent().unwrap()).unwrap();
    fs::rename(&request.app, &app).unwrap();
    request.app = app.clone();
    fs::create_dir_all(ui.join("src")).unwrap();
    fs::create_dir(app.join("node_modules")).unwrap();
    let members = workspace.join("package.json");
    let dependencies = app.join("package.json");
    fs::write(&members, r#"{"workspaces":["apps/*","packages/*"]}"#).unwrap();
    fs::write(&dependencies, r#"{"dependencies":{"ui":"workspace:*"}}"#).unwrap();
    fs::write(ui.join("package.json"), r#"{"name":"ui"}"#).unwrap();
    let label = ui.join("src/label.contract");
    let mut dev = crate::DevSession::default();
    let mut publish = |word: &str| {
        fs::write(
            &label,
            format!("component Label:\n  view:\n    text \"{word}\"\n"),
        )
        .unwrap();
        let out = dir.path().join(word);
        let (result, watches) = dev.build_observed(&crate::Build {
            out: out.clone(),
            ..request.clone()
        });
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        assert!(
            watches.contains(&label.canonicalize().unwrap()),
            "{watches:?}"
        );
        let places = fs::read_to_string(out.join("provenance.json")).unwrap();
        assert!(
            places.contains("example/node_modules/ui/src/label.contract"),
            "{places}"
        );
        assert!(fs::read_to_string(out.join("index.html"))
            .unwrap()
            .contains(word));
        result.receipt.input["inputs_sha256"].clone()
    };
    let link = app.join("node_modules/ui");
    symlink(&ui, &link).unwrap();
    assert_ne!(publish("Hello"), publish("Changed"));

    let refused = || {
        let result = build(&request);
        assert_ne!(result.exit_code, 0);
        assert!(!request.out.exists());
    };
    fs::write(&members, r#"{"workspaces":["apps/*"]}"#).unwrap();
    refused();
    fs::write(&members, r#"{"workspaces":["packages/*"]}"#).unwrap();
    refused();
    fs::write(&members, r#"{"workspaces":["apps/*","packages/*"]}"#).unwrap();
    fs::write(&dependencies, "{}").unwrap();
    refused();
    fs::write(
        &dependencies,
        r#"{"dependencies":{"ui":"file:../../../outside"}}"#,
    )
    .unwrap();
    let outside = dir.path().join("outside");
    fs::rename(&ui, &outside).unwrap();
    fs::remove_file(&link).unwrap();
    symlink(outside, link).unwrap();
    refused();
}

#[cfg(any(unix, windows))]
mod scoped_workspace {
    use super::*;
    use std::fs;

    fn link_dir(target: &Path, link: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, link).unwrap();
        #[cfg(windows)]
        {
            let result = std::process::Command::new("cmd.exe")
                .args(["/d", "/c", "mklink", "/j"])
                .arg(link)
                .arg(target)
                .output()
                .unwrap();
            assert!(result.status.success(), "{result:?}");
        }
    }

    fn linked(source: &str) -> (tempfile::TempDir, crate::Build) {
        let (dir, mut request) = fixture(
            "use Label from \"@me/ui/src/label.contract\"\ncomponent App:\n  view:\n    column:\n      Label()\n",
        );
        let app = dir.path().join("apps/example");
        let ui = dir.path().join("packages/ui");
        fs::create_dir(app.parent().unwrap()).unwrap();
        fs::rename(&request.app, &app).unwrap();
        fs::create_dir_all(app.join("node_modules/@me")).unwrap();
        fs::create_dir_all(ui.join("src")).unwrap();
        fs::write(
            dir.path().join("package.json"),
            r#"{"workspaces":["apps/*","packages/*"]}"#,
        )
        .unwrap();
        fs::write(
            app.join("package.json"),
            r#"{"dependencies":{"@me/ui":"workspace:*"}}"#,
        )
        .unwrap();
        fs::write(ui.join("package.json"), r#"{"name":"@me/ui"}"#).unwrap();
        fs::write(ui.join("src/label.contract"), source).unwrap();
        link_dir(&ui, &app.join("node_modules/@me/ui"));
        request.app = app;
        request.development = false;
        (dir, request)
    }

    fn generated(target: &str, import: &str) -> (tempfile::TempDir, crate::Build) {
        let (dir, request) = linked(&format!(
            "use word from \"{import}\"\ncomponent Label:\n  view:\n    text word()\n"
        ));
        let generated = dir.path().join(target);
        let scope = dir.path().join("packages/ui/node_modules/@ui");
        fs::create_dir_all(&scope).unwrap();
        fs::create_dir_all(&generated).unwrap();
        fs::write(
            generated.join("package.json"),
            r#"{"name":"@ui/generated","exports":{"./word":"./word.contract"}}"#,
        )
        .unwrap();
        fs::write(
            generated.join("word.contract"),
            "fn word() -> string = \"Hello\"\n",
        )
        .unwrap();
        link_dir(&generated, &scope.join("generated"));
        (dir, request)
    }

    #[cfg(unix)]
    #[test]
    fn workspace_internal_file_link() {
        workspace_link("./link.contract", "ui", "src/link.contract");
    }

    #[test]
    fn workspace_self_link() {
        workspace_link("@me/ui/word.contract", "ui", "node_modules/@me/ui");
    }

    #[test]
    fn workspace_sibling_link() {
        workspace_link("@me/icons/word.contract", "icons", "node_modules/@me/icons");
    }

    fn workspace_link(import: &str, target: &str, lookup: &str) {
        let (dir, request) = linked(&format!(
            "use word from \"{import}\"\ncomponent Label:\n  view:\n    text word()\n"
        ));
        let ui = dir.path().join("packages/ui");
        let package = dir.path().join("packages").join(target);
        if target == "icons" {
            fs::create_dir(&package).unwrap();
            fs::write(
                ui.join("package.json"),
                r#"{"name":"@me/ui","dependencies":{"@me/icons":"workspace:*"}}"#,
            )
            .unwrap();
            fs::write(package.join("package.json"), r#"{"name":"@me/icons"}"#).unwrap();
            fs::write(
                request.app.join("package.json"),
                r#"{"dependencies":{"@me/ui":"workspace:*","@me/icons":"workspace:*"}}"#,
            )
            .unwrap();
            link_dir(&package, &request.app.join("node_modules/@me/icons"));
        }
        let word = package.join("word.contract");
        fs::write(&word, "fn word() -> string = \"Hello\"\n").unwrap();
        let link = ui.join(lookup);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        if link.extension().is_some() {
            #[cfg(unix)]
            std::os::unix::fs::symlink(word, link).unwrap();
        } else {
            link_dir(&package, &link);
        }
        let (record, _) = recorded(&request);
        let keys = record["input_digests"].as_object().unwrap();
        assert!(keys.contains_key(&format!("node_modules/@me/{target}/word.contract")));
        assert!(
            !keys
                .keys()
                .any(|key| key.starts_with(&format!("node_modules/@me/ui/{lookup}"))),
            "{keys:?}"
        );
    }

    #[test]
    fn workspace_alias_is_local_to_each_member() {
        let (dir, request) = generated("packages/ui/.generated", "@ui/generated/word");
        let icons = dir.path().join("packages/icons");
        fs::create_dir_all(icons.join("node_modules/@ui")).unwrap();
        fs::create_dir(icons.join(".generated")).unwrap();
        fs::write(icons.join("package.json"), r#"{"name":"@me/icons"}"#).unwrap();
        fs::write(
            icons.join(".generated/package.json"),
            r#"{"name":"@ui/generated"}"#,
        )
        .unwrap();
        fs::write(
            icons.join(".generated/icon.contract"),
            "component Icon:\n  view:\n    text \"Icon\"\n",
        )
        .unwrap();
        link_dir(
            &icons.join(".generated"),
            &icons.join("node_modules/@ui/generated"),
        );
        fs::write(icons.join("index.contract"), "use Icon from \"@ui/generated/icon.contract\"\ncomponent Badge:\n  view:\n    Icon()\n").unwrap();
        link_dir(&icons, &request.app.join("node_modules/@me/icons"));
        fs::write(
            request.app.join("package.json"),
            r#"{"dependencies":{"@me/ui":"workspace:*","@me/icons":"workspace:*"}}"#,
        )
        .unwrap();
        fs::write(request.app.join("app.contract"), "use Label from \"@me/ui/src/label.contract\"\nuse Badge from \"@me/icons/index.contract\"\ncomponent App:\n  view:\n    column:\n      Label()\n      Badge()\n").unwrap();
        let (record, _) = recorded(&request);
        let keys = record["input_digests"].as_object().unwrap();
        assert!(keys.contains_key("node_modules/@me/ui/.generated/word.contract"));
        assert!(keys.contains_key("node_modules/@me/icons/.generated/icon.contract"));
    }

    #[test]
    fn workspace_alias_linked_scope() {
        let (dir, request) = generated("packages/ui/.generated", "@ui/generated/word");
        let ui = dir.path().join("packages/ui");
        let scope = ui.join("node_modules/@ui");
        fs::rename(&scope, ui.join(".scope")).unwrap();
        link_dir(&ui.join(".scope"), &scope);
        let (record, _) = recorded(&request);
        assert!(
            record["input_digests"]["node_modules/@me/ui/.generated/word.contract"].is_string()
        );
    }

    #[cfg(unix)]
    #[test]
    fn workspace_alias_vendored() {
        let (dir, request) = generated("packages/ui/.generated", "@ui/generated/word");
        let ui = dir.path().join("packages/ui");
        let alias = ui.join("node_modules/@ui/generated");
        fs::remove_file(&alias).unwrap();
        fs::rename(ui.join(".generated"), alias).unwrap();
        recorded(&request);
    }

    #[test]
    fn workspace_alias_uses_the_filesystem_case_of_the_member() {
        let (dir, request) = generated("packages/UI/.generated", "@ui/generated/word");
        let same_member = dir.path().join("packages/ui/.generated").is_dir();
        let result = build(&request);
        assert_eq!(result.exit_code == 0, same_member, "{:?}", result.findings);
    }

    #[test]
    fn workspace_alias_development_ranges() {
        let (dir, mut request) = generated("packages/ui/.generated", "@ui/generated/word");
        let ui = dir.path().join("packages/ui");
        fs::write(
            ui.join(".generated/word.contract"),
            "component Word:\n  view:\n    text \"Hello\"\n",
        )
        .unwrap();
        fs::write(
            ui.join("src/label.contract"),
            "use Word from \"@ui/generated/word\"\ncomponent Label:\n  view:\n    Word()\n",
        )
        .unwrap();
        request.development = true;
        let result = build(&request);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let places = fs::read_to_string(request.out.join("provenance.json")).unwrap();
        assert!(
            places.contains("example/node_modules/@me/ui/.generated/word.contract"),
            "{places}"
        );
    }

    #[test]
    fn workspace_alias_uses_the_relative_import_receipt_key() {
        for import in ["@ui/generated/word", "../.generated/word.contract"] {
            let (_dir, request) = generated("packages/ui/.generated", import);
            let (record, _) = recorded(&request);
            let keys = record["input_digests"].as_object().unwrap();
            assert!(
                keys.contains_key("node_modules/@me/ui/.generated/word.contract"),
                "{keys:?}"
            );
            assert!(
                !keys.keys().any(|key| key.contains("@ui/generated")),
                "{keys:?}"
            );
        }
    }

    #[test]
    fn workspace_alias_cannot_leave_the_verified_member() {
        for target in ["outside", "packages/other", "packages/ui-other"] {
            let (_dir, request) = generated(target, "@ui/generated/word");
            let result = build(&request);
            assert_ne!(result.exit_code, 0, "{target}");
            assert!(!request.out.exists());
        }
    }

    #[test]
    fn workspace_alias_does_not_authorize_an_app_import() {
        let (dir, request) = generated("packages/ui/.generated", "@ui/generated/word");
        let scope = request.app.join("node_modules/@ui");
        fs::create_dir(&scope).unwrap();
        link_dir(
            &dir.path().join("packages/ui/.generated"),
            &scope.join("generated"),
        );
        fs::write(request.app.join("app.contract"),
            "use Label from \"@me/ui/src/label.contract\"\nuse word from \"@ui/generated/word\"\ncomponent App:\n  view:\n    column:\n      Label()\n      text word()\n").unwrap();
        let result = build(&request);
        assert!(
            result
                .findings
                .iter()
                .any(|d| d.message.contains("outside the app")),
            "{:?}",
            result.findings
        );
        #[cfg(unix)]
        {
            let app = request.app.canonicalize().unwrap();
            let compiled = contract::compile_path_mapped(&app.join("app.contract")).unwrap();
            let mut publication = crate::build_inputs::Publication::new(&compiled.1);
            let alias = scope.join("generated");
            fs::remove_file(&alias).unwrap();
            link_dir(dir.path(), &alias);
            assert!(publication.installed_sources(&app, &compiled.1).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn workspace_alias_cannot_change_after_resolution() {
        let (dir, request) = generated("packages/ui/.generated", "@ui/generated/word");
        let app = request.app.canonicalize().unwrap();
        let compiled = contract::compile_path_mapped(&app.join("app.contract")).unwrap();
        let mut publication = crate::build_inputs::Publication::new(&compiled.1);
        let installed = publication
            .installed_sources(&app, &compiled.1)
            .unwrap()
            .unwrap();
        let ui = dir.path().join("packages/ui");
        let alias = ui.join("node_modules/@ui/generated");
        let other = ui.join(".other");
        fs::create_dir(&other).unwrap();
        for file in ["package.json", "word.contract"] {
            fs::copy(ui.join(".generated").join(file), other.join(file)).unwrap();
        }
        fs::remove_file(&alias).unwrap();
        link_dir(&other, &alias);
        let text = installed.compiled_sources().collect();
        let result = crate::build_inputs::read(&app, &installed, b"{}", &text, &publication, false);
        assert!(matches!(result, Err(error) if error.message.contains("link changed")));
        assert!(crate::build_prepare::prepare_checked(
            &request,
            &mut crate::census::Census::default(),
            Some(&compiled)
        )
        .is_err());
    }

    fn recorded(request: &crate::Build) -> (serde_json::Value, String) {
        let recording = crate::build_record::Recording {
            toolchain: "test",
            previous: None,
            app_source_maps: false,
            surfaces: None,
        };
        let result = crate::build_recorded(request, Some(&recording));
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let receipt = fs::read_dir(request.app.join(".exact/web-builds"))
            .unwrap()
            .map(Result::unwrap)
            .find(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
            .unwrap();
        let record: serde_json::Value =
            serde_json::from_slice(&fs::read(receipt.path()).unwrap()).unwrap();
        (
            record,
            result.receipt.input["inputs_sha256"]
                .as_str()
                .unwrap()
                .to_owned(),
        )
    }

    #[test]
    fn release_receipt_survives_relocation_and_relative_imports() {
        let publish = || {
            let (dir, request) = linked("use Part from \"../part.contract\" by platform\ncomponent Label:\n  view:\n    column:\n      Part()\n");
            fs::write(
                dir.path().join("packages/ui/part.contract"),
                "component Part:\n  view:\n    text \"Hello\"\n",
            )
            .unwrap();
            let (record, digest) = recorded(&request);
            let inputs = record["input_digests"].as_object().unwrap();
            for name in ["src/label.contract", "part.contract", "package.json"] {
                assert!(
                    inputs.contains_key(&format!("node_modules/@me/ui/{name}")),
                    "{inputs:?}"
                );
            }
            assert!(!inputs.contains_key("node_modules/@me/ui/part.web.contract"));
            assert!(inputs
                .keys()
                .all(|key| !Path::new(key).is_absolute() && !key.contains("..")));
            digest
        };
        assert_eq!(publish(), publish());
    }

    #[test]
    fn refusal_names_the_installed_source() {
        let (_dir, request) = linked("component Label:\n  action tap:\n    hideWindow()\n  view:\n    button \"Go\" press=tap\n");
        let d = crate::regressions_tests::refused(&request, "hideWindow");
        let range = d.range.unwrap();
        assert!(
            range
                .file
                .ends_with("node_modules/@me/ui/src/label.contract"),
            "{range:?}"
        );
        assert_eq!(range.line, 3);
        check_range(&request, "hideWindow", 3);
    }

    fn check_range(request: &crate::Build, message: &str, line: usize) {
        let entry = request.app.join("app.contract");
        let findings = crate::check_source(&entry, &fs::read_to_string(&entry).unwrap());
        let range = findings
            .iter()
            .find(|d| d.message.contains(message))
            .and_then(|d| d.range.as_ref())
            .unwrap_or_else(|| panic!("{findings:?}"));
        assert_eq!(
            Path::new(&range.file),
            Path::new("node_modules/@me/ui/src/label.contract")
        );
        assert_eq!(range.line, line);
    }

    #[test]
    fn check_locates_an_inert_scroll_handler_in_the_install() {
        let (_dir, request) = linked(
            r#"component Label:
  state moving = false
  action grab:
    moving = true
  view:
    scroll height=100 scrolldragstart=grab:
      text (moving ? "Moving" : "Still")
"#,
        );
        check_range(&request, "scrolldragstart", 6);
    }

    #[test]
    fn missing_manifest_precedes_a_bad_workspace_link() {
        let (dir, request) = linked("component Label:\n  view:\n    text \"Hello\"\n");
        fs::remove_file(request.app.join("app.json")).unwrap();
        fs::write(
            dir.path().join("package.json"),
            r#"{"workspaces":["apps/*"]}"#,
        )
        .unwrap();
        let result = build(&request);
        assert_eq!(result.findings[0].message, "Cannot read app.json");
    }

    #[test]
    fn constructed_package_cannot_traverse_the_install() {
        let (dir, request) = linked("");
        let app = request.app.canonicalize().unwrap();
        fs::write(
            app.join("package.json"),
            r#"{"dependencies":{"@me/../@me/ui":"workspace:*"}}"#,
        )
        .unwrap();
        let root = dir.path().join("packages/ui").canonicalize().unwrap();
        let package = contract::Package {
            name: "@me/../@me/ui".into(),
            version: String::new(),
            manifest: root.join("package.json"),
            root,
        };
        assert!(package.workspace_link(&app).is_none());
    }

    #[test]
    fn scope_cannot_redirect_the_install_outside_the_app() {
        let (dir, request) = linked("component Label:\n  view:\n    text \"Hello\"\n");
        let scope = request.app.join("node_modules/@me");
        let redirected = dir.path().join("outside");
        fs::rename(&scope, &redirected).unwrap();
        link_dir(&redirected, &scope);
        assert_ne!(build(&request).exit_code, 0);
    }
}
