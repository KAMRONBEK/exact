//! The stack of the compiler's programs.

use std::process::ExitCode;

/// Runs `program`, all that a compiler program does. Windows gets a thread of 8 MiB; elsewhere the
/// program runs on the caller's thread.
///
/// @ref LLP 1035.005 D2 — Windows reserves 1 MiB for a main thread, on which a debug build cannot
/// compile the supported 256-site depth.
pub fn with_compiler_stack(program: fn() -> ExitCode) -> ExitCode {
    if cfg!(not(windows)) {
        return program();
    }
    std::thread::Builder::new()
        .name("compiler".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(program)
        .expect("cannot start the compiler's thread")
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}
