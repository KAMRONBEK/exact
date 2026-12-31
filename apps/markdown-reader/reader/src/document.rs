//! Turns Markdown into blocks, one for each row of the list, over shared spans and cells.

use crate::{highlight::highlight, html};
use pulldown_cmark::{
    Alignment, BlockQuoteKind, CodeBlockKind, Event, Options, Parser, Tag, TagEnd,
};
use std::collections::HashMap;

/// A run of text in one look.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub href: String,
    /// The role of a word in highlighted code: `keyword`, `string`, `number` or `comment`.
    pub tone: &'static str,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
}

/// A table cell over `spans[from..to]`.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub from: usize,
    pub to: usize,
    pub align: &'static str,
    /// The letters in the column's longest word, the same in every row.
    pub word: usize,
    /// The column's share of the width that the words leave, the same in every row.
    pub weight: usize,
}

/// One row of the document. A `row` block is a table row over `cells[from..to]`. Every other
/// block draws `spans[from..to]`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Block {
    /// `text`, `heading`, `code`, `row`, `rule` or `image`.
    pub kind: &'static str,
    /// A heading's level, or 1 for the header row of a table.
    pub level: usize,
    pub indent: usize,
    pub quote: usize,
    /// The kind of alert that a quote states, such as `warning`.
    pub callout: &'static str,
    /// The bullet or number of a list item, on the item's first block.
    pub marker: String,
    /// `done` or `open` for a task.
    pub task: &'static str,
    pub from: usize,
    pub to: usize,
    pub source: String,
    pub alt: String,
    pub href: String,
    /// The width that the source asks for, in pixels, or 0.
    pub width: f64,
    pub language: String,
    /// The columns that the longest line of code can take. A letter outside ASCII can take two.
    pub longest: usize,
    pub anchor: String,
    /// The space above, in multiples of the font size. `inner` lies beside the quote's bar.
    pub gap: f64,
    pub inner: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    pub title: String,
    pub blocks: Vec<Block>,
    pub spans: Vec<Span>,
    pub cells: Vec<Cell>,
}

#[derive(Default)]
struct Format {
    bold: usize,
    italic: usize,
    strike: usize,
    code: usize,
    links: Vec<String>,
}

#[derive(Default)]
struct Builder {
    doc: Document,
    /// Formatting from Markdown, and from HTML tags, which a block that leaves one open ends.
    format: Format,
    html: Format,
    start: usize,
    level: usize,
    lists: Vec<Option<u64>>,
    marker: String,
    task: &'static str,
    quotes: Vec<&'static str>,
    paragraph: bool,
    /// Which quote and which list, outside any other, a block is in. A new one stands apart.
    quote: usize,
    list: usize,
    /// The same for the last block, and whether that is the title of an alert.
    last: (usize, usize),
    titled: bool,
    slugs: HashMap<String, usize>,
    aligns: Vec<Alignment>,
    table: Option<Table>,
    image: Option<Image>,
    code: Option<(String, String)>,
    raw: Option<String>,
    metadata: bool,
}

struct Table {
    first_block: usize,
    first_cell: usize,
    row: usize,
    column: usize,
}

struct Image {
    source: String,
    alt: String,
}

pub fn parse(source: &str) -> Document {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_GFM
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let mut builder = Builder::default();
    for event in Parser::new_ext(source, options) {
        builder.event(event);
    }
    builder.flush();
    let Builder { mut doc, .. } = builder;
    doc.title = doc
        .blocks
        .iter()
        .filter(|b| b.kind == "heading")
        .min_by_key(|b| b.level)
        .map(|b| doc.spans[b.from..b.to].iter().map(|s| &*s.text).collect())
        .unwrap_or_default();
    doc
}

impl Builder {
    fn event(&mut self, event: Event) {
        match event {
            Event::Start(tag) => self.open(tag),
            Event::End(tag) => self.close(tag),
            Event::Text(text) => match (&mut self.code, &mut self.raw, &mut self.image) {
                _ if self.metadata => {}
                (Some((_, code)), ..) => code.push_str(&text),
                (_, Some(raw), _) => raw.push_str(&text),
                (.., Some(image)) => image.alt.push_str(&text),
                _ => self.text(&text),
            },
            Event::Code(text) => match &mut self.image {
                Some(image) => image.alt.push_str(&text),
                None => {
                    self.format.code += 1;
                    self.text(&text);
                    self.format.code -= 1;
                }
            },
            Event::Html(text) => match &mut self.raw {
                Some(raw) => raw.push_str(&text),
                None => self.html(&text),
            },
            Event::InlineHtml(text) => self.html(&text),
            Event::SoftBreak => self.text(" "),
            Event::HardBreak => self.text("\n"),
            Event::Rule => {
                self.flush();
                self.push("rule", self.start, self.start);
            }
            Event::TaskListMarker(done) => self.task = if done { "done" } else { "open" },
            Event::FootnoteReference(name) => {
                self.format.links.push(format!("#fn-{}", slug(&name)));
                self.text(&format!("[{name}]"));
                self.format.links.pop();
            }
            Event::InlineMath(text) | Event::DisplayMath(text) => self.text(&text),
        }
    }

