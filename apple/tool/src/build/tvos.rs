//! A single Metal world under a Contract HUD on the Apple TV simulator.
use crate::{root, run, strings, tool_command, Failure, Result};
use exact_core_plan::BindingKey;
use exact_plan::Plan;
use exact_schema::{NodeType, StyleId};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const COLLECTION: &str =
    "Remove collections from the tvOS HUD. Read the game record with exactSurface instead.";
const TARGET: &str = "aarch64-apple-tvos-sim";
const PANEL: &str = r#"Use one root canvas surface=world() width="100%" height="100%" with text and buttons inside rows or columns."#;

pub fn admit(app: &Path, plan: &Plan) -> Result<()> {
    game(app, plan).map(|_| ()).map_err(Failure::check)
}

struct Game<'a> {
    name: &'a str,
    manifest: contract::Manifest,
    worlds: std::collections::BTreeMap<String, String>,
}

fn game<'a>(app: &Path, plan: &'a Plan) -> std::result::Result<Game<'a>, String> {
    let mut canvas = None;
    for node in plan.nodes.iter() {
        match NodeType::from_wire(node.node_type) {
            Some(NodeType::View | NodeType::Text | NodeType::Pressable) => (),
            Some(NodeType::Canvas) => {
                if canvas.replace(node).is_some() {
                    return Err(format!("tvOS cannot mount a second canvas. {PANEL}"));
                }
            }
            kind => {
                let element = match kind {
                    Some(NodeType::TextInput) => "input (text field)",
                    Some(kind) => kind.name(),
                    None => "unknown element",
                };
                return Err(format!("tvOS cannot show {element}. {PANEL}"));
            }
        }
    }
    let node = canvas.ok_or(PANEL)?;
    let full = |style| {
        exact_core_plan::node_bindings(plan, &node)
            .rfind(|b| b.is_style(style))
            .is_some_and(|b| crate::selection::literal_string(plan, b.expr) == Some("100%"))
    };
    if node.parent.is_some()
        || node.arm.is_some()
        || !full(StyleId::Width)
        || !full(StyleId::Height)
    {
        return Err(PANEL.into());
    }
    let surface = plan.surface(node.surface.ok_or(PANEL)?);
    let name = plan.str(surface.name);
    if !surface.args.is_empty() {
        return Err(format!("Remove the arguments from {name}() on tvOS."));
    }
    let manifest = contract::Manifest::read(app)?;
    let (worlds, contacts) = super::check_worlds(app, &manifest.json).map_err(|e| e.message)?;
    if worlds.len() != 1 || manifest.json["worlds"][name].as_str().is_none() || !contacts.is_empty()
    {
        return Err(format!(
            "For tvOS declare only {name:?} in app.json worlds and remove touch contacts."
        ));
    }
    for row in &plan.resources {
        if plan.str(row.source) != exact_plan_analysis::surface_record::SOURCE
            || exact_plan_analysis::surface_record::surface_name(plan, row) != Some(name)
        {
            return Err(format!(
                "Read the tvOS HUD from exactSurface({name:?}) instead of {}.",
                plan.str(row.source)
            ));
        }
    }
    if let Some(handler) = plan
        .handlers
        .iter()
        .find(|h| h.event != exact_plan::EventKind::Press)
    {
        return Err(format!(
            "tvOS cannot send {:?}. Use press on a button.",
            handler.event
        ));
    }
    if !plan.timers.is_empty() || !plan.routes.is_empty() {
        return Err(
            "Remove timers and routes from the tvOS HUD. Drive the score from the game record."
                .into(),
        );
    }
    if exact_core_plan::any_command(plan, |command, arity| {
        (command, arity) != ("postMessage", 2)
    }) {
        return Err(format!(
            "Use postMessage(text, {name:?}) to send a command to the tvOS game."
        ));
    }
    if !plan.fetches.is_empty() || !plan.mutations.is_empty() {
        return Err(
            "Remove fetch and send from the tvOS HUD. Use exactSurface and postMessage.".into(),
        );
    }
    if plan.slots.iter().any(|slot| slot.persist) {
        return Err("Remove persist from tvOS HUD state. Save progress in the game.".into());
    }
    if plan.bindings.iter().any(|b| b.is_style(StyleId::Fit)) {
        return Err("Remove text-fit from the tvOS HUD. Use a shorter single-line label.".into());
    }
    if plan.bindings.iter().any(|b| {
        b.is_prop(exact_schema::PropId::AccessibilityRole)
            && crate::selection::literal_string(plan, b.expr) != Some("button")
    }) {
        return Err("Remove role from the tvOS HUD. Use text or a system button.".into());
    }
    // The tvOS session uses the portable presenter and web metrics in apple/src/core_product.rs.
    let column = exact_core_plan::StyleColumn::Web;
    exact_core_link::drawing_window(column, true)
        .with_clipboard_writer(false)
        .with_wakelock(false)
        .with_orientationlock(false)
        .in_column(column)
        .admit_update::<true, { u32::MAX }>(exact_core_plan::AdmissionHost::Portable, plan)
        .map_err(|why| format!("Remove the unsupported feature from the tvOS HUD. {why}"))?;
    Ok(Game {
        name,
        manifest,
        worlds,
    })
}

