//! The text of an app's compiled code, as the build reads it to learn what the code uses: the
//! entry files, the files beside them and the files that these include, without comments and
//! strings, and with the names that the code gave to the kit's modules written out.

use crate::{providers, Host, Language};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

pub(crate) struct CodeText {
    pub folder: PathBuf,
    pub language: Language,
    pub text: String,
}

/// One text for each language that the app has code in. C and C++ files beside another language
/// form a text of their own.
pub(crate) fn compiled_code(
    app: &Path,
    host: Host,
    manifest: Option<&serde_json::Value>,
) -> Vec<CodeText> {
    providers::detect_in(app, host, manifest)
        .unwrap_or_default()
        .into_iter()
        .flat_map(|(language, entry)| {
            library_code(&entry, language, crate::delivery::config_target(host))
        })
        .collect()
}

pub(crate) fn library_code(entry: &Path, language: Language, target: &str) -> Vec<CodeText> {
    let folder = entry.parent().unwrap_or(Path::new("."));
    let mut files = Files::new(folder);
    files.add(entry, language);
    files.add_folder(folder, language);
    for key in language_keys(language) {
        files.add_listed(key, language, target);
    }
    files.read_all()
}

/// C++ declarations visible through the entry file and configured sources.
pub(crate) fn cpp_files(app: &Path, cfg: crate::code_config::CodeConfig) -> Vec<(PathBuf, String)> {
    let mut files = Files::new(app);
    files.includes = cfg.includes;
    for source in cfg.sources {
        files.add(&source, Language::Cpp);
    }
    files.add(&app.join("app.cpp"), Language::Cpp);
    std::iter::from_fn(|| files.next_file())
        .map(|(path, _, raw)| (path, raw))
        .collect()
}

fn language_keys(language: Language) -> &'static [&'static str] {
    match language {
        Language::C | Language::Cpp => &["c", "cpp"],
        Language::Zig => &["zig"],
        Language::Laser => &["laser"],
        Language::Blood => &["blood"],
        Language::Swift => &["swift"],
        Language::Kotlin => &["kotlin"],
        Language::Rust => &[],
    }
}

pub(crate) fn extensions(language: Language) -> &'static [&'static str] {
    match language {
        Language::Rust => &["rs"],
        Language::C | Language::Cpp => &["c", "h", "cc", "cpp", "hpp", "hh", "hxx"],
        Language::Zig => &["zig"],
        Language::Laser => &["lsr"],
        Language::Blood => &["blood"],
        Language::Swift => &["swift"],
        Language::Kotlin => &["kt"],
    }
}

struct Files<'a> {
    app: &'a Path,
    includes: Vec<PathBuf>,
    seen: BTreeSet<PathBuf>,
    left: Vec<(PathBuf, Language)>,
}

impl<'a> Files<'a> {
    fn new(app: &'a Path) -> Self {
        Self {
            app,
            includes: Vec::new(),
            seen: BTreeSet::new(),
            left: Vec::new(),
        }
    }

    /// Takes one file. A C file is read as C, whichever language's list names it.
    fn add(&mut self, path: &Path, language: Language) {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let generated = ["exact_types.", "exact_entry.", "exact_packages."]
            .iter()
            .any(|start| name.starts_with(start));
        let Ok(path) = path.canonicalize() else {
            return;
        };
        if generated || !path.is_file() || !self.seen.insert(path.clone()) {
            return;
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let language = if extensions(language).contains(&ext) {
            language
        } else if ext == "c" || ext == "h" {
            Language::C
        } else if extensions(Language::Cpp).contains(&ext) {
            Language::Cpp
        } else {
            return;
        };
        self.left.push((path, language));
    }

    /// The files of `language` in the app's folder and, where its compiler takes folders, in
    /// `src/`. Code in any other folder counts once a file includes it.
    fn add_folder(&mut self, dir: &Path, language: Language) {
        let flat = matches!(language, Language::Swift | Language::Kotlin);
        let mut paths: Vec<_> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .collect();
        paths.sort();
        for path in paths {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if path.is_dir() {
                let skipped = matches!(name, "target" | ".exact" | "node_modules" | ".git");
                if !flat && !skipped && (dir != self.app || name == "src") {
                    self.add_folder(&path, language);
                }
                continue;
            }
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            let other = language == Language::Rust
                && dir == self.app
                && matches!(name, "build.rs" | "store.rs");
            if extensions(language).contains(&ext) && !other {
                self.add(&path, language);
            }
        }
    }

    /// The files and include folders under `code.<key>` in `app.json`.
    fn add_listed(&mut self, key: &str, language: Language, target: &str) {
        let Some(manifest) = fs::read_to_string(crate::code_config::manifest_path(self.app))
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        else {
            return;
        };
        let common = &manifest["code"][key];
        let host = crate::code_config::target_host_key(target).map(|h| &common[h]);
        for config in std::iter::once(common).chain(host) {
            let listed = |name: &str| {
                config[name]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|entry| entry.as_str())
                    .map(|entry| self.app.join(entry))
                    .collect::<Vec<_>>()
            };
            self.includes.extend(listed("includes"));
            for path in listed("sources") {
                self.add(&path, language);
            }
        }
    }

