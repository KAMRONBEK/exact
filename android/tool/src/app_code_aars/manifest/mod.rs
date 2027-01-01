//! Order-independent Android Manifest Merger for `app.kt` AAR dependencies and the author's own
//! `<app_dir>/AndroidManifest.xml` (LLP 1279 D6).
//!
//! Merges three priority tiers into Exact's base manifest (Exact host + Exact modules):
//! - Tier 0: Maven/local AAR manifests (order-independent peers)
//! - Tier 1: Exact's base manifest (`base_xml`)
//! - Tier 2: Author's `<app_dir>/AndroidManifest.xml` (highest priority, full `tools:` rules)

mod merge;
mod parse;

use super::DepArtifact;
use crate::Result;
use merge::*;
use parse::*;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

const ANDROID_NS: &str = "http://schemas.android.com/apk/res/android";
const TOOLS_NS: &str = "http://schemas.android.com/tools";
const BASE_ORIGIN: &str = "Exact base manifest";
const AUTHOR_ORIGIN: &str = "AndroidManifest.xml";

pub(super) struct MergedManifest {
    pub(super) xml: String,
    pub(super) changed: bool,
    pub(super) keep_classes: BTreeSet<String>,
    pub(super) extra_packages: Vec<String>,
    pub(super) custom_network_security_config: bool,
    pub(super) author_cleartext: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum NodeAction {
    #[default]
    Merge,
    Replace,
    Remove,
    RemoveAll,
    MergeOnlyAttributes,
    Strict,
}

#[derive(Clone, Debug, Default)]
struct ToolsDirectives {
    node: NodeAction,
    replace_attrs: BTreeSet<String>,
    replace_all_attrs: bool,
    remove_attrs: BTreeSet<String>,
    selector: Option<String>,
    override_libraries: BTreeSet<String>,
}

#[derive(Clone, Debug)]
struct AttrVal {
    value: String,
    origin: String,
}

#[derive(Clone, Debug)]
struct RawElement {
    tag: String,
    attrs: BTreeMap<String, AttrVal>,
    children: Vec<RawElement>,
    tools: ToolsDirectives,
    origin: String,
    package: String,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct NodeKey {
    tag: String,
    key: String,
}

#[derive(Clone, Debug)]
struct MergedNode {
    tag: String,
    attrs: BTreeMap<String, AttrVal>,
    children: Vec<MergedNode>,
    origin: String,
    package: String,
}

#[derive(Clone, Debug)]
struct PendingConflict {
    subject: String,
    attr: String,
    values: BTreeMap<String, BTreeSet<String>>,
}

#[derive(Clone, Debug)]
struct RemovalSpec {
    key: Option<NodeKey>,
    tag: String,
    selector: Option<String>,
    from_origin: String,
}

impl RemovalSpec {
    fn matches(&self, key: &NodeKey, origin: &str, package: &str) -> bool {
        if let Some(target_key) = &self.key {
            if target_key != key {
                return false;
            }
        } else if self.tag != key.tag {
            return false;
        }
        if let Some(sel) = &self.selector {
            return sel == package || sel == origin;
        }
        origin != self.from_origin
    }
}

#[derive(Default)]
struct UsesSdkState {
    base_attrs: BTreeMap<String, AttrVal>,
    peer_mins: Vec<(u32, String, String)>,
    peer_maxs: Vec<(u32, String, String)>,
    author_min: Option<(u32, String)>,
    author_max: Option<(u32, String)>,
    author_tools: ToolsDirectives,
    override_libraries: BTreeSet<String>,
}

impl MergedNode {
    fn from_raw(raw: &RawElement) -> Self {
        let mut children = Vec::new();
        for ch in &raw.children {
            if !matches!(ch.tools.node, NodeAction::Remove | NodeAction::RemoveAll) {
                children.push(Self::from_raw(ch));
            }
        }
        Self {
            tag: raw.tag.clone(),
            attrs: raw.attrs.clone(),
            children,
            origin: raw.origin.clone(),
            package: raw.package.clone(),
        }
    }

