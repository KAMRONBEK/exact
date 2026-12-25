//! Borrow UTF-8 source for one operation. All editor offsets on the wire are UTF-16.
use exact_markdown::{wire, BlockMove, Range};
use std::ffi::{c_char, CStr, CString};

/// `ranges` holds a start and an end for each of `count` selections.
/// An empty command requests styles for at most one. Without a selection, all syntax is hidden.
/// `atoms`, or `tokens` in a plain field, takes the field's kinds, a newline and its faces as
/// the argument.
///
/// # Safety
/// The source points to `len` readable bytes, and `ranges` to `2 * count` offsets. Command and argument are terminated C strings.
/// Release a non-null result exactly once with `exact_mac_markdown_free`.
#[no_mangle]
pub unsafe extern "C" fn exact_mac_markdown(
    source: *const c_char,
    len: usize,
    ranges: *const u32,
    count: usize,
    command: *const c_char,
    argument: *const c_char,
) -> *mut c_char {
    let bytes = unsafe { std::slice::from_raw_parts(source.cast(), len) };
    let (Ok(source), Ok(command), Ok(argument)) = (
        std::str::from_utf8(bytes),
        unsafe { CStr::from_ptr(command) }.to_str(),
        unsafe { CStr::from_ptr(argument) }.to_str(),
    ) else {
        return std::ptr::null_mut();
    };
    #[cfg(exact_inline_atoms)]
    if matches!(command, "atoms" | "tokens") {
        let (kinds, faces) = argument.split_once('\n').unwrap_or_default();
        let json = wire::atoms(source, kinds, faces, command == "tokens");
        return CString::new(json).map_or(std::ptr::null_mut(), CString::into_raw);
    }
    let selections: Vec<Range> = (0..count)
        .map(|n| unsafe { Range::new(*ranges.add(2 * n), *ranges.add(2 * n + 1)) })
        .collect();
    let json = if command.is_empty() {
        wire::style(source, selections.first().copied())
    } else if command == "selection" {
        wire::selection_ranges(source, &selections)
    } else {
        wire::edit_ranges(source, &selections, command, argument)
    };
    CString::new(json).map_or(std::ptr::null_mut(), CString::into_raw)
}

/// Move the Markdown block that holds the selection: 0 up, 1 down, n + 2 to gap n. The result
/// always has an `announcement`. It has no `replacements` if nothing moves.
///
/// # Safety
/// The source points to `len` readable bytes. Release a non-null result exactly once with
/// `exact_mac_markdown_free`.
#[no_mangle]
pub unsafe extern "C" fn exact_mac_block_move(
    source: *const c_char,
    len: usize,
    start: u32,
    end: u32,
    target: u32,
) -> *mut c_char {
    let bytes = unsafe { std::slice::from_raw_parts(source.cast(), len) };
    let Ok(source) = std::str::from_utf8(bytes) else {
        return std::ptr::null_mut();
    };
    let selection = Range::new(start, end);
    let to = match target {
        0 => BlockMove::Up,
        1 => BlockMove::Down,
        gap => BlockMove::ToGap(gap as usize - 2),
    };
    let mut json = String::from("{\"announcement\":");
    wire::json_string(&mut json, &to.announcement(source, selection));
    match to.edit(source, selection) {
        Some(edit) => json.extend([",", &wire::changes(&edit)[1..]]),
        None => json.push('}'),
    }
    CString::new(json).map_or(std::ptr::null_mut(), CString::into_raw)
}

/// # Safety
/// `json` is an outstanding allocation from one of the functions above.
#[no_mangle]
pub unsafe extern "C" fn exact_mac_markdown_free(json: *mut c_char) {
    drop(unsafe { CString::from_raw(json) });
}

#[cfg(test)]
mod tests;
