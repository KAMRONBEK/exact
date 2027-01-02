use super::*;
use std::fs;

#[test]
#[ignore = "builds the reader with exact.exe and uses UI Automation on a private desktop"]
fn reader_answers_next_and_wakes_from_its_thread() -> Result<()> {
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open(desktop, program)?;
        window.shows("article 1 call 1");
        window.press("Next")?;
        window.shows("article 2 call 2");
        fs::write(program.with_file_name("wake"), []).unwrap();
        window.shows("article 2 call 3");
        window.close()
    }
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let id = format!("test.exact.reader{}", std::process::id());
    let manifest = serde_json::json!({
        "app":{"id":id,"name":"Reader"}
    });
    fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    fs::write(
        root.join("app.contract"),
        r#"component App:
  state page = 1
  action next:
    page = page + 1
  resource title = article(page) as shape string
  view:
    column:
      text title
      button "Next" press=next
"#,
    )
    .unwrap();
    fs::write(
        root.join("app.rs"),
        r#"use std::cell::Cell;

exact_app::export!(Reader: article);

#[derive(Default)]
struct Reader(Cell<usize>);

impl Reader {
    async fn article(&self, page: f64) -> Result<String, exact_app::Error> {
        let calls = self.0.get() + 1;
        self.0.set(calls);
        if calls == 2 {
            let wake = exact_app::refresher();
            std::thread::spawn(move || {
                let signal = std::env::current_exe().unwrap().with_file_name("wake");
                while !signal.exists() {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                wake.refresh("article");
            });
        }
        Ok(format!("article {page} call {calls}"))
    }
}
"#,
    )
    .unwrap();
    let (built, said) = exact(root, "build windows");
    assert!(built, "{said}");
    operated(
        &root.join("target/exact-windows/build/Reader/Reader.exe"),
        &id,
        check,
    )
}
