use super::parse::node_key;
use super::*;

pub(super) fn merge_manifest_attrs(
    merged: &mut BTreeMap<String, AttrVal>,
    peers: &[ParsedManifest],
    author: Option<&ParsedManifest>,
    conflicts: &mut Vec<PendingConflict>,
) -> Result<()> {
    let mut peer_map: BTreeMap<String, Vec<AttrVal>> = BTreeMap::new();
    for p in peers {
        for (k, v) in &p.manifest_attrs {
            peer_map.entry(k.clone()).or_default().push(v.clone());
        }
    }
    for (k, vals) in peer_map {
        merge_single_attr(merged, "<manifest>", &k, &vals, conflicts);
    }
    if let Some(auth) = author {
        apply_author_attrs(
            merged,
            "<manifest>",
            &auth.manifest_attrs,
            &auth.manifest_tools,
            conflicts,
        )?;
    }
    Ok(())
}

pub(super) fn collect_uses_sdk(
    sdk: &mut UsesSdkState,
    peers: &[ParsedManifest],
    author: Option<&ParsedManifest>,
) -> Result<()> {
    for p in peers {
        if !p.has_uses_sdk {
            continue;
        }
        if let Some(min_a) = p.uses_sdk_attrs.get("android:minSdkVersion") {
            let api = parse_sdk_int(&min_a.value, &p.origin, "minSdkVersion")?;
            sdk.peer_mins
                .push((api, p.origin.clone(), p.package.clone()));
        }
        if let Some(max_a) = p.uses_sdk_attrs.get("android:maxSdkVersion") {
            let api = parse_sdk_int(&max_a.value, &p.origin, "maxSdkVersion")?;
            sdk.peer_maxs
                .push((api, p.origin.clone(), p.package.clone()));
        }
    }
    if let Some(auth) = author {
        sdk.override_libraries
            .extend(auth.uses_sdk_tools.override_libraries.iter().cloned());
        sdk.author_tools = auth.uses_sdk_tools.clone();
        if auth.has_uses_sdk {
            if let Some(min_a) = auth.uses_sdk_attrs.get("android:minSdkVersion") {
                let api = parse_sdk_int(&min_a.value, AUTHOR_ORIGIN, "minSdkVersion")?;
                sdk.author_min = Some((api, min_a.value.clone()));
            }
            if let Some(max_a) = auth.uses_sdk_attrs.get("android:maxSdkVersion") {
                let api = parse_sdk_int(&max_a.value, AUTHOR_ORIGIN, "maxSdkVersion")?;
                sdk.author_max = Some((api, max_a.value.clone()));
            }
        }
    }
    Ok(())
}

