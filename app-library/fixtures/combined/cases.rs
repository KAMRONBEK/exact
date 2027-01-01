// Each host builds a single-language copy. Only the actor case can rely
// on TypeScript state surviving between calls.
use std::{fs, path::Path};

pub fn score(app: &Path, ext: &str, target: Option<&str>) {
    let mut config: serde_json::Value = serde_json::from_str(include_str!("app.json")).unwrap();
    if let Some(target) = target {
        config.as_object_mut().unwrap().remove("dataActor");
        let delivery = serde_json::json!({
            "domain": config["app"]["id"],
            "channel": "stable",
            "origin": "https://updates.example.test",
            "root_version": 1,
            "root_text": include_str!("root.txt"),
            "target": target,
            "runtime_abi": 1,
            "plan_format": exact_plan::FORMAT_VERSION,
            "schema_version": 1
        });
        fs::write(app.join("delivery.json"), delivery.to_string()).unwrap();
    }
    fs::write(app.join("app.json"), config.to_string()).unwrap();
    fs::write(app.join("app.ts"), include_str!("app.ts")).unwrap();
    fs::write(app.join("app.contract"), include_str!("app.contract")).unwrap();
    device(app, ext);
}

fn device(app: &Path, ext: &str) {
    let program = match ext {
        "swift" => include_str!("app.swift"),
        "kt" => include_str!("app.kt"),
        _ => unreachable!(),
    };
    fs::write(app.join(format!("app.{ext}")), program).unwrap();
}

pub fn query(app: &Path, ext: &str) {
    device(app, ext);
    let mut config: serde_json::Value = serde_json::from_str(include_str!("app.json")).unwrap();
    config.as_object_mut().unwrap().remove("dataActor");
    config["rust"] = serde_json::json!({"module":{"package":"score-logic"}});
    config["packages"]
        .as_array_mut()
        .unwrap()
        .push("@exact/shader".into());
    let contract = include_str!("app.contract");
    let shader = include_str!("shader.contract");
    fs::write(app.join("app.contract"), format!(
        r#"{shader}{contract}      canvas surface=shader(src="assets/score.wgsl", level=step, tint=[0, 0.5, 1]) height=80
"#
    )).unwrap();
    fs::create_dir(app.join("assets")).unwrap();
    fs::write(app.join("assets/score.wgsl"), include_str!("score.wgsl")).unwrap();
    fs::write(app.join("app.json"), config.to_string()).unwrap();

    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .find(|dir| dir.join("logic/abi/Cargo.toml").is_file())
        .unwrap();
    for (folder, dependencies, source) in [
        (
            "logic",
            format!(
                "score-data = {{ path = \"../data\" }}\nexact-logic-abi = {{ path = {:?} }}",
                root.join("logic/abi")
            ),
            "exact_logic_abi::export!(score_data::Score, score_data::Score);",
        ),
        (
            "data",
            format!(
                "exact-data-seam = {{ path = {:?} }}",
                root.join("data/seam")
            ),
            r#"use exact_data_seam::{DataError, DataSource, Value};
pub struct Score;
impl DataSource for Score {
    fn query(&mut self, name: &str, args: &[Value]) -> Result<Value, DataError> {
        assert_eq!(name, "nextScore");
        Ok(Value::Number(41.0 + args[0].as_number().unwrap()))
    }
}"#,
        ),
    ] {
        let dir = app.join(folder);
        fs::create_dir_all(dir.join("src")).unwrap();
        let library = if folder == "logic" {
            "[lib]\ncrate-type = [\"cdylib\"]"
        } else {
            ""
        };
        let manifest = format!(
            "[package]\nname = \"score-{folder}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n{library}\n[dependencies]\n{dependencies}\n"
        );
        fs::write(dir.join("Cargo.toml"), manifest).unwrap();
        fs::write(dir.join("src/lib.rs"), source).unwrap();
    }
}

pub fn collection(app: &Path, ext: &str) {
    fs::write(
        app.join("app.json"),
        include_str!("../../suite/collections/app.json"),
    )
    .unwrap();
    let program = match ext {
        "swift" => include_str!("../../suite/collections/app.swift"),
        "kt" => include_str!("../../suite/collections/app.kt"),
        _ => unreachable!(),
    };
    fs::write(app.join(format!("app.{ext}")), program).unwrap();
    let contract = include_str!("../../suite/collections/app.contract").replace(
        "  view:",
        "  task start mount:\n    after(50, add)\n  view:",
    );
    let contract = contract.replace("`note-${n.title}`", "\"stored\"");
    fs::write(app.join("app.contract"), contract).unwrap();
}
