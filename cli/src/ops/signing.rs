//! Offline delivery commands (LLP 1172.014 E5).
#[path = "../../../tools/signing.rs"]
pub(super) mod signer;

use exact_diag::{ids, Diagnostic};
use exact_op::{Outcome, Request};
use serde_json::json;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

fn offline(request: &Request, run: impl FnOnce(&Path, u64) -> signer::Result<Outcome>) -> Outcome {
    let input = Path::new(request.target.as_deref().unwrap());
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(Into::into)
        .and_then(|now| run(input, now.as_secs()))
        .unwrap_or_else(|error| {
            Outcome::refused(vec![Diagnostic::new(ids::SIGN_REFUSED, error.to_string())
                .lost("Nothing was published. Check the output directory before retrying.")
                .fix(super::help::step(request.verb, "Review the signing inputs"))])
        })
}

pub fn keys(request: &Request) -> Outcome {
    offline(request, |config, now| {
        let dir = Path::new(request.string("out").unwrap());
        signer::keys(
            &request.cwd.join(dir),
            &request.cwd.join(config),
            now,
            request.flag("signed-head"),
        )?;
        let path = dir.join("delivery.json");
        Ok(Outcome {
            result: json!({"bootstrap": path}),
            text: format!(
                "Copy {} into the app. Keep the keys private and root.pk8 offline.",
                path.display()
            ),
            ..Outcome::default()
        })
    })
}

/// Needs files alone, so the root key can stay on a machine without a network.
pub fn renew(request: &Request) -> Outcome {
    offline(request, |bootstrap, now| {
        let dir = Path::new(request.string("keys").unwrap());
        let change = signer::roots::Change {
            signed_head: request.flag("signed-head"),
            root_key: request.flag("new-root-key"),
            release_keys: request.flag("new-release-keys"),
        };
        let done = signer::roots::renew(
            &request.cwd.join(dir),
            &request.cwd.join(bootstrap),
            change,
            now,
        )?;
        let version = done.version;
        let files: Vec<_> = done
            .release_files
            .iter()
            .map(|path| path.display().to_string())
            .collect();
        let mut text = format!(
            "Root {version} is valid for 90 days. Copy the new delivery.json from the keys folder into the app. Copy these files from there to the release keys folder that signs updates, and leave its sequence file alone: {}. Then publish a release, which takes installed apps to this root. Back up roots.json.",
            files.join(", ")
        );
        if request.flag("new-root-key") {
            text.push_str(&format!(
                " Keep root.{version}.pk8 offline. It signs the next renewal."
            ));
        }
        if let Some(oldest) = done.oldest {
            text.push_str(&format!(
                " Apps with a root before {oldest} can no longer follow. Give them a new binary."
            ));
        }
        if let Some(last) = done.forgotten {
            text.push_str(&format!(
                " roots.json reached its size limit and no longer lists root {last} or any before it. They have run out, and no release leads on from them."
            ));
        }
        Ok(Outcome {
            result: json!({"bootstrap": "delivery.json", "root_version": version, "release_files": files}),
            text,
            ..Outcome::default()
        })
    })
}

/// Warns about the newest roots of the releases just handled. After a renewal the delivery.json in
/// the app's source can hold a later one. A release that is not `signed` yet will use that root.
pub(super) fn root_warning(
    request: &Request,
    roots: &[String],
    signed: bool,
) -> Option<Diagnostic> {
    let path = contract::delivery_file(&request.cwd);
    let source = app_root(&path);
    let file = path.file_name()?.to_str()?;
    let keys = request.string("keys").map(|keys| request.cwd.join(keys));
    let mut newest = Vec::new();
    for text in roots {
        let (_, root) = exact_trust::parse_root(text.as_bytes()).ok()?;
        let later = source.as_ref().filter(|(_, other)| {
            (&other.domain, &other.channel) == (&root.domain, &root.channel)
                && other.version > root.version
        });
        let Some((next, other)) = later else {
            newest.push(root);
            continue;
        };
        let (held, later) = (root.version, other.version);
        let follows = signer::roots::Roots::follows(keys.as_deref(), text, next);
        let remedy = if request.verb == "sign" {
            "Copy every file listed by `exact keys renew` into the folder named by --keys, including roots.json and any new private release keys from --new-release-keys. Keep the sequence file. Sign again with a higher sequence and the manifest in a new output folder."
        } else if follows {
            "Sign the release again with the newest roots.json."
        } else {
            "Name the folder with the newest roots.json in --keys."
        };
        let (message, fix) = if !follows {
            (format!("The app's {file} has root {later}, and no signatures were found that lead to it from root {held} of this release. {remedy} If {file} belongs to another app, restore the file for this app."), (request.verb, "Show the options"))
        } else if signed {
            (format!("This release is signed under root {held}, and the app's {file} has root {later}. {remedy}"), ("sign", "Review the signing inputs"))
        } else {
            newest.push(other.clone());
            continue;
        };
        return Some(
            Diagnostic::new(ids::CHECK_WARNING, message)
                .actual(file)
                .fix(super::help::step(fix.0, fix.1)),
        );
    }
    expiry_warning(newest.iter().min_by_key(|root| root.expires_at)?)
}

/// Warns of a root that has run out or has less than 30 days left.
pub(super) fn expiry_warning(root: &exact_trust::RootMetadata) -> Option<Diagnostic> {
    let path = contract::delivery_file(Path::new(""));
    let file = path.to_str()?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    let notice = signer::roots::notice(root, now, file)?;
    Some(
        Diagnostic::new(ids::CHECK_WARNING, notice)
            .actual(file)
            .fix(super::help::step(
                "keys renew",
                "Show how to renew the root",
            )),
    )
}

pub(super) fn archive_warning(root: &exact_trust::RootMetadata) -> Option<Diagnostic> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    let when = signer::roots::expiry(root, now)?;
    let date = super::feedback::session::format_utc_rfc3339(root.expires_at);
    let message = format!(
        "Root {} in this archive {when} ({date}). Check the published release for a newer root before renewing. Apps that already took a newer root can keep updating. Renewal leaves the archive unchanged.",
        root.version
    );
    Some(
        Diagnostic::new(ids::CHECK_WARNING, message)
            .actual("delivery.json")
            .fix(super::help::step("push", "Review the release options")),
    )
}

pub(super) fn source_warning(app: &Path) -> Option<Diagnostic> {
    expiry_warning(&app_root(&contract::delivery_file(app))?.1)
}

/// The root in the delivery.json of the app's source.
fn app_root(file: &Path) -> Option<(String, exact_trust::RootMetadata)> {
    let bytes = std::fs::read(file).ok()?;
    let (app, root) = exact_delivery::DeliveryBootstrap::parse_for_launch(&bytes).ok()?;
    Some((app.root_text, root))
}

pub fn sign(request: &Request) -> Outcome {
    offline(request, |manifest, now| {
        let sequence = request.integer("sequence").unwrap() as u64;
        let root = signer::sign(
            &request.cwd.join(request.string("keys").unwrap()),
            &request.path("bootstrap").unwrap(),
            &request.cwd.join(manifest),
            request.string("sha256").unwrap(),
            sequence,
            request.string("commit").unwrap(),
            now,
        )?;
        let path = manifest.with_file_name("update.json");
        Ok(Outcome {
            result: json!({"update": path, "sequence": sequence}),
            text: format!("Signed sequence {sequence} in {}.", path.display()),
            findings: root_warning(request, &[root], true).into_iter().collect(),
            ..Outcome::default()
        })
    })
}
