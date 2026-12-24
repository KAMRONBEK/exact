//! Curated, physically calibrated lighting presets for lit 3D scenes.
//!
//! Each [`Lighting`] preset pairs a [`Sun`], opposing sky [`Fill`], hemisphere
//! [`Environment`] with atmospheric [`Fog`], matching GPU [`Atmosphere`]
//! (horizon dusk glow, Fresnel rim, and gentle wind), and a recommended
//! `Grade::exposure` stop so a scene sits cleanly in filmic tone-map headroom
//! without manual linear-luminance tuning.

use crate::{Atmosphere, Environment, Fill, Fog, Sun};
use exact_game_core::math::Vec3;
use exact_game_core::GlobalOut;

impl Environment {
    /// Warm golden hour: deep azure zenith, rich amber horizon, warm sunlit
    /// ground, a broader sun disc, and a light golden haze.
    pub fn golden_hour() -> Environment {
        Environment {
            zenith: [1_400.0, 2_700.0, 5_600.0],
            horizon: [11_000.0, 6_200.0, 3_000.0],
            ground: [2_400.0, 1_750.0, 1_200.0],
            sun_disc: 0.0085,
            ambient: 1.0,
            fog: Fog {
                density: 0.0008,
                falloff: 0.018,
                base: 0.0,
            },
        }
    }

    /// Soft overcast daylight: cool silver-blue zenith, bright misty horizon,
    /// muted earth ground, no hard sun disc, and gentle distance mist.
    pub fn overcast() -> Environment {
        Environment {
            zenith: [3_200.0, 3_600.0, 4_200.0],
            horizon: [4_800.0, 5_000.0, 5_300.0],
            ground: [1_700.0, 1_750.0, 1_800.0],
            sun_disc: 0.0,
            ambient: 1.0,
            fog: Fog {
                density: 0.0014,
                falloff: 0.012,
                base: 0.0,
            },
        }
    }

    /// Evening twilight: deep violet-indigo zenith, rose-peach dusk horizon,
    /// cool deep ground, a low sun disc, and low evening mist.
    pub fn twilight() -> Environment {
        Environment {
            zenith: [180.0, 240.0, 620.0],
            horizon: [2_400.0, 1_050.0, 720.0],
            ground: [190.0, 180.0, 260.0],
            sun_disc: 0.006,
            ambient: 1.0,
            fog: Fog {
                density: 0.001,
                falloff: 0.025,
                base: 0.0,
            },
        }
    }

    /// Moonlit night: starlit navy zenith, deep moonlit horizon, dark slate
    /// ground, a subtle moon disc, and soft night mist.
    pub fn night() -> Environment {
        Environment {
            zenith: [14.0, 24.0, 68.0],
            horizon: [36.0, 56.0, 118.0],
            ground: [12.0, 16.0, 26.0],
            sun_disc: 0.0055,
            ambient: 0.85,
            fog: Fog {
                density: 0.0014,
                falloff: 0.03,
                base: 0.0,
            },
        }
    }
}

/// A physically calibrated outdoor lighting rig: [`Sun`], [`Fill`],
/// [`Environment`], matching [`Atmosphere`], and target linear exposure in EV
/// stops for `exact_game_post::Grade::exposure`.
#[derive(Clone, Debug, PartialEq)]
pub struct Lighting {
    pub sun: Sun,
    pub fill: Fill,
    pub environment: Environment,
    pub atmosphere: Atmosphere,
    /// Suggested linear exposure in EV stops for `exact_game_post::Grade::exposure`.
    pub exposure: f32,
}

impl Lighting {
    /// Crisp sunlit afternoon: warm-white key sun with shadows, cool opposing
    /// sky fill, vivid blue sky, subtle breeze and edge rim.
    pub fn day() -> Self {
        let mut environment = Environment::day();
        environment.zenith = [1_600.0, 4_200.0, 9_600.0];
        environment.horizon = [5_200.0, 7_800.0, 11_200.0];
        Self {
            sun: Sun::new(Vec3::new(-0.48, -0.82, -0.32), 100_000.0)
                .colour([1.0, 0.97, 0.91])
                .shadows(true),
            fill: Fill::new(Vec3::new(0.55, -0.35, 0.45), 16_000.0).colour([0.74, 0.86, 1.0]),
            environment,
            atmosphere: Atmosphere {
                wind: [0.85, 0.52, 0.05, 2.0],
                dusk_colour: [14_000.0, 7_500.0, 3_600.0],
                dusk_strength: 0.0,
                linear_fog: [0.0, 0.0, 0.0],
                tick_hz: 60.0,
                rim_colour: [4_800.0, 5_600.0, 7_200.0],
                rim_strength: 0.16,
                clouds: [0.44, 0.36, 0.014, 0.42],
            },
            exposure: -15.1,
        }
    }