pub(super) fn finalize_uses_sdk(
    sdk: &UsesSdkState,
    api_level: u32,
) -> Result<BTreeMap<String, AttrVal>> {
    let mut attrs = sdk.base_attrs.clone();
    let is_overridden = |origin: &str, pkg: &str| {
        sdk.override_libraries.contains("*")
            || (!pkg.is_empty() && sdk.override_libraries.contains(pkg))
            || sdk.override_libraries.contains(origin)
    };

    for (min_api, origin, pkg) in &sdk.peer_mins {
        if *min_api > api_level && !is_overridden(origin, pkg) {
            bail!(
                "{origin} requires Android API {min_api}, but this app targets API {api_level}. Raise host.android.minSdkVersion, select a compatible version, or add `<uses-sdk tools:overrideLibrary=\"{pkg}\" />` in AndroidManifest.xml."
            );
        }
    }
    if let Some((min_api, _)) = &sdk.author_min {
        if *min_api > api_level {
            bail!(
                "{AUTHOR_ORIGIN} declares `android:minSdkVersion=\"{min_api}\"`, which is higher than this app's minSdkVersion {api_level}. Raise host.android.minSdkVersion in app.json."
            );
        }
    }

    let remove_max = sdk
        .author_tools
        .remove_attrs
        .contains("android:maxSdkVersion");
    let replace_max = sdk.author_tools.replace_all_attrs
        || sdk
            .author_tools
            .replace_attrs
            .contains("android:maxSdkVersion");

    if !remove_max && !replace_max {
        let mut effective_max: Option<(u32, String)> = None;
        if let Some(base_max) = attrs.get("android:maxSdkVersion") {
            let v = parse_sdk_int(&base_max.value, BASE_ORIGIN, "maxSdkVersion")?;
            effective_max = Some((v, BASE_ORIGIN.to_owned()));
        }
        for (max_api, origin, pkg) in &sdk.peer_maxs {
            if *max_api < api_level && !is_overridden(origin, pkg) {
                bail!(
                    "{origin} declares `android:maxSdkVersion=\"{max_api}\"`, which is lower than this app's minSdkVersion {api_level}."
                );
            }
            if !is_overridden(origin, pkg) {
                match &effective_max {
                    Some((cur, _)) if *cur <= *max_api => {}
                    _ => effective_max = Some((*max_api, origin.clone())),
                }
            }
        }
        if let Some((max_api, _)) = &sdk.author_max {
            if *max_api < api_level {
                bail!(
                    "{AUTHOR_ORIGIN} declares `android:maxSdkVersion=\"{max_api}\"`, which is lower than this app's minSdkVersion {api_level}."
                );
            }
            match &effective_max {
                Some((cur, _)) if *cur <= *max_api => {}
                _ => effective_max = Some((*max_api, AUTHOR_ORIGIN.to_owned())),
            }
        }
        if let Some((max_api, orig)) = effective_max {
            attrs.insert(
                "android:maxSdkVersion".to_owned(),
                AttrVal {
                    value: max_api.to_string(),
                    origin: orig,
                },
            );
        }
    } else if replace_max {
        if let Some((max_api, raw)) = &sdk.author_max {
            if *max_api < api_level {
                bail!(
                    "{AUTHOR_ORIGIN} declares `android:maxSdkVersion=\"{max_api}\"`, which is lower than this app's minSdkVersion {api_level}."
                );
            }
            attrs.insert(
                "android:maxSdkVersion".to_owned(),
                AttrVal {
                    value: raw.clone(),
                    origin: AUTHOR_ORIGIN.to_owned(),
                },
            );
        } else {
            attrs.remove("android:maxSdkVersion");
        }
    } else {
        attrs.remove("android:maxSdkVersion");
    }
    Ok(attrs)
}

fn parse_sdk_int(raw: &str, origin: &str, attr: &str) -> Result<u32> {
    raw.trim().parse::<u32>().map_err(|_| {
        format!("{origin} declares non-numeric `<uses-sdk android:{attr}=\"{raw}\">`.").into()
    })
}

pub(super) fn merge_application_attrs(
    merged: &mut BTreeMap<String, AttrVal>,
    peers: &[ParsedManifest],
    author: Option<&ParsedManifest>,
    conflicts: &mut Vec<PendingConflict>,
) -> Result<()> {
    let mut peer_attrs: BTreeMap<String, Vec<AttrVal>> = BTreeMap::new();
    let mut peer_removes: BTreeSet<String> = BTreeSet::new();
    let mut peer_replaces: BTreeMap<String, Vec<AttrVal>> = BTreeMap::new();

    for p in peers {
        peer_removes.extend(p.app_tools.remove_attrs.iter().cloned());
        for (k, v) in &p.app_attrs {
            if k.strip_prefix("android:")
                .is_some_and(crate::native_views::backup::attribute)
            {
                continue;
            }
            if p.app_tools.replace_all_attrs || p.app_tools.replace_attrs.contains(k) {
                peer_replaces.entry(k.clone()).or_default().push(v.clone());
            } else {
                peer_attrs.entry(k.clone()).or_default().push(v.clone());
            }
        }
    }

    // Apply peer attribute removals order-independently (only against peer attrs, never silently
    // stripping Exact's base attrs).
    for rk in &peer_removes {
        peer_attrs.remove(rk);
    }

    // Peer replacements override other peer values for the same key.
    for (k, rep_vals) in peer_replaces {
        peer_attrs.insert(k, rep_vals);
    }

    for (k, vals) in peer_attrs {
        merge_single_attr(merged, "<application>", &k, &vals, conflicts);
    }

    if let Some(auth) = author {
        for key in ["android:fullBackupContent", "android:dataExtractionRules"] {
            if let Some(base) = merged.get(key) {
                let changed = auth
                    .app_attrs
                    .get(key)
                    .is_some_and(|a| a.value != base.value);
                reject_if!(changed || auth.app_tools.remove_attrs.contains(key) =>
                    "Remove {key} and its directives from AndroidManifest.xml beside app.kt. Set exclusions in host.android.backupExcludes.");
            }
        }
        apply_author_attrs(
            merged,
            "<application>",
            &auth.app_attrs,
            &auth.app_tools,
            conflicts,
        )?;
    }
    Ok(())
}

