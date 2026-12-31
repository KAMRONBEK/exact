//! UTF-16 styling, edits and selection facts, with identical JSON on each host.

use crate::{Command, Range};

/// Serialize styling. A selection reveals every marker in its touched paragraphs.
pub fn style(source: &str, reveal: Option<Range>) -> String {
    styled(&crate::style(source, reveal))
}

/// Serialize a field's atoms in the order of its source. Each is its range, the index of what
/// draws it, its label and its accessible name. The index counts the kinds, then the faces in
/// the order of their sources. A `plain` field has no other syntax.
pub fn atoms(source: &str, kinds: &str, faces: &str, plain: bool) -> String {
    let atoms = crate::Atoms::parse(kinds, faces);
    let found = if plain {
        atoms.in_plain_text(source)
    } else {
        crate::style_with(source, None, &atoms).atoms
    };
    if found.is_empty() {
        return "[]".into();
    }
    // Map iteration gives the wire order. Look up the index and accessible name together.
    let faces: Vec<_> = atoms.faces.iter().collect();
    let mut json = String::from("[");
    for (n, atom) in found.iter().enumerate() {
        let face = faces
            .binary_search_by(|&(source, _)| source.cmp(&atom.source))
            .ok();
        let look = face.map_or(atom.kind, |at| atoms.kinds.len() + at);
        push_range_open(&mut json, n, atom.range);
        push_comma_u32(&mut json, look as u32);
        let label = crate::pieces::one_line(&atom.label);
        let name = face
            .map(|i| faces[i].1.aria_label.as_str())
            .filter(|name| !name.is_empty())
            .unwrap_or(&label);
        for text in [label.as_str(), name] {
            json.push(',');
            json_string(&mut json, text);
        }
        json.push(']');
    }
    json.push(']');
    json
}

#[inline]
fn push_u32(out: &mut String, mut n: u32) {
    let mut buf = [0u8; 10];
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    // `buf[i..]` is pure ASCII digits.
    out.push_str(std::str::from_utf8(&buf[i..]).unwrap());
}

#[inline]
fn push_range_open(out: &mut String, n: usize, r: Range) {
    if n > 0 {
        out.push(',');
    }
    out.push('[');
    push_u32(out, r.start);
    out.push(',');
    push_u32(out, r.end);
}

#[inline]
fn push_comma_u32(out: &mut String, n: u32) {
    out.push(',');
    push_u32(out, n);
}

/// Serialize styling already made, for a host that reads it for more.
pub fn styled(styled: &crate::Styled) -> String {
    let cap = 28
        + styled.paragraphs.len() * 20
        + styled.spans.len() * 18
        + styled.hidden.len() * 12
        + styled.replaced.len() * 16;
    let mut json = String::with_capacity(cap);
    json.push_str("{\"p\":[");
    for (n, p) in styled.paragraphs.iter().enumerate() {
        use crate::ParagraphKind as K;
        let (kind, level) = match &p.kind {
            K::Body => (0, 0),
            K::Heading(l) => (1, u32::from(*l)),
            K::Bullet => (2, 0),
            K::Ordered => (3, 0),
            K::Task(done) => (4, u32::from(*done)),
            K::Rule => (5, 0),
            K::Fence => (6, 0),
            K::Code(_) => (7, 0),
            K::Footnote => (8, 0),
            K::Table => (9, 0),
            K::Embed => (10, 0),
            K::Image => (11, 0),
            K::Video => (12, 0),
        };
        push_range_open(&mut json, n, p.range);
        push_comma_u32(&mut json, kind);
        push_comma_u32(&mut json, level);
        push_comma_u32(&mut json, u32::from(p.depth));
        push_comma_u32(&mut json, u32::from(p.quote));
        json.push(']');
    }
    json.push_str("],\"s\":[");
    for (n, sp) in styled.spans.iter().enumerate() {
        push_range_open(&mut json, n, sp.range);
        push_comma_u32(&mut json, u32::from(sp.style));
        json.push(',');
        json_string(&mut json, &sp.href);
        json.push(']');
    }
    json.push_str("],\"h\":[");
    for (n, &h) in styled.hidden.iter().enumerate() {
        push_range_open(&mut json, n, h);
        json.push(']');
    }
    json.push_str("],\"r\":[");
    for (n, r) in styled.replaced.iter().enumerate() {
        use crate::Replacement as R;
        let (kind, text): (u32, &str) = match &r.with {
            R::Bullet => (0, ""),
            R::TaskBox(false) => (1, ""),
            R::TaskBox(true) => (2, ""),
            R::Rule => (3, ""),
            R::Footnote(t) => (4, t.as_str()),
        };
        push_range_open(&mut json, n, r.range);
        push_comma_u32(&mut json, kind);
        json.push(',');
        json_string(&mut json, text);
        json.push(']');
    }
    json.push_str("]}");
    json
}

