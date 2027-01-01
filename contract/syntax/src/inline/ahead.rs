//! Whether a large expansion will pass the copy limit, found by counting the copies that it
//! has yet to build.
//!
//! Follow each call into its component and each `children` back to the caller. This meets
//! the same draws in expansion order until an argument could exclude one of them.

use super::owned::Copies;
use super::routes::ROUTE_GROUP;
use super::Ctx;
use crate::ast::Node;
use crate::Span;

/// How many sites an expansion has when it looks ahead. A smaller page costs less to expand.
pub(super) const LOOK_AHEAD: usize = 8_192;

/// One instance on the way to a node.
struct Frame<'a, 'f> {
    component: &'a crate::Component,
    /// Substitution in this frame can only replace names with other names.
    names_only: bool,
    instance: u32,
    /// What the call gives the component's slots.
    children: &'a [Node],
    /// The instance whose view makes the call. Its scope is that of `children`.
    caller: Option<&'f Frame<'a, 'f>>,
}

struct Walk<'c, 'a> {
    ctx: &'c Ctx<'a>,
    copies: Copies,
    instances: u32,
}

impl Ctx<'_> {
    /// Refuse the page if its expansion will pass the copy limit.
    #[cold]
    #[inline(never)]
    pub(super) fn look_ahead(&mut self) -> bool {
        // The other modes leave out arms. A second expansion has a limit on its sites, and a
        // site filter keeps some calls of a component and inlines others.
        if self.mode.prunes()
            || !self.unshared.is_empty()
            || self.compiled_sites.is_some()
            || !self.parts_a_fill()
        {
            return false;
        }
        let root = Frame {
            component: &self.file.components[0],
            names_only: self.file.components[0].injects.is_empty(),
            instance: 0,
            children: &[],
            caller: None,
        };
        let mut walk = Walk {
            ctx: self,
            copies: Copies::default(),
            instances: 0,
        };
        let Err(Some(span)) = walk.nodes(self.view, &root, (0, 0)) else {
            return false;
        };
        self.refuse_copies(span);
        self.certain = true;
        true
    }
}

