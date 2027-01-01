//! The uniform renderer's archive (LLP 1172.023.007): the same object for every app that
//! chooses it, and none for the others. It exports only what `Uniform.h` declares.
use super::*;
#[cfg(target_os = "macos")]
use native_views::library::{yield_unwinder, UNWINDER};

/// The switches that the scene's generator reads. The renderer reads the rows of the app's engine,
/// so both are built with the same ones.
const SCENE: &[&str] = &[
    "access_sets",
    "advisory",
    "apple_backdrop",
    "apple_motion",
    "audio",
    "backdrop_colour",
    "background_layers",
    "box_edges",
    "box_transforms",
    "canvas_field_events",
    "canvas_images",
    "choice_keys",
    "core_product",
    "field_decorations",
    "field_length",
    "focus_look",
    "geometry_observers",
    "glass_unions",
    "hatches",
    "host_appkit",
    "hover_look",
    "image_events",
    "image_fade",
    "inset_clip",
    "interest",
    "keyboard_context",
    "list_rotors",
    "list_transitions",
    "mac_combobox",
    "mac_meter",
    "mac_table",
    "mac_type_select",
    "native",
    "no_scene_colours",
    "platform_paint",
    "popover_side",
    "popovers",
    "route_motion",
    "scene_admission",
    "scroll_clip",
    "scroll_zoom",
    "sdui",
    "shared_labels",
    "sheet_stops",
    "shortcuts",
    "slider_limits",
    "split_detail_bar",
    "suggestions",
    "text_language",
    "text_line_ink",
    "text_root",
    "text_size_limit",
    "tier2_text",
    "typography",
    "vector_images",
    "vectors",
];

/// The switches of [`SCENE`] in the recipe of the app's engine.
fn scene_flags(recipe: &[String]) -> Vec<String> {
    let engine: Vec<&str> = recipe.iter().flat_map(|arg| arg.split('\'')).collect();
    let flags = SCENE.iter().map(|name| format!("exact_{name}"));
    let chosen = |flag: &String| engine.contains(&flag.as_str());
    let chosen = flags.filter(chosen);
    chosen.map(|flag| format!("--cfg={flag}")).collect()
}

/// What a shipped app's object is built with. What draws text, pictures and the page itself is
/// built for speed, and the rest for size. The archive is linked for speed: linking for size
/// vectorizes no loop, whatever its crate asks for.
const RELEASE: [&str; 7] = [
    "lto=\"fat\"",
    "codegen-units=1",
    "opt-level=3",
    "package.\"*\".opt-level=\"s\"",
    "package.exact-uniform.opt-level=3",
    "package.exact-uniform-text.opt-level=3",
    "package.exact-painted.opt-level=3",
];

/// The frameworks that the object calls.
pub(super) const FRAMEWORKS: [&str; 3] = ["Metal", "MetalPerformanceShaders", "Accelerate"];

/// Builds the object that draws the scenes of an engine for `target` into `out`. `recipe` is what
/// Cargo builds that engine with. Apps of a checkout share the work.
#[cfg(target_os = "macos")]
pub fn uniform_archive(
    target: &str,
    recipe: &[String],
    minimum_os: &str,
    release: bool,
    out: &Path,
) -> Result<PathBuf> {
    let manifest = root().join("uniform/apple/Cargo.toml");
    let cache = std::env::var_os("EXACT_HOURLY_PRIVATE_TARGET")
        .map(PathBuf::from)
        .unwrap_or_else(|| root().join("target"));
    let flags = scene_flags(recipe);
    let mut command = std::process::Command::new("cargo");
    // Cargo skips `lto` for a library that it also builds for Rust, as the crate's manifest asks.
    command.args(["rustc", "--lib", "--crate-type", "staticlib"]);
    command.args(["--release", "--locked", "--target", target]);
    command.args([
        "--message-format=json-render-diagnostics",
        "--manifest-path",
    ]);
    let settings = RELEASE.iter().filter(|_| release);
    let settings = settings.flat_map(|one| ["--config".into(), format!("profile.release.{one}")]);
    let output = command
        .arg(&manifest)
        .args(["--config", "profile.release.panic=\"abort\""])
        .args(settings)
        .env("CARGO_TARGET_DIR", cache.join("uniform"))
        .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f"))
        .env(
            match target.contains("-ios") {
                true => "IPHONEOS_DEPLOYMENT_TARGET",
                false => "MACOSX_DEPLOYMENT_TARGET",
            },
            minimum_os,
        )
        .stderr(std::process::Stdio::inherit())
        .output()
        .map_err(|e| format!("cannot run cargo for the uniform renderer: {e}"))?;
    reject_if!(!output.status.success() =>
        "the uniform renderer did not build (Cargo's output is above)");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let archive = core_product::archives(&stdout, "exact_uniform_apple")
        .next()
        .ok_or("Cargo did not report the uniform renderer's archive")?;
    let object = out.join("uniform.o");
    // It aborts where it panics, so it can name the unwinder of whatever else the app links.
    let exported = ["_exact_uniform_*", UNWINDER].map(|name| ["-exported_symbol", name]);
    let select = [exported.as_flattened(), &["-force_load"]].concat();
    world::prelink(&archive, target, Some(minimum_os), &select, &object)?;
    let bytes = std::fs::read(&object)?;
    yield_unwinder(&object, bytes)?;
    Ok(object)
}

#[cfg(not(target_os = "macos"))]
pub fn uniform_archive(_: &str, recipe: &[String], _: &str, _: bool, _: &Path) -> Result<PathBuf> {
    let _ = (RELEASE, scene_flags(recipe));
    Err("the uniform renderer's archive needs a Mac"
        .to_owned()
        .into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switches_are_those_of_the_scenes_generator() {
        let folder = root().join("scene/images/generator");
        let sources = std::fs::read_dir(folder).unwrap().map(|file| {
            let file = file.unwrap().path();
            std::fs::read_to_string(file).unwrap()
        });
        let source = sources.collect::<String>();
        let (_, list) = source.split_once("for cfg in [").unwrap();
        let (list, _) = list.split_once(']').unwrap();
        let mut names: Vec<String> = list.split('"').skip(1).step_by(2).map(Into::into).collect();
        for before in ["CARGO_CFG_EXACT_", "\"EXACT_", "named(\"", "_fields\", \""] {
            names.extend(source.split(before).skip(1).filter_map(|rest| {
                let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_')?;
                Some(rest[..end].to_ascii_lowercase())
            }));
        }
        names.retain(|name| !name.is_empty());
        names.sort();
        names.dedup();
        // The generator sets the first itself. The others are of an engine without the standard
        // library and of Android, neither of which this renderer reads.
        let others = ["scene_colours", "core_no_std", "android_canvas"];
        names.retain(|name| !others.contains(&name.as_str()));
        // A product's rows have such a field only when the app uses it.
        let table = std::fs::read_to_string(root().join("scene/tables/scene.json")).unwrap();
        let fields = table.split("\"optional\": \"").skip(1);
        names.extend(fields.map(|rest| rest.split('"').next().unwrap().to_owned()));
        // Rows with a feature of their own are chosen by its name.
        names.extend(["advisory", "shortcuts"].map(String::from));
        names.sort();
        assert_eq!(names, SCENE);
    }

    #[test]
    fn the_flags_are_the_engines_that_choose_rows() {
        let recipe = ["--config", "build.rustflags=['--cfg','exact_native','--cfg','exact_vectors','--cfg','exact_no_reads']"];
        assert_eq!(
            scene_flags(&recipe.map(String::from)),
            ["--cfg=exact_native", "--cfg=exact_vectors"]
        );
    }
}
