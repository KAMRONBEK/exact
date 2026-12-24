use super::*;

fn check(app: &str, test: &str, passed: usize) {
    let dir = Dir::fresh().unwrap();
    std::fs::write(dir.0.join("app.contract"), app).unwrap();
    std::fs::write(dir.0.join("app.test.contract"), test).unwrap();
    let outcome = exact_test(&dir.0, "app.test.contract");
    assert!(outcome.findings.is_empty(), "{:#?}", outcome.findings);
    assert_eq!(outcome.text, format!("{passed} tests, 0 failed"));
}

#[test]
fn hostless_type_sets_a_checkbox_and_switch() {
    check(
        r#"component App:
  state agreed = false
  state share = true
  state log = ""
  action trackInput(next: bool, event: InputEvent):
    agreed = next
    log = log + `I:${event.value}:${event.checked} `
  action trackChange(next: bool, event: InputEvent):
    log = log + `C:${event.value}:${event.checked} `
  view:
    column:
      input type="checkbox" value="yes" checked=agreed input=trackInput change=trackChange aria-label="Agree" testId="agree"
      input type="checkbox" switch bind=share aria-label="Share" testId="share"
      input type="checkbox" checked=agreed disabled=true input=trackInput aria-label="Locked" testId="locked"
"#,
        r#"test "reports the state, value and order":
  type "agree" "true"
  expect state agreed == true
  type "agree" "true"
  type "agree" "off"
  type "agree" "false"
  expect state agreed == false
  expect state log == "I:yes:true C:yes:true I:yes:false C:yes:false "

test "sets a bound switch":
  type "share" "false"
  expect state share == false
  type "share" " On "
  expect state share == true
  type "share" "0"
  expect state share == false
  type "share" "1"
  expect state share == true

test "refuses other text and a disabled control":
  type "agree" "maybe" expect refusal
  type "agree" "" expect refusal
  type "locked" "true" expect refusal
  expect state agreed == false
  expect state log == ""
"#,
        3,
    );
}

#[test]
fn hostless_radio_reports_its_own_value_as_it_becomes_checked() {
    check(
        r#"component App:
  state color = "red"
  state size = ""
  state log = ""
  action choose(value: string):
    color = value
    log = log + `I:${value} `
  action chosen(value: string, event: InputEvent):
    log = log + `C:${event.value}:${event.checked} `
  action pickSize(value: string):
    size = value
  view:
    column:
      for c in ["red", "green"] key=c:
        input type="radio" name="color" value=c checked=(color == c) input=choose change=chosen aria-label=c testId=c
      input type="radio" name="color" value="blue" checked=(color == "blue") disabled=true change=choose aria-label="Blue" testId="blue"
      input type="radio" name="size" checked=(size == "on") change=pickSize aria-label="Large" testId="large"
"#,
        r#"test "selects by text":
  type "green" "green"
  expect state color == "green"
  type "green" "green"
  expect state log == "I:green C:green:true "
  type "large" "on"
  expect state size == "on"

test "selects by tap once":
  tap "green"
  expect state color == "green"
  tap "green"
  expect state log == "I:green C:green:true "
  tap "Large"
  expect state size == "on"

test "refuses another value and a disabled radio":
  type "green" "red" expect refusal
  type "large" "large" expect refusal
  type "blue" "blue" expect refusal
  tap "blue" expect refusal
  expect state color == "red"
  expect state log == ""
"#,
        3,
    );
}

#[test]
fn hostless_range_clamps_and_snaps_before_input_and_change() {
    check(
        r#"component App:
  state volume = 20
  state level = 0
  state top = 10
  state log = ""
  action drag(next: number, event: InputEvent):
    volume = next
    log = log + `I:${event.value} `
  action commit(next: number):
    log = log + `C:${next} `
  action setLevel(next: number):
    level = next
  view:
    column:
      input type="range" value=volume min=0 max=100 step=5 input=drag change=commit aria-label="Volume" testId="volume"
      input type="range" value=level min=5 max=50 step=0.1 change=setLevel aria-label="Width" testId="width"
      input type="range" value=level change=setLevel aria-label="Default" testId="default"
      input type="range" value=level min=1 max=10 step=4 change=setLevel aria-label="Offset" testId="offset"
      input type="range" value=level min=0 max=1 step="any" change=setLevel aria-label="Any" testId="any"
      input type="range" value=volume min=-10 max=10 step="any" input=drag aria-label="Balance" testId="balance"
      input type="range" value="" input=drag aria-label="Empty" testId="empty"
      input type="range" min=10 max=0 change=setLevel aria-label="Reversed" testId="reversed"
      input type="range" value=level min=0 max=top change=setLevel aria-label="Bound" testId="bound"
      input type="range" value=level disabled=true change=setLevel aria-label="Locked" testId="locked"
"#,
        r#"test "reports the settled value in order":
  type "volume" "20"
  type "volume" "42"
  expect state volume == 40
  type "volume" "41"
  type "volume" "900"
  expect state volume == 100
  type "volume" "-3"
  expect state volume == 0
  expect state log == "I:40 C:40 I:100 C:100 I:0 C:0 "

test "an empty value shows the midpoint and zero has no sign":
  type "empty" "50"
  expect state log == ""
  type "balance" "-0"
  expect state log == "I:0 "

test "uses each range's bounds and step":
  type "default" "61.6"
  expect state level == 62
  type "offset" "3"
  expect state level == 5
  type "width" "5.049999"
  expect state level == 5
  type "width" "5.05"
  expect state level == 5.1
  type "offset" "10"
  expect state level == 9
  type "any" "0.375"
  expect state level == 0.375
  type "any" "7"
  expect state level == 1
  type "reversed" "4"
  expect state level == 10
  type "bound" "50"
  expect state level == 10

test "refuses text that is not a finite number and a disabled range":
  type "volume" "loud" expect refusal
  type "volume" "" expect refusal
  type "volume" "NaN" expect refusal
  type "volume" "inf" expect refusal
  type "locked" "5" expect refusal
  expect state volume == 20
  expect state level == 0
  expect state log == ""
"#,
        4,
    );
}

