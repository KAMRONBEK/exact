//! Wasm adapter for the inert reader and the optional source editor.
#[cfg(not(plain))]
mod markup_tree;
use std::cell::RefCell;
#[cfg(not(plain))]
mod read_atoms;
thread_local! {
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}
#[no_mangle]
pub extern "C" fn prepare(size: usize) -> *mut u8 {
    const LIMIT: usize = if cfg!(any(editor, atoms, read)) {
        131072
    } else {
        65536
    };
    if size > LIMIT {
        return std::ptr::null_mut();
    }
    INPUT.with_borrow_mut(|input| {
        input.resize(size, 0);
        input.as_mut_ptr()
    })
}
#[cfg(not(plain))]
#[no_mangle]
pub extern "C" fn parse(
    #[cfg(any(editor, mapped))] mode: u32,
    // Where the text ends and its kinds end in the input, and what to add to the range of each
    // atom that can be pressed, or -1 where none can.
    #[cfg(read)] split: usize,
    #[cfg(read)] keys: usize,
    #[cfg(read)] press: i32,
) -> *const u8 {
    #[cfg(not(any(editor, mapped)))]
    let mode = 0;
    // An editor reads each table cell on its own and adds 4 to the mode.
    #[cfg(editor)]
    let (cell, mode) = (mode & 4 != 0, mode & 3);
    #[cfg(not(read))]
    let press = -1;
    OUTPUT.with_borrow_mut(|out| {
        INPUT.with_borrow(|input| {
            out.clear();
            let Ok(text) = std::str::from_utf8(input) else {
                return std::ptr::null();
            };
            #[cfg(read)]
            let (Some(text), Some(kinds), Some(faces)) =
                (text.get(..split), text.get(split..keys), text.get(keys..))
            else {
                return std::ptr::null();
            };
            #[cfg(read)]
            let atoms = &exact_markdown::Atoms::parse(kinds, faces);
            #[cfg(not(read))]
            let atoms = exact_markdown::Atoms::empty();
            // The links of a text leave out its atoms.
            #[cfg(read)]
            let style = |text| exact_markdown::style_with(text, None, atoms);
            #[cfg(not(read))]
            let style = |text| exact_markdown::style(text, None);
            #[cfg(editor)]
            let style = |text| {
                // A captured table would link the recognizer into a reader without atoms.
                #[cfg(not(read))]
                let atoms = exact_markdown::Atoms::empty();
                if cell {
                    exact_markdown::style_cell(text, atoms)
                } else {
                    style(text)
                }
            };
            if (cfg!(mapped) || mode == 0) && text.contains('[') && !style(text).links.is_empty() {
                return std::ptr::null();
            }
            #[cfg(editor)]
            let pieces = if cell {
                exact_markdown::pieces_cell(text, atoms)
            } else {
                exact_markdown::pieces_mapped(text, atoms)
            };
            #[cfg(all(mapped, not(editor)))]
            let pieces = exact_markdown::pieces_mapped(text, atoms);
            #[cfg(not(any(editor, mapped)))]
            let pieces = exact_markdown::pieces_with(text, atoms);
            if pieces.iter().any(|p| {
                if p.atom.is_some() {
                    return !cfg!(read);
                }
                (cfg!(mapped) || mode == 0)
                    && (!p.href.is_empty() || p.role == exact_markdown::Role::Link)
            }) {
                return std::ptr::null();
            }
            // A caption and a field read runs without elements.
            let nested = !cfg!(editor) || mode % 2 == 0;
            if nested {
                let styled = style(text);
                let runs = Runs {
                    #[cfg(editor)]
                    links: styled.links,
                };
                let tree = markup_tree::structure(&runs, styled.paragraphs, &pieces, true);
                let nodes = tree.map_or_else(
                    || {
                        let mut nodes = Vec::new();
                        markup_tree::Lower::line(&runs, &mut nodes, &pieces, "", false);
                        nodes
                    },
                    |(nodes, _)| nodes,
                );
                elements(out, &nodes, mode, press);
            } else {
                pieces.iter().for_each(|p| run(out, p, mode, press));
            }
            out.as_ptr()
        })
    })
}
/// The attributes of the label's element. Its colours are in `style`.
#[cfg(not(plain))]
fn atom_json(
    atom: &exact_markdown::AtomPiece,
    source: Option<exact_markdown::Range>,
    press: i32,
) -> String {
    let range = source
        .filter(|_| press >= 0)
        .map(|r| exact_markdown::Range {
            start: r.start + press as u32,
            end: r.end + press as u32,
        });
    let mut json = String::from("{\"style\":");
    exact_markdown::wire::json_string(&mut json, &read_atoms::paint(atom));
    for (name, value) in read_atoms::attributes(atom, range) {
        json.push_str(&format!(",\"{name}\":"));
        exact_markdown::wire::json_string(&mut json, &value);
    }
    json.push('}');
    json
}

