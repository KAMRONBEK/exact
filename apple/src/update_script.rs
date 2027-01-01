#[path = "update_pair.rs"]
mod pair;

/// Verify callable exports without invoking a source. Only the installed app
/// supplies the space-separated list of names answered by its compiled code.
///
/// # Safety
/// Each nonempty input is readable for its stated length. The caller provides
/// a zeroed error buffer writable for `capacity` bytes.
#[no_mangle]
pub unsafe extern "C" fn exact_ibex_update_loads(
    plan: *const u8,
    plan_len: usize,
    ibc: *const u8,
    len: usize,
    native: *const u8,
    native_len: usize,
    error: *mut u8,
    capacity: usize,
) -> bool {
    if plan.is_null()
        || plan_len == 0
        || ibc.is_null()
        || len == 0
        || error.is_null()
        || (native_len != 0 && native.is_null())
    {
        return false;
    }
    let names = if native_len == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(native, native_len)
    };
    let result = pair::check::<
        { cfg!(exact_update_collection) },
        {
            cfg!(any(
                exact_update_http,
                all(not(exact_update_collection), exact_app_http)
            ))
        },
        { cfg!(exact_app_secrets) },
        { cfg!(exact_app_direct) },
    >(
        std::slice::from_raw_parts(plan, plan_len),
        std::slice::from_raw_parts(ibc, len),
        names,
    );
    let Err(why) = result else { return true };
    std::ptr::copy_nonoverlapping(why.as_ptr(), error, capacity.min(why.len()));
    false
}
