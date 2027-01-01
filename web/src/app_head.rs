//! Local head entries use the same asset checks, fingerprints and cache as images.
use super::{hashed_path, Collected};
use crate::plan::Plan;
use exact_diag::Diagnostic;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

fn same_origin_path(path: &str) -> bool {
    path.starts_with('/')
        && !path.starts_with("//")
        && !path.contains('\\')
        && !path.chars().any(char::is_control)
}

fn strings(input: &Value, keys: &[&str]) -> Map<String, Value> {
    keys.iter()
        .filter_map(|&key| Some((key.into(), input[key].as_str()?.into())))
        .collect()
}

fn share_target(
    plan: &Plan,
    target: &Value,
    warnings: &mut Vec<Diagnostic>,
) -> Result<Value, String> {
    let action = target["action"]
        .as_str()
        .filter(|path| same_origin_path(path))
        .ok_or("share_target.action needs a same-origin path")?;
    // Only the compiled table knows which paths pages= publishes.
    if plan.route_pattern(action).is_none() {
        return Err(format!(
            "Set share_target.action to a published route. No page matches {action:?}"
        ));
    }
    let params = strings(&target["params"], &["title", "text", "url"]);
    if params.is_empty() {
        return Err("Name a title, text or url field in share_target.params".into());
    }
    for (i, name) in params.values().enumerate() {
        if params.values().take(i).any(|other| name == other) {
            return Err("Use distinct names for the fields in share_target.params".into());
        }
    }
    let reduced = target["method"] == "POST"
        || target["params"].get("files").is_some()
        || target["enctype"] == "multipart/form-data";
    let reduced = reduced.then_some("The static site receives share_target text fields as GET query parameters. It cannot receive POST requests or files.");
    let unhandled = target.get("handle").map(|_| "share_target.handle has no effect on the web. The browser opens the action route with the shared text.");
    for why in reduced.into_iter().chain(unhandled) {
        let mut warning = Diagnostic::new(crate::diagnostic::SHARE_TARGET, why);
        warning.doc = "web/REFERENCE.md#refusals".into();
        warnings.push(warning);
    }
    Ok(json!({
        "action": action,
        "method": "GET",
        "enctype": "application/x-www-form-urlencoded",
        "params": params,
    }))
}

#[derive(Default)]
pub(crate) struct SiteHead {
    module: bool,
    map: Option<(String, SiteMap)>,
    needs_policy: bool,
    pub(crate) scroll_padding: bool,
}

// Imported rules and substitutions can supply a percentage from another sheet.
pub(super) fn scroll_padding(css: &str) -> bool {
    css.contains("@import")
        || css.split("scroll-padding").skip(1).any(|tail| {
            let value = tail.split([';', '}']).next().unwrap_or_default();
            value.contains('%') || value.contains("var(")
        })
}

impl SiteHead {
    pub fn moves_map(&self) -> bool {
        self.module || self.map.is_some()
    }

    pub fn check_screens(&self) -> Result<(), String> {
        if self.needs_policy {
            return Err("For server-driven screens, host.web.head takes scripts only as files, such as {\"script\": {\"src\": \"assets/setup.js\", \"defer\": true}}. Remove other scripts, styles and stylesheets, and host.web.csp".into());
        }
        Ok(())
    }

