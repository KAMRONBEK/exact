//! Select the inline or worker transport at build time. Both write the same
//! event batch into WebAssembly. Services and work validation stay on the page.
use super::*;

#[derive(Clone, Copy)]
pub(crate) enum Turns {
    Inline,
    Worker { restartable: bool },
}

impl Turns {
    pub(crate) fn select(folder: &Path, lang: Language, direct: bool) -> Self {
        if direct || !exact_library_build::uses_blocking(folder, lang) {
            return Self::Inline;
        }
        let restartable = fs::read(exact_library_build::code_config::manifest_path(folder))
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .is_some_and(|m| m["code"]["restartable"] == true);
        Self::Worker { restartable }
    }
}

const PAGE: &str = include_str!("../../app-library/web/worker_page.mjs.in");
const WORKER: &str = include_str!("../../app-library/web/turn_worker.mjs");

pub(super) fn carrier(worker: bool) -> (String, String) {
    let mut pieces = CARRIER_JS.split("// @local\n");
    let mut page = pieces.next().unwrap().to_owned();
    let mut batch = String::new();
    for piece in pieces {
        let (inline, tail) = piece.split_once("// @worker ").unwrap();
        let (slot, common) = tail.split_once('\n').unwrap();
        if worker {
            let body = PAGE.split_once(&format!("// @worker {slot}\n")).unwrap().1;
            page.push_str(body.split("// @worker ").next().unwrap());
            if slot == "batch" {
                batch.push_str(inline);
                batch.push_str("    return copied;\n  }\n");
            }
        } else {
            page.push_str(inline);
        }
        page.push_str(common);
    }
    (page, batch)
}

pub(super) fn stage(
    assets: &mut BTreeMap<String, Vec<u8>>,
    extra: &mut Vec<String>,
    kotlin: Option<&(String, String)>,
    swift: Option<&str>,
    batch: &str,
) -> String {
    let services = extra
        .iter()
        .find_map(|p| {
            p.strip_prefix("assets/")
                .filter(|s| s.starts_with("exact-services."))
        })
        .unwrap();
    let mut worker = WORKER.replace("'./services.mjs'", &quote(&format!("./{services}")));
    if let Some((adapter, imports)) = kotlin {
        writeln!(worker, "import {{adaptKotlinWasm}} from './{adapter}';\nimport {{importObject}} from './{imports}';\nconst adapt = module => adaptKotlinWasm(module, importObject);").unwrap();
    } else if let Some(adapter) = swift {
        writeln!(
            worker,
            "import {{adaptSwiftWasm as adapt}} from './{adapter}';"
        )
        .unwrap();
    } else {
        worker.push_str("const adapt = module => module;\n");
    }
    worker.push_str(batch);
    add_mjs_asset(assets, extra, "exact-turn", worker.into_bytes())
}

#[test]
fn rust_app_data_preserves_open_streams_and_slow_worker_calls() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let module = app.join("modules/feed");
    fs::create_dir_all(&module).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.feed","name":"Feed"},"packages":["local/feed"]}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        r#"use ticks, count from "local/feed"
component App:
  resource tick = ticks() as shape number else empty()
  resource total = count() as shape number else empty()
  view:
    text `Tick ${tick} of ${total}`
"#,
    )
    .unwrap();
    fs::write(
        module.join("module.contract"),
        "module:\n  read count() -> number\n  stream ticks: number lossless(4)\n",
    )
    .unwrap();
    fs::write(
        module.join("app.rs"),
        r#"use exact_app::{blocking, Error, EveryStream};
#[derive(Default)]
struct App {
    count: std::cell::Cell<f64>,
    readers: std::cell::RefCell<Vec<EveryStream<f64>>>,
}
exact_app::export!(App: count, ticks);
impl App {
    async fn count(&self) -> Result<f64, Error> {
        let n = self.count.get() + blocking(|| 1.0).await?;
        self.count.set(n);
        self.readers.borrow_mut().retain(|out| out.try_send(n).is_ok());
        Ok(n)
    }
    async fn ticks(&self, out: EveryStream<f64>) -> Result<(), Error> {
        self.readers.borrow_mut().push(out);
        std::future::pending().await
    }
}
"#,
    )
    .unwrap();
    let out = app.join("site");
    let result = crate::build(&crate::Build {
        app: app.into(),
        out: out.clone(),
        development: true,
        fragment: None,
    });
    assert_eq!(result.verdict, exact_op::Verdict::Pass, "{result:?}");
    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../app-library/web/tests/worker-turns.mjs");
    let run = std::process::Command::new("bun")
        .current_dir(out.join("assets"))
        .arg(script)
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
}
