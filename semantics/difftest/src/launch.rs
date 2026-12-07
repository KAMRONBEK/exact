//! Fixed launch dates and zones, resolved by the same Date and Intl APIs as the driver,
//! and web package binding and effective web grants from `host/web-js/module.mjs`.

use exact_runner::time::{Launch, Place, WallTime};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub(crate) fn facts(epoch: Option<&str>, zone: Option<&str>) -> Result<Launch, String> {
    type Cache = BTreeMap<(String, String), Result<Launch, String>>;
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    if epoch.is_none() && zone.is_none() {
        return Ok(Launch::default());
    }
    let key = (
        epoch.unwrap_or("0").to_string(),
        zone.unwrap_or("UTC").to_string(),
    );
    let mut cache = CACHE.get_or_init(Default::default).lock().unwrap();
    cache
        .entry(key.clone())
        .or_insert_with(|| resolve(&key.0, &key.1))
        .clone()
}

fn resolve(epoch: &str, zone: &str) -> Result<Launch, String> {
    let output = std::process::Command::new(std::env::var_os("BUN").unwrap_or_else(|| "bun".into()))
        .args(["-e", r#"
const [epoch, zone] = process.argv.slice(1);
const ms = /^\d+$/.test(epoch) ? Number(epoch) : Date.parse(epoch);
if (!Number.isSafeInteger(ms) || ms < 0) throw new Error('invalid fixed epoch');
const parts = new Intl.DateTimeFormat('en-US', {timeZone: zone, timeZoneName: 'longOffset'}).formatToParts(ms);
const offset = parts.find(p => p.type === 'timeZoneName').value;
const m = /^GMT([+-])(\d\d):(\d\d)$/.exec(offset);
if (!m && offset !== 'GMT') throw new Error('unsupported UTC offset: ' + offset);
console.log(JSON.stringify([ms, m ? (m[1] === '-' ? -1 : 1) * (Number(m[2]) * 60 + Number(m[3])) : 0]));
"#, epoch, zone])
        .output().map_err(|e| format!("launch facts need Bun: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().into());
    }
    let [epoch_at_zero, utc_offset]: [f64; 2] =
        serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())?;
    Ok(Launch {
        time: Some(WallTime {
            epoch_at_zero,
            utc_offset,
        }),
        place: Some(Place {
            time_zone: zone.into(),
            ..Place::default()
        }),
        ..Launch::default()
    })
}

/// Resolve the owning app directory for a verified `.contract` entry.
fn app_dir_for(file: &Path) -> PathBuf {
    debug_assert!(file.is_absolute());
    if let Some(app) = std::env::var_os("EXACT_APP_DIR")
        .filter(|v| !v.is_empty())
        .and_then(|v| PathBuf::from(v).canonicalize().ok())
        .filter(|a| file.starts_with(a))
    {
        return app;
    }
    let dir = file.parent().unwrap_or(Path::new("."));
    ["app.json", "app.contract", "app.ts"]
        .into_iter()
        .find_map(|m| dir.ancestors().find(|a| a.join(m).is_file()))
        .unwrap_or(dir)
        .to_path_buf()
}

/// Lazy, cached web-builder queries for an app directory: effective web
/// grants (`None`) and per-package web implementation binding (`Some((ext, pkg))`).
pub(crate) struct WebApp {
    dir: PathBuf,
    cache: Mutex<BTreeMap<(String, String), Result<String, String>>>,
}

impl WebApp {
    pub(crate) fn for_file(file: &Path) -> Self {
        Self {
            dir: app_dir_for(file),
            cache: Mutex::default(),
        }
    }

    pub(crate) fn query(&self, ext_pkg: Option<(&str, &str)>) -> Result<String, String> {
        let (ext, key) = ext_pkg.unwrap_or(("", ""));
        if key.is_empty()
            && !["app.ts", "app.json", "web"]
                .iter()
                .any(|p| self.dir.join(p).exists())
        {
            return Ok(String::new());
        }
        let mut cache = self.cache.lock().unwrap();
        cache
            .entry((ext.to_owned(), key.to_owned()))
            .or_insert_with(|| probe_web(&self.dir, ext, key))
            .clone()
    }
}

fn probe_web(dir: &Path, ext: &str, pkg: &str) -> Result<String, String> {
    let out = std::process::Command::new(crate::js::bun())
        .current_dir(contract::root::sdk_root())
        .args(["host/web-js/module.mjs", "--web-probe"])
        .arg(dir)
        .args([ext, pkg])
        .output()
        .map_err(|e| format!("Bun is required: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(if err.is_empty() {
            format!("web probe exited with {}", out.status)
        } else {
            err
        });
    }
    let line = out
        .stdout
        .trim_ascii_end()
        .rsplit(|&b| b == b'\n')
        .next()
        .unwrap_or(&[]);
    if !pkg.is_empty() {
        let bound: bool = serde_json::from_slice(line).map_err(|e| e.to_string())?;
        return Ok(if bound { "true".into() } else { String::new() });
    }
    let mut lines = std::collections::BTreeSet::new();
    for (label, spec) in
        serde_json::from_slice::<Vec<(String, String)>>(line).map_err(|e| e.to_string())?
    {
        lines.extend(
            exact_runner::grants::normalize_web(&spec)
                .map_err(|e| format!("grant-parse: {label}: {e}"))?,
        );
    }
    Ok(lines.into_iter().collect::<Vec<_>>().join("\n"))
}

#[cfg(test)]
mod tests {
    use super::app_dir_for;

    #[test]
    fn app_dir_prefers_manifest_or_root_contract_over_nested_app_ts() {
        let base = std::env::temp_dir().join(format!("difftest-launch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let frames = base.join("frames");
        std::fs::create_dir_all(&frames).unwrap();
        let entry = frames.join("login.contract");
        std::fs::write(&entry, "").unwrap();
        std::fs::write(frames.join("app.ts"), "").unwrap();

        // Without an ancestor manifest or root Contract, falls back to bare `app.ts`.
        assert_eq!(app_dir_for(&entry), frames);

        // Owning `app.json` takes precedence over helper `frames/app.ts` and `frames/app.contract`.
        let frame_app = frames.join("app.contract");
        std::fs::write(&frame_app, "").unwrap();
        assert_eq!(app_dir_for(&frame_app), frames);
        std::fs::write(base.join("app.json"), "{}").unwrap();
        assert_eq!(app_dir_for(&entry), base);
        assert_eq!(app_dir_for(&frame_app), base);
        std::fs::remove_file(base.join("app.json")).unwrap();
        std::fs::remove_file(&frame_app).unwrap();

        // Owning `app.contract` also takes precedence over helper `frames/app.ts`.
        std::fs::write(base.join("app.contract"), "").unwrap();
        assert_eq!(app_dir_for(&entry), base);

        let _ = std::fs::remove_dir_all(&base);
    }
}
