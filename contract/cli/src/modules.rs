//! Module calls take named options and platform words (LLP 1133.002 D13).
//! Lower each call to one record. An omitted option or platform becomes
//! `none`, distinct from an explicit value. Bind events on the root
//! (module_events.rs) and send effects as statements (LLP 1133.004 D5).

mod illustrations;

use crate::CompileError;
use contract_syntax::scope::{Kind, Scope};
use contract_syntax::{Expr, Field, File, ModuleDecl, ModuleKind, ShapeDecl, Span, Stmt, TypeExpr};
use exact_module_schema::local;
use std::collections::{BTreeMap, HashMap, HashSet};

/// What a call's literals are checked against: the canvases' surface names
/// the file places, and its shapes, by name.
struct Known<'a> {
    scopes: &'a [Scope],
    surfaces: Vec<String>,
    shapes: HashMap<String, ShapeDecl>,
    field_defaults: contract_syntax::FieldDefaults,
    /// Calls that type-check all options but send only text to the host.
    text_only: HashSet<String>,
    plain_reminders: HashSet<String>,
}

impl Known<'_> {
    /// A repair needs a call the author can write in this file. If several
    /// aliases name one declaration, pick a stable spelling from the scope.
    fn repair_name<'a>(&'a self, span: Span, module: &'a ModuleDecl) -> &'a str {
        self.scopes
            .get(span.source_id as usize)
            .into_iter()
            .flat_map(|s| &s.names)
            .filter_map(|((kind, name), target)| {
                (*kind == Kind::Call && *target == module.name).then_some(name.as_str())
            })
            .min()
            .unwrap_or(&module.declared)
    }
}

