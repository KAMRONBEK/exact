//! A package's module declaration, its `exact.json` (LLP 1133.001 D1, LLP
//! 1133.002 D13), read as the file a `use` names: its shapes, and its
//! sources and sends as [`ModuleDecl`]s. Reading a declaration never links
//! (LLP 1133.001 D2 rule 2): an interface reads its endorsed
//! implementations' words on every target, and brings their result and
//! status shapes in by a `use` of each, as a Contract file would.

use crate::resolve::Origin;
use contract_syntax::{
    Field, File, ModuleDecl, ModuleKind, PlatformWords, ShapeDecl, Span, TypeExpr, UseDecl, UseName,
};
use contract_types::native_view::list_suffix;
use serde_json::{Map, Value};
use std::path::Path;

mod files;
pub(crate) use files::DeclarationFiles;
pub(crate) use implementation::{endorsed, exported_owner, group_members, Endorsed};
mod implementation;
mod json;
mod permissions;
mod schema;

mod substitute;
use json::{is_json, json_holds};
use substitute::substitute;

pub(crate) enum Refusal {
    AtUse(String),
    AtDeclaration(Vec<crate::PreflightDiagnostic>),
}

/// Read `text`, the declaration at `path`, as unit `source_id`.
pub(crate) struct Declaration {
    pub file: File,
    pub requirements: Option<crate::preflight::PackageRequirements>,
    pub implementations: Vec<Endorsed>,
}

pub(crate) fn read(
    path: &Path,
    text: &str,
    source_id: u32,
    origin: &crate::resolve::Origin,
    consulted: &mut Vec<std::path::PathBuf>,
    declarations: &mut DeclarationFiles,
) -> Result<Declaration, Refusal> {
    let span = Span::at(1, 0, 0, source_id);
    let refuse = |message| Refusal::AtUse(format!("{}: {message}", path.display()));
    let json: Value = serde_json::from_str(text).map_err(|e| refuse(format!("not JSON: {e}")))?;
    let kind = json["kind"].as_str().unwrap_or_default();
    let selected = match origin {
        Origin::Pinned(name) | Origin::Package { name, .. } => Some(name.as_str()),
        _ => None,
    };
    let declared = json["name"].as_str().unwrap_or_default();
    let first_party = declared.starts_with("@exact/");
    let local = declared.starts_with("local/");
    let app_schema = local && kind == "module-schema" && matches!(origin, Origin::Pinned(_));
    if (kind == "module-schema" || first_party || local)
        && (!(first_party || app_schema) || selected != Some(declared))
    {
        return Err(refuse(format!(
            "declaration `{declared}` does not match the selected first-party package {selected:?}"
        )));
    }
    let shapes = shapes(&json, span);
    if kind == "module-schema" {
        let errors = crate::preflight::declaration_issues(path, &json, shapes.as_ref().err());
        if !errors.is_empty() {
            return Err(Refusal::AtDeclaration(errors));
        }
    }
    let mut file = File {
        shapes: shapes.map_err(refuse)?,
        ..File::default()
    };
    let metadata;
    let mut implementations = Vec::new();
    match kind {
        "interface" => {
            metadata = Some(crate::preflight::PackageRequirements::interface(&json).map_err(refuse)?);
            let package = json["name"]
                .as_str()
                .ok_or_else(|| refuse("an interface has a `name`".into()))?;
            let dir = path.parent().unwrap_or(Path::new("."));
            let boundary = declarations.boundary.clone();
            let root = origin.root(boundary.as_deref().unwrap_or(dir)).unwrap_or(dir);
            implementations = endorsed(root, declarations).map_err(refuse)?;
            for Endorsed { file: implementation, json, .. } in &implementations {
                let names: Vec<UseName> = object(&json["shapes"])
                    .keys()
                    .map(|name| UseName {
                        name: name.clone(),
                        alias: None,
                        span,
                    })
                    .collect();
                if !names.is_empty() {
                    file.uses.push(UseDecl {
                        names,
                        namespace: None,
                        uncalled: Vec::new(),
                        path: crate::module_targets::relative_source_root(dir, implementation)
                            .map(|relative| {
                                let prefix = if relative.starts_with("..") { "" } else { "./" };
                                format!("{prefix}{}", crate::module_targets::portable_path(&relative))
                            })
                            .ok_or_else(|| refuse("implementation must be relative to its interface".into()))?,
                        by_platform: false,
                        span,
                    });
                }
            }
            for entry in json["names"].as_array().into_iter().flatten() {
                let mut decl = module(entry, package, &json, span).map_err(refuse)?;
                for implementation::Endorsed { subpath, json, .. } in &implementations {
                    let platform = json["platform"].as_str().unwrap_or(subpath);
                    let words = &json["options"][&decl.declared];
                    let words = fields(object(words), span).map_err(refuse)?;
                    if !words.is_empty() {
                        decl.words.push(PlatformWords {
                            platform: platform.to_owned(),
                            package: format!("{package}/{subpath}"),
                            words,
                        });
                    }
                }
                file.modules.push(decl);
            }
            for (owner, members) in object(&json["members"]) {
                for (member, spec) in object(members) {
                    let decl = member_decl(owner, member, spec, package, &json, span)
                        .map_err(refuse)?;
                    file.modules.push(decl);
                }
            }
            implementation::groups(&json, &file).map_err(refuse)?;
            if let Value::Array(declared) = &json["permission"] {
                permissions::acyclic(declared).map_err(refuse)?;
            }
            // An implementation made when the module loads, after first
            // pixel, rather than at its first call (LLP 1133.015 D16 item 1);
            // the hosts' builds read it from the interface.
            if !json["start"].is_null() && json["start"] != "load" {
                return Err(refuse("an interface's `start` is \"load\" or absent".into()));
            }
        }
        "implementation" => {
            metadata = Some(crate::preflight::PackageRequirements::interface(&json).map_err(refuse)?);
            implementation::read(path, &json, origin, consulted, span, &mut file, declarations)
                .map_err(refuse)?;
        }
        "module-schema" => {
            schema::read(&json, &crate::plan_digest(text.as_bytes()), span, &mut file).map_err(refuse)?;
            metadata = Some(crate::preflight::PackageRequirements::Module(
                crate::preflight::ModuleRequirements::read(&json).map_err(refuse)?,
            ));
        }
        other => {
            return Err(refuse(format!(
                "`kind` is `{other}`; a declaration `use` reads is an `interface` or an `implementation`"
            )))
        }
    }
    Ok(Declaration {
        file,
        requirements: metadata,
        implementations,
    })
}

