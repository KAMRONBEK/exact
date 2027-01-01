//! The shell filters by extension, including when the input names a media type.
use exact_schema::control::file_filter;

// Include common formats even on machines without an associated program.
const TYPES: &[(&str, &str)] = &[
    ("image/jpeg", "jpg jpeg jpe jfif"),
    ("image/png", "png"),
    ("image/gif", "gif"),
    ("image/bmp", "bmp"),
    ("image/webp", "webp"),
    ("image/svg+xml", "svg"),
    ("image/tiff", "tif tiff"),
    ("image/avif", "avif"),
    ("image/heic", "heic"),
    ("image/heif", "heif"),
    ("image/x-icon", "ico"),
    ("audio/mpeg", "mp3"),
    ("audio/mp4", "m4a mp4"),
    ("audio/wav", "wav"),
    ("audio/flac", "flac"),
    ("audio/aac", "aac"),
    ("audio/ogg", "ogg oga"),
    ("audio/webm", "weba webm"),
    ("video/mp4", "mp4 m4v"),
    ("video/quicktime", "mov"),
    ("video/webm", "webm"),
    ("video/mpeg", "mpeg mpg"),
    ("video/x-msvideo", "avi"),
    ("video/x-matroska", "mkv"),
    ("video/ogg", "ogv"),
    ("text/plain", "txt"),
    ("text/csv", "csv"),
    ("text/html", "html htm"),
    ("application/pdf", "pdf"),
    ("application/zip", "zip"),
    ("application/epub+zip", "epub"),
    ("application/json", "json"),
];

pub(super) fn mime(name: &str) -> String {
    mime_with(name, registered)
}

fn mime_with(name: &str, lookup: impl Fn(&str, &str) -> Option<String>) -> String {
    if let Some((_, ext)) = name.rsplit_once('.') {
        if let Some(&(kind, _)) = TYPES.iter().rev().find(|(_, exts)| {
            exts.split_ascii_whitespace()
                .any(|e| e.eq_ignore_ascii_case(ext))
        }) {
            return kind.into();
        }
        if let Some(kind) = lookup(&format!(".{ext}"), "Content Type") {
            if kind.contains('/') && file_filter(&kind) && !kind.contains('*') {
                return kind.to_lowercase();
            }
        }
    }
    "application/octet-stream".into()
}

fn suffix(ext: &str) -> bool {
    ext.starts_with('.')
        && file_filter(ext)
        && !ext.contains([';', '?', ':', '<', '>', '"', '|'])
        && !ext.contains(char::is_control)
}

pub(super) fn pattern(accept: &str) -> String {
    pattern_with(accept, registered)
}

/// The files of a folder that `accept` takes, by name. A list with no readable entry takes all.
pub(crate) fn matcher(accept: &str) -> impl Fn(&str) -> bool {
    let mut kinds = Vec::new();
    for token in accept.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if file_filter(token) {
            kinds.push(token.to_lowercase());
        } else {
            ignored(token);
        }
    }
    let all = kinds.is_empty() || kinds.iter().any(|kind| kind == "*/*");
    let typed = kinds.iter().any(|kind| !kind.starts_with('.'));
    let ends: Vec<_> = kinds
        .iter()
        .flat_map(|kind| endings(kind, registered))
        .collect();
    move |name| {
        let name = name.to_lowercase();
        all || ends.iter().any(|end| name.ends_with(end))
            // The registry can know more extensions of a type than `endings` gives.
            || typed && {
                let mime = mime(&name);
                kinds.iter().any(|kind| match kind.strip_suffix('*') {
                    Some(family) => mime.starts_with(family),
                    None => mime == *kind,
                })
            }
    }
}

