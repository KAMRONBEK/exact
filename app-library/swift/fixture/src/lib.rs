//! The notes and test app libraries in Swift (LLP 1279, step 1 & 6e).
#[cfg(exact_swift_fixture)]
use exact_library_abi as abi;

#[cfg(exact_swift_fixture)]
extern "C" {
    /// The notes library in Swift.
    pub fn exact_library_notes_swift(platform: *const abi::Platform) -> *const abi::Library;
    /// The notes library in Swift forced onto the macOS 14 / iOS 16–17 SerialExecutor fallback.
    pub fn exact_library_notes_serial_swift(platform: *const abi::Platform) -> *const abi::Library;
    /// Test-only Swift app exercising executor, batch, and table limits.
    pub fn exact_library_careless_swift(platform: *const abi::Platform) -> *const abi::Library;
    /// Test-only Swift app verifying a reply resumes only its waiting call.
    pub fn exact_library_waiting_swift(platform: *const abi::Platform) -> *const abi::Library;
    pub fn swift_careless_take_read_at_close() -> i32;
    pub fn swift_careless_reset_close_probes();
    pub fn swift_careless_deinit_count() -> u32;
    pub fn swift_careless_bg_status() -> i32;
    pub fn swift_value_roundtrip(
        input: *const u8,
        input_length: usize,
        out: *mut u8,
        out_capacity: usize,
    ) -> isize;
    pub fn swift_value_encode_sample(out: *mut u8, out_capacity: usize) -> isize;
}
