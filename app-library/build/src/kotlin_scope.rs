//! The SDK is shared. Each module owns its entry, generated bindings and
//! default-package declarations, even when two libraries use the same names.
use crate::{provider_package, write_changed};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(super) fn namespace(app: &Path) -> Option<String> {
    let name = provider_package(&app.join("app.kt"))?;
    let (scope, slug) = name.split_once('/')?;
    let slug = slug.replace('_', "_u").replace('-', "_h");
    Some(format!(
        "exact.module.{}.m_{slug}",
        scope.trim_start_matches('@')
    ))
}

pub(super) fn generated(app: &Path, source: String) -> String {
    match namespace(app) {
        Some(package) => rewrite(&package, &source),
        None => source,
    }
}

pub(super) struct Sources {
    pub paths: Vec<PathBuf>,
    originals: Vec<PathBuf>,
}

impl Sources {
    pub fn diagnostic(&self, mut message: String) -> String {
        let cwd = std::env::current_dir().ok();
        for (copy, file) in self.paths.iter().zip(&self.originals) {
            let original = file.to_string_lossy();
            let path = copy.to_string_lossy();
            message = message.replace(path.as_ref(), &original);
            let portable = path.replace('\\', "/");
            message = message.replace(&portable, &original);
            message = message.replace(&portable.replace(' ', "%20"), &original);
            if let Some(relative) = cwd.as_ref().and_then(|dir| copy.strip_prefix(dir).ok()) {
                message = message.replace(relative.to_string_lossy().as_ref(), &original);
            }
        }
        message
    }
}

pub(super) fn sources(app: &Path, work: &Path, sources: &[PathBuf]) -> Result<Sources, String> {
    let Some(package) = namespace(app) else {
        return Ok(Sources {
            paths: sources.to_vec(),
            originals: Vec::new(),
        });
    };
    let paths = sources
        .iter()
        .enumerate()
        .map(|(i, file)| {
            let dir = work.join("scoped").join(i.to_string());
            fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            let dest = crate::c::msvc_path(&dir.join(file.file_name().unwrap()));
            let text = fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
            write_changed(&dest, &rewrite(&package, &text))?;
            Ok(dest)
        })
        .collect::<Result<_, String>>()?;
    Ok(Sources {
        paths,
        originals: sources.to_vec(),
    })
}

fn rewrite(package: &str, source: &str) -> String {
    let code = crate::code_text::kotlin_mask(source);
    let mut output = source.to_owned();
    let mut start = 0;
    let mut depth = 0;
    // Kotlin file annotations precede the package directive and may span lines.
    for line in code.split_inclusive('\n') {
        let line_start = line.trim_start();
        if depth == 0 && !line_start.is_empty() && !line_start.starts_with("@file:") {
            break;
        }
        for b in line.bytes() {
            match b {
                b'(' | b'[' => depth += 1,
                b')' | b']' => depth -= 1,
                _ => {}
            }
        }
        start += line.len();
    }
    for (at, _) in code.rmatch_indices("exact.") {
        if at > 0 && code[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '.') {
            continue;
        }
        let tail = &code[at + 6..];
        if ["types", "packages"].iter().any(|name| {
            tail.strip_prefix(name)
                .is_some_and(|s| !s.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
        }) {
            output.replace_range(at..at + 5, package);
        }
    }
    if !code[start..].trim_start().starts_with("package ") {
        output.insert_str(start, &format!("package {package}; "));
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_preserves_file_annotations_comments_and_literals() {
        let header = "/* import exact.types.* */\n@file:Suppress(\n    \"UNUSED\"\n)\n";
        let body = "val name = \"exact.types.Card\"\n";
        let source = format!(
            "{header}import exact.app.*\nimport exact.types.Card\nimport exact.packages.*\n{body}"
        );
        assert_eq!(
            rewrite("exact.module.local.deck", &source),
            format!("{header}package exact.module.local.deck; import exact.app.*\nimport exact.module.local.deck.types.Card\nimport exact.module.local.deck.packages.*\n{body}")
        );
    }
}
