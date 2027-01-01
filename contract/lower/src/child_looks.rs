//! The rows that an element's state gives a child it names (`:hover:`, then
//! `#dot:`): looks of the child that hold while the element is in the state.
//!
//! The parser has checked that the child is there, written in the same
//! component and outside any nested `for`. The rows come off the element
//! here and go onto each child of that name as it is lowered, so each arm of
//! an `if` can have one.

use super::*;
use crate::states::{longhands, look_refusal, refusal, refused_target, StateTarget};
use contract_syntax::state::{child_of, state_of};

/// An element whose children are being lowered, and what it says of them.
pub(crate) struct Naming {
    node: NodesId,
    instance: (Option<u32>, u32),
    rows: Vec<Attr>,
}

/// Most ancestors between a child and the element that names it, which a
/// look's state counts in six bits.
const LEVELS: usize = 63;

/// What an element's attributes say of named children, and its own name.
#[derive(Default)]
pub(crate) struct Split {
    /// The rows for named children.
    pub(crate) rows: Vec<Attr>,
    /// The `id` by which an element around this one names it.
    id: Option<String>,
    /// The attributes that are left, where that is not all of them.
    pub(crate) own: Option<Vec<Attr>>,
}

/// The attributes whose words are never the name of an element, but for the `id` itself.
const WORDS: [&str; 6] = ["id", "testId", "aria-label", "title", "alt", "placeholder"];

/// Whether something in the app may refer to an element as `name`: a string that is the name, has
/// it among other names, or ends with it as a fragment. Text that is shown refers to nothing.
fn said(file: &File, name: &str) -> bool {
    let named = |text: &str| {
        text.split_whitespace()
            .any(|word| word.rsplit('#').next() == Some(name))
    };
    let says = |e: &Expr| {
        e.walk().any(|e| match e {
            Expr::Str(text, _) => named(text),
            Expr::Template(parts, _) => parts.iter().any(
                |part| matches!(part, contract_syntax::TemplatePart::Text(text) if named(text)),
            ),
            _ => false,
        })
    };
    file.fns.iter().any(|f| says(&f.body))
        || file.components.iter().any(|component| {
            let mut all = 0;
            crate::warnings::first_page::exprs(component, &Default::default(), &mut |e| {
                all += usize::from(says(e))
            });
            let words = Node::walk(&component.view).map(|node| match node {
                Node::Element {
                    positional, attrs, ..
                } => {
                    let words = attrs.iter().filter(|a| WORDS.contains(&a.name.as_str()));
                    let words = words.map(|a| &a.value).chain(positional);
                    words.filter(|e| says(e)).count()
                }
                _ => 0,
            });
            all > words.sum()
        })
}

/// Refuse a row that the element's state cannot give a child.
pub(crate) fn check(rows: &[Attr], target: Option<StateTarget>) -> Result<(), LowerError> {
    for a in rows {
        let (state, row) = state_of(&a.name).expect("a named child's row");
        let why = match target {
            Some(StateTarget::ListRow) => refused_target(StateTarget::ListRow, state, row),
            Some(_) => Some("a native control's states are the platform's, so they restyle no child: name the child in a box of your own, or in a `button` with `appearance=\"none\"`".into()),
            None => None,
        };
        if let Some(why) = why {
            return err("lower-state-target", why, a.span);
        }
        let row = Attr {
            name: row.to_string(),
            ..a.clone()
        };
        let refused = refusal(state, &row, true).or_else(|| look_refusal(state, &row, true));
        if let Some(e) = refused {
            return Err(e);
        }
    }
    Ok(())
}

/// The rows of `:active`, each with its place.
pub(crate) fn pressed(rows: &[Attr]) -> impl Iterator<Item = (Span, String)> + '_ {
    rows.iter().filter_map(|a| match state_of(&a.name) {
        Some(("active", row)) => Some((a.span, row.to_owned())),
        _ => None,
    })
}

impl Naming {
    fn names(&self, instance: (Option<u32>, u32), id: &str) -> bool {
        self.instance == instance && self.rows.iter().any(|a| child_of(&a.name) == Some(id))
    }
}

