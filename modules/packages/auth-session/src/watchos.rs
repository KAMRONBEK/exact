use super::*;

pub const PACKAGE_ID: &str = "@exact/auth-session";
pub const WATCHOS: (&str, &[&str]) = (PACKAGE_ID, &["openAuthSession"]);

pub fn linked(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
) -> Result<ModuleSchema, String> {
    linked_slice(
        plan,
        id,
        schema,
        &[("core", WATCHOS.1)],
        include_bytes!("../../../registry/declarations/auth-session.json"),
    )
}
