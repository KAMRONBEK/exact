use super::push_u32;
#[cfg(exact_field_commands)]
use exact_core_engine::RangeMode;
use exact_core_engine::{HostCommand as Command, RevealPosition::*};

pub(super) fn encode(buf: &mut Vec<u8>, commands: &mut Vec<Command>) {
    if commands.is_empty() {
        return;
    }
    push_u32(buf, 0x4558_5256); // EXRV
    push_u32(buf, commands.len() as u32);
    // Field commands point into the UTF-8 tail relative to the first row.
    #[cfg(all(exact_field_commands, any(exact_markdown_field, exact_set_range_text)))]
    let (rows, mut texts) = (commands.len() * 24, Vec::new());
    for command in commands.drain(..) {
        let words = match command {
            Command::RevealInsets(id, edges) => {
                let [t, r, b, l] = edges.map(|v| v as u32);
                [id, 0, t, r, b, l]
            }
            Command::Reveal(
                id,
                Align {
                    block,
                    inline,
                    smooth,
                },
            ) => [id, 1, block.into(), inline.into(), smooth.into(), 0],
            Command::Reveal(id, Offset(bits)) => [id, 2, bits, 0, 0, 0],
            #[cfg(any(not(exact_core_product), exact_reveal_results))]
            Command::RevealTicket(ticket, target) => [ticket, 16, target as u32, 0, 0, 0],
            Command::ScrollBy(id, [x, y]) => [id, 17, x, y, 0, 0],
            Command::Focus(id) => [id, 3, 0, 0, 0, 0],
            #[cfg(all(exact_native, exact_android_canvas, exact_choice_keys))]
            Command::ChoiceFocus(id) => [id, 12, 0, 0, 0, 0],
            Command::Blur => [0, 4, 0, 0, 0, 0],
            #[cfg(exact_field_commands)]
            Command::BlurField(id) => [id, 4, 0, 0, 0, 0],
            // Focus the field, then select from the start to past any end.
            #[cfg(exact_field_commands)]
            Command::SelectText(id) => [id, 6, 0, i32::MAX as u32, 0, 0],
            #[cfg(exact_field_commands)]
            Command::TextRange(id, range) => {
                let [start, end] = range.offsets.map(|at| at.min(i32::MAX as u32));
                let start = start.min(end);
                // The second offset is the end that moves when a person extends the selection.
                let [anchor, focus] = if range.mode == RangeMode::Backward {
                    [end, start]
                } else {
                    [start, end]
                };
                [id, 5, anchor, focus, 0, 0]
            }
            #[cfg(all(exact_field_commands, exact_set_range_text))]
            Command::ReplaceText(id, edit) => {
                let [start, end] = edit.range.map_or([u32::MAX; 2], |range| {
                    range.map(|at| at.min(i32::MAX as u32))
                });
                let at = (rows + texts.len()) as u32;
                texts.extend_from_slice(edit.text.as_bytes());
                [
                    id,
                    8 + edit.selection as u32,
                    at,
                    edit.text.len() as u32,
                    start,
                    end,
                ]
            }
            #[cfg(all(exact_field_commands, exact_markdown_field))]
            Command::Format(id, words) => {
                let text = words.join("\n");
                let at = (rows + texts.len()) as u32;
                texts.extend_from_slice(text.as_bytes());
                [id, 7, at, text.len() as u32, 0, 0]
            }
            _ => unreachable!("only list and field commands enter this tail"),
        };
        buf.extend(words.into_iter().flat_map(u32::to_le_bytes));
    }
    #[cfg(all(exact_field_commands, any(exact_markdown_field, exact_set_range_text)))]
    buf.append(&mut texts);
}