fn session() -> Result<(PathBuf, PathBuf)> {
    let mut cargo = tool_command("cargo");
    let flags = super::world::world_audit::merged_encoded_rustflags(
        std::env::var("CARGO_ENCODED_RUSTFLAGS").ok().as_deref(),
        std::env::var("RUSTFLAGS").ok().as_deref(),
        &[
            "--cfg=exact_apple_world",
            "--cfg=exact_core_product",
            "--cfg=exact_core_dynamic",
        ],
    );
    cargo.env("CARGO_ENCODED_RUSTFLAGS", flags);
    let args = [
        "rustc",
        "--locked",
        "-p",
        "exact-apple-session",
        "--lib",
        "--crate-type",
        "staticlib",
        "--target",
        TARGET,
        "--message-format=json-render-diagnostics",
    ]
    .map(String::from);
    let messages = super::catalogue::run_recipe_command(&root(), cargo, "cargo", &args)?;
    let archive = super::core_archive::artifact_archive(&messages, "exact_apple_session")
        .ok_or("Cargo did not build the Apple session")?;
    let scene = messages
        .lines()
        .find_map(|line| {
            let row: serde_json::Value = serde_json::from_str(line).ok()?;
            if row["reason"] == "build-script-executed"
                && row["package_id"].as_str()?.contains("#exact-scene@")
            {
                Some(PathBuf::from(row["out_dir"].as_str()?))
            } else {
                None
            }
        })
        .ok_or("Cargo did not generate the scene headers")?;
    Ok((archive, scene))
}

