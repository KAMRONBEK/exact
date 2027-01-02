//! Lists that the places which read them share.

use crate::{Expr, Node};
use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

/// A list that a clone shares until either is changed. It reads and changes like a [`Vec`].
pub struct Shared<T>(Option<Arc<Vec<T>>>);

/// The nodes under a node. Every place where a view draws the same `children` can hold them
/// without a copy of what is below them.
pub type Nodes = Shared<Node>;

/// The arguments of a call, or the fields of a record. Every read of a value that an enclosing
/// component provides or passes can hold them without a copy.
pub type Args = Shared<Expr>;

impl<T> Shared<T> {
    /// An empty list, which allocates nothing.
    pub const fn new() -> Self {
        Self(None)
    }
}

impl<T: Clone> Shared<T> {
    /// [`Vec::as_mut_slice`], which leaves an empty list without an allocation.
    pub fn as_mut_slice(&mut self) -> &mut [T] {
        match &mut self.0 {
            Some(list) => Arc::make_mut(list).as_mut_slice(),
            None => &mut [],
        }
    }

    /// The items, each to change.
    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, T> {
        self.as_mut_slice().iter_mut()
    }
}

impl Nodes {
    /// Would visiting this list mutably copy its nodes? A rewrite can first check whether
    /// anything below it needs changing.
    pub fn would_copy(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|list| Arc::strong_count(list) > 1)
    }

    /// Change each node here and below with `change`, which does the same to a node wherever it
    /// stands. Lists that several places share are changed once and stay shared.
    pub fn change_once(nodes: &mut [Node], change: &mut impl FnMut(&mut Node)) {
        fn go(
            nodes: &mut [Node],
            change: &mut impl FnMut(&mut Node),
            done: &mut HashMap<*const Vec<Node>, [Nodes; 2]>,
        ) {
            for node in nodes {
                change(node);
                for (list, _) in node.scoped_child_lists_mut() {
                    let shared = list.0.as_ref().filter(|list| Arc::strong_count(list) > 1);
                    let Some(at) = shared.map(Arc::as_ptr) else {
                        go(list.as_mut_slice(), change, done);
                        continue;
                    };
                    if let Some([_, changed]) = done.get(&at) {
                        list.clone_from(changed);
                        continue;
                    }
                    // The list from before stays, so that no other can have its address.
                    let before = list.clone();
                    go(list.as_mut_slice(), change, done);
                    done.insert(at, [before, list.clone()]);
                }
            }
        }
        go(nodes, change, &mut HashMap::new());
    }
}

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> Default for Shared<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: 'static> Shared<T> {
    const NONE: &'static Vec<T> = &Vec::new();
}

impl<T: 'static> Deref for Shared<T> {
    type Target = Vec<T>;

    #[inline]
    fn deref(&self) -> &Vec<T> {
        match &self.0 {
            Some(list) => list,
            None => Self::NONE,
        }
    }
}

impl<T: Clone + 'static> DerefMut for Shared<T> {
    fn deref_mut(&mut self) -> &mut Vec<T> {
        Arc::make_mut(self.0.get_or_insert_default())
    }
}

impl<T> From<Vec<T>> for Shared<T> {
    fn from(list: Vec<T>) -> Self {
        Self((!list.is_empty()).then(|| Arc::new(list)))
    }
}

impl<T: Clone> From<Shared<T>> for Vec<T> {
    fn from(list: Shared<T>) -> Self {
        list.0.map(Arc::unwrap_or_clone).unwrap_or_default()
    }
}

impl<T> FromIterator<T> for Shared<T> {
    fn from_iter<I: IntoIterator<Item = T>>(items: I) -> Self {
        Vec::from_iter(items).into()
    }
}

impl<T: Clone> IntoIterator for Shared<T> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;

    fn into_iter(self) -> Self::IntoIter {
        Vec::from(self).into_iter()
    }
}

impl<'a, T: 'static> IntoIterator for &'a Shared<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a, T: Clone> IntoIterator for &'a mut Shared<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

impl<T: PartialEq + 'static> PartialEq for Shared<T> {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) if Arc::ptr_eq(a, b) => true,
            _ => **self == **other,
        }
    }
}

impl<T: std::fmt::Debug + 'static> std::fmt::Debug for Shared<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

/// A part of a choice. Every read of an argument that is a choice can hold it without a copy of
/// what is below, and it reads and changes like a [`Box`].
#[derive(Clone)]
pub struct Part(Arc<Expr>);

impl Part {
    /// Hold `value`.
    pub fn new(value: Expr) -> Self {
        Self(Arc::new(value))
    }

    /// The expression, without a copy if no other place holds it.
    pub fn into_inner(self) -> Expr {
        Arc::unwrap_or_clone(self.0)
    }
}

impl Deref for Part {
    type Target = Expr;

    #[inline]
    fn deref(&self) -> &Expr {
        &self.0
    }
}

impl DerefMut for Part {
    fn deref_mut(&mut self) -> &mut Expr {
        Arc::make_mut(&mut self.0)
    }
}

impl AsRef<Expr> for Part {
    fn as_ref(&self) -> &Expr {
        &self.0
    }
}

impl From<Expr> for Part {
    fn from(value: Expr) -> Self {
        Self::new(value)
    }
}

impl From<Box<Expr>> for Part {
    fn from(value: Box<Expr>) -> Self {
        Self::new(*value)
    }
}

impl From<Part> for Box<Expr> {
    fn from(value: Part) -> Self {
        Self::new(value.into_inner())
    }
}

impl Expr {
    /// `cond ? yes : no`.
    pub fn choice(
        cond: impl Into<Part>,
        yes: impl Into<Part>,
        no: impl Into<Part>,
        span: crate::Span,
    ) -> Self {
        Self::Ternary(cond.into(), yes.into(), no.into(), span)
    }
}

impl PartialEq for Part {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

impl std::fmt::Debug for Part {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}
