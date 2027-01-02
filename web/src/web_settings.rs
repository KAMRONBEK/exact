//! Standalone web pages persist root slots under the app ID or a declared settings key.
use super::{slot_decoder, Census, Plan};
use crate::control_emission::optional;
use crate::resource::quote;
use crate::routes::select_template;
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroU32,
};

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Settings {
    #[serde(default)]
    namespace: String,
    version: NonZeroU32,
    slots: BTreeMap<String, Slot>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Slot {
    #[serde(default)]
    from: Vec<Legacy>,
    #[serde(default)]
    scope: Scope,
}

#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Scope {
    #[default]
    Origin,
    Window,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Legacy {
    key: String,
    #[serde(default)]
    path: Vec<String>,
}

/// Use the same keys and slot types as the page that will restore the settings.
pub struct TestSettings {
    pub plan: Box<exact_plan::Plan>,
    pub aliases: Vec<(String, String)>,
    /// The `auth.web` of the published manifest.
    pub(crate) auth: Option<contract::WebAuth>,
    /// The resources that `event_streams` of the published manifest names.
    pub streams: Vec<String>,
    pub(crate) app_id: String,
    pub(crate) settings: Option<Settings>,
}

/// Where a page of app `id` keeps the root slot `name` without a declared settings key.
pub(crate) fn key(id: Option<&str>, name: &str) -> String {
    prefix(id.unwrap_or_default()) + name
}

fn prefix(id: &str) -> String {
    format!("exact:persist:v1:{id}:")
}

impl TestSettings {
    /// The name, method and URL of each account source. The page asks for its session even if
    /// the app names no account source for it.
    pub fn accounts(&self) -> impl Iterator<Item = (&'static str, &'static str, &str)> {
        self.auth
            .iter()
            .flat_map(crate::admission::auth::operations)
    }

    /// The page keeps persisted values under the signed-in account's own keys.
    pub fn account(&self) -> bool {
        crate::admission::auth::declared(&self.plan)
    }

    /// The storage key, and whether it belongs to the window. The limits are the page's own
    /// (`web-settings.js`).
    pub fn destination(&self, name: &str, text: &str) -> Result<(String, bool), &'static str> {
        if let Some((key, slot)) = self.settings.as_ref().and_then(|s| s.named(name)) {
            if text.len() > 16_384 {
                return Err("exceeds the 16,384 bytes that the page keeps for a web setting");
            }
            return Ok((key, matches!(slot.scope, Scope::Window)));
        }
        if super::restored(&self.plan).contains(name) {
            return Ok((key(Some(&self.app_id), name), true));
        }
        if text.encode_utf16().count() > 65_536 {
            return Err("exceeds the 65,536 UTF-16 code units that the page saves");
        }
        Ok((key(Some(&self.app_id), name), false))
    }
}

