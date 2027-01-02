//! Locate a native compiler error in the module source the author can edit.
use exact_diag::{ids, Applicability, Diagnostic, Fix, Range};
use std::path::{Component, Path, PathBuf};

/// Swift and Rust report the original source. Android compiles a copy in the
/// package's staging directory, which is gone by the time the builder exits.
fn original(path: &Path) -> Option<PathBuf> {
    if path.extension()? == "kt" {
        let provider = path.parent()?;
        let src = provider.parent()?;
        let stage = src.parent()?.file_name()?.to_str()?;
        if src.ends_with("src") && stage.starts_with(".exact-nv-stage.") {
            let slug = provider.file_name()?.to_str()?.strip_prefix("provider_")?;
            let dir = Path::new("modules").join(slug).join("android");
            return Some(dir.join(path.file_name()?));
        }
    }
    Some(path.to_owned())
}

fn locate(app: &Path, path: &Path, line: usize, column: usize) -> Option<Range> {
    let path = original(path)?;
    let extension = path.extension()?.to_str()?;
    let file = app.join(&path);
    // Keep the app path of a workspace link in diagnostics.
    if path.components().any(|c| c == Component::ParentDir) {
        return None;
    }
    let root;
    let name = if let Ok(path) = file.strip_prefix(app) {
        path
    } else {
        root = app.canonicalize().ok()?;
        file.strip_prefix(root).ok()?
    };
    if !name.starts_with("modules") && (extension != "rs" || name.is_absolute()) {
        return None;
    }
    let text = std::fs::read_to_string(&file).ok()?;
    let start = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .nth(line.checked_sub(1)?)?;
    // Swift counts UTF-8 bytes, Kotlin UTF-16 units and rustc characters.
    let mut offset = start;
    let mut remaining = column.checked_sub(1)?;
    for ch in text[start..].chars().take_while(|c| *c != '\n') {
        if remaining == 0 {
            break;
        }
        let units = match extension {
            "swift" => ch.len_utf8(),
            "kt" => ch.len_utf16(),
            _ => 1,
        };
        remaining = remaining.checked_sub(units)?;
        offset += ch.len_utf8();
    }
    let name = name.to_str()?.replace(std::path::MAIN_SEPARATOR, "/");
    (remaining == 0).then(|| Range::in_text(name, &text, offset, offset))
}

fn position(app: &Path, place: &str) -> Option<Range> {
    let mut parts = place.rsplitn(3, ':');
    let column = parts.next()?.parse().ok()?;
    let line = parts.next()?.parse().ok()?;
    // Build tools can prefix the first line with an output directory or step.
    let file = Path::new(parts.next()?.rsplit(": ").next()?);
    match file.extension()?.to_str()? {
        "swift" | "kt" | "rs" => locate(app, file, line, column),
        _ => None,
    }
}

/// Use the first error in an app source. Other failures keep the caller’s finding.
pub fn module_error<S: Into<String>>(
    app: &Path,
    log: &str,
    argv: impl IntoIterator<Item = S>,
) -> Option<Diagnostic> {
    // Cargo prints the primary location on the line after the error.
    let mut previous = "";
    let mut rust_report = false;
    let mut errors = log.lines().filter_map(|line| {
        let header = std::mem::replace(&mut previous, line);
        if let Some(place) = line.trim_start().strip_prefix("--> ") {
            if !header.starts_with("error[") && !header.starts_with("error: ") {
                return None;
            }
            let range = position(app, place)?;
            if !range.file.starts_with("modules/") {
                return None;
            }
            rust_report = true;
            return Some((range, header));
        }
        let (place, message) = line.split_once(": error: ")?;
        Some((position(app, place)?, message))
    });
    let (range, message) = errors.next()?;
    let line = range.line;
    let remedy = format!("Correct the code at {}:{line} and try again", range.file);
    let mut finding = Diagnostic::new(ids::BUILD_MODULE_ERROR, message)
        .range(range)
        .lost("The module did not compile.")
        .fix(Fix::command(remedy, Applicability::None, argv));
    for (range, message) in errors {
        finding = finding.related(range, message);
    }
    if rust_report {
        eprintln!("{log}");
    }
    Some(finding)
}