/// Each shape, its fields in name order: `serde_json` here keeps no key
/// order, and none is meant, since a record crosses the seam by name.
fn shapes(json: &Value, span: Span) -> Result<Vec<ShapeDecl>, String> {
    if json.get("shapes").is_some_and(|shapes| !shapes.is_object()) {
        return Err("Set shapes to an object of shape definitions.".into());
    }
    object(&json["shapes"])
        .iter()
        .map(|(name, fields_json)| {
            let fields = match keyed(fields_json) {
                Some(keys) => keyed_fields(name, keys, span)?,
                None => fields(
                    fields_json
                        .as_object()
                        .ok_or_else(|| format!("Set shape `{name}` to an object of fields."))?,
                    span,
                )?,
            };
            Ok(ShapeDecl {
                name: name.clone(),
                fields,
                span,
            })
        })
        .collect()
}

/// A shape declared as a record keyed by string (LLP 1133.006 D8 item 1),
/// `{"record": {key: type}}`: its keys and their types, as the Clipboard
/// API's `ClipboardItem` maps a MIME type to its data. `None` for a shape of
/// fields.
fn keyed(shape: &Value) -> Option<&Map<String, Value>> {
    shape
        .as_object()
        .filter(|s| s.len() == 1)?
        .get("record")?
        .as_object()
}

/// A keyed shape's keys as Contract's optional fields: an item gives any of
/// them. A key that takes an `app:/` path or bytes (`{"type": "path", "or":
/// "bytes"}`) is a string to Contract, which never calls a name that takes
/// one (`"contract": false`); so is a string held to its UTF-8 bytes
/// (`{"type": "string", "maxBytes": n}`).
fn keyed_fields(shape: &str, keys: &Map<String, Value>, span: Span) -> Result<Vec<Field>, String> {
    keys.iter()
        .map(|(key, ty)| {
            let ty = match ty {
                Value::Object(_) if ty["type"] == "path" => {
                    if !matches!(ty["or"].as_str(), None | Some("bytes")) {
                        return Err(format!("`{shape}`'s key `{key}` is a path `or` bytes"));
                    }
                    "string"
                }
                Value::Object(_) if ty["type"] == "string" => "string",
                ty => ty.as_str().ok_or_else(|| {
                    format!("`{shape}`'s key `{key}` has a type, or is a path's object")
                })?,
            };
            Ok(Field {
                name: key.clone(),
                ty: TypeExpr::Option(Box::new(type_expr(ty, span)?), span),
                span,
            })
        })
        .collect()
}

