use crate::{StyleId, StyleProps, StyleValue};
use serde_json::Value;
use std::collections::BTreeMap;

/// The `decoration` declarations visible to one field, in name order.
#[derive(Debug, Clone, Default)]
pub struct StyleTable(BTreeMap<String, StyleProps>);

impl StyleTable {
    /// Decode the compiler's ordered pairs of style ID and literal with the node style codecs.
    pub fn decode(text: &str) -> Result<Self, String> {
        let table: BTreeMap<String, Vec<(u32, Value)>> =
            serde_json::from_str(text).map_err(|e| e.to_string())?;
        let mut styles = BTreeMap::new();
        for (name, rows) in table {
            let mut patch = StyleProps::default();
            for (bit, literal) in rows {
                let id = StyleId::from_bit(bit).ok_or("decoration styles: unknown row")?;
                let value = match &literal {
                    Value::String(text) => StyleValue::Text(text.as_str().into()),
                    Value::Number(number) => StyleValue::Number(
                        number.as_f64().ok_or("decoration styles: invalid number")?,
                    ),
                    _ => return Err("decoration styles: expected literal".into()),
                };
                if value.unsets(id) {
                    continue;
                }
                patch
                    .set_dynamic(id, &value)
                    .map_err(|error| format!("decoration styles: {error:?}"))?;
            }
            styles.insert(name, patch);
        }
        Ok(Self(styles))
    }

    /// A declaration's rows. Only properties in the mask were written.
    pub fn get(&self, name: &str) -> Option<&StyleProps> {
        self.0.get(name)
    }

    /// Visible names in stable order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }
}