impl<'a> Walk<'_, 'a> {
    /// Count the draws under `nodes`, below so many calls and sites. The error is the fill
    /// that passes the limit first, or `None` when the expansion must decide.
    fn nodes(
        &mut self,
        nodes: impl IntoIterator<Item = &'a Node>,
        at: &Frame<'a, '_>,
        (calls, sites): (u32, usize),
    ) -> Result<(), Option<Span>> {
        for node in nodes {
            match node {
                Node::Use { name, children, .. } if name == ROUTE_GROUP => {
                    self.nodes(children, at, (calls, sites))?;
                }
                Node::Use {
                    name,
                    args,
                    children,
                    ..
                } => self.call(name, args, children, at, (calls, sites))?,
                Node::Children { .. } => self.fill(None, at, (calls, sites))?,
                Node::Slot { name, .. } => self.fill(name.as_deref(), at, (calls, sites))?,
                // Only the expansion knows the argument that can remove this branch.
                Node::When {
                    then, otherwise, ..
                } if !at.names_only && super::arms::wraps_twice(then, otherwise, at.component) => {
                    return Err(None)
                }
                // The expansion refuses what nests deeper.
                _ if sites >= super::MAX_SITE_DEPTH => {}
                _ => self.nodes(
                    node.child_lists().into_iter().flatten(),
                    at,
                    (calls, sites + 1),
                )?,
            }
        }
        Ok(())
    }

    fn call(
        &mut self,
        name: &str,
        args: &[crate::Attr],
        children: &'a [Node],
        at: &Frame<'a, '_>,
        (calls, sites): (u32, usize),
    ) -> Result<(), Option<Span>> {
        let ctx = self.ctx;
        let Some(&index) = ctx.component_index.get(name) else {
            return Ok(());
        };
        let c = &ctx.file.components[index];
        let fills = c.slot && !ctx.discarded_slots.contains(name);
        if ctx.compiled.is_some_and(|names| names.contains(name)) {
            // A call that stays holds its `children` once. One that is inlined after all
            // draws them at least as often.
            let unnamed = children
                .iter()
                .filter(|n| fills && !matches!(n, Node::Section { .. }));
            return self.nodes(unnamed, at, (calls, sites));
        }
        let mut callers = std::iter::successors(Some(at), |frame| frame.caller);
        if calls > 32 || callers.any(|frame| frame.component.name == name) {
            return Ok(());
        }
        self.instances += 1;
        let frame = Frame {
            component: c,
            names_only: at.names_only
                && c.injects.is_empty()
                && c.derives.is_empty()
                && c.props.iter().all(|p| {
                    args.iter()
                        .any(|a| a.name == p.name && matches!(a.value, crate::Expr::Ident(..)))
                }),
            instance: self.instances,
            children: if fills { children } else { &[] },
            caller: Some(at),
        };
        self.nodes(&c.view, &frame, (calls + 1, sites))
    }

    /// Draw what the call of the instance `at` gives the slot `name`, in the caller's scope.
    fn fill(
        &mut self,
        name: Option<&str>,
        at: &Frame<'a, '_>,
        depth: (u32, usize),
    ) -> Result<(), Option<Span>> {
        let Some(caller) = at.caller else {
            return Ok(());
        };
        let Some(name) = name else {
            let unnamed = || {
                let sections = |n: &&Node| !matches!(n, Node::Section { .. });
                at.children.iter().filter(sections)
            };
            self.draw(unnamed().next().map(Node::span), caller)?;
            return self.nodes(unnamed(), caller, depth);
        };
        let mut drawn = false;
        for section in at.children {
            let Node::Section {
                name: filled,
                when,
                body,
                span,
                ..
            } = section
            else {
                continue;
            };
            if filled != name {
                continue;
            }
            let first = if when.is_some() {
                Some(*span)
            } else {
                body.first().map(Node::span)
            };
            if !drawn {
                self.draw(first, caller)?;
                drawn = first.is_some();
            }
            self.nodes(body, caller, depth)?;
        }
        Ok(())
    }

    fn draw(&mut self, first: Option<Span>, caller: &Frame<'a, '_>) -> Result<(), Option<Span>> {
        match first {
            Some(span) if self.copies.draw(caller.instance, span, &mut []) => Err(Some(span)),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{expand_checked, expand_checked_selective, Expanded, COPIES};
    use super::LOOK_AHEAD;
    use crate::ast::Node;
    use crate::parser::SyntaxError;
    use std::collections::BTreeSet;

    /// Nested `calls`, the outermost first, around content of four sites.
    fn page(calls: &[&str]) -> String {
        let mut page = String::from("component App:\n  state a = false\n  view:\n    column:\n");
        for (depth, call) in calls.iter().enumerate() {
            page += &format!("{}{call}:\n", "  ".repeat(3 + depth));
        }
        let pad = "  ".repeat(3 + calls.len());
        page += &format!("{pad}column:\n");
        page += &format!("{pad}  text(\"leaf\")\n").repeat(3);
        page + "component Four(a: bool):
  slot
  view:
    column:
      if a:
        children
        children
      else:
        children
        children
component Five:
  slot
  view:
    column:
      children
      children
      children
      children
      children
component Pass:
  slot
  view:
    column:
      Named():
        @body:
          children
component Named:
  slot body
  view:
    column:
      Four(a=true):
        @body
"
    }

    fn expand(page: &str, kept: &[&str]) -> (Expanded, Vec<SyntaxError>) {
        let file = crate::parse(page).unwrap();
        match kept {
            [] => expand_checked(&file, false),
            kept => {
                let kept: BTreeSet<_> = kept.iter().map(|&name| name.to_owned()).collect();
                expand_checked_selective(&file, true, &kept, true)
            }
        }
    }

    fn sites(expanded: &Expanded) -> usize {
        let site = |node: &&Node| !matches!(node, Node::Use { .. });
        Node::walk(&expanded.root.view).filter(site).count()
    }

    /// The page is refused at its content, and stopped where it looked ahead.
    fn assert_refused(calls: &[&str], kept: &[&str]) {
        let (expanded, errors) = expand(&page(calls), kept);
        assert!(expanded.certain, "{calls:?}: {errors:?}");
        let [error] = &errors[..] else {
            panic!("{calls:?}: {errors:?}");
        };
        let content = 5 + calls.len();
        assert_eq!((error.id, error.span.line as usize), (COPIES, content));
        assert!(error.message.contains("`Four`"), "{error:?}");
        assert!(sites(&expanded) <= LOOK_AHEAD);
    }

    fn assert_accepted(calls: &[&str], kept: &[&str]) {
        let (expanded, errors) = expand(&page(calls), kept);
        assert!(errors.is_empty(), "{calls:?}: {errors:?}");
        assert!(!expanded.certain);
        assert!(sites(&expanded) > LOOK_AHEAD);
    }

    const FOUR: &str = "Four(a=a)";

    #[test]
    fn a_page_that_looks_ahead_keeps_the_limit() {
        // Four draws at each of six calls: the first and 4,095 copies.
        assert_accepted(&[FOUR; 6], &[]);
        assert_refused(&[FOUR, "Five()", FOUR, FOUR, FOUR, FOUR], &[]);
    }

    #[test]
    fn a_fill_that_a_component_passes_on_counts_at_each_draw() {
        assert_accepted(&["Pass()", FOUR, FOUR, FOUR, FOUR, FOUR], &[]);
        assert_refused(&["Pass()", "Five()", FOUR, FOUR, FOUR, FOUR], &[]);
    }

    #[test]
    fn lookahead_counts_both_arms_only_when_they_can_both_draw() {
        let source = page(&["Pick(a=a)"; 13])
            + "component Pick(a: bool):
  slot
  view:
    if a:
      row:
        children
    else:
      column:
        children
";
        let (dynamic, errors) = expand(&source, &[]);
        assert!(dynamic.certain && errors[0].id == COPIES);

        // Start looking ahead before reaching the first of the thirteen calls.
        let prefix = "      text \"before\"\n".repeat(LOOK_AHEAD);
        let source = source.replace("Pick(a=a)", "Pick(a=true)").replacen(
            "      Pick",
            &(prefix + "      Pick"),
            1,
        );
        let (fixed, errors) = expand(&source, &[]);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(sites(&fixed), LOOK_AHEAD + 1 + 13 + 4);
    }

    #[test]
    fn a_retained_call_does_not_multiply_its_children() {
        assert_accepted(&["Five()", FOUR, FOUR, FOUR, FOUR, FOUR, FOUR], &["Five"]);
        assert_refused(
            &[FOUR, "Five()", FOUR, FOUR, FOUR, FOUR, FOUR, FOUR],
            &["Five"],
        );
    }
}
