//! Give unused allocator pages back to macOS (LLP 1252 §8 and LLP 1243.001 D6).
use std::ffi::{c_char, c_void};

const RTLD_DEFAULT: *mut c_void = (-2isize) as *mut c_void;

extern "C" {
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    pub(super) static mach_task_self_: u32;
    fn malloc_zone_pressure_relief(zone: *mut c_void, goal: usize) -> usize;
}

pub fn release_malloc_pages() {
    unsafe {
        malloc_zone_pressure_relief(std::ptr::null_mut(), 0);
        // Older systems have a different flush ABI. The accounting trap arrived
        // with the four-argument routine in mach/mach_vm.defs on macOS 26.
        let trap = c"mach_vm_reclaim_update_kernel_accounting_trap";
        if dlsym(RTLD_DEFAULT, trap.as_ptr()).is_null() {
            return;
        }
        let flush = dlsym(
            RTLD_DEFAULT,
            c"mach_vm_deferred_reclamation_buffer_flush".as_ptr(),
        );
        if !flush.is_null() {
            let flush: unsafe extern "C" fn(u32, u32, *mut u64, *mut u64) -> i32 =
                std::mem::transmute(flush);
            // Borrow the process's send right. Acquiring one per turn would leak it.
            let (mut reclaimed, mut next_deadline) = (0, 0);
            flush(
                mach_task_self_,
                u32::MAX,
                &mut reclaimed,
                &mut next_deadline,
            );
        }
    }
}
