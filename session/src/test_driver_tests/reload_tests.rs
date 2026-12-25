use super::*;

#[test]
fn seeded_stored_settings_precede_initializers_and_reload_keeps_edits() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"component App:
  state draft = "" persist
  state tags: string[1] = [] persist
  state initial = draft
  state edits = 0
  action edit(value: string):
    draft = value
    edits = edits + 1
  view:
    column testId="root":
      input value=draft input=edit aria-label="Note" testId="note"

test "previous account":
  stored draft "old note"
  stored tags ["work"]
  expect state initial == "old note"
  expect state tags == ["work"]
test "restore before initialization":
  stored draft "unfinished"
  expect state initial == "unfinished"
  expect state tags == []
  type "note" "tea"
  expect state edits == 1
  resize 320x500
  reload
  expect layout "root" width == 320
  expect state initial == "tea"
  expect state edits == 0
  type "note" "coffee"
  reload
  expect state draft == "coffee"
test "fresh install":
  expect state draft == ""
  reload
  expect state draft == ""
"#,
    )
    .unwrap();
    let out = exact_test(&dir.0, "app.contract");
    assert_eq!(out.text, "3 tests, 0 failed", "{:?}", out.findings);
}

#[test]
fn a_record_survives_reload_and_can_be_stored_before_a_test() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"type Game = { title: string, by: option<string> }
component App:
  state games: Game[4] = [] persist
  derive told = games.map(g => `${g.title} ${g.by ?? "nobody"}`).join(",")
  action add:
    games = games.concat([Game(title="new", by=none)]).slice(0, 4)
  view:
    button "Add" press=add testId="add"

test "records":
  stored games [["old", "me"]]
  expect state told == "old me"
  tap "add"
  reload
  expect state told == "old me,new nobody"
"#,
    )
    .unwrap();
    let out = exact_test(&dir.0, "app.contract");
    assert_eq!(out.text, "1 tests, 0 failed", "{:?}", out.findings);
}

#[test]
fn seeded_invalid_settings_fail_before_open_instead_of_taking_the_default() {
    let dir = Dir::fresh().unwrap();
    let limit = 256 * 1024;
    let full = "ø".repeat((limit - 2) / 2);
    let source = format!(
        r#"component App:
  state draft = "" persist
  state tags: string[1] = [] persist
  state edits = 0
  view:
    text draft

test "unknown":
  stored typo "hello"
test "transient":
  stored edits 1
test "wrong type":
  stored draft false
test "too many":
  stored tags ["a", "b"]
test "one byte over":
  stored draft "{full}x"
test "at the limit":
  stored draft "{full}"
  expect state draft == "{full}"
"#
    );
    std::fs::write(dir.0.join("app.contract"), &source).unwrap();
    let out = exact_test(&dir.0, "app.contract");
    assert_eq!(out.text, "6 tests, 5 failed", "{:?}", out.findings);
    let rows = failures(&out);
    let bound = format!("{limit} bytes");
    for (i, reason) in ["persist", "persist", "string", "maximum 1", &bound]
        .iter()
        .enumerate()
    {
        let error = &rows[i].1[0];
        let at = out.findings[i].range.as_ref().unwrap();
        assert_eq!(&source[at.start..at.end], "stored", "{error}");
        assert_eq!(at.line, 9 + 2 * i);
        assert!(
            error.contains("stored") && error.contains(reason),
            "{error}"
        );
        assert!(out.result["tests"][i]["checkpoint"].is_null());
    }
}

pub(super) fn single_test_reload(app: &Path, items: &str, build: crate::cli::AppBuilder) {
    let mode = CompileMode::Authored;
    std::fs::write(app.join("items.ts"), items).unwrap();
    let reload = r#"test "reload reuses bytecode with fresh state"
  clock settle
  expect text "status" == "Hill 1"
  reload
  clock settle
  expect text "status" == "Hill 1"
"#;
    std::fs::write(app.join("app.test.contract"), reload).unwrap();
    let tests = parse(app, reload, mode).unwrap();
    let plan = crate::startup::suite_source(app, mode).unwrap();
    let mut uncached = SuitePlan::new(plan, true, Some(build));
    uncached.build.cache = None;
    let (at, error) = TestApp {
        suite: Some(&uncached),
        ..TestApp::new(app, &crate::built_carrier())
    }
    .run(&tests[0], mode, |_, _| Ok(()))
    .unwrap_err();
    assert_eq!(at.line, 4);
    assert!(error.contains("missing items.ts"), "{error}");

    std::fs::write(app.join("items.ts"), items).unwrap();
    let out = crate::cli::test_with_builder(&request(app, "app.test.contract"), build);
    assert_eq!(out.text, "1 tests, 0 failed", "{:?}", out.findings);
}

