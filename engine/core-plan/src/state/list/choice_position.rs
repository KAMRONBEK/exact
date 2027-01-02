//! Keyboard navigation over the keys of a virtualized list (LLP 1172.015 E11).
use super::*;
use crate::vocab::{PropId, StyleId};
use crate::{node_bindings, BindingKey};
use exact_core_regions::template::Enclosing;

// Bound a missed prefix independently of the number of files in a directory.
const SEARCH_ROWS: usize = 4096;

struct Choice {
    role: Option<Vec<Step>>,
    blocked: Vec<Vec<Step>>,
    label: Option<Vec<Step>>,
    text: Option<Vec<Step>>,
}

fn member_id(role: &str) -> Option<u32> {
    role.split_ascii_whitespace().find_map(|word| {
        crate::catalog::ROLES
            .iter()
            .find(|(token, _)| token.eq_ignore_ascii_case(word))
            .map(|&(_, id)| id)
    })
}

impl Choice {
    fn read(
        p: &Plan,
        root: NodesId,
        member: Option<u32>,
        typing: bool,
        skip_aria_disabled: bool,
    ) -> Option<Self> {
        let node = p.node(root);
        let bindings = || node_bindings(p, &node).rev();
        let lower = |b: exact_plan::BindingsRow| exact_core_eval::lower(&p.code_at(b.expr)).ok();
        let mut blocked = Vec::new();
        for prop in [
            PropId::Disabled,
            PropId::Inert,
            PropId::AccessibilityElementsHidden,
            PropId::AccessibilityDisabled,
        ] {
            if prop == PropId::AccessibilityDisabled && !skip_aria_disabled {
                continue;
            }
            if let Some(b) = bindings().find(|b| b.is_prop(prop)) {
                blocked.push(lower(b)?);
            }
        }
        for style in [StyleId::Display, StyleId::Visibility] {
            if let Some(b) = bindings().find(|b| b.is_style(style)) {
                blocked.push(lower(b)?);
            }
        }
        let role = bindings().find(|b| b.is_prop(PropId::AccessibilityRole))?;
        let role = match role.direct_text(p) {
            Some(token) if member_id(token) == member => None,
            _ => Some(lower(role)?),
        };
        let mut label = None;
        let mut text = None;
        if typing {
            if let Some(b) = bindings().find(|b| b.is_prop(PropId::AccessibilityLabel)) {
                label = Some(lower(b)?);
            }
            let title = bindings().find(|b| b.is_prop(PropId::Text)).or_else(|| {
                // A conditional or compound title needs an explicit label.
                let mut children = p.nodes.iter().filter(|n| n.parent == Some(root));
                let child = children.next()?;
                if child.arm != node.arm
                    || children.next().is_some()
                    || p.regions.iter().any(|r| r.parent == Some(root))
                {
                    return None;
                }
                node_bindings(p, &child).rfind(|b| b.is_prop(PropId::Text))
            });
            text = title.and_then(lower);
        }
        Some(Self {
            role,
            blocked,
            label,
            text,
        })
    }

    fn accepts(
        &self,
        member: Option<u32>,
        mut read: impl FnMut(&[Step]) -> Option<Value>,
        named: Option<&dyn Fn(&str) -> bool>,
    ) -> Option<bool> {
        if let Some(role) = &self.role {
            let value = read(role)?;
            if member_id(value.as_str()?) != member {
                return Some(false);
            }
        }
        for test in &self.blocked {
            let value = read(test)?;
            let off = |word| word == "none" || crate::visibility::word(word) == Some(false);
            if value == Value::Bool(true) || value.as_str().is_some_and(off) {
                return Some(false);
            }
        }
        let Some(matches) = named else {
            return Some(true);
        };
        if let Some(label) = &self.label {
            let value = read(label)?;
            let text = value.as_str()?;
            if !text.trim_ascii().is_empty() {
                return Some(matches(text));
            }
        }
        Some(matches(read(self.text.as_ref()?)?.as_str()?))
    }
}

// Each branch introduces a lexical frame, including the value bound by some().
enum Template {
    Item(Choice),
    Skip,
    Branch(u32, Vec<Step>, Vec<Template>),
}

