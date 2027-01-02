use super::*;

pub(super) fn stmts(
    body: &mut [Stmt],
    modules: &HashMap<String, ModuleDecl>,
    shapes: &HashMap<String, TypeExpr>,
    surfaces: &Known<'_>,
    errors: &mut Vec<CompileError>,
) {
    for stmt in body {
        match stmt {
            Stmt::Send {
                target,
                source,
                args,
                span,
                ..
            } => {
                let Some(m) = modules.get(source.as_str()) else {
                    continue;
                };
                if matches!(m.kind, ModuleKind::Event | ModuleKind::Surface) {
                    errors.push(event_kind(m, *span));
                    continue;
                }
                if m.data_only {
                    errors.push(error(
                        "contract-module-bytes",
                        format!(
                            "Use `{}` only in `fetch=`. Contract cannot store its bytes.",
                            m.declared
                        ),
                        *span,
                    ));
                    continue;
                }
                let recording = m.package == local::media::PACKAGE_ID
                    && matches!(
                        m.declared.as_str(),
                        local::media::START | local::media::START_VIDEO
                    );
                let image = m.package == local::clipboard::PACKAGE_ID
                    && m.declared == local::clipboard::WRITE_IMAGE;
                if m.kind == ModuleKind::Send && m.answers.is_none() && !recording && !image {
                    errors.push(error(
                        "contract-module-answers",
                        format!(
                            "`{}` answers nothing: call it as a statement, `{}(…)`",
                            m.declared,
                            surfaces.repair_name(*span, m)
                        ),
                        *span,
                    ));
                    continue;
                }
                if m.kind == ModuleKind::Source {
                    errors.push(error(
                        "contract-module-kind",
                        format!(
                            "`{}` is a source of `{}`: a resource reads it, `resource r = {}(…) as shape …`",
                            m.declared, m.package, surfaces.repair_name(*span, m)
                        ),
                        *span,
                    ));
                    continue;
                }
                if let Some(shape) = shapes.get(target.as_str()) {
                    check_answers(m, args, Some(shape), target, *span, errors);
                }
                match call(m, std::mem::take(args), *span, surfaces) {
                    Ok(rewritten) => *args = rewritten,
                    Err(e) => errors.extend(e),
                }
            }
            Stmt::Command { name, args, span } => {
                let Some(m) = modules.get(name.as_str()) else {
                    continue;
                };
                let refusal = match (m.kind, &m.answers) {
                    (ModuleKind::Send, None) => None,
                    (ModuleKind::Send, Some(_)) => Some(format!(
                        "`{}` answers: a mutation sends it, `send m = {}(…)`",
                        m.declared, surfaces.repair_name(*span, m)
                    )),
                    (ModuleKind::Source, _) => Some(format!(
                        "`{}` is a source of `{}`: a resource reads it, `resource r = {}(…) as shape …`",
                        m.declared, m.package, surfaces.repair_name(*span, m)
                    )),
                    (ModuleKind::Event | ModuleKind::Surface, _) => {
                        errors.push(event_kind(m, *span));
                        continue;
                    }
                };
                if let Some(message) = refusal {
                    errors.push(error("contract-module-kind", message, *span));
                    continue;
                }
                match call(m, std::mem::take(args), *span, surfaces) {
                    Ok(rewritten) => *args = rewritten,
                    Err(e) => errors.extend(e),
                }
            }
            Stmt::If {
                then, otherwise, ..
            } => {
                stmts(then, modules, shapes, surfaces, errors);
                stmts(otherwise, modules, shapes, surfaces, errors);
            }
            Stmt::Match { some, none, .. } => {
                stmts(&mut some.1, modules, shapes, surfaces, errors);
                stmts(none, modules, shapes, surfaces, errors);
            }
            Stmt::MatchArms { arms, .. } => {
                for arm in arms {
                    stmts(&mut arm.body, modules, shapes, surfaces, errors);
                }
            }
            Stmt::Call { body, .. } => stmts(body, modules, shapes, surfaces, errors),
            Stmt::Let { .. }
            | Stmt::Assign { .. }
            | Stmt::Refresh { .. }
            | Stmt::More { .. }
            | Stmt::Retry { .. } => {}
        }
    }
}