pub(crate) fn runtime(
    plan: &Plan,
    persisted: &[(usize, u32)],
    census: &Census,
) -> Result<String, String> {
    let settings = census.settings.as_ref();
    let account = crate::admission::auth::declared(plan);
    let mut plain = 0;
    let mut windows = 0;
    let mut restored = 0;
    let mut has_imports = false;
    let mut records = false;
    let mut rows = Vec::with_capacity(persisted.len());
    for &(index, id) in persisted {
        let slot = &plan.slots[id as usize];
        let name = plan.str(slot.name);
        let shape = exact_plan_observe::record_shape(plan, slot.ty);
        records |= shape.is_some();
        let decode = slot_decoder(plan, slot.ty, shape.as_deref())
            .ok_or_else(|| format!("persisted slot {name} has unsupported static-web type"))?;
        let shaped = shape.as_deref().map(quote).unwrap_or_default();
        if census.restored.contains(name) {
            windows += 1;
            restored += 1;
            let name = quote(name);
            rows.push(format!("[{index},PERSIST_PRE+{name},{decode},[],1]"));
            continue;
        }
        let Some((key, choice)) = settings.and_then(|s| s.named(name)) else {
            plain += 1;
            let end = optional(shape.is_some(), || format!(",,,{shaped}"));
            rows.push(format!(
                "[{index},PERSIST_PRE+{},{decode}{end}]",
                quote(name)
            ));
            continue;
        };
        let window = if matches!(choice.scope, Scope::Window) {
            windows += 1;
            "1"
        } else {
            ""
        };
        let end = optional(shape.is_some() || !window.is_empty(), || {
            format!(",{window},{shaped}")
        });
        let imports: Vec<_> = choice.from.iter().map(|s| (&s.key, &s.path)).collect();
        has_imports |= !imports.is_empty();
        let imports =
            crate::sanitize::escape_inline_script(&serde_json::to_string(&imports).unwrap());
        let key = quote(&key);
        rows.push(format!("[{index},{key},{decode},{imports}{end}]"));
    }
    let prefix = optional(plain + restored > 0, || {
        // A publication reads what the one before it kept.
        let prefix = prefix(census.app_id.as_deref().unwrap_or_default());
        format!("PERSIST_PRE={},", quote(&prefix))
    });
    // A legacy value has no confirmed owner.
    let script = select_template(include_str!("web-settings.js"), "tab", restored > 0);
    let script = select_template(&script, "account", account);
    let script = select_template(&script, "record", records);
    let forgets = crate::commands::selected(plan).forgets;
    let script = select_template(&script, "forget", forgets);
    let script = select_template(&script, "legacy", has_imports && !account);
    // The router of an app with guards hears of a `reset` itself.
    let hears = plan.facts.route_options.restored.is_some() && plan.route_guards.is_empty();
    let script = select_template(&script, "hears", restored > 0 && hears);
    let fences = crate::web_persist::fences(plan);
    let script = select_template(&script, "fences", fences);
    let views = census.data_regions && !plan.route_guards.is_empty();
    let script = select_template(&script, "views", views);
    let script = select_template(&script, "window", windows > 0);
    // A `reset` gives a restored state its declared value again.
    let initial = windows < rows.len() || restored > 0;
    let script = select_template(&script, "initial", initial);
    let script = select_template(&script, "settings", plain < rows.len());
    let script = select_template(&script, "shares", fences);
    let script = select_template(&script, "origin", windows < rows.len());
    // It holds the others, so it comes last.
    let script = select_template(&script, "forgets", forgets);
    let script = crate::events::compact_script(&script);
    let reader = optional(records, || {
        crate::events::compact_script(include_str!("web-persist-record.js"))
    });
    Ok(format!(
        "const {prefix}PERSIST_SLOTS=[{}];\n{reader}{script}",
        rows.join(",")
    ))
}

/// The slots that only one tab knows.
pub(crate) fn window_slots(plan: &Plan, census: &Census) -> BTreeSet<u32> {
    let slots = plan.slots.iter().enumerate();
    let window = slots.filter(|(_, slot)| {
        let name = plan.str(slot.name);
        let choice = census.settings.as_ref().and_then(|s| s.slots.get(name));
        slot.owner.is_none()
            && (census.restored.contains(name)
                || choice.is_some_and(|c| matches!(c.scope, Scope::Window)))
    });
    window.map(|(id, _)| id as u32).collect()
}

impl Settings {
    fn named(&self, name: &str) -> Option<(String, &Slot)> {
        let slot = self.slots.get(name)?;
        let key = format!("exact:settings:{}:{}:{name}", self.namespace, self.version);
        Some((key, slot))
    }

    pub(crate) fn read(
        manifest: &Value,
        plan: &Plan,
        restored: &BTreeSet<String>,
    ) -> Result<Option<Self>, String> {
        let Some(raw) = manifest.get("web_settings") else {
            return Ok(None);
        };
        let mut settings: Self =
            serde_json::from_value(raw.clone()).map_err(|why| format!("web_settings: {why}"))?;
        if raw.get("namespace").is_none() {
            settings.namespace = manifest["app"]["id"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
        }
        if settings.namespace.is_empty()
            || !settings
                .namespace
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            return Err(
                "web_settings.namespace needs letters, digits, dots, hyphens or underscores".into(),
            );
        }
        if settings.slots.is_empty() {
            return Err("web_settings.slots needs at least one root persisted state".into());
        }
        for (name, slot) in &settings.slots {
            // A dial's key is the one that the script in the head reads.
            if name.starts_with(contract_syntax::scope::DIAL_SLOT)
                || restored.contains(name)
                || !plan
                    .slots
                    .iter()
                    .any(|s| s.persist && s.owner.is_none() && plan.str(s.name) == name)
            {
                return Err(format!(
                    "web_settings.slots.{name} must name a root state declared persist"
                ));
            }
            if slot
                .from
                .iter()
                .any(|s| s.key.is_empty() || s.key.starts_with("exact:settings:"))
            {
                return Err(format!("web_settings.slots.{name}.from needs a named legacy key outside the stable settings namespace"));
            }
        }
        Ok(Some(settings))
    }
}