pub fn build(app: &Path, out: &Path, plan: &Plan) -> Result<PathBuf> {
    if std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_some()
        || !contract::root::checkout().join("apple/tvos").is_dir()
    {
        return Err(Failure::environment(
            "Build tvOS games with exact from a source checkout.",
        ));
    }
    let Game {
        name,
        manifest,
        worlds,
    } = game(app, plan).map_err(Failure::check)?;
    let sdk = run(
        "xcrun",
        &strings(&["--sdk", "appletvsimulator", "--show-sdk-path"]),
    )
    .map_err(|error| {
        Failure::environment(format!(
            "Install the Apple TV simulator SDK in Xcode. {error}"
        ))
    })?;
    fs::create_dir_all(out)?;
    let stage = tempfile::tempdir_in(out)?;
    let work = stage.path();
    let (archive, scene) = session()?;
    let game = super::world::build_archive_with_options(
        &root(),
        app,
        (&worlds, &Default::default()),
        TARGET,
        &out.join("world"),
        Default::default(),
    )?;
    fs::write(
        work.join("WorldSession.h"),
        super::world_session_header("exact_session_"),
    )?;
    let routing = format!(
        "import UIKit\nlet gameSurface = {name:?}\n\
         @MainActor func makeWorld(_ frame: CGRect) -> WorldView {{ WorldView(frame: frame) }}\n"
    );
    fs::write(work.join("Surface.swift"), routing)?;
    let bundle = work.join("Game.app");
    fs::create_dir(&bundle)?;
    fs::write(bundle.join("score.plan"), plan.encode())?;
    let mut info =
        plist::Value::from_file(root().join("apple/tvos/Info.plist")).map_err(|e| e.to_string())?;
    let keys = info.as_dictionary_mut().ok_or("Invalid tvOS Info.plist")?;
    if let Some(version) = manifest.version() {
        keys.insert("CFBundleShortVersionString".into(), version.into());
    }
    if let Some(number) = manifest.build_number("tvos") {
        keys.insert("CFBundleVersion".into(), number.into());
    }
    keys.insert("CFBundleIdentifier".into(), manifest.id.into());
    keys.insert("CFBundleName".into(), manifest.name.into());
    info.to_file_xml(bundle.join("Info.plist"))
        .map_err(|e| e.to_string())?;
    let mut args = strings(&[
        "--sdk",
        "appletvsimulator",
        "swiftc",
        "-parse-as-library",
        "-D",
        "GAME",
        "-target",
        "arm64-apple-tvos18.0-simulator",
        "-sdk",
        &sdk,
        "-I",
        &scene.to_string_lossy(),
        "-I",
        &work.to_string_lossy(),
        "-import-objc-header",
        "apple/tvos/Bridge.h",
        "apple/tvos/Remote.swift",
        "apple/tvos/Television.swift",
        "apple/tvos/GameWorld.swift",
        "apple/swift/Snapshot.swift",
        "apple/scene/SceneReads.swift",
        "apple/world/swift/WorldView.swift",
        "apple/world/swift/WorldGamepads.swift",
        "apple/world/swift/WorldAudio.swift",
        "-framework",
        "Security",
        "-framework",
        "MetalPerformanceShaders",
        "-Xlinker",
        "-dead_strip",
    ]);
    for path in [
        scene.join("Scene.swift"),
        work.join("Surface.swift"),
        game,
        archive,
    ] {
        args.push(path.display().to_string());
    }
    args.extend(["-o".into(), bundle.join("Score").display().to_string()]);
    crate::run_swift(&args, out)?;
    run(
        "codesign",
        &[
            "--force".into(),
            "--sign".into(),
            "-".into(),
            bundle.display().to_string(),
        ],
    )?;
    let dest = out.join("Game.app");
    let previous = work.join("previous.app");
    if dest.exists() {
        if !dest.join("score.plan").is_file() {
            return Err(Failure::check(format!(
                "{} is not a tvOS game build. Choose another --out directory.",
                dest.display()
            )));
        }
        fs::rename(&dest, &previous)?;
    }
    if let Err(error) = fs::rename(bundle, &dest) {
        if previous.exists() {
            fs::rename(previous, &dest)?;
        }
        return Err(error.into());
    }
    Ok(dest)
}

#[test]
fn tvos_checks_the_last_canvas_width() {
    let app = tempfile::tempdir().unwrap();
    let mut plan = contract::compile(
        r#"component Game:
  view:
    canvas surface=world() width="100%" height="100%" max-width="50%"
"#,
    )
    .unwrap();
    // Duplicate attributes are refused in source. Seed an override directly in the plan.
    let last = plan
        .bindings
        .iter()
        .position(|b| b.is_style(StyleId::MaxWidth))
        .unwrap();
    plan.bindings.to_mut()[last].id = StyleId::Width as u16;
    assert_eq!(admit(app.path(), &plan).unwrap_err().to_string(), PANEL);
}
