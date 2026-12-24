//! Chooses what a failed Android build quotes from its log.

const LINES: usize = 18;

/// rustc starts a diagnostic with its level. kotlinc, javac and clang put the source position first.
fn starts(line: &str, level: &str) -> bool {
    let rustc = line
        .strip_prefix(level)
        .is_some_and(|rest| rest.starts_with([':', '[']));
    rustc || line.contains(&format!(": {level}: "))
}

/// The first compiler error, or the end of the log when no compiler reported one.
pub(super) fn cause(log: &str) -> String {
    let lines: Vec<_> = log.lines().collect();
    let Some(first) = lines.iter().position(|line| starts(line, "error")) else {
        return lines[lines.len().saturating_sub(LINES)..].join("\n");
    };
    let rest = lines[first + 1..].iter().take_while(|line| {
        !line.trim().is_empty() && !starts(line, "error") && !starts(line, "warning")
    });
    let error: Vec<_> = std::iter::once(&lines[first])
        .chain(rest)
        .copied()
        .collect();
    error[..error.len().min(LINES)].join("\n")
}