/// Elements for text that changes. Each run keeps its line break, so its source range still
/// covers its text.
#[cfg(not(plain))]
struct Runs {
    #[cfg(editor)]
    links: Vec<exact_markdown::LinkSyntax>,
}
#[cfg(not(plain))]
impl markup_tree::Lower for Runs {
    type Text = exact_markdown::Piece;
    fn bars(&self, marker: &Self::Text, bars: &str) -> Self::Text {
        Self::Text {
            text: bars.into(),
            role: exact_markdown::Role::Ink,
            // The element around the marker has its size.
            scale: 1.0,
            ..marker.clone()
        }
    }
    fn line(
        &self,
        nodes: &mut Vec<markup_tree::Node<Self::Text>>,
        runs: &[Self::Text],
        _: &str,
        _: bool,
    ) {
        let leaf = |run: &Self::Text| {
            let mut node = markup_tree::Node::new("span");
            node.text = Some(run.clone());
            node
        };
        #[cfg(not(editor))]
        nodes.extend(runs.iter().map(leaf));
        #[cfg(editor)]
        {
            let mut rest = runs;
            while let Some(first) = rest.first() {
                let label = exact_markdown::link_runs(&self.links, rest);
                let (runs, after) = rest.split_at(label.max(1));
                rest = after;
                if label == 0 {
                    nodes.push(leaf(first));
                    continue;
                }
                let link = nodes.push_mut(markup_tree::Node::new("a"));
                link.attrs.insert("href", first.href.clone());
                link.children.extend(runs.iter().map(leaf));
            }
        }
    }
}

/// An element is 128, the length of its tag and attributes in JSON, that JSON, its content
/// and 129.
#[cfg(not(plain))]
fn elements(
    out: &mut Vec<u8>,
    nodes: &[markup_tree::Node<exact_markdown::Piece>],
    mode: u32,
    press: i32,
) {
    use exact_markdown::wire::json_string;
    for node in nodes {
        let element = node.text.is_none() || !node.attrs.0.is_empty();
        if element {
            let mut json = String::from("[");
            json_string(&mut json, node.tag);
            for (i, (name, value)) in node.attrs.0.iter().enumerate() {
                json.push_str(if i == 0 { ",{" } else { "," });
                json_string(&mut json, name);
                json.push(':');
                json_string(&mut json, value);
            }
            json.push_str(if node.attrs.0.is_empty() {
                ",{}]"
            } else {
                "}]"
            });
            out.push(128);
            out.extend_from_slice(&(json.len() as u32).to_le_bytes());
            out.extend_from_slice(json.as_bytes());
        }
        if let Some(text) = &node.text {
            run(out, text, mode, press);
        }
        elements(out, &node.children, mode, press);
        if element {
            out.push(129);
        }
    }
}