/// `s` as a JSON string.
pub fn json_string(out: &mut String, s: &str) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    out.push('"');
    let bytes = s.as_bytes();
    let mut start = 0;
    for (i, &b) in bytes.iter().enumerate() {
        let esc = match b {
            b'"' => Some("\\\""),
            b'\\' => Some("\\\\"),
            b'\n' => Some("\\n"),
            0..=0x1f => None,
            _ => continue,
        };
        if start < i {
            out.push_str(&s[start..i]);
        }
        if let Some(lit) = esc {
            out.push_str(lit);
        } else {
            let seq = [
                b'\\',
                b'u',
                b'0',
                b'0',
                HEX[(b >> 4) as usize],
                HEX[(b & 0xf) as usize],
            ];
            out.push_str(std::str::from_utf8(&seq).unwrap());
        }
        start = i + 1;
    }
    if start < bytes.len() {
        out.push_str(&s[start..]);
    }
    out.push('"');
}

/// Parse the shared toolbar command vocabulary; arguments are literal strings.
pub fn command(name: &str, argument: &str) -> Option<Command> {
    Some(match name {
        "bold" => Command::Bold,
        "italic" => Command::Italic,
        "code" => Command::Code,
        "strike" => Command::Strike,
        "link" => Command::Link(argument.into()),
        "heading" => Command::Heading(
            argument
                .parse::<u8>()
                .ok()
                .filter(|n| (1..=6).contains(n))?,
        ),
        "bullet" => Command::Bullet,
        "ordered" => Command::Ordered,
        "task" => Command::Task,
        "quote" => Command::Quote,
        "codeblock" => Command::CodeBlock,
        "footnote" => Command::Footnote,
        "figure" => Command::Figure(argument.into()),
        "indent" => Command::Indent,
        "outdent" => Command::Outdent,
        "toggleTask" => Command::ToggleTask,
        "newline" => Command::Newline,
        "paragraph" => Command::Paragraph,
        _ => return None,
    })
}

/// Serialize source-relative UTF-16 replacements and the resulting selection.
/// Hosts apply the replacements in one undo transaction, from last to first.
pub fn edit(source: &str, selection: Range, name: &str, argument: &str) -> String {
    match edited(source, &[selection], name, argument) {
        Ok((mut json, after)) => {
            json.push_str("\"selection\":");
            push_range_open(&mut json, 0, after[0]);
            json.push_str("]}");
            json
        }
        Err(refusal) => refusal.into(),
    }
}

/// The same for a native editor that can hold several selections. The result
/// lists them as `selections`, in source order. Only inline formats accept more than one.
pub fn edit_ranges(source: &str, selections: &[Range], name: &str, argument: &str) -> String {
    match edited(source, selections, name, argument) {
        Ok((json, after)) => close(json, &after),
        Err(refusal) => refusal.into(),
    }
}

/// The same for an edit already made.
pub fn changes(edit: &crate::Edit) -> String {
    close(open(&edit.replacements), &[edit.selection])
}

fn close(mut json: String, after: &[Range]) -> String {
    json.push_str("\"selections\":[");
    for (n, &range) in after.iter().enumerate() {
        push_range_open(&mut json, n, range);
        json.push(']');
    }
    json.push_str("]}");
    json
}

/// An open JSON object with the replacements, and the selections after them.
fn edited(
    source: &str,
    selections: &[Range],
    name: &str,
    argument: &str,
) -> Result<(String, Vec<Range>), &'static str> {
    let (replacements, after) = replacements(source, selections, name, argument)?;
    Ok((open(&replacements), after))
}

