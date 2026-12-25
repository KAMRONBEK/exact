use super::{Requests, ANDROID};
use exact_module_schema::android::Component;
use exact_module_schema::BundleContribution::{
    self, AndroidActivity, AndroidApplication, AndroidComponent, AndroidFeature, AndroidMetadata,
    AndroidPermission, AndroidQueryAction, AndroidQueryPackage,
};
use roxmltree::Node;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const APP: &str = "android/AndroidManifest.xml";
pub(super) const STARTUP: &str = "androidx.startup.InitializationProvider";
const TOOLS: &str = "http://schemas.android.com/tools";

// A declaration is identified by its archive digest and position, even across providers.
type Matches = BTreeSet<(String, usize)>;

#[derive(Default)]
pub(super) struct Approvals {
    allowed: BTreeMap<String, BundleContribution>,
    removals: BTreeMap<(String, Option<String>), Matches>,
    packages: BTreeSet<String>,
    removed_startup: bool,
    /// Elements that several libraries declare, with the metadata that they ask for.
    shared: BTreeMap<String, Component>,
    /// Elements that the app has not approved as its libraries declare them, with those libraries.
    unapproved: BTreeMap<String, (Component, BTreeSet<String>)>,
    pub(super) protocols: BTreeSet<String>,
    pub(super) selected: BTreeSet<BundleContribution>,
    pub(super) pending_sdk: bool,
    /// The slug of the local module whose manifest is read.
    pub(super) module: String,
}

/// Whether a component is a service in the Kotlin of a local module.
pub(super) fn module_service(c: &Component) -> bool {
    c.element == "service" && c.name.starts_with("exact.local.")
}

pub(super) fn playback_permission(item: &BundleContribution) -> bool {
    matches!(item, AndroidPermission { name } if crate::hybrid_verify::PLAYBACK_PERMISSIONS.contains(&name.as_str()))
}

impl Approvals {
    pub(super) fn application(
        &mut self,
        source: &str,
        attribute: &str,
        value: &str,
    ) -> Result<(), String> {
        let key = format!("application/{attribute}");
        let item = AndroidApplication {
            attribute: attribute.into(),
            value: value.into(),
        };
        if source == APP {
            self.allowed.insert(key, item);
        } else if self.allowed.get(&key) == Some(&item) {
            self.selected.insert(item);
        } else {
            return Err(format!(
                "Approve {key} with android:{attribute}=\"{value}\" in {APP}."
            ));
        }
        Ok(())
    }

    pub(super) fn has_components(&self) -> bool {
        !self.shared.is_empty()
            || self.selected.iter().any(|item| {
                matches!(item, AndroidComponent(_) | AndroidApplication { .. })
                    || playback_permission(item)
            })
    }