impl Template {
    fn read(
        p: &Plan,
        arm: exact_plan::ArmsId,
        member: Option<u32>,
        typing: bool,
        skip_aria_disabled: bool,
    ) -> Option<Self> {
        let mut roots = p
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.arm == Some(arm) && n.parent.is_none());
        let mut branches = p
            .regions
            .iter()
            .enumerate()
            .filter(|(_, r)| r.arm == Some(arm) && r.parent.is_none());
        match (roots.next(), branches.next()) {
            (Some((id, _)), None) if roots.next().is_none() => {
                let root = NodesId(id as u32);
                Some(
                    Choice::read(p, root, member, typing, skip_aria_disabled)
                        .map_or(Self::Skip, Self::Item),
                )
            }
            (None, Some((id, r)))
                if branches.next().is_none()
                    && matches!(
                        r.kind,
                        exact_plan::RegionKind::When | exact_plan::RegionKind::Match
                    ) =>
            {
                let subject = exact_core_eval::lower(&p.code_at(r.subject)).ok()?;
                let arms = r
                    .arms
                    .iter()
                    .map(|a| Self::read(p, a, member, typing, skip_aria_disabled))
                    .collect::<Option<_>>()?;
                Some(Self::Branch(id as u32, subject, arms))
            }
            _ => None,
        }
    }

    fn accepts(
        &self,
        p: &Plan,
        scope: &mut dyn Scope,
        scratch: &mut exact_core_eval::Scratch,
        member: Option<u32>,
        named: Option<&dyn Fn(&str) -> bool>,
    ) -> Option<bool> {
        match self {
            Self::Skip => Some(false),
            Self::Item(item) => {
                item.accepts(member, |steps| scratch.run(steps, p, scope).ok(), named)
            }
            Self::Branch(region, subject, arms) => {
                let (arm, value) = match scratch.run(subject, p, scope).ok()? {
                    Value::Bool(taken) => (usize::from(!taken), None),
                    Value::Option(item) => (usize::from(item.is_none()), item.as_deref().cloned()),
                    _ => return None,
                };
                let frame = Enclosing {
                    region: *region,
                    context: Default::default(),
                    index: None,
                    value,
                    lazy: None,
                };
                within(&[frame], scope, |scope| {
                    arms.get(arm)?.accepts(p, scope, scratch, member, named)
                })
            }
        }
    }
}

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    /// The list and the logical position of the row that holds an item.
    pub(super) fn choice_row(&self, item: SlotId) -> Option<(SlotId, usize)> {
        let wrapper = self.core.layout_output(item)?.parent?;
        let id = self.core.layout_output(wrapper)?.parent?;
        let mut rows = self.list(id)?.mounted.iter();
        match rows.find(|m| m.slot == Some(wrapper))?.child {
            Child::Row(at) => Some((id, at)),
            _ => None,
        }
    }

    /// The list and logical position of a keyboard destination. Only the
    /// eligibility and name bindings run, in the enclosing row's lexical scope.
    pub fn choice_position(
        &self,
        focused: SlotId,
        key: &str,
        typing: bool,
        skip_aria_disabled: bool,
        starts: fn(&str, &str) -> bool,
        mounted: impl Fn(u32) -> bool,
    ) -> Option<(SlotId, usize)> {
        let (id, at) = self.choice_row(focused)?;
        let list = self.list(id)?;
        let arm = self
            .plan
            .regions
            .get(list.site.region as usize)?
            .arms
            .iter()
            .next()?;
        let reader = self.reader();
        let member = reader.get(focused)?.properties.role();
        let root = self.node_site(focused)?;
        let spec = if self.plan.node(root).arm == Some(arm) {
            Choice::read(&self.plan, root, member, typing, skip_aria_disabled).map(Template::Item)
        } else {
            Template::read(&self.plan, arm, member, typing, skip_aria_disabled)
        };
        let Some(spec) = spec else {
            // An opaque template leaves the keys with the mounted controls.
            let rows = list.mounted.iter().filter_map(|m| {
                let Child::Row(i) = m.child else { return None };
                let item = reader.child_order(m.slot?).get(0)?;
                Some((i, reader.number(item)?))
            });
            let accepts = |&(_, node): &(usize, u32)| mounted(node);
            let (i, _) = if typing {
                let start = at + usize::from(key.chars().count() == 1);
                rows.clone()
                    .filter(|&(i, _)| i >= start)
                    .chain(rows.filter(|&(i, _)| i < start))
                    .take(SEARCH_ROWS)
                    .find(accepts)
            } else {
                match key {
                    "Home" => rows.into_iter().find(accepts),
                    "End" => rows.rev().find(accepts),
                    _ => None,
                }
            }?;
            return (i != at).then_some((id, i));
        };
        let state = self.state.as_ref()?;
        let changes = BTreeMap::new();
        let mut image = Image::<DATA>::new(state, &changes);
        let mut scratch = exact_core_eval::Scratch::default();
        let named = |name: &str| starts(name, key);
        let named = typing.then_some(&named as &dyn Fn(&str) -> bool);
        within(&list.site.frames, &mut image, |scope| {
            let mut accepts = |&i: &usize| {
                let row = Enclosing {
                    region: list.site.region,
                    context: list.site.context.clone(),
                    index: Some(i),
                    value: Some(list.row(i).item.clone()),
                    lazy: None,
                };
                within(&[row], scope, |scope| {
                    spec.accepts(&self.plan, scope, &mut scratch, member, named)
                }) == Some(true)
            };
            let len = list.len();
            let position = if typing {
                let start = at + usize::from(key.chars().count() == 1);
                (start..len).chain(0..start).take(SEARCH_ROWS).find(accepts)
            } else {
                match key {
                    "Next" => (at + 1..len).find(accepts),
                    "Previous" => (0..at).rev().find(accepts),
                    "Home" => (0..len).find(accepts),
                    "End" => (0..len).rev().find(accepts),
                    "PageDown" | "PageUp" => {
                        // Leave one row of overlap and move at least one item.
                        let index = list.index.borrow();
                        let height = f64::from(self.list_port(id)?.height);
                        let step = (height - index.height(at)?).max(0.);
                        let top = index.prefix(at)?;
                        if key == "PageDown" {
                            let page = index
                                .row_at(top + step)
                                .ok()?
                                .unwrap_or(len - 1)
                                .max(at + 1);
                            (page..len)
                                .find(&mut accepts)
                                .or_else(|| (at + 1..page).rev().find(accepts))
                        } else {
                            let page = index
                                .row_at((top - step).max(0.))
                                .ok()??
                                .min(at.checked_sub(1)?);
                            (0..=page)
                                .rev()
                                .find(&mut accepts)
                                .or_else(|| (page + 1..at).find(accepts))
                        }
                    }
                    _ => None,
                }
            }?;
            (position != at).then_some((id, position))
        })
    }
}

