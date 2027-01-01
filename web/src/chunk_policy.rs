//! Digests and per-document CSP for a static publication.
use crate::events::Template;
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine,
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// A chunk's SHA-256 in unpadded base64url: its file name, and after `sha256-` its import
/// map `integrity`, so each map entry repeats text the document already holds.
pub fn digest(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(bytes))
}

/// The SHA-256 of an inline script in standard base64, as the policy names it.
pub fn inline_digest(bytes: &[u8]) -> String {
    STANDARD.encode(Sha256::digest(bytes))
}

/// The bodies of a finished document's scripts that the browser runs or reads as its import
/// map, in order, and `None` for a script that it loads from a file. Comments and the text of
/// raw-text elements are passed whole and attribute values are read quoted, so no markup inside
/// them is taken for a tag.
pub(super) fn page_scripts(html: &str) -> Result<Vec<Option<&str>>, String> {
    const RAW: [&str; 8] = [
        "script", "style", "textarea", "title", "noscript", "iframe", "xmp", "noembed",
    ];
    let lower = html.to_ascii_lowercase();
    let (mut scripts, mut at) = (Vec::new(), 0);
    while let Some(open) = lower[at..].find('<').map(|i| at + i + 1) {
        let rest = &lower[open..];
        if rest.starts_with("!--") {
            at = open + rest.find("-->").ok_or("A comment is not closed")? + 3;
            continue;
        }
        at = open;
        if !rest.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!') {
            continue;
        }
        let tag = &rest[..crate::sanitize::tag_end(rest).ok_or("A tag is not closed")?];
        let (name, attributes) = tag.split_at(tag.find(char::is_whitespace).unwrap_or(tag.len()));
        at = open + tag.len() + 1;
        if !RAW.contains(&name) {
            continue;
        }
        let close = at
            + lower[at..]
                .find(&format!("</{name}"))
                .ok_or("An element is not closed")?;
        let mut attrs = attributes.trim_start();
        let (mut data, mut linked) = (false, false);
        while name == "script" && !attrs.is_empty() {
            let end = attrs
                .find(|c: char| c == '=' || c.is_ascii_whitespace())
                .unwrap_or(attrs.len());
            let (key, rest) = attrs.split_at(end);
            linked |= key == "src";
            attrs = rest.trim_start();
            if let Some(value) = attrs.strip_prefix('=') {
                let quote = value.chars().next().ok_or("Missing attribute value")?;
                let (value, rest) = value[quote.len_utf8()..]
                    .split_once(quote)
                    .ok_or("Unquoted attribute")?;
                data |= key == "type"
                    && matches!(value.trim(), "application/json" | "application/ld+json");
                attrs = rest.trim_start();
            }
        }
        if name == "script" && !data {
            scripts.push((!linked).then_some(&html[at..close]));
        }
        at = close;
    }
    Ok(scripts)
}

#[derive(Default)]
pub(crate) struct HeadSources(BTreeMap<String, Vec<String>>);

impl HeadSources {
    pub fn configure(&mut self, web: &serde_json::Value) -> Result<(), String> {
        // The manifest schema checks directive names and list shapes.
        if let Some(csp) = web["csp"].as_object() {
            for (key, values) in csp {
                for value in values.as_array().into_iter().flatten() {
                    self.add(key, value.as_str().unwrap_or_default()).map_err(|why| {
                        format!("host.web.csp.{key}: the web build takes a list of origins per directive. {why}")
                    })?;
                }
            }
        }
        Ok(())
    }

    pub fn scripts(&mut self) {
        self.0.entry("script-src".into()).or_default();
    }

    pub fn add(&mut self, directive: &str, origin: &str) -> Result<(), String> {
        if !is_strict_connect_origin(origin) {
            return Err(format!(
                "Use an exact origin without a path in place of {origin:?}"
            ));
        }
        let values = self.0.entry(directive.into()).or_default();
        if !values.iter().any(|s| s == origin) {
            values.push(origin.into());
        }
        Ok(())
    }

