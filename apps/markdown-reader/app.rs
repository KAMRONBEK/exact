//! Markdown Reader's app code: opens files and folders, prepares a document for the list, and
//! tells the page when something on disk changes.

#![deny(warnings)]

use exact_app::files::{self, PickOptions, Watcher};
use exact_app::{blocking, Error, State};
use exact_types::{Block, Cell, Doc, FileRow, Files, Heading, Place, Span};
use markdown_reader_core as reader;
use std::cell::RefCell;
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

exact_app::export!(App: start, choose, reopen, guide, follow, listing, document, changes);

/// The macOS host keeps `app:/cache/` in a folder named after the app's ID.
const CACHE: &str = "com.exact.markdown-reader/cache";
/// How many directory entries one listing reads.
const SCAN_LIMIT: usize = 200_000;
/// One update of a page can visit 65,536 list items.
const ROW_LIMIT: usize = 40_000;

#[derive(Default)]
struct App {
    scan: State<Option<(String, f64, reader::Scan)>>,
    watch: RefCell<Option<(PathBuf, Watcher)>>,
}

impl App {
    /// Opens the path after `--open` on the command line, or what was open when the app quit.
    async fn start(&self, folder: String, file: String) -> Result<Place, Error> {
        let mut arguments = std::env::args_os()
            .skip_while(|word| word != "--open")
            .skip(1);
        let argument = arguments.next().map(PathBuf::from);
        let argument = argument.filter(|path| is_document(path) || path.is_dir());
        if let Some(path) = argument {
            return Ok(open(&std::path::absolute(&path).unwrap_or(path)));
        }
        let inside = Path::new(&folder).is_dir();
        let folder = if inside { folder } else { String::new() };
        if is_document(Path::new(&file)) {
            return Ok(place(&folder, Path::new(&file)));
        }
        match inside {
            true => Ok(open(Path::new(&folder))),
            false => Ok(nothing("")),
        }
    }

    async fn choose(&self, folder: bool) -> Result<Place, Error> {
        let types = ["md", "markdown", "mdown", "mkd", "mdx"];
        let picked = files::pick(&PickOptions {
            directory: folder,
            types: if folder {
                vec![]
            } else {
                types.map(Into::into).into()
            },
            ..PickOptions::default()
        })
        .await;
        let path = match picked {
            Ok(items) => items.into_iter().next().and_then(|item| item.path),
            Err(error) if error.code == "E_CANCELLED" => None,
            Err(error) => return Err(error),
        };
        Ok(path.map_or_else(|| nothing(""), |path| open(&path)))
    }

    async fn reopen(&self, path: String) -> Result<Place, Error> {
        Ok(match Path::new(&path) {
            path if path.exists() => open(path),
            path => nothing(&format!("{} is no longer there.", name(path))),
        })
    }

    /// Opens the documents that come with the app.
    async fn guide(&self) -> Result<Place, Error> {
        let assets = files::dirs().await?.assets;
        let folder = assets.map(|assets| assets.join("guide"));
        Ok(folder.map_or_else(|| nothing("The guide is missing."), |f| open(&f)))
    }

    async fn follow(&self, folder: String, file: String, href: String) -> Result<Place, Error> {
        let root = (!folder.is_empty()).then(|| Path::new(&folder));
        let (path, heading) = match reader::resolve(Path::new(&file), root, &href) {
            reader::Target::Web(url) => return Ok(Place { url, ..nothing("") }),
            reader::Target::Heading(heading) => (PathBuf::from(&file), heading),
            reader::Target::File { path, heading } => (path, heading),
            reader::Target::Refused => {
                return Ok(nothing(&format!("The reader does not open {href}.")))
            }
        };
        let Some(found) = reader::file_at(&path) else {
            return Ok(nothing(&format!("{} was not found.", name(&path))));
        };
        if !reader::is_markdown(&found) {
            // Finder shows the file. Opening it could run a program that the document names.
            let shown = std::process::Command::new("/usr/bin/open")
                .arg("-R")
                .arg(&found)
                .status();
            return match shown {
                Ok(status) if status.success() => Ok(nothing("")),
                _ => Ok(nothing(&format!("{} cannot be shown.", name(&found)))),
            };
        }
        Ok(Place {
            heading,
            ..place(&folder, &found)
        })
    }

    async fn listing(
        &self,
        folder: String,
        query: String,
        open: Vec<String>,
        revision: f64,
    ) -> Result<Files, Error> {
        let known = |scan: &Option<(String, f64, reader::Scan)>| {
            scan.as_ref()
                .is_some_and(|s| s.0 == folder && s.1 == revision)
        };
        if !self.scan.with(known) {
            let root = PathBuf::from(&folder);
            let scan = blocking(move || reader::scan(&root, SCAN_LIMIT)).await?;
            self.scan.set(Some((folder.clone(), revision, scan)));
        }
        Ok(self.scan.with(|scan| match scan {
            Some((_, _, scan)) => rows(scan, Path::new(&folder), &query, &open),
            None => rows(&reader::Scan::default(), Path::new(&folder), &query, &open),
        }))
    }

