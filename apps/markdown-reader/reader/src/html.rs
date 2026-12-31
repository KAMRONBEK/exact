//! Reads the HTML that people write in Markdown: pictures, links, line breaks and emphasis. The
//! text of other tags stays, without the tags.

pub(crate) enum Format {
    Bold,
    Italic,
    Strike,
    Code,
}

pub(crate) enum Part {
    Text(String),
    Break,
    Block,
    Heading(usize),
    Image {
        source: String,
        alt: String,
        width: f64,
    },
    Link(Option<String>),
    Format(Format, bool),
}

pub(crate) fn read(mut rest: &str, mut found: impl FnMut(Part)) {
    while !rest.is_empty() {
        let Some(at) = rest.find('<') else {
            return text(rest, &mut found);
        };
        text(&rest[..at], &mut found);
        rest = &rest[at..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            continue;
        }
        let Some(end) = tag_end(rest) else {
            return text(rest, &mut found);
        };
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        let open = !tag.starts_with('/');
        let body = tag.trim_start_matches('/');
        let length = body
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(body.len());
        let name = body[..length].to_ascii_lowercase();
        match &*name {
            "script" | "style" if open => {
                let close = format!("</{name}");
                rest = rest
                    .to_ascii_lowercase()
                    .find(&close)
                    .map_or("", |at| &rest[at..]);
            }
            "br" => found(Part::Break),
            "img" => found(Part::Image {
                source: attribute(body, "src").unwrap_or_default(),
                alt: attribute(body, "alt").unwrap_or_default(),
                width: attribute(body, "width")
                    .and_then(|w| w.trim_end_matches("px").parse().ok())
                    .filter(|w: &f64| w.is_finite() && *w > 0.0)
                    .unwrap_or(0.0),
            }),
            "a" => found(Part::Link(
                open.then(|| attribute(body, "href").unwrap_or_default()),
            )),
            "b" | "strong" | "summary" => {
                if name == "summary" {
                    found(Part::Block);
                }
                found(Part::Format(Format::Bold, open));
            }
            "i" | "em" => found(Part::Format(Format::Italic, open)),
            "s" | "del" | "strike" => found(Part::Format(Format::Strike, open)),
            "code" | "kbd" | "tt" | "samp" => found(Part::Format(Format::Code, open)),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => found(Part::Heading(if open {
                usize::from(name.as_bytes()[1] - b'0')
            } else {
                0
            })),
            "p" | "div" | "li" | "ul" | "ol" | "table" | "tr" | "center" | "details" | "hr"
            | "blockquote" | "pre" | "section" => found(Part::Block),
            _ => {}
        }
    }
}

/// The end of the tag at the start of `text`, past any `>` in a quoted value.
fn tag_end(text: &str) -> Option<usize> {
    let mut quote = None;
    for (at, c) in text.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None, '>') => return Some(at),
            _ => {}
        }
    }
    None
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find(name).map(|at| at + from) {
        from = at + name.len();
        let value = tag[from..].trim_start();
        let starts = lower[..at].ends_with(|c: char| c.is_ascii_whitespace());
        let Some(value) = value.strip_prefix('=').filter(|_| starts) else {
            continue;
        };
        let value = value.trim_start();
        let value = match value.chars().next() {
            Some(quote @ ('"' | '\'')) => value[1..].split(quote).next(),
            _ => value.split(|c: char| c.is_ascii_whitespace()).next(),
        };
        return value.map(entities);
    }
    None
}

fn text(source: &str, found: &mut impl FnMut(Part)) {
    if source.is_empty() {
        return;
    }
    let mut out = String::with_capacity(source.len());
    for c in source.chars() {
        match c.is_ascii_whitespace() {
            true if out.ends_with(' ') => {}
            true => out.push(' '),
            false => out.push(c),
        }
    }
    found(Part::Text(entities(&out)));
}

fn entities(text: &str) -> String {
    // The ampersand comes last, so that `&amp;lt;` stays `&lt;`.
    text.replace("&nbsp;", "\u{a0}")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&copy;", "©")
        .replace("&amp;", "&")
}