#[test]
fn seeded_launch_time_survives_reload_and_resolves_each_tests_zone_at_its_instant() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"type Clock = { epochAtZero: number, utcOffset: number, timeZone: string }
component App:
  resource wall = exactTime() as shape Clock
  view:
    column:
      text `${wall.epochAtZero} ${wall.utcOffset} ${wall.timeZone}` testId="clock"
      text `${utcOffsetAt(1772944200000, wall.timeZone) ?? 0} ${utcOffsetAt(1772955000000, wall.timeZone) ?? 0}` testId="history"
      text formatDate(1772944200000, utcOffsetAt(1772944200000, wall.timeZone) ?? 0, "iso") testId="day"

test "winter":
  epoch "2026-12-06T15:00:00Z"
  time-zone "America/St_Johns"
  expect text "clock" == "1796569200000 -210 America/St_Johns"
  reload
  expect text "clock" == "1796569200000 -210 America/St_Johns"
  clock +30000
  reload
  expect text "clock" == "1796569230000 -210 America/St_Johns"
  clock +2.5
  reload
  expect text "clock" == "1796569230002.5 -210 America/St_Johns"
test "cross the spring transition":
  epoch "2026-03-08T06:59:59Z"
  time-zone "America/New_York"
  expect text "clock" == "1772953199000 -300 America/New_York"
  expect text "history" == "-300 -240"
  expect text "day" == "2026-03-07"
  clock +1000
  reload
  expect text "clock" == "1772953200000 -240 America/New_York"
  expect text "history" == "-300 -240"
  expect text "day" == "2026-03-07"
test "summer":
  time-zone "America/St_Johns"
  epoch 1782864000000
  expect text "clock" == "1782864000000 -150 America/St_Johns"
test "default zone":
  epoch "2026-07-01"
  expect text "clock" == "1782864000000 0 UTC"
test "default instant":
  time-zone "Asia/Kolkata"
  expect text "clock" == "0 330 Asia/Kolkata"
test "unconfigured":
  expect text "clock" == "0 0 UTC"
  clock +10
  reload
  expect text "clock" == "10 0 UTC"
"#,
    )
    .unwrap();
    let out = exact_test(&dir.0, "app.contract");
    assert_eq!(out.text, "6 tests, 0 failed", "{:?}", out.findings);
}

#[test]
fn seeded_collection_launch_checks_the_clock_and_refuses_stored_settings() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.json"),
        r#"{"app":{"id":"dev.exact.clock","name":"Clock"}}"#,
    )
    .unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"type Note = { id: string }
collection notes: Note key id origin:
  order (id)
type Clock = { epochAtZero: number, utcOffset: number, timeZone: string }
type Media = { prefersReducedMotion: bool }
component App:
  state draft = "" persist
  resource media = exactViewport() as shape Media
  resource wall = exactTime() as shape Clock
  view:
    column:
      text `${wall.epochAtZero} ${wall.utcOffset} ${wall.timeZone}` testId="clock"
      text (media.prefersReducedMotion ? "Still" : "Moving") testId="motion"
      list virtualized=true height=200 estimated-item-height=40:
        for note in notes:
          text note.id
