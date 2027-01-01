//! A resource whose arguments change starts from the answer another resource holds for them.
use super::*;
use exact_core_data::{Capability, TicketState};

const DIARY: &str = r#"
type Day = { title: string }
type Saved = { ok: bool }
component App:
  state account = "a"
  state date = 2
  resource near = loadDay(account, d) for d in [date - 1, date + 1] key=`${account}:${d}` as shape Day
  resource selected = loadDay(account, date) as shape Day
  mutation saved as shape Saved refreshes selected
  action forward:
    date = date + 1
  action back:
    date = date - 1
  action jump:
    date = date + 10
  action switch:
    account = "b"
  action save:
    send saved = saveDay(date)
  view:
    column:
      text `${current(selected) ? selected.title : "Loading"} ${pending(selected)}` testId="day"
      text `${near.map(d => d.title).join(",")} ${pending(near)} ${current(near)}` testId="near"
      button "Forward" press=forward testId="forward"
      button "Back" press=back testId="back"
      button "Jump" press=jump testId="jump"
      button "Switch" press=switch testId="switch"
      button "Save" press=save testId="save"
"#;

struct Diary {
    session: Session,
    asked: BTreeMap<String, Capability>,
}

impl Diary {
    fn new(source: &str) -> Self {
        let plan = contract::compile(source).unwrap();
        assert!(plan.shares_answers());
        let links = crate::Links {
            data: crate::DYNAMIC
                .data
                .map(|data| &*Box::leak(Box::new(data.with_public_account()))),
            ..crate::DYNAMIC
        };
        let size = Constraints::new(20480, 40960);
        let mut session = boot_selected(&plan, 7, size, "/", 0., links).unwrap();
        let first = session.take_revision().unwrap();
        session.acknowledge(first.epoch).unwrap();
        let mut diary = Self {
            session,
            asked: BTreeMap::new(),
        };
        diary.calls();
        diary
    }

    /// The requests of the last turn, each named by its resource and arguments.
    fn calls(&mut self) -> Vec<String> {
        let calls = self.session.take_calls().into_iter().map(|issued| {
            let Ok(Value::List(args)) = Value::from_bytes(&issued.call.args) else {
                panic!("arguments are a list");
            };
            let args = args.iter().map(|v| match v {
                Value::Number(n) => n.to_string(),
                v => v.as_str().unwrap().to_owned(),
            });
            let args = args.collect::<Vec<_>>().join(" ");
            (format!("{} {args}", issued.call.target), issued.capability)
        });
        let calls = calls.collect::<Vec<_>>();
        let names = calls.iter().map(|(name, _)| name.clone()).collect();
        self.asked.extend(calls);
        names
    }

    fn press(&mut self, id: &str) -> Vec<String> {
        let target = self.session.target(id).unwrap();
        self.session
            .dispatch(target, EventKind::Press, None)
            .unwrap();
        self.calls()
    }

    fn reply(&mut self, name: &str, title: &str) {
        let day = Value::Record([Value::str(title)].into());
        let cap = self.asked[name];
        self.session.settle_work(cap, Some(day)).unwrap();
        self.calls();
    }

    fn fail(&mut self, name: &str) {
        let cap = self.asked[name];
        self.session.settle_work(cap, None).unwrap();
    }

    fn text(&self, id: &str) -> String {
        let id = self.session.target(id).unwrap();
        let row = self.session.reader().get(id).unwrap();
        row.text.try_string().unwrap()
    }

    fn shows(&self, day: &str, near: &str) {
        assert_eq!([self.text("day"), self.text("near")], [day, near]);
    }
}

fn settled(source: &str) -> Diary {
    let mut diary = Diary::new(source);
    diary.reply("near a 1", "Mon");
    diary.reply("near a 3", "Wed");
    diary.reply("selected a 2", "Tue");
    diary.shows("Tue false", "Mon,Wed false true");
    diary
}

