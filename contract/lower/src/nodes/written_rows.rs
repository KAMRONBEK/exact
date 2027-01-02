//! The rows and sections of a list that its swipes, or a call of a component, hold.

use super::*;

impl Lowerer<'_> {
    pub(crate) fn swiped_rows(
        &self,
        children: &[Node],
        cells: bool,
        cards: impl FnOnce() -> bool,
    ) -> Option<Vec<Node>> {
        if !children.iter().any(swipe_rows::says) {
            None
        } else if cells {
            Some(swipe_rows::in_swipes(children, &swipe_rows::cell))
        } else if cards() {
            let class =
                |attrs: &[Attr], fixed: &[_]| Some(self.class_rows_over(attrs, fixed).ok()??.1);
            let card = |node: &Node| swipe_rows::card(node, &class);
            Some(swipe_rows::in_swipes(children, &card))
        } else {
            None
        }
    }

    /// The sections of a grouped list with its sheet, written in the list or supplied by a call.
    pub(crate) fn sections_in(
        &self,
        list: grouped::Sheet,
        children: &[Node],
    ) -> Result<Vec<Node>, LowerError> {
        let class = grouped::ClassRows {
            inspect: self.sites.is_some(),
            rows: &|a| self.class_rows(a),
            without_inherited: &|a| self.without_inherited(a),
            cx: Some(&self.cx),
            follow: grouped::Follow::Never,
        };
        grouped::sections(list, children, class, &self.declaration_arms)
    }
}
