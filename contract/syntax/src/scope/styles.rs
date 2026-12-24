//! The styles that an element or a sized component names.
use super::*;

impl Rewriter<'_> {
    /// Only conditions and arguments in `class=` and `style=[…]` read values.
    pub(super) fn style_list(&mut self, value: &mut Expr) -> R {
        match value {
            Expr::List(items, _) => {
                for item in items {
                    self.style_list(item)?;
                }
                Ok(())
            }
            Expr::Ident(name, span) => self.scope.rename(Kind::Style, name, *span),
            Expr::Call(name, args, span) => {
                self.scope.rename(Kind::Style, name, *span)?;
                self.exprs(args)
            }
            Expr::Ternary(cond, yes, no, _) => {
                self.expr(cond)?;
                self.style_list(yes)?;
                self.style_list(no)
            }
            Expr::None(_) => Ok(()),
            other => self.expr(other),
        }
    }
}