#[test]
fn a_neighbour_and_the_selected_day_trade_answers() {
    let mut diary = settled(DIARY);
    let calls = diary.press("forward");
    assert_eq!(calls, ["selected a 3", "near a 2", "near a 4"]);
    diary.shows("Wed true", "Tue, true false");
    // The answers move on while their requests still wait.
    diary.press("back");
    diary.shows("Tue true", ",Wed true false");
    diary.press("forward");
    diary.shows("Wed true", "Tue, true false");
    diary.reply("selected a 3", "Wednesday");
    diary.reply("near a 2", "Tuesday");
    diary.shows("Wednesday false", "Tuesday, true false");
    // A failed request leaves the taken answer on the screen.
    diary.press("back");
    diary.shows("Tuesday true", ",Wednesday true false");
    diary.fail("selected a 2");
    diary.shows("Tuesday false", ",Wednesday true false");
}

#[test]
fn a_pending_or_failed_answer_is_not_taken() {
    let mut diary = Diary::new(DIARY);
    diary.press("forward");
    diary.shows("Loading true", ", true false");

    let mut diary = settled(DIARY);
    diary.press("jump");
    diary.shows("Loading true", ", true false");
    diary.reply("near a 13", "Sat");
    diary.fail("near a 11");
    diary.press("back");
    diary.shows("Loading true", ", true false");
}

#[test]
fn another_account_shows_nothing_of_the_first() {
    let mut diary = settled(DIARY);
    let calls = diary.press("switch");
    assert_eq!(calls, ["selected b 2", "near b 1", "near b 3"]);
    diary.shows("Loading true", ", true false");
}

#[test]
fn a_write_asks_again_while_a_taken_answer_shows() {
    let mut diary = settled(DIARY);
    diary.press("forward");
    let first = diary.asked["selected a 3"];
    assert_eq!(diary.press("save"), ["saved 3"]);
    let saved = Value::Record([Value::Bool(true)].into());
    let cap = diary.asked["saved 3"];
    diary.session.settle_work(cap, Some(saved)).unwrap();
    assert_eq!(diary.calls(), ["selected a 3"]);
    let state = diary.session.work_state(first);
    assert!(matches!(state, TicketState::Cancelled));
    diary.shows("Wed true", "Tue, true false");
    diary.reply("selected a 3", "Saved");
    assert_eq!(diary.text("day"), "Saved false");
}

/// The function reads its account from the host, so equal arguments do not name it.
fn with_login(gate: &str) -> String {
    let actions = r#"  action again:
    refresh login
  action gate:
    open = !open
  view:
    column:
      button "Again" press=again testId="again"
      button "Gate" press=gate testId="gate"
"#;
    let account = format!(
        "type Account = {{ state: string }}\ncomponent App:\n  state open = true\n  resource login = exactAccount(){gate} as shape Account\n"
    );
    DIARY
        .replace("loadDay(account, ", "loadDay(")
        .replace("  view:\n    column:\n", actions)
        .replace("component App:\n", &account)
}

fn answer_days(diary: &mut Diary) {
    for (name, title) in [("near 1", "Mon"), ("near 3", "Wed"), ("selected 2", "Tue")] {
        diary.reply(name, title);
    }
}

#[test]
fn a_new_login_takes_no_answer_from_the_last_one() {
    let mut diary = Diary::new(&with_login(""));
    // The first answer names the login of the requests already on their way.
    diary.reply("login ", "signed-in");
    answer_days(&mut diary);
    diary.press("forward");
    diary.shows("Wed true", "Tue, true false");
    diary.reply("selected 3", "Wed");
    assert_eq!(diary.press("again"), ["login "]);
    diary.reply("login ", "signed-in");
    diary.press("back");
    assert_eq!(diary.text("day"), "Loading true");
}

#[test]
fn a_login_after_a_closed_gate_takes_no_earlier_answer() {
    let mut diary = Diary::new(&with_login(" when open"));
    diary.reply("login ", "signed-in");
    answer_days(&mut diary);
    assert!(diary.press("gate").is_empty());
    assert_eq!(diary.press("gate"), ["login "]);
    diary.reply("login ", "signed-in");
    diary.press("forward");
    assert_eq!(diary.text("day"), "Loading true");
}