/// Rewrite every call of a module name in `file`, and declare the records
/// the calls build. Authored tests have no native clipboard target.
pub(crate) fn desugar(
    file: &mut File,
    scopes: &[Scope],
    clipboard_target: Option<&str>,
) -> Result<(), Vec<CompileError>> {
    if file.modules.is_empty() {
        return Ok(());
    }
    let mut modules: HashMap<String, ModuleDecl> = file
        .modules
        .iter()
        .map(|m| (m.name.clone(), m.clone()))
        .collect();
    let mut errors = Vec::new();
    crate::shader::name_surfaces(file, &mut errors);
    declare(file, &modules, &mut errors);
    let plain_reminders = crate::reminders::plain_providers(file);
    let mut text_only = HashSet::new();
    for m in &mut file.modules {
        let writes = (m.package.as_str(), m.declared.as_str())
            == (local::clipboard::PACKAGE_ID, local::clipboard::WRITE_TEXT);
        if writes {
            let passed = local::CLIPBOARD_OPTIONS
                .into_iter()
                .any(|option| local::passes(&m.substitute, option));
            let provider = match clipboard_target {
                Some("android") => local::passes(&m.substitute, local::clipboard::SENSITIVE),
                Some("ios" | "macos") => passed,
                _ => false,
            };
            if !provider {
                // Keep the host command's one-field record. When the author supplied an option,
                // type-check the full input before projecting its text, even on hosts that ignore it.
                if passed {
                    file.shapes.push(ShapeDecl {
                        name: clipboard_input(m),
                        fields: m.options.clone(),
                        span: m.span,
                    });
                    text_only.insert(m.name.clone());
                }
                m.options
                    .retain(|f| !local::CLIPBOARD_OPTIONS.contains(&f.name.as_str()));
                m.substitute = local::without_options(&m.substitute, &local::CLIPBOARD_OPTIONS);
                if !passed {
                    modules.insert(m.name.clone(), m.clone());
                }
            }
        }
        file.shapes.extend(records(m));
    }
    let surfaces = Known {
        scopes,
        surfaces: surfaces(file),
        shapes: file
            .shapes
            .iter()
            .map(|s| (s.name.clone(), s.clone()))
            .collect(),
        field_defaults: file
            .names
            .vnext()
            .map(|vn| vn.field_defaults.clone())
            .unwrap_or_default(),
        text_only,
        plain_reminders,
    };
    crate::shape_schema::tool_inputs(file, &surfaces.shapes, &surfaces.field_defaults);
    illustrations::bind(file, &modules, &surfaces, &mut errors);
    for c in &mut file.components {
        for r in &mut c.resources {
            if let Some(p) = &r.placeholder {
                if modules.contains_key(&p.source) {
                    errors.push(error(
                        "contract-module-placeholder",
                        format!(
                            "`{}` is answered on the device, never at build: write `else empty()`",
                            p.source
                        ),
                        p.span,
                    ));
                }
            }
            let Some(m) = modules.get(&r.source) else {
                continue;
            };
            if matches!(m.kind, ModuleKind::Event | ModuleKind::Surface) {
                errors.push(event_kind(m, r.span));
                continue;
            }
            if m.kind == ModuleKind::Send {
                errors.push(error(
                    "contract-module-kind",
                    format!(
                        "`{}` is a send of `{}`: a mutation sends it, `send m = {}(…)`",
                        m.declared,
                        m.package,
                        surfaces.repair_name(r.span, m)
                    ),
                    r.span,
                ));
                continue;
            }
            // Every schema stream: a native target renames its package to `local/…` after this pass.
            if m.live && m.request.starts_with("schema:") && (r.pages.is_some() || r.each.is_some())
            {
                errors.push(error(
                    "contract-module-kind",
                    format!(
                        "`{}` is a stream. Use a `read` for `pages` or `for`, or subscribe once without either clause.",
                        surfaces.repair_name(r.span, m)
                    ),
                    r.span,
                ));
                continue;
            }
            check_answers(m, &r.args, Some(&r.shape), &r.name, r.span, &mut errors);
            if r.identity.is_some() {
                errors.push(error(
                    "contract-module-with",
                    format!("`{}` takes no `with` context", m.declared),
                    r.span,
                ));
            }
            match call(m, std::mem::take(&mut r.args), r.span, &surfaces) {
                Ok(args) => r.args = args,
                Err(e) => errors.extend(e),
            }
        }
        let shapes: HashMap<String, TypeExpr> = c
            .mutations
            .iter()
            .map(|m| (m.name.clone(), m.shape.clone()))
            .collect();
        for a in &mut c.actions {
            stmts(&mut a.body, &modules, &shapes, &surfaces, &mut errors);
        }
    }
    crate::module_events::bind(file, scopes, &mut errors);
    agent_states(file, &mut errors);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn stmts(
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

/// The records a call of `m` builds: its options, with a field per
/// platform that has words for it, and each platform's words.
pub(crate) fn records(m: &ModuleDecl) -> Vec<ShapeDecl> {
    if takes_nothing(m) || m.kind == ModuleKind::Event {
        return Vec::new();
    }
    let mut fields = m.options.clone();
    let mut out = Vec::new();
    for w in &m.words {
        let shape = words_record(m, &w.platform);
        fields.push(Field {
            name: w.platform.clone(),
            ty: TypeExpr::Option(Box::new(TypeExpr::Named(shape.clone(), m.span)), m.span),
            span: m.span,
        });
        out.push(ShapeDecl {
            name: shape,
            fields: w
                .words
                .iter()
                .map(|f| Field {
                    ty: TypeExpr::Option(Box::new(f.ty.clone()), f.span),
                    ..f.clone()
                })
                .collect(),
            span: m.span,
        });
    }
    out.push(ShapeDecl {
        name: options_record(m),
        fields,
        span: m.span,
    });
    out
}

fn takes_nothing(m: &ModuleDecl) -> bool {
    m.options.is_empty() && m.words.is_empty()
}

fn clipboard_input(m: &ModuleDecl) -> String {
    format!("{}__input", m.name)
}

fn options_record(m: &ModuleDecl) -> String {
    format!("{}__options", m.name)
}

fn words_record(m: &ModuleDecl, platform: &str) -> String {
    format!("{}__{platform}", m.name)
}

/// `args`, a call's keyword arguments, as the one record the source takes.
/// `surfaces` are the canvases' surface names the file places.
fn call(
    m: &ModuleDecl,
    args: Vec<Expr>,
    span: Span,
    known: &Known<'_>,
) -> Result<Vec<Expr>, Vec<CompileError>> {
    let surfaces = &known.surfaces;
    let mut errors = Vec::new();
    let mut options: Vec<(String, Expr)> = Vec::new();
    let mut words: Vec<(String, Vec<(String, Expr)>)> = Vec::new();
    for arg in args {
        let Expr::NamedArg(name, value, at) = arg else {
            errors.push(error(
                "contract-module-positional",
                format!(
                    "`{}` takes keyword arguments only, `name=value`; its options are {}",
                    m.declared,
                    list(m.options.iter().map(|f| f.name.as_str()))
                ),
                arg.span(),
            ));
            continue;
        };
        let parts: Vec<&str> = name.split('.').collect();
        match parts.as_slice() {
            [option] => {
                if !m.options.iter().any(|f| f.name == *option) {
                    let platform = m.words.iter().any(|w| w.platform == *option);
                    errors.push(error(
                        "contract-module-argument",
                        if platform {
                            format!(
                                "a platform's words are written one by one, `{option}.word=value`"
                            )
                        } else {
                            format!(
                                "`{}` has no option `{option}`; its options are {}",
                                m.declared,
                                list(m.options.iter().map(|f| f.name.as_str()))
                            )
                        },
                        at,
                    ));
                } else if options.iter().any(|(n, _)| n == option) {
                    errors.push(twice(&name, at));
                } else if let Some(e) = m
                    .options
                    .iter()
                    .find(|f| f.name == *option)
                    .and_then(|f| member(&name, &f.ty, &value))
                    .or_else(|| bounded(m, option, &value, surfaces))
                    .or_else(|| literal(m, option, &value))
                    .or_else(|| handler(m, option, &value))
                {
                    errors.push(e);
                } else {
                    options.push((option.to_string(), *value));
                }
            }
            [platform, word] => {
                let Some(w) = m.words.iter().find(|w| w.platform == *platform) else {
                    errors.push(error(
                        "contract-module-argument",
                        format!(
                            "no implementation of `{}` declares words for `{}` on `{platform}`; the platforms with words are {}",
                            m.package,
                            m.declared,
                            list(m.words.iter().map(|w| w.platform.as_str()))
                        ),
                        at,
                    ));
                    continue;
                };
                if !w.words.iter().any(|f| f.name == *word) {
                    errors.push(error(
                        "contract-module-argument",
                        format!(
                            "`{}` declares no word `{word}` for `{}`; its words are {}",
                            w.package,
                            m.declared,
                            list(w.words.iter().map(|f| f.name.as_str()))
                        ),
                        at,
                    ));
                    continue;
                }
                let at_platform = match words.iter_mut().find(|(p, _)| p == platform) {
                    Some((_, given)) => given,
                    None => {
                        words.push((platform.to_string(), Vec::new()));
                        &mut words.last_mut().expect("just pushed").1
                    }
                };
                let declared = w.words.iter().find(|f| f.name == *word).map(|f| &f.ty);
                if at_platform.iter().any(|(n, _)| n == word) {
                    errors.push(twice(&name, at));
                } else if let Some(e) = declared.and_then(|ty| member(&name, ty, &value)) {
                    errors.push(e);
                } else {
                    at_platform.push((word.to_string(), *value));
                }
            }
            _ => errors.push(error(
                "contract-module-argument",
                format!("`{name}` is one option or one platform's word, `platform.word`"),
                at,
            )),
        }
    }
    for f in &m.options {
        let optional = matches!(f.ty, TypeExpr::Option(..));
        if !optional && !options.iter().any(|(n, _)| *n == f.name) {
            errors.push(error(
                "contract-module-argument",
                format!("`{}` needs `{}=…`", m.declared, f.name),
                span,
            ));
        }
    }
    // A shape named by its literal goes as its schema (LLP 1133.016 D15 item 4).
    let sub: serde_json::Value = serde_json::from_str(&m.substitute).unwrap_or_default();
    let paths: Vec<String> = (sub["shapeNames"].as_array().into_iter().flatten())
        .filter_map(|p| p.as_str().map(str::to_owned))
        .collect();
    crate::shape_schema::rewrite(
        &m.declared,
        &paths,
        &mut options,
        &known.shapes,
        &known.field_defaults,
        &mut errors,
    );
    if !errors.is_empty() {
        return Err(errors);
    }
    if takes_nothing(m) {
        return Ok(Vec::new());
    }
    let take = |given: &mut Vec<(String, Expr)>, f: &Field, optional: bool| {
        let mut value = given
            .iter()
            .position(|(n, _)| *n == f.name)
            .map(|i| given.remove(i).1)
            .unwrap_or(Expr::None(span));
        if optional && !matches!(value, Expr::None(_)) {
            let at = value.span();
            value = Expr::Call(contract_types::BUILTIN_SOME.into(), vec![value].into(), at);
        }
        Expr::NamedArg(f.name.clone(), Box::new(value), span)
    };
    let mut fields: Vec<Expr> = m
        .options
        .iter()
        .filter(|f| f.name != local::REMINDER_ACTIONS || !known.plain_reminders.contains(&m.name))
        .map(|f| take(&mut options, f, matches!(f.ty, TypeExpr::Option(..))))
        .collect();
    for w in &m.words {
        let value = if let Some((_, given)) = words.iter_mut().find(|(p, _)| *p == w.platform) {
            let fields = w.words.iter().map(|f| take(given, f, true)).collect();
            let record = Expr::Call(words_record(m, &w.platform), fields, span);
            Expr::Some(Box::new(record), span)
        } else {
            Expr::None(span)
        };
        fields.push(Expr::NamedArg(w.platform.clone(), Box::new(value), span));
    }
    if known.text_only.contains(&m.name) {
        let input = Expr::Call(clipboard_input(m), fields.into(), span);
        let text = Expr::Member(Box::new(input), "text".into(), span);
        fields = vec![Expr::NamedArg("text".into(), Box::new(text), span)];
    }
    Ok(vec![Expr::Call(options_record(m), fields.into(), span)])
}

/// A literal outside what the declaration admits for `option` (LLP 1133.013
/// D12 items 2 and 3): a number past its `min` or `max` (a poll faster than
/// its floor, a batch past its bound), or a surface no canvas of the file
/// places. A computed one is the runtime's to clamp or refuse.
fn bounded(
    m: &ModuleDecl,
    option: &str,
    value: &Expr,
    surfaces: &[String],
) -> Option<CompileError> {
    let sub: serde_json::Value = serde_json::from_str(&m.substitute).unwrap_or_default();
    if m.request.starts_with("schema:") {
        if let Some((at, rule)) = schema_bound(
            value,
            &sub["schemaWire"][option]["wire"],
            &sub["schemaShapes"],
        ) {
            return Some(error(
                "contract-module-bound",
                format!(
                    "`{}`'s `{option}` requires {rule}; change the literal to meet it",
                    m.declared
                ),
                at,
            ));
        }
    }
    match value {
        Expr::Number(n, at) => {
            let b = &sub["bounds"][option];
            let (min, max) = (b["min"].as_f64(), b["max"].as_f64());
            let out = min.is_some_and(|min| *n < min) || max.is_some_and(|max| *n > max);
            out.then(|| {
                let range = match (min, max) {
                    (Some(min), Some(max)) => format!("from {min} to {max}"),
                    (Some(min), None) => format!("at least {min}"),
                    (None, Some(max)) => format!("at most {max}"),
                    (None, None) => String::new(),
                };
                error(
                    "contract-module-bound",
                    format!("`{}`'s `{option}` is {range}, given {n}", m.declared),
                    *at,
                )
            })
        }
        Expr::Str(text, at)
            if (sub["colorOptions"].as_array().into_iter().flatten()).any(|o| o == option) =>
        {
            exact_kernel_style::Color::parse(text).is_none().then(|| {
                error(
                    "contract-module-color",
                    format!(
                        "`{}`'s `{option}` is a CSS colour, given {text:?}",
                        m.declared
                    ),
                    *at,
                )
            })
        }
        Expr::Str(name, at) => {
            let surface =
                (sub["surfaceOptions"].as_array().into_iter().flatten()).any(|o| o == option);
            (surface && !surfaces.contains(name)).then(|| {
                error(
                    "contract-module-surface",
                    format!(
                        "`{}`'s `{option}` names a canvas's surface; no canvas here places `{name}`, and the file's are {}",
                        m.declared,
                        list(surfaces.iter().map(String::as_str))
                    ),
                    *at,
                )
            })
        }
        _ => None,
    }
}

fn schema_bound(
    value: &Expr,
    wire: &serde_json::Value,
    shapes: &serde_json::Value,
) -> Option<(Span, String)> {
    let kind = wire["kind"].as_str()?;
    let value = match value {
        Expr::Some(inner, _) => inner,
        other => other,
    };
    if kind == "option" {
        return schema_bound(value, &wire["inner"], shapes);
    }
    let rule = match value {
        Expr::Unary(contract_syntax::UnOp::Neg, inner, at) => match inner.as_ref() {
            Expr::Number(n, _) => return schema_bound(&Expr::Number(-n, *at), wire, shapes),
            _ => return None,
        },
        Expr::Number(n, _) => {
            use std::cmp::Ordering::{Greater, Less};
            if kind == "int"
                && (n.fract() != 0.0 || *n < i64::MIN as f64 || *n >= -(i64::MIN as f64))
            {
                return Some((value.span(), "a signed integer".into()));
            }
            let compare = |limit: &serde_json::Value| {
                if kind == "int" {
                    (*n as i64).partial_cmp(&limit.as_i64()?)
                } else {
                    n.partial_cmp(&limit.as_f64()?)
                }
            };
            [("min", Less, "at least"), ("max", Greater, "at most")]
                .into_iter()
                .find_map(|(key, order, words)| {
                    (compare(&wire[key]) == Some(order))
                        .then(|| format!("a number {words} {}", wire[key]))
                })?
        }
        Expr::Str(text, _) => schema_text_bound(text.len(), wire)?,
        Expr::Template(parts, _) => match parts.as_slice() {
            [contract_syntax::TemplatePart::Text(text)] => schema_text_bound(text.len(), wire)?,
            _ => return None,
        },
        Expr::List(items, _) if kind == "list" => {
            if let Some(max) = wire["max_len"]
                .as_u64()
                .filter(|max| items.len() as u64 > *max)
            {
                return Some((value.span(), format!("at most {max} items")));
            }
            return items
                .iter()
                .find_map(|item| schema_bound(item, &wire["item"], shapes));
        }
        Expr::Call(_, args, _) if kind == "named" => {
            let fields = &shapes[wire["name"].as_str()?];
            return args.iter().find_map(|arg| match arg {
                Expr::NamedArg(name, value, _) => {
                    schema_bound(value, &fields[name]["wire"], shapes)
                }
                _ => None,
            });
        }
        _ => return None,
    };
    Some((value.span(), rule))
}

fn schema_text_bound(bytes: usize, wire: &serde_json::Value) -> Option<String> {
    let max = wire["max_bytes"].as_u64()?;
    (bytes as u64 > max).then(|| format!("at most {max} UTF-8 bytes"))
}

/// A computed value where the declaration requires a literal (LLP 1133.026
/// D19 item 4): the Android manifest and the Play Console name each
/// permission a `read` list can ask, so the list is written out. An option
/// that `declares` is a list of records written out (LLP 1133.004 stage 2):
/// the platform registers them at launch, before any post.
fn literal(m: &ModuleDecl, option: &str, value: &Expr) -> Option<CompileError> {
    let sub: serde_json::Value = serde_json::from_str(&m.substitute).unwrap_or_default();
    let required = (sub["literal"].as_array().into_iter().flatten()).any(|o| o == option);
    let declares = sub["declares"][option].is_string();
    if !required || written_out(value).is_some() {
        return None;
    }
    let why = if declares {
        format!(
            "`{}`'s `{option}` is written out, a list of records of literals: the app's declarations are read from it at build",
            m.declared
        )
    } else {
        format!(
            "`{}`'s `{option}` is written out, a list of literals: the permissions it asks are derived from it at bake",
            m.declared
        )
    };
    Some(error("contract-module-literal", why, value.span()))
}

/// iOS finds only the service types that the installed app lists (LLP 1133.036). So a search writes
/// its type as text, and the app grants it. The calls of `file` hold their options as one record.
pub(crate) fn service_types(
    file: &File,
    manifest: Option<&serde_json::Value>,
) -> Result<(), Vec<CompileError>> {
    use exact_module_schema::local::{self, local_network};
    let searches = |source: &str| {
        file.modules.iter().any(|m| {
            m.name == source
                && m.package == local_network::PACKAGE_ID
                && m.declared == local_network::NEARBY
        })
    };
    let mut errors = Vec::new();
    for resource in file.components.iter().flat_map(|c| &c.resources) {
        let Some(Expr::Call(_, options, _)) = resource.args.first() else {
            continue;
        };
        if !searches(&resource.source) {
            continue;
        }
        for option in options {
            let Expr::NamedArg(_, value, _) = option else {
                continue;
            };
            match &**value {
                Expr::Str(ty, at) if exact_grants::is_service_type(ty) => {
                    if manifest.is_some_and(|m| !local::service_types(m).any(|t| t == ty)) {
                        errors.push(error(
                            "manifest-grant-missing",
                            format!("Add `{} {ty}` to `grants` in app.json.", local_network::GRANT),
                            *at,
                        ));
                    }
                }
                other => errors.push(error(
                    "contract-module-literal",
                    "Write the service type as text, as in `type=\"_example._tcp\"`. The protocol is `_tcp` or `_udp`.".into(),
                    other.span(),
                )),
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

pub(crate) struct HostOption {
    pub package: &'static str,
    pub operation: &'static str,
    pub field: &'static str,
    pub refusal: fn(&str, bool) -> Option<String>,
}

pub(crate) const HOST_OPTIONS: &[HostOption] = &[
    HostOption {
        package: local::passkeys::PACKAGE_ID,
        operation: local::passkeys::SIGNAL,
        field: "displayName",
        refusal: local::passkeys::name_refusal,
    },
    HostOption {
        package: "local/speech-synthesis",
        operation: "speak",
        field: "audioSession",
        refusal: |host, present| {
            (present && host != "ios").then(|| {
                format!(
                    "On `{host}`, `speak` uses the default audio session. Omit `audioSession` in Contract or TypeScript."
                )
            })
        },
    },
];

/// Check each surviving call before lowering fills absent options with `none`.
pub(crate) fn host_options(file: &File, host: &str) -> Result<(), Vec<CompileError>> {
    let options: Vec<_> = file
        .modules
        .iter()
        .filter_map(|m| {
            let rule = HOST_OPTIONS
                .iter()
                .find(|r| r.package == m.package && r.operation == m.declared)?;
            Some((m.name.as_str(), rule))
        })
        .collect();
    if options.is_empty() {
        return Ok(());
    }
    let mut errors = Vec::new();
    calls(file, &mut |name, args, span| {
        let Some((_, rule)) = options.iter().find(|(n, _)| *n == name) else {
            return;
        };
        let option = args.iter().find_map(|arg| match arg {
            Expr::NamedArg(key, value, at) if key == rule.field => Some((&**value, *at)),
            _ => None,
        });
        let present = !matches!(option, None | Some((Expr::None(_), _)));
        if let Some(message) = (rule.refusal)(host, present) {
            errors.push(error(
                "contract-module-target-unsupported",
                message,
                option.map_or(span, |(_, at)| at),
            ));
        }
    });
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// A module call carries its options in one record.
fn string_option<'a>(args: &'a [Expr], field: &str) -> Option<(&'a str, Span)> {
    let Expr::Call(_, options, _) = args.first()? else {
        return None;
    };
    options.iter().find_map(|option| match option {
        Expr::NamedArg(name, value, _) if name == field => match &**value {
            Expr::Str(text, at) => Some((text.as_str(), *at)),
            _ => None,
        },
        _ => None,
    })
}

/// The app grants each program that a call names as text. The host refuses any other one when the
/// call runs.
pub(crate) fn programs(
    file: &File,
    manifest: Option<&serde_json::Value>,
    target: Option<&str>,
) -> Result<(), Vec<CompileError>> {
    let Some(manifest) = manifest else {
        return Ok(());
    };
    let hosts = crate::preflight::selected_targets(manifest, target);
    let granted: Vec<_> = local::programs(manifest).collect();
    // The check of the package reports a missing grant and hosts that run no program.
    if granted.is_empty()
        || !(hosts.is_empty()
            || hosts
                .iter()
                .any(|host| matches!(*host, "linux" | "macos" | "windows")))
    {
        return Ok(());
    }
    let mut errors = Vec::new();
    let mut check = |name: &str, args: &[Expr]| {
        let starts = |m: &ModuleDecl| m.name == name && m.package == local::PROCESS;
        if !file.modules.iter().any(starts) {
            return;
        }
        let Some((program, at)) =
            string_option(args, local::PROGRAM).filter(|(name, _)| !granted.contains(name))
        else {
            return;
        };
        errors.push(error(
            "manifest-grant-missing",
            format!(
                "Add `{program}` to `{} {}` in grants of app.json.",
                local::PROCESS_RUN,
                granted.join(" ")
            ),
            at,
        ));
    };
    calls(file, &mut |name, args, _| check(name, args));
    for resource in file.components.iter().flat_map(|c| &c.resources) {
        check(&resource.source, &resource.args);
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Only calls that remain in the iOS program need a scheduler. The coordinator checks
/// computed ids when the call runs.
pub(crate) fn background_tasks(
    file: &File,
    manifest: &serde_json::Value,
) -> Result<(), Vec<CompileError>> {
    use local::background::{scheduled, CALLS, PACKAGE_ID, TASK};
    let schedules = |m: &ModuleDecl| {
        CALLS.contains(&m.declared.as_str()) && local::provider_interface(&m.package) == PACKAGE_ID
    };
    if !file.modules.iter().any(schedules) {
        return Ok(());
    }
    let mut errors = Vec::new();
    calls(file, &mut |name, args, span| {
        if !file.modules.iter().any(|m| m.name == name && schedules(m)) {
            return;
        }
        let (id, at) = match string_option(args, TASK) {
            Some((id, at)) if !scheduled(manifest).any(|task| task == id) => (id, at),
            None if scheduled(manifest).next().is_none() => ("refresh", span),
            _ => return,
        };
        errors.push(error(
            "contract-module-argument",
            format!("Declare `{id}` in `background_tasks` of app.json, as in `{{\"id\": \"{id}\", \"kind\": \"refresh\", \"handler\": \"refreshFeeds\"}}`. The handler is an app source that app.ts exports."),
            at,
        ));
    });
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// A value written out as JSON: a literal, `some` of one or `none`, a
/// record of them (`Shape(field=…)`), or a list of these; `None` for one
/// that computes anything.
pub(super) fn written_out(value: &Expr) -> Option<serde_json::Value> {
    use serde_json::Value as J;
    Some(match value {
        Expr::Str(..) | Expr::Template(..) => J::String(crate::reminders::literal(value)?.0.into()),
        Expr::Number(n, _) => serde_json::json!(n),
        Expr::Bool(b, _) => J::Bool(*b),
        Expr::None(_) => J::Null,
        Expr::Some(inner, _) => written_out(inner)?,
        Expr::List(items, _) => J::Array(items.iter().map(written_out).collect::<Option<_>>()?),
        Expr::Call(_, args, _) if !args.is_empty() => {
            let mut fields = serde_json::Map::new();
            for arg in args {
                let Expr::NamedArg(name, v, _) = arg else {
                    return None;
                };
                fields.insert(name.clone(), written_out(v)?);
            }
            J::Object(fields)
        }
        _ => return None,
    })
}

/// Visit the name, arguments and span of each call in the actions of `file`.
pub(crate) fn calls(file: &File, visit: &mut dyn FnMut(&str, &[Expr], Span)) {
    fn walk(body: &[Stmt], visit: &mut dyn FnMut(&str, &[Expr], Span)) {
        for stmt in body {
            match stmt {
                Stmt::Command { name, args, span } => visit(name, args, *span),
                Stmt::Send {
                    source, args, span, ..
                } => visit(source, args, *span),
                Stmt::If {
                    then, otherwise, ..
                } => {
                    walk(then, visit);
                    walk(otherwise, visit);
                }
                Stmt::Match { some, none, .. } => {
                    walk(&some.1, visit);
                    walk(none, visit);
                }
                Stmt::MatchArms { arms, .. } => {
                    for arm in arms {
                        walk(&arm.body, visit);
                    }
                }
                Stmt::Call { body, .. } => walk(body, visit),
                Stmt::Let { .. }
                | Stmt::Assign { .. }
                | Stmt::Refresh { .. }
                | Stmt::More { .. }
                | Stmt::Retry { .. } => {}
            }
        }
    }
    for action in file.components.iter().flat_map(|c| &c.actions) {
        walk(&action.body, visit);
    }
}

/// Keep each declared value once, in source order (LLP 1133.004 stage 2).
/// A platform keeps one definition per name, so refuse records that disagree
/// on the definition for the same `declares` key.
fn declare(file: &mut File, modules: &HashMap<String, ModuleDecl>, errors: &mut Vec<CompileError>) {
    let mut found: BTreeMap<String, Vec<(String, serde_json::Value, Span)>> = BTreeMap::new();
    calls(file, &mut |name, args, _| {
        let Some(m) = modules.get(name) else {
            return;
        };
        let sub: serde_json::Value = serde_json::from_str(&m.substitute).unwrap_or_default();
        let declares = sub["declares"].as_object();
        for arg in args {
            let Expr::NamedArg(option, value, at) = arg else {
                continue;
            };
            if local::records_presence(&m.package, option) {
                if option == local::REMINDER_ACTIONS && crate::reminders::no_buttons(value) {
                    continue;
                }
                if m.package == local::passkeys::PACKAGE_ID
                    && option == local::passkeys::IMMEDIATE
                    && matches!(value.as_ref(), Expr::Bool(false, _) | Expr::None(_))
                {
                    continue;
                }
                let found = found.entry(m.name.clone()).or_default();
                found.push((option.clone(), true.into(), *at));
                if option == local::REMINDER_ACTIONS && crate::reminders::replies(value) {
                    found.push((local::REMINDER_REPLIES.into(), true.into(), *at));
                }
            } else if declares.is_some_and(|d| d.contains_key(option)) {
                if let Some(v) = written_out(value) {
                    found
                        .entry(m.name.clone())
                        .or_default()
                        .push((option.clone(), v, *at));
                }
            }
        }
    });
    for (name, values) in found {
        let m = &modules[&name];
        let sub: serde_json::Value = serde_json::from_str(&m.substitute).unwrap_or_default();
        let mut declared = serde_json::Map::new();
        let mut defined: HashMap<(String, String), serde_json::Value> = HashMap::new();
        for (option, value, at) in values {
            let key = sub["declares"][&option].as_str().unwrap_or_default();
            if m.package == "@exact/notifications" && option == "actions" {
                let actions = value.as_array().map(Vec::as_slice).unwrap_or_default();
                // UNNotificationCategory supports four actions; banners show the first two.
                // https://developer.apple.com/documentation/usernotifications/unnotificationcategory/actions
                if actions.len() > 4 {
                    errors.push(error(
                        "contract-module-declared",
                        "a notification declares at most four actions".into(),
                        at,
                    ));
                }
                let mut names = std::collections::HashSet::new();
                for action in actions {
                    if let Some(name) = action["action"].as_str() {
                        if name.is_empty() || name.contains([',', '=']) || !names.insert(name) {
                            errors.push(error("contract-module-declared", "notification action names must be nonempty, contain neither `,` nor `=`, and be unique within their list".into(), at));
                        }
                    }
                }
            }
            for record in value.as_array().into_iter().flatten() {
                let Some(id) = record[key].as_str() else {
                    continue;
                };
                match defined.get(&(option.clone(), id.to_owned())) {
                    Some(before) if before != record => errors.push(error(
                        "contract-module-declared",
                        format!(
                            "`{}`'s `{option}` declares `{id}` twice, differently: an {key} means one thing in the app, so write it the same way each time: first {before}, here {record}",
                            m.declared
                        ),
                        at,
                    )),
                    Some(_) => {}
                    None => {
                        defined.insert((option.clone(), id.to_owned()), record.clone());
                    }
                }
            }
            let list = declared
                .entry(option)
                .or_insert_with(|| serde_json::Value::Array(Vec::new()));
            if let Some(list) = list.as_array_mut() {
                if !value.is_null() && !list.contains(&value) {
                    list.push(value);
                }
            }
        }
        for decl in file.modules.iter_mut().filter(|d| d.name == name) {
            let mut sub: serde_json::Value =
                serde_json::from_str(&decl.substitute).unwrap_or_default();
            sub["declared"] = serde_json::Value::Object(declared.clone());
            decl.substitute = sub.to_string();
        }
    }
}

/// A handler named by anything but a string literal (LLP 1133.034 D5): the
/// runner admits the module's call back by the name the call wrote.
fn handler(m: &ModuleDecl, option: &str, value: &Expr) -> Option<CompileError> {
    let sub: serde_json::Value = serde_json::from_str(&m.substitute).unwrap_or_default();
    let named = (sub["handlerOptions"].as_array().into_iter().flatten()).any(|o| o == option);
    (named && !matches!(value, Expr::Str(..))).then(|| {
        error(
            "contract-module-literal",
            format!(
                "`{}`'s `{option}` names a function of the data module's `tools` by a string literal, `{option}=\"placeOrder\"`",
                m.declared
            ),
            value.span(),
        )
    })
}

/// The surface names the canvases of `file` place, `canvas surface=world(…)`.
fn surfaces(file: &File) -> Vec<String> {
    use contract_syntax::Node;
    fn walk(nodes: &[Node], out: &mut Vec<String>) {
        for node in nodes {
            match node {
                Node::Element {
                    tag,
                    attrs,
                    children,
                    ..
                } => {
                    for a in attrs
                        .iter()
                        .filter(|a| tag == "canvas" && a.name == "surface")
                    {
                        if let Expr::Call(name, _, _) = &a.value {
                            out.push(name.clone());
                        }
                    }
                    walk(children, out);
                }
                node => {
                    for list in node.child_lists() {
                        walk(list, out);
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    for c in &file.components {
        walk(&c.view, &mut out);
    }
    out
}

/// A string literal outside its argument's vocabulary, refused by the name
/// the call writes rather than the record it becomes.
fn member(name: &str, ty: &TypeExpr, value: &Expr) -> Option<CompileError> {
    let ty = match ty {
        TypeExpr::Option(inner, _) => inner,
        ty => ty,
    };
    let (TypeExpr::Enum(members, _), Expr::Str(given, at)) = (ty, value) else {
        return None;
    };
    (!members.contains(given)).then(|| {
        error(
            "contract-module-argument",
            format!(
                "`{name}` is one of {}, given `{given:?}`",
                list(members.iter().map(String::as_str))
            ),
            *at,
        )
    })
}

/// A resource's or a mutation's `as shape` against what the module answers. A call with
/// no payload reports completion as `unit`.
fn check_answers(
    m: &ModuleDecl,
    args: &[Expr],
    shape: Option<&TypeExpr>,
    name: &str,
    span: Span,
    errors: &mut Vec<CompileError>,
) {
    let answers = typed_answer(m, args)
        .or_else(|| m.answers.clone())
        .unwrap_or_else(|| TypeExpr::Named("unit".into(), m.span));
    if !shape.is_some_and(|shape| accepts(shape, &answers)) {
        errors.push(error(
            "contract-module-answers",
            format!(
                "`{name}` reads `{}`, which answers `{}`: write `as shape {}`",
                m.declared,
                written(&answers),
                written(&answers)
            ),
            span,
        ));
    }
}

/// What a call of `m` answers when its answer is typed by an argument (LLP
/// 1133.016 D15 item 4): the shape its literal option names.
fn typed_answer(m: &ModuleDecl, args: &[Expr]) -> Option<TypeExpr> {
    let sub: serde_json::Value = serde_json::from_str(&m.substitute).ok()?;
    let by = sub["answersBy"].as_str()?;
    args.iter().find_map(|a| match a {
        Expr::NamedArg(n, v, _) if n == by => match v.as_ref() {
            Expr::Str(shape, at) => Some(TypeExpr::Named(shape.clone(), *at)),
            _ => None,
        },
        _ => None,
    })
}

/// The agent's own top-level state keys, which a module's declared list or
/// value cannot take (LLP 1133.004 §7).
const RESERVED_STATES: &[&str] = &[
    "slots",
    "derives",
    "resources",
    "mutationFailures",
    "mutationRequests",
    "device",
    "writes",
    "failed",
    "pending",
    "streams",
    "watches",
    "faults",
    "background",
    "tasks",
    "queued",
    "sounds",
    "transport",
    "midi",
    "extensions",
    "wakelock",
    "orientationlock",
    "head",
    "focus",
    "language",
    "storage",
    "keyboard",
    "navigation",
    "media",
    "mediaSession",
    "window",
    "canvas",
    "surfaceRefusals",
    "reorder",
    "scrollIntoView",
    "presence",
    "hatches",
    "store",
    "delivery",
    "logic",
    "collections",
    "clock",
    "wake",
    "epoch",
    "incarnation",
    "error",
];

/// Each declared list's and value's state name is one module's, and none of
/// the agent's own keys: two modules' `count`s would read as one.
fn agent_states(file: &File, errors: &mut Vec<CompileError>) {
    let mut owner: HashMap<String, String> = HashMap::new();
    for m in &file.modules {
        let sub: serde_json::Value = serde_json::from_str(&m.substitute).unwrap_or_default();
        for state in [&sub["list"]["state"], &sub["set"]["state"]] {
            let Some(state) = state.as_str() else {
                continue;
            };
            if RESERVED_STATES.contains(&state) {
                errors.push(error(
                    "contract-module-state",
                    format!("`{}` declares the agent's state `{state}`, which is the agent's own: name it another way", m.package),
                    m.span,
                ));
            } else if let Some(other) = owner.get(state).filter(|o| **o != m.package) {
                errors.push(error(
                    "contract-module-state",
                    format!(
                        "`{}` and `{other}` both declare the agent's state `{state}`",
                        m.package
                    ),
                    m.span,
                ));
            } else {
                owner.insert(state.to_owned(), m.package.clone());
            }
        }
    }
}

/// An event named where a call stands.
fn event_kind(m: &ModuleDecl, span: Span) -> CompileError {
    if m.kind == ModuleKind::Surface {
        let name = &m.declared;
        let message = format!(
            "`{name}` is a surface of `{}`: a canvas draws it, `canvas surface={name}(…)`",
            m.package
        );
        return error("contract-module-kind", message, span);
    }
    error(
        "contract-module-kind",
        format!(
            "`{}` is an event of `{}`: the root hears it, `{}=action` on the root component's outermost node",
            m.declared, m.package, m.name
        ),
        span,
    )
}

/// A resource, mutation or event parameter must hold every value the module sends.
pub(crate) fn accepts(receiver: &TypeExpr, sent: &TypeExpr) -> bool {
    match (receiver, sent) {
        (TypeExpr::Named(a, _), TypeExpr::Named(b, _)) => a == b,
        (TypeExpr::Id(a, ca, _), TypeExpr::Id(b, cb, _)) => a == b && ca == cb,
        (TypeExpr::Enum(a, _), TypeExpr::Enum(b, _)) => a == b,
        (TypeExpr::Option(a, _), TypeExpr::Option(b, _))
        | (TypeExpr::List(a, _), TypeExpr::List(b, _) | TypeExpr::BoundedList(b, _, _)) => {
            accepts(a, b)
        }
        (TypeExpr::BoundedList(a, max, _), TypeExpr::BoundedList(b, actual, _)) => {
            actual <= max && accepts(a, b)
        }
        _ => false,
    }
}

pub(crate) fn written(t: &TypeExpr) -> String {
    match t {
        TypeExpr::Named(n, _) => n.clone(),
        TypeExpr::Enum(members, _) => format!(
            "enum<{}>",
            members
                .iter()
                .map(|m| format!("{m:?}"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        TypeExpr::Id(..) => t.to_string(),
        TypeExpr::Option(t, _) => format!("option<{}>", written(t)),
        TypeExpr::List(t, _) => format!("{}[]", written(t)),
        TypeExpr::BoundedList(..) | TypeExpr::Action(..) | TypeExpr::Infer(_) => t.to_string(),
    }
}

fn list<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let names: Vec<String> = names.map(|n| format!("`{n}`")).collect();
    if names.is_empty() {
        "none".into()
    } else {
        names.join(", ")
    }
}

fn twice(name: &str, at: Span) -> CompileError {
    error(
        "call-argument-twice",
        format!("`{name}` is given twice"),
        at,
    )
}

pub(crate) fn error(id: &str, message: String, span: Span) -> CompileError {
    CompileError {
        pass: "use",
        id: id.into(),
        message,
        span,
        file: None,
        related: Box::new([]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declare_emits_diagnostics_in_deterministic_module_order() {
        let span = Span::default();
        let module = |name: &str| ModuleDecl {
            name: name.into(),
            declared: name.into(),
            package: format!("@test/{name}"),
            extension: name.into(),
            kind: ModuleKind::Send,
            options: vec![Field {
                name: "items".into(),
                ty: TypeExpr::List(Box::new(TypeExpr::Named("Item".into(), span)), span),
                span,
            }],
            words: Vec::new(),
            answers: None,
            args: Vec::new(),
            raised: String::new(),
            hold: 0,
            budget: 0,
            handler: None,
            live: false,
            local_read: false,
            request: String::new(),
            sync: None,
            data_only: false,
            imported: false,
            view_only: false,
            command_view: None,
            substitute: r#"{"literal":["items"],"declares":{"items":"id"}}"#.into(),
            span,
        };
        let call_stmt = |name: &str, label: &str| Stmt::Command {
            name: name.into(),
            args: vec![Expr::NamedArg(
                "items".into(),
                Box::new(Expr::List(
                    vec![Expr::Call(
                        "Item".into(),
                        vec![
                            Expr::NamedArg(
                                "id".into(),
                                Box::new(Expr::Str("same".into(), span)),
                                span,
                            ),
                            Expr::NamedArg(
                                "label".into(),
                                Box::new(Expr::Str(label.into(), span)),
                                span,
                            ),
                        ]
                        .into(),
                        span,
                    )]
                    .into(),
                    span,
                )),
                span,
            )],
            span,
        };
        for _ in 0..16 {
            let mut file = contract_syntax::parse(
                "component App\n  action run\n    let x = 1\n  view\n    text \"ok\"\n",
            )
            .unwrap();
            file.modules = vec![module("zeta"), module("alpha")];
            file.components[0].actions[0].body = vec![
                call_stmt("zeta", "one"),
                call_stmt("zeta", "two"),
                call_stmt("alpha", "one"),
                call_stmt("alpha", "two"),
            ];
            let errors = desugar(&mut file, &[], None).unwrap_err();
            let declared: Vec<&str> = errors
                .iter()
                .filter(|e| e.id == "contract-module-declared")
                .map(|e| e.message.as_str())
                .collect();
            assert_eq!(declared.len(), 2, "{errors:?}");
            assert!(declared[0].starts_with("`alpha`'s"), "{declared:?}");
            assert!(declared[1].starts_with("`zeta`'s"), "{declared:?}");
        }
    }
}
