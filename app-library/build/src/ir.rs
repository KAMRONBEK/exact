//! Language-neutral intermediate representation of an app's Contract types, sources, direct
//! functions, tables, and packages (LLP 1279 D6).
//!
//! Reads [`ContractPlans`] once and produces an [`AppIr`] consumed by every language template
//! (`codegen`, `codegen_c`, `codegen_cpp`, `codegen_zig`, `codegen_laser`, `codegen_blood`).
//! Nothing about any target language lives here.

use crate::codegen::ContractPlans;
use crate::direct::{AppDirectSurface, ExportDecl};
use exact_js_api::direct::{DirectParam, DirectReturn, ReturnField, ReturnScalar, MAX_FIELDS};
use exact_plan::{FieldsId, Plan, SourcesRow, TypeKind, TypesId};
use exact_slab::{flat_list_layout, flat_record_layout, ColKind};
use std::collections::{BTreeMap, BTreeSet};

/// Language-neutral description of an app's Contract interface for one compiled library.
#[derive(Clone, Debug, PartialEq)]
pub struct AppIr {
    pub process_programs: Option<Vec<String>>,
    pub app_id: Option<String>,
    pub screenshot_reads: Option<String>,
    /// Declared string-vocabulary enums in Contract declaration order.
    pub string_enums: Vec<StringEnumIr>,
    /// Declared Contract records reachable on any host, in deterministic Contract-name order.
    pub records: Vec<RecordIr>,
    /// Declared payload-bearing tagged enums reachable on any host, in Contract-name order.
    pub tagged_enums: Vec<TaggedEnumIr>,
    /// App sources known to the Contract plan or named in the language's export header.
    pub sources: Vec<SourceIr>,
    /// Direct functions exported by this library.
    pub direct_functions: Vec<DirectFnIr>,
    /// Flat-record table schemas reachable from the Contract (for `exact:table` and builders).
    pub tables: Vec<TableIr>,
    /// Declared packages/modules referenced by the Contract plan.
    pub packages: Vec<PackageIr>,
    /// Optional author app type/struct name from the export header.
    pub app_type: Option<String>,
}

/// A declared string-vocabulary enum (`enum Sort = *"featured" | "price-asc"`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StringEnumIr {
    pub name: String,
    pub values: Vec<String>,
    pub default_index: usize,
    /// Contract name of an earlier canonical enum with identical `values`, if aliased.
    pub alias_of: Option<String>,
}

/// Language-neutral Contract type reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TypeRef {
    Number,
    Bool,
    String,
    Unit,
    /// Reference to a declared canonical [`StringEnumIr`] by Contract name.
    StringEnum(String),
    /// Anonymous inline string-literal union not matching a declared `StringEnumIr`.
    InlineStringEnum(Vec<String>),
    Option(Box<TypeRef>),
    List(Box<TypeRef>),
    /// Reference to a [`RecordIr`] by Contract name.
    Record(String),
    /// Reference to a [`TaggedEnumIr`] by Contract name.
    TaggedEnum(String),
}

/// Default value declared on a Contract record field for JSON decoding.
#[derive(Clone, Debug, PartialEq)]
pub enum DefaultVal {
    Bool(bool),
    Number(f64),
    String(String),
    StringEnum { enum_name: String, value: String },
    EmptyList,
    None,
    Some(Box<DefaultVal>),
}

/// One field of a Contract record.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldIr {
    pub name: String,
    pub ty: TypeRef,
    pub default: Option<DefaultVal>,
}

/// One column in an IBSL v1 flat-record table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableColIr {
    pub field_index: usize,
    pub name: String,
    pub kind: ColKind,
    pub nullable: bool,
    pub offset: usize,
    /// Canonical string-enum Contract name when this `Str` column is a declared string enum.
    pub string_enum: Option<String>,
}

/// IBSL v1 binary table layout for a flat Contract record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableIr {
    pub name: String,
    pub schema_id: u64,
    pub stride: usize,
    pub has_null_mask: bool,
    pub columns: Vec<TableColIr>,
}