    fn next_file(&mut self) -> Option<(PathBuf, Language, String)> {
        while let Some((path, language)) = self.left.pop() {
            let Ok(raw) = fs::read_to_string(&path) else {
                continue;
            };
            for file in self.included(&path, &raw, language) {
                self.add(&file, language);
            }
            return Some((path, language, raw));
        }
        None
    }

    fn read_all(mut self) -> Vec<CodeText> {
        let mut out: Vec<CodeText> = Vec::new();
        while let Some((_, language, raw)) = self.next_file() {
            let text = plain_text(&raw, language);
            match out.iter_mut().find(|code| code.language == language) {
                Some(code) => {
                    code.text.push('\n');
                    code.text.push_str(&text);
                }
                None => out.push(CodeText {
                    folder: self.app.to_owned(),
                    language,
                    text,
                }),
            }
        }
        for code in &mut out {
            code.text = with_full_names(&code.text, code.language);
        }
        out
    }

    /// Where the files that `raw` includes may be. `add` leaves out those that do not exist.
    fn included(&self, path: &Path, raw: &str, language: Language) -> Vec<PathBuf> {
        let here = path.parent().unwrap_or(self.app);
        let lines = raw.lines().map(str::trim_start);
        match language {
            Language::C | Language::Cpp => lines
                .filter_map(|line| line.strip_prefix('#')?.trim_start().strip_prefix("include"))
                .filter_map(|rest| rest.split(['"', '<', '>']).nth(1))
                .flat_map(|name| {
                    [here, self.app]
                        .into_iter()
                        .chain(self.includes.iter().map(PathBuf::as_path))
                        .map(|dir| dir.join(name))
                        .collect::<Vec<_>>()
                })
                .collect(),
            Language::Zig => lines
                .filter(|line| !line.starts_with("//"))
                .flat_map(|line| line.split("@import(").skip(1))
                .filter_map(|rest| rest.split('"').nth(1))
                .filter(|name| name.ends_with(".zig"))
                .map(|name| here.join(name))
                .collect(),
            Language::Rust => {
                // `mod x;` in `app.rs` is beside it; in `net.rs` it is in `net/`.
                let inner = here.join(path.file_stem().unwrap_or_default());
                let mut out = Vec::new();
                let mut at = None;
                for line in lines {
                    if let Some(rest) = line.strip_prefix("#[path") {
                        at = rest.split('"').nth(1).map(|name| here.join(name));
                        continue;
                    }
                    let Some(name) = rust_module(line) else {
                        continue;
                    };
                    match at.take() {
                        Some(path) => out.push(path),
                        None => {
                            for dir in [here, &inner] {
                                out.push(dir.join(format!("{name}.rs")));
                                out.push(dir.join(name).join("mod.rs"));
                            }
                        }
                    }
                }
                out
            }
            _ => Vec::new(),
        }
    }
}

/// The name in `mod name;`, with any visibility before it.
fn rust_module(line: &str) -> Option<&str> {
    let line = match line.strip_prefix("pub") {
        Some(rest) if rest.starts_with('(') => rest.split_once(')')?.1,
        Some(rest) => rest,
        None => line,
    };
    let name = line.trim_start().strip_prefix("mod ")?.trim_start();
    let end = name.bytes().take_while(|&b| is_ident_byte(b)).count();
    let declares = name[end..].trim_start().starts_with(';');
    (end > 0 && declares).then_some(&name[..end])
}

/// Writes out the names that the code gave to the kit's modules.
fn with_full_names(text: &str, language: Language) -> String {
    let mut text = text.to_owned();
    let lines: Vec<String> = text.lines().map(|line| line.trim().to_owned()).collect();
    match language {
        Language::C | Language::Cpp => {
            for line in &lines {
                // namespace pk = exact::packages;
                let Some((name, full)) = line
                    .strip_prefix("namespace ")
                    .and_then(|rest| rest.split_once('='))
                else {
                    continue;
                };
                let full = full.trim().trim_end_matches(';').trim();
                if full == "exact" || full.starts_with("exact::") {
                    text = rename(&text, &format!("{}::", name.trim()), &format!("{full}::"));
                }
            }
        }
        Language::Zig => {
            for line in &lines {
                // const ex = @import("exact_app"); `plain_text` has already put `exact` there.
                let Some((name, full)) = line
                    .trim_start_matches("pub ")
                    .strip_prefix("const ")
                    .and_then(|rest| rest.split_once('='))
                else {
                    continue;
                };
                let (name, full) = (name.trim(), full.trim().trim_end_matches(';').trim());
                if matches!(full, "exact" | "exact_packages") && name != full {
                    text = rename(&text, &format!("{name}."), &format!("{full}."));
                }
            }
            for module in ["exact.services.", "exact.net."] {
                text = rename(&text, module, "exact.");
            }
        }
        Language::Laser => {
            for line in &lines {
                // `use exact_app as ex` puts `ex_` before every name.
                let words: Vec<&str> = line.split_whitespace().collect();
                if let ["use", "exact_app" | "exact_packages", "as", name, ..] = words[..] {
                    text = rename(&text, &format!("{name}_"), "");
                }
            }
        }
        _ => {}
    }
    text
}

