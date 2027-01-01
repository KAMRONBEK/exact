//! Memory used by the current command, including all of its workers.

#[cfg(target_os = "macos")]
#[path = "../../../apple/inputs/reclaim.rs"]
mod reclaim;

#[cfg(target_os = "macos")]
mod system {
    pub use super::reclaim::release_malloc_pages as release;
    use std::ffi::c_void;

    // malloc_statistics_t in <malloc/malloc.h>.
    #[repr(C)]
    #[derive(Default)]
    struct Statistics {
        blocks_in_use: u32,
        size_in_use: usize,
        max_size_in_use: usize,
        size_allocated: usize,
    }

    extern "C" {
        fn malloc_zone_statistics(zone: *mut c_void, stats: *mut Statistics);
    }

    pub fn usage() -> Option<(usize, u64)> {
        let mut stats = Statistics::default();
        // SAFETY: null requests the sum for all zones. The buffer matches the query.
        unsafe { malloc_zone_statistics(std::ptr::null_mut(), &mut stats) };
        Some((stats.size_in_use, exact_diag::memory::bytes()?))
    }
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod system {
    pub fn release() {
        // SAFETY: no pointers. Zero asks for no extra space at the end of the heap.
        unsafe { libc::malloc_trim(0) };
    }

    pub fn usage() -> Option<(usize, u64)> {
        // Resolve at run time so the command still runs on glibc before 2.33.
        // SAFETY: mallinfo2 takes no arguments and returns the allocator's snapshot by value.
        let heap = unsafe {
            let symbol = libc::dlsym(libc::RTLD_DEFAULT, c"mallinfo2".as_ptr());
            if symbol.is_null() {
                return None;
            }
            let read: unsafe extern "C" fn() -> libc::mallinfo2 = std::mem::transmute(symbol);
            read()
        };
        let totals = std::fs::read_to_string("/proc/self/smaps_rollup").ok()?;
        let kib = |name: &str| {
            totals.lines().find_map(|line| {
                line.strip_prefix(name)?
                    .split_whitespace()
                    .next()?
                    .parse::<u64>()
                    .ok()
            })
        };
        Some((
            heap.uordblks + heap.hblkhd,
            (kib("Pss:")? + kib("SwapPss:")?) * 1024,
        ))
    }
}

#[cfg(not(any(target_os = "macos", all(target_os = "linux", target_env = "gnu"))))]
mod system {
    pub fn release() {}
    pub fn usage() -> Option<(usize, u64)> {
        None
    }
}

pub use system::{release, usage};
