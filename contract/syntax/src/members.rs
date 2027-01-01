//! A component's members written in other files (LLP 1091.002). The parser
//! records each `members "…"` line and where it stands; the loader reads the
//! files, scopes each through its own `use` lines with every member of the
//! component bound, then splices each file's block in at its line.

use crate::{Component, Span, SyntaxError};

/// A `members "./file.contract"` line in a component's body (D1).
#[derive(Debug, Clone, PartialEq)]
pub struct MembersLine {
    /// The path as written.
    pub path: String,
    /// The line's place among the component's own members.
    pub at: Splice,
    /// Where.
    pub span: Span,
}

/// How many of each kind of member the component declares before a line:
/// where that file's members are inserted (D4).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Splice {
    /// `state`s before the line.
    pub states: usize,
    /// `persist` states before the line.
    pub persist: usize,
    /// `derive`s before the line.
    pub derives: usize,
    /// `resource`s before the line.
    pub resources: usize,
    /// `mutation`s before the line.
    pub mutations: usize,
    /// `action`s before the line.
    pub actions: usize,
    /// `task`s before the line.
    pub tasks: usize,
    /// `sequence`s before the line.
    pub sequences: usize,
}

impl Splice {
    /// Where a line written after `c`'s members so far stands.
    pub fn after(c: &Component) -> Self {
        Splice {
            states: c.states.len(),
            persist: c.persist.len(),
            derives: c.derives.len(),
            resources: c.resources.len(),
            mutations: c.mutations.len(),
            actions: c.actions.len(),
            tasks: c.tasks.len(),
            sequences: c.sequences.len(),
        }
    }

    /// Where this place is once `block` is spliced in at `at`. `below` says that this line stands
    /// below the block's, which the counts cannot where no member is between the two.
    fn shift(&mut self, at: Splice, block: &Component, below: bool) {
        let sizes = Splice::after(block);
        for (own, at, size) in [
            (&mut self.states, at.states, sizes.states),
            (&mut self.persist, at.persist, sizes.persist),
            (&mut self.derives, at.derives, sizes.derives),
            (&mut self.resources, at.resources, sizes.resources),
            (&mut self.mutations, at.mutations, sizes.mutations),
            (&mut self.actions, at.actions, sizes.actions),
            (&mut self.tasks, at.tasks, sizes.tasks),
            (&mut self.sequences, at.sequences, sizes.sequences),
        ] {
            if *own > at || (below && *own == at) {
                *own += size;
            }
        }
    }
}

/// A component's members files and the names they share (D5).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Members {
    /// Its `members` lines, in order.
    pub lines: Vec<MembersLine>,
    /// For a members block, the component's props and injects.
    pub props: Vec<String>,
    /// Members of the component declared in its other files, each with
    /// whether it is an action. The loader fills this and `props` so that
    /// scoping binds every member, as the type checker will.
    pub outer: Vec<(String, bool)>,
}

impl Members {
    /// Whether the component's other files give it a prop or a member `name`.
    pub fn binds(&self, name: &str) -> bool {
        self.props.iter().any(|prop| prop == name) || self.outer.iter().any(|(n, _)| n == name)
    }

    pub(crate) fn outer_names(&self, actions: bool) -> impl Iterator<Item = String> + '_ {
        self.outer
            .iter()
            .filter(move |(_, callable)| *callable == actions)
            .map(|(name, _)| name.clone())
    }
}

/// A refusal the parser cannot decide in a file that is part of a component
/// across files: whether a method's name (`trim`) is an action, which another
/// of the component's files may declare (LLP 1116.015 D2, 1116.016 D2). The
/// loader decides it once the component is whole, as the parser would in the
/// one file the members are pasted into: against the actions of every
/// component of the file that lists the block, for a call in a block, or of
/// this file, for a call in a file that lists members files.
#[derive(Debug, Clone, PartialEq)]
pub struct Deferred {
    /// The method's name.
    pub name: String,
    /// Whether `error` is raised when the component has an action of the
    /// name (a method call it would capture), rather than when it has none
    /// (a free call that is no action's).
    pub if_action: bool,
    /// Whether the call is in a members block.
    pub in_block: bool,
    /// The refusal.
    pub error: SyntaxError,
}

/// The names `c` declares in its body, each with whether it is callable.
pub fn declared(c: &Component) -> impl Iterator<Item = (&str, bool, Span)> {
    fn plain(b: (&String, Span)) -> (&str, bool, Span) {
        (b.0, false, b.1)
    }
    let props = c.props.iter().chain(&c.injects);
    props
        .map(|p| (p.name.as_str(), true, p.span))
        .chain(c.states.iter().map(|b| plain((&b.name, b.span))))
        .chain(c.derives.iter().map(|b| plain((&b.name, b.span))))
        .chain(c.resources.iter().map(|r| plain((&r.name, r.span))))
        .chain(c.mutations.iter().map(|m| plain((&m.name, m.span))))
        .chain(c.actions.iter().map(|a| (a.name.as_str(), true, a.span)))
        .chain((c.stores.owned.iter()).map(|s| plain((&s.alias, s.span))))
}

/// Insert the members of the file that `line` of `host`'s `members` lines names. Lines are
/// spliced last first, so each place, counted among the host's own members, holds.
pub fn splice_line(host: &mut Component, line: usize, block: Component) {
    let at = host.members.lines[line].at;
    for used in &mut host.stores.owned {
        used.at.shift(at, &block, used.below > line);
    }
    splice(host, at, block);
}

/// Insert `block`'s members into `host` where `at` says.
pub fn splice(host: &mut Component, at: Splice, block: Component) {
    fn put<T>(into: &mut Vec<T>, at: usize, items: Vec<T>) {
        into.splice(at..at, items);
    }
    // Provided names are unique and read by name, so they need no insertion point.
    host.provides.extend(block.provides);
    put(&mut host.states, at.states, block.states);
    put(&mut host.persist, at.persist, block.persist);
    put(&mut host.derives, at.derives, block.derives);
    put(&mut host.resources, at.resources, block.resources);
    put(&mut host.mutations, at.mutations, block.mutations);
    put(&mut host.actions, at.actions, block.actions);
    put(&mut host.tasks, at.tasks, block.tasks);
    put(&mut host.sequences, at.sequences, block.sequences);
}

impl Component {
    /// Bind the host's collectors before file scoping can resolve a read to imported data.
    pub fn bind_collectors(&mut self, host: Option<&Component>) {
        use crate::{Expr, Node, Stmt};
        let (states, view) = match host {
            Some(c) => (&c.states, &c.view),
            None => (&self.states, &self.view),
        };
        if !states.iter().any(|s| s.name.starts_with("@collect:")) {
            return;
        }
        let mut handlers = std::collections::BTreeSet::new();
        for node in Node::walk(view) {
            let Node::Element { attrs, .. } = node else {
                continue;
            };
            for attr in attrs.iter().filter(|a| a.name == "beforeunload") {
                if let Expr::Ident(name, _) | Expr::Call(name, _, _) = &attr.value {
                    handlers.insert(name);
                }
            }
        }
        for action in &mut self.actions {
            if !handlers.contains(&action.name) {
                continue;
            }
            for slot in states {
                if let Some(name) = slot.name.strip_prefix("@collect:") {
                    action.body.insert(
                        0,
                        Stmt::Let {
                            name: name.into(),
                            expr: Expr::Ident(slot.name.clone(), slot.span),
                            span: slot.span,
                        },
                    );
                }
            }
        }
    }
}
