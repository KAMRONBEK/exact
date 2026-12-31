//! Where a link in a document leads.

use crate::{document::slug, is_markdown};
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// An address for the browser or the mail app.
    Web(String),
    /// A heading in the same document.
    Heading(String),
    /// A path that nobody has looked up yet, and a heading in it or an empty string.
    File { path: PathBuf, heading: String },
    /// An address of another kind, which the reader does not open.
    Refused,
}

/// Resolves `href` in the document `from`. A path that starts with `/` counts from the open
/// `folder`, as on a code host, and from the disk's root without one.
pub fn resolve(from: &Path, folder: Option<&Path>, href: &str) -> Target {
    let href = href.trim();
    let scheme = href.split_once(':').map(|(scheme, _)| scheme).filter(|s| {
        s.len() > 1
            && s.starts_with(|c: char| c.is_ascii_alphabetic())
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    });
    let (path, heading) = href.split_once('#').unwrap_or((href, ""));
    let heading = slug(&decode(heading));
    let path = match scheme.map(str::to_ascii_lowercase).as_deref() {
        Some("http" | "https" | "mailto") => return Target::Web(href.to_owned()),
        Some("file") => match path[5..].strip_prefix("//") {
            Some(path) => path.strip_prefix("localhost").unwrap_or(path),
            None => &path[5..],
        },
        Some(_) => return Target::Refused,
        None if href.starts_with("//") => return Target::Web(format!("https:{href}")),
        None => path,
    };
    let path = decode(path.split('?').next().unwrap_or(path));
    if path.is_empty() {
        return match heading.is_empty() {
            true => Target::Refused,
            false => Target::Heading(heading),
        };
    }
    let joined = match path.strip_prefix('/').zip(folder) {
        Some((inside, folder)) if scheme.is_none() && !Path::new(&path).starts_with(folder) => {
            folder.join(inside)
        }
        _ => from.parent().unwrap_or(Path::new("/")).join(&path),
    };
    Target::File {
        path: normal(&joined),
        heading,
    }
}

/// The file that a link to `path` opens: the path itself, the document of that name when the
/// link leaves out `.md`, or the front page of a folder.
pub fn file_at(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path.to_owned());
    }
    if path.is_dir() {
        let mut files: Vec<_> = std::fs::read_dir(path).ok()?.flatten().collect();
        files.sort_by_key(|f| f.file_name());
        return ["readme", "index"].iter().find_map(|front| {
            files.iter().map(|f| f.path()).find(|p| {
                is_markdown(p)
                    && p.file_stem()
                        .is_some_and(|s| s.to_string_lossy().eq_ignore_ascii_case(front))
            })
        });
    }
    let name = path.file_name()?.to_string_lossy().into_owned();
    ["md", "markdown"]
        .iter()
        .map(|ext| path.with_file_name(format!("{name}.{ext}")))
        .find(|p| p.is_file())
}

fn normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            part => out.push(part),
        }
    }
    out
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = |i: usize| bytes.get(i).and_then(|b| (*b as char).to_digit(16));
        match (bytes[at], hex(at + 1), hex(at + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                at += 3;
            }
            (byte, ..) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn go(href: &str) -> Target {
        resolve(Path::new("/notes/a/b.md"), Some(Path::new("/notes")), href)
    }

    fn file(path: &str, heading: &str) -> Target {
        Target::File {
            path: path.into(),
            heading: heading.into(),
        }
    }

    #[test]
    fn a_path_counts_from_the_document_or_the_open_folder() {
        assert_eq!(go("c.md"), file("/notes/a/c.md", ""));
        assert_eq!(
            go("../My%20Plan.md#Next%20Steps"),
            file("/notes/My Plan.md", "next-steps")
        );
        assert_eq!(go("/top.md"), file("/notes/top.md", ""));
        assert_eq!(go("/notes/top.md"), file("/notes/top.md", ""));
        assert_eq!(go("file:///etc/x.md"), file("/etc/x.md", ""));
        assert_eq!(go("100%.md"), file("/notes/a/100%.md", ""));
        let alone = resolve(Path::new("/notes/b.md"), None, "/top.md");
        assert_eq!(alone, file("/top.md", ""));
    }

    #[test]
    fn only_web_and_mail_addresses_leave_the_reader() {
        assert_eq!(
            go("https://a.b/c.md#d"),
            Target::Web("https://a.b/c.md#d".into())
        );
        assert_eq!(go("//a.b"), Target::Web("https://a.b".into()));
        assert_eq!(go("MAILTO:a@b.c"), Target::Web("MAILTO:a@b.c".into()));
        assert_eq!(go("#The End"), Target::Heading("the-end".into()));
        for href in [
            "javascript:alert(1)",
            "vscode://x",
            "data:text/html,x",
            "",
            "#",
        ] {
            assert_eq!(go(href), Target::Refused, "{href}");
        }
    }

    #[test]
    fn a_link_finds_a_front_page_and_a_name_without_its_extension() {
        let dir = std::env::temp_dir().join(format!("reader-links-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("empty")).unwrap();
        for name in ["Index.md", "README.md", "v1.2.md"] {
            std::fs::write(dir.join(name), "").unwrap();
        }
        assert_eq!(file_at(&dir), Some(dir.join("README.md")));
        assert_eq!(file_at(&dir.join("v1.2")), Some(dir.join("v1.2.md")));
        assert_eq!(file_at(&dir.join("empty")), None);
        assert_eq!(file_at(&dir.join("gone.md")), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
