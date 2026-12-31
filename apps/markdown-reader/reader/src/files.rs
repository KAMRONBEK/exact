//! The Markdown files under a folder.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// A folder or a file, in the order of the sidebar. A folder comes before what it holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub depth: usize,
    pub folder: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scan {
    pub entries: Vec<Entry>,
    /// The folder holds more than the limit, and the entries leave some out.
    pub partial: bool,
}

/// Folders of installed packages and build output, which can hold thousands of files.
const SKIPPED: &[&str] = &["node_modules", "target", "Pods", "DerivedData", "venv"];

pub fn is_markdown(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        ["md", "markdown", "mdown", "mkd", "mdx"]
            .iter()
            .any(|known| ext.eq_ignore_ascii_case(known))
    })
}

/// Whether a listing of `folder` or a page in it can depend on `path`.
pub fn is_shown(folder: &Path, path: &Path) -> bool {
    let inside = path.strip_prefix(folder).unwrap_or(path);
    !inside
        .iter()
        .any(|part| is_skipped(&part.to_string_lossy()))
}

fn is_skipped(name: &str) -> bool {
    name.starts_with('.') || SKIPPED.contains(&name)
}

/// Lists Markdown files and the folders that lead to them, after reading at most `limit`
/// directory entries. Hidden folders, package folders and links to folders are left out.
pub fn scan(folder: &Path, limit: usize) -> Scan {
    let mut found = Scan::default();
    let mut left = limit;
    walk(folder, 0, &mut left, &mut found);
    found
}

fn walk(folder: &Path, depth: usize, left: &mut usize, found: &mut Scan) {
    let Ok(children) = std::fs::read_dir(folder) else {
        return;
    };
    let (mut files, mut folders) = (Vec::new(), Vec::new());
    for child in children.flatten() {
        if *left == 0 {
            found.partial = true;
            break;
        }
        *left -= 1;
        let name = child.file_name().to_string_lossy().into_owned();
        let Ok(kind) = child.file_type() else {
            continue;
        };
        if name.starts_with('.') || kind.is_dir() && is_skipped(&name) {
            continue;
        }
        let path = child.path();
        if kind.is_dir() {
            folders.push((name, path));
        } else if is_markdown(&path) && path.is_file() {
            files.push((name, path));
        }
    }
    files.sort_by(|a, b| {
        front(&b.0)
            .cmp(&front(&a.0))
            .then_with(|| natural(&a.0, &b.0))
    });
    folders.sort_by(|a, b| natural(&a.0, &b.0));
    let entry = |(name, path), folder| Entry {
        path,
        name,
        depth,
        folder,
    };
    found
        .entries
        .extend(files.into_iter().map(|f| entry(f, false)));
    for child in folders {
        let at = found.entries.len();
        let path = child.1.clone();
        found.entries.push(entry(child, true));
        walk(&path, depth + 1, left, found);
        if found.entries.len() == at + 1 {
            found.entries.pop();
        }
    }
}

fn front(name: &str) -> bool {
    name.to_ascii_lowercase().starts_with("readme.")
}

/// Compares names as Finder does: without case, and `2` before `10`.
fn natural(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a, b);
    loop {
        let (Some(c), Some(d)) = (x.chars().next(), y.chars().next()) else {
            return x.len().cmp(&y.len()).then_with(|| a.cmp(b));
        };
        if c.is_ascii_digit() && d.is_ascii_digit() {
            let (m, n) = (number(&mut x), number(&mut y));
            let order = m.len().cmp(&n.len()).then_with(|| m.cmp(n));
            if order != Ordering::Equal {
                return order;
            }
            continue;
        }
        let order = c.to_lowercase().cmp(d.to_lowercase());
        if order != Ordering::Equal {
            return order;
        }
        x = &x[c.len_utf8()..];
        y = &y[d.len_utf8()..];
    }
}

fn number<'a>(text: &mut &'a str) -> &'a str {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let (digits, rest) = text.split_at(end);
    *text = rest;
    digits.trim_start_matches('0')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_markdown_in_reading_order_and_skips_the_rest() {
        let dir = std::env::temp_dir().join(format!("reader-files-{}", std::process::id()));
        for name in [
            "part 10.md",
            "Part 2.md",
            "README.md",
            "photo.png",
            ".hidden/a.md",
            "node_modules/a.md",
            "guide/deep/one.markdown",
            "pictures/a.png",
        ] {
            let path = dir.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let shown = |scan: &Scan| {
            let rows = scan.entries.iter();
            rows.map(|e| format!("{}{}", "  ".repeat(e.depth), e.name))
                .collect::<Vec<_>>()
        };
        let all = scan(&dir, 1000);
        assert_eq!(
            shown(&all),
            [
                "README.md",
                "Part 2.md",
                "part 10.md",
                "guide",
                "  deep",
                "    one.markdown"
            ]
        );
        assert!(!all.partial);
        assert!(scan(&dir, 3).partial);
        assert_eq!(scan(&dir.join("gone"), 10), Scan::default());
        assert!(is_shown(&dir, &dir.join("guide/a.png")));
        assert!(!is_shown(&dir, &dir.join("node_modules/a.md")));
        assert!(!is_shown(&dir, &dir.join(".git/index")));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
