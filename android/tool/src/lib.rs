include!("tool.rs");

#[cfg(all(test, unix))]
include!("tool_tests.rs");