    /// Warm golden hour: low amber key sun casting long shadows, cool sky
    /// bounce fill, glowing amber horizon band, and warm Fresnel rim.
    pub fn golden_hour() -> Self {
        Self {
            sun: Sun::new(Vec3::new(-0.74, -0.44, -0.50), 82_000.0)
                .colour([1.0, 0.78, 0.52])
                .shadows(true),
            fill: Fill::new(Vec3::new(0.65, -0.32, 0.48), 14_000.0).colour([0.64, 0.78, 1.0]),
            environment: Environment::golden_hour(),
            atmosphere: Atmosphere {
                wind: [0.85, 0.52, 0.06, 1.8],
                dusk_colour: [16_000.0, 5_600.0, 1_800.0],
                dusk_strength: 0.55,
                linear_fog: [0.0, 0.0, 0.0],
                tick_hz: 60.0,
                rim_colour: [8_500.0, 5_200.0, 2_600.0],
                rim_strength: 0.24,
                clouds: [0.40, 0.40, 0.012, 0.38],
            },
            exposure: -14.7,
        }
    }

    /// Soft overcast daylight: diffused high key, generous soft fill, misty
    /// silver sky, and gentle cool rim.
    pub fn overcast() -> Self {
        Self {
            sun: Sun::new(Vec3::new(-0.30, -0.92, -0.25), 38_000.0)
                .colour([0.94, 0.96, 1.0])
                .shadows(true),
            fill: Fill::new(Vec3::new(0.45, -0.55, 0.40), 18_000.0).colour([0.86, 0.90, 0.98]),
            environment: Environment::overcast(),
            atmosphere: Atmosphere {
                wind: [0.80, 0.60, 0.08, 2.4],
                dusk_colour: [4_800.0, 5_000.0, 5_300.0],
                dusk_strength: 0.0,
                linear_fog: [0.0, 0.0, 0.0],
                tick_hz: 60.0,
                rim_colour: [3_400.0, 3_800.0, 4_400.0],
                rim_strength: 0.14,
                clouds: [0.72, 0.50, 0.018, 0.34],
            },
            exposure: -13.9,
        }
    }

    /// Evening twilight: low rose-gold last light, cool skylight fill, deep
    /// violet-rose sky with dusk horizon band and glowing rim.
    pub fn twilight() -> Self {
        Self {
            sun: Sun::new(Vec3::new(-0.82, -0.26, -0.51), 18_000.0)
                .colour([1.0, 0.62, 0.44])
                .shadows(true),
            fill: Fill::new(Vec3::new(0.60, -0.45, 0.50), 4_200.0).colour([0.55, 0.66, 1.0]),
            environment: Environment::twilight(),
            atmosphere: Atmosphere {
                wind: [0.85, 0.52, 0.05, 1.6],
                dusk_colour: [4_800.0, 1_700.0, 1_100.0],
                dusk_strength: 0.70,
                linear_fog: [0.0, 0.0, 0.0],
                tick_hz: 60.0,
                rim_colour: [2_600.0, 1_300.0, 1_400.0],
                rim_strength: 0.28,
                clouds: [0.36, 0.42, 0.010, 0.36],
            },
            exposure: -12.6,
        }
    }

    /// Moonlit night: cool moonlight key and deep skylight fill, calibrated
    /// dark enough for deep indigo skies while warm [`crate::Lamp`] and
    /// [`crate::Glow`] beacons bloom vividly.
    pub fn night() -> Self {
        Self {
            sun: Sun::new(Vec3::new(-0.45, -0.78, -0.42), 950.0)
                .colour([0.62, 0.78, 1.0])
                .shadows(true),
            fill: Fill::new(Vec3::new(0.50, -0.35, 0.55), 220.0).colour([0.40, 0.56, 0.95]),
            environment: Environment::night(),
            atmosphere: Atmosphere {
                wind: [0.85, 0.52, 0.04, 1.4],
                dusk_colour: [42.0, 68.0, 148.0],
                dusk_strength: 0.30,
                linear_fog: [0.0, 0.0, 0.0],
                tick_hz: 60.0,
                rim_colour: [65.0, 110.0, 210.0],
                rim_strength: 0.24,
                clouds: [0.28, 0.48, 0.008, 0.35],
            },
            exposure: -10.3,
        }
    }

    /// Enables or disables sun shadow casting on this rig.
    ///
    /// Pass `false` when the [`crate::Solids`] producer has no cascades.
    pub fn shadows(mut self, enabled: bool) -> Self {
        self.sun.shadows = enabled;
        self
    }

    /// Emits `"sun"`, `"fill"`, and `"sky"` looks into a global presentation
    /// scope. Links neither [`Atmosphere`] nor [`crate::effects_list`].
    pub fn present(&self, out: &mut GlobalOut<'_>) {
        out.instance("sun").look(self.sun.clone());
        out.instance("fill").look(self.fill.clone());
        out.instance("sky").look(self.environment.clone());
    }

    /// Emits `"sun"`, `"fill"`, `"sky"`, and `"atmosphere"` looks into a global
    /// presentation scope (requires [`crate::Solids::effects`] and
    /// [`crate::effects_list`]).
    pub fn present_with_atmosphere(&self, out: &mut GlobalOut<'_>) {
        self.present(out);
        out.instance("atmosphere").look(self.atmosphere);
    }
}

#[cfg(test)]
#[path = "presets_tests.rs"]
mod tests;
