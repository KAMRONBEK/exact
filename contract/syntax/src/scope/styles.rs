//! The styles that an element or a sized component names.
use super::*;

impl Rewriter<'_> {
    /// `class=Name` and `class=(c ? A : B)` name styles (LLP 1017 P6).
    pub(super) fn class(&mut self, value: &mut Expr) -> R {
        match value {
            Expr::Ident(name, span) => self.scope.rename(Kind::Style, name, *span),
            Expr::Ternary(_, yes, no, _) => {
                self.class(yes)?;
                self.class(no)
            }
            _ => Ok(()),
        }
    }

    /// `style=[Base, cond ? Mod : none, chip(active)]` renames referenced styles across files.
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
