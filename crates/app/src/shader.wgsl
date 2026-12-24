// Colours are sRGB values written as they are: the target is a plain Unorm
// texture that is copied to the window unchanged, so theme colours match.

struct View {
    view_proj: mat4x4<f32>,
    to_eye: vec4<f32>,
};

@group(0) @binding(0) var<uniform> view: View;

struct MeshOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_mesh(@location(0) pos: vec3<f32>, @location(1) normal: vec3<f32>, @location(2) color: vec4<f32>) -> MeshOut {
    var out: MeshOut;
    out.pos = view.view_proj * vec4<f32>(pos, 1.0);
    out.normal = normal;
    out.color = color;
    return out;
}

@fragment
fn fs_mesh(in: MeshOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    // A light from the viewer, a key light from above, and sky/ground fill,
    // so every face of a box reads as a different shade.
    let head = max(dot(n, normalize(view.to_eye.xyz)), 0.0);
    let key = max(dot(n, normalize(vec3<f32>(0.35, -0.45, 0.82))), 0.0);
    let sky = 0.5 + 0.5 * n.z;
    let light = 0.30 + 0.32 * head + 0.30 * key + 0.16 * sky;
    return vec4<f32>(in.color.rgb * min(light, 1.08), 1.0);
}

// Parts that are out of focus: flat, faint and see-through.
@fragment
fn fs_ghost(in: MeshOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let head = abs(dot(n, normalize(view.to_eye.xyz)));
    // Edges-on faces are a little stronger, which reads as an x-ray outline.
    let alpha = in.color.a * (0.55 + 0.9 * (1.0 - head));
    return vec4<f32>(in.color.rgb, clamp(alpha, 0.0, 1.0));
}

struct LineOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_line(@location(0) pos: vec3<f32>, @location(1) color: vec4<f32>) -> LineOut {
    var out: LineOut;
    out.pos = view.view_proj * vec4<f32>(pos, 1.0);
    out.color = color;
    return out;
}

@fragment
fn fs_line(in: LineOut) -> @location(0) vec4<f32> {
    return in.color;
}

struct BlitOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_blit(@builtin(vertex_index) i: u32) -> BlitOut {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    var out: BlitOut;
    out.pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

@group(0) @binding(0) var blit_tex: texture_2d<f32>;
@group(0) @binding(1) var blit_samp: sampler;

@fragment
fn fs_blit(in: BlitOut) -> @location(0) vec4<f32> {
    return vec4<f32>(textureSample(blit_tex, blit_samp, in.uv).rgb, 1.0);
}