/// The replacements and selections of [`edit_ranges`], for a host that needs no JSON.
/// The error is the JSON that says why the command does not apply.
#[allow(clippy::type_complexity)]
pub fn replacements(
    source: &str,
    selections: &[Range],
    name: &str,
    argument: &str,
) -> Result<(Vec<(Range, String)>, Vec<Range>), &'static str> {
    let Some(command) = command(name, argument) else {
        return Err(r#"{"error":"unknown command or invalid argument"}"#);
    };
    let (replacements, after) = if let &[selection] = selections {
        let edit = crate::edit(source, selection, command);
        (edit.replacements, vec![edit.selection])
    } else {
        crate::edit_ranges(source, selections, &command)
            .ok_or(r#"{"error":"command needs a single selection"}"#)?
    };
    if crate::has_fence_marker(source)
        && crate::selection::UNAVAILABLE_IN_CODE
            .split_whitespace()
            .any(|s| s == name)
        && crate::selection_ranges(source, selections)
            .unavailable
            .split_whitespace()
            .any(|s| s == name)
    {
        return Err(r#"{"error":"command unavailable in a code block"}"#);
    }
    Ok((replacements, after))
}

fn open(replacements: &[(Range, String)]) -> String {
    let cap = 48
        + replacements
            .iter()
            .map(|(_, t)| 24 + t.len())
            .sum::<usize>();
    let mut json = String::with_capacity(cap);
    json.push_str("{\"replacements\":[");
    for (n, &(range, ref text)) in replacements.iter().enumerate() {
        push_range_open(&mut json, n, range);
        json.push(',');
        json_string(&mut json, text);
        json.push(']');
    }
    json.push_str("],");
    json
}

/// Serialize the toolbar facts carried by the `select` event.
pub fn selection(source: &str, range: Range) -> String {
    selection_with(source, range, crate::Atoms::empty())
}

/// The toolbar facts with `atoms` recognized (LLP 1045.000 D3): a selection
/// that is exactly one atom reports its source as `atom`, a link atom's
/// destination as `link`, and no `link` command.
pub fn selection_with(source: &str, range: Range, atoms: &crate::Atoms) -> String {
    let mut state = crate::selection(source, range);
    let mut atom = String::new();
    if !atoms.is_empty() && range.start < range.end {
        if let Some(a) = crate::style_with(source, None, atoms)
            .atoms
            .into_iter()
            .find(|a| a.range == range)
        {
            if !a.href.is_empty() {
                state.link = a.href;
                state.mixed = false;
            }
            if !state.unavailable.split(' ').any(|c| c == "link") {
                state.unavailable.push_str(if state.unavailable.is_empty() {
                    "link"
                } else {
                    " link"
                });
            }
            atom = a.source;
        }
    }
    facts(&state, &atom)
}

/// The toolbar facts shared by several selections.
pub fn selection_ranges(source: &str, ranges: &[Range]) -> String {
    facts(&crate::selection_ranges(source, ranges), "")
}

fn facts(state: &crate::Selection, atom: &str) -> String {
    let mut json = String::with_capacity(64 + state.formats.len() + state.link.len() + atom.len());
    json.push_str("{\"formats\":");
    json_string(&mut json, &state.formats);
    json.push_str(if state.mixed {
        ",\"mixed\":true,\"link\":"
    } else {
        ",\"mixed\":false,\"link\":"
    });
    json_string(&mut json, &state.link);
    json.push_str(",\"unavailable\":");
    json_string(&mut json, &state.unavailable);
    json.push_str(",\"atom\":");
    json_string(&mut json, atom);
    json.push('}');
    json
}

/// Source ranges for the same top-level blocks that a move can select.
#[inline]
pub fn blocks(source: &str) -> String {
    let offsets = crate::offsets::Offsets::new(source);
    let mut json = String::from("[");
    for (n, block) in crate::block_move::top_level(source).0.iter().enumerate() {
        push_range_open(&mut json, n, offsets.range16(block));
        json.push(']');
    }
    json.push(']');
    json
}
