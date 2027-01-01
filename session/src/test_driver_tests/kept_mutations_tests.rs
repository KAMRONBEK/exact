use super::*;

pub(super) const APP: &str = r#"type Order = { id: string }
api shop:
  url "https://shop.example"
  source buy(item: string) -> Order:
    post "/orders/{operation}"
    body json
component App:
  state result = ""
  mutation bought as shape Order
    keep 5m
    then thanks
    on failed(e):
      result = e.code
  action thanks:
    result = bought?.id ?? ""
  derive phase = operation(bought)?.state ?? "none"
  action forget:
    bought = none
  action buy:
    send bought = shop.buy("ticket")
  view:
    column:
      button "Buy" testId="buy" press=buy
      button "Forget" testId="forget" press=forget
      text phase testId="phase"
      text result testId="result"
      text bought?.id ?? "" testId="order"
"#;

#[test]
fn exact_test_kept_success_and_relaunch() {
    let result = run_fixture(
        APP,
        r#"answer fetch "https://shop.example/orders/" with 200 {"id":"order"}
test "success and relaunch":
  tap "buy"
  clock until state result == "order" within 5000
  expect fetch "https://shop.example/orders/" times == 1
  expect text "order" == "order"
  reload
  clock until state bought.id == "order" within 5000
  expect text "order" == "order"
  expect fetch "https://shop.example/orders/" times == 1
"#,
    );
    assert_eq!(result.text, "1 tests, 0 failed", "{:?}", result.findings);
}

#[test]
fn exact_test_kept_interruptions_and_refusals() {
    let result = run_fixture(
        APP,
        r#"answer fetch "https://shop.example/orders/" with 200 {"id":"order"}
test "lost reply":
  fail fetch "https://shop.example/orders/" times 1
  tap "buy"
  answer fetch "https://shop.example/orders/" with 200 {"id":"order"}
  clock +2000
  clock until state result == "order" within 5000
  expect fetch "https://shop.example/orders/" times == 2

test "waiting relaunch":
  fail fetch "https://shop.example/orders/" as unsent times 1
  tap "buy"
  answer fetch "https://shop.example/orders/" with 200 {"id":"order"}
  reload
  clock +2000
  clock until state result == "order" within 5000
  expect fetch "https://shop.example/orders/" times == 2

test "underway relaunch":
  defer fetch "https://shop.example/orders/"
  tap "buy"
  expect fetch "https://shop.example/orders/" times == 1
  reload
  clock +2000
  clock until state result == "order" within 5000
  expect fetch "https://shop.example/orders/" times == 2

test "first refusal":
  answer fetch "https://shop.example/orders/" with 422 {}
  tap "buy"
  clock until state result == "error" within 5000
  reload
  expect fetch "https://shop.example/orders/" times == 1

test "keep ends offline":
  fail fetch "https://shop.example/orders/" as unsent times 100
  tap "buy"
  clock +300001
  clock until state result == "offline" within 5000

test "second send without queue":
  defer fetch "https://shop.example/orders/"
  tap "buy"
  tap "buy"
  expect fetch "https://shop.example/orders/" times == 1
  release fetch "https://shop.example/orders/"
  clock until state result == "order" within 5000
"#,
    );
    assert_eq!(result.text, "6 tests, 0 failed", "{:?}", result.findings);
}

#[test]
fn exact_test_kept_closes_and_queue() {
    let closing = APP
        .replace(
            "component App:",
            "  source close() -> Order?:\n    post \"/close/{operation}\"\ncomponent App:",
        )
        .replace(
            "    keep 5m",
            "    keep 5m\n    closes shop.close within 30d",
        );
    let result = run_fixture(
        &closing,
        r#"answer fetch "https://shop.example/orders/" with 200 {"id":"order"}
answer fetch "https://shop.example/close/" with 200 null

test "close none":
  fail fetch "https://shop.example/orders/" times 1
  tap "buy"
  tap "forget"
  clock until state result == "closed" within 5000

test "close result":
  fail fetch "https://shop.example/orders/" times 1
  answer fetch "https://shop.example/close/" with 200 {"id":"closed-order"}
  tap "buy"
  tap "forget"
  clock until state result == "closed-order" within 5000

test "repeat refusal":
  fail fetch "https://shop.example/orders/" times 1
  tap "buy"
  answer fetch "https://shop.example/orders/" with 422 {}
  clock +2000
  clock until state result == "error" within 5000
  expect fetch "https://shop.example/close/" times == 1

test "within ends":
  fail fetch "https://shop.example/orders/" times 1
  fail fetch "https://shop.example/close/" times 100
  tap "buy"
  clock +300001
  clock +2592000000
  clock until state phase == "lost" within 5000
"#,
    );
    assert_eq!(result.text, "4 tests, 0 failed", "{:?}", result.findings);
    let queue = APP.replace(
        "mutation bought as shape Order",
        "mutation bought as shape Order queue",
    );
    let result = run_fixture(
        &queue,
        r#"answer fetch "https://shop.example/orders/" with 200 {"id":"order"}
test "queue":
  defer fetch "https://shop.example/orders/"
  tap "buy"
  tap "buy"
  expect fetch "https://shop.example/orders/" times == 1
  release fetch "https://shop.example/orders/"
  clock until state phase == "none" within 5000
  expect fetch "https://shop.example/orders/" times == 2
"#,
    );
    assert_eq!(result.text, "1 tests, 0 failed", "{:?}", result.findings);
}

#[test]
fn exact_test_kept_press_is_one_recorded_turn() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(dir.0.join("app.contract"), APP).unwrap();
    let source = format!(
        "{APP}\n{}",
        r#"answer fetch "https://shop.example/orders/" with 200 {"id":"order"}
test "one press":
  defer fetch "https://shop.example/orders/"
  tap "buy"
"#
    );
    let tests = parse(&dir.0, &source, CompileMode::Development).unwrap();
    run(
        &dir.0,
        crate::built_carrier(),
        &tests[0],
        CompileMode::Development,
        |client, result| {
            assert!(result.failures.is_empty(), "{result:?}");
            let Answer::Record(turns) = call(client, Op::Record(Range::Since(None)))? else {
                return Err("no test record".into());
            };
            assert_eq!(turns.len(), 2, "{turns:?}");
            Ok(())
        },
    )
    .unwrap();
}
