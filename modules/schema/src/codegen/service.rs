//! The Rust interface of a provider that a session's worker runs, for every host that links one.
use super::*;

/// Whether a host's session can check a result of type `ty`. A `deep` one checks the whole value
/// by its type, so it also takes lists, optional values and records inside each other.
fn carries(ty: &TypeRef, deep: bool) -> bool {
    match innermost(ty, deep) {
        TypeRef::Bool | TypeRef::Id { .. } | TypeRef::String { .. } | TypeRef::Float { .. } => true,
        TypeRef::Named { .. } => deep,
        _ => false,
    }
}

fn innermost(ty: &TypeRef, deep: bool) -> &TypeRef {
    nested(ty).last().filter(|_| deep).unwrap_or(ty)
}

/// Emit `Operations` for the provider to implement, and the adapter that calls it.
pub(super) fn operations(
    host: &str,
    deep: bool,
    operations: &[&OperationDecl],
    streams: &[StreamDecl],
    out: &mut String,
) -> Result<(), String> {
    let streams: BTreeSet<_> = streams.iter().map(|stream| &stream.name).collect();
    if operations.is_empty() {
        out.push_str("#[derive(Default)] pub(super) struct Provider;\n");
    } else {
        out.push_str("pub(super) use super::implementation::Provider;\n");
    }
    out.push_str("pub trait Operations: Send {\n");
    for op in operations {
        let (name, args) = (snake_ident(&op.name), rust_args(&op.name));
        let value = result(host, deep, op)?;
        let (sender, reply) = match streams.contains(&op.name) {
            true => (format!(", sender: Sender<{value}>"), "()"),
            false => (String::new(), &*value),
        };
        writeln!(
            out,
            "fn {name}(&mut self, context: &Context, args: {args}{sender}) -> Result<{reply}, String>;"
        )
        .unwrap();
    }
    out.push_str("}\nimpl Service for Provider {\nfn invoke(&mut self, context:&Context, method:&str, fields:&Fields) -> Result<Json,String> {\nmatch method {\n");
    for op in operations {
        arguments(host, out, op)?;
        let sender = match streams.contains(&op.name) {
            true => ",context.sender()?",
            false => "",
        };
        writeln!(out,"}}; args.validate()?; let result = Operations::{}(self,context,args{sender})?; Ok(Json::from(result)) }}",snake_ident(&op.name)).unwrap();
    }
    out.push_str("_=>Err(\"unknown module method\".into()),\n}\n}\n}\n");
    Ok(())
}

/// The Rust type that an operation answers with.
pub(super) fn result(host: &str, deep: bool, op: &OperationDecl) -> Result<String, String> {
    let supported =
        matches!(op.result, TypeRef::Unit | TypeRef::Named { .. }) || carries(&op.result, deep);
    if !supported {
        let allowed = if deep {
            "a scalar or a record, also optional or in a list"
        } else {
            "a scalar or a record of required scalar fields"
        };
        return Err(format!(
            "unsupported {host} operation {}. Return {allowed}",
            op.name
        ));
    }
    if !op.grants.is_empty() {
        return Err(format!(
            "unsupported {host} operation {}. Require its grants for the whole module",
            op.name
        ));
    }
    Ok(rust_type(&op.result, false))
}

/// Turn each named result into the record that the session checks.
pub(super) fn results(
    host: &str,
    deep: bool,
    schema: &ModuleSchema,
    out: &mut String,
) -> Result<(), String> {
    let mut emitted = BTreeSet::new();
    let mut types: Vec<_> = schema
        .operations
        .iter()
        .map(|op| (&op.result, op))
        .collect();
    let mut next = 0;
    while let Some(&(ty, op)) = types.get(next) {
        next += 1;
        let TypeRef::Named { name } = innermost(ty, deep) else {
            continue;
        };
        if !emitted.insert(name) {
            continue;
        }
        let shape = schema
            .shapes
            .iter()
            .find(|s| s.name == *name)
            .ok_or_else(|| format!("unsupported {host} result {name}"))?;
        let ty = rust(name);
        // A nested record can have the name of a trait. The 2015 edition needs std here.
        writeln!(
            out,
            "impl ::std::convert::From<{ty}> for Json {{ fn from(reply: {ty}) -> Self {{"
        )
        .unwrap();
        out.push_str("Json::Object(::std::iter::FromIterator::from_iter([\n");
        for f in &shape.fields {
            if (f.optional && !deep) || !carries(&f.ty, deep) {
                let allowed = if deep {
                    "bool, number, string, Id<T> or record fields, also optional or in lists"
                } else {
                    "required bool, number, string or Id<T> fields"
                };
                return Err(format!(
                    "unsupported {host} result field {name}.{} for {}. Use {allowed}",
                    f.name, op.name
                ));
            }
            types.push((&f.ty, op));
            writeln!(
                out,
                "({:?}.into(), Json::from(reply.{})),",
                f.name,
                snake_ident(&f.name)
            )
            .unwrap();
        }
        out.push_str("]))\n} }\n");
    }
    Ok(())
}

/// Begin the arm that reads one operation's arguments.
pub(super) fn arguments(host: &str, out: &mut String, op: &OperationDecl) -> Result<(), String> {
    writeln!(
        out,
        "{:?} => {{ let args = {} {{",
        op.name,
        rust_args(&op.name)
    )
    .unwrap();
    fields(host, out, &op.name, &op.args)
}

pub(super) fn fields(
    host: &str,
    out: &mut String,
    operation: &str,
    args: &[FieldDecl],
) -> Result<(), String> {
    for field in args {
        let read = match field.ty {
            TypeRef::Bool => "as_bool()",
            TypeRef::Float { .. } => "as_f64()",
            TypeRef::Id { .. } | TypeRef::String { .. } => "as_str().map(str::to_owned)",
            _ => {
                return Err(format!(
                    "unsupported {host} argument {}.{}. Use bool, number, string or Id<T>",
                    operation, field.name
                ))
            }
        };
        if field.optional {
            return Err(format!(
                "optional {host} argument {}.{} is unsupported. Make it required",
                operation, field.name
            ));
        }
        writeln!(
            out,
            "{}: fields.get({:?}).and_then(|v|v.{}).ok_or(\"invalid module field\")?,",
            snake_ident(&field.name),
            field.name,
            read
        )
        .unwrap();
    }

    Ok(())
}