#[cfg(not(plain))]
fn run(out: &mut Vec<u8>, p: &exact_markdown::Piece, mode: u32, press: i32) {
    use exact_markdown::Role;
    // A field dims the whole line of a quotation.
    let dim = mode != 3 && matches!(p.role, Role::Marker | Role::Quote);
    let atom = p.atom.as_ref().filter(|_| cfg!(read));
    let flags = p.italic as u8 | (p.mono as u8) << 1 | (p.strike as u8) << 2;
    out.push(flags | (dim as u8) << 3 | (atom.is_some() as u8) << 4);
    out.extend_from_slice(&p.weight.to_le_bytes());
    out.extend_from_slice(&p.scale.to_le_bytes());
    out.extend_from_slice(&(p.text.len() as u32).to_le_bytes());
    if cfg!(editor) || cfg!(mapped) && mode != 0 {
        out.extend_from_slice(&p.source.map_or(u32::MAX, |r| r.start).to_le_bytes());
        out.extend_from_slice(&p.source.map_or(u32::MAX, |r| r.end).to_le_bytes());
        // A field underlines its links. Elsewhere the element around the runs has the address.
        if cfg!(editor) && mode == 3 {
            let href = if p.role == Role::Link {
                p.href.as_str()
            } else {
                ""
            };
            out.extend_from_slice(&(href.len() as u32).to_le_bytes());
            out.extend_from_slice(href.as_bytes());
        }
    }
    if let Some(atom) = atom {
        let json = atom_json(atom, p.source, press);
        out.extend_from_slice(&(json.len() as u32).to_le_bytes());
        out.extend_from_slice(json.as_bytes());
    }
    out.extend_from_slice(p.text.as_bytes());
}

#[no_mangle]
pub extern "C" fn size() -> usize {
    OUTPUT.with_borrow(Vec::len)
}

// The input buffer holds source, command and argument in UTF-8. Selection
// and replacement offsets use the browser's UTF-16 units. A page without a field has no edits.
#[cfg(all(editor, not(links)))]
#[no_mangle]
pub extern "C" fn edit(start: u32, end: u32, split: usize, argument: usize) -> *const u8 {
    INPUT.with_borrow(|bytes| {
        let Ok(data) = std::str::from_utf8(bytes) else {
            return std::ptr::null();
        };
        let (Some(source), Some(name), Some(arg)) = (
            data.get(..split),
            data.get(split..argument),
            data.get(argument..),
        ) else {
            return std::ptr::null();
        };
        let range = exact_markdown::Range { start, end };
        let result = if name == "projection" {
            let styled = exact_markdown::style(source, None);
            let mut pairs: Vec<_> = styled
                .delimiters
                .iter()
                .copied()
                .chain(styled.links.iter().map(|link| (link.open, link.close)))
                .map(|(a, b)| [a.start, a.end, b.start, b.end])
                .collect();
            pairs.sort_unstable_by_key(|p| p[3] - p[0]);
            let content: Vec<_> = styled.paragraphs.iter().map(|p| p.content).collect();
            format!(
                "[{},{pairs:?},{content:?}]",
                exact_markdown::wire::styled(&styled)
            )
        } else if name.is_empty() {
            exact_markdown::wire::selection(source, range)
        } else {
            editor_command(source, range, name, arg)
        };
        OUTPUT.with_borrow_mut(|out| {
            *out = result.into_bytes();
            out.as_ptr()
        })
    })
}

// Table cells and the surrounding prose borrow slices of the source. Emit
// their UTF-16 ranges so the client can use the same reader for each one.
#[cfg(editor)]
#[no_mangle]
pub extern "C" fn tables() -> *const u8 {
    use exact_markdown::Segment;
    INPUT.with_borrow(|bytes| {
        let Ok(text) = std::str::from_utf8(bytes) else {
            return std::ptr::null();
        };
        let parts = exact_markdown::table_segments(text);
        if !parts.iter().any(|p| matches!(p, Segment::Table { .. })) {
            return std::ptr::null();
        }
        let mut offset = 0;
        let mut units = 0u32;
        let mut range = |s: &str| {
            let at = s.as_ptr() as usize - text.as_ptr() as usize;
            units += text[offset..at].encode_utf16().count() as u32;
            let start = units;
            units += s.encode_utf16().count() as u32;
            offset = at + s.len();
            [start, units]
        };
        let mut ranges = Vec::new();
        for p in parts {
            match p {
                Segment::Text(s) => {
                    ranges.push(0u32);
                    ranges.extend(range(s));
                }
                Segment::Table { rows } => {
                    ranges.push(rows.len() as u32);
                    for row in rows {
                        ranges.push(row.len() as u32);
                        for cell in row {
                            ranges.extend(range(cell));
                        }
                    }
                }
                _ => return std::ptr::null(),
            }
        }
        OUTPUT.with_borrow_mut(|out| {
            out.clear();
            out.extend(ranges.iter().flat_map(|n| n.to_le_bytes()));
            out.as_ptr()
        })
    })
}

