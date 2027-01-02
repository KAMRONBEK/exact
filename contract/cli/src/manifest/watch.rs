//! The watch entry: the app's own live plan for Apple Watch, rooted at a component the author
//! writes for the wrist, in its own file. Not a widget: it keeps state, resources, timers and
//! handlers. @ref LLP 1126.002 D4, LLP 1126 D10.
use super::auth::valid_secret;
use super::Manifest;
use exact_data_seam::grants;
use serde_json::Value;
use std::collections::BTreeSet;

/// The names under `watch.sync.secrets`: kept-secret names, each once.
fn sync_secrets(names: &Value) -> Result<Vec<String>, String> {
    let error = "watch.sync.secrets must list kept-secret names, each once";
    let mut secrets = Vec::new();
    let mut seen = BTreeSet::new();
    for name in names.as_array().filter(|v| !v.is_empty()).ok_or(error)? {
        let name = name.as_str().filter(|n| valid_secret(n)).ok_or(error)?;
        if !seen.insert(name) {
            return Err(error.into());
        }
        secrets.push(name.to_owned());
    }
    Ok(secrets)
}

/// Its key in the envelope's `plans` map and its file, `plans/watch.plan`.
pub const WATCH_KIND: &str = "watch";

/// A watch entry's declaration.
#[derive(Debug, Clone, PartialEq)]
pub struct WatchEntry {
    /// The entry's Contract file, beside `app.contract`.
    pub source: String,
    /// Root component of the watch plan: the first component of `source`.
    pub component: String,
    /// Whether a user can install the watch app without its iPhone app.
    pub independent: bool,
    /// The root `persist` states that the phone sends to the watch.
    pub sync: Vec<String>,
    /// Root persisted states owned by the watch.
    pub watch_state: Vec<String>,
    /// The `secret.keep` names of `app.ts` that the phone shares with the watch (LLP 1126.002 D8).
    pub secrets: Vec<String>,
}

impl WatchEntry {
    /// Whether either entry sends persisted state.
    pub fn syncs(&self) -> bool {
        !self.sync.is_empty() || !self.watch_state.is_empty()
    }
}

impl Manifest {
    /// The label below the phone's bundle ID, validated by `watch`.
    pub fn watch_bundle_id_suffix(&self) -> &str {
        self.json["watch"]["bundleIdSuffix"]
            .as_str()
            .unwrap_or("watchkitapp")
    }

    /// The simulator host's identifier can differ from the one in app.json.
    pub fn watch_bundle_id(&self, phone: &str) -> String {
        format!("{phone}.{}", self.watch_bundle_id_suffix())
    }

    /// Read `watch`, whose kind is unique with every widget and activity.
    pub fn watch(&self) -> Result<Option<WatchEntry>, String> {
        let Some(value) = self.json.get("watch") else {
            return Ok(None);
        };
        let object = value.as_object().ok_or("watch must be an object")?;
        if let Some(key) = object.keys().find(|k| {
            ![
                "source",
                "component",
                "independent",
                "sync",
                "bundleIdSuffix",
            ]
            .contains(&k.as_str())
        }) {
            return Err(format!("watch.{key} is unknown; remove it"));
        }
        if let Some(value) = object.get("bundleIdSuffix") {
            let valid = value.as_str().is_some_and(|s| {
                !s.is_empty()
                    && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    && !s.eq_ignore_ascii_case("share")
                    && !s.eq_ignore_ascii_case("widgets")
            });
            if !valid {
                return Err("Use ASCII letters, digits or hyphens for watch.bundleIdSuffix, without a leading dot. The names share and widgets are reserved.".into());
            }
        }
        let independent = match object.get("independent") {
            Some(Value::Bool(value)) => *value,
            Some(_) => return Err("watch.independent must be true or false".into()),
            None => true,
        };
        let component = object
            .get("component")
            .and_then(Value::as_str)
            .filter(|v| exact_plan::entry_identifier(v))
            .ok_or("watch.component must be an identifier")?
            .to_owned();
        let source = object
            .get("source")
            .and_then(Value::as_str)
            .filter(|v| {
                v.strip_suffix(".contract").is_some_and(|stem| {
                    !stem.is_empty() && stem.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                })
            })
            .ok_or("watch.source must name a `.contract` file beside app.contract, such as `watch.contract`")?
            .to_owned();
        let mut sync = Vec::new();
        let mut watch_state = Vec::new();
        let mut secrets = Vec::new();
        if let Some(value) = object.get("sync") {
            let error = "watch.sync must list each state once under state or watchState and each kept secret once under secrets";
            let lists = value.as_object().filter(|v| !v.is_empty()).ok_or(error)?;
            let mut seen = BTreeSet::new();
            for (key, names) in lists {
                if key == "secrets" {
                    secrets = sync_secrets(names)?;
                    continue;
                }
                let target = match key.as_str() {
                    "state" => &mut sync,
                    "watchState" => &mut watch_state,
                    _ => return Err(error.into()),
                };
                for name in names.as_array().filter(|v| !v.is_empty()).ok_or(error)? {
                    let name = name.as_str().ok_or(error)?;
                    if !exact_plan::entry_identifier(name)
                        && !(name.starts_with('_')
                            && exact_plan::entry_identifier(&format!("a{name}")))
                        || !seen.insert(name)
                    {
                        return Err(error.into());
                    }
                    target.push(name.to_owned());
                }
            }
        }
        let taken = self
            .widgets()?
            .iter()
            .map(|w| w.kind.clone())
            .chain(self.live_activities()?.iter().map(|a| a.kind.clone()))
            .any(|kind| kind.eq_ignore_ascii_case(WATCH_KIND));
        if taken {
            return Err(format!("a widget or activity has the kind `{WATCH_KIND}`, which names the watch entry's plan; rename it"));
        }
        Ok(Some(WatchEntry {
            source,
            component,
            independent,
            sync,
            watch_state,
            secrets,
        }))
    }

