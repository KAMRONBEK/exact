//! The watch entry: the app's own live plan for Apple Watch, rooted at a component the author
//! writes for the wrist, in its own file. Not a widget: it keeps state, resources, timers and
//! handlers. @ref LLP 1126.002 D4, LLP 1126 D10.
use super::Manifest;
use serde_json::Value;
use std::collections::BTreeSet;

/// Its key in the envelope's `plans` map and its file, `plans/watch.plan`.
pub const WATCH_KIND: &str = "watch";

/// A watch entry's declaration.
#[derive(Debug, Clone, PartialEq)]
pub struct WatchEntry {
    /// The entry's Contract file, beside `app.contract`.
    pub source: String,
    /// Root component of the watch plan: the first component of `source`.
    pub component: String,
    /// The root `persist` states that the phone sends to the watch.
    pub sync: Vec<String>,
}

impl Manifest {
    /// Read `watch`, whose kind is unique with every widget and activity.
    pub fn watch(&self) -> Result<Option<WatchEntry>, String> {
        let Some(value) = self.json.get("watch") else {
            return Ok(None);
        };
        let object = value.as_object().ok_or("watch must be an object")?;
        if let Some(key) = object
            .keys()
            .find(|k| !["source", "component", "sync"].contains(&k.as_str()))
        {
            return Err(format!("watch.{key} is unknown; remove it"));
        }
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
        let sync = match object.get("sync") {
            None => Vec::new(),
            Some(sync) => sync
                .as_object()
                .filter(|sync| sync.len() == 1)
                .and_then(|sync| sync.get("state")?.as_array())
                .and_then(|names| {
                    let names: Vec<_> = names
                        .iter()
                        .map(|name| {
                            let name = name.as_str()?;
                            let word = name.trim_start_matches('_');
                            exact_plan::entry_identifier(word).then(|| name.to_owned())
                        })
                        .collect::<Option<_>>()?;
                    let distinct: BTreeSet<_> = names.iter().collect();
                    (!names.is_empty() && distinct.len() == names.len()).then_some(names)
                })
                .ok_or(
                    "watch.sync must list each state once, such as `{\"state\": [\"routine\"]}`",
                )?,
        };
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
            sync,
        }))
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
                sync: Vec::new(),
            }))
        );
        let synced = json!({"source": "watch.contract", "component": "AppWatch", "sync": {"state": ["routine", "_day-goal"]}});
        let entry = manifest(json!({ "watch": synced })).watch().unwrap();
        assert_eq!(entry.unwrap().sync, ["routine", "_day-goal"]);
        assert_eq!(manifest(json!({})).watch(), Ok(None));
    }

    fn synced(sync: Value) -> Value {
        json!({"source": "watch.contract", "component": "AppWatch", "sync": sync})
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
            (synced(json!(["routine"])), "watch.sync must list"),
            (synced(json!({"state": []})), "watch.sync must list"),
            (synced(json!({"state": ["a", "a"]})), "watch.sync must list"),
            (synced(json!({"state": [1]})), "watch.sync must list"),
            (synced(json!({"state": ["a\"b"]})), "watch.sync must list"),
            (synced(json!({"state": ["2goal"]})), "watch.sync must list"),
            (
                synced(json!({"state": ["a"], "every": 5})),
                "watch.sync must list",
            ),
        ] {
            let err = manifest(json!({ "watch": watch })).watch().unwrap_err();
            assert!(err.contains(said), "{err}");
        }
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
