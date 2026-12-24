//! Wires carry the scalar spelling. `none` and `[]` are the kinds option and list with no text.
//! An optional field wraps any other literal in some.
use alloc::vec::Vec;

use crate::{FieldDefaultsRow, FieldsId, Plan, PlanError, TypeKind, Value};

impl Plan {
    /// Products without the extension carry no table or decoder.
    #[inline]
    pub fn declared_defaults(&self) -> &[FieldDefaultsRow] {
        #[cfg(exact_field_defaults)]
        {
            &self.field_defaults
        }
        #[cfg(not(exact_field_defaults))]
        {
            &[]
        }
    }

    /// The declaration attached to a record field, in the sparse table.
    #[inline]
    pub fn default_for(&self, field: FieldsId) -> Option<&FieldDefaultsRow> {
        let defaults = self.declared_defaults();
        let i = defaults
            .binary_search_by_key(&field.0, |row| row.field.0)
            .ok()?;
        Some(&defaults[i])
    }

    /// Resolve a declaration against its field type, including optionality.
    pub fn default_value(&self, row: &FieldDefaultsRow) -> Option<Value> {
        let field = self.fields.get(row.field.0 as usize)?;
        let ty = self.types.get(field.ty.0 as usize)?;
        let text = self.strings.get(row.literal.0 as usize)?;
        let optional = ty.kind == TypeKind::Option;
        let inner = if optional {
            self.types.get(ty.elem?.0 as usize)?
        } else {
            ty
        };
        // The fields of a string enum are its members.
        let member = |id: FieldsId| {
            let member = self.fields.get(id.0 as usize);
            member.and_then(|f| self.strings.get(f.name.0 as usize)) == Some(text)
        };
        let value = match row.kind {
            TypeKind::Option => {
                return (optional && text.is_empty()).then_some(Value::Option(None))
            }
            kind if kind != inner.kind => return None,
            TypeKind::String if inner.fields.is_empty() || inner.fields.iter().any(member) => {
                Value::str(text)
            }
            _ if !inner.fields.is_empty() => return None,
            TypeKind::List if text.is_empty() && inner.elem.is_some() => Value::list(Vec::new()),
            TypeKind::Bool => Value::Bool(text.parse().ok()?),
            TypeKind::Number => {
                let unsigned = text.strip_prefix('-').unwrap_or(text);
                if !unsigned.as_bytes().first()?.is_ascii_digit()
                    || unsigned.starts_with('0')
                        && unsigned.as_bytes().get(1).is_some_and(u8::is_ascii_digit)
                {
                    return None;
                }
                Value::Number(exact_num::css_f64(text)?)
            }
            _ => return None,
        };
        Some(if optional { Value::some(value) } else { value })
    }

    pub(crate) fn validate_field_defaults(&self) -> Result<(), PlanError> {
        let mut previous = None;
        for (i, row) in self.declared_defaults().iter().enumerate() {
            if previous.is_some_and(|id| id >= row.field.0) || self.default_value(row).is_none() {
                return Err(PlanError::BadReference {
                    table: "field_defaults",
                    row: i as u32,
                    field: "literal",
                });
            }
            previous = Some(row.field.0);
        }
        Ok(())
    }
}
