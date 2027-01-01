//! `scroll.visibleKeys` of `exactGeometry("words", threshold=0.5)`: the keys of the rows that show
//! in a virtualized list. The reading has a type of its own, so it has to agree with the key of the
//! list's `for`.

use super::{collection, err, LowerError, Lowerer};
use contract_syntax::{Attr, Expr, IdCarrier, Node, ResourceDecl, Span};
use contract_types::Ty;

const FIELD: &str = "visibleKeys";

/// A resource that reads the visible keys of the list `target`, as a list of `kind`.
pub(crate) struct Reader {
    target: String,
    kind: &'static str,
    span: Span,
}

fn kind(key: &Ty) -> Option<&'static str> {
    match key {
        Ty::String | Ty::Enum(_) | Ty::Id(_, IdCarrier::String) => Some("string"),
        Ty::Number | Ty::Id(_, IdCarrier::Number) => Some("number"),
        _ => None,
    }
}

impl Lowerer<'_> {
    fn fields(&self, ty: &Ty) -> &[(String, Ty)] {
        let record = match ty {
            Ty::Option(inner) => inner,
            ty => ty,
        };
        match record {
            Ty::Record(name) => self.types.shapes.map.get(name).map_or(&[], Vec::as_slice),
            _ => &[],
        }
    }

    pub(crate) fn read_visible_keys(
        &mut self,
        r: &ResourceDecl,
        ty: &Ty,
    ) -> Result<(), LowerError> {
        if r.source != "exactGeometry" {
            return Ok(());
        }
        let scroll = self.fields(ty).iter().find(|(name, _)| name == "scroll");
        let scroll = scroll.map_or(&[][..], |(_, ty)| self.fields(ty));
        let Some((_, keys)) = scroll.iter().find(|(name, _)| name == FIELD) else {
            return match r.args.get(1) {
                Some(threshold) => err("lower-visible-keys", "`threshold` says how much of a row has to show before `scroll.visibleKeys` holds its key, and this shape does not read those keys. Remove `threshold`, or read them: `type Port = { visibleKeys: string[] }` and `scroll: Port?` in the shape", threshold.span()),
                None => Ok(()),
            };
        };
        let kind = match keys {
            Ty::List(key) if **key == Ty::String => "string",
            Ty::List(key) if **key == Ty::Number => "number",
            _ => return err("lower-visible-keys", format!("`visibleKeys` is a list of row keys: declare it `string[]`, or `number[]` for a `for` that is keyed by a number, not `{keys}`"), r.span),
        };
        if let Some((other, _)) = scroll.iter().find(|(name, _)| name != FIELD) {
            return err("lower-visible-keys", format!("read `visibleKeys` and `{other}` with two resources, each with its own shape. The rows that show and the insets of a scroller become known at different times"), r.span);
        }
        let Some(Expr::Str(target, span)) = r.args.first() else {
            return Ok(());
        };
        if !collection::has_virtual_list(self.reveal_view, target, false) {
            return err("lower-visible-keys", format!("`visibleKeys` reads the rows of a virtualized list, and no `list virtualized=true` here has `id={target:?}`. For another element, use `intersect` on it"), *span);
        }
        self.visible_readers.push(Reader {
            target: target.clone(),
            kind,
            span: r.span,
        });
        Ok(())
    }

    /// Compare the key of a virtualized list's `for` with what the resources that read it say.
    pub(crate) fn check_visible_keys(
        &self,
        id: &Attr,
        children: &[Node],
        scope: &contract_types::Scope,
    ) -> Result<(), LowerError> {
        let reads = |r: &Reader| {
            if let Some(found) = crate::routes::matches_id(&id.value, &r.target) {
                return found;
            }
            // Expansion keeps the attribute span and substitutes each caller's id.
            self.components.active_def.is_some()
                && Node::walk(self.reveal_view).any(|node| {
                    let Node::Element { attrs, .. } = node else {
                        return false;
                    };
                    attrs.iter().any(|a| {
                        a.name == "id"
                            && a.span == id.span
                            && crate::routes::matches_id(&a.value, &r.target) == Some(true)
                    })
                })
        };
        self.check_readers(children, scope, &reads)
    }

    /// The same for the loop that a call supplies to the list of a shared body. The expanded view
    /// has that loop in a list with the `id` that this call gives it.
    pub(crate) fn check_supplied_keys(
        &self,
        children: &[Node],
        scope: &contract_types::Scope,
    ) -> Result<(), LowerError> {
        let [Node::Each { span: supplied, .. }] = children else {
            return Ok(());
        };
        let reads = |r: &Reader| {
            Node::walk(self.reveal_view).any(|node| {
                matches!(node, Node::Element { attrs, children, .. }
                    if matches!(contract_syntax::inline::window_body(children), [Node::Each { span, .. }] if span == supplied)
                        && attrs.iter().any(|a| a.name == "id"
                            && crate::routes::matches_id(&a.value, &r.target) == Some(true)))
            })
        };
        self.check_readers(children, scope, &reads)
    }

    fn check_readers(
        &self,
        children: &[Node],
        scope: &contract_types::Scope,
        reads: &dyn Fn(&Reader) -> bool,
    ) -> Result<(), LowerError> {
        if self.visible_readers.is_empty() {
            return Ok(());
        }
        let Some(key) = self.row_key(children, scope) else {
            return Ok(());
        };
        let keyed = kind(&key);
        let mut differs = self
            .visible_readers
            .iter()
            .filter(|r| keyed != Some(r.kind));
        match differs.find(|r| reads(r)) {
            Some(r) => {
                let remedy = match keyed {
                    Some(keyed) => format!("Declare `visibleKeys: {keyed}[]`"),
                    None => "Key the `for` by a string or a number".into(),
                };
                err("lower-visible-keys", format!("`visibleKeys` is declared `{}[]`, and the `for` of the list {:?} is keyed by a {key}. {remedy}", r.kind, r.target), r.span)
            }
            None => Ok(()),
        }
    }
}