impl Lowerer<'_> {
    /// Take the rows for named children off `attrs`. A component, and what fills its slot, can stand
    /// in a page many times, so an `id` that only names its element for a state goes too.
    pub(crate) fn split_named(&self, attrs: &[Attr], instance: u32) -> Split {
        let owner = (self.components.active_instance, instance);
        let literal = |a: &Attr| match &a.value {
            Expr::Str(id, _) if a.name == "id" => Some(id.clone()),
            _ => None,
        };
        let id = (!self.naming.is_empty())
            .then(|| attrs.iter().find_map(literal))
            .flatten()
            .filter(|id| self.naming.iter().any(|n| n.names(owner, id)));
        let once = owner == (None, 0) && self.fills.is_empty();
        let private = id.as_ref().is_some_and(|id| !once && !said(self.file, id));
        if !private && attrs.iter().all(|a| child_of(&a.name).is_none()) {
            return Split {
                id,
                ..Split::default()
            };
        }
        let (rows, mut own): (Vec<Attr>, Vec<Attr>) = attrs
            .iter()
            .cloned()
            .partition(|a| child_of(&a.name).is_some());
        own.retain(|a| !private || a.name != "id");
        Split {
            rows,
            id,
            own: Some(own),
        }
    }

    pub(crate) fn name_children(&mut self, node: NodesId, instance: u32, rows: Vec<Attr>) {
        self.naming.push(Naming {
            node,
            instance: (self.components.active_instance, instance),
            rows,
        });
    }

    pub(crate) fn leave_children(&mut self, node: NodesId) {
        self.naming.pop_if(|n| n.node == node);
    }

    /// The looks that the elements around a child give it: for each state of
    /// each of them, the state with the number of ancestors up to the
    /// element, and the rows as literal rows of the child itself.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn child_looks(
        &mut self,
        tag: &str,
        split: &Split,
        (parent, arm): (Option<NodesId>, Option<ArmsId>),
        instance: u32,
        (target, run): (Option<StateTarget>, bool),
        scope: &Scope,
        locals: u16,
    ) -> Result<Vec<(u8, Vec<BindingsRow>)>, LowerError> {
        check(&split.rows, target)?;
        let mut looks = Vec::new();
        let Some(id) = &split.id else {
            return Ok(looks);
        };
        let owner = (self.components.active_instance, instance);
        for at in 0..self.naming.len() {
            let naming = &self.naming[at];
            if !naming.names(owner, id) {
                continue;
            }
            let of_child = |a: &&Attr| child_of(&a.name) == Some(id);
            let rows: Vec<Attr> = naming.rows.iter().filter(of_child).cloned().collect();
            let kept = match target {
                _ if run => Some("a run inside a paragraph"),
                _ if self.svg_depth > 0 => Some("a shape in an `svg`"),
                Some(StateTarget::ListRow) => Some("a list's row"),
                Some(_) => Some("a native control"),
                None => None,
            };
            if let Some(why) = kept {
                return err(
                    "lower-state-target",
                    format!("`#{id}` is {why}, which a state of the element around it cannot restyle: put it in a `view` with that name"),
                    rows[0].span,
                );
            }
            let above = self.ancestors(parent, arm);
            let up = above.iter().position(|n| *n == naming.node);
            let Some(up) = up.map(|n| n + 1).filter(|n| *n <= LEVELS) else {
                return err(
                    "lower-state-target",
                    format!("`#{id}` is more than {LEVELS} elements inside the one that names it: name a child nearer to it"),
                    rows[0].span,
                );
            };
            for (kind, state) in (1u8..).zip(["hover", "focus-visible", "active"]) {
                let mut last: Vec<Attr> = Vec::new();
                for a in &rows {
                    let Some((_, row)) = state_of(&a.name).filter(|(s, _)| *s == state) else {
                        continue;
                    };
                    let row = Attr {
                        name: row.to_string(),
                        ..a.clone()
                    };
                    for (name, value) in longhands(&row)? {
                        last.retain(|r| r.name != name);
                        last.push(Attr {
                            name,
                            value,
                            ..row.clone()
                        });
                    }
                }
                let mut bindings = Vec::new();
                for a in &last {
                    let (mut handlers, mut surface) = (Vec::new(), None);
                    self.attr(
                        tag,
                        None,
                        (a, &last),
                        scope,
                        locals,
                        &mut bindings,
                        &mut handlers,
                        &mut surface,
                        None,
                        &[],
                    )?;
                }
                if !bindings.is_empty() {
                    looks.push((kind | (up as u8) << 2, bindings));
                }
            }
        }
        Ok(looks)
    }

    /// The elements around a place in the plan, the nearest first.
    fn ancestors(&self, mut parent: Option<NodesId>, mut arm: Option<ArmsId>) -> Vec<NodesId> {
        let plan = self.b.plan();
        let mut above = Vec::new();
        loop {
            if let Some(id) = parent {
                above.push(id);
                let node = plan.node(id);
                (parent, arm) = (node.parent, node.arm);
            } else if let Some(id) = arm {
                let region = plan.region(plan.arm(id).region);
                let fill = self.fills.iter().find(|(fill, _)| *fill == id);
                (parent, arm) = fill.map_or((region.parent, region.arm), |(_, site)| *site);
            } else {
                return above;
            }
        }
    }
}
