pub const PACKAGE_ID: &str = "@exact/local-network";
pub const WATCHOS: (&str, &[&str]) = (PACKAGE_ID, &[NEARBY]);
pub const NEARBY: &str = "nearbyServices";
pub const CORE: &str = "core";
/// One `app.json` grant names one service type, as in `net.dns-sd _example._tcp`.
pub const GRANT: &str = "net.dns-sd";
