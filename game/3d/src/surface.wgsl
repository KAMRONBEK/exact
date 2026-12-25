if (m[2].w < 0.0) {
    let detail = surface(surface_input, Surface(base, n, rough));
    base = detail.albedo;
    n = detail.normal;
    rough = clamp(detail.roughness, 0.045, 1.0);
}
let alpha = rough * rough;