#[test]
fn hostless_select_accepts_only_an_enabled_option() {
    check(
        r#"component App:
  state city = "sf"
  state log = ""
  action choose(next: string):
    city = next
    log = log + `I:${next} `
  action chosen(next: string, event: InputEvent):
    log = log + `C:${event.value} `
  view:
    column:
      select value=city input=choose change=chosen aria-label="City" testId="city":
        option "Choose" value=""
        option "San Francisco" value="sf"
        option "New York" value="ny"
        option "Closed" value="closed" disabled=true
        option "Inert" value="inert" inert=true
        option "  New \n Delhi "
        option "A\u{a0}B"
      select value=city disabled=true change=choose aria-label="Locked" testId="locked":
        option "sf"
        option "ny"
      select input=choose change=chosen aria-label="Unbound" testId="unbound":
        option "ny"
"#,
        r#"test "reports the option's value in order":
  type "city" "sf"
  type "city" "ny"
  expect state city == "ny"
  type "city" ""
  expect state city == ""
  type "city" "New Delhi"
  expect state city == "New Delhi"
  expect state log == "I:ny C:ny I: C: I:New Delhi C:New Delhi "
  type "city" "A\u{a0}B"
  expect state city == "A\u{a0}B"

test "an unbound select reports each edit":
  type "unbound" "ny"
  type "unbound" "ny"
  expect state log == "I:ny C:ny I:ny C:ny "

test "refuses a value no enabled option has":
  type "city" "zz" expect refusal
  type "city" "New York" expect refusal
  type "city" "New  Delhi" expect refusal
  type "city" "A B" expect refusal
  type "city" "closed" expect refusal
  type "city" "inert" expect refusal
  type "locked" "ny" expect refusal
  expect state city == "sf"
  expect state log == ""
"#,
        3,
    );
}

#[test]
fn hostless_change_requires_the_same_available_control_and_option_after_input() {
    check(
        r#"component App:
  state open = true
  state level = 0
  state city = "sf"
  state changes = 0
  action drag(next: number):
    level = next
    open = false
  action choose(next: string):
    city = next
    open = false
  action count(next: string):
    changes = changes + 1
  action countNumber(next: number):
    changes = changes + 1
  view:
    column:
      input type="range" value=level disabled=(!open) input=drag change=countNumber aria-label="Level" testId="level"
      select value=city input=choose change=count aria-label="City" testId="city":
        option "sf"
        option "ny" disabled=(!open)
        option "Alternate" value="ny" disabled=open
      column display=(open ? "flex" : "none"):
        input type="range" value=level input=drag change=countNumber aria-label="Volume" testId="volume"
        input type="radio" name="city" value="ny" change=count input=choose aria-label="New York" testId="ny"
"#,
        r#"test "a range that input disables":
  type "level" "7"
  expect state level == 7
  expect state changes == 0

test "a newly enabled option with the same value cannot take over":
  type "city" "ny"
  expect state city == "ny"
  expect state changes == 0

test "input hides the range before change":
  type "volume" "8"
  expect state level == 8
  expect state changes == 0
  type "ny" "ny" expect refusal
  expect state city == "sf"

test "a tap hides the radio before change":
  tap "ny"
  expect state city == "ny"
  expect state changes == 0
"#,
        4,
    );
}

#[test]
fn hostless_refused_text_names_what_the_control_takes() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"component App:
  state on = false
  state text = ""
  state level = 0
  action setOn(next: bool):
    on = next
  action setText(next: string):
    text = next
  action setLevel(next: number):
    level = next
  view:
    column:
      input type="checkbox" checked=on change=setOn aria-label="On" testId="check"
      input type="radio" name="size" value="s" checked=(text == "s") change=setText aria-label="Small" testId="radio"
      input type="range" value=level change=setLevel aria-label="Level" testId="range"
      select value=text change=setText aria-label="Size" testId="select":
        option "s"
"#,
    )
    .unwrap();
    let steps = [
        ("check", "a checkbox or switch takes `true` or `false`"),
        (
            "radio",
            "a radio takes its own `value`, or `on` without one",
        ),
        ("range", "a range takes a finite number"),
        (
            "select",
            "a `select` takes the value of an enabled `option`",
        ),
    ];
    let test: String = steps
        .iter()
        .map(|(id, _)| format!("test \"{id}\":\n  type \"{id}\" \"zz\"\n"))
        .collect();
    std::fs::write(dir.0.join("app.test.contract"), test).unwrap();
    let outcome = exact_test(&dir.0, "app.test.contract");
    assert_eq!(outcome.findings.len(), 4, "{:#?}", outcome.findings);
    for ((id, takes), finding) in steps.iter().zip(&outcome.findings) {
        assert!(
            finding.message.starts_with(id) && finding.message.contains(takes),
            "{finding:?}"
        );
    }
}
