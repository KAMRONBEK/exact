use contract::Manifest;
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Inventory {
    roots: Vec<PathBuf>,
    files: Vec<(String, String)>,
    app_icon: Option<Value>,
}

/// Ask the packager for both inventories in one pass. Only the selected
/// app icon images and shader interfaces are fixed in the binary.
pub(super) fn binary_assets(
    app_dir: &Path,
    manifest: &Manifest,
    platform: &str,
) -> Result<(Value, Option<Value>), String> {
    // The bake, hosts and dev server share the declared-root inventory.
    // @ref llp/1046.006.000-render-hooks.rfc.md#d5-shaders-that-live-with-the-game
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let gate = root.join("scripts/app.mjs");
    let cargo = std::env::var_os("OUT_DIR").is_some();
    if cargo {
        crate::cargo_line!("cargo:rerun-if-changed={}", gate.display());
    }
    let mut subset = crate::shader_manifest(manifest);
    if matches!(platform, "ios" | "macos")
        && manifest.json["icons"]
            .as_array()
            .is_some_and(|icons| !icons.is_empty())
    {
        subset["icons"] = manifest.json["icons"].clone();
        if platform == "ios" {
            subset["color_scheme_dark"]["icons"] =
                manifest.json["color_scheme_dark"]["icons"].clone();
        }
        subset["host"][platform]["icon"] = manifest.json["host"][platform]["icon"].clone();
        if cargo {
            for file in [
                "host/apple/assets.mjs",
                "scripts/app-icons.mjs",
                "scripts/png.mjs",
            ] {
                crate::cargo_line!("cargo:rerun-if-changed={}", root.join(file).display());
            }
        }
    }
    let code = r#"
        import {readFileSync} from 'node:fs';
        import {pathToFileURL} from 'node:url';
        const gate = pathToFileURL(process.argv[1]);
        const {shaderFiles,shaderRoots,shaderPreludeFiles} = await import(gate);
        const app={dir:process.argv[2],manifest:JSON.parse(readFileSync(0,'utf8'))};
        const {appIconInputs} = await import(new URL('../host/apple/assets.mjs', gate));
        process.stdout.write(JSON.stringify({
            appIcon: app.manifest.icons && appIconInputs(app, process.argv[3]),
            roots: [...shaderRoots(app), ...shaderPreludeFiles(app)],
            files: [...shaderFiles(app)].map(([name,bytes]) => [name,bytes.toString('utf8')]),
        }));
    "#;
    let mut command = crate::bun();
    command
        .args(["--input-type=module", "-e", code])
        .arg(gate)
        .arg(app_dir)
        .arg(platform);
    let result = crate::bun_output_with_stdin(&mut command, subset.to_string().as_bytes())
        .map_err(|e| format!("binary asset inventory: {}", crate::bun_error(e)))?;
    if !result.status.success() {
        return Err(format!(
            "binary asset inventory: {}",
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    let inventory: Inventory = serde_json::from_slice(&result.stdout).map_err(|e| e.to_string())?;
    for path in inventory.roots {
        if cargo && path.exists() {
            crate::cargo_line!("cargo:rerun-if-changed={}", path.display());
        }
    }
    Ok((gpu_surfaces(inventory.files)?, inventory.app_icon))
}

fn gpu_surfaces(files: Vec<(String, String)>) -> Result<Value, String> {
    if files.is_empty() {
        return Ok(Value::Null);
    }
    let mut shaders = Vec::new();
    for (name, source) in files {
        let digest = exact_gpu_reflect::interface_digest(&source)
            .map_err(|e| format!("shader {name}: {e}"))?;
        shaders.push((
            name.trim_end_matches(".wgsl").to_string(),
            format!("{digest:016x}"),
        ));
    }
    shaders.sort();
    Ok(serde_json::json!(shaders
        .into_iter()
        .map(|(name, interface)| serde_json::json!({ "name": name, "interface": interface }))
        .collect::<Vec<_>>()))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// JSON with sorted keys and no whitespace: the same bytes for the same
/// inputs, whatever built the value.
pub(crate) fn canonical(v: &serde_json::Value, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&n.to_string()),
        Value::String(s) => out.push_str(&serde_json::to_string(s).unwrap_or_default()),
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canonical(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (i, k) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(k).unwrap_or_default());
                out.push(':');
                canonical(&map[*k], out);
            }
            out.push('}');
        }
    }
}
