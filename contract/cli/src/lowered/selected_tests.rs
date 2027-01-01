use super::*;
use crate::CompileSession;

type Outcome = (Result<Plan, Vec<CompileError>>, Vec<CompileError>);

const HEAD: &str = "type Page = { platform: string }
component App:
  resource page = exactPage() as shape Page
";

/// Compile `source` for a target, with the warnings a build shows when `warn`.
fn compile(
    session: &mut CompileSession,
    source: &str,
    target: &str,
    serial: bool,
    warn: bool,
) -> (Outcome, usize) {
    compile_at(
        Path::new("app.contract"),
        session,
        source,
        target,
        serial,
        warn,
    )
}

fn compile_at(
    path: &Path,
    session: &mut CompileSession,
    source: &str,
    target: &str,
    serial: bool,
    warn: bool,
) -> (Outcome, usize) {
    session.set_contract_overlay(path, source);
    session.with_cx(|cx| {
        cx.page_target = Some(target.to_owned());
        cx.serial = serial;
        let mut warnings = Vec::new();
        let capture = CaptureSites::Publication { omissions: false };
        let warned = warn.then_some(&mut warnings);
        let compiled =
            compile_publication_in(cx, path, None, capture, false, Some(target), warned, None);
        let plan = compiled.map(|compiled| ordinary(compiled).0);
        ((plan, warnings), cx.overlapped)
    })
}

/// A page whose first try is refused after its types are settled, and whose second is accepted.
fn retried() -> String {
    format!(
        "{HEAD}  view:
    column:
      if page.platform == \"web\":
        text \"Web\"
      else:
        text \"Native\"
{}      column(position=\"relative\"):
        Fold(start=false):
          Ask()
          view(position=\"absolute\", wrap-flow=\"both\")
component Fold(start: bool):
  slot
  state open = start
  action turn:
    open = !open
  view:
    column:
      button(\"turn\", press=turn, appearance=\"none\")
      if open:
        children
type P = {{ n: number }}
component Ask:
  resource rows = wait() as shape P[]
  view:
    text(rows.length.toString())
",
        "      Fold(start=false):\n        Ask()\n".repeat(8)
    )
}

#[test]
fn overlapped_compiles_give_the_result_of_serial_ones() {
    // Only the web arm settles the type of `chosen`.
    let settled = format!(
        "{HEAD}  state chosen = none
  action pick:
    chosen = some(\"one\")
  view:
    column:
      if page.platform == \"web\":
        button \"Pick\" press=pick
      else:
        match chosen:
          case some(v):
            text v
          case none:
            text \"Empty\"
"
    );
    let type_error = settled.replace("chosen = none", "chosen = missing");
    // The arm for the web is refused after its types are settled.
    let late_error = settled.replace("button \"Pick\"", "button \"Pick\" nothing=1");
    let target_error = format!(
        "{HEAD}  state all = false
  action toggle:
    all = !all
  view:
    column:
      if page.platform == \"android\":
        input id=\"q\" type=\"search\" aria-label=\"Find\"
        button \"All\" aria-pressed=all aria-controls=\"q\" toolbarPlacement=\"search\" press=toggle
"
    );
    let refused = |(result, _): &Outcome| result.as_ref().err().map(|all| all[0].id.clone());
    for (name, source, target, id, overlapped) in [
        ("settled", &settled, "ios", None, 1),
        ("retried", &retried(), "ios", None, 1),
        (
            "type error",
            &type_error,
            "ios",
            Some("type-unknown-name"),
            0,
        ),
        (
            "late error",
            &late_error,
            "ios",
            Some("lower-unknown-attr"),
            0,
        ),
        (
            "target error",
            &target_error,
            "android",
            Some("lower-attr-value"),
            1,
        ),
    ] {
        let (serial, none) = compile(&mut CompileSession::new(), source, target, true, true);
        assert_eq!(none, 0, "{name}");
        assert_eq!(refused(&serial).as_deref(), id, "{name}");
        let (both, count) = compile(&mut CompileSession::new(), source, target, false, true);
        assert_eq!(count, overlapped, "{name}");
        assert_eq!(both, serial, "{name}");
    }
}

/// Two compiles at once would add their memory, and the one that fits would outlast a refusal.
#[test]
fn a_budget_compiles_one_program_at_a_time() {
    let app = tempfile::tempdir().unwrap();
    let path = app.path().join("app.contract");
    for (compiler, overlapped) in [
        ("{}", 1),
        (r#"{"maxMemory":"64GiB"}"#, 0),
        (r#"{"maxSites":1000}"#, 0),
    ] {
        let manifest = format!(
            r#"{{"app":{{"id":"dev.example.limit","name":"Limit"}},"compiler":{compiler}}}"#
        );
        std::fs::write(app.path().join("app.json"), manifest).unwrap();
        let mut session = CompileSession::new();
        let ((plan, _), count) = compile_at(&path, &mut session, &retried(), "ios", false, true);
        assert!(plan.is_ok(), "{compiler}: {plan:?}");
        assert_eq!(count, overlapped, "{compiler}");
    }
}

#[test]
fn the_session_keeps_its_plan_as_serial_compiles_do() {
    let page = format!(
        "{HEAD}  view:
    column:
      if page.platform == \"web\":
        text \"Web\"
      else:
        text \"Native\"
"
    );
    for page in [page, retried()] {
        // The arm for the web is refused in lowering, when the other program has a plan.
        let refused = page.replace("text \"Web\"", "text \"Web\" nothing=1");
        assert_ne!(page, refused);
        let mut session = CompileSession::new();
        for (source, accepted, hits) in [
            (&page, true, 0),
            (&page, true, 1),
            (&refused, false, 1),
            (&page, true, 2),
        ] {
            let ((plan, _), _) = compile(&mut session, source, "ios", false, false);
            assert_eq!(plan.is_ok(), accepted);
            assert_eq!(session.cache_stats().plan_hits, hits);
        }
    }
}

#[test]
fn a_panic_on_either_side_ends_the_other() {
    let panics =
        |_: &mut CompileCx<'_>, _, _: &mut Vec<CompileError>| -> Compiled { panic!("seeded") };
    let stopped = std::panic::catch_unwind(|| {
        overlap(&mut CompileCx::empty(), |_| panic!("seeded"), panics)
            .1
            .is_some()
    });
    assert!(stopped.is_err());
    let send = |cx: &mut CompileCx<'_>| {
        let ready = cx.selected_ready.take().unwrap();
        ready.send(Box::default()).unwrap();
        7
    };
    let (whole, early) = overlap(&mut CompileCx::empty(), send, panics);
    assert_eq!(whole, 7);
    assert!(early.is_none());
}