    fn render(&self, indent: usize, out: &mut String) {
        let pad = " ".repeat(indent);
        out.push_str(&pad);
        out.push('<');
        out.push_str(&self.tag);
        for (k, v) in &self.attrs {
            out.push(' ');
            out.push_str(k);
            out.push_str("=\"");
            out.push_str(&xml_escape(&v.value));
            out.push('"');
        }
        if self.children.is_empty() {
            out.push_str(" />\n");
        } else {
            out.push_str(">\n");
            for ch in &self.children {
                ch.render(indent + 4, out);
            }
            out.push_str(&pad);
            out.push_str("</");
            out.push_str(&self.tag);
            out.push_str(">\n");
        }
    }

    fn canonical_xml(&self) -> String {
        let mut s = String::new();
        self.render(0, &mut s);
        s
    }

    fn structurally_equal(&self, other: &Self) -> bool {
        if self.tag != other.tag || self.attrs.len() != other.attrs.len() {
            return false;
        }
        for (k, v) in &self.attrs {
            if other.attrs.get(k).map(|o| &o.value) != Some(&v.value) {
                return false;
            }
        }
        if self.children.len() != other.children.len() {
            return false;
        }
        self.children
            .iter()
            .zip(other.children.iter())
            .all(|(a, b)| a.structurally_equal(b))
    }
}

#[cfg(test)]
pub(super) fn merge_manifests(
    base_xml: &str,
    artifacts: &[DepArtifact],
    app_pkg: &str,
    api_level: u32,
) -> Result<MergedManifest> {
    merge_manifests_with_author(
        base_xml,
        artifacts,
        None,
        &BTreeMap::new(),
        app_pkg,
        api_level,
    )
}

pub(super) fn merge_manifests_with_author(
    base_xml: &str,
    artifacts: &[DepArtifact],
    author_manifest: Option<&Path>,
    user_placeholders: &BTreeMap<String, String>,
    app_pkg: &str,
    api_level: u32,
) -> Result<MergedManifest> {
    let mut placeholders = user_placeholders.clone();
    placeholders
        .entry("applicationId".to_owned())
        .or_insert_with(|| app_pkg.to_owned());

    let mut extra_ns: BTreeMap<String, String> = BTreeMap::new();
    let base_parsed = parse_manifest_doc(
        base_xml,
        BASE_ORIGIN,
        app_pkg,
        &placeholders,
        &mut extra_ns,
        true,
    )?;

    // Sort peer artifacts canonically so reporting and rendering are deterministic; all merge
    // rules below are order-independent across peers.
    let mut sorted_artifacts: Vec<&DepArtifact> = artifacts.iter().collect();
    sorted_artifacts.sort_by(|a, b| {
        a.coordinate
            .cmp(&b.coordinate)
            .then_with(|| a.manifest.cmp(&b.manifest))
    });

    let mut extra_packages: BTreeSet<String> = BTreeSet::new();
    let mut peer_docs: Vec<ParsedManifest> = Vec::new();
    for art in sorted_artifacts {
        let Some(manifest_str) = &art.manifest else {
            continue;
        };
        let manifest_path = Path::new(manifest_str);
        let xml_text = read_manifest_text(manifest_path)?;
        let parsed = parse_manifest_doc(
            &xml_text,
            &art.coordinate,
            "",
            &placeholders,
            &mut extra_ns,
            false,
        )?;
        if !parsed.package.is_empty() && art.res_dir.is_some() {
            extra_packages.insert(parsed.package.clone());
        }
        peer_docs.push(parsed);
    }

    let author_doc = match author_manifest {
        Some(path) if path.is_file() => {
            let xml_text = read_manifest_text(path)?;
            Some(parse_manifest_doc(
                &xml_text,
                AUTHOR_ORIGIN,
                app_pkg,
                &placeholders,
                &mut extra_ns,
                false,
            )?)
        }
        _ => None,
    };

    if peer_docs.is_empty() && author_doc.is_none() {
        return Ok(MergedManifest {
            xml: base_xml.to_owned(),
            changed: false,
            keep_classes: BTreeSet::new(),
            extra_packages: extra_packages.into_iter().collect(),
            custom_network_security_config: false,
            author_cleartext: false,
        });
    }

    let base_net_sec = base_parsed
        .app_attrs
        .get("android:networkSecurityConfig")
        .map(|a| a.value.clone());

    // 1. `<manifest>` root attributes (preserve base attrs; merge installLocation; refuse unsupported).
    let mut manifest_attrs = base_parsed.manifest_attrs.clone();
    let mut conflicts: Vec<PendingConflict> = Vec::new();
    merge_manifest_attrs(
        &mut manifest_attrs,
        &peer_docs,
        author_doc.as_ref(),
        &mut conflicts,
    )?;

    // 2. `<uses-sdk>`: collect base, peers, and author overrides.
    let mut sdk = UsesSdkState {
        base_attrs: base_parsed.uses_sdk_attrs.clone(),
        ..Default::default()
    };
    collect_uses_sdk(&mut sdk, &peer_docs, author_doc.as_ref())?;

    // 3. Root elements (permissions, features, supports-screens, supports-gl-texture, attribution).
    let mut root_nodes = merge_keyed_section(
        &base_parsed.root_keyed,
        &peer_docs,
        author_doc.as_ref(),
        |d| &d.root_keyed,
        SectionKind::Root,
        &mut conflicts,
    )?;

    // 4. `<uses-configuration>` (unkeyed multi-element root tag).
    let uses_configs = merge_unkeyed_list(
        &base_parsed.uses_configs,
        &peer_docs,
        author_doc.as_ref(),
        |d| &d.uses_configs,
        "uses-configuration",
    );

    // 5. `<queries>` children.
    let queries_children = merge_unkeyed_list(
        &base_parsed.queries_children,
        &peer_docs,
        author_doc.as_ref(),
        |d| &d.queries_children,
        "queries",
    );

    // 6. `<application>` attributes.
    let mut app_attrs = base_parsed.app_attrs.clone();
    merge_application_attrs(
        &mut app_attrs,
        &peer_docs,
        author_doc.as_ref(),
        &mut conflicts,
    )?;

    // 7. `<application>` children (activities, activity-alias, services, receivers, providers,
    //    meta-data, uses-library, uses-native-library, property, profileable).
    let app_children = merge_keyed_section(
        &base_parsed.app_children,
        &peer_docs,
        author_doc.as_ref(),
        |d| &d.app_children,
        SectionKind::Application,
        &mut conflicts,
    )?;

    // 8. Fail on any conflict that was not resolved by the author manifest.
    if let Some(c) = conflicts.first() {
        let details: Vec<String> = c
            .values
            .iter()
            .map(|(val, origins)| {
                let list: Vec<&str> = origins.iter().map(String::as_str).collect();
                format!("`{val}` ({})", list.join(", "))
            })
            .collect();
        bail!(
            "Android manifest conflict on {} attribute `{}`: {}. Resolve it in AndroidManifest.xml beside app.kt with `tools:replace` or `tools:remove`.",
            c.subject,
            c.attr,
            details.join(" vs ")
        );
    }

    // 9. Validate & finalize `<uses-sdk>` after collecting author `tools:overrideLibrary`.
    let uses_sdk_attrs = finalize_uses_sdk(&sdk, api_level)?;

    // 10. Validate that NO unresolved `${placeholder}` survives anywhere in the merged manifest.
    check_placeholders_attrs(&manifest_attrs, "<manifest>")?;
    check_placeholders_attrs(&uses_sdk_attrs, "<uses-sdk>")?;
    for node in root_nodes.values() {
        check_placeholders_node(node)?;
    }
    for node in &uses_configs {
        check_placeholders_node(node)?;
    }
    for node in &queries_children {
        check_placeholders_node(node)?;
    }
    check_placeholders_attrs(&app_attrs, "<application>")?;
    for node in app_children.values() {
        check_placeholders_node(node)?;
    }

    // 11. Collect R8 keep classes from the final surviving DOM.
    let mut keep_classes: BTreeSet<String> = BTreeSet::new();
    for attr_name in [
        "android:appComponentFactory",
        "android:backupAgent",
        "android:manageSpaceActivity",
    ] {
        if let Some(a) = app_attrs.get(attr_name) {
            if a.origin != BASE_ORIGIN && looks_like_class_name(&a.value) {
                keep_classes.insert(a.value.clone());
            }
        }
    }
    if let Some(a) = app_attrs.get("android:name") {
        if a.origin != BASE_ORIGIN && looks_like_class_name(&a.value) {
            keep_classes.insert(a.value.clone());
        }
    }
    for node in app_children.values() {
        collect_node_keep_classes(node, &mut keep_classes);
    }

    // 12. Track author/AAR security-sensitive manifest attributes for fail-closed verification.
    let final_net_sec = app_attrs
        .get("android:networkSecurityConfig")
        .map(|a| a.value.clone());
    let custom_network_security_config = final_net_sec.is_some() && final_net_sec != base_net_sec;
    let author_cleartext = app_attrs
        .get("android:usesCleartextTraffic")
        .is_some_and(|a| a.origin == AUTHOR_ORIGIN && a.value == "true");

    // 13. Render canonical merged XML.
    let xml = render_manifest(
        &extra_ns,
        &manifest_attrs,
        &uses_sdk_attrs,
        &mut root_nodes,
        &uses_configs,
        &queries_children,
        &app_attrs,
        &app_children,
    );

    let changed = manifest_changed(
        &base_parsed,
        &manifest_attrs,
        &uses_sdk_attrs,
        &root_nodes,
        &uses_configs,
        &queries_children,
        &app_attrs,
        &app_children,
    );

    Ok(MergedManifest {
        xml: if changed { xml } else { base_xml.to_owned() },
        changed,
        keep_classes,
        extra_packages: extra_packages.into_iter().collect(),
        custom_network_security_config,
        author_cleartext,
    })
}

struct ParsedManifest {
    origin: String,
    package: String,
    manifest_attrs: BTreeMap<String, AttrVal>,
    manifest_tools: ToolsDirectives,
    uses_sdk_attrs: BTreeMap<String, AttrVal>,
    uses_sdk_tools: ToolsDirectives,
    has_uses_sdk: bool,
    root_keyed: Vec<RawElement>,
    uses_configs: Vec<RawElement>,
    queries_children: Vec<RawElement>,
    app_attrs: BTreeMap<String, AttrVal>,
    app_tools: ToolsDirectives,
    app_children: Vec<RawElement>,
}

fn expand_known_placeholders(s: &str, placeholders: &BTreeMap<String, String>) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        if let Some(end) = after.find('}') {
            let name = &after[..end];
            if let Some(val) = placeholders.get(name) {
                out.push_str(val);
            } else {
                out.push_str(&rest[start..start + 2 + end + 1]);
            }
            rest = &after[end + 1..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
        }
    }
    out.push_str(rest);
    out
}

fn find_unresolved_placeholder(s: &str) -> Option<&str> {
    let start = s.find("${")?;
    let after = &s[start + 2..];
    let end = after.find('}')?;
    let name = &after[..end];
    (!name.is_empty()).then_some(name)
}

fn check_placeholders_attrs(attrs: &BTreeMap<String, AttrVal>, context: &str) -> Result<()> {
    for (k, v) in attrs {
        if let Some(ph) = find_unresolved_placeholder(&v.value) {
            bail!(
                "{} uses unresolved manifest placeholder `${{{ph}}}` on {context} attribute `{k}`; set `code.kotlin.manifestPlaceholders.{ph}` in app.json.",
                v.origin
            );
        }
    }
    Ok(())
}

fn check_placeholders_node(node: &MergedNode) -> Result<()> {
    let ctx = format!("<{}>", node.tag);
    check_placeholders_attrs(&node.attrs, &ctx)?;
    for ch in &node.children {
        check_placeholders_node(ch)?;
    }
    Ok(())
}

fn collect_node_keep_classes(node: &MergedNode, keep_classes: &mut BTreeSet<String>) {
    if node.origin != BASE_ORIGIN {
        if matches!(
            node.tag.as_str(),
            "activity" | "service" | "receiver" | "provider"
        ) {
            if let Some(cls) = node.attrs.get("android:name") {
                if looks_like_class_name(&cls.value) {
                    keep_classes.insert(cls.value.clone());
                }
            }
        }
        if node.tag == "activity-alias" {
            if let Some(target) = node.attrs.get("android:targetActivity") {
                if looks_like_class_name(&target.value) {
                    keep_classes.insert(target.value.clone());
                }
            }
        }
    }
    collect_metadata_keep_classes(node, keep_classes);
}

fn collect_metadata_keep_classes(node: &MergedNode, keep_classes: &mut BTreeSet<String>) {
    for ch in &node.children {
        if ch.tag == "meta-data" && ch.origin != BASE_ORIGIN {
            let name = ch
                .attrs
                .get("android:name")
                .map(|a| a.value.as_str())
                .unwrap_or("");
            let value = ch
                .attrs
                .get("android:value")
                .map(|a| a.value.as_str())
                .unwrap_or("");
            if value == "androidx.startup" && looks_like_class_name(name) {
                keep_classes.insert(name.to_owned());
            } else if let Some(cls) = name.strip_prefix("backend:") {
                if looks_like_class_name(cls) {
                    keep_classes.insert(cls.to_owned());
                }
            } else if value == "com.google.firebase.components.ComponentRegistrar"
                || value == "com.google.mlkit.common.internal.MlKitComponentRegistrar"
            {
                let cls = name.strip_prefix("backend:").unwrap_or(name);
                if looks_like_class_name(cls) {
                    keep_classes.insert(cls.to_owned());
                }
            }
        }
        collect_metadata_keep_classes(ch, keep_classes);
    }
}

#[allow(clippy::too_many_arguments)]
fn manifest_changed(
    base: &ParsedManifest,
    manifest_attrs: &BTreeMap<String, AttrVal>,
    uses_sdk_attrs: &BTreeMap<String, AttrVal>,
    root_nodes: &BTreeMap<NodeKey, MergedNode>,
    uses_configs: &[MergedNode],
    queries_children: &[MergedNode],
    app_attrs: &BTreeMap<String, AttrVal>,
    app_children: &BTreeMap<NodeKey, MergedNode>,
) -> bool {
    let attrs_eq = |a: &BTreeMap<String, AttrVal>, b: &BTreeMap<String, AttrVal>| {
        a.len() == b.len()
            && a.iter()
                .all(|(k, v)| b.get(k).map(|o| &o.value) == Some(&v.value))
    };
    if !attrs_eq(&base.manifest_attrs, manifest_attrs)
        || !attrs_eq(&base.uses_sdk_attrs, uses_sdk_attrs)
        || !attrs_eq(&base.app_attrs, app_attrs)
    {
        return true;
    }
    let map_eq = |raws: &[RawElement], merged: &BTreeMap<NodeKey, MergedNode>| {
        let mut base_map = BTreeMap::new();
        for r in raws {
            base_map.insert(node_key(r), MergedNode::from_raw(r));
        }
        base_map.len() == merged.len()
            && base_map
                .iter()
                .all(|(k, v)| merged.get(k).is_some_and(|o| o.structurally_equal(v)))
    };
    if !map_eq(&base.root_keyed, root_nodes) || !map_eq(&base.app_children, app_children) {
        return true;
    }
    let list_eq = |raws: &[RawElement], merged: &[MergedNode]| {
        let a: BTreeSet<String> = raws
            .iter()
            .map(|r| MergedNode::from_raw(r).canonical_xml())
            .collect();
        let b: BTreeSet<String> = merged.iter().map(MergedNode::canonical_xml).collect();
        a == b
    };
    !list_eq(&base.uses_configs, uses_configs) || !list_eq(&base.queries_children, queries_children)
}

#[allow(clippy::too_many_arguments)]
fn render_manifest(
    extra_ns: &BTreeMap<String, String>,
    manifest_attrs: &BTreeMap<String, AttrVal>,
    uses_sdk_attrs: &BTreeMap<String, AttrVal>,
    root_nodes: &mut BTreeMap<NodeKey, MergedNode>,
    uses_configs: &[MergedNode],
    queries_children: &[MergedNode],
    app_attrs: &BTreeMap<String, AttrVal>,
    app_children: &BTreeMap<NodeKey, MergedNode>,
) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<manifest");
    out.push_str(" xmlns:android=\"");
    out.push_str(ANDROID_NS);
    out.push('"');
    for (prefix, uri) in extra_ns {
        out.push_str(" xmlns:");
        out.push_str(prefix);
        out.push_str("=\"");
        out.push_str(&xml_escape(uri));
        out.push('"');
    }
    for (k, v) in manifest_attrs {
        out.push(' ');
        out.push_str(k);
        out.push_str("=\"");
        out.push_str(&xml_escape(&v.value));
        out.push('"');
    }
    out.push_str(">\n");

