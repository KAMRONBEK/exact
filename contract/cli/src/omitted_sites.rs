//! The development envelope retains intent before a compatible binding disappears.
use super::SourceMap;
use serde_json::{json, Value};
impl SourceMap {
    /// Omitted row records retained by lowering, before envelope construction.
    #[doc(hidden)]
    pub fn omitted_style_record_count(&self) -> usize {
        self.sites.nodes.iter().map(|site| site.omitted.len()).sum()
    }

    pub(super) fn omitted_sites(&self) -> Result<Value, String> {
        let mut records = serde_json::Map::new();
        for (node, site) in self.sites.nodes.iter().enumerate() {
            for (row, applying, name) in &site.omitted {
                let key = (((node as u64) << 32) | *row as u64).to_string();
                let refuse = |id: &str| json!({"refused":format!("{id}: omitted `{name}` needs supported provenance; use one unconditional alias to an inherited dial and rebuild development sites")});
                if site.rows.iter().any(|(r, _)| r == row) {
                    continue;
                }
                let winner = self.sites.design.as_ref().and_then(|d| {
                    let design = &d.folded.design;
                    let token = design.tokens.iter().find(|t| t.name.value == *name)?;
                    Some((d, design, token))
                });
                let record = if let Some((d, design, token)) = winner {
                    let dial = design
                        .dials
                        .iter()
                        .find(|d| d.name.value == token.value.value.trim());
                    if !token.whens.is_empty() {
                        refuse("dial-provenance.when")
                    } else if let Some(dial) = dial.filter(|d| d.value.value.trim() == "inherit") {
                        if dial.kind.name() != "color" {
                            records.insert(key, json!({"refused":format!("dial-provenance.kind: omitted `{name}` is not a colour; query an omitted colour, or rebuild after length provenance is supported")}));
                            continue;
                        }
                        let applying = self.selection_range(*applying)?;
                        let range = |line, col| {
                            let (source, line) = d.location(line)?;
                            self.declaration_range(source, line, col)
                        };
                        json!({"token":name,"applying":applying,
                            "alias":range(token.name.line,token.name.col)?,"dial":dial.name.value,
                            "declaration":range(dial.name.line,dial.name.col)?,"kind":dial.kind.name(),"value":"inherit"})
                    } else {
                        refuse("dial-provenance.chain")
                    }
                } else {
                    refuse("dial-provenance.chain")
                };
                records.insert(key, record);
            }
        }
        Ok(Value::Object(records))
    }
}