    fn open(&mut self, tag: Tag) {
        match tag {
            Tag::Paragraph => {
                self.flush();
                self.paragraph = true;
            }
            Tag::Heading { level, .. } => {
                self.flush();
                self.level = level as usize;
            }
            Tag::BlockQuote(kind) => {
                self.flush();
                let (name, title) = match kind {
                    None => ("", ""),
                    Some(BlockQuoteKind::Note) => ("note", "Note"),
                    Some(BlockQuoteKind::Tip) => ("tip", "Tip"),
                    Some(BlockQuoteKind::Important) => ("important", "Important"),
                    Some(BlockQuoteKind::Warning) => ("warning", "Warning"),
                    Some(BlockQuoteKind::Caution) => ("caution", "Caution"),
                };
                self.quote += usize::from(self.quotes.is_empty());
                self.quotes.push(name);
                if !title.is_empty() {
                    self.format.bold += 1;
                    self.text(title);
                    self.format.bold -= 1;
                    self.flush();
                    self.titled = true;
                }
            }
            Tag::CodeBlock(kind) => {
                self.flush();
                let info = match kind {
                    CodeBlockKind::Fenced(info) => info.to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                let language = info.split([' ', ',', '{']).next().unwrap_or("").to_owned();
                self.code = Some((language, String::new()));
            }
            Tag::HtmlBlock => {
                self.flush();
                self.raw = Some(String::new());
            }
            Tag::List(first) => {
                self.flush();
                self.list += usize::from(self.lists.is_empty());
                self.lists.push(first);
            }
            Tag::Item => {
                self.flush();
                let depth = self.lists.len();
                self.marker = match self.lists.last_mut() {
                    Some(Some(number)) => {
                        let marker = format!("{number}.");
                        *number += 1;
                        marker
                    }
                    _ => ["•", "◦", "▪"][depth.saturating_sub(1) % 3].to_owned(),
                };
            }
            Tag::FootnoteDefinition(name) => {
                self.flush();
                self.lists.push(None);
                self.marker = format!("{name}.");
                self.slugs.insert(format!("fn-{}", slug(&name)), 0);
            }
            Tag::Table(aligns) => {
                self.flush();
                self.aligns = aligns;
                self.table = Some(Table {
                    first_block: self.doc.blocks.len(),
                    first_cell: self.doc.cells.len(),
                    row: self.doc.cells.len(),
                    column: 0,
                });
            }
            Tag::TableHead | Tag::TableRow => {
                if let Some(table) = &mut self.table {
                    table.row = self.doc.cells.len();
                    table.column = 0;
                }
            }
            Tag::TableCell => self.start = self.doc.spans.len(),
            Tag::Emphasis => self.format.italic += 1,
            Tag::Strong => self.format.bold += 1,
            Tag::Strikethrough => self.format.strike += 1,
            Tag::Link { dest_url, .. } => self.format.links.push(dest_url.to_string()),
            Tag::Image { dest_url, .. } => {
                self.image = Some(Image {
                    source: dest_url.to_string(),
                    alt: String::new(),
                })
            }
            Tag::MetadataBlock(_) => self.metadata = true,
            _ => {}
        }
    }

    fn close(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph => {
                self.flush();
                self.paragraph = false;
            }
            TagEnd::Heading(_) => {
                self.flush();
                self.level = 0;
            }
            TagEnd::BlockQuote(_) => {
                self.flush();
                self.quotes.pop();
            }
            TagEnd::CodeBlock => {
                let Some((language, code)) = self.code.take() else {
                    return;
                };
                let columns = |line: &str| {
                    let wide = |c: char| match c {
                        '\t' => 8,
                        c if c.is_ascii() => 1,
                        _ => 2,
                    };
                    line.chars().map(wide).sum()
                };
                let longest = code.lines().map(columns).max().unwrap_or(0);
                for (tone, text) in highlight(code.trim_end_matches('\n'), &language) {
                    self.doc.spans.push(Span {
                        text: text.to_owned(),
                        tone,
                        ..Span::default()
                    });
                }
                let (from, to) = (self.start, self.doc.spans.len());
                let block = self.push("code", from, to);
                block.language = language;
                block.longest = longest;
            }
            TagEnd::HtmlBlock => {
                if let Some(raw) = self.raw.take() {
                    self.html(&raw);
                    self.flush();
                }
            }
            TagEnd::List(_) | TagEnd::FootnoteDefinition => {
                self.flush();
                self.lists.pop();
            }
            TagEnd::Item => {
                self.flush();
                if !self.marker.is_empty() {
                    self.push("text", self.start, self.start);
                }
            }
            TagEnd::TableCell => self.close_cell(),
            TagEnd::TableHead => self.close_row(1),
            TagEnd::TableRow => self.close_row(0),
            TagEnd::Table => self.close_table(),
            TagEnd::Emphasis => self.format.italic -= 1,
            TagEnd::Strong => self.format.bold -= 1,
            TagEnd::Strikethrough => self.format.strike -= 1,
            TagEnd::Link => {
                self.format.links.pop();
            }
            TagEnd::Image => {
                if let Some(Image { source, alt }) = self.image.take() {
                    self.image(source, alt, 0.0);
                }
            }
            TagEnd::MetadataBlock(_) => self.metadata = false,
            _ => {}
        }
    }

