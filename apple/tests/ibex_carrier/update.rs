use super::{compile_module, CONTRACT};
#[cfg(exact_update_script)]
use exact_apple_session::update_script;
#[cfg(not(exact_update_script))]
#[path = "../../src/update_script.rs"]
mod update_script;

#[test]
fn a_staged_module_must_answer_the_calls_left_by_compiled_code() {
    let mut error = [0; 1];
    assert!(!unsafe {
        update_script::exact_ibex_update_loads(
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            error.as_mut_ptr(),
            error.len(),
        )
    });

    let plan = contract::compile(CONTRACT).unwrap().encode();
    let other = compile_module("app.ts", "export function title() {return 'Title'}").unwrap();
    let check = |plan: &[u8], native: &str| {
        let mut error = [0; 512];
        let loaded = unsafe {
            update_script::exact_ibex_update_loads(
                plan.as_ptr(),
                plan.len(),
                other.bytes.as_ptr(),
                other.bytes.len(),
                native.as_ptr(),
                native.len(),
                error.as_mut_ptr(),
                error.len(),
            )
        };
        (loaded, String::from_utf8_lossy(&error).into_owned())
    };
    let (loaded, message) = check(&[], "");
    assert!(!loaded && message.starts_with('\0'), "{message}");
    let (loaded, message) = check(&plan, "title");
    assert!(!loaded && message.contains("countChars"), "{message}");
    assert!(check(&plan, "countChars").0);
}