#[test]
fn each_choice_uses_its_own_arm() {
    use crate::IntoPlan;
    for (group, body, key, expected) in [
        (
            "listbox",
            r#"button i.toString() testId=i.toString() height=40 role="option" disabled=(i > 0 && i < 497)"#,
            "Next",
            497,
        ),
        (
            "tree",
            r#"match (i >= 497 ? some(i) : none):
          some(file):
            button (file == 497 ? "Zip" : "Readme") height=40 role="treeitem" disabled=(file == 499)
          none:
            button "Folder" height=40 role="treeitem" testId=i.toString()"#,
            "z",
            497,
        ),
        (
            "listbox",
            r#"if i == 497 || i == 499:
          text "Header" height=40
        else:
          button i.toString() testId=i.toString() height=40 role="option" disabled=(i == 498)"#,
            "End",
            496,
        ),
        (
            "listbox",
            r#"for j in range(1) key=j:
          button i.toString() testId=i.toString() height=40 role="option""#,
            "End",
            2,
        ),
    ] {
        let mut p = contract::compile(&format!(
            r#"component App:
  view:
    list virtualized=false role="{group}" height=120 aria-multiselectable=true:
      for i in range(500) key=i:
        {body}
"#
        ))
        .unwrap();
        // Contract and admission require a single element. Turn on the window
        // after admission to exercise the arm evaluator below that boundary.
        let mut admitted = Admitted::<true, { u32::MAX }>::new(&p, crate::tests::DYNAMIC).unwrap();
        let yes = p
            .bindings
            .iter()
            .find(|b| crate::literal_value(&p, b) == Some(Value::Bool(true)))
            .unwrap()
            .expr;
        p.bindings
            .to_mut()
            .iter_mut()
            .find(|b| b.is_prop(PropId::Virtualized))
            .unwrap()
            .expr = yes;
        admitted.plan = p.into_plan();
        let s = admitted
            .boot(1, Constraints::new(120 * 64, 120 * 64), "/", 0.)
            .unwrap();
        let first = s.target("0").unwrap();
        assert_eq!(
            s.choice_position(
                first,
                key,
                key == "z",
                true,
                |name, _| name == "Zip",
                |node| s.reader().number(s.target("2").unwrap()) == Some(node)
            )
            .map(|(_, i)| i),
            Some(expected),
            "{group}"
        );
    }
}

#[test]
fn reads_the_final_binding_and_only_simple_titles() {
    let mut p = contract::compile(r#"component App:
  state picked = 0
  action pick(i: number):
    picked = i
  view:
    list virtualized=true role="listbox" height=120 estimated-item-height=40:
      for i in range(500) key=i:
        row testId=i.toString() role="option" press=pick(i) height=40 inert=(i == 498) visibility=(i == 499 ? "collapse" : "visible") aria-hidden=false aria-label=(i == 401 ? "Zebra" : ""):
          if i > 0:
            text "Badge"
          text "Zoom"
"#).unwrap();
    // Give the root two bindings for the same property.
    let earlier = p
        .bindings
        .to_mut()
        .iter_mut()
        .find(|b| b.is_prop(PropId::Inert))
        .unwrap();
    earlier.id = PropId::AccessibilityElementsHidden as u16;
    // Like the hosts whose scene carries the style.
    let links = crate::Links {
        columns: Some(
            &const {
                crate::ColumnLink {
                    visibility: true,
                    ..crate::COLUMNS
                }
            },
        ),
        property_mask: crate::tests::DYNAMIC.property_mask | crate::HIDDEN_TEXT,
        ..crate::tests::DYNAMIC
    };
    let space = Constraints::new(120 * 64, 120 * 64);
    let s = boot_selected(&p, 1, space, "/", 0.0, links).unwrap();
    let first = s.target("0").unwrap();
    let go = |key, typing| {
        s.choice_position(
            first,
            key,
            typing,
            true,
            |name, _| name.starts_with('Z'),
            |_| unreachable!(),
        )
        .map(|(_, i)| i)
    };
    assert_eq!((go("End", false), go("z", true)), (Some(498), Some(401)));
}