fn fields(map: &Map<String, Value>, span: Span) -> Result<Vec<Field>, String> {
    map.iter()
        .map(|(name, ty)| {
            // A path option (LLP 1133.009 D10 item 4) is a string to Contract;
            // a list of them (`"list": true`, LLP 1133.024 D16: a mail's
            // attachments) an optional list of strings.
            let ty = match ty {
                Value::Object(_) if ty["type"] == "path" && ty["list"] == true => {
                    "option<string[]>"
                }
                Value::Object(_) if ty["type"] == "path" && ty["optional"] == true => {
                    "option<string>"
                }
                Value::Object(_) if ty["type"] == "path" => "string",
                // An option with bounds or a default, `{"type", "min", "max",
                // "default"}` (LLP 1133.013 D12 item 2): its type is `type`.
                Value::Object(_) => ty["type"]
                    .as_str()
                    .ok_or_else(|| format!("`{name}`'s object names its `type`, or is a path's"))?,
                ty => ty
                    .as_str()
                    .ok_or_else(|| format!("`{name}`'s type is a string, or a path's object"))?,
            };
            Ok(Field {
                name: name.clone(),
                ty: type_expr(ty, span)?,
                span,
            })
        })
        .collect()
}

/// One entry of `names`: a source, a send, or an event (LLP 1133.004 D6).
fn module(
    entry: &Value,
    package: &str,
    interface: &Value,
    span: Span,
) -> Result<ModuleDecl, String> {
    let (kind, name) = match (
        entry["source"].as_str(),
        entry["send"].as_str(),
        entry["event"].as_str(),
    ) {
        (Some(name), None, None) => (ModuleKind::Source, name),
        (None, Some(name), None) => (ModuleKind::Send, name),
        (None, None, Some(name)) => (ModuleKind::Event, name),
        _ => return Err("each of `names` is a `source`, a `send` or an `event`".into()),
    };
    // A send may answer nothing (`"answers": null`), and is then a statement
    // (LLP 1133.004 D5); a source always answers, and an event never does.
    // An answer typed by an argument (LLP 1133.016 D15 item 4), `{"shape":
    // "<option>", "else": "<Shape>"}`: a call whose literal option names a
    // shape answers that shape, any other `else`.
    let written = match &entry["answers"] {
        Value::Object(by) if by.get("shape").is_some_and(Value::is_string) => {
            by.get("else").cloned().unwrap_or(Value::Null)
        }
        other => other.clone(),
    };
    let answers = match (&written, kind) {
        (Value::String(t), ModuleKind::Source | ModuleKind::Send) => Some(type_expr(t, span)?),
        (Value::Null, ModuleKind::Send) if entry.get("answers").is_some() => None,
        (Value::Null, ModuleKind::Event) => None,
        (_, ModuleKind::Event) => return Err(format!("the event `{name}` answers nothing")),
        _ => {
            return Err(format!(
                "`{name}` names what it `answers`, or `null` for a send that answers nothing"
            ))
        }
    };
    // Per name, how the interface's permission admits it (LLP 1133.004 §7):
    // `asks` holds a request while `prompt` and refuses while `denied`;
    // `request` asks while `prompt` and answers the status in every state;
    // `none` is never held or refused. Without it, `request` says. Where
    // the interface declares several permissions, a name's `permission`
    // names the one it asks instead (`permission_of`).
    let admission = match &entry["permission"] {
        Value::Null => None,
        Value::String(s) if matches!(s.as_str(), "asks" | "request" | "none") => Some(s.as_str()),
        _ if interface["permission"].is_array() => None,
        other => {
            return Err(format!(
                "`{name}`'s `permission` is `asks`, `request` or `none`, not `{other}`"
            ))
        }
    };
    let request = match (&entry["request"], admission) {
        (_, Some("asks" | "request")) => "always",
        (_, Some(_)) => "never",
        (Value::Bool(true), None) => "always",
        (Value::String(s), None) if s == "when-prompt" => "when-prompt",
        (Value::Null | Value::Bool(false), None) => "never",
        (other, None) => return Err(format!("`{name}`'s `request` is `{other}`")),
    };
    // A WebAuthn dictionary passed whole (`json<T>`, LLP 1133.011 D10) is a
    // string to Contract, which may not call a name that takes or answers one.
    let data_only = match &entry["contract"] {
        Value::Null => false,
        Value::Bool(false) => true,
        other => {
            return Err(format!(
                "`{name}`'s `contract` is false or absent, not `{other}`"
            ))
        }
    };
    // A name whose signature carries bytes in every form (LLP 1133.006 D8
    // item 1) is data code's alone too, refused in Contract by its own id
    // (`contract-module-bytes`, LLP 1133.022 D19 item 4). An option that may
    // be a string or bytes (`string|bytes`) keeps the name in Contract, with
    // the string alone (LLP 1133.035 D2).
    let bytes = std::iter::once(&entry["answers"])
        .chain(object(&entry["options"]).values())
        .any(|t| carries_bytes(t, interface, &mut Vec::new()));
    let data_only = data_only || bytes;
    let takes_json = std::iter::once(&entry["answers"])
        .chain(object(&entry["options"]).values())
        .any(is_json);
    if takes_json && !data_only {
        return Err(format!(
            "`{name}` takes or answers a `json<…>`, which only a name for data code alone (`\"contract\": false`) may"
        ));
    }
    let (raised, hold, budget) = if kind == ModuleKind::Event {
        let raised = match entry["raised"].as_str() {
            Some(r @ ("activation" | "emit" | "wake")) => r,
            _ => {
                return Err(format!(
                    "the event `{name}` is `raised` by `activation`, `emit` or `wake`"
                ))
            }
        };
        // A wake's time is the platform's to give: at least a second, at
        // most WorkManager's ten minutes (LLP 1133.017 D6).
        let budget = match (raised, entry["budget"].as_u64()) {
            ("wake", Some(b @ 1_000..=600_000)) => b as u32,
            ("wake", _) => {
                return Err(format!(
                    "the wake event `{name}` declares its `budget`, from 1000 to 600000 ms"
                ))
            }
            (_, None) => 0,
            (_, Some(_)) => {
                return Err(format!(
                    "only an event a wake raises has a `budget`, not `{name}`"
                ))
            }
        };
        if entry["on"] != "root" {
            return Err(format!(
                "the event `{name}` is heard `on` `root`, the one place every app has"
            ));
        }
        let hold = entry["hold"]
            .as_u64()
            .filter(|h| (1..=256).contains(h))
            .ok_or_else(|| format!("the event `{name}` `hold`s from 1 to 256 deliveries"))?;
        (raised.to_owned(), hold as u32, budget)
    } else {
        (String::new(), 0, 0)
    };
    let args = (entry["args"].as_array().into_iter().flatten())
        .map(|a| {
            a.as_str()
                .ok_or_else(|| format!("`{name}`'s `args` are types"))
                .and_then(|t| type_expr(t, span))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut substitute = substitute(entry, interface)?;
    // A ceremony's own options, beside which a call may carry only a
    // platform's words and another package's members (LLP 1133.014 D10).
    if entry["substitute"]["ceremony"].is_object() {
        let mut json: Value = serde_json::from_str(&substitute).unwrap_or_default();
        let takes: Vec<Value> = object(&entry["options"])
            .keys()
            .map(|k| Value::from(k.as_str()))
            .collect();
        json["takes"] = Value::Array(takes);
        substitute = json.to_string();
    }
    let effect = kind == ModuleKind::Send && answers.is_none();
    if admission.is_some() || effect || bytes {
        let mut json: Value = serde_json::from_str(&substitute).unwrap_or_default();
        if bytes {
            json["bytes"] = true.into();
        }
        if let Some(admission) = admission {
            json["admission"] = admission.into();
        }
        // A send that answers nothing (LLP 1133.004 D5), which the runner
        // runs once its commit stands; a send answering `unit` still answers.
        if effect {
            json["effect"] = true.into();
        }
        substitute = json.to_string();
    }
    Ok(ModuleDecl {
        name: name.to_owned(),
        declared: name.to_owned(),
        package: package.to_owned(),
        extension: package.rsplit('/').next().unwrap_or(package).to_owned(),
        kind,
        options: fields(object(&entry["options"]), span)?,
        words: Vec::new(),
        answers,
        args,
        raised,
        hold,
        budget,
        handler: None,
        live: entry["live"] == true,
        local_read: false,
        request: request.to_owned(),
        sync: entry["sync"]["name"].as_str().map(str::to_owned),
        data_only,
        imported: false,
        compiled_provider: false,
        view_only: false,
        command_view: None,
        substitute,
        span,
    })
}

/// A member an interface declares on another interface's name (LLP
/// 1133.014 D10 item 1), as FedCM's WebIDL adds `identity` to
/// `CredentialRequestOptions`: `"members": {"@exact/passkeys#get":
/// {"identity": {"type", "answers", "origin", "foreground", "handles",
/// "substitute"}}}`. It is a row of the plan for data code alone, which the
/// runner reads when the owner's call carries the member's option
/// (`memberOf`, `member`); data code calls the owner, never the row.
fn member_decl(
    owner: &str,
    member: &str,
    spec: &Value,
    package: &str,
    interface: &Value,
    span: Span,
) -> Result<ModuleDecl, String> {
    let Some((owner_package, owner_name)) = owner.split_once('#') else {
        return Err(format!(
            "a member's owner is `<package>#<name>` (`@exact/passkeys#get`), not `{owner}`"
        ));
    };
    if owner_package == package {
        return Err(format!(
            "`{member}` is a member of the interface's own `{owner_name}`: declare it among its options"
        ));
    }
    let uses = interface["uses"].as_str().unwrap_or_default();
    let pinned = uses
        .strip_prefix(owner_package)
        .and_then(|v| v.strip_prefix('@'));
    if pinned.is_none_or(|v| v.is_empty() || v.starts_with(['^', '~', '>', '<', '*'])) {
        return Err(format!(
            "a member of `{owner}` needs `\"uses\": \"{owner_package}@<version>\"`, pinned exactly"
        ));
    }
    let shape = |key: &str| -> Result<String, String> {
        let t = spec[key].as_str().unwrap_or_default();
        match interface["shapes"][t].is_object() {
            true => Ok(t.to_owned()),
            false => Err(format!(
                "member `{member}`'s `{key}` names one of the interface's shapes, not `{t}`"
            )),
        }
    };
    let options = shape("type")?;
    let answers = shape("answers")?;
    let mut sub = match &spec["substitute"] {
        Value::Null => Map::new(),
        Value::Object(map) => map.clone(),
        other => {
            return Err(format!(
                "member `{member}`'s `substitute` is an object, not `{other}`"
            ))
        }
    };
    let owner_extension = owner_package.rsplit('/').next().unwrap_or(owner_package);
    sub.insert(
        "memberOf".into(),
        format!("{owner_extension}.{owner_name}").into(),
    );
    sub.insert("member".into(), member.into());
    for field in ["origin", "foreground", "handles", "grants"] {
        if !spec[field].is_null() {
            sub.insert(field.into(), spec[field].clone());
        }
    }
    if !interface["grants"].is_null() && !sub.contains_key("grants") {
        sub.insert("grants".into(), interface["grants"].clone());
    }
    Ok(ModuleDecl {
        name: member.to_owned(),
        declared: member.to_owned(),
        package: package.to_owned(),
        extension: package.rsplit('/').next().unwrap_or(package).to_owned(),
        kind: ModuleKind::Send,
        options: vec![Field {
            name: member.to_owned(),
            ty: type_expr(&options, span)?,
            span,
        }],
        words: Vec::new(),
        answers: Some(type_expr(&answers, span)?),
        args: Vec::new(),
        raised: String::new(),
        hold: 0,
        budget: 0,
        handler: None,
        live: false,
        local_read: false,
        request: "always".to_owned(),
        sync: None,
        data_only: true,
        imported: false,
        compiled_provider: false,
        view_only: false,
        command_view: None,
        substitute: Value::Object(sub).to_string(),
        span,
    })
}

/// The schemes a host owns, which no package's `images` may take (LLP
/// 1133.019 D11 item 1).
pub(crate) const HOST_SCHEMES: &[&str] = &[
    "app", "doc", "symbol", "data", "http", "https", "blob", "file", "asset",
];

/// An interface's `images`: `{"scheme", "grants", "permission"?, "owned"?}`,
/// its scheme a lowercase word no host owns.
fn images_checked(images: &Map<String, Value>) -> Result<(), String> {
    let scheme = images
        .get("scheme")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let word = !scheme.is_empty()
        && scheme.starts_with(|c: char| c.is_ascii_lowercase())
        && scheme
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !word {
        return Err(format!("`images.scheme` `{scheme}` is a lowercase word"));
    }
    if HOST_SCHEMES.contains(&scheme) {
        return Err(format!("`images.scheme` `{scheme}` is a host's own"));
    }
    if !images.get("grants").is_some_and(|g| {
        g.as_array()
            .is_some_and(|g| !g.is_empty() && g.iter().all(Value::is_string))
    }) {
        return Err("`images.grants` lists the grant lines a picture is drawn under".into());
    }
    if images.get("permission").is_some_and(|p| !p.is_string()) {
        return Err("`images.permission` names the permission a picture is drawn under".into());
    }
    if images.get("owned").is_some_and(|o| {
        !o.as_object()
            .is_some_and(|o| o.values().all(Value::is_string))
    }) {
        return Err("`images.owned` names a grant line for each target".into());
    }
    Ok(())
}

/// Module names and package views share the interface's agent type grammar.
pub(crate) fn agent_words(words: &Value) -> Result<String, String> {
    if let Some(words) = words.as_object() {
        if !words.values().all(|t| {
            t.as_str()
                .is_some_and(|t| type_expr(t, Span::default()).is_ok())
        }) {
            return Err("an interface's `agent` names each word's type".into());
        }
    }
    Ok(if words.is_null() {
        "{}".into()
    } else {
        words.to_string()
    })
}

/// A declaration's type (LLP 1133.002 D13): `number`, `string`, `bool`,
/// `option<T>`, `T[]`, `T[N]`, `Id<T>`, `enum<a|b>`, a shape's name, `strings-key`, a key of
/// the app's strings table, `handle<kind>`, the id of a native object the
/// session holds (LLP 1133.009 D10 item 10), `surface`, a canvas's surface
/// name (LLP 1133.013 D12 item 3), `color`, a CSS colour (LLP 1133.022 D10
/// item 2), `json<T>`, a value passed whole as JSON, such as a WebAuthn
/// dictionary (LLP 1133.011 D10), or `handler`, a function of the data module's `tools` (LLP
/// 1133.034 D5); each is a string here. `unit` answers nothing.
fn type_expr(ty: &str, span: Span) -> Result<TypeExpr, String> {
    let ty = ty.trim();
    if let Some((item, maximum)) = list_suffix(ty) {
        let item = Box::new(type_expr(item, span)?);
        return Ok(match maximum {
            Some(n) => TypeExpr::BoundedList(item, n, span),
            None => TypeExpr::List(item, span),
        });
    }
    if let Some(inner) = ty.strip_prefix("option<").and_then(|t| t.strip_suffix('>')) {
        return Ok(TypeExpr::Option(Box::new(type_expr(inner, span)?), span));
    }
    if let Some(entity) = contract_types::native_view::id_entity(ty) {
        if exact_module_schema::is_ident(entity) {
            return Ok(TypeExpr::Id(
                entity.into(),
                contract_syntax::IdCarrier::String,
                span,
            ));
        }
        return Err(format!("invalid Id entity `{entity}`"));
    }
    if let Some(members) = ty.strip_prefix("enum<").and_then(|t| t.strip_suffix('>')) {
        let members: Vec<String> = members.split('|').map(|m| m.trim().to_owned()).collect();
        if members.iter().any(String::is_empty) {
            return Err(format!("`{ty}` has an empty member"));
        }
        return Ok(TypeExpr::Enum(members, span));
    }
    if let Some(held) = ty.strip_prefix("json<").and_then(|t| t.strip_suffix('>')) {
        if !json_holds(held) {
            return Err(format!(
                "`{ty}` is not a JSON value's type: {}",
                json::HOLDS
            ));
        }
        return Ok(TypeExpr::Named("string".to_owned(), span));
    }
    if ty.starts_with("handle<") && ty.ends_with('>') {
        return Ok(TypeExpr::Named("string".to_owned(), span));
    }
    // One of the app's shapes by name, which the bake writes as its JSON
    // Schema (LLP 1133.016 D15 item 4): a string to Contract.
    if ty == "shape-name" {
        return Ok(TypeExpr::Named("string".to_owned(), span));
    }
    // A function of the data module's `tools` the module calls back while
    // its call is pending, named by a string literal (LLP 1133.034 D5).
    if ty == "handler" {
        return Ok(TypeExpr::Named("string".to_owned(), span));
    }
    let named = match ty {
        // Bytes are data code's (LLP 1133.006 D8 item 1): Contract never
        // calls a name that carries them, and takes the string alone of an
        // option that may be either (`string|bytes`).
        "strings-key" | "surface" | "color" | "bytes" | "string|bytes" => "string",
        "number" | "string" | "bool" | "unit" => ty,
        shape
            if shape.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && shape.starts_with(|c: char| c.is_ascii_uppercase()) =>
        {
            shape
        }
        _ => return Err(format!("`{ty}` is not a declaration's type")),
    };
    Ok(TypeExpr::Named(named.to_owned(), span))
}

#[test]
fn list_limits_are_positive_and_do_not_hide_bytes() {
    let interface = serde_json::json!({"shapes": {"Frame": {"data": "bytes"}}});
    let ty = "option<Frame[4294967295][]>";
    assert!(type_expr(ty, Span::default()).is_ok());
    assert!(carries_bytes(&Value::from(ty), &interface, &mut Vec::new()));
    for invalid in ["Frame[0]", "Frame[+1]", "Frame[4294967296]"] {
        assert!(type_expr(invalid, Span::default()).is_err(), "{invalid}");
    }
}

/// Whether a value of `ty` carries bytes in every form: `bytes` itself, or
/// a record of the interface's shapes with such a field, at any depth.
fn carries_bytes(ty: &Value, interface: &Value, seen: &mut Vec<String>) -> bool {
    let Some(ty) = ty.as_str().or(ty["type"].as_str()) else {
        return false;
    };
    let named = bare(ty).0;
    if named == "bytes" {
        return true;
    }
    let Some(fields) = interface["shapes"][named].as_object() else {
        return false;
    };
    if seen.iter().any(|s| s == named) {
        return false;
    }
    seen.push(named.to_owned());
    fields.values().any(|t| carries_bytes(t, interface, seen))
}

/// The type beneath options and lists, and whether any wrapper was a list.
fn bare(ty: &str) -> (&str, bool) {
    let mut ty = ty.trim();
    let mut list = false;
    loop {
        if let Some(inner) = ty.strip_prefix("option<").and_then(|t| t.strip_suffix('>')) {
            ty = inner.trim();
        } else if let Some((inner, _)) = list_suffix(ty) {
            ty = inner.trim();
            list = true;
        } else {
            return (ty, list);
        }
    }
}

/// The paths in a call of `entry` at which a shape's name is written: an
/// option of type `shape-name`, or such a field of the interface's shape an
/// option takes, `tools[].inputSchema`.
fn shape_names(entry: &Value, interface: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    for (option, ty) in object(&entry["options"]) {
        let Some(ty) = ty.as_str() else { continue };
        let (named, list) = bare(ty);
        if named == "shape-name" {
            out.push(Value::String(option.clone()));
            continue;
        }
        for (field, fty) in object(&interface["shapes"][named]) {
            if fty.as_str().map(|t| bare(t).0) == Some("shape-name") {
                let at = if list { "[]." } else { "." };
                out.push(Value::String(format!("{option}{at}{field}")));
            }
        }
    }
    out
}

/// Whether `option` is one of `entry`'s `shape-name` options.
fn names_option(entry: &Value, option: &str) -> bool {
    (object(&entry["options"])[option].as_str()).is_some_and(|t| bare(t).0 == "shape-name")
}

fn object(value: &Value) -> &Map<String, Value> {
    static EMPTY: std::sync::OnceLock<Map<String, Value>> = std::sync::OnceLock::new();
    value
        .as_object()
        .unwrap_or_else(|| EMPTY.get_or_init(Map::new))
}
