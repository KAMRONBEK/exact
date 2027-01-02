// Only the actor case relies on TypeScript state surviving between calls.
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

    fs::write(
        app.join("app.rs"),
        r#"use exact_app::Error;

exact_app::export!(Score: nextScore);

#[derive(Default)]
struct Score;

impl Score {
    async fn next_score(&self, step: f64) -> Result<f64, Error> {
        Ok(41.0 + step)
    }
}
"#,
    )
    .unwrap();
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