#[test]
fn a_login_after_a_failed_one_takes_no_earlier_answer() {
    let mut diary = Diary::new(&with_login(""));
    diary.fail("login ");
    answer_days(&mut diary);
    assert_eq!(diary.press("again"), ["login "]);
    diary.reply("login ", "signed-in");
    diary.press("forward");
    assert_eq!(diary.text("day"), "Loading true");
}

#[test]
fn a_reset_of_the_router_ends_the_trade_of_answers() {
    for guard in ["", "\n    when date > 0 else redirect home"] {
        let routes = format!("routes nav:\n  home \"/\"\n  login \"/login\"{guard}\n");
        let actions = r#"  action leave:
    nav = reset(nav, "/login")
  action moveOut:
    date = date + 1
    nav = reset(nav, "/login")
  view:
    column:
      button "Leave" press=leave testId="leave"
      button "Move out" press=moveOut testId="moveOut"
"#;
        let source = routes + &DIARY.replace("  view:\n    column:\n", actions);
        let mut diary = settled(&source);
        diary.press("moveOut");
        assert_eq!(diary.text("day"), "Loading true");

        let mut diary = settled(&source);
        diary.press("leave");
        diary.press("forward");
        assert_eq!(diary.text("day"), "Loading true");
        // Answers to requests after the reset trade again.
        diary.reply("near a 4", "Thu");
        diary.press("forward");
        assert_eq!(diary.text("day"), "Thu true");
    }
}

#[test]
fn only_resources_of_one_component_that_call_one_function_share() {
    let shares = |resources: &str| {
        contract::compile(&format!(
            "component App:\n  state n = 1\n{resources}  view:\n    text \"x\"\n"
        ))
        .unwrap()
        .shares_answers()
    };
    let one = "  resource one = load(n) as shape number\n";
    for (other, expected) in [
        ("  resource two = load(n + 1) as shape number\n", true),
        (
            "  resource two = load(d) for d in [n] as shape number\n",
            true,
        ),
        ("  resource two = read(n) as shape number\n", false),
        ("", false),
    ] {
        assert_eq!(shares(&format!("{one}{other}")), expected, "{other}");
    }
    assert!(!shares(
        "  resource one = load() as shape number\n  resource two = load() as shape number\n"
    ));
    // Different fixed arguments never ask one question. Equal ones do when a gate opens.
    for (first, expected) in [(2, false), (1, true)] {
        let first = format!("  resource one = load({first}) as shape number\n");
        let gated = "  resource two = load(1) when n > 1 as shape number\n";
        assert_eq!(shares(&format!("{first}{gated}")), expected);
    }
    let child = |own: &str| {
        let source = format!(
            "component App:\n  resource one = load(1) as shape number\n  view:\n    column:\n      text one.toString()\n      Child()\n      Child()\ncomponent Child:\n  resource two = load(2) as shape number\n{own}  view:\n    text two.toString()\n"
        );
        contract::compile(&source).unwrap().shares_answers()
    };
    assert!(!child(""));
    assert!(child(
        "  state n = 3\n  resource three = load(n) as shape number\n"
    ));
}

#[test]
fn account_links_choose_when_a_seal_changes() {
    let plan = contract::compile(
        r#"type Account = { state: string }
component App:
  resource login = exactAccount() as shape Account
  view:
    text login.state
"#,
    )
    .unwrap();
    let open = |data| {
        let links = crate::Links {
            data: Some(data),
            ..crate::DYNAMIC
        };
        boot_selected(&plan, 7, Constraints::new(20480, 40960), "/", 0., links)
    };
    assert!(open(crate::SOURCES).is_err());
    let public = open(&const { crate::SOURCES.with_public_account() }).unwrap();
    assert!(public.account_seal().is_none());
    for (data, activity) in [
        (&const { crate::SOURCES.with_accounts() }, false),
        (
            &const { crate::SOURCES.with_public_account().with_accounts() },
            true,
        ),
    ] {
        let mut session = open(data).unwrap();
        let seal = session.account_seal().unwrap().to_owned();
        let next = session.enable_accounts().unwrap();
        assert_eq!(seal != next, activity);
        assert_eq!(session.account_seal(), Some(next.as_str()));
    }
}
