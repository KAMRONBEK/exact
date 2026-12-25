use super::*;
use crate::{Material, Solids};

#[test]
fn pack_fx_and_pattern_round_trips_and_preserves_legacy_surface_fx() {
    // Legacy surface FX without pattern/translucency encodes identically to 0..=3.
    for (fx, expected) in [
        (SurfaceEffect::None, 0.0f32),
        (SurfaceEffect::Rainbow, 1.0),
        (SurfaceEffect::Gold, 2.0),
        (SurfaceEffect::Shocked, 3.0),
    ] {
        let m = Material::new([0.5; 3]).surface_fx(fx);
        assert_eq!(
            crate::producer::encode_mod::pack_fx_and_pattern(&m),
            expected
        );
    }

    // Packed 24-bit integer round-trips losslessly through f32 for every pattern + translucency.
    for pat in [
        SurfacePattern::Stone,
        SurfacePattern::Brick,
        SurfacePattern::Planks,
        SurfacePattern::Shingles,
        SurfacePattern::Stucco,
        SurfacePattern::Cobble,
        SurfacePattern::Grass,
        SurfacePattern::Water,
        SurfacePattern::TimberX,
        SurfacePattern::TimberY,
        SurfacePattern::TimberZ,
    ] {
        let m = Material::new([0.5; 3])
            .surface_fx(SurfaceEffect::Gold)
            .pattern(pat, 1.5, 0.75)
            .translucency(0.6);
        let packed = crate::producer::encode_mod::pack_fx_and_pattern(&m);
        assert_eq!(packed.fract(), 0.0, "packed bits must stay exact in f32");
        let bits = packed as u32;
        assert_eq!(bits & 7, SurfaceEffect::Gold as u32);
        assert_eq!((bits >> 3) & 15, pat as u32);
        assert_eq!((bits >> 7) & 127, 12); // 1.5 * 8 = 12
        assert!(((bits >> 14) & 31) >= 22);
        assert!(((bits >> 19) & 31) >= 18);
    }
}

#[test]
#[should_panic(expected = "pattern_scale")]
fn seeded_zero_pattern_scale_is_refused() {
    let mut solids = Solids::new();
    solids.material(Material::new([0.5; 3]).pattern(SurfacePattern::Stone, 0.0, 0.5));
}

#[test]
#[should_panic(expected = "translucency")]
fn seeded_out_of_range_translucency_is_refused() {
    let mut solids = Solids::new();
    solids.material(Material::new([0.5; 3]).translucency(1.5));
}
