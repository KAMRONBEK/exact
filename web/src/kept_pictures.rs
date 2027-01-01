//! `host.web.pictureCache`: the pictures that a page keeps between rows and visits
//! (LLP 1162.003 D4).
use crate::{events::Template, plan::Plan, resource::quote};
use exact_plan::SlotsId;
use std::sync::Arc;

pub(crate) const FIX: &str = "Correct `host.web.pictureCache` in app.json, or remove it";

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(remote = "SlotsId")]
struct Account(u32);

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct KeptPictures {
    /// The root state that names the signed-in account.
    #[serde(with = "Account")]
    pub account: SlotsId,
    sources: Vec<String>,
}

pub(crate) fn read(
    manifest: &serde_json::Value,
    plan: &exact_plan::Plan,
) -> Result<Option<Arc<KeptPictures>>, String> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Declared {
        account: String,
        sources: Vec<String>,
    }
    let Some(raw) = manifest.pointer("/host/web/pictureCache") else {
        return Ok(None);
    };
    let Declared { account, sources } =
        serde::Deserialize::deserialize(raw).map_err(|why| format!("pictureCache: {why}"))?;
    if manifest["app"]["id"].as_str().is_none_or(str::is_empty) {
        return Err("Set a unique app.id in app.json for pictureCache.".into());
    }
    let account = exact_core_plan::picture_cache::check(plan, &account, &sources)?;
    Ok(Some(Arc::new(KeptPictures { account, sources })))
}

impl KeptPictures {
    /// The part of a request of `fetch` that names its source in the store.
    pub(crate) fn mark(&self, plan: &Plan, fetch: &exact_plan::FetchesRow) -> String {
        let kept = self.sources.iter().find(|name| {
            plan.fetch_named(name)
                .is_some_and(|f| f.source == fetch.source)
        });
        kept.map_or_else(String::new, |name| format!("kept:{},", quote(name)))
    }

    /// Puts the store before the `release` of a turn, where each request that leaves can ask it.
    pub(crate) fn link(&self, plan: &Plan, turn: &mut String) -> Result<(), String> {
        let slots = crate::resource::slots(plan);
        let account = slots.iter().position(|id| *id == self.account.0);
        let account = account.ok_or("Reach the account of the kept pictures")?;
        let name = format!(
            "exact:pictures:v1:{}",
            plan.facts.app_id.as_deref().unwrap_or_default()
        );
        let script = crate::control_emission::select_template(
            include_str!("kept-pictures.js"),
            "refresh",
            crate::routes::requests::refreshable(plan),
        );
        let script = crate::events::compact_script(&script);
        let script = script.replace("/*account*/", &account.to_string());
        turn.before(
            "function release(){",
            &format!("const PICTURE_STORE={};{script}\n", quote(&name)),
        )?;
        turn.after("function release(){", "observeAccount();")?;
        turn.before("/*request.send*/", "if(entry.request.kept)askStore(entry);")?;
        Ok(())
    }
}

/// Lets the reply of the transport bring the picture's bytes, and the response that may be kept.
pub(crate) fn carry(transport: &mut String) -> Result<(), String> {
    transport.patch_all(&[
        (
            "src=URL.createObjectURL(new Blob(",
            "src=URL.createObjectURL(response.picture=new Blob(",
        ),
        (
            "picture:src,kind:'Decode'",
            "response,picture:src,kind:'Decode'",
        ),
        ("picture:src,body:JSON", "response,picture:src,body:JSON"),
    ])
}

#[cfg(test)]
mod tests {
    use super::read;
    use serde_json::json;

    #[test]
    fn a_page_keeps_only_what_an_account_and_a_bearer_header_tell_apart() {
        let source = r#"source thumb(id: string, token: string) -> Image:
  url "https://example.com/{id}"
  header "Authorization" "Bearer {token}"

component App:
  state userId = "one"
  resource cover = thumb("a", "demo")
  view:
    image cover.src alt="Cover"
"#;
        let plan = contract::compile(source).unwrap();
        let in_url = contract::compile(&source.replace("{id}", "{id}?key={token}")).unwrap();
        let app = |id: &str, account: &str, name: &str| {
            let cache = json!({ "account": account, "sources": [name] });
            json!({ "app": { "id": id }, "host": { "web": { "pictureCache": cache } } })
        };
        let kept = read(&app("a.b", "userId", "thumb"), &plan);
        assert!(kept.unwrap().is_some());
        assert!(read(&json!({}), &plan).unwrap().is_none());
        for (manifest, plan, word) in [
            (app("", "userId", "thumb"), &plan, "app.id"),
            (app("a.b", "other", "thumb"), &plan, "`other`"),
            (app("a.b", "userId", "cover"), &plan, "`cover`"),
            (app("a.b", "userId", "thumb"), &in_url, "Authorization"),
        ] {
            let why = read(&manifest, plan).err().expect(word);
            assert!(why.contains(word), "{why}");
        }
    }
}
