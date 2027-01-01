//! Cargo entry point for the same signer as exact keys and exact sign.
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
mod signing;

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
fn main() -> signing::Result<()> {
    use signing::{keys, roots, sign};
    use std::path::Path;
    use std::time::{SystemTime, UNIX_EPOCH};

    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    match args.as_slice() {
        [op, dir, config] if op == "keys" => keys(Path::new(dir), Path::new(config), now, false),
        [op, dir, bootstrap] if op == "renew" => {
            roots::renew(Path::new(dir), Path::new(bootstrap), Default::default(), now).map(drop)
        }
        [op, dir, bootstrap, manifest, digest, seq, commit] if op == "sign" => {
            sign(Path::new(dir), Path::new(bootstrap), Path::new(manifest), digest, Some(seq.parse()?), commit, now).map(drop)
        }
        _ => Err("Use keys NEW_DIRECTORY CONFIG.json, renew DIRECTORY delivery.json or sign RELEASE_DIRECTORY delivery.json manifest.json SHA256 SEQUENCE COMMIT".into()),
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn main() -> Result<(), &'static str> {
    Err("Run the delivery signer on macOS, Linux or Windows.")
}
