//! Resolve inherent source methods in the module that owns the exported type.

use crate::ir::StreamSourceIr;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};
use syn::{Attribute, Item, Meta};

pub(crate) fn detect(
    text: &str,
    ty: Option<&str>,
    sources: &[String],
    app: Option<&Path>,
    target: &str,
) -> BTreeMap<String, Option<StreamSourceIr>> {
    let mut found = BTreeMap::new();
    if sources.is_empty() {
        return found;
    }
    let Some(ty) = ty else { return found };
    let Ok(file) = syn::parse_file(text) else {
        return found;
    };
    let target = cfg_expr::targets::get_builtin_target_by_triple(target);
    let ty = ty
        .trim_start_matches("crate::")
        .trim_start_matches("self::");
    let mut parts = ty.split("::");
    let first = parts.next().unwrap();
    let imported =
        resolve_import(&file.items, first, "", target).map(|root| resolve_path(&root, parts));
    let mut scan = Scan {
        owner: imported.as_deref().unwrap_or(ty),
        methods: sources
            .iter()
            .map(|s| (crate::rust_naming::field_name(s), s.as_str()))
            .collect(),
        target,
        visiting: BTreeSet::new(),
        found: &mut found,
        fallback: BTreeMap::new(),
    };
    scan.visit(&file.items, "", app, app);
    for (name, stream) in scan.fallback {
        found.entry(name).or_insert(Some(stream));
    }
    found
}

struct Scan<'a> {
    owner: &'a str,
    methods: BTreeMap<String, &'a str>,
    target: Option<&'static cfg_expr::targets::TargetInfo>,
    visiting: BTreeSet<PathBuf>,
    fallback: BTreeMap<String, StreamSourceIr>,
    found: &'a mut BTreeMap<String, Option<StreamSourceIr>>,
}

fn resolve_import(
    items: &[Item],
    name: &str,
    module: &str,
    target: Option<&cfg_expr::targets::TargetInfo>,
) -> Option<String> {
    items.iter().find_map(|item| {
        let Item::Use(import) = item else { return None };
        if !enabled(&import.attrs, target) {
            return None;
        }
        let path = imported_type(&import.tree, name)?;
        let local = path.starts_with("self::") || path.starts_with("super::");
        Some(resolve_path(
            if local { module } else { "" },
            path.split("::"),
        ))
    })
}

fn resolve_path<'a>(module: &str, parts: impl Iterator<Item = &'a str>) -> String {
    let mut path = module.trim_end_matches("::").to_owned();
    for part in parts {
        match part {
            "crate" => path.clear(),
            "self" => {}
            "super" => path.truncate(path.rfind("::").unwrap_or(0)),
            name => {
                if !path.is_empty() {
                    path.push_str("::");
                }
                path.push_str(name);
            }
        }
    }
    path
}

fn imported_type(tree: &syn::UseTree, ty: &str) -> Option<String> {
    use syn::UseTree;
    match tree {
        UseTree::Path(path) => {
            let rest = imported_type(&path.tree, ty)?;
            Some(format!("{}::{rest}", path.ident))
        }
        UseTree::Group(group) => group.items.iter().find_map(|item| imported_type(item, ty)),
        UseTree::Name(name) if name.ident == ty => Some(ty.to_string()),
        UseTree::Rename(name) if name.rename == ty => Some(name.ident.to_string()),
        _ => None,
    }
}

fn enabled(attrs: &[Attribute], target: Option<&cfg_expr::targets::TargetInfo>) -> bool {
    let Some(target) = target else { return true };
    attrs.iter().filter(|a| a.path().is_ident("cfg")).all(|a| {
        let Meta::List(list) = &a.meta else {
            return true;
        };
        let Ok(expr) = cfg_expr::Expression::parse(&list.tokens.to_string()) else {
            return true;
        };
        expr.eval(|predicate| match predicate {
            cfg_expr::Predicate::Target(test) => Some(test.matches(target)),
            cfg_expr::Predicate::Test => Some(false),
            _ => None,
        }) != Some(false)
    })
}