    pub(super) fn check(&mut self, package: &str, errors: &mut Vec<String>) {
        let shared = std::mem::take(&mut self.shared);
        self.selected
            .extend(shared.into_values().map(AndroidComponent));
        for (key, (element, sources)) in std::mem::take(&mut self.unapproved) {
            let sources = Vec::from_iter(sources).join(", ");
            let xml = element.xml().replace("><", ">\n<");
            errors.push(format!(
                "Approve {key} from {sources} with this element in {APP}, or do without it:\n{xml}"
            ));
        }
        let mut activities = BTreeSet::new();
        let mut aliases = Vec::new();
        let mut authorities = BTreeSet::new();
        for item in &self.selected {
            match item {
                AndroidActivity { name, .. } => {
                    activities.insert(name);
                }
                AndroidComponent(c) => match c.element.as_str() {
                    "activity" => {
                        activities.insert(&c.name);
                    }
                    "activity-alias" => aliases.push((&c.name, &c.attributes["targetActivity"])),
                    "provider" => {
                        let authority =
                            c.attributes["authorities"].replace("${applicationId}", package);
                        if !authorities.insert(authority.clone()) {
                            errors.push(format!("Duplicate provider authority {authority}. Use distinct authorities."));
                        }
                        if c.name == STARTUP && self.removed_startup {
                            errors.push(format!("Keep {STARTUP} from androidx.startup or remove every library declaration of this provider."));
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        for (alias, target) in aliases {
            if activities.contains(alias) || (!self.pending_sdk && !activities.contains(target)) {
                errors.push(format!("Give activity-alias {alias} a distinct name and select its target activity {target}."));
            }
        }
        for ((key, selector), matches) in &self.removals {
            let count = matches.len();
            if count != 1 && !(count == 0 && self.pending_sdk) {
                let from = selector
                    .as_ref()
                    .map_or(String::new(), |s| format!(" from {s}"));
                let packages = self.packages.iter().cloned().collect::<Vec<_>>().join(", ");
                errors.push(format!("{APP}: removal of {key}{from} matched {count} declarations. Use tools:selector to name one declaring package or delete the marker. Selected packages [{packages}]."));
            }
        }
    }

    pub(super) fn element(
        &mut self,
        source: &str,
        archive: Option<&str>,
        parent: &str,
        mut node: Node,
        requests: &mut Requests,
    ) -> Result<(), String> {
        let app = source == APP;
        let package = node
            .document()
            .root_element()
            .attribute("package")
            .unwrap_or("");
        if archive.is_some() && !package.is_empty() {
            self.packages.insert(package.into());
        }
        if parent == "queries/" && node.tag_name() != "package".into() {
            if node.tag_name() != "intent".into() {
                return Err("Use an intent with one action or a package in queries.".into());
            }
            let action = node
                .first_element_child()
                .ok_or("Expected a query action.")?;
            if action.tag_name() != "action".into()
                || node.attributes().len() != 0
                || action.next_sibling_element().is_some()
            {
                return Err("Use one literal action per library query intent.".into());
            }
            node = action;
        }
        let tag = node.tag_name();
        let name = node.attribute((ANDROID, "name")).unwrap_or("");
        let own = parent.is_empty().then(|| own_permission(node)).flatten();
        let key = if own.is_some() {
            format!("permission {name}")
        } else {
            format!("{parent}{tag:?} {name}").trim_end().to_owned()
        };
        let kind = (parent, tag.name());
        let removable = matches!(
            kind,
            ("", "uses-permission" | "uses-feature")
                | (
                    "application/",
                    "activity"
                        | "meta-data"
                        | "provider"
                        | "receiver"
                        | "activity-alias"
                        | "service"
                )
                | ("queries/", "action" | "package")
        );
        let unsupported = || {
            let remedy = if removable && archive.is_some() {
                format!("Drop it with tools:node=\"remove\" in the app's {APP}")
            } else {
                "Remove this element".into()
            };
            let open = tag.name() != "activity"
                && node.attribute((ANDROID, "exported")) == Some("true")
                && !node.has_attribute((ANDROID, "permission"));
            let reason = if open {
                " It is exported without a permission."
            } else {
                ""
            };
            format!("unsupported Android contribution {key}.{reason} {remedy} or use a library without it (LLP 1172.008.003 D2–D3).")
        };
        let named = if parent == "application/" {
            class_name(name)
        } else {
            own.is_some() || identifier(name)
        };
        if tag.namespace().is_some() || !named {
            return Err(unsupported());
        }
        if app && node.attribute((TOOLS, "node")) == Some("remove") {
            let selector = node.attribute((TOOLS, "selector"));
            if node.first_element_child().is_some()
                || node.attributes().len() != 2 + usize::from(selector.is_some())
                || selector == Some("")
                || !removable
            {
                return Err(unsupported());
            }
            if self
                .removals
                .insert((key.clone(), selector.map(str::to_owned)), Matches::new())
                .is_some()
            {
                return Err(format!("Duplicate removal for {key}. Keep one marker."));
            }
            return Ok(());
        }
        if app && own.is_some() && tag.name() == "uses-permission" {
            return Ok(());
        }
        let contribution = own.or_else(|| parse(node, kind));
        if app {
            let contribution = contribution.ok_or_else(unsupported)?;
            if let AndroidPermission { name } = &contribution {
                requests.insert((name.clone(), source.into()));
            }
            if self.allowed.insert(key.clone(), contribution).is_some() {
                return Err(format!(
                    "Duplicate approval for {key}. Keep one declaration."
                ));
            }
            return Ok(());
        }
        let mut remove = false;
        if let Some(digest) = archive {
            for ((label, selector), matches) in &mut self.removals {
                if label != &key || selector.as_deref().is_some_and(|s| s != package) {
                    continue;
                }
                let optional =
                    matches!(&contribution, Some(AndroidFeature { required, .. }) if !required);
                if remove || tag.name() == "uses-feature" && !optional {
                    return Err(format!("Cannot remove {key}. Keep required features and use at most one matching marker."));
                }
                matches.insert((digest.into(), node.range().start));
                self.removed_startup |=
                    name == STARTUP && package == "androidx.startup" && tag.name() == "provider";
                remove = true;
            }
        }
        if !remove {
            let contribution = contribution.ok_or_else(unsupported)?;
            if let AndroidComponent(c) = &contribution {
                if c.element == "provider" && c.name == STARTUP {
                    for (entry, value) in &c.metadata {
                        if value.starts_with('@') {
                            return Err(format!("{STARTUP} metadata {entry} uses {value}. In the library and its approval, write the literal value."));
                        }
                    }
                }
                if matches!(c.element.as_str(), "activity" | "activity-alias") {
                    self.check_routes(node, name)?;
                }
            }
            if let AndroidPermission { name } = contribution {
                requests.insert((name, source.into()));
            } else if !self.select(&key, contribution.clone()) {
                if let AndroidComponent(c) = contribution {
                    let whole = match self.allowed.get(&key) {
                        Some(AndroidComponent(approved)) if in_parts(&c) => approved.clone(),
                        _ => c.clone(),
                    };
                    let (whole, sources) = self
                        .unapproved
                        .entry(key)
                        .or_insert_with(|| (whole, BTreeSet::new()));
                    join(whole, c);
                    sources.insert(source.escape_debug().to_string());
                    return Ok(());
                }
                return Err(format!("Approve {key} with matching attributes in the app's {APP}. Use a library without it if it is unwanted."));
            }
        }
        Ok(())
    }

    fn check_routes(&self, node: Node, name: &str) -> Result<(), String> {
        for filter in node.children().filter(|n| n.has_tag_name("intent-filter")) {
            if !filter.children().any(|n| {
                n.has_tag_name("action")
                    && n.attribute((ANDROID, "name")) == Some("android.intent.action.VIEW")
            }) {
                continue;
            }
            for scheme in filter
                .children()
                .filter_map(|n| n.attribute((ANDROID, "scheme")))
            {
                if self.protocols.contains(&scheme.to_ascii_lowercase()) {
                    return Err(format!("{name} and app.json protocol_handlers both handle {scheme}. Choose a distinct app scheme or remove the library activity."));
                }
            }
        }
        Ok(())
    }

    fn select(&mut self, key: &str, item: BundleContribution) -> bool {
        let Some(allowed) = self.allowed.get(key) else {
            return false;
        };
        match (item, allowed) {
            (AndroidComponent(c), AndroidComponent(approved)) if in_parts(&c) => {
                // Each library requests a part of the approved element, such as its initializers.
                let mut expected = approved.clone();
                expected
                    .metadata
                    .retain(|key, _| c.metadata.contains_key(key));
                if c.element == "service" {
                    expected
                        .attributes
                        .retain(|key, _| c.attributes.contains_key(key));
                    expected.filters.retain(|f| c.filters.contains(f));
                }
                if c != expected {
                    return false;
                }
                self.shared
                    .entry(key.into())
                    .and_modify(|whole| join(whole, c.clone()))
                    .or_insert(c);
            }
            (item, allowed) if &item == allowed => {
                self.selected.insert(item);
            }
            _ => return false,
        }
        true
    }
}

/// Whether several libraries may each declare a part of this element.
fn in_parts(c: &Component) -> bool {
    c.name == STARTUP && c.element == "provider" || c.element == "service"
}

/// Add what one library declares of an element to what the others do.
fn join(whole: &mut Component, part: Component) {
    whole.attributes.extend(part.attributes);
    whole.metadata.extend(part.metadata);
    for filter in part.filters {
        if !whole.filters.contains(&filter) {
            whole.filters.push(filter);
        }
    }
}

/// A permission under the app's own package that its signature protects, so no other app can
/// hold it. AndroidX declares and requests one. A single approval covers both elements.
fn own_permission(node: Node) -> Option<BundleContribution> {
    let name = node.attribute((ANDROID, "name"))?;
    let level = node.attribute((ANDROID, "protectionLevel"));
    let valid = match node.tag_name().name() {
        "permission" => level == Some("signature") && node.attributes().len() == 2,
        "uses-permission" => node.attributes().len() == 1,
        _ => false,
    };
    let own = name
        .strip_prefix("${applicationId}.")
        .is_some_and(identifier);
    (valid && own && node.first_element_child().is_none()).then(|| {
        AndroidComponent(Component {
            element: "permission".into(),
            name: name.into(),
            attributes: [("protectionLevel".into(), "signature".into())].into(),
            metadata: BTreeMap::new(),
            filters: Vec::new(),
        })
    })
}

fn identifier(name: &str) -> bool {
    !matches!(name, "EXACT_PACKAGE" | "EXACT_APP_NAME")
        && name.len() >= 2
        && name.split('.').all(|part| {
            part.as_bytes()
                .first()
                .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
}

fn parse(node: Node, kind: (&str, &str)) -> Option<BundleContribution> {
    let nested = node.first_element_child().is_some();
    if kind.0 == "application/"
        && (matches!(
            kind.1,
            "provider" | "activity-alias" | "receiver" | "service"
        ) || kind.1 == "activity" && nested)
    {
        return component(node, kind.1);
    }
    if nested {
        return None;
    }
    let mut attrs = BTreeMap::new();
    for attr in node.attributes() {
        if attr.namespace() != Some(ANDROID)
            || matches!(attr.value(), "EXACT_PACKAGE" | "EXACT_APP_NAME")
            || !attr
                .value()
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._@:/-|$".contains(&c))
        {
            return None;
        }
        attrs.insert(attr.name(), attr.value().to_owned());
    }
    let name = attrs.remove("name")?;
    let contribution = match kind {
        ("", "uses-permission") => AndroidPermission { name },
        ("", "uses-feature") => AndroidFeature {
            name,
            required: attrs
                .remove("required")
                .map_or(Some(true), |v| v.parse().ok())?,
        },
        ("queries/", "action") => AndroidQueryAction { name },
        ("queries/", "package") => AndroidQueryPackage { name },
        ("application/", "meta-data") => AndroidMetadata {
            name,
            value: attrs.remove("value")?,
        },
        ("application/", "activity")
            if attrs.remove("exported").as_deref() == Some("false") && component_name(&name) =>
        {
            AndroidActivity {
                name,
                config_changes: attrs.remove("configChanges"),
                launch_mode: attrs.remove("launchMode"),
                theme: attrs.remove("theme"),
            }
        }
        _ => return None,
    };
    attrs.is_empty().then_some(contribution)
}

fn address(value: &str) -> bool {
    if value == "${applicationId}" {
        return true;
    }
    if matches!(value, "EXACT_PACKAGE" | "EXACT_APP_NAME") {
        return false;
    }
    let host = value.strip_prefix("${applicationId}.").unwrap_or(value);
    host.split('.').all(|part| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    })
}

/// A class, which can be nested in another one.
fn class_name(name: &str) -> bool {
    name.split('$').all(identifier)
}

pub(super) fn component_name(name: &str) -> bool {
    class_name(name)
        && name.contains('.')
        && !matches!(
            name,
            crate::hybrid_verify::HYBRID_ACTIVITY | crate::native_views::protocol::DOCUMENT
        )
}

fn component(node: Node, tag: &str) -> Option<BundleContribution> {
    let name = node.attribute((ANDROID, "name"))?;
    if !component_name(name) {
        return None;
    }
    let mut attributes = BTreeMap::new();
    for a in node.attributes() {
        let value = a.value();
        let valid = match (a.namespace()?, a.name()) {
            (TOOLS, "node") if value == "merge" => continue,
            // Only lint reads these.
            (TOOLS, "ignore" | "targetApi") => continue,
            (ANDROID, "name") => continue,
            (ANDROID, "exported" | "enabled") if matches!(value, "true" | "false") => true,
            // A library can enable a component from an API level on, with a boolean of its own.
            (ANDROID, "enabled") => value.strip_prefix("@bool/").is_some_and(identifier),
            (ANDROID, "permission") => identifier(value) && value.contains('.'),
            (ANDROID, "directBootAware") if matches!(tag, "provider" | "receiver" | "service") => {
                matches!(value, "true" | "false")
            }
            (ANDROID, "stopWithTask") if tag == "service" => matches!(value, "true" | "false"),
            // aapt2 refuses a type that Android does not have.
            (ANDROID, "foregroundServiceType") if tag == "service" => {
                let word = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphabetic());
                value.split('|').all(word)
            }
            (ANDROID, "initOrder") if tag == "provider" => value.parse::<i32>().is_ok(),
            (ANDROID, "grantUriPermissions") if tag == "provider" => value == "false",
            (ANDROID, "authorities") if tag == "provider" => address(value),
            (ANDROID, "targetActivity") if tag == "activity-alias" => class_name(value),
            (ANDROID, "theme") if tag == "activity" => identifier(
                value
                    .strip_prefix("@style/")
                    .or_else(|| value.strip_prefix("@android:style/"))?,
            ),
            _ => false,
        };
        if !valid {
            return None;
        }
        attributes.insert(a.name().to_owned(), value.to_owned());
    }
    let exported = attributes.get("exported")? == "true";
    let guarded = attributes.contains_key("permission")
        || tag == "provider" && node.attribute((ANDROID, "enabled")) == Some("false");
    if exported && tag != "activity" && !guarded {
        return None;
    }
    if tag == "provider" {
        attributes.get("authorities")?;
    }
    if tag == "activity-alias" {
        attributes.get("targetActivity")?;
    }
    let mut metadata = BTreeMap::new();
    let mut filters = Vec::new();
    for child in node.children().filter(Node::is_element) {
        if child.tag_name() == "intent-filter".into() {
            filters.push(filter(child)?);
        } else if child.tag_name() == "meta-data".into() {
            let AndroidMetadata { name, value } = parse(child, ("application/", "meta-data"))?
            else {
                return None;
            };
            // Component registries put their own word before the class: `backend:sdk.Factory`.
            if !name.split(':').all(class_name) || metadata.insert(name, value).is_some() {
                return None;
            }
        } else {
            return None;
        }
    }
    if tag == "activity" && (!exported || filters.is_empty()) {
        return None;
    }
    // Two manifests can list the same filters in a different order.
    filters.sort();
    Some(AndroidComponent(Component {
        element: tag.into(),
        name: name.into(),
        attributes,
        metadata,
        filters,
    }))
}

fn filter(node: Node) -> Option<String> {
    let priority = node.attribute((ANDROID, "priority"));
    if node.attributes().len() != usize::from(priority.is_some()) {
        return None;
    }
    let mut xml = match priority {
        Some(value) => format!(
            r#"<intent-filter android:priority="{}">"#,
            value.parse::<i32>().ok()?
        ),
        None => "<intent-filter>".into(),
    };
    let mut action = false;
    for child in node.children().filter(Node::is_element) {
        if child.first_element_child().is_some() || child.tag_name().namespace().is_some() {
            return None;
        }
        let tag = child.tag_name().name();
        match tag {
            "action" | "category" if child.attributes().len() == 1 => {
                let name = child.attribute((ANDROID, "name"))?;
                if !identifier(name)
                    || matches!(
                        name,
                        "android.intent.action.MAIN" | "android.intent.category.LAUNCHER"
                    )
                {
                    return None;
                }
                action |= tag == "action";
                xml.push_str(&format!(r#"<{tag} android:name="{name}"/>"#));
            }
            "data" if child.attributes().len() == 2 => {
                let scheme = child.attribute((ANDROID, "scheme"))?;
                let host = child.attribute((ANDROID, "host"))?;
                if !exact_module_schema::local::valid_scheme(scheme) || !address(host) {
                    return None;
                }
                xml.push_str(&format!(
                    r#"<data android:scheme="{scheme}" android:host="{host}"/>"#
                ));
            }
            _ => return None,
        }
    }
    xml.push_str("</intent-filter>");
    action.then_some(xml)
}
