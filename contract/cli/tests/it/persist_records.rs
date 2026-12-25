//! A kept record is read back only under the fields it was kept with.
use exact_plan::{SlotsId, Value};
use exact_plan_observe::{restore, save};

const APP: &str = r#"type Cell = {
  letter: string,
  by: option<string>,
}
type Game = {
  title: string,
  cells: Cell[4],
}
component App:
  state games: Game[4] = [] persist
  view:
    text `${games.length}`
"#;

/// What the state `games` of `source` starts from when a launch finds `text`.
fn read(source: &str, text: &str) -> Option<Value> {
    let plan = contract::compile(source).unwrap_or_else(|e| panic!("{e:?}"));
    restore(&plan, plan.slot(SlotsId(0)).ty, text.as_bytes())
}

#[test]
fn a_kept_list_of_records_returns_only_under_the_same_fields() {
    let cell = |by| Value::Record(vec![Value::str("\"é"), Value::Option(by)].into());
    let cells = vec![cell(Some(Value::str("a").into())), cell(None)];
    let game = Value::Record(vec![Value::str("g1"), Value::List(cells.into())].into());
    let games = Value::List(vec![game].into());
    let plan = contract::compile(APP).unwrap();
    let text = save(&plan, plan.slot(SlotsId(0)).ty, &games).unwrap();
    assert_eq!(read(APP, &text), Some(games.clone()));

    // A tighter bound that the value still meets keeps it, and one it breaks does not.
    assert_eq!(read(&APP.replace("Cell[4]", "Cell[2]"), &text), Some(games));
    for (from, to) in [
        ("title: string", "name: string"),
        ("title: string", "title: number"),
        (
            "  title: string,\n",
            "  title: string,\n  seconds: number,\n",
        ),
        ("  by: option<string>,\n", ""),
        // Both fields take the other's value, so only their names tell.
        (
            "  letter: string,\n  by: option<string>,",
            "  by: string,\n  letter: option<string>,",
        ),
        ("Cell[4]", "Cell[1]"),
        ("Game[4] = []", "string[] = []"),
        ("Game[4] = []", "Cell[] = []"),
    ] {
        assert_eq!(read(&APP.replace(from, to), &text), None, "{to}");
    }
    // Text cut short, or kept with no shape.
    assert_eq!(read(APP, &text[..text.len() - 1]), None);
    assert_eq!(read(APP, r#"[["g1",[]]]"#), None);
}