    /// A build cannot honor this list until the phone can send secrets.
    pub fn admit_watch_build(&self) -> Result<(), String> {
        if let Some(names) = self.json.pointer("/watch/sync/secrets") {
            sync_secrets(names)?;
            return Err(Self::WATCH_SECRETS_UNAVAILABLE.into());
        }
        Ok(())
    }

    /// Build plans, linked apps and development hosts share this refusal.
    pub const WATCH_SECRETS_UNAVAILABLE: &str = "The phone cannot send secrets to the watch yet. Remove watch.sync.secrets from app.json to build.";

    /// A plain name gives the watch no presence policy (LLP 1126.002 D8).
    pub fn admit_watch_secrets(names: &[String], kept: &[String]) -> Result<(), String> {
        let lines = kept
            .iter()
            .filter(|line| line.split_whitespace().next() == Some("secret.keep"))
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n");
        let grants =
            grants::parse(&lines).map_err(|why| format!("app.ts grants: {}", why.join("; ")))?;
        for name in names {
            if !grants.secrets().any(|kept| kept == name) {
                return Err(format!("watch.sync.secrets names `{name}`, which app.ts does not keep. Add `secret.keep {name}` to its grants or remove the name."));
            }
            if grants.presence().any(|(protected, _)| protected == name) {
                return Err(format!("The plain name `{name}` in watch.sync.secrets would let the watch open the copy without the phone's presence check. Remove `{name}` from watch.sync.secrets."));
            }
        }
        Ok(())
    }

    /// The manifest for a widget, an activity or the watch page. The system draws those, and only
    /// the app's own window has the routes that a share or a push opens.
    pub(crate) fn outside_window(&self) -> Self {
        let mut manifest = self.clone();
        if let Some(keys) = manifest.json.as_object_mut() {
            for key in ["renderer", "share_target", "quiet_push_when_shown"] {
                keys.remove(key);
            }
        }
        manifest
    }

