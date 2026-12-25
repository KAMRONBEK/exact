//! Page fields shared with native host sampling.
pub use exact_plan::page::*;
use exact_plan::{bytecode::Instruction, Opcode, Plan, StrId};

/// Whether `ops[at]` is a `share` or sound command that never runs on `host`, which can share no
/// picture: an `if` around it tests an `exactPage()` field that has one value there.
pub fn skips_command(plan: &Plan, ops: &[Instruction], at: usize, host: &str) -> bool {
    use Opcode::{Eq, Field, Jump, JumpIfFalse, JumpIfNone, LoadResource, Ne, Not, Str};
    let op = &ops[at];
    if op.op != Opcode::Command {
        return false;
    }
    let name = plan.str(StrId(op.args[0] as u32));
    if name != "share" && !exact_plan::SOUND_COMMANDS.contains(&name) {
        return false;
    }
    let field = |page: &Instruction, field: &Instruction| {
        let row = (page.op == LoadResource && field.op == Field)
            .then(|| &plan.resources[page.args[0] as usize])
            .filter(|row| plan.str(row.source) == SOURCE)?;
        let id = plan
            .type_(row.ty)
            .fields
            .iter()
            .nth(field.args[0] as usize)?;
        Some(plan.str(plan.field(id).name))
    };
    // The first instruction of the test, and what it answers on `host`.
    let answer = |test: &[Instruction]| match test {
        [.., page, name] if field(page, name) == Some("canSharePictures") => Some((page.pc, false)),
        [.., page, name, not] if not.op == Not => {
            (field(page, name) == Some("canSharePictures")).then_some((page.pc, true))
        }
        [.., a, b, c, same] if matches!(same.op, Eq | Ne) => {
            let (named, page, name) = if a.op == Str { (a, b, c) } else { (c, a, b) };
            let here = named.op == Str && plan.str(StrId(named.args[0] as u32)) == host;
            (named.op == Str && field(page, name) == Some("platform"))
                .then_some((a.pc, here == (same.op == Eq)))
        }
        _ => None,
    };
    let pc = ops[at].pc as u64;
    ops[..at].iter().enumerate().any(|(test, branch)| {
        let otherwise = branch.args[0];
        if branch.op != JumpIfFalse {
            return false;
        }
        let Some((start, answer)) = answer(&ops[..test]) else {
            return false;
        };
        // A jump into the test brings the value of another expression, as in `a ? b : test`.
        let joined = ops[..test].iter().any(|op| {
            matches!(op.op, Jump | JumpIfFalse | JumpIfNone)
                && (start as u64 + 1..=branch.pc as u64).contains(&op.args[0])
        });
        !joined
            && if answer {
                ops[..at]
                    .windows(2)
                    .any(|w| w[0].op == Jump && w[1].pc as u64 == otherwise && pc < w[0].args[0])
            } else {
                pc < otherwise
            }
    })
}

#[cfg(test)]
mod tests {
    use super::Page;

    #[test]
    fn bits_round_trip_and_zero_is_the_default() {
        assert_eq!(Page::from_bits(0), Page::default());
        for bits in (0..2048).chain([1 << 16, 3 << 16 | 1024, 1 << 13, !0xC000, !0x8000, !0]) {
            assert_eq!(Page::from_bits(bits).bits(), bits);
        }
        // LLP 1133.025 D11 item 7: background follows hidden unless told.
        assert!(Page::from_bits(1).in_background());
        assert!(!Page::from_bits(1 | 1 << 14).in_background());
        assert!(Page::from_bits(1 << 14 | 1 << 15).in_background());
        assert!(!Page::from_bits(1 << 14 | 1 << 15).hidden);
        // Put away, then back once: bit 10 and the count above bit 16.
        assert_eq!(
            Page::default().field("frozen"),
            Some(exact_plan::Value::Bool(false))
        );
        assert_eq!(
            Page::from_bits(128).field("frozen"),
            Some(exact_plan::Value::Bool(true))
        );
        let away = Page::from_bits(1024);
        assert!(away.persisted && away.restores == 0);
        assert_eq!(
            Page::from_bits(2 << 16).field("restores"),
            Some(exact_plan::Value::Number(2.0))
        );
        assert_eq!(away.field("persisted"), Some(exact_plan::Value::Bool(true)));
        assert_eq!(
            Page::default().field("restores"),
            Some(exact_plan::Value::Number(0.0))
        );
        // Bits 11–12, zero `high`, beside `persisted` (bit 10).
        assert_eq!(Page::default().gpu_tier(), "high");
        assert_eq!(Page::from_bits(1 << 11).gpu_tier(), "mid");
        assert_eq!(Page::from_bits(2 << 11 | 1024).gpu_tier(), "low");
        assert!(Page::from_bits(2 << 11 | 1024).persisted);
        for bits in [1 << 11, 2 << 11 | 1024 | 5 << 16] {
            assert_eq!(Page::from_bits(bits).bits(), bits);
        }
        let page = Page::from_bits(0b1111);
        assert!(page.hidden && !page.on_line && page.can_share && page.can_open_files);
        assert!(!Page::from_bits(0b111).can_open_files);
        let files = Page::from_bits(256);
        assert!(files.can_share_files && !files.can_share_pictures && !files.can_share);
        assert!(Page::from_bits(512).can_share_pictures);
        // LLP 1020.002 D1: bit 13, the web's zero `false`.
        assert!(Page::from_bits(1 << 13).iframe_partition && !Page::default().iframe_partition);
        assert_eq!(
            Page::from_bits(1 << 13).field("iframePartition"),
            Some(exact_plan::Value::Bool(true))
        );
        assert_eq!(
            Page::from_bits(2 << 5).field("navigationType"),
            Some(exact_plan::Value::str("reload"))
        );
        assert_eq!(
            Page::default().field("navigationType"),
            Some(exact_plan::Value::str(""))
        );
        assert_eq!(page.visibility_state(), "hidden");
        // Bit 4 says the page has no focus, so zero (the bake's) has it.
        assert!(page.has_focus && Page::default().has_focus);
        assert!(!Page::from_bits(16).has_focus);
        assert_eq!(
            Page::from_bits(16).field("hasFocus"),
            Some(exact_plan::Value::Bool(false))
        );
    }
}