    // Firefox before 162 reads only one import map, and none after a module script. Keep the
    // site's position and attributes, unless `preview`, the head of a preview's module script,
    // comes before it. Let the normal document scan hash the merged text.
    pub fn combine(
        &self,
        bytes: &mut Vec<u8>,
        range: std::ops::Range<usize>,
        head: &str,
        preview: Option<&str>,
    ) -> Result<(), String> {
        let mut html = String::from_utf8(std::mem::take(bytes)).map_err(|e| e.to_string())?;
        let markup: String = html.drain(range).collect();
        let at = html.find(head).ok_or("Missing site head")?;
        let first = match preview {
            Some(preview) => Some(html.find(preview).ok_or("Missing preview head")?),
            None => None,
        };
        if let Some((tag, site)) = &self.map {
            let body = markup
                .strip_prefix(r#"<script type="importmap">"#)
                .and_then(|s| s.strip_suffix("</script>"))
                .ok_or("Missing route import map")?;
            let mut map: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
            map["imports"]
                .as_object_mut()
                .ok_or("Missing route imports")?
                .extend(site.imports.clone());
            if !site.scopes.is_empty() {
                map["scopes"] = json!(site.scopes);
            }
            let start = at + head.find(tag).ok_or("Missing site import map")?;
            let text = tag.find('>').unwrap() + 1;
            let merged = map.to_string().replace('<', "\\u003C");
            html.replace_range(start..start + tag.len(), "");
            html.insert_str(
                first.unwrap_or(start),
                &format!("{}{merged}</script>", &tag[..text]),
            );
        } else {
            html.insert_str(first.unwrap_or(at), &markup);
        }
        *bytes = html.into_bytes();
        Ok(())
    }
}

#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
struct SiteMap {
    imports: Map<String, Value>,
    scopes: std::collections::BTreeMap<String, Map<String, Value>>,
}

impl SiteMap {
    fn parse(text: &str) -> Result<Self, String> {
        if !text.trim_start().starts_with('{') {
            return Err("Use a JSON object for importmap text".into());
        }
        let map: Self = serde_json::from_str(text).map_err(|_| {
            "Use an import map object with imports and scopes. Exact supplies module integrity"
        })?;
        for imports in std::iter::once(&map.imports).chain(map.scopes.values()) {
            if let Some(key) = imports.keys().find(|k| k.starts_with("regions/")) {
                return Err(format!(
                    "Remove {key:?}. Exact reserves regions/ for route modules"
                ));
            }
        }
        Ok(map)
    }
}

fn entry(
    row: &Value,
    site: &mut SiteHead,
    sources: &mut crate::chunk_api::HeadSources,
    mut asset: impl FnMut(&str, &[&str]) -> Result<String, String>,
) -> Result<String, String> {
    let (tag, values) = row
        .as_object()
        .filter(|o| o.len() == 1)
        .and_then(|o| o.iter().next())
        .ok_or("Use one tag per entry")?;
    let tag = tag.as_str();
    if !matches!(tag, "script" | "style" | "link" | "meta") {
        return Err("Use script, style, link or meta".into());
    }
    let mut attrs = Map::new();
    for (name, value) in values.as_object().ok_or("Use an object of attributes")? {
        if name == "text" {
            continue;
        }
        let key = name.to_ascii_lowercase();
        if key.is_empty()
            || !key.bytes().enumerate().all(|(i, b)| {
                b.is_ascii_alphabetic()
                    || b"_:".contains(&b)
                    || i > 0 && (b.is_ascii_digit() || b".-".contains(&b))
            })
            || attrs.contains_key(&key)
        {
            return Err(format!("Use a valid, unique attribute name for {key:?}"));
        }
        if !value.is_string() && value != true {
            return Err(format!("Use a string or true for {name}"));
        }
        attrs.insert(key, value.clone());
    }
    let folded = |key: &str| {
        attrs
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
    };
    let kind = folded("type");
    let rel = folded("rel");
    let has = |word| rel.split_ascii_whitespace().any(|token| token == word);
    let name = folded("name");
    let property = folded("property");
    let social = [&property, &name]
        .iter()
        .any(|s| s.starts_with("og:") || s.starts_with("twitter:"));
    let reserved = attrs.contains_key("charset")
        || matches!(name.as_str(), "charset" | "viewport")
        || name.starts_with("exact-");
    if tag == "meta" && attrs.contains_key("http-equiv") {
        return Err("Remove meta http-equiv. Exact writes the policy and a second policy can only narrow it. Use host.web.csp".into());
    }
    let owner = match tag {
        "meta" if reserved => Some("the web build"),
        "meta" if name == "description" => Some("Contract head.description"),
        "meta" if name == "robots" => Some("Contract head.robots"),
        "meta" if name == "theme-color" => Some("app.json theme_color"),
        "meta" if name == "color-scheme" => Some("app.json userInterfaceStyle"),
        "meta" if social => Some("Contract head.title, head.description and head.image"),
        "link" if has("canonical") => Some("Contract head.canonical"),
        "link" if has("icon") => Some("app.json icons"),
        "link" if has("manifest") => Some("app.json icons and start_url"),
        "script" | "link" if kind.starts_with("application/vnd.exact.") => Some("the web build"),
        _ => None,
    };
    if let Some(owner) = owner {
        return Err(format!("Exact writes this {tag}. Leave it to {owner}"));
    }
    let data = matches!(kind.as_str(), "application/json" | "application/ld+json");
    // The policy of a server-driven screen has `script-src 'self'`, which covers a local script.
    let local = attrs
        .get("src")
        .and_then(Value::as_str)
        .is_some_and(|src| super::local_asset(src).is_some());
    site.needs_policy |= match tag {
        "script" => data || !local,
        "link" => has("stylesheet"),
        _ => tag == "style",
    };
    let text = values.get("text");
    if tag == "script" {
        if kind == "importmap" && (site.module || site.map.is_some() || attrs.contains_key("src")) {
            return Err("Put one inline importmap with text before every module script".into());
        }
        site.module |= kind == "module";
        if kind == "importmap" {
            attrs.insert("type".into(), "importmap".into());
        }
        if text.is_some() && attrs.contains_key("src") {
            return Err("Give a script either src or text".into());
        }
        if !data {
            sources.scripts();
        }
    }
    let resource = match tag {
        "script" => Some("src"),
        "link" if has("stylesheet") => Some("href"),
        _ => None,
    };
    if let Some(key) = resource {
        if let Some(value) = attrs.get_mut(key) {
            let path = value.as_str().unwrap_or_default();
            if let Some((local, suffix)) = super::local_asset(path) {
                let extensions: &[&str] = if tag == "script" {
                    &[".js", ".mjs"]
                } else {
                    &[".css"]
                };
                *value = (asset(local, extensions)? + suffix).into();
            } else {
                let origin = url::Url::parse(path)
                    .ok()
                    .filter(|url| {
                        matches!(url.scheme(), "http" | "https")
                            && url.username().is_empty()
                            && url.password().is_none()
                    })
                    .ok_or_else(|| {
                        format!("Use an assets/ path or an absolute HTTP(S) URL for {key}")
                    })?
                    .origin()
                    .ascii_serialization();
                if tag == "script" {
                    sources.add("script-src", &origin)?;
                } else {
                    site.scroll_padding = true;
                }
            }
        }
    }
    let mut html = format!("<{tag}");
    for (key, value) in attrs {
        html.push(' ');
        html.push_str(&key);
        if let Some(s) = value.as_str() {
            html.push_str(&format!(r#"="{}""#, crate::sanitize::escape(s)));
        }
    }
    html.push('>');
    let start = html.len();
    if let Some(value) = text {
        match (tag, value) {
            ("script", Value::Array(_) | Value::Object(_)) => {
                html.push_str(&value.to_string().replace('<', "\\u003C"))
            }
            ("script" | "style", Value::String(s)) => {
                let lower = s.to_ascii_lowercase();
                site.scroll_padding |= tag == "style" && scroll_padding(&lower);
                if s.contains("<!--")
                    || lower.contains("</script")
                    || tag == "style" && lower.contains("</style")
                    || s.contains('\0')
                {
                    return Err(format!("Escape the opening < of comments and closing tags in {tag}.text and remove null characters"));
                }
                html.push_str(&s.replace("\r\n", "\n").replace('\r', "\n"));
            }
            _ => return Err("Use text only for a script or style. Only script takes JSON".into()),
        }
    }
    if matches!(tag, "script" | "style") {
        html.push_str(&format!("</{tag}>"));
    }
    if tag == "script" && kind == "importmap" {
        let map = SiteMap::parse(&html[start..html.len() - "</script>".len()])?;
        site.map = Some((html.clone(), map));
    }
    Ok(html)
}

pub(super) fn emit(
    plan: &Plan,
    m: &Value,
    site: &mut Collected,
    mut add: impl FnMut(&mut Collected, &str) -> Result<(), String>,
) -> Result<(), String> {
    let mut local_padding = false;
    let mut url = |path: &str, suffixes: &[&str]| {
        let path = path.strip_prefix('/').unwrap_or(path);
        if !path.starts_with("assets/")
            || !path
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
            || !suffixes.iter().any(|suffix| path.ends_with(suffix))
        {
            return Err(format!(
                "Web head asset {path:?} needs a local assets/ path of type {}",
                suffixes.join(", ")
            ));
        }
        add(site, path)?;
        let file = &site.fingerprints[path];
        local_padding |= file.scroll_padding;
        Ok(format!("/{}", file.published_path()))
    };
    let web = &m["host"]["web"];
    let mut sources = crate::chunk_api::HeadSources::default();
    let mut config = SiteHead {
        needs_policy: web.get("csp").is_some(),
        ..Default::default()
    };
    let mut entries = String::new();
    if let Some(head) = web.get("head") {
        for (i, row) in head
            .as_array()
            .ok_or("host.web.head needs an array")?
            .iter()
            .enumerate()
        {
            entries.push_str(
                &entry(row, &mut config, &mut sources, &mut url)
                    .map_err(|why| format!("host.web.head[{i}]: {why}"))?,
            );
        }
    }
    let mut html = String::new();
    let mut icons = Vec::new();
    for icon in m["icons"].as_array().into_iter().flatten() {
        let src = url(
            icon["src"].as_str().unwrap_or_default(),
            &[".png", ".svg", ".ico", ".webp"],
        )?;
        if icons.is_empty() {
            html.push_str(&format!(r#"<link rel="icon" href="{src}">"#));
        }
        let mut item = strings(icon, &["sizes", "type", "purpose"]);
        item.insert("src".into(), src.into());
        icons.push(Value::Object(item));
    }
    sources.configure(web)?;
    config.scroll_padding |= local_padding;
    site.site_head = config;
    site.head_sources = sources;
    site.head = html;
    let target = m.get("share_target");
    if m["share_target"]["claim"] == "acknowledged" {
        return Err("Remove share_target.claim for the web. The browser opens the action route without an inbox.".into());
    }
    let Some(start) = m["start_url"].as_str().filter(|_| !icons.is_empty()) else {
        site.head.push_str(&entries);
        return match target {
            Some(_) => Err("To publish share_target, set start_url and supply icons".into()),
            None => Ok(()),
        };
    };
    if !same_origin_path(start) {
        return Err("start_url needs a same-origin path".into());
    }
    let mut public = strings(
        m,
        &[
            "id",
            "name",
            "short_name",
            "display",
            "start_url",
            "theme_color",
            "background_color",
        ],
    );
    public.insert("icons".into(), icons.into());
    if let Some(mode) = m["launch_handler"]["client_mode"].as_str() {
        public.insert("launch_handler".into(), json!({"client_mode":mode}));
    }
    if let Some(target) = target {
        let share = share_target(plan, target, &mut site.warnings)?;
        public.insert("share_target".into(), share);
    }
    let bytes = serde_json::to_vec(&public).unwrap();
    let digest = format!("{:x}", Sha256::digest(&bytes));
    let path = hashed_path("assets/app.webmanifest", &digest);
    site.head
        .push_str(&format!(r#"<link rel="manifest" href="/{path}">"#));
    site.head.push_str(&entries);
    site.files.insert(path, bytes);
    Ok(())
}