/// How the names of a lowercase `kind` end. Empty for a media type that nothing here knows.
fn endings(kind: &str, lookup: impl Fn(&str, &str) -> Option<String>) -> Vec<String> {
    if kind.starts_with('.') {
        return vec![kind.into()];
    }
    let family = kind.strip_suffix('*');
    let known = TYPES
        .iter()
        .filter(|(mime, _)| kind == *mime || family.is_some_and(|family| mime.starts_with(family)));
    let mut ends: Vec<_> = known
        .flat_map(|(_, extensions)| extensions.split_ascii_whitespace())
        .map(|ext| format!(".{ext}"))
        .collect();
    if ends.is_empty() {
        let ext = lookup(&format!(r"MIME\Database\Content Type\{kind}"), "Extension");
        ends.extend(ext.filter(|ext| suffix(ext)).map(|ext| ext.to_lowercase()));
    }
    ends
}

fn ignored(token: &str) {
    eprintln!("A file input ignores `{token}` in `accept`.");
}

fn pattern_with(accept: &str, lookup: impl Fn(&str, &str) -> Option<String>) -> String {
    let mut patterns = std::collections::BTreeSet::new();
    for token in accept.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let kind = token.to_lowercase();
        if kind == "*/*" {
            return String::new();
        }
        let mut ends = Vec::new();
        if file_filter(&kind) {
            ends = endings(&kind, &lookup);
            ends.retain(|end| suffix(end));
        }
        if ends.is_empty() {
            ignored(token);
        }
        patterns.extend(ends.iter().map(|end| format!("*{end}")));
    }
    patterns.into_iter().collect::<Vec<_>>().join(";")
}

#[cfg(not(windows))]
fn registered(_: &str, _: &str) -> Option<String> {
    None
}

#[cfg(windows)]
fn registered(key: &str, value: &str) -> Option<String> {
    use windows_sys::Win32::{Foundation::ERROR_SUCCESS, System::Registry::*};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut text = [0u16; 256];
    let mut bytes = size_of_val(&text) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CLASSES_ROOT,
            wide(key).as_ptr(),
            wide(value).as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    (status == ERROR_SUCCESS)
        .then(|| String::from_utf16(&text[..text.iter().position(|&c| c == 0)?]).ok())?
}

#[test]
fn the_shell_gets_one_pattern_for_the_union_and_no_injected_wildcards() {
    assert_eq!(
        pattern(" .CSV, text/csv, .tar.gz, image/png, .x;bad, .x?, bad "),
        "*.csv;*.png;*.tar.gz"
    );
    for value in ["", "bad", ".zip,*/*"] {
        assert!(pattern(value).is_empty());
    }
    assert_eq!(mime("clip.MP4"), "video/mp4");
    assert_eq!(mime("note"), "application/octet-stream");
}

#[test]
fn a_folder_takes_names_by_extension_type_and_family() {
    let takes = |accept: &str, names: [&str; 4]| names.map(matcher(accept));
    let names = ["a.JPG", "b.tar.gz", "c.csv", "jpg"];
    assert_eq!(
        takes("image/*, nonsense", names),
        [true, false, false, false]
    );
    assert_eq!(takes(".tar.gz,text/csv", names), [false, true, true, false]);
    // Only the pattern of the system's dialog has to do without a `;`.
    assert_eq!(
        takes(".a;b", ["x.a;b", "x.a", "b", "x.csv"]),
        [true, false, false, false]
    );
    // The type is unknown here, so no name has it.
    assert_eq!(takes("application/x-unknown", names), [false; 4]);
    for all in ["", "nonsense", ".csv,*/*"] {
        assert_eq!(takes(all, names), [true; 4]);
    }
}

#[test]
fn the_registry_gives_a_type_its_extension_and_an_extension_its_type() {
    let pattern = pattern_with(".jxl, image/jxl", |key, value| {
        assert_eq!(key, r"MIME\Database\Content Type\image/jxl");
        assert_eq!(value, "Extension");
        Some(".JXL".into())
    });
    assert_eq!(pattern, "*.jxl");
    let mime = mime_with("a.jxl", |key, value| {
        assert_eq!((key, value), (".jxl", "Content Type"));
        Some("Image/JXL".into())
    });
    assert_eq!(mime, "image/jxl");
}
