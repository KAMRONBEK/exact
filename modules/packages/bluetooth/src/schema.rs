//! Foreground GATT central (LLP 1172.008.000 §3.6).
use super::*;

pub const PACKAGE_ID: &str = "@exact/bluetooth";
pub const WATCHOS: (&str, &[&str]) = (
    PACKAGE_ID,
    &[
        "requestBluetooth",
        "write",
        "state",
        "scan",
        "notifications",
    ],
);
pub const LEGACY: [&str; 3] = [
    "android.permission.BLUETOOTH",
    "android.permission.BLUETOOTH_ADMIN",
    "android.permission.ACCESS_FINE_LOCATION",
];

pub fn schema() -> ModuleSchema {
    let (interface, _) =
        parse::read(include_str!("../module.contract"), PACKAGE_ID).expect("Bluetooth interface");
    let mut schema = interface.schema;
    schema.doc =
        "Find nearby Bluetooth LE peripherals and exchange packets while the app is visible."
            .into();
    native_targets(
        &mut schema,
        |target| match target {
            Target::Ios => Some(("CoreBluetooth", None)),
            Target::Android => Some(("BluetoothGatt", None)),
            _ => None,
        },
        "Use @exact/bluetooth in a standalone iOS or Android app. Omit the strap on this host.",
    );
    for target in &mut schema.providers[0].targets {
        target.receipt_class = ReceiptClass::PeripheralRig;
    }
    let slice = &mut schema.slices[0];
    slice.link_unit = "exact_pkg_bluetooth".into();
    let device = exact_plan_analysis::device::DEVICES
        .iter()
        .find(|d| d.name == "bluetooth")
        .unwrap();
    for key in device.ios {
        slice.contributions.push(BundleContribution::InfoPlist {
            key: (*key).into(),
            value: "Connect to a Bluetooth device you choose.".into(),
        });
    }
    for name in device.android.iter().copied().chain([LEGACY[2]]) {
        slice
            .contributions
            .push(BundleContribution::AndroidPermission { name: name.into() });
    }
    slice
        .contributions
        .push(BundleContribution::AndroidBluetoothScanNeverForLocation);
    for (target, dir, ext) in [
        (Target::Ios, "swift", "swift"),
        (Target::Android, "android", "kt"),
    ] {
        slice
            .contributions
            .push(BundleContribution::AdapterSources {
                target,
                paths: ["Central", "Bluetooth"]
                    .map(|name| format!("{dir}/{name}.{ext}"))
                    .into(),
            });
    }
    schema
}

pub fn linked(plan: &exact_plan::Plan, id: &str) -> Result<ModuleSchema, String> {
    let schema = schema();
    let names: Vec<_> = schema
        .operations
        .iter()
        .map(|op| op.name.as_str())
        .chain(schema.streams.iter().map(|s| s.name.as_str()))
        .collect();
    // The provider implements the whole slice and needs every stream's input type.
    linked_slice(
        plan,
        id,
        schema.clone(),
        &[("core", &names)],
        include_bytes!("../../../registry/declarations/bluetooth.json"),
    )?;
    Ok(schema)
}
