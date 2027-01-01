//! The compiler process's current charge on the build machine. No peak or child processes.

#[cfg(target_os = "macos")]
pub const METRIC: &str = "physical footprint";
#[cfg(windows)]
pub const METRIC: &str = "private bytes";
#[cfg(not(any(target_os = "macos", windows)))]
pub const METRIC: &str = "resident memory";

#[cfg(target_os = "macos")]
pub fn bytes() -> Option<u64> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage_info_v2>::zeroed();
    // The flavor selects this exact record size. Only a successful call initializes it.
    let status = unsafe {
        libc::proc_pid_rusage(
            std::process::id() as i32,
            libc::RUSAGE_INFO_V2,
            usage.as_mut_ptr().cast(),
        )
    };
    (status == 0).then(|| unsafe { usage.assume_init() }.ri_phys_footprint)
}

#[cfg(windows)]
pub fn bytes() -> Option<u64> {
    use windows_sys::Win32::System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
        Threading::GetCurrentProcess,
    };
    let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = std::mem::size_of_val(&counters) as u32;
    counters.cb = size;
    // The extended record includes PrivateUsage when its full size is passed.
    let read =
        unsafe { GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut counters).cast(), size) };
    (read != 0).then_some(counters.PrivateUsage as u64)
}

#[cfg(target_os = "linux")]
pub fn bytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let rss = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))?;
    rss.split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?
        .checked_mul(1024)
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn bytes() -> Option<u64> {
    None
}
