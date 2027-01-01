//! Bakes the game's shaders for an app that shows it, and verifies them. The app's build runs it.
#![forbid(unsafe_code)]

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn main() -> Result<(), String> {
    use exact_game_bake::{
        bake_spec, verify_bundle, write_bundle, write_meta, BakeSpec, RendererKind, TargetKind,
    };
    use exact_game_hosted::exact_game_host::ViewFacts;
    use exact_game_starter_2d::{hosted_world_for, TheGame};
    use exact_game_web::WebGame;

    let spec = BakeSpec {
        name: env!("CARGO_PKG_NAME"),
        renderer: RendererKind::Standard,
        producers: <TheGame as WebGame>::producers,
        make_world: |caps, eager| hosted_world_for(None, caps, eager),
        view: ViewFacts {
            points: [640.0, 360.0],
            scale: 1.0,
            safe: [0.0; 4],
        },
        frames: 8,
        period_ns: 16_666_667,
        probes: &[],
        compute_shaders: None,
        render_shaders: None,
    };
    let args: Vec<_> = std::env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["--verify", target, file] => {
            let bundle = std::fs::read(file).map_err(|e| format!("read {file} failed: {e}"))?;
            verify_bundle(&spec, &bundle, TargetKind::parse(target)?)?;
        }
        ["--contract", target, file, "--meta", meta] => {
            let report = bake_spec(&spec, TargetKind::parse(target)?)?;
            write_meta(meta.as_ref(), &report)?;
            write_bundle(file.as_ref(), &report)?;
        }
        _ => {
            return Err(
                "use --contract <target> <file> --meta <path> or --verify <target> <file>".into(),
            )
        }
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn main() {}