    /// Pictures of sources and pasted pictures have `blob:` addresses. A policy without `img-src`
    /// already takes them.
    pub fn pictures(&mut self) {
        if let Some(values) = self.0.get_mut("img-src") {
            values.push("blob:".into());
        }
    }

    /// A script reads the pictures that a decoder of the app gets, so the list of connections takes
    /// their addresses too.
    pub fn read_pictures(&mut self) {
        let mut sources = self.0.get("img-src").cloned().unwrap_or_default();
        sources.push("blob:".into());
        self.connect(&sources);
    }

    /// The origins of the app's WebSockets join a list of connections. Without a list the browser
    /// limits no connection, and a new one would also stop the app's requests.
    pub fn connect(&mut self, sockets: &[String]) {
        if let Some(values) = self.0.get_mut("connect-src") {
            for socket in sockets {
                if !values.contains(socket) {
                    values.push(socket.clone());
                }
            }
        }
    }

    pub fn active(&self) -> bool {
        !self.0.is_empty()
    }

    fn extend(&self, policy: &mut String) {
        for (directive, origins) in &self.0 {
            if directive == "script-src" {
                continue;
            }
            policy.push_str(&format!("; {directive} 'self'"));
            policy.push_if(directive == "img-src", " data:");
            policy.push_str(&format!(" {}", origins.join(" ")));
        }
    }
}

/// Each import map's exact range and digest in its document.
pub(crate) type ImportMap = BTreeMap<String, (std::ops::Range<usize>, String)>;

pub(crate) fn reader_policies(
    documents: &[String],
    files: &BTreeMap<String, Vec<u8>>,
    map: &ImportMap,
    plan: &crate::plan::Plan,
    manifest: &serde_json::Value,
    head: &HeadSources,
) -> Result<(serde_json::Value, Option<String>), String> {
    let worker = match manifest.get("web_source_worker") {
        None => None,
        Some(value) => {
            let name = value.as_str().unwrap_or_default();
            if !plan.facts.app_module.has_owned_sources()
                || name == "index.mjs"
                || !name.strip_suffix(".mjs").is_some_and(|stem| {
                    !stem.is_empty()
                        && stem
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                })
                || !files.keys().any(|path| {
                    path.starts_with("exact-app-modules/") && path.split('/').skip(2).eq([name])
                })
            {
                return Err(
                    "web_source_worker must name an app-sources worker in modules/web".into(),
                );
            }
            Some(name.to_string())
        }
    };
    let mut workers = plan.facts.modules.workers;
    workers.own |= worker.is_some();
    let wasm = plan.facts.links_wasm() || plan.facts.replies.reads();
    let rows = policies(documents, files, map, false, wasm, workers, head)?;
    Ok((rows, worker))
}

/// Each scripted document's policy names its inline scripts and shared map.
pub(crate) fn policies(
    documents: &[String],
    files: &BTreeMap<String, Vec<u8>>,
    map: &ImportMap,
    verified_template_modules: bool,
    links_wasm: bool,
    workers: Workers,
    head: &HeadSources,
) -> Result<serde_json::Value, String> {
    let mut policies = serde_json::Map::new();
    let (caps, owned_worker) = workers.capabilities(links_wasm, files);
    for file in documents {
        let html = &files[file];
        let mut digests = Vec::new();
        let mut linked = false;
        let mut read = |digests: &mut Vec<String>, bytes: &[u8]| -> Result<(), String> {
            let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
            let scripts = page_scripts(text)?;
            linked |= scripts.contains(&None);
            let inline = scripts.into_iter().flatten();
            digests.extend(inline.map(|script| inline_digest(script.as_bytes())));
            Ok(())
        };
        if let Some((range, digest)) = map.get(file) {
            read(&mut digests, &html[..range.start])?;
            digests.push(digest.clone());
            read(&mut digests, &html[range.end..])?;
        } else {
            read(&mut digests, html)?;
        }
        // A routed reader can have a scriptless not-found document.
        if links_wasm && digests.is_empty() && !linked && !head.active() {
            continue;
        }
        let digests: Vec<_> = digests.iter().map(String::as_str).collect();
        let mut policy = document_csp(
            &digests,
            caps,
            verified_template_modules,
            owned_worker,
            head.0.get("script-src").map_or(&[], Vec::as_slice),
        )
        .map_err(|e| format!("The policy of {file}: {e:?}"))?;
        head.extend(&mut policy);
        policies.insert(file.clone(), policy.into());
    }
    Ok(policies.into())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChunkCapabilities {
    pub links_wasm: bool,
    pub links_verified_workers: bool,
}

/// The workers that the providers of an app's own modules can start.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Workers {
    /// From a file of `modules/web`.
    pub own: bool,
    /// From the text of a script whose digest the page pins or whose address holds its digest, to run
    /// WebAssembly.
    pub verified: bool,
}

