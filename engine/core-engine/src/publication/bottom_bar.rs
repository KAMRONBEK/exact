//! A bottom bar names a scroller under the bar’s layout parent in the same visit.
use super::*;
#[cfg(exact_native)]
use exact_core::scene_delta::PendingChange;
use exact_core::scene_delta::ReaderProjection;
#[cfg(exact_native)]
use exact_scene::ScrollPolicy;

/// A `scroll` or `list`, or a native view that can hand out its scroll view.
#[cfg(exact_native)]
pub(super) fn takes_space(kind: Kind) -> bool {
    matches!(kind, Kind::Scroll | Kind::NativeView)
}

fn bar<R>(row: &TextNode, read: impl FnOnce(&str, f32) -> R) -> Option<R> {
    let set = row.properties.carried()?;
    let text = carried::column_text(set.as_ref(), PropId::ScrollContentInset)?;
    text.with_str(|value| {
        let (id, gap) = exact_schema::safe_area::bottom_bar(value)?;
        Some(read(id, gap))
    })
}

fn parent(row: &TextNode) -> Option<SlotId> {
    if row
        .properties
        .string(StringProperty::NavigationKey)
        .is_some()
    {
        return None;
    }
    row.layout?.parent
}

fn scopes<'a>(reader: &'a ReaderProjection, row: &TextNode) -> impl Iterator<Item = SlotId> + 'a {
    core::iter::successors(parent(row), |&id| reader.with_row(id, parent).flatten())
}

fn matching_bars<'a>(
    reader: &'a ReaderProjection,
    scope: SlotId,
    id: &'a str,
) -> impl Iterator<Item = (f32, f32)> + 'a {
    let order = reader.child_order(scope);
    (0..order.len()).filter_map(move |i| {
        reader.with_row(order.get(i)?, |row| {
            if row.layout?.display == Display::None {
                return None;
            }
            bar(row, |target, gap| {
                (id == target && parent(row) == Some(scope)).then(|| (row.frame()[3], gap))
            })?
        })?
    })
}

// Consult the ID index only after a bar matches. Walking the subtree would
// visit every mounted list row on each change of the bar’s height.
fn unique(reader: &ReaderProjection, scope: SlotId, port: SlotId, target: &str) -> bool {
    let mut unique = true;
    reader.visit_named(|other| {
        if other.id != port
            && other
                .properties
                .string(StringProperty::Id)
                .is_some_and(|id| id == target)
            && scopes(reader, other).any(|id| id == scope)
        {
            unique = false;
        }
        unique
    });
    unique
}

/// Overlapping bars occupy one band. Only the document needs the gap after
/// its last row, so measure the content and indicator reservations separately.
pub(crate) fn reservation(reader: &ReaderProjection, port: &TextNode) -> (f32, f32) {
    let Some(id) = port.properties.string(StringProperty::Id) else {
        return (0., 0.);
    };
    id.with_str(|id| {
        let (mut content, mut track) = (0f32, 0f32);
        for scope in scopes(reader, port) {
            let mut bars = matching_bars(reader, scope, id).peekable();
            if bars.peek().is_none() || !unique(reader, scope, port.id, id) {
                continue;
            }
            for (height, gap) in bars {
                if height > 0. {
                    content = content.max(height + gap);
                    track = track.max(height);
                }
            }
        }
        (content, track)
    })
}

#[cfg(exact_native)]
pub(super) fn reserve(
    reader: &ReaderProjection,
    port: &TextNode,
    node: u32,
    sides: &mut exact_scene::Sides,
) {
    let (content, track) = reservation(reader, port);
    if track > 0. {
        let (policy, _) = sides.scroll_policies.entry(node.into()).or_insert_with(|| {
            (
                ScrollPolicy {
                    node,
                    ..Default::default()
                },
                String::new(),
            )
        });
        policy.content_bottom += content;
        policy.vertical_bottom += track;
    }
}

/// A mounted bar can change targets without moving either port. A former
/// target still has a policy in the last scene, even if it has no margins.
#[cfg(exact_native)]
pub(crate) fn refresh(
    reader: &ReaderProjection,
    numbers: &NodeNumbers,
    last: &Projection,
    change: &mut PendingChange,
) {
    let mut dirty = BTreeSet::new();
    let mut candidates = BTreeSet::new();
    let mut include = |row: &TextNode| {
        if bar(row, |_, _| ()).is_some() {
            dirty.extend(parent(row));
        }
        // Adding or renaming a second target can change the first one's inset.
        if row.properties.string(StringProperty::Id).is_some() {
            candidates.extend(scopes(reader, row));
        }
    };
    change.updated.iter().for_each(&mut include);
    for &id in &change.created {
        reader.with_row(id, &mut include);
    }
    let mut ports = BTreeSet::new();
    if !change.removed.is_empty() {
        for &id in &change.parents {
            candidates.insert(id);
            reader.with_row(id, |row| candidates.extend(scopes(reader, row)));
        }
        // A removed bar is absent from the current reader.
        for (policy, _) in last.tables.sides.scroll_policies.values() {
            let Some(id) = numbers.id(policy.node) else {
                continue;
            };
            reader.with_row(id, |row| {
                if scopes(reader, row).any(|scope| change.parents.contains(&scope)) {
                    ports.insert(id);
                }
            });
        }
    }
    if !dirty.is_empty() || !candidates.is_empty() {
        reader.for_each_named(|row| {
            let Some(at) = last.rows.index(row.id) else {
                return;
            };
            if !Kind::of(last.tables.items[at].node.kind).is_some_and(takes_space) {
                return;
            }
            // Only inspect parents on a port's path. A changed list can
            // itself have thousands of children.
            let Some(id) = row.properties.string(StringProperty::Id) else {
                return;
            };
            let affected = scopes(reader, row).any(|scope| {
                dirty.contains(&scope)
                    || candidates.contains(&scope)
                        && id.with_str(|name| matching_bars(reader, scope, name).next().is_some())
            });
            if affected {
                ports.insert(row.id);
            }
        });
    }
    for id in ports {
        if let Err(at) = change.updated.binary_search_by_key(&id, |row| row.id) {
            if let Some(row) = reader.get(id) {
                change.updated.insert(at, row);
            }
        }
    }
}
