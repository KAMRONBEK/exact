//! Which declared pictures an app keeps between launches (LLP 1162.003 D3).
use super::{presenter, App, Provider};
use exact_core_plan::picture_cache;
use exact_plan::Plan;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PictureCache {
    /// The state that names the signed-in account. A window that signs in itself has none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub account: String,
    pub sources: Vec<String>,
}

impl PictureCache {
    pub fn read(host: &serde_json::Value) -> Result<Option<Box<Self>>, String> {
        host.get("pictureCache")
            .map(|value| Box::<Self>::deserialize(value).map_err(|e| format!("pictureCache: {e}")))
            .transpose()
    }

    pub fn check(&self, plan: &Plan) -> Result<(), String> {
        picture_cache::check(plan, &self.account, &self.sources).map(drop)
    }

    /// [`Self::check`] for a window that signs in. [`account::Account::plan`] has read the headers.
    #[cfg(feature = "account")]
    pub(super) fn check_signed(&self, plan: &Plan) -> Result<(), String> {
        if !self.account.is_empty() {
            return Err("Remove pictureCache.account. An app with `auth` keeps the pictures of the account that signs in.".into());
        }
        for (source, fetch) in picture_cache::sources(plan, &self.sources)? {
            let mut headers = plan.fetch_parts(fetch.headers);
            if !headers.any(|(_, value)| value.contains("{secret:")) {
                return Err(format!("In `{source}`, send auth.secret in `Authorization`, or remove it from pictureCache.sources."));
            }
        }
        Ok(())
    }
}

impl App {
    /// Whether the window of `presenter` can keep what `cache` names.
    pub(super) fn keeps(
        &self,
        cache: &PictureCache,
        plan: &Plan,
        presenter: Provider,
    ) -> Result<(), String> {
        #[cfg(feature = "account")]
        if let Some(super::Payload::Account(account)) = &self.payload {
            #[cfg(feature = "app-code")]
            let compiled = self.app_code.is_some();
            #[cfg(not(feature = "app-code"))]
            let compiled = false;
            if compiled || account.is_linked() {
                return Err(presenter::PICTURES_REFUSAL.into());
            }
            return cache.check_signed(plan);
        }
        cache.check(plan)?;
        if presenter.requests() {
            return Ok(());
        }
        Err(presenter::PICTURES_REFUSAL.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"source thumb(id: string, token: string) -> Image:
  url "https://example.com/{id}"
  header "Authorization" "Bearer {token}"

component App:
  state userId = "one"
  state number = 1
  resource cover = thumb("a", "demo")
  view:
    image cover.src alt="Cover"
"#;

    #[test]
    fn picture_cache_requires_an_account_and_a_header_only_credential() {
        let plan = contract::compile(GOOD).unwrap();
        let mut policy = PictureCache {
            account: "userId".into(),
            sources: vec!["thumb".into()],
        };
        policy.check(&plan).unwrap();
        for source in [
            GOOD.replace("com/{id}", "com/{id}?token={token}"),
            GOOD.replace("Authorization", "X-Token"),
            GOOD.replace("Bearer ", "Basic "),
        ] {
            let plan = contract::compile(&source).unwrap();
            assert!(policy.check(&plan).unwrap_err().contains("Authorization"));
        }
        for name in ["missing", "number"] {
            policy.account = name.into();
            assert!(policy.check(&plan).unwrap_err().contains("account"));
        }
        policy.account = "userId".into();
        policy.sources = vec!["missing".into()];
        assert!(policy.check(&plan).unwrap_err().contains("missing"));
        policy.sources.clear();
        assert!(policy.check(&plan).unwrap_err().contains("sources"));
    }

    /// Each of these once chose a window without the store.
    #[test]
    fn a_window_with_requests_keeps_pictures_whatever_else_it_does() {
        use crate::{MotionWindow, Provider};
        let root = tempfile::tempdir().unwrap();
        let manifest = r#"{"app":{"id":"org.example.photos","name":"Photos"},"host":{"linux":{"pictureCache":{"account":"userId","sources":["thumb"]}}}}"#;
        std::fs::write(root.path().join("app.json"), manifest).unwrap();
        let source = |head: &str, state: &str, view: &str| {
            GOOD.replace(
                "component App:\n",
                &format!("{head}component App:\n{state}"),
            )
            .replace("    image", "    column:\n      image")
                + view
        };
        let size = "type Size = { width: number }\n";
        let post =
            "source like() -> bool:\n  url \"https://example.com/like\"\n  method \"POST\"\n";
        let act = |line: &str| format!("  action go:\n    {line}\n");
        let sends = "  mutation liked as shape bool\n".to_owned() + &act("send liked = like()");
        let press = "      button \"Go\" press=go\n";
        for (head, state, view, provider) in [
            ("", String::new(), "", Provider::Reads),
            (post, sends, press, Provider::Sends),
            (
                size,
                "  resource size = exactViewport() as shape Size\n".into(),
                "      text `${size.width}`\n",
                Provider::ReadsCommands,
            ),
            (
                "",
                act("number = 2"),
                "      column contextmenu=go\n        text \"Menu\"\n",
                Provider::ReadsCommands,
            ),
            (
                "",
                String::new(),
                "      column opacity=(number == 1 ? 1 : 0) transition=\"opacity 200ms\"\n        text \"Fades\"\n",
                Provider::MotionWindow(MotionWindow::Reads),
            ),
            #[cfg(feature = "web-links")]
            (
                "",
                act("openURL(\"https://help.example/\")"),
                press,
                Provider::ReadsCommands,
            ),
        ] {
            let mut plan = contract::compile(&source(head, &state, view)).unwrap();
            plan.app_id = "org.example.photos".into();
            let app = crate::describe(root.path(), &plan, false)
                .unwrap_or_else(|e| panic!("{provider:?}: {e}"));
            assert_eq!(app.provider(&plan), provider);
            assert!(crate::keeps_pictures(&app), "{provider:?}");
        }
        let plan = contract::compile(GOOD).unwrap();
        let mut app = crate::describe(root.path(), &plan, false).unwrap();
        app.world = Some(crate::World::ChronoBounce);
        let refusal = crate::admit::<false, true>(&mut app, &plan).unwrap_err();
        assert!(refusal == crate::presenter::PICTURES_REFUSAL);
    }
}
