//! The Rust interface of a provider that a session's worker runs, for every host that links one.
use super::*;

/// Emit `Operations` for the provider to implement, and the adapter that calls it.
pub(super) fn operations(
    host: &str,
    operations: &[&OperationDecl],
    out: &mut String,
) -> Result<(), String> {
    if operations.is_empty() {
        out.push_str("#[derive(Default)] pub(super) struct Provider;\n");
    } else {
        out.push_str("pub(super) use super::implementation::Provider;\n");
    }
    out.push_str("pub trait Operations: Send {\n");
    for op in operations {
        writeln!(
            out,
            "fn {}(&mut self, context: &Context, args: {}) -> Result<{}, String>;",
            snake_ident(&op.name),
            rust_args(&op.name),
            result(host, op)?
        )
        .unwrap();
    }
    out.push_str("}\nimpl Service for Provider {\nfn invoke(&mut self, context:&Context, method:&str, fields:&Fields) -> Result<Json,String> {\nmatch method {\n");
    for op in operations {
        arguments(host, out, op)?;
        writeln!(out,"}}; args.validate()?; let result = Operations::{}(self,context,args)?; Ok(Json::from(result)) }}",snake_ident(&op.name)).unwrap();
    }
    out.push_str("_=>Err(\"unknown module method\".into()),\n}\n}\n}\n");
    Ok(())
}

/// The Rust type that an operation answers with.
pub(super) fn result(host: &str, op: &OperationDecl) -> Result<String, String> {
    let supported = matches!(
        op.result,
        TypeRef::Bool
            | TypeRef::Id { .. }
            | TypeRef::String { .. }
            | TypeRef::Float { .. }
            | TypeRef::Unit
            | TypeRef::Named { .. }
    );
    if !supported {
        return Err(format!(
            "unsupported {host} operation {}. Return a scalar or a record of required scalar fields",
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
pub(super) fn results(host: &str, schema: &ModuleSchema, out: &mut String) -> Result<(), String> {
    let mut emitted = BTreeSet::new();
    for op in &schema.operations {
        let TypeRef::Named { name } = &op.result else {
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
        writeln!(
            out,
            "impl From<{ty}> for Json {{ fn from(reply: {ty}) -> Self {{"
        )
        .unwrap();
        out.push_str("let mut record = Json::Object(Default::default());\n");
        for f in &shape.fields {
            if f.optional
                || !matches!(
                    f.ty,
                    TypeRef::Bool
                        | TypeRef::Id { .. }
                        | TypeRef::String { .. }
                        | TypeRef::Float { .. }
                )
            {
                return Err(format!(
                    "unsupported {host} result field {name}.{} for {}. Use required bool, number, string or Id<T> fields",
                    f.name, op.name
                ));
            }
            writeln!(
                out,
                "record[{:?}] = Json::from(reply.{});",
                f.name,
                snake_ident(&f.name)
            )
            .unwrap();
        }
        out.push_str("record\n} }\n");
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
