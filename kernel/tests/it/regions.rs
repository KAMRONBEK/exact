//! The retired layout-region `env()` forms (LLP 1123 D10): every
//! `env(-exact-<region>-inset-<edge>)` is refused by name with its `var()`
//! replacement, while `Env::regions` continues to store host-reported
//! region insets for telemetry and validates finiteness.

use exact_kernel::style::env::{self, EnvRefusal, ENV_NAMES};
use exact_kernel::{
    Edge, Env, Kernel, KernelError, LayoutError, Region, StyleId, StyleProps, StyleValue,
    StyleValueError,
};

fn reported() -> [[f32; 4]; 5] {
    std::array::from_fn(|r| std::array::from_fn(|e| (10 * r + e + 1) as f32))
}

#[test]
fn every_retired_region_env_refuses_naming_its_var_replacement() {
    for region in Region::ALL {
        for edge in Edge::ALL {
            let name = format!("{}{}", region.prefix(), edge.name());
            let want_var = format!("var(-{name})");
            let expected = EnvRefusal::RetiredRegion(region, edge);
            assert!(
                expected.reason().contains(&want_var),
                "{}: {}",
                name,
                expected.reason()
            );
            for text in [
                format!("env({name})"),
                format!("calc(env({name}) + 2px)"),
                format!("max(16px, env({name}))"),
                format!("env({name}, 8px)"),
            ] {
                let mut props = StyleProps::default();
                let err = props
                    .set_dynamic(StyleId::PaddingLeft, &StyleValue::Text(text.clone().into()))
                    .expect_err(&text);
                assert_eq!(
                    err,
                    StyleValueError::BadEnv {
                        style: StyleId::PaddingLeft,
                        refusal: expected,
                    },
                    "{text}"
                );
            }
        }
        assert!(
            !ENV_NAMES.iter().any(|(n, _)| *n == region.prefix()),
            "retired prefix still listed in ENV_NAMES: {}",
            region.prefix()
        );
    }
}

#[test]
fn a_misspelled_region_is_refused_by_name() {
    for text in [
        "env(-exact-layout-margins-inset-middle)",
        "env(-exact-layout-margin-inset-left)",
        "env(-exact-safe-area-inset-left)",
    ] {
        assert_eq!(env::parse(text), Err(EnvRefusal::UnknownVariable), "{text}");
    }
}

#[test]
fn env_stores_and_validates_reported_regions() {
    let mut kernel = Kernel::with_monospace();
    let regions = reported();
    let _ = kernel
        .set_env(kernel.env().with_regions(Some(regions)))
        .unwrap();
    assert_eq!(kernel.env().regions, Some(regions));
    let mut bad = reported();
    bad[3][2] = f32::INFINITY;
    assert_eq!(
        kernel.set_env(Env::default().with_regions(Some(bad))),
        Err(KernelError::from(LayoutError::InvalidEnv))
    );
    assert_eq!(kernel.env().regions, Some(regions));
}
