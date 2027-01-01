use exact_js_api::direct::DirectTrailer;
use exact_js_ts_build::{
    actor_product, direct::DirectSurface, native_product, native_product_with_map,
    stateless_product_with_direct, BuildMode, BuildRequest, PublicEnv, Reservations,
};
use serde::Deserialize;
use std::io;
use std::path::PathBuf;

// A field from a newer `exact` is refused, because ignoring it would build the wrong program.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    app_dir: PathBuf,
    contract_dts: String,
    sources: Vec<String>,
    #[serde(default)]
    settings: std::collections::BTreeMap<String, Option<String>>,
    #[serde(default)]
    contract_reads: Vec<String>,
    #[serde(default)]
    omitted_exports: Vec<String>,
    dep_root: Option<PathBuf>,
    dev: bool,
    skip_typecheck: bool,
    #[serde(default)]
    source_map: bool,
    #[serde(default)]
    stateless_native: bool,
    #[serde(default)]
    system_locale: bool,
    /// The sources share the retained realm of a `dataActor`.
    #[serde(default)]
    actor: bool,
    #[serde(default)]
    actor_native: bool,
    /// The sources of the actor, if the manifest must say whether they call modules.
    #[serde(default)]
    actor_sources: Vec<String>,
    /// The names that `app.json` and the plan's request headers keep, given by a caller that
    /// links a secret store. Without them the bytecode cannot keep a secret.
    #[serde(default)]
    reserved: Option<Reserved>,
    #[serde(default)]
    direct_hex: Option<String>,
    /// The hash of the declaration that the caller has for each package of the app.
    #[serde(default)]
    packages: std::collections::BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reserved {
    auth: Option<String>,
    headers: Vec<String>,
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn decode_hex(hex: &str) -> Result<Vec<u8>, String> {
    if !hex.len().is_multiple_of(2) {
        return Err("odd-length hex payload".into());
    }
    hex.as_bytes()
        .chunks_exact(2)
        .map(|p| {
            let hi = (p[0] as char).to_digit(16).ok_or("invalid hex")?;
            let lo = (p[1] as char).to_digit(16).ok_or("invalid hex")?;
            Ok(((hi << 4) | lo) as u8)
        })
        .collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let request: Request = serde_json::from_reader(io::stdin().lock())?;
    if request.skip_typecheck && !request.dev {
        return Err("skipping type checking requires a development build".into());
    }
    if let Some(package) = exact_js_ts_build::other_declaration(&request.packages) {
        return Err(format!("this program was built with another declaration of {package}").into());
    }
    let mode = if request.dev {
        BuildMode::Development {
            skip_typecheck: request.skip_typecheck,
        }
    } else {
        BuildMode::Release
    };
    let req = BuildRequest {
        app_dir: &request.app_dir,
        entry_file: "app.ts",
        contract_dts: &request.contract_dts,
        expected_sources: &request.sources,
        dep_root: request.dep_root.as_deref(),
        grants: Default::default(),
        mode,
    };
    let env = PublicEnv::for_app(request.settings, request.contract_reads)
        .with_omitted_exports(&request.omitted_exports);
    let env = if request.system_locale {
        env.with_system_locale()
    } else {
        env
    };
    let reserved = request.reserved.as_ref().map(|r| Reservations {
        auth: r.auth.clone(),
        headers: r.headers.iter().cloned().collect(),
    });
    let result = if request.source_map {
        native_product_with_map(&req, &env, request.actor)
            .map(|(product, map)| (product, Some(map)))
    } else if request.actor && request.actor_native {
        actor_product(&req, &env, &request.actor_sources, reserved.as_ref())
            .map(|product| (product, None))
    } else if request.actor {
        native_product(&req, &env, true).map(|product| (product, None))
    } else if request.stateless_native {
        let direct = match &request.direct_hex {
            Some(hex) => {
                let bytes = decode_hex(hex)?;
                let trailer = DirectTrailer::decode(&bytes)
                    .ok_or("invalid direct_hex metadata in exact-ts-build request")?;
                Some(DirectSurface {
                    tables: trailer.tables,
                    functions: trailer.functions,
                })
            }
            None => None,
        };
        stateless_product_with_direct(&req, &env, reserved.as_ref(), direct.as_ref())
            .map(|product| (product, None))
    } else {
        native_product(&req, &env, false).map(|product| (product, None))
    }
    .map(|((bundle, manifest, ibc), map)| {
        let mut parts = vec![bundle, Some(manifest), Some(encode_hex(&ibc))];
        parts.extend(map.map(Some));
        parts
    });
    serde_json::to_writer(io::stdout().lock(), &result)?;
    Ok(())
}