    /// `revision` changes when the file does, so that the page asks again.
    async fn document(&self, folder: String, file: String, _revision: f64) -> Result<Doc, Error> {
        let caches = files::dirs().await?.caches;
        blocking(move || read(&folder, &file, &caches)).await?
    }

    /// Answers once a file under the open folder changes, or beside the open file.
    async fn changes(&self, folder: String, file: String) -> Result<bool, Error> {
        let (root, recursive) = match folder.is_empty() {
            true => (Path::new(&file).parent().unwrap_or(Path::new("/")), false),
            false => (Path::new(&folder), true),
        };
        // The watcher of the last call has kept the changes since then.
        let kept = self.watch.take().filter(|(path, _)| path == root);
        let mut watcher = match kept {
            Some((_, watcher)) => watcher,
            None => files::watch(root, recursive).await?,
        };
        loop {
            let Some(change) = watcher.next().await else {
                return Err(Error::code("E_WATCH", "The folder is no longer watched."));
            };
            if reader::is_shown(root, &change.path) {
                break;
            }
        }
        // An editor can write a file in several steps.
        exact_app::sleep(Duration::from_millis(60)).await;
        self.watch.replace(Some((root.to_owned(), watcher)));
        Ok(true)
    }
}

fn is_document(path: &Path) -> bool {
    reader::is_markdown(path) && path.is_file()
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn name(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| text(path), |name| name.to_string_lossy().into_owned())
}

/// A folder opens at its front page, or at the first document directly in it.
fn open(path: &Path) -> Place {
    if !path.is_dir() {
        return Place {
            opened: text(path),
            ..place("", path)
        };
    }
    let front = reader::file_at(path).or_else(|| {
        let first = reader::scan(path, SCAN_LIMIT).entries;
        first.into_iter().find(|e| !e.folder).map(|e| e.path)
    });
    let folder = text(path);
    Place {
        opened: folder.clone(),
        ..match front {
            Some(file) => place(&folder, &file),
            None => Place {
                moved: true,
                folder,
                ..nothing("")
            },
        }
    }
}

fn place(folder: &str, file: &Path) -> Place {
    let parents = file
        .ancestors()
        .skip(1)
        .take_while(|p| !folder.is_empty() && p.starts_with(folder) && *p != Path::new(folder))
        .take(32);
    Place {
        moved: true,
        folder: folder.into(),
        file: text(file),
        parents: parents.map(text).collect(),
        ..nothing("")
    }
}

/// A place that leaves the reader where it is, with a message or none.
fn nothing(note: &str) -> Place {
    Place {
        moved: false,
        folder: String::new(),
        file: String::new(),
        heading: String::new(),
        parents: Vec::new(),
        opened: String::new(),
        url: String::new(),
        note: note.into(),
    }
}

fn rows(scan: &reader::Scan, folder: &Path, query: &str, open: &[String]) -> Files {
    let query = query.trim().to_lowercase();
    let open: HashSet<&Path> = open.iter().map(Path::new).collect();
    let is_open = |path: &Path| open.contains(path);
    let shown = scan.entries.iter().filter(|entry| match query.is_empty() {
        false => !entry.folder && entry.name.to_lowercase().contains(&query),
        true => entry
            .path
            .ancestors()
            .skip(1)
            .take(entry.depth)
            .all(is_open),
    });
    let rows = shown.take(ROW_LIMIT).map(|entry| FileRow {
        file: text(&entry.path),
        name: entry.name.clone(),
        // A match says which folder it is in, since the tree around it is gone.
        place: match entry
            .path
            .parent()
            .and_then(|p| p.strip_prefix(folder).ok())
        {
            Some(parent) if !query.is_empty() => text(parent),
            _ => String::new(),
        },
        depth: if query.is_empty() {
            entry.depth as f64
        } else {
            0.0
        },
        folder: entry.folder,
        open: is_open(&entry.path),
    });
    Files {
        rows: rows.collect(),
        count: scan.entries.iter().filter(|e| !e.folder).count() as f64,
        partial: scan.partial,
    }
}

