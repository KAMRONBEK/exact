struct Uniforms { time: f32, level: f32, tint: vec3f }
@group(0) @binding(0) var<uniform> u: Uniforms;
@fragment fn main() -> @location(0) vec4f {
    return vec4f(u.tint * u.level, 1);
}