    fn close_cell(&mut self) {
        let Some(table) = &mut self.table else { return };
        let align = match self.aligns.get(table.column) {
            Some(Alignment::Center) => "center",
            Some(Alignment::Right) => "right",
            _ => "left",
        };
        table.column += 1;
        let (from, to) = (self.start, self.doc.spans.len());
        self.start = to;
        self.html = Format::default();
        self.doc.cells.push(Cell {
            from,
            to,
            align,
            word: 0,
            weight: 0,
        });
    }

    fn close_row(&mut self, level: usize) {
        if let Some(table) = &self.table {
            let from = table.row;
            let to = self.doc.cells.len();
            self.push("row", from, to).level = level;
        }
    }

    fn close_table(&mut self) {
        let Some(table) = self.table.take() else {
            return;
        };
        let doc = &mut self.doc;
        let mut columns = vec![(0, 0); self.aligns.len()];
        let rows: Vec<_> = doc.blocks[table.first_block..]
            .iter()
            .map(|b| b.from..b.to)
            .collect();
        for row in &rows {
            for (cell, (word, weight)) in doc.cells[row.clone()].iter().zip(&mut columns) {
                let spans = &doc.spans[cell.from..cell.to];
                let text: String = spans.iter().map(|s| s.text.as_str()).collect();
                let longest = text.split_whitespace().map(|w| w.chars().count()).max();
                *word = longest.unwrap_or(0).clamp(1, 24).max(*word);
                *weight = text.chars().count().clamp(1, 48).max(*weight);
            }
        }
        for row in rows {
            for (cell, column) in doc.cells[row].iter_mut().zip(&columns) {
                (cell.word, cell.weight) = *column;
            }
        }
        debug_assert!(doc.cells[table.first_cell..].iter().all(|c| c.weight > 0));
    }

    fn html(&mut self, source: &str) {
        html::read(source, |part| match part {
            html::Part::Text(text) => self.text(&text),
            html::Part::Break => self.text("\n"),
            html::Part::Block if self.table.is_none() => self.flush(),
            html::Part::Block => {}
            html::Part::Heading(level) if self.table.is_none() => {
                self.flush();
                self.level = level;
            }
            html::Part::Heading(_) => {}
            html::Part::Image { source, alt, width } => self.image(source, alt, width),
            html::Part::Link(Some(href)) => self.html.links.push(href),
            html::Part::Link(None) => {
                self.html.links.pop();
            }
            html::Part::Format(name, on) => {
                let count = match name {
                    html::Format::Bold => &mut self.html.bold,
                    html::Format::Italic => &mut self.html.italic,
                    html::Format::Strike => &mut self.html.strike,
                    html::Format::Code => &mut self.html.code,
                };
                *count = if on {
                    *count + 1
                } else {
                    count.saturating_sub(1)
                };
            }
        });
    }

