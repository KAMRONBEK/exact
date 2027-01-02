use super::*;

pub(super) fn raises_tier(table: &Value) -> bool {
    table["raises"].as_object().is_some_and(|raises| raises.keys().any(|host| host != "android"))
}

/// A row raises its node unless all fields in `raises_unless` match. Even a
/// non-raising upsert can replace a raising row, so every change names its node.
pub(super) fn raises(table: &Value, rust: &mut String, swift: &mut String) {
    let (mut held, mut named, mut uikit) = <[String; 3]>::default().into();
    let (mut conditions, mut mask_cases, mut mask_overflow) = <[String; 3]>::default().into();
    let mut raising_mask = 0u64;
    let mut has_non_view = false;
    let hosts = list(&table["hosts"]);
    let all_tables = list(&table["tables"]);
    let named_bit =
        |target: &str| all_tables.iter().position(|row| s(row) == target).map_or(0u64, table_bit);
    let (authored_bit, title_bit, menu_bit, pointer_bit) = (
        named_bit("Authored"),
        named_bit("AdvisoryTitle"),
        named_bit("ContextMenu"),
        named_bit("PointerTarget"),
    );
    let state = |name: &str| list(&table["states"]).iter().position(|st| s(st) == name).unwrap();
    let display_none = state("displayNone");
    let vertical = state("vertical");
    for (idx, t) in all_tables.iter().enumerate().filter(|(_, t)| raises_tier(t)) {
        let (name, rows, r) = (s(t), s(&t["rows"]), &t["raises"]);
        let (low, up) = (name.to_lowercase(), s(&r["uikit"]).to_lowercase());
        raising_mask |= table_bit(idx);
        let tier = lines(hosts, |h| {
            let resolved = resolve_host_tier(r, h, &format!("table `{name}` raises"));
            format!("Host::{} => Tier::{resolved},", camel(s(h)))
        });
        let conditional = t.get("raises_unless").is_some();
        let source = if t["sparse_extension"] == true { "self.sparse" } else { "self" };
        let raises = if let Some(exception) = t.get("raises_unless") {
            let predicate = exception
                .as_object()
                .expect("raises_unless must name fields")
                .iter()
                .map(|(field, value)| {
                    assert!(
                        list(&t["fields"])
                            .iter()
                            .any(|f| f[0] == *field && matches!(s(&f[1]), "u32" | "i64")),
                        "{name}.{field} must be an integer field"
                    );
                    let value = value.as_i64().expect("raises_unless expects integers");
                    format!("row.{field} != {value}")
                })
                .collect::<Vec<_>>()
                .join(" || ");
            assert!(!predicate.is_empty(), "empty raises_unless on {name}");
            w!(conditions, "        case .{low}:\n            let row = raw.assumingMemoryBound(to: ExactScene{name}.self).pointee\n            return {predicate}\n");
            format!("{source}.{rows}.get(&u64::from(node)).is_some_and(|(row, _)| {predicate})")
        } else {
            w!(conditions, "        case .{low}: return true\n");
            format!("{source}.{rows}.contains_key(&u64::from(node))")
        };
        let row_check = if conditional {
            format!("SceneTable.{low}.raisesTier(row(.{low}))")
        } else {
            format!("row(.{low}) != nil")
        };
        let (action_stmt, direct_line) = if up == "view" {
            ("return .view".to_string(), format!("if {row_check} {{ return .view }}"))
        } else {
            has_non_view = true;
            (
                format!("t = .{up}"),
                format!("if t.rawValue < SceneTier.{up}.rawValue && {row_check} {{ t = .{up} }}"),
            )
        };
        w!(held, "if {raises} {{ let r = match host {{ {tier} }}; if r as u32 > t as u32 {{ t = r; }} }}\n");
        if let Some(arena) = t["exclusive_arena"].as_str() {
            w!(named, "n.extend(self.{arena}.iter().map(|r| r.node));\n");
        }
        w!(named, "n.extend(self.{rows}.iter().map(|r| r.node));\nn.extend(self.removals.iter().filter(|x| x.table == Table::{name} as u32).map(|x| x.key as u32));\n");
        w!(
            uikit,
            "        if t.rawValue < SceneTier.{up}.rawValue && has(.{low}) {{ {action_stmt} }}\n"
        );
        if idx < 63 {
            w!(mask_cases, "            case {idx}: {direct_line}\n");
        } else {
            w!(mask_overflow, "                {direct_line}\n");
        }
    }
    if !mask_overflow.is_empty() {
        w!(mask_cases, "            case 63:\n{mask_overflow}");
    }
    let tier_bind = if has_non_view { "var t = tier" } else { "let t = tier" };
    let active_tier_body = if raising_mask == 0 {
        "        return tier\n".to_string()
    } else {
        format!(
            "        {tier_bind}\n        if t == .view {{ return .view }}\n        \
             let active = activeTables & 0x{raising_mask:x}\n        if active == 0 {{ return t }}\n        \
             if activeTables == ~0 {{ return tier {{ $0.raisesTier(row($0)) }} }}\n        \
             var rem = active\n        while rem != 0 {{\n            let bit = rem.trailingZeroBitCount\n            \
             rem &= rem - 1\n            switch bit {{\n{mask_cases}            default: break\n            }}\n        }}\n        \
             return t\n"
        )
    };
    w!(rust, "impl Sides {{\n/// The node's tier on `host`: `own`, raised by the node's rows.\npub fn tier(&self, node: u32, host: Host, own: Tier) -> Tier {{\nlet mut t = own;\n{held}t\n}}\n}}\n\
        impl Revision {{\n/// The nodes whose rows this revision upserts or removes in a table that raises a tier.\npub fn raising(&self) -> Vec<u32> {{\nlet mut n = vec![];\n{named}n\n}}\n}}\n");
    w!(swift, "extension SceneTable {{\n    static let authoredBit: UInt64 = 0x{authored_bit:x}\n    \
        static let advisoryTitleBit: UInt64 = 0x{title_bit:x}\n    \
        static let contextMenuBit: UInt64 = 0x{menu_bit:x}\n    \
        static let pointerTargetBit: UInt64 = 0x{pointer_bit:x}\n    \
        @inline(__always)\n    func raisesTier(_ raw: UnsafeRawPointer?) -> Bool {{\n        guard let raw else {{ return false }}\n        switch self {{\n{conditions}        default: return false\n        }}\n    }}\n}}\n\
        extension ExactSceneAuthored {{\n    /// State bits used by hosts without `SceneState`.\n    \
        static let displayNone: UInt32 = 1 << {display_none}\n    static let vertical: UInt32 = 1 << {vertical}\n}}\n\
        extension ExactSceneNode {{\n    /// The node's UIKit tier, raised by its active rows.\n    @inline(__always)\n    func tier(_ has: (SceneTable) -> Bool) -> SceneTier {{\n        {tier_bind}\n        if t == .view {{ return .view }}\n{uikit}        return t\n    }}\n    \
        /// The node's UIKit tier, probing only tables present in `activeTables`.\n    @inline(__always)\n    func tier(activeTables: UInt64, row: (SceneTable) -> UnsafeRawPointer?) -> SceneTier {{\n{active_tier_body}    }}\n}}\n");
}