/// C ABI layout for a flat record of non-optional numbers and booleans returned by direct functions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectReturnLayoutIr {
    pub size: usize,
    pub align: usize,
    /// `(contract_field_name, scalar_kind, byte_offset)` in declaration order.
    pub fields: Vec<(String, ReturnScalar, usize)>,
}

/// A declared Contract record.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordIr {
    pub name: String,
    pub fields: Vec<FieldIr>,
    /// Present when this record is flat (numbers, booleans, strings, optional scalars, <= 64 cols).
    pub table: Option<TableIr>,
    /// Present when this record holds only non-optional numbers and booleans (direct return).
    pub direct_return: Option<DirectReturnLayoutIr>,
}

/// One payload field of a tagged enum variant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaggedVariantFieldIr {
    pub name: String,
    /// Index in the flattened wire record `["$", Variant__field, ...]`.
    pub plan_index: usize,
    pub ty: TypeRef,
}

/// One variant of a tagged enum.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaggedVariantIr {
    pub name: String,
    pub fields: Vec<TaggedVariantFieldIr>,
}

/// A declared payload-bearing tagged enum (`enum Draft = Clean | Editing(...)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaggedEnumIr {
    pub name: String,
    /// Types of every flattened wire record slot (slot 0 is `"$"` tag string).
    pub plan_field_types: Vec<TypeRef>,
    pub variants: Vec<TaggedVariantIr>,
}

/// Kind of one parameter of a Contract app source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceParamKind {
    Value(TypeRef),
    /// Flat-record list delivered as an IBSL v1 table view.
    Table {
        record: String,
        table: TableIr,
    },
}

/// One parameter of a Contract app source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceParamIr {
    pub index: usize,
    pub kind: SourceParamKind,
}

/// Delivery mode of a typed stream (`Stream<T>` vs `EveryStream<T>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamMode {
    Latest,
    Every,
}

/// A sender carries the Contract result type unless it sends bytes encoded as a string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamSourceIr {
    pub mode: StreamMode,
    pub is_bytes: bool,
}

/// One Contract app source (active on this host, pruned on this host, or extra exported).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceIr {
    pub name: String,
    /// Whether this source is active in this host's dispatch plan.
    pub active: bool,
    /// Whether this language's export header exports this source.
    pub exported: bool,
    /// Whether this source appears anywhere in the whole Contract plan.
    pub in_whole_plan: bool,
    pub params: Vec<SourceParamIr>,
    /// Return type from the dispatch plan (or whole plan when pruned on this host).
    pub ret: Option<TypeRef>,
    /// Present when the return type is a list of flat Contract records (`Table<R>`).
    pub ret_table: Option<TableIr>,
    /// Present when the handler accepts a trailing `Stream<T>` / `EveryStream<T>`.
    pub stream: Option<StreamSourceIr>,
    pub provider: Option<crate::codegen::ProviderSource>,
    pub scalar_count: usize,
    pub table_count: usize,
}

/// One parameter of a synchronous direct function (`exact:app`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DirectParamIr {
    Table {
        record: String,
        schema_id: u64,
        stride: usize,
        has_null_mask: bool,
        /// `true` when the function takes an owned `Table<R>` instead of borrowed `Rows<'_, R>`.
        owned: bool,
    },
    Number,
    Bool,
    String,
}

/// Return type of a synchronous direct function (`exact:app`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DirectReturnIr {
    Number,
    Bool,
    Record {
        name: String,
        layout: DirectReturnLayoutIr,
    },
    Table {
        record: String,
        schema_id: u64,
        stride: usize,
        has_null_mask: bool,
    },
    Unit,
    String,
}

/// One exported synchronous direct function (`exact:app`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectFnIr {
    pub export: String,
    pub name: String,
    pub digest: String,
    pub params: Vec<DirectParamIr>,
    pub ret: DirectReturnIr,
    pub fallible: bool,
}

