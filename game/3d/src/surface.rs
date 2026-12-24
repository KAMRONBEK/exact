//! Material detail in the opaque Shape pass.

use crate::{producer::models::Mode, AlphaMode, MaterialId, Solids};
use exact_game_render_core::Registrar;
use exact_gpu_device::{AddressMode, Filter};

// Group one up to and including 16 belongs to the built-in lighting and model bindings.
const SAMPLER: u32 = 17;
const FIRST_TEXTURE: u32 = SAMPLER + 1;

/// A WGSL function called after vertex tint, overrides and optional surface effects,
/// before direct and indirect light, clearcoat, rim and fog.
///
/// `SurfaceInput` carries `world`, its screen derivatives `dx` and `dy` (all
/// `vec3f`), and interpolated vertex `colour` (`vec4f`). Return linear RGB
/// albedo, a unit world normal and perceptual roughness. Use explicit gradients
/// inside the material branch. Keep coverage and depth unchanged. Return
/// `s` for an identity hook. Roughness is clamped to `0.045..=1.0`.
/// The source joins the producer module at bake time. Give helper functions
/// distinct names and leave bindings and entry points to the producer.
///
/// ```
/// use exact_game_3d::{Material, Solids, SurfaceShader, SurfaceTexture};
/// struct Grain;
/// impl SurfaceShader for Grain {
///     const WGSL: &'static str = r#"
/// fn surface(p: SurfaceInput, s: Surface) -> Surface {
///     let grain = textureSampleGrad(surface_tex0, surface_sampler, p.world.xy, p.dx.xy, p.dy.xy);
///     return Surface(s.albedo * grain.rgb, s.normal, grain.a);
/// }"#;
/// }
/// let mut solids = Solids::new();
/// let rock = solids.material(Material::new([0.5; 3]));
/// solids.surface::<Grain>(&[rock], vec![SurfaceTexture {
///     size: [2, 2],
///     levels: vec![vec![200; 16], vec![200; 4]],
/// }]);
/// ```
pub trait SurfaceShader {
    const WGSL: &'static str;
}

/// Linear RGBA8, tightly packed top row first, largest level first.
/// Each dimension halves down to one. A mip chain may stop early.
pub struct SurfaceTexture {
    pub size: [u32; 2],
    pub levels: Vec<Vec<u8>>,
}

impl<M: Mode> Solids<M> {
    /// Apply one shader to the listed opaque Shape materials. Supply zero to two
    /// textures, named `surface_tex0` and `surface_tex1` in order, with a shared
    /// repeating, trilinear `surface_sampler`. See [`SurfaceShader`].
    ///
    /// # Panics
    /// Call once before registration with at least one registered opaque material.
    /// Invalid mip chains are refused when the renderer registers the producer.
    pub fn surface<S: SurfaceShader + 'static>(
        &mut self,
        materials: &[MaterialId],
        textures: Vec<SurfaceTexture>,
    ) {
        self.unregistered("surface", 0);
        assert!(
            self.surface.is_none(),
            "give Solids a single surface shader"
        );
        assert!(textures.len() <= 2, "give a surface at most two textures");
        assert!(
            !materials.is_empty()
                && materials.iter().all(|id| self
                    .materials
                    .get(id.0 as usize)
                    .is_some_and(|(m, _)| m.alpha == AlphaMode::Opaque)),
            "give the surface registered opaque materials"
        );
        // Model materials use this word for a nonnegative material index.
        for id in materials {
            self.materials[id.0 as usize].0.surface_tag = -1.0;
        }
        self.surface = Some(Box::new(Bindings::<S> {
            textures,
            shader: std::marker::PhantomData,
        }));
    }
}

pub(super) trait Hook {
    fn register(self: Box<Self>, r: &mut Registrar<'_>);
    #[cfg(not(exact_baked_shaders))]
    fn text(&self, text: &mut String);
}

struct Bindings<S> {
    textures: Vec<SurfaceTexture>,
    shader: std::marker::PhantomData<S>,
}

impl<S: SurfaceShader> Hook for Bindings<S> {
    fn register(self: Box<Self>, r: &mut Registrar<'_>) {
        let digest = const { exact_game_core::data::fnv1a(S::WGSL.as_bytes()) };
        r.shader_part(
            23,
            &[
                digest as u32,
                (digest >> 32) as u32,
                self.textures.len() as u32,
            ],
        );
        if !self.textures.is_empty() {
            r.sampler_address(SAMPLER, Filter::Linear, AddressMode::Repeat, Filter::Linear);
        }
        for (i, texture) in self.textures.into_iter().enumerate() {
            r.mip_texture(FIRST_TEXTURE + i as u32, texture.size, texture.levels);
        }
    }

    #[cfg(not(exact_baked_shaders))]
    fn text(&self, text: &mut String) {
        let start = text.find("fn lit_shade(").expect("lit shading");
        let end = start + text[start..].find("var c =").expect("lighting sum");
        // Take gradients before dither discard and before branching on the material.
        let inputs = text[start..end]
            .replacen('{', "{\nlet surface_input = SurfaceInput(in.world, dpdx(in.world), dpdy(in.world), in.colour);", 1)
            .replace("let base =", "var base =")
            .replace("let rough =", "var rough =")
            .replace("let n =", "var n =")
            .replace("let alpha = rough * rough;", "");
        text.replace_range(start..end, &inputs);
        text.insert_str(start + inputs.len(), crate::text::shader!("surface.wgsl"));
        text.push_str(crate::text::shader!("surface_types.wgsl"));
        if !self.textures.is_empty() {
            text.push_str(&format!(
                "@group(1) @binding({SAMPLER}) var surface_sampler: sampler;\n"
            ));
        }
        for i in 0..self.textures.len() as u32 {
            text.push_str(&format!(
                "@group(1) @binding({}) var surface_tex{i}: texture_2d<f32>;\n",
                FIRST_TEXTURE + i
            ));
        }
        text.push_str(S::WGSL);
        text.push('\n');
    }
}
