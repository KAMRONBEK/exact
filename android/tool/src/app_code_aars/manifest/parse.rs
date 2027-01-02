use super::*;

pub(super) fn parse_manifest_doc(
    xml_text: &str,
    origin: &str,
    default_pkg: &str,
    placeholders: &BTreeMap<String, String>,
    extra_ns: &mut BTreeMap<String, String>,
    is_base: bool,
) -> Result<ParsedManifest> {
    let mut opts = roxmltree::ParsingOptions::default();
    opts.allow_dtd = true;
    let file = if origin == AUTHOR_ORIGIN {
        origin.to_owned()
    } else {
        format!("{origin} AndroidManifest.xml")
    };
    let doc = roxmltree::Document::parse_with_options(xml_text, opts)
        .map_err(|e| format!("{file}: {e}"))?;
    let root = doc.root_element();
    if !root.has_tag_name("manifest") {
        bail!("{file}: expected `<manifest>` root element.");
    }

    let pkg_attr = root.attribute("package").unwrap_or("").trim();
    let effective_pkg = if !pkg_attr.is_empty() && pkg_attr != "EXACT_PACKAGE" {
        pkg_attr.to_owned()
    } else {
        default_pkg.to_owned()
    };

    for ns in root.namespaces() {
        let uri = ns.uri();
        if uri == ANDROID_NS || uri == TOOLS_NS {
            continue;
        }
        if let Some(prefix) = ns.name() {
            extra_ns
                .entry(prefix.to_owned())
                .or_insert_with(|| uri.to_owned());
        }
    }

    let (manifest_attrs, manifest_tools) =
        parse_manifest_root_attrs(root, origin, placeholders, extra_ns, is_base)?;

    let mut out = ParsedManifest {
        origin: origin.to_owned(),
        package: effective_pkg.clone(),
        manifest_attrs,
        manifest_tools,
        uses_sdk_attrs: BTreeMap::new(),
        uses_sdk_tools: ToolsDirectives::default(),
        has_uses_sdk: false,
        root_keyed: Vec::new(),
        uses_configs: Vec::new(),
        queries_children: Vec::new(),
        app_attrs: BTreeMap::new(),
        app_tools: ToolsDirectives::default(),
        app_children: Vec::new(),
    };

    for child in root.children().filter(|c| c.is_element()) {
        let tag = child.tag_name().name();
        match tag {
            "uses-sdk" => {
                out.has_uses_sdk = true;
                let (attrs, tools) = parse_element_attrs(
                    child,
                    "uses-sdk",
                    &effective_pkg,
                    origin,
                    placeholders,
                    extra_ns,
                    is_base,
                )?;
                for k in attrs.keys() {
                    if !matches!(
                        k.as_str(),
                        "android:minSdkVersion"
                            | "android:targetSdkVersion"
                            | "android:maxSdkVersion"
                    ) {
                        bail!(
                            "{origin} declares unsupported `<uses-sdk>` attribute `{k}`, which cannot be merged automatically."
                        );
                    }
                }
                out.uses_sdk_attrs = attrs;
                out.uses_sdk_tools = tools;
            }
            "uses-permission"
            | "uses-permission-sdk-23"
            | "permission"
            | "permission-group"
            | "permission-tree"
            | "uses-feature"
            | "supports-gl-texture"
            | "supports-screens"
            | "attribution" => {
                let raw = parse_raw_element(
                    child,
                    &effective_pkg,
                    origin,
                    placeholders,
                    extra_ns,
                    is_base,
                )?;
                validate_root_keyed_element(&raw)?;
                out.root_keyed.push(raw);
            }
            "uses-configuration" => {
                let raw = parse_raw_element(
                    child,
                    &effective_pkg,
                    origin,
                    placeholders,
                    extra_ns,
                    is_base,
                )?;
                out.uses_configs.push(raw);
            }
            "queries" => {
                for qch in child.children().filter(|c| c.is_element()) {
                    let qtag = qch.tag_name().name();
                    if !matches!(qtag, "package" | "intent" | "provider") {
                        bail!(
                            "{origin} declares unsupported `<queries>` child `<{qtag}>`, which cannot be merged automatically."
                        );
                    }
                    let raw = parse_raw_element(
                        qch,
                        &effective_pkg,
                        origin,
                        placeholders,
                        extra_ns,
                        is_base,
                    )?;
                    out.queries_children.push(raw);
                }
            }
            "application" => {
                let (attrs, tools) = parse_element_attrs(
                    child,
                    "application",
                    &effective_pkg,
                    origin,
                    placeholders,
                    extra_ns,
                    is_base,
                )?;
                out.app_attrs.extend(attrs);
                merge_tools_directives(&mut out.app_tools, tools);
                for comp in child.children().filter(|c| c.is_element()) {
                    let ctag = comp.tag_name().name();
                    if !matches!(
                        ctag,
                        "activity"
                            | "activity-alias"
                            | "service"
                            | "receiver"
                            | "provider"
                            | "meta-data"
                            | "uses-library"
                            | "uses-native-library"
                            | "property"
                            | "profileable"
                    ) {
                        bail!(
                            "{origin} declares unsupported `<application>` child `<{ctag}>`, which cannot be merged automatically."
                        );
                    }
                    let raw = parse_raw_element(
                        comp,
                        &effective_pkg,
                        origin,
                        placeholders,
                        extra_ns,
                        is_base,
                    )?;
                    validate_app_child_element(&raw)?;
                    out.app_children.push(raw);
                }
            }
            other => {
                bail!(
                    "{origin} declares unsupported `<manifest>` child `<{other}>`, which cannot be merged automatically."
                );
            }
        }
    }
    Ok(out)
}