/// One declared package operation referenced in the Contract plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageIr {
    pub package: String,
    pub declared: String,
    pub source: String,
    pub params: Vec<TypeRef>,
    pub ret: TypeRef,
}

fn local_name(name: &str) -> &str {
    if name.starts_with("local/") || name.starts_with("@exact/") {
        return name.rsplit_once('.').map_or(name, |(_, method)| method);
    }
    name
}

impl SourceIr {
    /// Low-level bindings open their own streams. The carrier takes the policy
    /// from the declaration, even when the library calls a different opener.
    pub(crate) fn stream_policy(&self) -> String {
        use crate::codegen::ProviderSource;
        match self.provider {
            Some(ProviderSource::Latest) => "latest".into(),
            Some(ProviderSource::Lossless(n)) => format!("every/{n}"),
            Some(ProviderSource::Recent(n)) => format!("recent/{n}"),
            _ => String::new(),
        }
    }

    pub fn method(&self) -> &str {
        local_name(&self.name)
    }
}

fn is_binding_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('@')
}

pub(crate) fn is_app_source(plan: &Plan, name: &str) -> bool {
    !exact_plan::runner_owned_source(name)
        && plan.module_named(name).is_none()
        && plan.fetch_named(name).is_none()
}

/// Builds the language-neutral [`AppIr`] once from `plans`, `decl`, and `direct`.
pub fn build(
    plans: &ContractPlans,
    decl: &ExportDecl,
    direct: &AppDirectSurface,
) -> Result<AppIr, String> {
    plans
        .whole
        .redecode()
        .map_err(|e| format!("invalid contract plan: {e:?}"))?;
    if let Some(host) = &plans.host {
        host.redecode()
            .map_err(|e| format!("invalid host plan: {e:?}"))?;
    }

    let whole = &plans.whole;
    let dispatch = plans.dispatch_plan();

    // An app can use all its own shapes. A reusable provider only sees the
    // types of its operations, so an unrelated screen cannot shadow a row type.
    let exported_set: BTreeSet<&str> = decl.sources.iter().map(String::as_str).collect();
    let provider = !exported_set.is_empty()
        && exported_set
            .iter()
            .all(|name| plans.provider_sources.contains_key(*name));
    let mut reachable: BTreeMap<String, TypesId> = BTreeMap::new();
    for (i, row) in whole.types.iter().enumerate() {
        let name = whole.str(row.name);
        if !provider
            && row.kind == TypeKind::Record
            && is_binding_name(name)
            && name == local_name(name)
            && !plans.call_records.contains(name)
        {
            reach_contract(whole, TypesId(i as u32), &mut reachable)?;
        }
    }
    for row in &whole.sources {
        let name = whole.str(row.name);
        if !is_app_source(whole, name)
            || (provider || plans.provider_sources.contains_key(name))
                && !exported_set.contains(name)
        {
            continue;
        }
        reach_contract(whole, row.ty, &mut reachable)?;
        for param in row.params.iter() {
            reach_contract(
                whole,
                whole.source_params[param.0 as usize].ty,
                &mut reachable,
            )?;
        }
    }

    // 2. Index declared string enums (deduplicating identical value sets as aliases) and tagged enums.
    let mut enum_by_values: BTreeMap<Vec<String>, String> = BTreeMap::new();
    let mut string_enums = Vec::new();
    let mut seen_enum_names = BTreeSet::new();
    for d in &plans.string_enums {
        if !is_binding_name(&d.name) || d.values.is_empty() {
            continue;
        }
        if !seen_enum_names.insert(d.name.clone()) {
            continue;
        }
        let default_index = d
            .default
            .as_deref()
            .and_then(|def| d.values.iter().position(|v| v == def))
            .unwrap_or(0);
        if let Some(canon) = enum_by_values.get(&d.values) {
            string_enums.push(StringEnumIr {
                name: d.name.clone(),
                values: d.values.clone(),
                default_index,
                alias_of: Some(canon.clone()),
            });
        } else {
            enum_by_values.insert(d.values.clone(), d.name.clone());
            string_enums.push(StringEnumIr {
                name: d.name.clone(),
                values: d.values.clone(),
                default_index,
                alias_of: None,
            });
        }
    }

    let tagged_by_name: BTreeMap<&str, &crate::TaggedEnumDecl> = plans
        .tagged_enums
        .iter()
        .filter(|d| is_binding_name(&d.name))
        .map(|d| (d.name.as_str(), d))
        .collect();

    let ctx = TypeCtx {
        enum_by_values: &enum_by_values,
        tagged_by_name: &tagged_by_name,
    };

    // 3. Emit Records and TaggedEnums in deterministic Contract-name order.
    let mut records = Vec::new();
    let mut tagged_enums = Vec::new();
    let mut tables = Vec::new();

    for (contract_name, &ty_id) in &reachable {
        if let Some(&tagged) = tagged_by_name.get(contract_name.as_str()) {
            tagged_enums.push(build_tagged_enum(whole, &ctx, ty_id, tagged)?);
        } else {
            let rec = build_record(whole, &ctx, contract_name, ty_id)?;
            if let Some(t) = &rec.table {
                tables.push(t.clone());
            }
            records.push(rec);
        }
    }

    // Include any table from `direct.tables` not already present (e.g. a shape only used by
    // direct functions and not reachable from Contract resources).
    for schema in &direct.tables {
        if !tables.iter().any(|t| t.name == schema.name) {
            let laid = schema.row_layout();
            let columns = schema
                .columns
                .iter()
                .zip(&laid.cols)
                .enumerate()
                .map(|(idx, (col, l))| {
                    let string_enum = (!col.variants.is_empty())
                        .then(|| enum_by_values.get(&col.variants).cloned())
                        .flatten();
                    TableColIr {
                        field_index: idx,
                        name: col.name.clone(),
                        kind: l.kind,
                        nullable: l.nullable,
                        offset: l.offset,
                        string_enum,
                    }
                })
                .collect();
            tables.push(TableIr {
                name: schema.name.clone(),
                schema_id: laid.schema_id,
                stride: laid.stride,
                has_null_mask: laid.has_null_mask,
                columns,
            });
        }
    }

    // 4. Sources (active in dispatch plan, inactive in whole plan, and extra exported names).
    let active_map: BTreeMap<&str, &SourcesRow> = dispatch
        .sources
        .iter()
        .filter(|row| is_app_source(dispatch, dispatch.str(row.name)))
        .map(|row| (dispatch.str(row.name), row))
        .collect();
    let whole_map: BTreeMap<&str, &SourcesRow> = whole
        .sources
        .iter()
        .filter(|row| is_app_source(whole, whole.str(row.name)))
        .map(|row| (whole.str(row.name), row))
        .collect();

    let mut source_names: BTreeSet<&str> = BTreeSet::new();
    if !provider {
        source_names.extend(active_map.keys().copied());
        source_names.extend(whole_map.keys().copied());
        source_names.retain(|name| !plans.provider_sources.contains_key(*name));
    }
    source_names.extend(exported_set.iter().copied());

    let mut sources = Vec::with_capacity(source_names.len());
    for name in source_names {
        let exported = exported_set.contains(name);
        if let Some(&row) = active_map.get(name) {
            sources.push(build_source(
                dispatch,
                &ctx,
                name,
                row,
                true,
                exported,
                whole_map.contains_key(name),
                decl.stream_sources.get(name).copied().flatten(),
            )?);
        } else if let Some(&row) = whole_map.get(name) {
            sources.push(build_source(
                whole,
                &ctx,
                name,
                row,
                false,
                exported,
                true,
                decl.stream_sources.get(name).copied().flatten(),
            )?);
        } else {
            sources.push(SourceIr {
                name: name.to_owned(),
                active: false,
                exported,
                in_whole_plan: false,
                params: Vec::new(),
                ret: None,
                ret_table: None,
                stream: decl.stream_sources.get(name).copied().flatten(),
                provider: None,
                scalar_count: 0,
                table_count: 0,
            });
        }
    }

    for source in &mut sources {
        source.provider = plans.provider_sources.get(&source.name).copied();
    }

    // 5. Direct functions.
    let mut direct_functions = Vec::with_capacity(direct.functions.len());
    for (fn_idx, (func, &fallible)) in direct.functions.iter().zip(&direct.fallible).enumerate() {
        let owned_flags = direct.owned_table_params.get(fn_idx);
        let params = func
            .params
            .iter()
            .enumerate()
            .map(|(p_idx, p)| match p {
                DirectParam::Table(schema) => {
                    let laid = schema.row_layout();
                    DirectParamIr::Table {
                        record: schema.name.clone(),
                        schema_id: laid.schema_id,
                        stride: laid.stride,
                        has_null_mask: laid.has_null_mask,
                        owned: owned_flags
                            .and_then(|v| v.get(p_idx))
                            .copied()
                            .unwrap_or(false),
                    }
                }
                DirectParam::Number => DirectParamIr::Number,
                DirectParam::Bool => DirectParamIr::Bool,
                DirectParam::String => DirectParamIr::String,
            })
            .collect();
        let ret = match &func.ret {
            DirectReturn::Number => DirectReturnIr::Number,
            DirectReturn::Bool => DirectReturnIr::Bool,
            DirectReturn::Record { name, fields } => {
                let c = func.ret.c_layout();
                DirectReturnIr::Record {
                    name: name.clone(),
                    layout: DirectReturnLayoutIr {
                        size: c.size,
                        align: c.align,
                        fields: fields
                            .iter()
                            .zip(&c.field_offsets)
                            .map(|(f, &off)| (f.name.clone(), f.kind, off))
                            .collect(),
                    },
                }
            }
            DirectReturn::Table(schema) => {
                let laid = schema.row_layout();
                DirectReturnIr::Table {
                    record: schema.name.clone(),
                    schema_id: laid.schema_id,
                    stride: laid.stride,
                    has_null_mask: laid.has_null_mask,
                }
            }
            DirectReturn::Unit => DirectReturnIr::Unit,
            DirectReturn::String => DirectReturnIr::String,
        };
        direct_functions.push(DirectFnIr {
            export: match &decl.package {
                Some(id) if func.name != exact_library_abi::IMAGE_DECODER => {
                    exact_js_api::direct::module_function(id, &func.name)
                }
                _ => func.name.clone(),
            },
            name: func.name.clone(),
            digest: if func.name == exact_library_abi::IMAGE_DECODER {
                exact_library_abi::IMAGE_DIGEST.to_owned()
            } else {
                func.digest()
            },
            params,
            ret,
            fallible,
        });
    }

    // 6. Declared packages/modules in the whole plan.
    let mut packages = Vec::with_capacity(whole.modules.len());
    for m in &whole.modules {
        let src = whole.source(m.source);
        let mut params = Vec::with_capacity(src.params.len as usize);
        for pid in src.params.iter() {
            let pty = whole.source_params[pid.0 as usize].ty;
            params.push(ctx.type_ref(whole, pty)?);
        }
        let ret = ctx.type_ref(whole, src.ty)?;
        packages.push(PackageIr {
            package: whole.str(m.package).to_owned(),
            declared: whole.str(m.declared).to_owned(),
            source: whole.str(src.name).to_owned(),
            params,
            ret,
        });
    }

    Ok(AppIr {
        app_id: exported_set
            .iter()
            .any(|name| name.starts_with("@exact/login-item."))
            .then(|| plans.app_id.clone()),
        screenshot_reads: exported_set
            .contains("local/screenshots.saveScreenshot")
            .then(|| plans.screenshot_reads.clone()),
        process_programs: exported_set
            .iter()
            .any(|name| name.starts_with("local/process."))
            .then(|| plans.process_programs.clone()),
        string_enums,
        records,
        tagged_enums,
        sources,
        direct_functions,
        tables,
        packages,
        app_type: decl.app_type.clone(),
    })
}

