//! The line that `exact check web` keeps on a terminal while it runs.

use exact_static_web::{Listen, Provisional};
use std::io::Write;
use std::sync::{Arc, Mutex, PoisonError};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[cfg(unix)]
fn columns() -> Option<usize> {
    rustix::termios::tcgetwinsize(std::io::stderr())
        .ok()
        .map(|size| usize::from(size.ws_col))
}

#[cfg(windows)]
fn columns() -> Option<usize> {
    use windows_sys::Win32::System::Console::*;
    let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
    // The console owns the handle and writes only this buffer.
    let ok = unsafe { GetConsoleScreenBufferInfo(GetStdHandle(STD_ERROR_HANDLE), &mut info) };
    if ok == 0 {
        return None;
    }
    console_columns(info.srWindow.Left, info.srWindow.Right)
}

#[cfg(any(windows, test))]
fn console_columns(left: i16, right: i16) -> Option<usize> {
    (right >= left).then(|| (i32::from(right) - i32::from(left) + 1) as usize)
}

pub(super) fn terminal(
    request: &exact_op::Request,
    interactive: bool,
) -> Option<Line<std::io::Stderr>> {
    if !interactive
        || request.flags.get("progress") != Some(&false)
        || request.flag("json")
        || contract_syntax::progress::asked()
    {
        return None;
    }
    let columns = columns().filter(|&n| n > 0).unwrap_or(80);
    (columns > 1).then(|| Line::new(std::io::stderr(), (columns - 1).min(78)))
}

/// Erases its line when it goes out of scope, before the result is printed.
pub(super) struct Line<W: Write>(Arc<Mutex<State<W>>>);

struct State<W> {
    out: W,
    findings: usize,
    width: usize,
    shown: bool,
}

impl<W: Write> State<W> {
    fn show(&mut self, text: &str) {
        let mut line = String::new();
        let mut remaining = self.width;
        for cluster in text.graphemes(true) {
            let shown = if cluster.starts_with(char::is_control) {
                " "
            } else {
                cluster
            };
            let Some(rest) = remaining.checked_sub(shown.width()) else {
                break;
            };
            remaining = rest;
            line.push_str(shown);
        }
        line.extend(std::iter::repeat_n(' ', remaining));
        line.insert(0, '\r');
        self.shown = true;
        // A closed terminal does not stop the check.
        let _ = self.out.write_all(line.as_bytes());
        let _ = self.out.flush();
    }

    fn erase(&mut self) {
        if self.shown {
            self.show("");
            self.shown = false;
            let _ = write!(self.out, "\r");
            let _ = self.out.flush();
        }
    }
}

impl<W: Write + Send + 'static> Line<W> {
    pub(super) fn new(out: W, width: usize) -> Self {
        Self(Arc::new(Mutex::new(State {
            out,
            findings: 0,
            width,
            shown: false,
        })))
    }

    pub(super) fn listen(&self) -> Listen {
        let state = self.0.clone();
        Arc::new(move |heard| {
            let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
            let text = match heard {
                Provisional::Finding(d) => {
                    state.findings += 1;
                    let place = (d.range.as_ref())
                        .map_or_else(String::new, |at| format!("{}:{} ", at.file, at.line));
                    format!("{} so far: {place}{}", state.findings, d.message)
                }
                Provisional::Cleared => return state.erase(),
                Provisional::Again(findings) => {
                    state.findings = 0;
                    format!("{findings} found. A second check may clear them")
                }
            };
            state.show(&text);
        })
    }
}

impl<W: Write> Drop for Line<W> {
    fn drop(&mut self) {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        state.erase();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: usize = 48;

    #[test]
    fn only_an_interactive_check_uses_the_terminal_line() {
        for args in [
            ["check", "web", "--json"],
            ["check", "web", "--progress"],
            #[cfg(unix)]
            ["verify", "--target", "web"],
        ] {
            let (_, request) = crate::parse::parse(
                &crate::grammar(),
                &args.map(String::from),
                std::path::Path::new("."),
            )
            .unwrap();
            assert!(terminal(&request, true).is_none(), "{args:?}");
        }
    }

    #[derive(Clone, Default)]
    struct Terminal(Arc<Mutex<Vec<u8>>>);
    impl Write for Terminal {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().write(bytes)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_cleared_retry_is_erased_immediately() {
        let terminal = Terminal::default();
        let line = Line::new(terminal.clone(), WIDTH);
        line.listen()(Provisional::Again(1));
        line.listen()(Provisional::Cleared);
        assert!(terminal.0.lock().unwrap().ends_with(b" \r"));
        drop(line);
        let bytes = terminal.0.lock().unwrap();
        let rows = bytes.split(|b| *b == b'\r').collect::<Vec<_>>();
        assert_eq!(rows.len(), 4, "{rows:?}");
        assert!(rows[2].iter().all(|b| *b == b' '));
        assert!(rows[3].is_empty());
    }

    #[test]
    fn a_new_check_starts_its_count_at_one() {
        let terminal = Terminal::default();
        let line = Line::new(terminal.clone(), WIDTH);
        let listen = line.listen();
        let d = exact_diag::Diagnostic::new(exact_diag::ids::CHECK_FINDING, "error");
        listen(Provisional::Finding(&d));
        listen(Provisional::Again(1));
        listen(Provisional::Finding(&d));
        drop(line);
        let bytes = terminal.0.lock().unwrap();
        assert_eq!(
            String::from_utf8_lossy(&bytes).matches("1 so far").count(),
            2
        );
    }

    #[test]
    fn the_line_names_the_last_finding_and_leaves_nothing_behind() {
        let terminal = Terminal::default();
        let shown = || String::from_utf8(terminal.0.lock().unwrap().clone()).unwrap();
        drop(Line::new(terminal.clone(), WIDTH));
        assert_eq!(shown(), "");

        let line = Line::new(terminal.clone(), WIDTH);
        let mut finding = exact_diag::Diagnostic::new(
            exact_diag::ids::CHECK_FINDING,
            format!("The width\nneeds é 画{}", "❤️".repeat(200)),
        );
        finding.range = Some(exact_diag::Range::in_text("app.contract", "a\nb", 2, 3));
        let listen = line.listen();
        listen(Provisional::Finding(&finding));
        listen(Provisional::Again(1));
        drop(line);
        let rows = shown();
        let rows: Vec<_> = rows.split('\r').collect();
        assert!(
            rows[1].starts_with("1 so far: app.contract:2 The width needs é 画"),
            "{rows:?}"
        );
        assert!(rows[2].starts_with("1 found. A second"), "{rows:?}");
        assert!(
            rows[1..4].iter().all(|row| row.width() == WIDTH),
            "{rows:?}"
        );
        assert_eq!((rows[3].trim(), rows[4], rows.len()), ("", "", 5));
    }

    #[test]
    fn console_columns_are_a_positive_distance() {
        assert_eq!(console_columns(3, 82), Some(80));
        assert_eq!(console_columns(5, 3), None);
        assert_eq!(console_columns(0, i16::MAX), Some(32768));
    }

    #[test]
    fn combining_marks_do_not_take_a_column() {
        let mut state = State {
            out: Vec::new(),
            findings: 0,
            width: 4,
            shown: false,
        };
        state.show("e\u{301}te\u{301}!");
        assert_eq!(
            String::from_utf8(state.out).unwrap(),
            "\re\u{301}te\u{301}!"
        );
    }
}