#[cfg(moves)]
#[no_mangle]
pub extern "C" fn move_block(start: u32, end: u32, target: u32) -> *const u8 {
    use exact_markdown::Range;
    let direction = decode_move(target);
    INPUT.with_borrow(|bytes| {
        let Some(edit) = std::str::from_utf8(bytes)
            .ok()
            .and_then(|source| direction.edit(source, Range { start, end }))
        else {
            return std::ptr::null();
        };
        let [(span, text)] = edit.replacements.as_slice() else {
            return std::ptr::null();
        };
        OUTPUT.with_borrow_mut(|out| {
            let positions = [
                span.start,
                span.end,
                edit.selection.start,
                edit.selection.end,
            ];
            out.clear();
            out.extend(positions.into_iter().flat_map(u32::to_le_bytes));
            out.extend_from_slice(text.as_bytes());
            out.as_ptr()
        })
    })
}

// Three UTF-8 slices share the input buffer. Return only source offsets,
// kind indices and defaults. The DOM owns the current faces.
#[cfg(atoms)]
#[no_mangle]
pub extern "C" fn tokens(split: usize, keys: usize, markdown: bool) -> *const u8 {
    INPUT.with_borrow(|input| {
        let Ok(data) = std::str::from_utf8(input) else {
            return std::ptr::null();
        };
        let (Some(source), Some(kinds), Some(faces)) =
            (data.get(..split), data.get(split..keys), data.get(keys..))
        else {
            return std::ptr::null();
        };
        let atoms = exact_markdown::Atoms::parse(kinds, faces);
        let mut json = String::from("[");
        let mut push = |r: exact_markdown::Range, kind: usize, label: &str, href: &str| {
            use std::fmt::Write;
            if json.len() > 1 {
                json.push(',');
            }
            write!(json, "[{},{},{kind},", r.start, r.end).unwrap();
            exact_markdown::wire::json_string(&mut json, label);
            json.push(',');
            exact_markdown::wire::json_string(&mut json, href);
            json.push(']');
        };
        if cfg!(editor) && markdown {
            for a in exact_markdown::style_with(source, None, &atoms).atoms {
                push(a.range, a.kind, &a.label, &a.href);
            }
        } else {
            for (range, kind, label) in atoms.plain_tokens(source) {
                push(range, kind, &label, "");
            }
        }
        json.push(']');
        OUTPUT.with_borrow_mut(|out| {
            *out = json.into_bytes();
            out.as_ptr()
        })
    })
}

// Keep optional dispatch after the shared reader. Wasm embeds source locations
// for slice checks, so shifting them also changes the compressed page.
#[cfg(moves)]
fn decode_move(target: u32) -> exact_markdown::BlockMove {
    use exact_markdown::BlockMove;
    match target {
        0 => BlockMove::Up,
        #[cfg(handles)]
        n if n >= 2 => BlockMove::ToGap(n as usize - 2),
        _ => BlockMove::Down,
    }
}

#[cfg(all(editor, not(links)))]
#[inline]
fn editor_command(source: &str, range: exact_markdown::Range, name: &str, arg: &str) -> String {
    if cfg!(handles) && name == "blocks" {
        exact_markdown::wire::blocks(source)
    } else {
        exact_markdown::wire::edit(source, range, name, arg)
    }
}