struct TypeCtx<'a> {
    enum_by_values: &'a BTreeMap<Vec<String>, String>,
    tagged_by_name: &'a BTreeMap<&'a str, &'a crate::TaggedEnumDecl>,
}

impl<'a> TypeCtx<'a> {
    fn string_enum_values(&self, plan: &'a Plan, ty: TypesId) -> Option<Vec<String>> {
        let row = plan.type_(ty);
        if row.kind != TypeKind::String || row.fields.is_empty() {
            return None;
        }
        Some(
            row.fields
                .iter()
                .map(|id| plan.str(plan.field(id).name).to_owned())
                .collect(),
        )
    }

    fn resolve_string_enum(&self, plan: &Plan, ty: TypesId) -> Option<String> {
        let vals = self.string_enum_values(plan, ty)?;
        self.enum_by_values.get(&vals).cloned()
    }

    fn type_ref(&self, plan: &Plan, ty: TypesId) -> Result<TypeRef, String> {
        let row = plan
            .types
            .get(ty.0 as usize)
            .ok_or_else(|| format!("type {} out of range", ty.0))?;
        let elem = || {
            row.elem
                .ok_or_else(|| format!("type {} has no element", ty.0))
        };
        Ok(match row.kind {
            TypeKind::Number => TypeRef::Number,
            TypeKind::Bool => TypeRef::Bool,
            TypeKind::Unit => TypeRef::Unit,
            TypeKind::String => match self.string_enum_values(plan, ty) {
                Some(vals) => match self.enum_by_values.get(&vals) {
                    Some(en) => TypeRef::StringEnum(en.clone()),
                    None => TypeRef::InlineStringEnum(vals),
                },
                None => TypeRef::String,
            },
            TypeKind::Option => TypeRef::Option(Box::new(self.type_ref(plan, elem()?)?)),
            TypeKind::List => TypeRef::List(Box::new(self.type_ref(plan, elem()?)?)),
            TypeKind::Record => {
                let name = local_name(plan.str(row.name));
                if name.is_empty() {
                    return Err(format!("type {} is a record with no shape name", ty.0));
                }
                if self.tagged_by_name.contains_key(name) {
                    TypeRef::TaggedEnum(name.to_owned())
                } else {
                    TypeRef::Record(name.to_owned())
                }
            }
        })
    }