"#,
    )
    .unwrap();
    std::fs::write(
        dir.0.join("app.test.contract"),
        r#"test "unknown zone":
  time-zone "Invalid/City"
test "invalid date":
  epoch "2026-02-30"
test "fixed offset":
  epoch "1970-01-01T01:00:01+01:00"
  time-zone "Asia/Tokyo"
  prefer prefers-reduced-motion reduce
  expect text "motion" == "Still"
  prefer prefers-reduced-motion no-preference
  expect text "motion" == "Moving"
  expect text "clock" == "1000 540 Asia/Tokyo"
  clock +30000
  reload
  expect text "clock" == "31000 540 Asia/Tokyo"
test "collection setting":
  stored draft "old note"
"#,
    )
    .unwrap();
    let out = exact_test(&dir.0, "app.test.contract");
    assert_eq!(out.text, "4 tests, 3 failed", "{:?}", out.findings);
    let rows = failures(&out);
    assert!(rows[0].1[0].contains("unknown time zone"));
    assert!(rows[1].1[0].contains("invalid test epoch"));
    assert!(rows[2].1.is_empty());
    let error = &rows[3].1[0];
    assert!(
        error.contains("stored") && error.contains("collection"),
        "{error}"
    );
}

#[test]
fn seeded_preferences_reach_the_first_view_and_follow_the_test_through_reload() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"type Media = { prefersReducedMotion: bool, prefersColorScheme: string, width: number, keyboardHeight: number }
type Page = { visibilityState: string, hasFocus: bool, persisted: bool, restores: number }
component App:
  resource media = exactViewport() as shape Media
  resource page = exactPage() as shape Page
  view:
    column:
      text `${media.prefersReducedMotion} ${media.prefersColorScheme} ${media.width} ${media.keyboardHeight}` testId="media"
      text `${page.visibilityState} ${page.hasFocus} ${page.persisted} ${page.restores}` testId="page"
      view width="1rem" testId="unit"
      AtLaunch(reduced=media.prefersReducedMotion)
component AtLaunch(reduced: bool):
  state initial = reduced
  view:
    text (initial ? "Still" : "Moving") testId="launch"
"#,
    )
    .unwrap();
    std::fs::write(
        dir.0.join("app.test.contract"),
        r#"prefer prefers-color-scheme dark

test "motion and text size":
  prefer prefers-reduced-motion reduce
  prefer root-font-size "53px"
  size 320x500
  expect text "launch" == "Still"
  expect text "media" == "true dark 320 0"
  expect layout "unit" width == 53
  reload
  expect text "media" == "true dark 320 0"
  resize 480x600
  expect layout "unit" width == 53
  keyboard height 110
  prefer prefers-reduced-motion no-preference
  prefer root-font-size "24"
  expect text "launch" == "Still"
  expect text "media" == "false dark 480 110"
  expect layout "unit" width == 24
  reload
  expect text "launch" == "Moving"
  expect text "media" == "false dark 480 0"
  expect layout "unit" width == 24

test "hidden at launch":
  prefer visibility-state hidden
  prefer prefers-color-scheme light
  expect text "media" == "false light 390 0"
  expect layout "unit" width == 17
  expect text "page" == "hidden false false 0"
  prefer visibility-state visible
  expect text "page" == "visible true false 0"
  prefer visibility-state hidden
  reload
  expect text "page" == "hidden false false 0"

test "fresh page":
  expect text "page" == "visible true false 0"
test "invalid value":
  prefer prefers-reduced-motion sometimes
test "invalid unit":
  prefer root-font-size "12pxpx"
test "invalid font":
  prefer root-font-size "NaN"
test "unknown name":
  expect layout "unit" width == 17
  prefer unknown banana
"#,
    )
    .unwrap();
    let out = exact_test(&dir.0, "app.test.contract");
    assert_eq!(out.text, "7 tests, 4 failed", "{:?}", out.findings);
    let rows = failures(&out);
    for (row, word) in rows[3..]
        .iter()
        .zip(["sometimes", "12pxpx", "NaN", "unknown"])
    {
        assert!(row.1[0].contains(word), "{row:?}");
    }
    let launch = &out.findings[0];
    assert_eq!(launch.lost.as_deref(), Some("Nothing ran."));
    assert!(launch.actual.is_none());
    assert_eq!(out.findings[3].lost.as_deref(), Some("The test failed."));
}

fn notes_app() -> Dir {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.json"),
        r#"{"app":{"id":"dev.exact.notes","name":"Notes"}}"#,
    )
    .unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"type Note = { id: string, title: string }