    if !uses_sdk_attrs.is_empty() {
        out.push_str("    <uses-sdk");
        for (k, v) in uses_sdk_attrs {
            out.push(' ');
            out.push_str(k);
            out.push_str("=\"");
            out.push_str(&xml_escape(&v.value));
            out.push('"');
        }
        out.push_str(" />\n");
    }

    for node in root_nodes.values() {
        node.render(4, &mut out);
    }
    for node in uses_configs {
        node.render(4, &mut out);
    }
    if !queries_children.is_empty() {
        out.push_str("    <queries>\n");
        for q in queries_children {
            q.render(8, &mut out);
        }
        out.push_str("    </queries>\n");
    }

    out.push_str("    <application");
    for (k, v) in app_attrs {
        out.push(' ');
        out.push_str(k);
        out.push_str("=\"");
        out.push_str(&xml_escape(&v.value));
        out.push('"');
    }
    if app_children.is_empty() {
        out.push_str(" />\n");
    } else {
        out.push_str(">\n");
        for ch in app_children.values() {
            ch.render(8, &mut out);
        }
        out.push_str("    </application>\n");
    }
    out.push_str("</manifest>\n");
    out
}

fn expand_class_name(name: &str, pkg: &str) -> String {
    if name.starts_with('.') && !pkg.is_empty() {
        format!("{pkg}{name}")
    } else if !name.contains('.') && !name.contains("${") && !pkg.is_empty() {
        format!("{pkg}.{name}")
    } else {
        name.to_owned()
    }
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// A Kotlin app may set its own backup policy instead of asking for generated rules.
pub(crate) fn author_attribute(app: &Path, name: &str) -> Result<Option<String>> {
    let path = app.join(AUTHOR_ORIGIN);
    if !path.is_file() || !app.join("app.kt").is_file() {
        return Ok(None);
    }
    let author = parse_manifest_doc(
        &read_manifest_text(&path)?,
        AUTHOR_ORIGIN,
        "",
        &exact_library_build::kotlin_manifest_placeholders(app)?,
        &mut BTreeMap::new(),
        false,
    )?;
    Ok(author
        .app_attrs
        .get(&format!("android:{name}"))
        .map(|a| a.value.clone()))
}

fn read_manifest_text(path: &Path) -> Result<String> {
    let data = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let utf16 = |decode: fn([u8; 2]) -> u16| {
        let (units, tail) = data.as_chunks::<2>();
        let units: Vec<u16> = units.iter().copied().map(decode).collect();
        String::from_utf16(&units).ok().filter(|_| tail.is_empty())
    };
    let text = match data.as_slice() {
        [0xff, 0xfe, ..] | [b'<', 0, ..] => utf16(u16::from_le_bytes),
        [0xfe, 0xff, ..] | [0, b'<', ..] => utf16(u16::from_be_bytes),
        _ => String::from_utf8(data).ok(),
    };
    text.ok_or_else(|| format!("{}: invalid UTF-8/UTF-16 Android manifest.", path.display()))
}

pub(super) fn looks_like_class_name(s: &str) -> bool {
    s.contains('.')
        && !s.starts_with('.')
        && !s.ends_with('.')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'$'))
}
