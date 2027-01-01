//! What `host.<name>.pictureCache` in `app.json` may name (LLP 1162.003 D3). Every host that keeps
//! pictures asks the same.
use exact_plan::{FetchesRow, Plan, SlotsId, TypeKind};

/// The root state that names the signed-in account, once each of `names` can be kept for it.
pub fn check(plan: &Plan, account: &str, names: &[String]) -> Result<SlotsId, String> {
    let slot = plan.slots.iter().position(|slot| {
        slot.owner.is_none()
            && plan.str(slot.name) == account
            && plan.type_(slot.ty).kind == TypeKind::String
    });
    let Some(slot) = slot else {
        return Err(format!("Set pictureCache.account to a string state of the root component. Clear it on sign-out. No such state is named `{account}`."));
    };
    for (source, fetch) in sources(plan, names)? {
        if !sends_only_bearer(plan, fetch) {
            return Err(format!("In `{source}`, pass the token only in `header \"Authorization\" \"Bearer {{token}}\"`. pictureCache also allows a fixed Accept header."));
        }
    }
    Ok(SlotsId(slot as u32))
}

/// An account partition fills the bearer header from the signed-in account.
pub fn check_partition(plan: &Plan, names: &[String], secret: &str) -> Result<(), String> {
    let key = format!("secret:{secret}");
    for (name, fetch) in sources(plan, names)? {
        if !bearer_header(plan, fetch, |parameter| parameter == key) {
            return Err(format!("In `{name}`, send the account credential in `header \"Authorization\" \"Bearer {{{key}}}\"`. pictureCache also allows a fixed Accept header."));
        }
    }
    Ok(())
}

/// Whether the token of a request is a parameter that appears in its `Authorization` alone, so that
/// the URL and the account say which picture it is.
fn sends_only_bearer(plan: &Plan, fetch: &FetchesRow) -> bool {
    bearer_header(plan, fetch, |name| !name.contains(':'))
}

fn bearer_header(plan: &Plan, fetch: &FetchesRow, accepts: impl Fn(&str) -> bool) -> bool {
    let mut bearer = false;
    for (key, value) in plan.fetch_parts(fetch.headers) {
        if key.eq_ignore_ascii_case("accept") && !value.contains('{') {
            continue;
        }
        let parameter = value
            .strip_prefix("Bearer {")
            .and_then(|v| v.strip_suffix('}'));
        bearer = !bearer
            && key.eq_ignore_ascii_case("authorization")
            && parameter.is_some_and(|name| {
                !name.is_empty()
                    && !name.contains(['{', '}'])
                    && accepts(name)
                    && !plan.str(fetch.url).contains(&format!("{{{name}}}"))
            });
        if !bearer {
            break;
        }
    }
    bearer
}

/// The declared sources that `names` lists, each of which answers an `Image`.
pub fn sources<'a>(
    plan: &'a Plan,
    names: &'a [String],
) -> Result<Vec<(&'a str, &'a FetchesRow)>, String> {
    if names.is_empty() {
        return Err(
            "List the sources to keep in pictureCache.sources, or remove pictureCache.".into(),
        );
    }
    let named = names.iter().map(|source| {
        let fetch = plan.fetch_named(source).filter(|f| plan.answers_picture(f));
        fetch.map(|fetch| (source.as_str(), fetch)).ok_or_else(|| format!("Remove `{source}` from pictureCache.sources. It needs a declared source that answers Image."))
    });
    named.collect()
}
