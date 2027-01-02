//! Exports eligible for a test's stream fixture. A module declares its streams
//! in Contract. An app entry declares them in its source language.

use crate::{code_text, direct, Language};
use std::{collections::BTreeSet, fs, path::Path};

pub(crate) fn typed_exports(
    entry: &Path,
    lang: Language,
    target: &str,
) -> Result<Option<direct::ExportDecl>, String> {
    let app = entry.parent().unwrap();
    let decl = match lang {
        Language::Rust => {
            let text =
                fs::read_to_string(entry).map_err(|e| format!("{}: {e}", entry.display()))?;
            direct::rust_exports(&text, Some(app), target)?
        }
        Language::Swift => crate::swift::swift_exports(app, target)?.0,
        Language::Kotlin => crate::kotlin::kotlin_exports(app, target)?.0,
        Language::Cpp => crate::direct_cpp::cpp_exports(app, target)?,
        _ => return Ok(None),
    };
    Ok(Some(decl.for_entry(entry)))
}

pub fn app_streams(app: &Path, target: &str) -> Result<BTreeSet<String>, String> {
    let mut streams = BTreeSet::new();
    for lang in Language::ALL {
        let entry = app.join(lang.file_name());
        if !entry.is_file() {
            continue;
        }
        if let Some(decl) = typed_exports(&entry, lang, target)? {
            streams.extend(
                decl.stream_sources
                    .into_iter()
                    .filter_map(|(name, mode)| mode.map(|_| name)),
            );
            continue;
        }
        let text = fs::read_to_string(&entry).map_err(|e| format!("{}: {e}", entry.display()))?;
        let files = code_text::library_code(&entry, lang, target);
        let code = files
            .iter()
            .filter(|f| f.language == lang)
            .map(|f| f.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        streams.extend(
            lang.sources_in(&text)?
                .into_iter()
                .filter(|name| opens_stream(lang, &code, name)),
        );
    }
    Ok(streams)
}

// The low-level bindings open the stream in the body of the exported function.
// Count only that function's opener, even if a read and a stream share a file.
fn opens_stream(lang: Language, code: &str, name: &str) -> bool {
    code.match_indices(name).any(|(offset, _)| {
        if offset > 0 && code_text::is_ident_byte(code.as_bytes()[offset - 1]) {
            return false;
        }
        let Some(args) = code[offset + name.len()..].trim_start().strip_prefix('(') else {
            return false;
        };
        let Some((_, tail)) = args.split_once(')') else {
            return false;
        };
        if lang == Language::Laser {
            return tail
                .lines()
                .skip(1)
                .take_while(|s| s.is_empty() || s.starts_with(char::is_whitespace))
                .any(|s| s.contains("stream_open_"));
        }
        let Some((head, body)) = tail.split_once('{') else {
            return false;
        };
        if head.contains([';', '}']) {
            return false;
        }
        let body = if lang == Language::Blood && head.contains("needs") {
            let Some((_, body)) = body.split_once('{') else {
                return false;
            };
            body
        } else {
            body
        };
        let mut depth = 1;
        for (i, c) in body.char_indices() {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => continue,
            }
            if depth == 0 {
                let body = &body[..i];
                return match lang {
                    Language::Zig => body.contains(".stream.open"),
                    Language::Blood => body.contains(".stream_open_"),
                    _ => body.contains("exact_stream_open"),
                };
            }
        }
        false
    })
}
