use super::*;

const NAMED: &str = r#"type Session = { name: string }
api auth:
  url "{env:TEST_ADDRESS_BASE}"
  source login(name: string) -> Session:
    post "/login"
    body json
component App:
  mutation signin as shape Session
  action submit:
    send signin = auth.login("Ada")
  view:
    column:
      button("Sign in", press=submit, testId="sign-in")
      match signin:
        case Ok(r):
          text(r.name, testId="who")
        case Failed(e):
          text("Failed", testId="failed")
        case _:
          text("Idle", testId="idle")
"#;

fn app(env: &str) -> Dir {
    let dir = Dir::fresh().unwrap();
    let write = |file: &str, text: &str| std::fs::write(dir.0.join(file), text).unwrap();
    write(
        "app.json",
        &format!(r#"{{"app":{{"id":"org.example.address","name":"Address"}},"env":[{env}]}}"#),
    );
    write(".env", "TEST_ADDRESS_BASE=https://api.example/v1/");
    write("app.contract", NAMED);
    dir
}

#[test]
fn a_tests_request_addresses_read_the_settings_the_app_reads() {
    let dir = app(r#""TEST_ADDRESS_BASE""#);
    let source = r#"answer fetch "{env:TEST_ADDRESS_BASE}/login" with 200 {"name":"Ada"}

test "shared answer":
  tap "sign-in"
  expect request POST "{env:TEST_ADDRESS_BASE}/login" {"name":"Ada"}
  expect fetch "{env:TEST_ADDRESS_BASE}/login" method POST times == 1
  expect fetch "{env:TEST_ADDRESS_BASE}" times == 1
  expect text "who" == "Ada"

test "failure":
  fail fetch "{env:TEST_ADDRESS_BASE}/login" times 1
  tap "sign-in"
  expect text "failed" == "Failed"

test "a written address replaces the shared answer":
  fail fetch "https://api.example/v1/login" times 1
  tap "sign-in"
  expect text "failed" == "Failed"

test "cleared rule":
  pass fetch "{env:TEST_ADDRESS_BASE}/login"
  tap "sign-in"
  expect text "idle" == "Idle"

test "deferral":
  defer fetch "{env:TEST_ADDRESS_BASE}/login"
  tap "sign-in"
  expect text "idle" == "Idle"
  release fetch "{env:TEST_ADDRESS_BASE}/login"
  expect text "who" == "Ada"
"#;
    std::fs::write(dir.0.join("app.test.contract"), source).unwrap();
    let outcome = exact_test(&dir.0, "app.test.contract");
    assert_eq!(outcome.text, "5 tests, 0 failed", "{:?}", outcome.findings);

    let read = parse(&dir.0, source, CompileMode::Verification).unwrap();
    let literal = source.replace("{env:TEST_ADDRESS_BASE}", "https://api.example/v1");
    let literal = parse(&dir.0, &literal, CompileMode::Verification).unwrap();
    assert_eq!(contract::tests_json(&read), contract::tests_json(&literal));
}

#[test]
fn a_setting_the_app_would_refuse_is_refused_in_a_test_address() {
    let launch = r#"{"name":"TEST_ADDRESS_BASE","launch":true}"#;
    for (env, url) in [
        ("", "{env:TEST_ADDRESS_BASE}/login"),
        (launch, "{env:TEST_ADDRESS_BASE}/login"),
        (r#""TEST_ADDRESS_UNSET""#, "{env:TEST_ADDRESS_UNSET}/login"),
    ] {
        let dir = app(env);
        let name = url.split(['{', ':', '}']).nth(2).unwrap();
        let named = NAMED.replace("TEST_ADDRESS_BASE", name);
        std::fs::write(dir.0.join("app.contract"), named).unwrap();
        let entry = dir.0.join("app.contract");
        let app = contract::compile_path(&entry).unwrap_err();
        for step in [
            format!("answer fetch \"{url}\" with 200 {{}}"),
            format!("fail fetch \"{url}\""),
            format!("expect fetch \"{url}\" times == 0"),
            format!("expect request POST \"{url}\""),
        ] {
            let source = format!("test \"refused\":\n  {step}\n");
            let error = contract::app_tests(&source, &entry).unwrap_err();
            assert_eq!((&error.id, &error.message), (&app.id, &app.message));
            assert_eq!(error.span.line, 2, "{step}");
        }
    }
    let dir = app(r#""TEST_ADDRESS_BASE""#);
    for url in ["https://api.example/{env:TEST_ADDRESS_BASE}", "{env:OPEN"] {
        let source = format!("test \"misplaced\":\n  fail fetch \"{url}\"\n");
        let error = parse(&dir.0, &source, CompileMode::Authored).unwrap_err();
        assert!(error.contains("start the address with"), "{error}");
    }
}
