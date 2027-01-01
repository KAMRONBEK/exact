//! A view command finds its view within one component instance, such as a route visit.
use super::local_ids::{path, slot_counts, Slots};
use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// The module tag and literal id that a command names.
type Target = (String, String);

/// The attribute that addresses a mounted module view to its host.
pub const VIEW_ADDRESS: &str = "@exact:id";

fn commands(body: &mut [Stmt], visit: &mut impl FnMut(&str, &mut [Expr])) {
    for stmt in body {
        match stmt {
            Stmt::Command { name, args, .. }
            | Stmt::Send {
                source: name, args, ..
            } => visit(name, args),
            Stmt::If {
                then, otherwise, ..
            } => {
                commands(then, visit);
                commands(otherwise, visit);
            }
            Stmt::Match { some, none, .. } => {
                commands(&mut some.1, visit);
                commands(none, visit);
            }
            Stmt::MatchArms { arms, .. } => {
                for arm in arms {
                    commands(&mut arm.body, visit);
                }
            }
            Stmt::Call { body, .. } => commands(body, visit),
            _ => {}
        }
    }
}

fn target<'a>(args: &'a mut [Expr], tag: &str) -> Option<(&'a mut Expr, Target)> {
    args.iter_mut().find_map(|arg| match arg {
        Expr::NamedArg(key, value, _) if key == "target" => match &**value {
            Expr::Str(id, _) if !id.is_empty() => {
                let target = (tag.to_owned(), id.clone());
                Some((&mut **value, target))
            }
            _ => None,
        },
        _ => None,
    })
}

fn placed(nodes: &[Node], copies: u8, slots: &Slots, out: &mut BTreeMap<Target, u8>) {
    for node in nodes {
        if let Node::Element { tag, attrs, .. } = node {
            for a in attrs.iter().filter(|a| a.name == "id") {
                if let Expr::Str(id, _) = &a.value {
                    let n = out.entry((tag.clone(), id.clone())).or_default();
                    *n = (*n + copies).min(2);
                }
            }
        }
        for child in node.child_lists().flatten() {
            let copies = (copies * local_ids::copies(node, child, slots)).min(2);
            placed(std::slice::from_ref(child), copies, slots, out);
        }
    }
}

fn address(target: &Target, at: Span) -> Expr {
    let id = Expr::Str(target.1.clone(), at);
    let mut address = path(false, at, ":t".into());
    if let Expr::Template(parts, _) = &mut address {
        parts.push(TemplatePart::Expr(Expr::Call(
            LOCAL_ID_KEY.into(),
            vec![id].into(),
            at,
        )));
    }
    address
}

/// Whether `target` is an address that [`qualify`] gave a command and its view.
pub fn is_view_address(target: &Expr) -> bool {
    matches!(target, Expr::Template(parts, _)
        if matches!(parts.last(), Some(TemplatePart::Expr(Expr::Call(name, ..))) if name == LOCAL_ID_KEY))
}

/// Give each command and the one view it names in its own component an address
/// for the instance. Returns the components that need their instance's path.
///
/// Lowering checks every target left as written against the whole program:
/// the root's, one whose id its component does not place exactly once, and one
/// that a component without such a view commands too.
pub(super) fn qualify(file: &mut File) -> BTreeSet<String> {
    let tags: BTreeMap<String, String> = file
        .modules
        .iter()
        .filter_map(|m| Some((m.name.clone(), m.command_view.clone()?)))
        .collect();
    let mut needed = BTreeSet::new();
    if tags.is_empty() {
        return needed;
    }
    let mut foreign = BTreeSet::new();
    let mut own = BTreeMap::new();
    let slots = slot_counts(file);
    for (i, c) in file.components.iter_mut().enumerate() {
        let mut targets = BTreeSet::new();
        for action in &mut c.actions {
            commands(&mut action.body, &mut |name, args| {
                targets.extend(
                    tags.get(name)
                        .and_then(|tag| target(args, tag))
                        .map(|t| t.1),
                );
            });
        }
        if targets.is_empty() {
            continue;
        }
        let mut places = BTreeMap::new();
        placed(&c.view, 1, &slots, &mut places);
        for target in targets {
            if places.get(&target).is_none_or(|n| *n == 0) {
                foreign.insert(target);
                continue;
            }
            // An element with another tag makes the id ambiguous too.
            let same_id = places.iter().filter(|((_, id), _)| *id == target.1);
            if i != 0 && same_id.map(|(_, n)| u32::from(*n)).sum::<u32>() == 1 {
                own.entry(i).or_insert_with(BTreeSet::new).insert(target);
            }
        }
    }
    for (i, mut targets) in own {
        targets.retain(|t| !foreign.contains(t));
        if targets.is_empty() {
            continue;
        }
        let c = &mut file.components[i];
        for action in &mut c.actions {
            commands(&mut action.body, &mut |name, args| {
                if let Some((value, t)) = tags.get(name).and_then(|tag| target(args, tag)) {
                    if targets.contains(&t) {
                        *value = address(&t, value.span());
                    }
                }
            });
        }
        mark(&mut c.view, &targets);
        needed.insert(c.name.clone());
    }
    needed
}

fn mark(nodes: &mut [Node], targets: &BTreeSet<Target>) {
    for node in nodes {
        if let Node::Element { tag, attrs, .. } = node {
            let found = attrs.iter().find_map(|a| match &a.value {
                Expr::Str(id, at) if a.name == "id" => {
                    let target = (tag.clone(), id.clone());
                    targets.contains(&target).then(|| address(&target, *at))
                }
                _ => None,
            });
            if let Some(value) = found {
                attrs.push(Attr {
                    name: VIEW_ADDRESS.into(),
                    span: value.span(),
                    value,
                    written: false,
                });
            }
        }
        for children in node.child_lists_mut() {
            mark(children, targets);
        }
    }
}
