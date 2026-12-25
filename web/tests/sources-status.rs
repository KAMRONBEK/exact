// Status derives and refused continuations use the product’s engine journeys.
#[allow(dead_code)]
#[path = "support/saves.rs"]
mod saves;
#[allow(dead_code)]
#[path = "support/saves_product.rs"]
mod saves_product;
use std::io::Write;
#[test]
#[ignore = "hourly: sources status derives match queued failures and stalls"]
fn sources_status_derives_match_queued_failures_and_stalls() {
    let mut payloads = vec![];
    for case in saves_product::candidates()
        .into_iter()
        .filter(|s| ["head-refused", "derive-stall"].contains(&s.case.as_str()))
        .flat_map(|s| {
            [false, true].map(move |continuation| {
                let mut case = s.clone();
                case.continuation = continuation;
                case.name = format!("{}-then{continuation}", case.name);
                case
            })
        })
        .chain(saves_product::candidates().into_iter().filter(|s| {
            s.case.is_empty()
                && s.mode == "queue"
                && s.trap
                && s.continuation
                && !s.reverse
                && s.outcomes == [200, 200]
                && !s.assign
                && s.bound == 0
                && s.refresh == 0
                && s.input == 0
                && !s.hide
        }))
    {
        let dir = tempfile::tempdir().unwrap();
        std::fs::copy(
            saves_product::app().join("app.json"),
            dir.path().join("app.json"),
        )
        .unwrap();
        std::fs::write(
            dir.path().join("app.contract"),
            saves_product::source(&case),
        )
        .unwrap();
        let out = dir.path().join("site");
        let built = exact_static_web::build(&exact_static_web::Build {
            app: dir.path().into(),
            out: out.clone(),
            development: true,
            fragment: None,
        });
        assert_eq!(built.exit_code, 0, "{}: {:?}", case.name, built.findings);
        let mut payload = saves::trace(&case);
        payload["html"] = std::fs::read_to_string(out.join("index.html"))
            .unwrap()
            .into();
        payload["name"] = case.name.into();
        payloads.push(payload);
    }
    assert!(
        payloads.len() == 18,
        "six status derive journeys and twelve refused continuation histories must be accepted"
    );
    let out = run(&payloads);
    assert!(
        out.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let result: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(result["schedules"], 18);
    assert_eq!(result["checkpoints"], 238);
    let mut seeded = payloads[6].clone();
    let html = seeded["html"].as_str().unwrap();
    let anchor = "forced.clear();scan(false);verdict=";
    assert_eq!(html.matches(anchor).count(), 1);
    seeded["html"] = html.replace(anchor, "forced.clear();verdict=").into();
    let out = run(&[seeded]);
    assert!(
        !out.status.success(),
        "the removed queue scan must fail the same comparison"
    );
    let result: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        result["failures"][0]["error"],
        "AssertionError [ERR_ASSERTION]: frame 8"
    );
    assert_eq!(
        result["failures"][0]["details"]["released"],
        serde_json::json!([])
    );
    assert_eq!(
        result["failures"][0]["expected"]["released"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    println!("18 engine journeys, 238 checkpoints; removed queue scan seed refused at frame 8");
}

fn run(payloads: &[serde_json::Value]) -> std::process::Output {
    let mut child = std::process::Command::new("bun")
        .arg("web/tests/saves-hostless.mjs")
        .current_dir(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .ancestors()
                .find(|p| p.join("apps/hello/app.contract").is_file())
                .expect("repository root"),
        )
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(serde_json::to_string(&payloads).unwrap().as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}
