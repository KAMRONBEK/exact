//! Multi-column and fragmentation values refused by name (LLP 1093 §1).
use exact_kernel::StyleId;

/// Why a multi-column or break value is refused (LLP 1093 §1), if it is.
pub(super) fn refusal(rows: &[StyleId], v: &str) -> Option<&'static str> {
    let has = |row| rows.contains(&row);
    if has(StyleId::ColumnRuleStyle)
        && matches!(
            v,
            "dashed" | "dotted" | "double" | "groove" | "ridge" | "inset" | "outset"
        )
    {
        return Some("the native hosts paint only `none`, `hidden` and `solid` column rules; Chrome would paint this one and they would not");
    }
    if (has(StyleId::BreakBefore) || has(StyleId::BreakAfter))
        && matches!(
            v,
            "page"
                | "left"
                | "right"
                | "recto"
                | "verso"
                | "always"
                | "all"
                | "region"
                | "avoid-page"
                | "avoid-region"
        )
    {
        return Some("is a page or region break, and exact2 fragments only into columns (pages and regions stay out, LLP 1093 §5); use `column`, `avoid-column`, `avoid` or `auto`");
    }
    if has(StyleId::BreakInside) && matches!(v, "avoid-page" | "avoid-region") {
        return Some("is a page or region value, and exact2 fragments only into columns; use `avoid-column`, `avoid` or `auto`");
    }
    if has(StyleId::ColumnFill) && v == "balance-all" {
        return Some("balances every fragment of paged media, which exact2 does not have; use `balance` or `auto`");
    }
    if has(StyleId::ColumnWidth) && v.ends_with('%') {
        return Some("CSS `column-width` is a length or `auto`, never a percentage; use `column-count` to divide the width");
    }
    None
}