impl Workers {
    pub(crate) fn capabilities(
        self,
        wasm: bool,
        files: &BTreeMap<String, Vec<u8>>,
    ) -> (ChunkCapabilities, bool) {
        // Some browsers also apply worker-src to a module imported by the worker.
        let calls = crate::app_data::esm::stateless_calls(files);
        let caps = ChunkCapabilities {
            links_wasm: wasm || self.verified,
            links_verified_workers: self.verified || calls,
        };
        (
            caps,
            self.own || calls || crate::offline::links_worker(files),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CspError {
    InvalidDigest,
    InvalidFrameOrigin,
}

/// Complete per-document Content-Security-Policy configuration (`LLP 1210.000` S0.4, D5.3).
///
/// Supports 0-script static pages (`script-src 'none'`), strict hash-only streaming pages
/// (importmap + external module scripts with SRI), hashed `<style>` blocks, and optional
/// strict-HTTPS `frame-src` origins for out-of-process Tier 2b artifact sandboxes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DocumentCspPolicy<'a> {
    pub inline_script_digests: &'a [&'a str],
    pub allow_self_scripts: bool,
    pub inline_style_digests: &'a [&'a str],
    pub frame_origins: &'a [&'a str],
    pub caps: ChunkCapabilities,
}

fn is_strict_sha256_base64(s: &str) -> bool {
    // A 32-byte SHA-256 digest uses 44 standard base64 characters. The decoder
    // checks the final '=' and the two zero padding bits in sextet 43 (RFC 4648).
    s.len() == 44 && STANDARD.decode_slice(s, &mut [0; 32]) == Ok(32)
}

/// Builds the exact per-document Content-Security-Policy header (LLP 1191 D2.3,
/// LLP 1177.023 §5.6), validating that each inline digest is a strict canonical
/// 32-byte SHA-256 standard base64 digest so directive injection is impossible:
/// - `script-src 'self' 'sha256-<boot>' 'sha256-<import map>'`, with `'wasm-unsafe-eval'`
///   for Wasm. A blocked import map is silently ignored, so its digest is as necessary as
///   the boot's.
/// - `worker-src blob:` emitted ONLY when pre-verified self-contained workers are linked.
pub fn build_document_csp(
    inline_sha256_b64: &[&str],
    caps: ChunkCapabilities,
) -> Result<String, CspError> {
    if inline_sha256_b64.is_empty() {
        return Err(CspError::InvalidDigest);
    }
    document_csp(inline_sha256_b64, caps, false, false, &[])
}

/// Validates a strict single-origin `connect-src` token (no wildcards, whitespace, quotes,
/// semicolons, paths, or unsafe schemes; `LLP 1209.001` D2).
fn is_strict_connect_origin(origin: &str) -> bool {
    let Some((scheme, rest)) = origin.split_once("://") else {
        return false;
    };
    matches!(scheme, "https" | "http" | "wss" | "ws")
        && !rest.ends_with(':')
        && rest
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-:[]".contains(&b))
        && url::Url::parse(origin).is_ok_and(|url| url.host().is_some())
}