    fn text(&mut self, text: &str) {
        let line_start = self.doc.spans.len() == self.start
            || self
                .doc
                .spans
                .last()
                .is_some_and(|s| s.text.ends_with('\n'));
        let text = if line_start {
            text.trim_start_matches(' ')
        } else {
            text
        };
        if text.is_empty() {
            return;
        }
        let on = |f: fn(&Format) -> usize| f(&self.format) + f(&self.html) > 0;
        let span = Span {
            text: text.to_owned(),
            href: self.href(),
            tone: "",
            bold: on(|f| f.bold),
            italic: on(|f| f.italic),
            code: on(|f| f.code),
            strike: on(|f| f.strike),
        };
        if self.doc.spans.len() > self.start {
            if let Some(last) = self.doc.spans.last_mut() {
                let same = Span {
                    text: last.text.clone(),
                    ..span.clone()
                };
                if *last == same {
                    last.text.push_str(text);
                    return;
                }
            }
        }
        self.doc.spans.push(span);
    }

    fn href(&self) -> String {
        let links = self.format.links.last().or(self.html.links.last());
        links.cloned().unwrap_or_default()
    }

    /// A picture stands on a row of its own. In a table its alternative text takes its place.
    fn image(&mut self, source: String, alt: String, width: f64) {
        if self.table.is_some() {
            return self.text(if alt.is_empty() { "Image" } else { &alt });
        }
        let href = self.href();
        self.flush_text();
        let block = self.push("image", self.start, self.start);
        block.source = source;
        block.alt = alt;
        block.href = href;
        block.width = width;
    }

    fn flush(&mut self) {
        self.flush_text();
        self.html = Format::default();
    }

    /// Makes a block of the text since the last one, if there is any to see.
    fn flush_text(&mut self) {
        let from = self.start;
        while let Some(last) = self.doc.spans[from..].last() {
            let kept = last.text.trim_end().len();
            if kept > 0 {
                let end = self.doc.spans.len() - 1;
                self.doc.spans[end].text.truncate(kept);
                break;
            }
            self.doc.spans.pop();
        }
        let to = self.doc.spans.len();
        if to == from {
            return;
        }
        if self.level == 0 {
            self.push("text", from, to);
            return;
        }
        let text: String = self.doc.spans[from..to].iter().map(|s| &*s.text).collect();
        let anchor = self.unique(slug(&text));
        let level = self.level;
        let block = self.push("heading", from, to);
        block.level = level;
        block.anchor = anchor;
    }

    fn unique(&mut self, name: String) -> String {
        let used = self.slugs.entry(name.clone()).or_insert(0);
        *used += 1;
        match *used {
            1 => name,
            n => format!("{name}-{}", n - 1),
        }
    }

    fn push(&mut self, kind: &'static str, from: usize, to: usize) -> &mut Block {
        let marker = std::mem::take(&mut self.marker);
        let anchor = marker
            .strip_suffix('.')
            .map(|name| format!("fn-{}", slug(name)))
            .filter(|name| self.slugs.get(name) == Some(&0))
            .unwrap_or_default();
        let quote = self.quotes.len();
        let space = self.space(kind, !marker.is_empty());
        // Between two rows of one quote, the bar runs through the space.
        let joined = quote > 0
            && self.quote == self.last.0
            && self.doc.blocks.last().is_some_and(|b| b.quote > 0);
        self.last = (self.quote, self.list);
        self.titled = false;
        self.doc.blocks.push(Block {
            kind,
            indent: self.lists.len(),
            quote,
            callout: self.quotes.last().copied().unwrap_or(""),
            marker,
            task: std::mem::take(&mut self.task),
            from,
            to,
            anchor,
            gap: if joined { 0.0 } else { space },
            inner: if joined { space } else { 0.0 },
            ..Block::default()
        });
        self.start = self.doc.spans.len();
        self.doc.blocks.last_mut().expect("just pushed")
    }

    fn space(&self, kind: &str, item: bool) -> f64 {
        let Some(last) = self.doc.blocks.last() else {
            return 0.0;
        };
        match (kind, last.kind) {
            ("row", "row")
                if self
                    .table
                    .as_ref()
                    .is_some_and(|t| t.first_block < self.doc.blocks.len()) =>
            {
                0.0
            }
            ("heading", "heading") => 0.9,
            ("heading", _) => 1.7,
            ("rule", _) | (_, "rule") => 1.6,
            (_, "heading") => 0.6,
            _ if self.titled => 0.25,
            _ if item && last.indent > 0 && self.list != self.last.1 => 1.0,
            _ if item && !self.paragraph && last.indent > 0 => 0.3,
            _ if item => 0.65,
            _ => 1.0,
        }
    }
}

/// The name of a heading in a link, as code hosts write it.
pub(crate) fn slug(text: &str) -> String {
    text.trim()
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            '-' | '_' => Some(c),
            c => c.is_alphanumeric().then_some(c),
        })
        .collect()
}

#[cfg(test)]
mod tests;