    fn table_ir(&self, plan: &Plan, ty_id: TypesId, name: &str) -> Option<TableIr> {
        let layout = flat_record_layout(plan, ty_id)?;
        let row = plan.type_(ty_id);
        let columns = row
            .fields
            .iter()
            .zip(&layout.cols)
            .enumerate()
            .map(|(idx, (fid, laid))| {
                let field = plan.field(fid);
                let inner_ty = if laid.nullable {
                    plan.type_(field.ty).elem.unwrap()
                } else {
                    field.ty
                };
                let string_enum = if laid.kind == ColKind::Str {
                    self.resolve_string_enum(plan, inner_ty)
                } else {
                    None
                };
                TableColIr {
                    field_index: idx,
                    name: plan.str(field.name).to_owned(),
                    kind: laid.kind,
                    nullable: laid.nullable,
                    offset: laid.offset,
                    string_enum,
                }
            })
            .collect();
        Some(TableIr {
            name: name.to_owned(),
            schema_id: layout.schema_id,
            stride: layout.stride,
            has_null_mask: layout.has_null_mask,
            columns,
        })
    }
}

fn reach_contract(
    plan: &Plan,
    ty: TypesId,
    out: &mut BTreeMap<String, TypesId>,
) -> Result<(), String> {
    let row = plan.types.get(ty.0 as usize).ok_or("a type out of range")?;
    match row.kind {
        TypeKind::Option | TypeKind::List => {
            reach_contract(plan, row.elem.ok_or("a type with no element")?, out)
        }
        TypeKind::Record => {
            let name = local_name(plan.str(row.name));
            if name.is_empty() {
                return Err(format!("type {} is a record with no shape name", ty.0));
            }
            if out.contains_key(name) {
                return Ok(());
            }
            out.insert(name.to_owned(), ty);
            for fid in row.fields.iter() {
                let f = plan.field(fid);
                reach_contract(plan, f.ty, out)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn direct_return_layout(plan: &Plan, name: &str, ty_id: TypesId) -> Option<DirectReturnLayoutIr> {
    let row = plan.type_(ty_id);
    if row.kind != TypeKind::Record || row.fields.is_empty() || row.fields.len as usize > MAX_FIELDS
    {
        return None;
    }
    let mut fields = Vec::with_capacity(row.fields.len as usize);
    for fid in row.fields.iter() {
        let f = plan.field(fid);
        let kind = match plan.type_(f.ty).kind {
            TypeKind::Number => ReturnScalar::Number,
            TypeKind::Bool => ReturnScalar::Bool,
            _ => return None,
        };
        fields.push(ReturnField {
            name: plan.str(f.name).to_owned(),
            kind,
        });
    }
    let c = DirectReturn::Record {
        name: name.to_owned(),
        fields: fields.clone(),
    }
    .c_layout();
    Some(DirectReturnLayoutIr {
        size: c.size,
        align: c.align,
        fields: fields
            .into_iter()
            .zip(c.field_offsets)
            .map(|(f, off)| (f.name, f.kind, off))
            .collect(),
    })
}

fn field_default(
    plan: &Plan,
    ctx: &TypeCtx<'_>,
    fid: FieldsId,
    fty: TypesId,
) -> Result<Option<DefaultVal>, String> {
    let Some(def) = plan.default_for(fid) else {
        return Ok(None);
    };
    let text = plan.str(def.literal);
    let optional = plan.type_(fty).kind == TypeKind::Option;
    if def.kind == TypeKind::Option {
        return Ok(Some(DefaultVal::None));
    }
    let inner_ty = if optional {
        plan.type_(fty).elem.ok_or("option default with no elem")?
    } else {
        fty
    };
    let inner = match def.kind {
        TypeKind::Bool => DefaultVal::Bool(text == "true"),
        TypeKind::Number => {
            let n: f64 = text
                .parse()
                .map_err(|_| format!("invalid number default `{text}`"))?;
            DefaultVal::Number(n)
        }
        TypeKind::String => match ctx.resolve_string_enum(plan, inner_ty) {
            Some(enum_name) => DefaultVal::StringEnum {
                enum_name,
                value: text.to_owned(),
            },
            None => DefaultVal::String(text.to_owned()),
        },
        TypeKind::List => DefaultVal::EmptyList,
        _ => return Ok(None),
    };
    Ok(Some(if optional {
        DefaultVal::Some(Box::new(inner))
    } else {
        inner
    }))
}

fn build_record(
    plan: &Plan,
    ctx: &TypeCtx<'_>,
    name: &str,
    ty_id: TypesId,
) -> Result<RecordIr, String> {
    let row = plan.type_(ty_id);
    let mut fields = Vec::with_capacity(row.fields.len as usize);
    for fid in row.fields.iter() {
        let f = plan.field(fid);
        let fname = plan.str(f.name).to_owned();
        let ty = ctx.type_ref(plan, f.ty)?;
        let default = field_default(plan, ctx, fid, f.ty)?;
        fields.push(FieldIr {
            name: fname,
            ty,
            default,
        });
    }
    let table = ctx.table_ir(plan, ty_id, name);
    let direct_return = direct_return_layout(plan, name, ty_id);
    Ok(RecordIr {
        name: name.to_owned(),
        fields,
        table,
        direct_return,
    })
}

fn build_tagged_enum(
    plan: &Plan,
    ctx: &TypeCtx<'_>,
    ty_id: TypesId,
    decl: &crate::TaggedEnumDecl,
) -> Result<TaggedEnumIr, String> {
    let row = plan.type_(ty_id);
    let mut plan_field_types = Vec::with_capacity(row.fields.len as usize);
    let mut field_index: BTreeMap<&str, (usize, TypesId)> = BTreeMap::new();
    for (idx, fid) in row.fields.iter().enumerate() {
        let f = plan.field(fid);
        let name = plan.str(f.name);
        field_index.insert(name, (idx, f.ty));
        plan_field_types.push(ctx.type_ref(plan, f.ty)?);
    }

    let mut variants = Vec::with_capacity(decl.variants.len());
    for v in &decl.variants {
        let mut fields = Vec::with_capacity(v.fields.len());
        for fname in &v.fields {
            let flat_key = format!("{}__{fname}", v.name);
            let &(idx, fty) = field_index.get(flat_key.as_str()).ok_or_else(|| {
                format!(
                    "enum `{}` variant `{}` field `{fname}` missing from plan",
                    decl.name, v.name
                )
            })?;
            fields.push(TaggedVariantFieldIr {
                name: fname.clone(),
                plan_index: idx,
                ty: ctx.type_ref(plan, fty)?,
            });
        }
        variants.push(TaggedVariantIr {
            name: v.name.clone(),
            fields,
        });
    }
    Ok(TaggedEnumIr {
        name: decl.name.clone(),
        plan_field_types,
        variants,
    })
}

fn build_source(
    plan: &Plan,
    ctx: &TypeCtx<'_>,
    name: &str,
    row: &SourcesRow,
    active: bool,
    exported: bool,
    in_whole_plan: bool,
    stream: Option<StreamSourceIr>,
) -> Result<SourceIr, String> {
    let mut params = Vec::with_capacity(row.params.len as usize);
    let mut scalar_count = 0usize;
    let mut table_count = 0usize;
    for (idx, pid) in row.params.iter().enumerate() {
        let pty = plan.source_params[pid.0 as usize].ty;
        if flat_list_layout(plan, pty).is_some() {
            let elem = plan.type_(pty).elem.ok_or("flat list missing elem")?;
            let rec_name = plan.str(plan.type_(elem).name).to_owned();
            let table = ctx
                .table_ir(plan, elem, &rec_name)
                .ok_or("flat record table missing")?;
            params.push(SourceParamIr {
                index: idx,
                kind: SourceParamKind::Table {
                    record: rec_name,
                    table,
                },
            });
            table_count += 1;
        } else {
            params.push(SourceParamIr {
                index: idx,
                kind: SourceParamKind::Value(ctx.type_ref(plan, pty)?),
            });
            scalar_count += 1;
        }
    }
    let ret = Some(ctx.type_ref(plan, row.ty)?);
    if stream.is_some_and(|s| s.is_bytes) && ret.as_ref() != Some(&TypeRef::String) {
        return Err(format!(
            "stream source `{name}` uses `Stream<Bytes>`, which requires Contract return type `string` (standard padded base64), not {:?}",
            ret
        ));
    }
    let ret_table = if flat_list_layout(plan, row.ty).is_some() {
        let elem = plan.type_(row.ty).elem.ok_or("flat list missing elem")?;
        let rec_name = plan.str(plan.type_(elem).name).to_owned();
        ctx.table_ir(plan, elem, &rec_name)
    } else {
        None
    };
    Ok(SourceIr {
        name: name.to_owned(),
        active,
        exported,
        in_whole_plan,
        params,
        ret,
        ret_table,
        stream,
        provider: None,
        scalar_count,
        table_count,
    })
}

impl DirectFnIr {
    pub(crate) fn decoder(&self) -> bool {
        self.digest == exact_library_abi::IMAGE_DIGEST
    }
}
