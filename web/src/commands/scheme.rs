//! `setScheme`: the kept choice, the head that applies it before the first paint, and the turn that
//! sets it.
use super::selected;
use crate::events::Template;
use crate::plan::Plan;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct SchemeCookie {
    pub name: String,
    pub path: Option<String>,
}

pub(crate) fn route_prefix(plan: &Plan) -> Option<String> {
    let mut patterns = plan
        .routes
        .iter()
        .filter(|row| !row.notfound)
        .map(|row| plan.str(row.pattern).split('/').skip(1));
    let first = patterns.next()?;
    let mut prefix = first
        .take_while(|segment| !segment.is_empty() && !segment.starts_with(':'))
        .collect::<Vec<_>>();
    for pattern in patterns {
        let shared = prefix
            .iter()
            .copied()
            .zip(pattern)
            .take_while(|(left, right)| left == right)
            .count();
        prefix.truncate(shared);
    }
    Some(exact_route::canonical(&format!("/{}", prefix.join("/"))))
}

pub(crate) fn scheme_path(plan: &Plan) -> Result<Option<String>, String> {
    let Some(path) = route_prefix(plan) else {
        return Ok(None);
    };
    if path.contains(';') {
        return Err("setScheme needs an app base path without a cookie attribute delimiter".into());
    }
    Ok(Some(path))
}

pub(crate) fn scheme_head(cookie: Option<&SchemeCookie>) -> String {
    cookie.map_or_else(String::new, |cookie| {
        let name = crate::sanitize::escape_inline_script(&cookie.name);
        format!(
            "<style>html{{color-scheme:light dark}}</style><script>(()=>{{try{{const v=document.cookie.match(/(?:^|; ){name}=(light|dark|system)(?:;|$)/)?.[1];if(v&&v!=='system')document.documentElement.style.colorScheme=v;}}catch(error){{console.error('Cannot read the kept scheme',error);}}}})();</script>"
        )
    })
}

pub(crate) fn scheme_turn(
    plan: &Plan,
    mut template: String,
    cookie: Option<&SchemeCookie>,
) -> Result<String, String> {
    let enabled = selected(plan).scheme;
    let cold = plan.facts.cold_region.is_some();
    if cold && enabled {
        template.patch(
            "/*scheme.release*/return verdict='Accepted';",
            "verdict='Accepted';/*scheme.release*/return verdict;",
        )?;
    }
    for (marker, code) in [
        (
            "/*scheme.begin*/",
            "const previousScheme=schemeNext;schemeNext=undefined;",
        ),
        (
            "/*scheme.release*/",
            if plan.facts.route_blur.get() {
                "if(routeBlur.field)schemeNext??=previousScheme;else releaseScheme(previousScheme);"
            } else {
                "releaseScheme(previousScheme);"
            },
        ),
        ("/*scheme.abort*/", "schemeNext=previousScheme;"),
    ] {
        template.patch(marker, if enabled { code } else { "" })?;
    }
    if !enabled {
        return Ok(template);
    }
    let cookie = cookie.ok_or("setScheme needs the app's document and its scheme cookie")?;
    let key = crate::resource::quote(&format!("{}=", cookie.name));
    let path = cookie.path.as_deref().map_or_else(
        || r"(location.pathname.replace(/(?:\/index\.html|\/)$/,'')||'/')".into(),
        crate::resource::quote,
    );
    Ok(format!(
        "const schemeCookie={key},schemePath={path};{}{template}",
        include_str!("../scheme.js")
    ))
}