impl Scan<'_> {
    fn visit(&mut self, items: &[Item], module: &str, dir: Option<&Path>, paths: Option<&Path>) {
        for item in items {
            if let Item::Mod(m) = item {
                let child = format!("{module}{}::", m.ident);
                if !enabled(&m.attrs, self.target) {
                    continue;
                }
                if let Some((_, items)) = &m.content {
                    let child_dir = dir.zip(paths).map(|(d, p)| module_paths(m, d, p).1);
                    self.visit(items, &child, child_dir.as_deref(), child_dir.as_deref());
                } else if let (Some(dir), Some(paths)) = (dir, paths) {
                    let (Some(path), sub) = module_paths(m, dir, paths) else {
                        continue;
                    };
                    if !self.visiting.insert(path.clone()) {
                        continue;
                    }
                    if let Some(file) = std::fs::read_to_string(&path)
                        .ok()
                        .and_then(|s| syn::parse_file(&s).ok())
                    {
                        self.visit(&file.items, &child, Some(&sub), path.parent());
                    }
                    self.visiting.remove(&path);
                }
                continue;
            }
            let Item::Impl(imp) = item else { continue };
            let syn::Type::Path(tp) = imp.self_ty.as_ref() else {
                continue;
            };
            let parts: Vec<_> = tp
                .path
                .segments
                .iter()
                .map(|p| p.ident.to_string())
                .collect();
            let mut names = parts.iter().map(String::as_str);
            let import = names
                .clone()
                .next()
                .and_then(|name| resolve_import(items, name, module, self.target));
            if import.is_some() {
                names.next();
            }
            let path = resolve_path(import.as_deref().unwrap_or(module), names);
            if imp.trait_.is_some() || !enabled(&imp.attrs, self.target) {
                continue;
            }
            for member in &imp.items {
                let syn::ImplItem::Fn(f) = member else {
                    continue;
                };
                let Some(&name) = self.methods.get(&f.sig.ident.to_string()) else {
                    continue;
                };
                if !enabled(&f.attrs, self.target) {
                    continue;
                }
                let Some(syn::FnArg::Typed(arg)) = f.sig.inputs.last() else {
                    if path == self.owner {
                        self.found.entry(name.to_owned()).or_insert(None);
                    }
                    continue;
                };
                if let Some(info) = crate::direct::classify_stream_param_type(&arg.ty) {
                    if path == self.owner {
                        self.found.insert(name.to_owned(), Some(info));
                    } else {
                        self.fallback.insert(name.to_owned(), info);
                    }
                } else if path == self.owner
                    && matches!(arg.ty.as_ref(),syn::Type::Path(t) if ["String","bool","f64"].iter().any(|name|t.path.is_ident(name)))
                {
                    self.found.entry(name.to_owned()).or_insert(None);
                }
            }
        }
    }
}

/// The file named by `path = "..."`.
pub(crate) fn path_value(meta: &Meta) -> Option<String> {
    let Meta::NameValue(pair) = meta else {
        return None;
    };
    let syn::Expr::Lit(syn::ExprLit {
        lit: syn::Lit::Str(s),
        ..
    }) = &pair.value
    else {
        return None;
    };
    pair.path.is_ident("path").then(|| s.value())
}

/// An ordinary child of foo.rs lives under foo/. A path attribute starts beside foo.rs.
pub(crate) fn module_paths(
    m: &syn::ItemMod,
    dir: &Path,
    paths: &Path,
) -> (Option<PathBuf>, PathBuf) {
    let explicit = m
        .attrs
        .iter()
        .find_map(|attr| path_value(&attr.meta))
        .map(|name| paths.join(name));
    let child = dir.join(m.ident.to_string().trim_start_matches("r#"));
    if m.content.is_some() {
        return (None, explicit.unwrap_or(child));
    }
    let (file, sub) = if let Some(path) = explicit {
        let sub = path.parent().unwrap_or(paths).to_owned();
        (path, sub)
    } else {
        let file = child.with_extension("rs");
        (
            if file.is_file() {
                file
            } else {
                child.join("mod.rs")
            },
            child,
        )
    };
    (file.canonicalize().ok().filter(|p| p.is_file()), sub)
}