/// Replaces `from` wherever a name starts with it.
fn rename(text: &str, from: &str, to: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for (at, _) in text.match_indices(from) {
        let before = text[..at].bytes().next_back();
        if at >= done && !before.is_some_and(|b| is_ident_byte(b) || b == b'.') {
            out.push_str(&text[done..at]);
            out.push_str(to);
            done = at + from.len();
        }
    }
    out.push_str(&text[done..]);
    out
}

fn plain_text(raw: &str, language: Language) -> String {
    if language == Language::Zig {
        let raw = raw
            .replace("@import(\"exact_app\")", "exact")
            .replace("@import(\"exact_packages\")", "exact_packages");
        return strip_comments_and_strings(&raw, language);
    }
    strip_comments_and_strings(raw, language)
}

pub(crate) fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// `source` with a space for each comment and string.
pub(crate) fn strip_comments_and_strings(source: &str, language: Language) -> String {
    strip(source, language, false)
}

/// Keep byte offsets so a package rewrite can edit just the code in the original file.
pub(crate) fn kotlin_mask(source: &str) -> String {
    strip(source, Language::Kotlin, true)
}

pub(crate) fn strip(source: &str, language: Language, preserve_offsets: bool) -> String {
    let nested = !matches!(language, Language::C | Language::Cpp | Language::Zig);
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    while i < bytes.len() {
        if preserve_offsets {
            out.extend(std::iter::repeat_n(' ', i - out.len()));
        }
        let rest = &bytes[i..];
        if rest.starts_with(b"//") || (language == Language::Zig && rest.starts_with(br"\\")) {
            i += rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len());
            continue;
        }
        if rest.starts_with(b"/*") {
            i += 2;
            let mut depth = 1usize;
            while i + 1 < bytes.len() && depth > 0 {
                if nested && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                    depth += 1;
                    i += 2;
                } else if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                } else {
                    if bytes[i] == b'\n' {
                        out.push('\n');
                    }
                    i += 1;
                }
            }
            out.push(' ');
            continue;
        }
        if let Some(length) = raw_string(source, i, language) {
            out.extend(source[i..i + length].matches('\n').map(|_| '\n'));
            out.push(' ');
            i += length;
            continue;
        }
        // Swift and Kotlin: """ ... """
        if rest.starts_with(b"\"\"\"") {
            i += 3;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                } else if bytes[i..].starts_with(b"\"\"\"") {
                    i += 3;
                    break;
                } else {
                    i += 1;
                }
            }
            out.push(' ');
            continue;
        }
        if bytes[i] == b'"' {
            i = after_string(bytes, i);
            out.push(' ');
            continue;
        }
        // 'x' and '\n', but not a Rust lifetime.
        if bytes[i] == b'\'' {
            if i + 2 < bytes.len() && bytes[i + 1] != b'\\' && bytes[i + 2] == b'\'' {
                out.push(' ');
                i += 3;
                continue;
            }
            if i + 3 < bytes.len() && bytes[i + 1] == b'\\' && bytes[i + 3] == b'\'' {
                out.push(' ');
                i += 4;
                continue;
            }
        }
        let ch = source[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    if preserve_offsets {
        out.extend(std::iter::repeat_n(' ', source.len() - out.len()));
    }
    out
}

/// The index after the string that starts at `i`.
fn after_string(bytes: &[u8], mut i: usize) -> usize {
    i += 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if i + 1 < bytes.len() => i += 2,
            b'"' => return i + 1,
            _ => i += 1,
        }
    }
    i
}

/// The length of the raw string at `i`: `r#"..."#` in Rust, `R"x(...)x"` in C++.
fn raw_string(source: &str, i: usize, language: Language) -> Option<usize> {
    let bytes = source.as_bytes();
    let (letter, prefixes): (u8, &[u8]) = match language {
        Language::C | Language::Cpp => (b'R', b"LuU8"),
        _ => (b'r', b"bc"),
    };
    if bytes[i] != letter {
        return None;
    }
    let start = bytes[..i]
        .iter()
        .rposition(|b| !prefixes.contains(b))
        .map_or(0, |at| at + 1);
    if start > 0 && is_ident_byte(bytes[start - 1]) {
        return None;
    }
    let rest = &source[i + 1..];
    let (open, end) = if letter == b'R' {
        let (delimiter, _) = rest.strip_prefix('"')?.split_once('(')?;
        (delimiter.len() + 2, format!("){delimiter}\""))
    } else {
        let hashes = rest.bytes().take_while(|&b| b == b'#').count();
        rest[hashes..].strip_prefix('"')?;
        (hashes + 1, format!("\"{}", "#".repeat(hashes)))
    };
    let length = rest[open..]
        .find(&end)
        .map_or(rest.len(), |at| open + at + end.len());
    Some(1 + length)
}
