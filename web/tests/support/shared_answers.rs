use super::*;

const DIARY: &str = r#"type Day = { title: string }
source loadDay(account: string, date: number) -> Day:
  url "https://diary.example/{account}/{date}"
component App:
  state account = "a"
  state date = 2
  resource selected = loadDay(account, date) as shape Day
  resource near = loadDay(account, d) for d in [date - 1, date + 1] key=`${account}:${d}` as shape Day
  action forward:
    date = date + 1
  action back:
    date = date - 1
  action jump:
    date = date + 10
  action switch:
    account = "b"
  action again:
    refresh selected
  view:
    column:
      text `${current(selected) ? selected.title : "Loading"} ${pending(selected)}` testId="day"
      text `${near.map(d => d.title).join(",")} ${pending(near)}` testId="near"
      button "Forward" press=forward testId="forward"
      button "Back" press=back testId="back"
      button "Jump" press=jump testId="jump"
      button "Switch" press=switch testId="switch"
      button "Again" press=again testId="again"
"#;

/// The same screen without a list, so a routed or paged app compares requests instead of keys.
fn scalars() -> String {
    DIARY
        .replace(
            "resource near = loadDay(account, d) for d in [date - 1, date + 1] key=`${account}:${d}`",
            "resource near = loadDay(account, date + 1)",
        )
        .replace("near.map(d => d.title).join(\",\")", "near.title")
}

fn press(id: &str) -> Value {
    json!({"press": id})
}

fn reply(request: usize, title: &str) -> Value {
    json!({"reply": request, "body": {"title": title}})
}

/// The frames of the engine, after the page of each build has shown the same ones.
fn frames(source: &str, steps: &[Value]) -> Vec<Value> {
    let (steps, ids) = (json!(steps), ["day", "near"]);
    let result = journey(source, &steps, &ids);
    for development in [false, true] {
        let html = mounted_html(source, MOUNTED_APP, development);
        assert!(html.contains("$shareAnswers"));
        let page = json!({"html": html, "steps": steps, "ids": ids});
        assert_eq!(
            hostless(&page).unwrap(),
            result,
            "development={development}"
        );
    }
    result["frames"].as_array().unwrap().clone()
}

fn settled() -> Vec<Value> {
    vec![reply(0, "Tue"), reply(1, "Mon"), reply(2, "Wed")]
}

#[test]
fn a_neighbour_and_the_selected_day_trade_answers_on_the_page() {
    let mut steps = settled();
    steps.extend(["forward", "back", "forward"].map(press));
    let shown = frames(DIARY, &steps);
    assert_eq!(shown[3]["day"], "Tue false");
    assert_eq!(shown[4], json!({"day": "Wed true", "near": "Tue, true"}));
    assert_eq!(shown[5], json!({"day": "Tue true", "near": ",Wed true"}));
    assert_eq!(shown[6]["day"], "Wed true");
}

#[test]
fn a_new_reply_replaces_a_taken_answer_on_the_page() {
    let mut steps = settled();
    steps.extend([press("forward"), reply(3, "Wednesday")]);
    let shown = frames(DIARY, &steps);
    assert_eq!(shown[4]["day"], "Wed true");
    assert_eq!(shown[5]["day"], "Wednesday false");
    steps.extend([press("again"), press("back")]);
    let shown = frames(DIARY, &steps);
    assert_eq!(shown[6]["day"], "Wednesday true");
    assert_eq!(shown[7]["near"], ",Wednesday true");
}

#[test]
fn a_page_shows_nothing_of_another_account_or_a_failed_day() {
    let mut steps = settled();
    steps.push(press("switch"));
    let shown = frames(DIARY, &steps);
    assert_eq!(shown[4]["day"], "Loading true");
    assert!(!shown[4]["near"].as_str().unwrap().contains("Mon"));

    let failed = json!({"reply": 2, "status": 500, "body": ""});
    let steps = [reply(0, "Tue"), reply(1, "Mon"), failed, press("forward")];
    assert_eq!(frames(DIARY, &steps)[4]["day"], "Loading true");
    let steps = [reply(0, "Tue"), reply(1, "Mon"), press("forward")];
    assert_eq!(frames(DIARY, &steps)[3]["day"], "Loading true");
    // The taken answer stays when its own request fails, as after a failed refresh.
    let mut steps = settled();
    steps.extend([
        press("forward"),
        json!({"reply": 3, "status": 500, "body": ""}),
    ]);
    assert_eq!(frames(DIARY, &steps)[5]["day"], "Wed false");
    let mut steps = settled();
    steps.push(press("jump"));
    assert_eq!(frames(DIARY, &steps)[4]["day"], "Loading true");
}