/// Builds the full document Content-Security-Policy including grant-derived `connect-src`
/// (`LLP 1209.001` D2). Rejects wildcards, unsafe schemes, paths, or directive injection.
pub fn build_document_csp_with_connect(
    inline_sha256_b64: &[&str],
    caps: ChunkCapabilities,
    connect_origins: &[&str],
) -> Result<String, CspError> {
    let base = build_document_csp(inline_sha256_b64, caps)?;
    let mut connect = String::from("; connect-src 'self'");
    let mut seen = BTreeSet::new();
    for &origin in connect_origins {
        if !is_strict_connect_origin(origin) {
            return Err(CspError::InvalidDigest);
        }
        if seen.insert(origin) {
            connect.push(' ');
            connect.push_str(origin);
        }
    }
    Ok(format!("{base}{connect}"))
}

/// The publication's policy, which adds `blob:` when the shared URL module verifies the
/// template modules.
fn document_csp(
    inline_sha256_b64: &[&str],
    caps: ChunkCapabilities,
    verified_template_modules: bool,
    owned_worker: bool,
    origins: &[String],
) -> Result<String, CspError> {
    let policy = DocumentCspPolicy {
        inline_script_digests: inline_sha256_b64,
        allow_self_scripts: true,
        caps,
        ..Default::default()
    };
    let mut directives = policy.script_src(verified_template_modules)?;
    for origin in origins {
        directives.push(' ');
        directives.push_str(origin);
    }
    Ok(finish_policy(directives, caps, owned_worker))
}

fn append_hashes(directives: &mut String, hashes: &[&str]) -> Result<(), CspError> {
    use std::fmt::Write;
    for digest in hashes {
        if !is_strict_sha256_base64(digest) {
            return Err(CspError::InvalidDigest);
        }
        write!(directives, " 'sha256-{digest}'").unwrap();
    }
    Ok(())
}

impl DocumentCspPolicy<'_> {
    fn script_src(&self, verified_template_modules: bool) -> Result<String, CspError> {
        let mut src = String::from("script-src");
        src.push_if(self.allow_self_scripts, " 'self'");
        append_hashes(&mut src, self.inline_script_digests)?;
        src.push_if(verified_template_modules, " blob:");
        src.push_if(self.caps.links_wasm, " 'wasm-unsafe-eval'");
        src.push_if(src == "script-src", " 'none'");
        Ok(src)
    }
}

fn finish_policy(mut directives: String, caps: ChunkCapabilities, owned_worker: bool) -> String {
    directives.push_str("; worker-src");
    directives.push_if(owned_worker, " 'self'");
    directives.push_if(caps.links_verified_workers, " blob:");
    directives.push_if(!owned_worker && !caps.links_verified_workers, " 'none'");
    directives.push_str("; object-src 'none'; base-uri 'none'; frame-ancestors 'self'");
    directives
}

fn is_strict_https_origin(origin: &str) -> bool {
    let Some(authority) = origin.strip_prefix("https://") else {
        return false;
    };
    if authority.len() > 255 {
        return false;
    }
    let host = if let Some((host, port)) = authority.split_once(':') {
        if port.len() > 5
            || !port.bytes().all(|b| b.is_ascii_digit())
            || port.parse::<u16>().is_err()
        {
            return false;
        }
        host
    } else {
        authority
    };
    host.split('.').all(|label| {
        !label.is_empty()
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}

/// Adds style hashes and approved child frame origins to the document policy (LLP 1210.000).
pub fn build_document_csp_v2(policy: &DocumentCspPolicy<'_>) -> Result<String, CspError> {
    sdui_policy(policy, false)
}

pub(crate) fn sdui_policy(
    policy: &DocumentCspPolicy<'_>,
    owned_worker: bool,
) -> Result<String, CspError> {
    let mut directives = policy.script_src(false)?;
    directives.push_str("; style-src 'self'");
    append_hashes(&mut directives, policy.inline_style_digests)?;
    if !policy
        .frame_origins
        .iter()
        .all(|o| is_strict_https_origin(o))
    {
        return Err(CspError::InvalidFrameOrigin);
    }
    directives.push_str("; frame-src ");
    if policy.frame_origins.is_empty() {
        directives.push_str("'none'");
    } else {
        directives.push_str(&policy.frame_origins.join(" "));
    }
    Ok(finish_policy(directives, policy.caps, owned_worker))
}