collection notes: Note key id origin:
  order (id)
component Notes:
  action add:
    write added = notes.add(Note(title="Saved"))
  derive ready = current(notes) && !pending(added)
  view:
    column:
      text "Notes" user-select="text" testId="heading"
      button "Add" press=add testId="add"
      list virtualized=true height=200 estimated-item-height=40:
        for n in notes:
          text n.title testId=n.title
"#,
    )
    .unwrap();
    dir
}

#[test]
fn collection_tests_mount_selectable_text() {
    let dir = notes_app();
    std::fs::write(
        dir.0.join("app.test.contract"),
        r#"test "read the heading":
  expect text "heading" == "Notes"
"#,
    )
    .unwrap();
    let outcome = exact_test(&dir.0, "app.test.contract");
    assert_eq!(outcome.text, "1 tests, 0 failed", "{:?}", outcome.findings);
}

#[test]
fn collection_cases_and_reloads_share_the_compilation() {
    let dir = notes_app();
    let tests = contract::tests(
        r#"test "a reload keeps the note":
  clock until state ready == true within 10000
  tap "add"
  clock until state ready == true within 10000
  expect text "Saved" == "Saved"
  reload
  clock until state ready == true within 10000
  expect text "Saved" == "Saved"
test "a new case starts empty":
  clock until state ready == true within 10000
  expect tree missing "Saved"
"#,
    )
    .unwrap();
    let plan = crate::startup::suite_source(&dir.0, CompileMode::Authored).unwrap();
    std::fs::write(dir.0.join("app.contract"), "invalid").unwrap();
    let suite = SuitePlan::new(plan, true, None);
    let carrier = crate::built_carrier();
    let app = TestApp {
        suite: Some(&suite),
        ..TestApp::new(&dir.0, &carrier)
    };
    for test in tests {
        let (run, _) = app.authored(&test).unwrap();
        assert!(
            run.failures.is_empty() && run.assertions.is_empty() && run.unknown.is_none(),
            "{run:?}"
        );
    }
}

#[test]
fn seeded_secret_signs_the_first_request_and_stays_out_of_reports() {
    let dir = Dir::fresh().unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/notes/release");
    for name in ["app.contract", "app.json"] {
        std::fs::copy(fixture.join(name), dir.0.join(name)).unwrap();
    }
    let seed = r#"stored secret "auth.access_token" "fixture-canary""#;
    let suite = format!(
        r#"test "signed in":
  {seed}
  answer fetch "http://127.0.0.1:8787/api/me" with 200 {{"subject":"fixture"}}
  open "/"
  expect tree has "sign-out"
  expect fetch "http://127.0.0.1:8787/api/me" has header "Authorization"
  expect request GET "http://127.0.0.1:8787/api/me"
  reload
  expect fetch "http://127.0.0.1:8787/api/me" times == 2
  tap "sign-out"
  expect stored secret "auth.access_token" none
  reload
  expect tree has "sign-in"
test "fresh":
  expect tree has "sign-in"
  expect no requests
"#
    );
    let run = |source: &str| {
        std::fs::write(dir.0.join("app.test.contract"), source).unwrap();
        let out = exact_test(&dir.0, "app.test.contract");
        let report = format!("{} {} {:?}", out.text, out.result, out.findings);
        assert!(!report.contains("fixture-canary"));
        report
    };
    let report = run(&suite);
    assert!(report.contains("2 tests, 0 failed"), "{report}");
    let missing = run(&suite.replace(seed, ""));
    assert!(missing.contains("no HTTP requests"), "{missing}");
    let wrong = run(&suite
        .replace("request GET", "request POST")
        .replace("tap \"sign-out\"", ""));
    assert!(
        wrong.contains("Authorization") && wrong.contains("<secret auth.access_token>"),
        "{wrong}"
    );
    assert!(wrong.contains("still stored"), "{wrong}");
    let undeclared = run(&suite.replace("auth.access_token", "missing.token"));
    assert!(
        undeclared.contains("missing.token") && undeclared.contains("secret.keep"),
        "{undeclared}"
    );
    let cases = contract::tests(&suite).unwrap();
    let json = contract::tests_json(&cases);
    assert!(!format!("{cases:?}{json}").contains("fixture-canary"));
    let json: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(json[0]["steps"][0]["name"], "auth.access_token");
}