#[test]
fn two_single_reads_trade_answers_on_the_page() {
    let steps = [
        reply(0, "Tue"),
        reply(1, "Wed"),
        press("forward"),
        press("back"),
    ];
    let shown = frames(&scalars(), &steps);
    assert_eq!(shown[3]["day"], "Wed true");
    assert_eq!(shown[4], json!({"day": "Loading true", "near": "Wed true"}));
}

#[test]
fn returning_to_an_answer_reopens_its_dependent_read_before_a_refresh_lands() {
    let source = r#"source load(id: string) -> string:
  url "https://diary.example/{id}"
component App:
  state id = "a"
  resource entry = load(id)
  resource detail = load(entry) when current(entry)
  action switch:
    id = id == "a" ? "b" : "a"
  view:
    column:
      text `${current(entry)}` testId="day"
      text `${pending(detail)}` testId="near"
      button "Switch" press=switch testId="switch"
"#;
    let steps = [
        json!({"reply": 0, "body": "note"}),
        press("switch"),
        press("switch"),
    ];
    let shown = frames(source, &steps);
    assert_eq!(shown[2], json!({"day": "false", "near": "false"}));
    assert_eq!(shown[3], json!({"day": "true", "near": "true"}));
}

#[test]
fn a_gate_that_opens_takes_the_answer_of_an_equal_read() {
    let source = r#"source load(n: number) -> string:
  url "https://diary.example/{n}"
component App:
  state open = false
  state on = true
  resource first = load(1) when on as shape string
  resource second = load(1) when open as shape string
  action show:
    open = true
  action hide:
    on = false
  view:
    column:
      text `${first} ${pending(first)}` testId="day"
      text `${second} ${pending(second)}` testId="near"
      button "Show" press=show testId="show"
      button "Hide" press=hide testId="hide"
"#;
    let answer = json!({"reply": 0, "body": "Mon"});
    let shown = frames(source, &[answer.clone(), press("show")]);
    assert_eq!(shown[2]["near"], "Mon true");
    // A closed gate drops the answer, so nothing is left to take.
    let shown = frames(source, &[answer, press("hide"), press("show")]);
    assert_eq!(shown[3], json!({"day": " false", "near": " true"}));
}

#[test]
fn a_read_that_is_asked_again_takes_the_answer_of_an_equal_read() {
    let source = r#"source load(n: number) -> string:
  url "https://diary.example/{n}"
component App:
  state base = 1
  resource first = load(base) as shape string
  resource second = load(1) as shape string
  action again:
    refresh second
  view:
    column:
      text `${first} ${pending(first)}` testId="day"
      text `${current(second) ? second : "Loading"} ${pending(second)}` testId="near"
      button "Again" press=again testId="again"
"#;
    let answer = json!({"reply": 0, "body": "Mon"});
    let failed = json!({"reply": 1, "status": 500, "body": ""});
    let shown = frames(source, &[answer.clone(), press("again")]);
    assert_eq!(shown[1]["near"], "Loading true");
    assert_eq!(shown[2]["near"], "Mon true");
    let shown = frames(source, &[answer, failed, press("again")]);
    assert_eq!(shown[2]["near"], "Loading false");
    assert_eq!(shown[3]["near"], "Mon true");
}

#[test]
fn a_page_without_two_reads_of_one_function_carries_no_lookup() {
    let source = DIARY
        .replace("component App:", "source other(account: string, date: number) -> Day:\n  url \"https://diary.example/{account}/{date}\"\ncomponent App:")
        .replace("selected = loadDay", "selected = other");
    for development in [false, true] {
        let html = mounted_html(&source, MOUNTED_APP, development);
        for name in ["$shareAnswers", "$held", "$answerKey"] {
            assert!(!html.contains(name), "{name}");
        }
    }
}

