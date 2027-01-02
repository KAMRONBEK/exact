//! Direct-function signatures, table schemas, SHA-256 type digests, and the `XD01` bytecode
//! trailer section (LLP 1279 D1, D4).

pub use exact_slab::{ColKind as TableScalar, RowLayout, MAX_FIELDS};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;

pub const MAX_DIRECT_PARAMS: usize = 16;

/// Shared build-time refusal across all hosts when `app.ts` imports `exact:table` without any
/// direct function in `app.rs`.
pub const NO_DIRECT_TABLE_REFUSAL: &str =
    "Importing `exact:table` requires at least one direct function in app.rs.";

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TableColumn {
    pub name: String,
    pub kind: TableScalar,
    pub nullable: bool,
    /// Non-empty when the Contract field is a string `enum<...>` vocabulary.
    pub variants: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TableSchema {
    pub name: String,
    pub columns: Vec<TableColumn>,
}

impl TableSchema {
    pub fn row_layout(&self) -> RowLayout {
        let cols: Vec<_> = self
            .columns
            .iter()
            .map(|c| (c.name.as_str(), c.kind, c.nullable))
            .collect();
        RowLayout::new(&cols).expect("valid TableSchema")
    }

    pub fn schema_id(&self) -> u64 {
        exact_slab::compute_schema_id(
            self.columns.len(),
            self.columns
                .iter()
                .map(|c| (c.name.as_str(), c.kind as u8, c.nullable)),
        )
    }

    pub fn write_canonical(&self, out: &mut String) {
        let _ = write!(out, "table {}{{", self.name);
        for (i, c) in self.columns.iter().enumerate() {
            if i != 0 {
                out.push(',');
            }
            let _ = write!(out, "{}:", c.name);
            if c.variants.is_empty() {
                out.push_str(c.kind.canonical_name());
            } else {
                out.push_str("enum(");
                for (j, v) in c.variants.iter().enumerate() {
                    if j != 0 {
                        out.push('|');
                    }
                    let _ = write!(out, "{v:?}");
                }
                out.push(')');
            }
            if c.nullable {
                out.push('?');
            }
        }
        out.push('}');
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ReturnScalar {
    Number = 1,
    Bool = 2,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReturnField {
    pub name: String,
    pub kind: ReturnScalar,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum DirectParam {
    Table(TableSchema),
    Number,
    Bool,
    String,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum DirectReturn {
    Number,
    Bool,
    Record {
        name: String,
        fields: Vec<ReturnField>,
    },
    Table(TableSchema),
    Unit,
    String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReturnLayout {
    pub size: usize,
    pub align: usize,
    pub field_offsets: Vec<usize>,
}

impl DirectReturn {
    /// Layout matching `#[repr(C)]` for `f64`, `bool`, or a flat struct of `f64` and `bool`.
    pub fn c_layout(&self) -> ReturnLayout {
        match self {
            Self::Number => ReturnLayout {
                size: 8,
                align: 8,
                field_offsets: Vec::new(),
            },
            Self::Bool => ReturnLayout {
                size: 1,
                align: 1,
                field_offsets: Vec::new(),
            },
            Self::Record { fields, .. } => {
                let (mut off, mut align, mut offsets) =
                    (0usize, 1usize, Vec::with_capacity(fields.len()));
                for f in fields {
                    let sz = if f.kind == ReturnScalar::Number { 8 } else { 1 };
                    align = align.max(sz);
                    off = exact_slab::align_to(off, sz);
                    offsets.push(off);
                    off += sz;
                }
                ReturnLayout {
                    size: exact_slab::align_to(off, align),
                    align,
                    field_offsets: offsets,
                }
            }
            Self::Table(_) | Self::String => ReturnLayout {
                // Matches `exact_library_abi::View` (`u64` handle + `Bytes { data, length }`).
                size: 8 + core::mem::size_of::<usize>() * 2,
                align: 8,
                field_offsets: Vec::new(),
            },
            Self::Unit => ReturnLayout {
                size: 0,
                align: 1,
                field_offsets: Vec::new(),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DirectFunction {
    pub name: String,
    pub params: Vec<DirectParam>,
    pub ret: DirectReturn,
}

impl DirectFunction {
    pub fn canonical_signature(&self) -> String {
        let mut out = String::from("(");
        for (i, p) in self.params.iter().enumerate() {
            if i != 0 {
                out.push(',');
            }
            match p {
                DirectParam::Table(s) => s.write_canonical(&mut out),
                DirectParam::Number => out.push_str("number"),
                DirectParam::Bool => out.push_str("bool"),
                DirectParam::String => out.push_str("string"),
            }
        }
        out.push_str(")->");
        match &self.ret {
            DirectReturn::Number => out.push_str("number"),
            DirectReturn::Bool => out.push_str("bool"),
            DirectReturn::Record { name, fields } => {
                let _ = write!(out, "{name}{{");
                for (i, f) in fields.iter().enumerate() {
                    if i != 0 {
                        out.push(',');
                    }
                    let ty = if f.kind == ReturnScalar::Number {
                        "number"
                    } else {
                        "bool"
                    };
                    let _ = write!(out, "{}:{ty}", f.name);
                }
                out.push('}');
            }
            DirectReturn::Table(s) => s.write_canonical(&mut out),
            DirectReturn::Unit => out.push_str("unit"),
            DirectReturn::String => out.push_str("string"),
        }
        out
    }

    pub fn digest(&self) -> String {
        let mut hex = String::with_capacity(64);
        for b in Sha256::digest(self.canonical_signature().as_bytes()) {
            let _ = write!(hex, "{b:02x}");
        }
        hex
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirectTrailer {
    pub tables: Vec<TableSchema>,
    pub functions: Vec<DirectFunction>,
}

impl DirectTrailer {
    pub fn is_empty(&self) -> bool {
        self.tables.is_empty() && self.functions.is_empty()
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&(self.tables.len() as u32).to_le_bytes());
        for t in &self.tables {
            encode_table(&mut out, t);
        }
        out.extend_from_slice(&(self.functions.len() as u32).to_le_bytes());
        for f in &self.functions {
            put_str(&mut out, &f.name);
            out.extend_from_slice(&(f.params.len() as u32).to_le_bytes());
            for p in &f.params {
                match p {
                    DirectParam::Table(s) => {
                        out.push(1);
                        encode_table(&mut out, s);
                    }
                    DirectParam::Number => out.push(2),
                    DirectParam::Bool => out.push(3),
                    DirectParam::String => out.push(4),
                }
            }
            match &f.ret {
                DirectReturn::Number => out.push(1),
                DirectReturn::Bool => out.push(2),
                DirectReturn::Record { name, fields } => {
                    out.push(3);
                    put_str(&mut out, name);
                    out.extend_from_slice(&(fields.len() as u32).to_le_bytes());
                    for field in fields {
                        put_str(&mut out, &field.name);
                        out.push(field.kind as u8);
                    }
                }
                DirectReturn::Table(s) => {
                    out.push(4);
                    encode_table(&mut out, s);
                }
                DirectReturn::Unit => out.push(5),
                DirectReturn::String => out.push(6),
            }
        }
        out
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let mut r = Reader(bytes);
        let tables = r.list(1024, Reader::table)?;
        let functions = r.list(1024, |r| {
            let name = r.string()?;
            let params = r.list(MAX_DIRECT_PARAMS, |r| match r.u8()? {
                1 => Some(DirectParam::Table(r.table()?)),
                2 => Some(DirectParam::Number),
                3 => Some(DirectParam::Bool),
                4 => Some(DirectParam::String),
                _ => None,
            })?;
            let ret = match r.u8()? {
                1 => DirectReturn::Number,
                2 => DirectReturn::Bool,
                3 => DirectReturn::Record {
                    name: r.string()?,
                    fields: r.list(MAX_FIELDS, |r| {
                        let name = r.string()?;
                        let kind = match r.u8()? {
                            1 => ReturnScalar::Number,
                            2 => ReturnScalar::Bool,
                            _ => return None,
                        };
                        Some(ReturnField { name, kind })
                    })?,
                },
                4 => DirectReturn::Table(r.table()?),
                5 => DirectReturn::Unit,
                6 => DirectReturn::String,
                _ => return None,
            };
            Some(DirectFunction { name, params, ret })
        })?;
        r.0.is_empty().then_some(Self { tables, functions })
    }
}

/// Refuses any direct function required by `app.ts` that `app.rs` does not offer or offers with
/// other types, with one sentence (LLP 1279 D1).
pub fn check_direct_exports(
    required: &[(String, String)],
    offered: &[(String, String)],
) -> Result<(), String> {
    for (name, digest) in required {
        match offered.iter().find(|(have, _)| have == name) {
            None => {
                return Err(format!(
                    "app.ts imports direct function `{name}`, which app.rs does not offer."
                ))
            }
            Some((_, have)) if have != digest => {
                return Err(format!(
                    "app.ts imports direct function `{name}` with other types than app.rs offers."
                ));
            }
            Some(_) => {}
        }
    }
    Ok(())
}

fn put_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

fn encode_table(out: &mut Vec<u8>, t: &TableSchema) {
    put_str(out, &t.name);
    out.extend_from_slice(&(t.columns.len() as u32).to_le_bytes());
    for c in &t.columns {
        put_str(out, &c.name);
        out.extend_from_slice(&[c.kind as u8, u8::from(c.nullable)]);
        out.extend_from_slice(&(c.variants.len() as u32).to_le_bytes());
        for v in &c.variants {
            put_str(out, v);
        }
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn u8(&mut self) -> Option<u8> {
        let (&b, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(b)
    }

    fn u32(&mut self) -> Option<u32> {
        let (chunk, rest) = self.0.split_first_chunk::<4>()?;
        self.0 = rest;
        Some(u32::from_le_bytes(*chunk))
    }

    fn string(&mut self) -> Option<String> {
        let len = self.u32()? as usize;
        let (bytes, rest) = self.0.split_at_checked(len)?;
        self.0 = rest;
        core::str::from_utf8(bytes).ok().map(str::to_owned)
    }

    fn list<T>(
        &mut self,
        max: usize,
        mut item: impl FnMut(&mut Self) -> Option<T>,
    ) -> Option<Vec<T>> {
        let count = self.u32()? as usize;
        if count > max {
            return None;
        }
        (0..count).map(|_| item(self)).collect()
    }

    fn table(&mut self) -> Option<TableSchema> {
        let name = self.string()?;
        let columns = self.list(MAX_FIELDS, |r| {
            let name = r.string()?;
            let kind = TableScalar::from_app_tag(r.u8()?)?;
            let nullable = match r.u8()? {
                0 => false,
                1 => true,
                _ => return None,
            };
            let variants = r.list(256, Reader::string)?;
            Some(TableColumn {
                name,
                kind,
                nullable,
                variants,
            })
        })?;
        (!columns.is_empty()).then_some(TableSchema { name, columns })
    }
}

/// The native trailer and the WebAssembly export table use the same JavaScript
/// identifier. Package slugs cannot contain `$`, and app functions cannot start with it.
pub fn module_function(package: &str, name: &str) -> String {
    let package = package
        .trim_start_matches('@')
        .replace('_', "_u")
        .replace('-', "_h")
        .replace('/', "$");
    format!("${package}${name}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use exact_js_value::slab::{ColumnKind, SlabLayout};

    fn col(name: &str, kind: TableScalar, nullable: bool) -> TableColumn {
        TableColumn {
            name: name.into(),
            kind,
            nullable,
            variants: Vec::new(),
        }
    }

    fn order_schema() -> TableSchema {
        TableSchema {
            name: "Order".into(),
            columns: vec![
                col("price", TableScalar::F64, false),
                col("quantity", TableScalar::F64, false),
                col("active", TableScalar::Bool, false),
                col("name", TableScalar::Str, false),
            ],
        }
    }

    #[test]
    fn table_schema_matches_exact_js_value_slab_layout_and_hash() {
        let schema = order_schema();
        let slab = SlabLayout::from_fields(
            None,
            vec![
                ("price".into(), ColumnKind::F64, false),
                ("quantity".into(), ColumnKind::F64, false),
                ("active".into(), ColumnKind::Bool, false),
                ("name".into(), ColumnKind::String, false),
            ],
        )
        .unwrap();
        let layout = schema.row_layout();
        assert_eq!(layout.schema_id, slab.schema_id());
        assert_eq!(layout.stride, slab.row_stride());
        assert_eq!(
            layout.cols.iter().map(|c| c.offset).collect::<Vec<_>>(),
            slab.columns()
                .iter()
                .map(|c| c.byte_offset)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn return_record_c_layout_matches_repr_c_alignment() {
        #[repr(C)]
        struct Mixed {
            ok: bool,
            total: f64,
            extra: bool,
        }
        let ret = DirectReturn::Record {
            name: "Mixed".into(),
            fields: vec![
                ReturnField {
                    name: "ok".into(),
                    kind: ReturnScalar::Bool,
                },
                ReturnField {
                    name: "total".into(),
                    kind: ReturnScalar::Number,
                },
                ReturnField {
                    name: "extra".into(),
                    kind: ReturnScalar::Bool,
                },
            ],
        };
        let layout = ret.c_layout();
        assert_eq!(layout.size, core::mem::size_of::<Mixed>());
        assert_eq!(layout.align, core::mem::align_of::<Mixed>());
        assert_eq!(
            layout.field_offsets,
            vec![
                core::mem::offset_of!(Mixed, ok),
                core::mem::offset_of!(Mixed, total),
                core::mem::offset_of!(Mixed, extra),
            ]
        );
    }

    #[test]
    fn digest_and_trailer_and_export_checks() {
        let f1 = DirectFunction {
            name: "best".into(),
            params: vec![DirectParam::Table(order_schema()), DirectParam::Number],
            ret: DirectReturn::Record {
                name: "Best".into(),
                fields: vec![
                    ReturnField {
                        name: "total".into(),
                        kind: ReturnScalar::Number,
                    },
                    ReturnField {
                        name: "active".into(),
                        kind: ReturnScalar::Bool,
                    },
                ],
            },
        };
        let mut f2 = f1.clone();
        if let DirectReturn::Record { fields, .. } = &mut f2.ret {
            fields.swap(0, 1);
        }
        assert_ne!(f1.digest(), f2.digest());

        let trailer = DirectTrailer {
            tables: vec![order_schema()],
            functions: vec![f1.clone()],
        };
        let encoded = trailer.encode();
        assert_eq!(DirectTrailer::decode(&encoded), Some(trailer));
        assert!(DirectTrailer::decode(&encoded[..encoded.len() - 1]).is_none());

        let req = vec![("best".into(), f1.digest())];
        assert!(check_direct_exports(&req, &req).is_ok());
        assert!(check_direct_exports(&req, &[])
            .unwrap_err()
            .contains("does not offer"));
        assert!(check_direct_exports(&req, &[("best".into(), f2.digest())])
            .unwrap_err()
            .contains("other types"));

        // Distinct nominal record names and enum variant sets change the digest while keeping
        // the runtime schema_id structural.
        let point = TableSchema {
            name: "Point".into(),
            columns: vec![col("x", TableScalar::F64, false)],
        };
        let velocity = TableSchema {
            name: "Velocity".into(),
            ..point.clone()
        };
        assert_eq!(point.schema_id(), velocity.schema_id());
        let fn_point = DirectFunction {
            name: "f".into(),
            params: vec![DirectParam::Table(point)],
            ret: DirectReturn::Number,
        };
        let fn_vel = DirectFunction {
            name: "f".into(),
            params: vec![DirectParam::Table(velocity)],
            ret: DirectReturn::Number,
        };
        assert_ne!(fn_point.digest(), fn_vel.digest());

        let enum_a = TableSchema {
            name: "Tag".into(),
            columns: vec![TableColumn {
                name: "k".into(),
                kind: TableScalar::Str,
                nullable: false,
                variants: vec!["open".into(), "closed".into()],
            }],
        };
        let enum_b = TableSchema {
            name: "Tag".into(),
            columns: vec![TableColumn {
                name: "k".into(),
                kind: TableScalar::Str,
                nullable: false,
                variants: vec!["draft".into(), "live".into()],
            }],
        };
        assert_eq!(enum_a.schema_id(), enum_b.schema_id());
        let fn_a = DirectFunction {
            name: "g".into(),
            params: vec![DirectParam::Table(enum_a)],
            ret: DirectReturn::Number,
        };
        let fn_b = DirectFunction {
            name: "g".into(),
            params: vec![DirectParam::Table(enum_b)],
            ret: DirectReturn::Number,
        };
        assert_ne!(fn_a.digest(), fn_b.digest());

        // Zero-column tables are rejected by DirectTrailer::decode.
        let bad = DirectTrailer {
            tables: vec![TableSchema {
                name: "Empty".into(),
                columns: Vec::new(),
            }],
            functions: Vec::new(),
        };
        assert!(DirectTrailer::decode(&bad.encode()).is_none());
    }
}