fn parse_manifest_root_attrs(
    root: roxmltree::Node<'_, '_>,
    origin: &str,
    placeholders: &BTreeMap<String, String>,
    extra_ns: &mut BTreeMap<String, String>,
    is_base: bool,
) -> Result<(BTreeMap<String, AttrVal>, ToolsDirectives)> {
    let mut attrs = BTreeMap::new();
    let mut tools = ToolsDirectives::default();
    for a in root.attributes() {
        let ns = a.namespace();
        let name = a.name();
        if ns == Some(TOOLS_NS) {
            apply_tools_attr(&mut tools, name, a.value(), origin, "manifest")?;
            continue;
        }
        let key = attr_key(root, ns, name, extra_ns);
        let val = if is_base {
            a.value().to_owned()
        } else {
            expand_known_placeholders(a.value(), placeholders)
        };
        if is_base {
            attrs.insert(
                key,
                AttrVal {
                    value: val,
                    origin: origin.to_owned(),
                },
            );
            continue;
        }
        match key.as_str() {
            "package"
            | "android:versionCode"
            | "android:versionName"
            | "android:compileSdkVersion"
            | "android:compileSdkVersionCodename"
            | "platformBuildVersionCode"
            | "platformBuildVersionName" => {}
            "android:installLocation" => {
                attrs.insert(
                    key,
                    AttrVal {
                        value: val,
                        origin: origin.to_owned(),
                    },
                );
            }
            other => {
                bail!(
                    "{origin} declares unsupported `<manifest>` attribute `{other}`, which cannot be merged automatically."
                );
            }
        }
    }
    Ok((attrs, tools))
}

fn parse_raw_element(
    node: roxmltree::Node<'_, '_>,
    pkg: &str,
    origin: &str,
    placeholders: &BTreeMap<String, String>,
    extra_ns: &mut BTreeMap<String, String>,
    is_base: bool,
) -> Result<RawElement> {
    let tag = node.tag_name().name().to_owned();
    let (attrs, tools) =
        parse_element_attrs(node, &tag, pkg, origin, placeholders, extra_ns, is_base)?;
    let mut children = Vec::new();
    for ch in node.children().filter(|c| c.is_element()) {
        children.push(parse_raw_element(
            ch,
            pkg,
            origin,
            placeholders,
            extra_ns,
            is_base,
        )?);
    }
    Ok(RawElement {
        tag,
        attrs,
        children,
        tools,
        origin: origin.to_owned(),
        package: pkg.to_owned(),
    })
}

fn parse_element_attrs(
    node: roxmltree::Node<'_, '_>,
    tag: &str,
    pkg: &str,
    origin: &str,
    placeholders: &BTreeMap<String, String>,
    extra_ns: &mut BTreeMap<String, String>,
    is_base: bool,
) -> Result<(BTreeMap<String, AttrVal>, ToolsDirectives)> {
    let mut attrs = BTreeMap::new();
    let mut tools = ToolsDirectives::default();
    for a in node.attributes() {
        let ns = a.namespace();
        let name = a.name();
        if ns == Some(TOOLS_NS) {
            apply_tools_attr(&mut tools, name, a.value(), origin, tag)?;
            continue;
        }
        let key = attr_key(node, ns, name, extra_ns);
        let mut val = if is_base {
            a.value().to_owned()
        } else {
            expand_known_placeholders(a.value(), placeholders)
        };
        if !is_base && should_expand_class_attr(tag, &key) {
            val = expand_class_name(&val, pkg);
        }
        attrs.insert(
            key,
            AttrVal {
                value: val,
                origin: origin.to_owned(),
            },
        );
    }
    Ok((attrs, tools))
}

fn should_expand_class_attr(tag: &str, key: &str) -> bool {
    match tag {
        "activity" | "service" | "receiver" | "provider" => key == "android:name",
        "activity-alias" => matches!(key, "android:name" | "android:targetActivity"),
        "application" => matches!(
            key,
            "android:name"
                | "android:appComponentFactory"
                | "android:backupAgent"
                | "android:manageSpaceActivity"
        ),
        _ => false,
    }
}

