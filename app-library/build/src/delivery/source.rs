//! Literal file references. Data is a leaf even when its bytes look like source.
use super::*;
use syn::visit::Visit;

pub(super) fn repository(dir: &Path) -> &Path {
    dir.ancestors()
        .find(|p| p.join(".git").exists())
        .unwrap_or(dir)
}

pub(super) fn native(
    folder: &Path,
    lang: Language,
    cfg: &code_config::CodeConfig,
    files: &mut BTreeSet<PathBuf>,
) {
    let repo = repository(folder);
    let mut includes = cfg.includes.clone();
    let mut flags = cfg.flags.iter();
    while let Some(flag) = flags.next() {
        if let Some(dir) = flag
            .strip_prefix("-isystem")
            .or_else(|| flag.strip_prefix("-I"))
        {
            let dir = if dir.is_empty() {
                let Some(next) = flags.next() else { break };
                next
            } else {
                dir
            };
            includes.push(folder.join(dir));
        }
    }
    let mut pending = cfg.sources.clone();
    pending.push(crate::entry_path(folder, lang));
    let mut seen = BTreeSet::new();
    while let Some(path) = pending.pop() {
        let Ok(path) = path.canonicalize() else {
            continue;
        };
        if !seen.insert(path.clone()) {
            continue;
        }
        files.insert(path.clone());
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let here = path.parent().unwrap();
        let mut add = |name: &str, quoted: bool, code: bool| {
            let dirs = quoted
                .then_some(here)
                .into_iter()
                .chain(includes.iter().map(PathBuf::as_path));
            let Some(p) = dirs.map(|dir| dir.join(name)).find(|p| p.is_file()) else {
                return;
            };
            let Ok(p) = p.canonicalize() else { return };
            if lang != Language::Zig && !p.starts_with(repo) {
                return;
            }
            if code {
                pending.push(p);
            } else {
                files.insert(p);
            }
        };
        let mask = crate::code_text::strip(&text, lang, true);
        if lang == Language::Zig {
            for (i, _) in mask.match_indices('@') {
                let tail = &text[i + 1..];
                for call in ["import", "embedFile", "cInclude"] {
                    let Some(path) = tail
                        .strip_prefix(call)
                        .and_then(|s| s.trim_start().strip_prefix('('))
                        .and_then(|s| s.trim_start().strip_prefix('"'))
                    else {
                        continue;
                    };
                    if let Some((name, _)) = path.split_once('"') {
                        if call != "import" || name.ends_with(".zig") {
                            add(name, true, call != "embedFile");
                        }
                    }
                }
            }
        }
        for (i, _) in mask.match_indices('#') {
            let rest = text[i + 1..].trim_start();
            let (code, name) = if let Some(name) = rest.strip_prefix("include") {
                (true, name)
            } else if let Some(name) = rest.strip_prefix("embed") {
                (false, name)
            } else {
                continue;
            };
            let name = name.trim_start();
            if let Some((name, _)) = name.strip_prefix('"').and_then(|s| s.split_once('"')) {
                add(name, true, code);
            } else if let Some((name, _)) = name.strip_prefix('<').and_then(|s| s.split_once('>')) {
                add(name, false, code);
            }
        }
    }
}

pub(super) fn rust(folder: &Path, files: &mut BTreeSet<PathBuf>) {
    let mut pending = vec![(crate::entry_path(folder, Language::Rust), folder.to_owned())];
    let mut seen = BTreeSet::new();
    while let Some((file, modules)) = pending.pop() {
        let Ok(path) = file.canonicalize() else {
            continue;
        };
        if !seen.insert(path.clone()) {
            continue;
        }
        files.insert(path);
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        let here = file.parent().unwrap();
        let mut walk = Rust {
            here,
            modules,
            paths: here.to_owned(),
            pending: &mut pending,
            files,
        };
        if let Ok(tree) = syn::parse_file(&text) {
            walk.visit_file(&tree);
        } else if let Ok(expr) = syn::parse_str(&text) {
            walk.visit_expr(&expr);
        }
    }
}

// include! is relative to the containing file. An ordinary child of foo.rs
// lives under foo/, but a #[path] on that child starts beside foo.rs.
struct Rust<'a> {
    here: &'a Path,
    modules: PathBuf,
    paths: PathBuf,
    pending: &'a mut Vec<(PathBuf, PathBuf)>,
    files: &'a mut BTreeSet<PathBuf>,
}

impl<'ast> Visit<'ast> for Rust<'_> {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        // Each system can have a file of its own. All of them count.
        for attr in item.attrs.iter().filter(|a| a.path().is_ident("cfg_attr")) {
            let metas = attr.parse_args_with(
                syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
            );
            for meta in metas.iter().flatten() {
                if let Some(file) = crate::rust_streams::path_value(meta) {
                    let file = self.paths.join(file);
                    let parent = file.parent().unwrap().to_owned();
                    self.pending.push((file, parent));
                }
            }
        }
        let (file, dir) = crate::rust_streams::module_paths(item, &self.modules, &self.paths);
        if let Some(file) = file {
            self.pending.push((file, dir));
        } else if item.content.is_some() {
            let modules = std::mem::replace(&mut self.modules, dir.clone());
            let paths = std::mem::replace(&mut self.paths, dir);
            syn::visit::visit_item_mod(self, item);
            self.modules = modules;
            self.paths = paths;
        }
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        let name = mac.path.segments.last().unwrap().ident.to_string();
        if matches!(name.as_str(), "include" | "include_str" | "include_bytes") {
            if let Ok(arg) = mac.parse_body::<syn::LitStr>() {
                let path = self.here.join(arg.value());
                if name == "include" {
                    self.pending.push((path, self.modules.clone()));
                } else if let Ok(path) = path.canonicalize() {
                    self.files.insert(path);
                }
            }
        } else if let Ok(args) = mac.parse_body_with(
            syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated,
        ) {
            for arg in &args {
                self.visit_expr(arg);
            }
        } else {
            // cfg_if! and its like hold items in braces.
            let _ = mac.parse_body_with(|input: syn::parse::ParseStream<'_>| {
                while !input.is_empty() {
                    if input.peek(syn::token::Brace) {
                        let items;
                        syn::braced!(items in input);
                        if let Ok(file) = items.parse::<syn::File>() {
                            self.visit_file(&file);
                        }
                    } else {
                        input.step(|c| match c.token_tree() {
                            Some((_, rest)) => Ok(((), rest)),
                            None => Err(c.error("a token")),
                        })?;
                    }
                }
                Ok(())
            });
        }
    }
}
