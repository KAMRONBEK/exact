struct SurfaceInput {
    world: vec3f,
    dx: vec3f,
    dy: vec3f,
    colour: vec4f,
}

struct Surface {
    albedo: vec3f,
    normal: vec3f,
    roughness: f32,
}
