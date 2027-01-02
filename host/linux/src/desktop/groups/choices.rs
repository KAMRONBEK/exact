pub const PAGE: &str = include_str!("../../../tests/desktop/choices.contract");
pub const FILES: &str = r#"component App:
  state heard = ""
  state picked = 0
  action pick(i: number):
    picked = i
  action hear(key: string, event: KeyboardEvent):
    heard = key + event.target
  view:
    column:
      column keydown=hear:
        text heard
        list virtualized=true role="listbox" listStyle="none" height=120 estimated-item-height=40:
          for i in range(500) key=i:
            button (i == 401 ? "Zoom" : i == 420 ? "Zebra" : `File ${i}`) role="option" id=`file-${i}` height=40 disabled=(i == 499) press=pick(i)
"#;
pub const MOVES: [(&str, &str); 6] = [
    ("Page_Down", "File 2"),
    ("Page_Up", "File 0"),
    ("End", "File 498"),
    ("Home", "File 0"),
    ("z", "Zoom"),
    ("e", "Zebra"),
];

pub fn steps() -> Vec<Vec<String>> {
    serde_json::from_str(include_str!("../../../tests/desktop/choices.json")).unwrap()
}

/// A listbox and a tree with many rows, of which few are mounted.
pub const ROWS: &str = include_str!("../../../tests/desktop/rows.contract");

pub fn row_steps() -> Vec<Vec<String>> {
    serde_json::from_str(include_str!("../../../tests/desktop/rows.json")).unwrap()
}

/// Items that the keys pass over.
pub const ITEMS: &str = include_str!("../../../tests/desktop/items.contract");

pub fn item_steps() -> Vec<Vec<String>> {
    serde_json::from_str(include_str!("../../../tests/desktop/items.json")).unwrap()
}

/// The names that xdotool gives the keys.
pub fn keys(step: &[String]) -> Vec<&str> {
    if step[0] == " " {
        return vec!["space"];
    }
    let name = |key| match key {
        "Enter" => "Return",
        key => str::strip_prefix(key, "Arrow").unwrap_or(key),
    };
    step[0].split(' ').map(name).collect()
}