#[test]
fn seeded_a_page_that_skips_the_lookup_shows_the_placeholder() {
    let mut steps = settled();
    steps.push(press("forward"));
    let html = mounted_html(DIARY, MOUNTED_APP, false);
    let seeded = html.replacen("$shareAnswers();", "", 1);
    assert_ne!(seeded, html);
    let page = json!({"html": seeded, "steps": steps, "ids": ["day"]});
    assert_eq!(hostless(&page).unwrap()["frames"][4]["day"], "Loading true");
}

#[test]
fn a_read_with_fixed_arguments_takes_no_answer_to_other_ones() {
    // The header makes the page carry whole requests, so a state argument needs no request key.
    let source = r#"source load(n: number) -> string:
  url "https://diary.example/{n}"
  header "X-Client" "page"
component App:
  state base = 2
  state open = false
  resource first = load(1) as shape string
  resource second = load(base) when open as shape string
  action show:
    open = true
  view:
    column:
      text `${current(first) ? first : "Loading"} ${pending(first)}` testId="day"
      text `${current(second) ? second : "Loading"} ${pending(second)}` testId="near"
      button "Show" press=show testId="show"
"#;
    let answer = json!({"reply": 0, "body": "Mon"});
    let shown = frames(source, &[press("show"), answer.clone()]);
    assert_eq!(
        shown[0],
        json!({"day": "Loading true", "near": "Loading false"})
    );
    assert_eq!(shown[1]["near"], "Loading true");
    let shown = frames(source, &[answer, press("show")]);
    assert_eq!(
        shown[2],
        json!({"day": "Mon false", "near": "Loading true"})
    );
}

#[test]
fn a_page_shows_nothing_of_another_login() {
    let account = "type Account = { state: string, subject: string, error: string }
component App:
  resource who = exactAccount() as shape Account
  action check:
    refresh who
";
    let labels = r#"    column:
      text who.subject testId="who"
      button "Check" press=check testId="check"
"#;
    let source = DIARY
        .replace("component App:\n", account)
        .replace("    column:\n", labels);
    let session = |request: usize, subject: &str| {
        json!({
            "reply": request,
            "headers": {"Exact-Login": subject.repeat(22), "Cache-Control": "no-store"},
            "body": {"state": "signed-in", "subject": subject, "error": ""},
        })
    };
    let before = [
        session(0, "a"),
        reply(1, "Tue"),
        reply(2, "Mon"),
        reply(3, "Wed"),
    ];
    // The date returns to its first value with the new login, whether or not it has moved.
    let stayed = [press("check"), session(4, "b"), reply(5, "Mine")];
    let moved = [
        press("forward"),
        press("check"),
        session(7, "b"),
        reply(8, "Mine"),
    ];
    for development in [false, true] {
        let html = mounted_html(
            &source,
            include_str!("../auth-cookie/app.json"),
            development,
        );
        for after in [&stayed[..], &moved] {
            let steps = [&before, after].concat();
            let page = json!({"html": html, "steps": steps, "ids": ["who", "day", "near"]});
            let seen = hostless(&page).unwrap();
            let [.., switched, answered] = &seen["frames"].as_array().unwrap()[..] else {
                panic!("{seen}");
            };
            let blank = json!({"who": "b", "day": "Loading true", "near": ", true"});
            assert_eq!(*switched, blank);
            assert_eq!(answered["day"], "Mine false");
        }
    }
}

#[test]
fn a_refused_turn_repaints_without_a_lookup() {
    let source = DIARY
        .replace(
            "component App:\n",
            "type Window = { width: number }\ncomponent App:\n  resource viewport = exactViewport() as shape Window\n",
        )
        .replace("    column:\n", "    column:\n      text viewport.width\n");
    // A field that a route change blurs repaints inside a call, where a statement cannot stand.
    let field = "      input value=account aria-label=\"Account\" blur=forward testId=\"field\"\n";
    let routed = format!("routes nav:\n  home \"/\"\n  other \"/other\"\n{source}{field}").replace(
        "current(selected) ? selected.title : \"Loading\"",
        "selected.title",
    );
    for source in [source, routed] {
        for development in [false, true] {
            let html = mounted_html(&source, MOUNTED_APP, development);
            let (_, refused) = html.split_once("putBack(saved);").unwrap();
            let (repaint, _) = refused.split_once("verdict='CommitRefused'").unwrap();
            assert!(repaint.contains("prepared=view()"));
            assert!(!repaint.contains("$shareAnswers"), "{repaint}");
        }
    }
}