    /// State sync and background tasks each need the iPhone app's delegate. The sender is
    /// linked with the core, which an app with a collection does not have.
    pub fn admit_watch_sync(&self, collection: bool) -> Result<(), String> {
        let syncs = self.watch()?.is_some_and(|watch| watch.syncs());
        if syncs && collection {
            return Err("An app with a collection cannot sync state with its watch app; remove watch.sync from app.json".into());
        }
        let tasks = self.json["background_tasks"].as_array();
        if syncs && tasks.is_some_and(|tasks| !tasks.is_empty()) {
            return Err(
                "An app cannot link both background_tasks and watch.sync; remove one from app.json"
                    .into(),
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manifest(json: Value) -> Manifest {
        Manifest {
            json,
            id: "com.example.app".into(),
            name: "App".into(),
            declared: true,
        }
    }

    #[test]
    fn reads_the_entry() {
        let entry =
            manifest(json!({"watch": {"source": "watch.contract", "component": "AppWatch"}}))
                .watch();
        assert_eq!(
            entry,
            Ok(Some(WatchEntry {
                source: "watch.contract".into(),
                component: "AppWatch".into(),
                independent: true,
                sync: Vec::new(),
                watch_state: Vec::new(),
                secrets: Vec::new(),
            }))
        );
        let outbound = json!({"source": "watch.contract", "component": "AppWatch", "sync": {"state": ["routine", "_day-goal"]}});
        let entry = manifest(json!({ "watch": outbound })).watch().unwrap();
        assert_eq!(entry.unwrap().sync, ["routine", "_day-goal"]);
        let watch = synced(json!({"watchState":["_5kPace"]}));
        assert_eq!(
            manifest(json!({"watch":watch}))
                .watch()
                .unwrap()
                .unwrap()
                .watch_state,
            ["_5kPace"]
        );
        assert_eq!(manifest(json!({})).watch(), Ok(None));
    }

    fn synced(sync: Value) -> Value {
        json!({"source": "watch.contract", "component": "AppWatch", "sync": sync})
    }

    #[test]
    fn the_watch_suffix_keeps_the_companion_under_its_phone_id() {
        let check = |suffix: Value| {
            manifest(json!({"watch": {"source": "watch.contract", "component": "AppWatch", "bundleIdSuffix": suffix}})).watch()
        };
        assert!(check(json!("watch")).is_ok());
        for invalid in [
            json!(null),
            json!(1),
            json!(""),
            json!(".watch"),
            json!("a/b"),
            json!("bad_id"),
            json!("widgets"),
            json!("Share"),
        ] {
            let error = check(invalid).unwrap_err();
            assert!(error.contains("watch.bundleIdSuffix"), "{error}");
        }
    }

    #[test]
    fn refuses_what_it_cannot_compile() {
        for (watch, said) in [
            (
                json!({"source": "watch.contract", "component": "AppWatch", "families": []}),
                "watch.families is unknown",
            ),
            (
                json!({"source": "watch.contract"}),
                "watch.component must be an identifier",
            ),
            (
                json!({"source": "../watch.contract", "component": "AppWatch"}),
                "watch.source must name",
            ),
            (
                json!({"source": "watch.txt", "component": "AppWatch"}),
                "watch.source must name",
            ),
            (json!(["watch.contract"]), "watch must be an object"),
            (
                json!({"source": "watch.contract", "component": "AppWatch", "independent": "false"}),
                "watch.independent must be true or false",
            ),
            (
                synced(json!({"state":["a"],"watchState":["a"]})),
                "watch.sync must list",
            ),
            (synced(json!(["routine"])), "watch.sync must list"),
            (synced(json!({"state": []})), "watch.sync must list"),
            (synced(json!({"state": ["a", "a"]})), "watch.sync must list"),
            (synced(json!({"state": [1]})), "watch.sync must list"),
            (synced(json!({"state": ["a\"b"]})), "watch.sync must list"),
            (synced(json!({"state": ["2goal"]})), "watch.sync must list"),
            (synced(json!({"state": ["a"], "every": 5})), "secrets"),
        ] {
            let err = manifest(json!({ "watch": watch })).watch().unwrap_err();
            assert!(err.contains(said), "{err}");
        }
    }

    #[test]
    fn reads_the_shared_secrets() {
        let watch =
            synced(json!({"state": ["routine"], "secrets": ["totp.entries", "backup-key"]}));
        let entry = manifest(json!({ "watch": watch }))
            .watch()
            .unwrap()
            .unwrap();
        assert_eq!(entry.secrets, ["totp.entries", "backup-key"]);
        assert_eq!(entry.sync, ["routine"]);
        let only = synced(json!({"secrets": ["totp.entries"]}));
        let phone = manifest(json!({ "watch": only, "background_tasks": [{"id":"refresh"}] }));
        phone.admit_watch_sync(false).unwrap();
        let entry = phone.watch().unwrap().unwrap();
        assert!(!entry.syncs());
        for invalid in [
            json!({"secrets": []}),
            json!({"secrets": "totp.entries"}),
            json!({"secrets": ["a", "a"]}),
            json!({"secrets": [""]}),
            json!({"secrets": ["two words"]}),
            json!({"secrets": [1]}),
        ] {
            let err = manifest(json!({ "watch": synced(invalid) }))
                .watch()
                .unwrap_err();
            assert!(err.contains("watch.sync.secrets must list"), "{err}");
        }
    }

    #[test]
    fn shares_only_kept_secrets_without_presence() {
        let names = |list: &[&str]| list.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let kept = names(&[
            "clock",
            "secret.keep totp.entries",
            "secret.keep face user-presence",
        ]);
        assert_eq!(
            Manifest::admit_watch_secrets(&names(&["totp.entries"]), &kept),
            Ok(())
        );
        assert_eq!(Manifest::admit_watch_secrets(&[], &[]), Ok(()));
        let err = Manifest::admit_watch_secrets(&names(&["backup"]), &kept).unwrap_err();
        assert!(
            err.contains("`backup`, which app.ts does not keep"),
            "{err}"
        );
        let err = Manifest::admit_watch_secrets(&names(&["totp.entries"]), &[]).unwrap_err();
        assert!(err.contains("does not keep"), "{err}");
        let err = Manifest::admit_watch_secrets(&names(&["face"]), &kept).unwrap_err();
        assert!(err.contains("without the phone's presence check"), "{err}");
    }

    #[test]
    fn its_kind_is_unique_with_widgets_and_activities() {
        let app = json!({
            "watch": {"source": "watch.contract", "component": "AppWatch"},
            "live_activities": [{"kind": "Watch", "component": "A", "state": "S", "preview": {}}],
        });
        assert!(manifest(app)
            .watch()
            .unwrap_err()
            .contains("names the watch entry's plan"));
    }
}