#[test]
fn seeded_secret_grants_fill_headers_without_an_account() {
    let dir = Dir::fresh().unwrap();
    let write = |path, text| std::fs::write(dir.0.join(path), text).unwrap();
    write(
        "app.ts",
        r#"export const grants = "secret.keep app.session";"#,
    );
    write(
        "app.contract",
        r#"type Item = { title: string }
source load(id: number) -> Item:
  url "https://fixture.example/item"
  header "Authorization" "Bearer {secret:app.session}"
component App:
  state id = 0
  resource item = load(id) as shape Item else empty(title="Loading")
  action next:
    id = id + 1
  view:
    column:
      text (failed(item) ? "Sign in" : item.title) testId="status"
      button "Next" press=next testId="next"
"#,
    );
    write(
        "app.test.contract",
        r#"open "/"
test "signed":
  stored secret "app.session" "fixture-canary"
  answer fetch "https://fixture.example/" with 200 {"title":"Soup"}
  expect request GET "https://fixture.example/item"
  expect text "status" == "Soup"
test "absent":
  expect no requests
  expect text "status" == "Sign in"
  expect no failures
test "absent in a burst":
  burst
    tap "next"
    tap "next"
  expect text "status" == "Sign in"
  expect no failures
test "invalid header":
  stored secret "app.session" "fixture-canary\n"
  expect no requests
  expect text "status" == "Sign in"
"#,
    );
    let out = exact_test(&dir.0, "app.test.contract");
    assert_eq!(out.text, "4 tests, 0 failed", "{:?}", out.findings);
    assert!(!out.result.to_string().contains("fixture-canary"));
}

#[test]
fn the_initial_test_window_is_main() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"type Page = { name: string }
component App:
  resource page = exactPage() as shape Page
  view:
    text page.name testId="name"
test "first window":
  expect text "name" == "main"
"#,
    )
    .unwrap();
    let out = exact_test(&dir.0, "app.contract");
    assert_eq!(out.text, "1 tests, 0 failed", "{:?}", out.findings);
}

#[test]
fn the_test_locale_reaches_initializers_and_survives_reload() {
    let dir = Dir::fresh().unwrap();
    let write = |path: &str, body: &str| std::fs::write(dir.0.join(path), body).unwrap();
    std::fs::create_dir(dir.0.join("strings")).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"org.example.locale","name":"Locale"},"strings":{"base":"en"}}"#,
    );
    write("strings/en.json", r#"{"title":"Total"}"#);
    write("strings/fr.json", r#"{"title":"Total"}"#);
    write(
        "app.contract",
        r#"type Place = { locale: string, resolvedLocale: string }
component App:
  resource place = exactTime() as shape Place
  state n = formatNumber(1.5, "decimal")
  view:
    column:
      text n testId="number"
      text `${place.locale} ${place.resolvedLocale}` testId="place"
"#,
    );
    write(
        "app.test.contract",
        r#"test "French":
  locale "fr"
  expect text "number" == "1,5"
  reload
  expect text "number" == "1,5"
test "regional locale":
  locale "fr-CA"
  expect text "number" == "1,5"
  expect text "place" == "fr-CA fr"
test "locale without a table":
  locale "de"
  expect text "number" == "1.5"
  expect text "place" == "de en"
test "default":
  expect text "number" == "1.5"
"#,
    );
    let out = exact_test(&dir.0, "app.test.contract");
    assert_eq!(out.text, "4 tests, 0 failed", "{:?}", out.findings);
    for tag in ["f", "fr_FR", "fr--CA", "not a tag"] {
        write(
            "app.test.contract",
            &format!(
                "test \"invalid\":\n  locale \"{tag}\"\n  expect text \"number\" == \"1.5\"\n"
            ),
        );
        let out = exact_test(&dir.0, "app.test.contract");
        let expected = format!("invalid locale {tag:?}");
        assert!(
            out.findings.iter().any(|f| f.message.contains(&expected)),
            "{tag:?}: {:?}",
            out.findings
        );
    }
}