fn read(folder: &str, file: &str, caches: &Path) -> Result<Doc, Error> {
    let path = Path::new(file);
    let source = std::fs::read(path)
        .map_err(|error| Error::code("E_READ", format!("{}: {error}", name(path))))?;
    let source = String::from_utf8_lossy(&source);
    let doc = reader::parse(source.trim_start_matches('\u{feff}'));
    let headings = doc.blocks.iter().enumerate();
    let headings = headings.filter(|(_, b)| b.kind == "heading" && b.level <= 3);
    let headings = headings.take(400).map(|(at, b)| Heading {
        id: row_id(at),
        level: b.level as f64,
        title: doc.spans[b.from..b.to].iter().map(|s| &*s.text).collect(),
    });
    let headings = headings.collect();
    let partial = doc.blocks.len() > ROW_LIMIT;
    let (spans, cells) = (&doc.spans, &doc.cells);
    let blocks = doc.blocks.into_iter().take(ROW_LIMIT).enumerate();
    let blocks = blocks.map(|(at, b)| {
        let picture = match b.kind {
            "image" => picture(&b.source, folder, path, caches),
            _ => Picture::default(),
        };
        let (spans, cells) = match b.kind {
            "row" => (&[][..], &cells[b.from..b.to]),
            _ => (&spans[b.from..b.to], &[][..]),
        };
        Block {
            spans: spans.iter().map(span).collect(),
            cells: cells.iter().map(|c| cell(c, &doc.spans)).collect(),
            ..block(at, b, picture)
        }
    });
    Ok(Doc {
        file: file.into(),
        title: if doc.title.is_empty() {
            name(path)
        } else {
            doc.title
        },
        partial,
        headings,
        blocks: blocks.collect(),
    })
}

fn row_id(at: usize) -> String {
    format!("r{at}")
}

fn block(at: usize, b: reader::Block, picture: Picture) -> Block {
    Block {
        id: row_id(at),
        kind: b.kind.into(),
        level: b.level as f64,
        indent: b.indent as f64,
        quote: b.quote as f64,
        callout: b.callout.into(),
        marker: b.marker,
        task: b.task.into(),
        spans: Vec::new(),
        cells: Vec::new(),
        alt: match b.alt.is_empty() {
            true if b.kind == "image" => name(Path::new(&b.source)),
            _ => b.alt,
        },
        href: match b.href.is_empty() {
            true if picture.source.is_empty() => b.source,
            _ => b.href,
        },
        source: picture.source,
        width: if b.width > 0.0 {
            b.width
        } else {
            picture.width
        },
        ratio: picture.ratio,
        language: b.language,
        longest: b.longest as f64,
        anchor: b.anchor,
        gap: b.gap,
        inner: b.inner,
    }
}

fn span(s: &reader::Span) -> Span {
    Span {
        text: s.text.clone(),
        href: s.href.clone(),
        tone: s.tone.into(),
        bold: s.bold,
        italic: s.italic,
        code: s.code,
        strike: s.strike,
    }
}

fn cell(c: &reader::Cell, spans: &[reader::Span]) -> Cell {
    Cell {
        spans: spans[c.from..c.to].iter().map(span).collect(),
        align: c.align.into(),
        word: c.word as f64,
        weight: c.weight as f64,
    }
}

/// What an `image` can show. Without a `source`, the page names the picture and links to it.
#[derive(Default)]
struct Picture {
    source: String,
    width: f64,
    ratio: f64,
}

fn picture(source: &str, folder: &str, file: &Path, caches: &Path) -> Picture {
    let root = (!folder.is_empty()).then(|| Path::new(folder));
    let path = match reader::resolve(file, root, source) {
        // The host draws no SVG, which most badges are.
        reader::Target::Web(url) if url.starts_with("https:") && !is_drawing(&url) => {
            return Picture {
                source: url,
                ..Picture::default()
            }
        }
        reader::Target::File { path, .. } if !is_drawing(&text(&path)) => path,
        _ => return Picture::default(),
    };
    let Some(source) = share(&path, caches) else {
        return Picture::default();
    };
    match imagesize::size(&path) {
        Ok(size) if size.width > 0 && size.height > 0 => Picture {
            source,
            width: size.width as f64,
            ratio: size.width as f64 / size.height as f64,
        },
        _ => Picture::default(),
    }
}

fn is_drawing(address: &str) -> bool {
    let path = address.split(['?', '#']).next().unwrap_or(address);
    let host = path.split('/').nth(2).unwrap_or("");
    path.to_ascii_lowercase().ends_with(".svg") || host == "img.shields.io"
}

/// The page shows only pictures in the app's own folders, so this puts a link to the file there.
/// The name changes with the file, because the host keeps the pictures it has decoded.
fn share(path: &Path, caches: &Path) -> Option<String> {
    let info = std::fs::metadata(path).ok().filter(|info| info.is_file())?;
    let modified = info.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    let mut hash = DefaultHasher::new();
    (path, modified, info.len()).hash(&mut hash);
    let name = format!("{:016x}", hash.finish());
    let folder = caches.join(CACHE).join("pictures");
    let shared = folder.join(&name);
    if !shared.exists() {
        std::fs::create_dir_all(&folder).ok()?;
        std::fs::hard_link(path.canonicalize().ok()?, &shared)
            .or_else(|_| std::fs::copy(path, &shared).map(|_| ()))
            .ok()?;
    }
    Some(format!("app:/cache/pictures/{name}"))
}
