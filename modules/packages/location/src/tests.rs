use super::*;

#[test]
fn a_visible_screen_can_ask_without_a_press() {
    check(schema());
}

#[test]
#[should_panic(expected = "a hidden screen read the position")]
fn seeded_background_reading() {
    let mut seeded = schema();
    seeded.operations[0].requires_foreground = false;
    check(seeded);
}

#[test]
#[should_panic(expected = "a failure can carry no position")]
fn seeded_failure_with_a_position() {
    let mut seeded = schema();
    seeded.shapes[1].fields[1].optional = false;
    check(seeded);
}

fn check(schema: ModuleSchema) {
    use exact_module_door::{
        lease::HostCoordinatorRegistry, Binding, CallOrigin, DoorError, ModuleDoor,
        PermissionState, SessionGrants,
    };

    schema.validate().unwrap();
    let result = schema
        .shapes
        .iter()
        .find(|s| s.name == "GeolocationResult")
        .unwrap();
    let coords = result.fields.iter().find(|f| f.name == "coords").unwrap();
    assert!(coords.optional, "a failure can carry no position");

    let mut grants = SessionGrants::default();
    grants.allow_capability("geolocation");
    let mut door = ModuleDoor::new(1, 1, Target::Ios, vec![schema], grants, false).unwrap();
    door.bind_package(
        PACKAGE_ID,
        "default",
        Binding::Double,
        [CORE.into()].into(),
        true,
        PermissionState::Granted,
    )
    .unwrap();
    let mut host = HostCoordinatorRegistry::default();
    for op in [POSITION, PERMISSION] {
        let mut ask = |foreground| {
            door.admit_call(
                &mut host,
                PACKAGE_ID,
                op,
                &Default::default(),
                1,
                CallOrigin::App,
                false,
                foreground,
                false,
                None,
                None,
            )
        };
        assert!(
            matches!(ask(false), Err(DoorError::ForegroundRequired { .. })),
            "a hidden screen read the position"
        );
        ask(true).unwrap();
    }
}
