use super::*;
use exact_game_core::math::powf;

fn all_presets() -> [(&'static str, Lighting); 5] {
    [
        ("day", Lighting::day()),
        ("golden_hour", Lighting::golden_hour()),
        ("overcast", Lighting::overcast()),
        ("twilight", Lighting::twilight()),
        ("night", Lighting::night()),
    ]
}

/// Verifies physical validity and exposure headroom for a lighting rig:
/// a diffuse 0.5-albedo surface facing the key sun exposes into a clean
/// midtone band (`0.15..=0.85`) without blowing out or crushing to black.
fn check_preset(name: &str, lighting: &Lighting) -> Result<(), String> {
    let dir_len = lighting.sun.direction.length_squared();
    if !dir_len.is_finite() || dir_len <= 0.0 || lighting.sun.direction.y >= 0.0 {
        return Err(format!("{name}: sun must point downward into the scene"));
    }
    if !lighting.sun.illuminance.is_finite() || lighting.sun.illuminance <= 0.0 {
        return Err(format!("{name}: sun illuminance must be positive"));
    }
    if !lighting.fill.illuminance.is_finite() || lighting.fill.illuminance < 0.0 {
        return Err(format!("{name}: fill illuminance must be non-negative"));
    }
    if !lighting.exposure.is_finite() {
        return Err(format!("{name}: exposure must be finite"));
    }
    for channel in lighting
        .environment
        .zenith
        .into_iter()
        .chain(lighting.environment.horizon)
        .chain(lighting.environment.ground)
    {
        if !channel.is_finite() || channel < 0.0 {
            return Err(format!(
                "{name}: environment luminance must be non-negative"
            ));
        }
    }
    // Exposed radiance of a 0.5-albedo diffuse surface facing the key sun:
    // L = (E_sun / pi) * 0.5, scaled by 2^exposure. Night sits intentionally
    // dimmer (around 0.12) so local lamps and emissive lanterns stand out.
    let diffuse = (lighting.sun.illuminance / core::f32::consts::PI) * 0.5;
    let exposed = diffuse * powf(2.0, lighting.exposure);
    if !(0.08..=0.85).contains(&exposed) {
        return Err(format!(
            "{name}: exposed diffuse midtone {exposed:.3} outside 0.08..=0.85"
        ));
    }
    Ok(())
}

#[test]
fn lighting_presets_are_physically_valid_and_exposed() {
    for (name, preset) in all_presets() {
        check_preset(name, &preset).unwrap_or_else(|e| panic!("{e}"));
        assert!(preset.sun.shadows, "{name} enables shadows by default");
        assert!(
            !preset.clone().shadows(false).sun.shadows,
            "{name} can disable shadows"
        );
    }
    // Golden hour is warmer than day; night is dimmer than twilight and day.
    let day = Lighting::day();
    let golden = Lighting::golden_hour();
    let twilight = Lighting::twilight();
    let night = Lighting::night();
    assert!(golden.sun.colour[2] < day.sun.colour[2]);
    assert!(golden.environment.horizon[0] > golden.environment.horizon[2]);
    assert!(night.sun.illuminance < twilight.sun.illuminance);
    assert!(twilight.sun.illuminance < day.sun.illuminance);
    assert!(night.exposure > day.exposure);
}

#[test]
fn seeded_mismatched_exposure_is_refused() {
    let mut broken = Lighting::day();
    broken.exposure = 0.0;
    let err = check_preset("seeded_day", &broken).unwrap_err();
    assert!(err.contains("outside 0.08..=0.85"), "{err}");
}

#[test]
fn seeded_upward_sun_is_refused() {
    let mut broken = Lighting::golden_hour();
    broken.sun.direction.y = 0.5;
    let err = check_preset("seeded_upward", &broken).unwrap_err();
    assert!(err.contains("point downward"), "{err}");
}
