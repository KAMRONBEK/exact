//! Operations a script can call. Compiled streams supplied by the test
//! have source rows and no native module row.
use super::*;

impl Host {
    pub(super) fn build_allowed<'a>(
        plan: &Plan,
        streams: bool,
        compiled: impl Iterator<Item = &'a str>,
    ) -> Result<LocalAllowedMap, String> {
        let mut allowed = BTreeMap::new();
        let mut shapes = PlanShapes::new(plan);
        let mut add = |package: &str,
                       import: &str,
                       operation: &str,
                       src: &exact_plan::SourcesRow,
                       stream: bool| {
            let params = src.params;
            let options = match params.len {
                0 => None,
                1 => Some(shapes.shape(plan.source_params[params.start as usize].ty)?),
                _ => {
                    return Err(format!(
                        "{package}.{operation} must take one options object"
                    ))
                }
            };
            let mut name = format!("{import}#{operation}");
            let mut reply = shapes.shape(src.ty)?;
            if stream {
                name.insert_str(0, STREAM);
                reply = Shape::List(reply.into());
            }
            allowed.insert(name, (package.to_owned(), options, reply));
            Ok::<_, String>(())
        };
        for row in &plan.modules {
            let package = plan.str(row.package);
            let operation = plan.str(row.declared);
            // A native plan prefixes the provider it links for a standard package.
            // TypeScript imports that package by its public name on every target.
            let import = package
                .strip_prefix("local/")
                .filter(|name| name.starts_with('@'))
                .unwrap_or(package);
            let standard =
                import.starts_with("@exact/") && plan.str(row.request).starts_with("schema:");
            let stream =
                cfg!(exact_script_streams) && streams && row.live && import.starts_with("local/");
            if !(standard || import.starts_with("local/"))
                || !(row.send || stream)
                || operation.contains('.')
            {
                continue;
            }
            let src = plan.source(row.source);
            add(package, import, operation, src, stream)?;
        }
        for name in compiled {
            let Some((package, operation)) = name.split_once('.') else {
                continue;
            };
            let Some(src) = plan.sources.iter().find(|s| plan.str(s.name) == name) else {
                continue;
            };
            if package.starts_with("local/") {
                add(package, package, operation, src, true)?;
            }
        }
        Ok(allowed)
    }
}