fn merge_single_attr(
    merged: &mut BTreeMap<String, AttrVal>,
    subject: &str,
    attr: &str,
    peer_vals: &[AttrVal],
    conflicts: &mut Vec<PendingConflict>,
) {
    let mut distinct: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    if let Some(base) = merged.get(attr) {
        distinct
            .entry(base.value.clone())
            .or_default()
            .insert(base.origin.clone());
    }
    for v in peer_vals {
        distinct
            .entry(v.value.clone())
            .or_default()
            .insert(v.origin.clone());
    }
    if distinct.len() > 1 {
        conflicts.push(PendingConflict {
            subject: subject.to_owned(),
            attr: attr.to_owned(),
            values: distinct,
        });
    } else if let Some(first) = peer_vals.first() {
        merged
            .entry(attr.to_owned())
            .or_insert_with(|| first.clone());
    }
}

fn apply_author_attrs(
    merged: &mut BTreeMap<String, AttrVal>,
    subject: &str,
    author_attrs: &BTreeMap<String, AttrVal>,
    tools: &ToolsDirectives,
    conflicts: &mut Vec<PendingConflict>,
) -> Result<()> {
    for rk in &tools.remove_attrs {
        merged.remove(rk);
        conflicts.retain(|c| !(c.subject == subject && c.attr == *rk));
    }
    for (k, v) in author_attrs {
        let replaces = tools.replace_all_attrs
            || tools.replace_attrs.contains(k)
            || tools.node == NodeAction::Replace;
        if replaces {
            merged.insert(k.clone(), v.clone());
            conflicts.retain(|c| !(c.subject == subject && c.attr == *k));
        } else if let Some(prev) = merged.get(k) {
            if prev.value != v.value {
                let mut vals: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
                vals.entry(prev.value.clone())
                    .or_default()
                    .insert(prev.origin.clone());
                vals.entry(v.value.clone())
                    .or_default()
                    .insert(v.origin.clone());
                conflicts.push(PendingConflict {
                    subject: subject.to_owned(),
                    attr: k.clone(),
                    values: vals,
                });
            }
        } else if conflicts
            .iter()
            .any(|c| c.subject == subject && c.attr == *k)
        {
            // Peer conflict on this attribute wasn't resolved with `tools:replace`.
            if let Some(c) = conflicts
                .iter_mut()
                .find(|c| c.subject == subject && c.attr == *k)
            {
                c.values
                    .entry(v.value.clone())
                    .or_default()
                    .insert(v.origin.clone());
            }
        } else {
            merged.insert(k.clone(), v.clone());
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SectionKind {
    Root,
    Application,
}

pub(super) fn merge_keyed_section<F>(
    base_list: &[RawElement],
    peers: &[ParsedManifest],
    author: Option<&ParsedManifest>,
    get: F,
    _kind: SectionKind,
    conflicts: &mut Vec<PendingConflict>,
) -> Result<BTreeMap<NodeKey, MergedNode>>
where
    F: Fn(&ParsedManifest) -> &[RawElement],
{
    let mut merged: BTreeMap<NodeKey, MergedNode> = BTreeMap::new();
    for raw in base_list {
        let key = node_key(raw);
        merged.insert(key, MergedNode::from_raw(raw));
    }

    // Collect all peer declarations & removals order-independently.
    let mut peer_decls: BTreeMap<NodeKey, Vec<&RawElement>> = BTreeMap::new();
    let mut peer_removals: Vec<RemovalSpec> = Vec::new();
    for p in peers {
        for raw in get(p) {
            match raw.tools.node {
                NodeAction::Remove => {
                    peer_removals.push(RemovalSpec {
                        key: Some(node_key(raw)),
                        tag: raw.tag.clone(),
                        selector: raw.tools.selector.clone(),
                        from_origin: raw.origin.clone(),
                    });
                }
                NodeAction::RemoveAll => {
                    peer_removals.push(RemovalSpec {
                        key: None,
                        tag: raw.tag.clone(),
                        selector: raw.tools.selector.clone(),
                        from_origin: raw.origin.clone(),
                    });
                }
                _ => {
                    peer_decls.entry(node_key(raw)).or_default().push(raw);
                }
            }
        }
    }

    // Apply peer removals across ALL peer declarations regardless of artifact order.
    for (key, entries) in &mut peer_decls {
        entries.retain(|e| {
            !peer_removals
                .iter()
                .any(|rm| rm.matches(key, &e.origin, &e.package))
        });
    }
    peer_decls.retain(|_, entries| !entries.is_empty());

    // Merge surviving peers commutatively and fold onto base.
    for (key, entries) in peer_decls {
        let subject = format_subject(&key);
        let peer_node = merge_peer_group(&key, &subject, &entries, conflicts)?;
        if let Some(base_node) = merged.get_mut(&key) {
            merge_peer_into_base(base_node, &peer_node, &key, &subject, conflicts)?;
        } else {
            merged.insert(key, peer_node);
        }
    }

    // Apply Tier 2 (author manifest) with highest priority.
    if let Some(auth) = author {
        for raw in get(auth) {
            let key = node_key(raw);
            let subject = format_subject(&key);
            match raw.tools.node {
                NodeAction::Remove => {
                    let removed = if let Some(sel) = &raw.tools.selector {
                        if merged
                            .get(&key)
                            .is_some_and(|n| n.package == *sel || n.origin == *sel)
                        {
                            merged.remove(&key).is_some()
                        } else {
                            false
                        }
                    } else {
                        merged.remove(&key).is_some()
                    };
                    if removed {
                        conflicts.retain(|c| !c.subject.starts_with(&subject));
                    }
                }
                NodeAction::RemoveAll => {
                    let removed_keys: Vec<NodeKey> = merged
                        .iter()
                        .filter(|(k, n)| {
                            k.tag == raw.tag
                                && n.origin != BASE_ORIGIN
                                && raw
                                    .tools
                                    .selector
                                    .as_deref()
                                    .is_none_or(|s| n.package == s || n.origin == s)
                        })
                        .map(|(k, _)| k.clone())
                        .collect();
                    for rk in removed_keys {
                        let sub = format_subject(&rk);
                        merged.remove(&rk);
                        conflicts.retain(|c| !c.subject.starts_with(&sub));
                    }
                }
                NodeAction::Replace => {
                    conflicts.retain(|c| !c.subject.starts_with(&subject));
                    merged.insert(key, MergedNode::from_raw(raw));
                }
                NodeAction::Strict => {
                    let want = MergedNode::from_raw(raw);
                    if let Some(existing) = merged.get(&key) {
                        if !existing.structurally_equal(&want) {
                            bail!(
                                "Android manifest `tools:node=\"strict\"` conflict on {subject}: {} differs from {}.",
                                existing.origin,
                                raw.origin
                            );
                        }
                    } else {
                        merged.insert(key, want);
                    }
                }
                NodeAction::Merge | NodeAction::MergeOnlyAttributes => {
                    if let Some(existing) = merged.get_mut(&key) {
                        apply_author_node_merge(existing, raw, &key, &subject, conflicts)?;
                    } else {
                        merged.insert(key, MergedNode::from_raw(raw));
                    }
                }
            }
        }
    }

    Ok(merged)
}

fn merge_peer_group(
    key: &NodeKey,
    subject: &str,
    entries: &[&RawElement],
    conflicts: &mut Vec<PendingConflict>,
) -> Result<MergedNode> {
    // If any peer carries `tools:node="replace"`, those replace non-replacing peers order-independently.
    let replacers: Vec<&RawElement> = entries
        .iter()
        .copied()
        .filter(|e| e.tools.node == NodeAction::Replace)
        .collect();
    let effective: Vec<&RawElement> = if !replacers.is_empty() {
        replacers
    } else {
        entries.to_vec()
    };

    let mut attrs: BTreeMap<String, AttrVal> = BTreeMap::new();
    let mut all_attr_keys: BTreeSet<String> = BTreeSet::new();
    let mut peer_attr_removes: BTreeSet<String> = BTreeSet::new();
    for e in &effective {
        all_attr_keys.extend(e.attrs.keys().cloned());
        peer_attr_removes.extend(e.tools.remove_attrs.iter().cloned());
    }
    for rk in &peer_attr_removes {
        all_attr_keys.remove(rk);
    }

    for ak in all_attr_keys {
        if apply_commutative_attr(key, &ak, None, &effective, &mut attrs)? {
            continue;
        }
        // Check if any peer explicitly specifies `tools:replace` for this attribute.
        let replacing: Vec<&AttrVal> = effective
            .iter()
            .filter(|e| e.tools.replace_all_attrs || e.tools.replace_attrs.contains(&ak))
            .filter_map(|e| e.attrs.get(&ak))
            .collect();
        let source_vals: Vec<AttrVal> = if !replacing.is_empty() {
            replacing.into_iter().cloned().collect()
        } else {
            effective
                .iter()
                .filter_map(|e| e.attrs.get(&ak).cloned())
                .collect()
        };
        merge_single_attr(&mut attrs, subject, &ak, &source_vals, conflicts);
    }

    let children = merge_nested_children_peers(subject, &effective, conflicts)?;
    let first = effective[0];
    Ok(MergedNode {
        tag: key.tag.clone(),
        attrs,
        children,
        origin: first.origin.clone(),
        package: first.package.clone(),
    })
}

fn merge_peer_into_base(
    base: &mut MergedNode,
    peer: &MergedNode,
    key: &NodeKey,
    subject: &str,
    conflicts: &mut Vec<PendingConflict>,
) -> Result<()> {
    let mut all_keys: BTreeSet<String> = base.attrs.keys().cloned().collect();
    all_keys.extend(peer.attrs.keys().cloned());
    for ak in all_keys {
        if merge_commutative_pair(
            key,
            &ak,
            base.attrs.get(&ak).cloned(),
            peer.attrs.get(&ak).cloned(),
            &mut base.attrs,
        )? {
            continue;
        }
        if let Some(pv) = peer.attrs.get(&ak) {
            merge_single_attr(
                &mut base.attrs,
                subject,
                &ak,
                std::slice::from_ref(pv),
                conflicts,
            );
        }
    }
    merge_merged_children(base, &peer.children, subject, conflicts)?;
    Ok(())
}

fn apply_author_node_merge(
    existing: &mut MergedNode,
    author: &RawElement,
    key: &NodeKey,
    subject: &str,
    conflicts: &mut Vec<PendingConflict>,
) -> Result<()> {
    // Handle commutative attributes when author doesn't force `tools:replace`/`tools:remove`.
    let mut remaining_author_attrs = BTreeMap::new();
    for (ak, av) in &author.attrs {
        let explicit = author.tools.replace_all_attrs
            || author.tools.replace_attrs.contains(ak)
            || author.tools.remove_attrs.contains(ak);
        if !explicit
            && merge_commutative_pair(
                key,
                ak,
                existing.attrs.get(ak).cloned(),
                Some(av.clone()),
                &mut existing.attrs,
            )?
        {
            conflicts.retain(|c| !(c.subject == subject && c.attr == *ak));
            continue;
        }
        remaining_author_attrs.insert(ak.clone(), av.clone());
    }
    apply_author_attrs(
        &mut existing.attrs,
        subject,
        &remaining_author_attrs,
        &author.tools,
        conflicts,
    )?;

    if author.tools.node == NodeAction::MergeOnlyAttributes {
        existing.children.clear();
        for ch in &author.children {
            if !matches!(ch.tools.node, NodeAction::Remove | NodeAction::RemoveAll) {
                existing.children.push(MergedNode::from_raw(ch));
            }
        }
        return Ok(());
    }

    // Merge author's nested children with full `tools:` support.
    for ch in &author.children {
        if is_keyed_nested_child(&ch.tag) {
            let ck = node_key(ch);
            let csub = format!("{subject} > {}", format_subject(&ck));
            match ch.tools.node {
                NodeAction::Remove => {
                    existing
                        .children
                        .retain(|e| !(e.tag == ck.tag && nested_key_of(e) == ck.key));
                    conflicts.retain(|c| !c.subject.starts_with(&csub));
                }
                NodeAction::RemoveAll => {
                    existing.children.retain(|e| e.tag != ch.tag);
                    conflicts
                        .retain(|c| !c.subject.starts_with(&format!("{subject} > <{}", ch.tag)));
                }
                NodeAction::Replace => {
                    existing
                        .children
                        .retain(|e| !(e.tag == ck.tag && nested_key_of(e) == ck.key));
                    conflicts.retain(|c| !c.subject.starts_with(&csub));
                    existing.children.push(MergedNode::from_raw(ch));
                }
                _ => {
                    if let Some(pos) = existing
                        .children
                        .iter()
                        .position(|e| e.tag == ck.tag && nested_key_of(e) == ck.key)
                    {
                        apply_author_node_merge(
                            &mut existing.children[pos],
                            ch,
                            &ck,
                            &csub,
                            conflicts,
                        )?;
                    } else {
                        existing.children.push(MergedNode::from_raw(ch));
                    }
                }
            }
        } else {
            let node = MergedNode::from_raw(ch);
            match ch.tools.node {
                NodeAction::Remove => {
                    let target = node.canonical_xml();
                    existing.children.retain(|e| e.canonical_xml() != target);
                }
                NodeAction::RemoveAll => {
                    existing.children.retain(|e| e.tag != ch.tag);
                }
                _ => {
                    let rendered = node.canonical_xml();
                    if !existing
                        .children
                        .iter()
                        .any(|e| e.canonical_xml() == rendered)
                    {
                        existing.children.push(node);
                    }
                }
            }
        }
    }
    Ok(())
}

fn is_keyed_nested_child(tag: &str) -> bool {
    matches!(tag, "meta-data" | "property")
}

fn nested_key_of(node: &MergedNode) -> String {
    node.attrs
        .get("android:name")
        .or_else(|| node.attrs.get("name"))
        .map(|a| a.value.clone())
        .unwrap_or_default()
}

fn merge_nested_children_peers(
    parent_subject: &str,
    peers: &[&RawElement],
    conflicts: &mut Vec<PendingConflict>,
) -> Result<Vec<MergedNode>> {
    let mut keyed_decls: BTreeMap<NodeKey, Vec<&RawElement>> = BTreeMap::new();
    let mut keyed_removals: Vec<RemovalSpec> = Vec::new();
    let mut unkeyed_decls: Vec<&RawElement> = Vec::new();
    let mut unkeyed_removed_xml: BTreeSet<String> = BTreeSet::new();
    let mut unkeyed_remove_all_tags: BTreeSet<String> = BTreeSet::new();

    for p in peers {
        for ch in &p.children {
            if is_keyed_nested_child(&ch.tag) {
                match ch.tools.node {
                    NodeAction::Remove => keyed_removals.push(RemovalSpec {
                        key: Some(node_key(ch)),
                        tag: ch.tag.clone(),
                        selector: ch.tools.selector.clone(),
                        from_origin: ch.origin.clone(),
                    }),
                    NodeAction::RemoveAll => keyed_removals.push(RemovalSpec {
                        key: None,
                        tag: ch.tag.clone(),
                        selector: ch.tools.selector.clone(),
                        from_origin: ch.origin.clone(),
                    }),
                    _ => keyed_decls.entry(node_key(ch)).or_default().push(ch),
                }
            } else {
                match ch.tools.node {
                    NodeAction::Remove => {
                        unkeyed_removed_xml.insert(MergedNode::from_raw(ch).canonical_xml());
                    }
                    NodeAction::RemoveAll => {
                        unkeyed_remove_all_tags.insert(ch.tag.clone());
                    }
                    _ => unkeyed_decls.push(ch),
                }
            }
        }
    }

    for (ck, entries) in &mut keyed_decls {
        entries.retain(|e| {
            !keyed_removals
                .iter()
                .any(|rm| rm.matches(ck, &e.origin, &e.package))
        });
    }
    keyed_decls.retain(|_, v| !v.is_empty());

    let mut out = Vec::new();
    for (ck, entries) in keyed_decls {
        let csub = format!("{parent_subject} > {}", format_subject(&ck));
        out.push(merge_peer_group(&ck, &csub, &entries, conflicts)?);
    }

    let mut unkeyed_dedup: BTreeMap<String, MergedNode> = BTreeMap::new();
    for ch in unkeyed_decls {
        if unkeyed_remove_all_tags.contains(&ch.tag) {
            continue;
        }
        let m = MergedNode::from_raw(ch);
        let xml = m.canonical_xml();
        if unkeyed_removed_xml.contains(&xml) {
            continue;
        }
        unkeyed_dedup.entry(xml).or_insert(m);
    }
    out.extend(unkeyed_dedup.into_values());
    Ok(out)
}

fn merge_merged_children(
    base: &mut MergedNode,
    incoming: &[MergedNode],
    parent_subject: &str,
    conflicts: &mut Vec<PendingConflict>,
) -> Result<()> {
    for ch in incoming {
        if is_keyed_nested_child(&ch.tag) {
            let ck = NodeKey {
                tag: ch.tag.clone(),
                key: nested_key_of(ch),
            };
            let csub = format!("{parent_subject} > {}", format_subject(&ck));
            if let Some(pos) = base
                .children
                .iter()
                .position(|e| e.tag == ck.tag && nested_key_of(e) == ck.key)
            {
                merge_peer_into_base(&mut base.children[pos], ch, &ck, &csub, conflicts)?;
            } else {
                base.children.push(ch.clone());
            }
        } else {
            let rendered = ch.canonical_xml();
            if !base.children.iter().any(|e| e.canonical_xml() == rendered) {
                base.children.push(ch.clone());
            }
        }
    }
    Ok(())
}

pub(super) fn merge_unkeyed_list<F>(
    base_list: &[RawElement],
    peers: &[ParsedManifest],
    author: Option<&ParsedManifest>,
    get: F,
    _label: &str,
) -> Vec<MergedNode>
where
    F: Fn(&ParsedManifest) -> &[RawElement],
{
    let mut items: BTreeMap<String, MergedNode> = BTreeMap::new();
    for b in base_list {
        let m = MergedNode::from_raw(b);
        items.entry(m.canonical_xml()).or_insert(m);
    }

    let mut peer_removed: BTreeSet<String> = BTreeSet::new();
    let mut peer_remove_all_tags: BTreeSet<String> = BTreeSet::new();
    let mut peer_decls: Vec<MergedNode> = Vec::new();
    for p in peers {
        for raw in get(p) {
            match raw.tools.node {
                NodeAction::Remove => {
                    peer_removed.insert(MergedNode::from_raw(raw).canonical_xml());
                }
                NodeAction::RemoveAll => {
                    peer_remove_all_tags.insert(raw.tag.clone());
                }
                _ => peer_decls.push(MergedNode::from_raw(raw)),
            }
        }
    }
    for m in peer_decls {
        if peer_remove_all_tags.contains(&m.tag) {
            continue;
        }
        let xml = m.canonical_xml();
        if peer_removed.contains(&xml) {
            continue;
        }
        items.entry(xml).or_insert(m);
    }

    if let Some(auth) = author {
        for raw in get(auth) {
            match raw.tools.node {
                NodeAction::Remove => {
                    let target = MergedNode::from_raw(raw).canonical_xml();
                    items.remove(&target);
                }
                NodeAction::RemoveAll => {
                    items.retain(|_, v| v.tag != raw.tag);
                }
                _ => {
                    let m = MergedNode::from_raw(raw);
                    items.entry(m.canonical_xml()).or_insert(m);
                }
            }
        }
    }
    items.into_values().collect()
}

/// Applies Android's commutative merge rules across peer elements (`uses-feature`, `uses-permission`,
/// `uses-library`, `uses-native-library`). Returns `Ok(true)` if the attribute was handled.
fn apply_commutative_attr(
    key: &NodeKey,
    attr: &str,
    base: Option<&AttrVal>,
    peers: &[&RawElement],
    out: &mut BTreeMap<String, AttrVal>,
) -> Result<bool> {
    match (key.tag.as_str(), attr) {
        ("uses-feature" | "uses-library" | "uses-native-library", "android:required") => {
            // In Android manifests, omitting `android:required` defaults to `"true"`.
            // `required="true"` wins over `required="false"`.
            let any_true = base.is_some_and(|b| b.value != "false")
                || peers.iter().any(|p| {
                    p.attrs
                        .get("android:required")
                        .map(|a| a.value != "false")
                        .unwrap_or(true)
                });
            let origin = peers
                .iter()
                .find_map(|p| {
                    let a = p.attrs.get("android:required")?;
                    (a.value == if any_true { "true" } else { "false" }).then(|| a.origin.clone())
                })
                .or_else(|| base.map(|b| b.origin.clone()))
                .unwrap_or_else(|| peers[0].origin.clone());
            out.insert(
                "android:required".to_owned(),
                AttrVal {
                    value: if any_true { "true" } else { "false" }.to_owned(),
                    origin,
                },
            );
            Ok(true)
        }
        ("uses-feature", "android:glEsVersion" | "android:version") => {
            let mut best: Option<(u32, AttrVal)> = None;
            if let Some(b) = base {
                let n = parse_hex_or_dec(&b.value, &b.origin, attr)?;
                best = Some((n, b.clone()));
            }
            for p in peers {
                if let Some(a) = p.attrs.get(attr) {
                    let n = parse_hex_or_dec(&a.value, &a.origin, attr)?;
                    if best.as_ref().is_none_or(|(cur, _)| n > *cur) {
                        best = Some((n, a.clone()));
                    }
                }
            }
            if let Some((_, win)) = best {
                out.insert(attr.to_owned(), win);
            }
            Ok(true)
        }
        ("uses-permission" | "uses-permission-sdk-23", "android:maxSdkVersion") => {
            // Unbounded (omitted) wins over any finite `maxSdkVersion`; otherwise max wins.
            let any_unbounded = peers
                .iter()
                .any(|p| !p.attrs.contains_key("android:maxSdkVersion"));
            if any_unbounded {
                out.remove("android:maxSdkVersion");
                return Ok(true);
            }
            let mut best: Option<(u32, AttrVal)> = None;
            if let Some(b) = base {
                let n = parse_sdk_int(&b.value, &b.origin, "maxSdkVersion")?;
                best = Some((n, b.clone()));
            }
            for p in peers {
                if let Some(a) = p.attrs.get("android:maxSdkVersion") {
                    let n = parse_sdk_int(&a.value, &a.origin, "maxSdkVersion")?;
                    if best.as_ref().is_none_or(|(cur, _)| n > *cur) {
                        best = Some((n, a.clone()));
                    }
                }
            }
            if let Some((_, win)) = best {
                out.insert("android:maxSdkVersion".to_owned(), win);
            }
            Ok(true)
        }
        _ => Ok(false),
    }
}

fn merge_commutative_pair(
    key: &NodeKey,
    attr: &str,
    a: Option<AttrVal>,
    b: Option<AttrVal>,
    out: &mut BTreeMap<String, AttrVal>,
) -> Result<bool> {
    match (key.tag.as_str(), attr) {
        ("uses-feature" | "uses-library" | "uses-native-library", "android:required") => {
            let a_true = a.as_ref().is_none_or(|v| v.value != "false");
            let b_true = b.as_ref().is_none_or(|v| v.value != "false");
            let any_true = a_true || b_true;
            let origin = a
                .as_ref()
                .filter(|v| (v.value != "false") == any_true)
                .or(b.as_ref())
                .map(|v| v.origin.clone())
                .unwrap_or_else(|| BASE_ORIGIN.to_owned());
            out.insert(
                "android:required".to_owned(),
                AttrVal {
                    value: if any_true { "true" } else { "false" }.to_owned(),
                    origin,
                },
            );
            Ok(true)
        }
        ("uses-feature", "android:glEsVersion" | "android:version") => {
            let mut best: Option<(u32, AttrVal)> = None;
            for item in [a, b].into_iter().flatten() {
                let n = parse_hex_or_dec(&item.value, &item.origin, attr)?;
                if best.as_ref().is_none_or(|(cur, _)| n > *cur) {
                    best = Some((n, item));
                }
            }
            if let Some((_, win)) = best {
                out.insert(attr.to_owned(), win);
            }
            Ok(true)
        }
        ("uses-permission" | "uses-permission-sdk-23", "android:maxSdkVersion") => {
            match (a, b) {
                (None, _) | (_, None) => {
                    out.remove("android:maxSdkVersion");
                }
                (Some(va), Some(vb)) => {
                    let na = parse_sdk_int(&va.value, &va.origin, "maxSdkVersion")?;
                    let nb = parse_sdk_int(&vb.value, &vb.origin, "maxSdkVersion")?;
                    out.insert(
                        "android:maxSdkVersion".to_owned(),
                        if nb > na { vb } else { va },
                    );
                }
            }
            Ok(true)
        }
        _ => Ok(false),
    }
}

fn parse_hex_or_dec(raw: &str, origin: &str, attr: &str) -> Result<u32> {
    let s = raw.trim();
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16)
            .map_err(|_| format!("{origin} declares invalid `{attr}=\"{raw}\"`.").into())
    } else {
        s.parse::<u32>()
            .map_err(|_| format!("{origin} declares invalid `{attr}=\"{raw}\"`.").into())
    }
}

fn format_subject(key: &NodeKey) -> String {
    if key.key.is_empty() {
        format!("<{}>", key.tag)
    } else if key.tag == "uses-feature" {
        if let Some(name) = key.key.strip_prefix("name:") {
            format!("<uses-feature android:name=\"{name}\">")
        } else {
            "<uses-feature android:glEsVersion>".to_owned()
        }
    } else if key.tag == "attribution" {
        format!("<attribution android:tag=\"{}\">", key.key)
    } else {
        format!("<{} android:name=\"{}\">", key.tag, key.key)
    }
}
