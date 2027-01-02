use super::{Result, TypeRef};
use exact_module_schema::codegen::id_type;

/// The Kotlin type, reader and writer for one wire value.
pub(super) fn codec(t: &TypeRef, value: &str, depth: usize) -> Result<(String, String, String)> {
    use TypeRef::*;
    let scalar = |ty: &str, method: &str| {
        (
            ty.into(),
            format!("args.{method}()"),
            format!("out.{method}({value})"),
        )
    };
    let var = format!("item{depth}");
    Ok(match t {
        Unit => scalar("Unit", "unit"),
        Bool => scalar("Boolean", "boolean"),
        Int { .. } => scalar("Long", "integer"),
        Float { .. } => scalar("Double", "number"),
        Id { entity } => {
            let ty = id_type(entity).to_string();
            let read = format!("{ty}(args.text())");
            (ty, read, format!("out.text({value}.value)"))
        }
        String { .. } => scalar("String", "text"),
        Bytes { .. } => scalar("ByteArray", "bytes"),
        Handle { .. } => return Err("Android local calls cannot encode handles".into()),
        Named { name } => (
            format!("`{name}`"),
            format!("get_{name}(args)"),
            format!("put_{name}(out, {value})"),
        ),
        Option { inner } => {
            if matches!(**inner, Option { .. }) {
                return Err("Android providers cannot distinguish nested options".into());
            }
            let (ty, read, write) = codec(inner, &var, depth + 1)?;
            (
                format!("{ty}?"),
                format!("args.option {{ {read} }}"),
                format!("out.option({value}) {{ {var} -> {write} }}"),
            )
        }
        List { item, max_len } => {
            let limit = max_len.unwrap_or(u32::MAX).min(i32::MAX as u32);
            let (ty, read, write) = codec(item, &var, depth + 1)?;
            (
                format!("List<{ty}>"),
                format!("args.list({limit}) {{ {read} }}"),
                format!("out.list({value}, {limit}) {{ {var} -> {write} }}"),
            )
        }
    })
}

pub(super) fn input_shape(ty: &TypeRef, shape: &str) -> bool {
    match ty {
        TypeRef::Option { inner } | TypeRef::List { item: inner, .. } => input_shape(inner, shape),
        TypeRef::Named { name } => name == shape,
        _ => false,
    }
}
