//! The pinned deterministic-math profile.
//!
//! @ref LLP 1003 §5 (determinism)
//!
//! Every transcendental the evaluator calls routes through this module, so the
//! same transition advanced to the same time produces the same bits on every
//! target this crate compiles for. Rust does not contract separate
//! multiply/add expressions into FMA, so the authored rounding survives too.

/// The `libm` release whose software kernels define the profile.
pub const LIBM_PINNED_VERSION: &str = "0.2.16";

pub use libm::{atan2, cbrt, log, pow};

/// Deterministic software exponential.
#[inline]
pub fn exp(x: f64) -> f64 {
    libm::exp(x)
}

/// Deterministic `exp(x) - 1`, retaining small differences.
#[inline]
pub fn expm1(x: f64) -> f64 {
    libm::expm1(x)
}

/// Deterministic software sine.
#[inline]
pub fn sin(x: f64) -> f64 {
    libm::sin(x)
}

/// Deterministic software cosine.
#[inline]
pub fn cos(x: f64) -> f64 {
    libm::cos(x)
}

/// Deterministic software natural logarithm (LLP 1099 D2, amending LLP 1003
/// §7): UIKit spring conversions solve with it.
#[inline]
pub fn ln(x: f64) -> f64 {
    log(x)
}

/// IEEE 754 binary64 square root — correctly rounded by the standard, so the
/// platform intrinsic is already architecture-independent for finite inputs.
#[inline]
pub fn sqrt(x: f64) -> f64 {
    x.sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_manifest_pins_the_deterministic_libm() {
        let manifest = include_str!("../Cargo.toml");
        let expected = format!("libm = \"={LIBM_PINNED_VERSION}\"");
        assert!(
            manifest.lines().any(|line| line == expected),
            "pin libm in motion/Cargo.toml to {LIBM_PINNED_VERSION} and re-check the easing and spring fixtures before changing it"
        );
    }

    #[test]
    fn kernels_route_to_libm() {
        assert_eq!(exp(1.0).to_bits(), libm::exp(1.0).to_bits());
        assert_eq!(expm1(1e-10).to_bits(), libm::expm1(1e-10).to_bits());
        assert_eq!(sin(1.0).to_bits(), libm::sin(1.0).to_bits());
        assert_eq!(cos(1.0).to_bits(), libm::cos(1.0).to_bits());
        assert_eq!(ln(2.0).to_bits(), libm::log(2.0).to_bits());
    }
}
