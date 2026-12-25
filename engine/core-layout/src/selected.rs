//! Members and calls that only some builds hold.

/// What only a build for an Apple host whose plan may write `gap="-exact-system"` holds
/// ([`exact_core::style_ir::SYSTEM_SPACING`]).
#[cfg(all(target_vendor = "apple", not(exact_no_system_spacing)))]
macro_rules! system_spacing {
    ($($held:tt)*) => { $($held)* };
}
#[cfg(not(all(target_vendor = "apple", not(exact_no_system_spacing))))]
macro_rules! system_spacing {
    ($($held:tt)*) => {};
}
