//! Direct CLI entrypoint for linked Apple TypeScript builds (`--check <target_os>`),
//! executing the single gate implementation in `build.rs`.

#![forbid(unsafe_code)]

#[path = "../../build.rs"]
mod gate;

fn main() -> std::process::ExitCode {
    gate::run()
}
