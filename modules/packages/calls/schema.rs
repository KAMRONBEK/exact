use super::*;

pub const PACKAGE_ID: &str = "@exact/calls";
pub const WATCHOS: (&str, &[&str]) = (PACKAGE_ID, &["callEvents"]);
pub const PUSH: &str = "device.calls-push";

pub fn schema() -> ModuleSchema {
    let (interface, _) =
        parse::read(include_str!("module.contract"), PACKAGE_ID).expect("calls interface");
    let mut schema = interface.schema;
    native_targets(
        &mut schema,
        |target| (target == Target::Ios).then_some(("PushKit and CallKit", None)),
        "Use @exact/calls on iOS. Remove callEvents on this host.",
    );
    let core = &mut schema.slices[0];
    core.link_unit = "exact_pkg_calls".into();
    core.contributions = vec![BundleContribution::AdapterSources {
        target: Target::Ios,
        paths: vec!["swift/Calls.swift".into()],
    }];
    schema
}