fn attr_key(
    node: roxmltree::Node<'_, '_>,
    ns: Option<&str>,
    name: &str,
    extra_ns: &mut BTreeMap<String, String>,
) -> String {
    match ns {
        Some(ANDROID_NS) => format!("android:{name}"),
        Some(uri) => {
            if let Some(prefix) = node.lookup_prefix(uri) {
                extra_ns
                    .entry(prefix.to_owned())
                    .or_insert_with(|| uri.to_owned());
                format!("{prefix}:{name}")
            } else {
                let idx = extra_ns.len();
                let prefix = format!("ns{idx}");
                extra_ns.insert(prefix.clone(), uri.to_owned());
                format!("{prefix}:{name}")
            }
        }
        None => name.to_owned(),
    }
}

fn apply_tools_attr(
    tools: &mut ToolsDirectives,
    name: &str,
    value: &str,
    origin: &str,
    tag: &str,
) -> Result<()> {
    match name {
        "node" => {
            tools.node = match value.trim() {
                "merge" => NodeAction::Merge,
                "replace" => NodeAction::Replace,
                "remove" => NodeAction::Remove,
                "removeAll" => NodeAction::RemoveAll,
                "merge-only-attributes" => NodeAction::MergeOnlyAttributes,
                "strict" => NodeAction::Strict,
                other => bail!("{origin}: unsupported `tools:node=\"{other}\"` on `<{tag}>`."),
            };
        }
        "replace" => {
            for item in value.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                if item == "*" || item == "android:*" {
                    tools.replace_all_attrs = true;
                } else {
                    tools.replace_attrs.insert(normalize_attr_name(item));
                }
            }
        }
        "remove" => {
            for item in value.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                tools.remove_attrs.insert(normalize_attr_name(item));
            }
        }
        "selector" => {
            let s = value.trim();
            if !s.is_empty() {
                tools.selector = Some(s.to_owned());
            }
        }
        "overrideLibrary" => {
            for item in value.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                tools.override_libraries.insert(item.to_owned());
            }
        }
        "ignore" | "targetApi" | "context" | "locale" | "keep" | "discard" | "shrinkMode" => {}
        other => {
            bail!("{origin}: unsupported `tools:{other}` attribute on `<{tag}>`.");
        }
    }
    Ok(())
}

fn normalize_attr_name(raw: &str) -> String {
    if raw.contains(':') {
        raw.to_owned()
    } else {
        format!("android:{raw}")
    }
}

fn merge_tools_directives(dst: &mut ToolsDirectives, src: ToolsDirectives) {
    if src.node != NodeAction::Merge {
        dst.node = src.node;
    }
    dst.replace_attrs.extend(src.replace_attrs);
    dst.replace_all_attrs |= src.replace_all_attrs;
    dst.remove_attrs.extend(src.remove_attrs);
    if src.selector.is_some() {
        dst.selector = src.selector;
    }
    dst.override_libraries.extend(src.override_libraries);
}

fn validate_root_keyed_element(raw: &RawElement) -> Result<()> {
    if raw.tools.node == NodeAction::RemoveAll {
        return Ok(());
    }
    match raw.tag.as_str() {
        "uses-permission"
        | "uses-permission-sdk-23"
        | "permission"
        | "permission-group"
        | "permission-tree"
        | "supports-gl-texture" => {
            if !raw.attrs.contains_key("android:name") {
                bail!(
                    "{} declares `<{}>` without `android:name`.",
                    raw.origin,
                    raw.tag
                );
            }
        }
        "uses-feature" => {
            if !raw.attrs.contains_key("android:name")
                && !raw.attrs.contains_key("android:glEsVersion")
            {
                bail!(
                    "{} declares `<uses-feature>` without `android:name` or `android:glEsVersion`.",
                    raw.origin
                );
            }
        }
        "attribution" => {
            if !raw.attrs.contains_key("android:tag") {
                bail!(
                    "{} declares `<attribution>` without `android:tag`.",
                    raw.origin
                );
            }
        }
        "supports-screens" => {}
        _ => {}
    }
    Ok(())
}

fn validate_app_child_element(raw: &RawElement) -> Result<()> {
    if raw.tools.node == NodeAction::RemoveAll || raw.tag == "profileable" {
        return Ok(());
    }
    if !raw.attrs.contains_key("android:name") {
        bail!(
            "{} declares `<{}>` under `<application>` without `android:name`.",
            raw.origin,
            raw.tag
        );
    }
    Ok(())
}

pub(super) fn node_key(raw: &RawElement) -> NodeKey {
    let key = match raw.tag.as_str() {
        "uses-feature" => {
            if let Some(name) = raw.attrs.get("android:name") {
                format!("name:{}", name.value)
            } else {
                "glEsVersion".to_owned()
            }
        }
        "attribution" => raw
            .attrs
            .get("android:tag")
            .map(|a| a.value.clone())
            .unwrap_or_default(),
        "supports-screens" | "profileable" => String::new(),
        _ => raw
            .attrs
            .get("android:name")
            .or_else(|| raw.attrs.get("name"))
            .map(|a| a.value.clone())
            .unwrap_or_default(),
    };
    NodeKey {
        tag: raw.tag.clone(),
        key,
    }
}
