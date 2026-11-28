#import bevy_pbr::forward_io::{VertexOutput, FragmentOutput}

struct CupSteamUniform {
    params: vec4<f32>, // x: time, y: warmth, z: opacity, w: phase
}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> steam: CupSteamUniform;

@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    var out: FragmentOutput;
    let t = steam.params.x;
    let warmth = clamp(steam.params.y, 0.0, 1.0);
    let opacity = steam.params.z;
    let phase = steam.params.w;
#ifdef VERTEX_UVS_A
    let uv = in.uv;
#else
    let uv = vec2<f32>(0.5, 0.5);
#endif
    // 3-stroke blurred wisp silhouette matching 64x128 steam canvas texture
    var strokes = 0.0;
    for (var i = 0; i < 3; i = i + 1) {
        let fi = f32(i);
        let cx = 0.28 + fi * 0.22 + sin(uv.y * (8.5 + fi * 1.4) - t * (3.0 + fi * 0.45) + phase + fi * 1.9) * 0.09;
        let dx = (uv.x - cx) * 6.5;
        strokes += exp(-dx * dx * 1.8) * (0.65 + 0.35 * sin(uv.y * 12.0 - t * 4.2 + phase + fi * 2.1));
    }
    let vert = sin(clamp(uv.y, 0.0, 1.0) * 3.14159265);
    let alpha = clamp(strokes * 0.42 * vert * opacity * warmth, 0.0, 0.82);
    let rgb = vec3<f32>(1.02, 0.97, 0.90) * (0.85 + 0.25 * warmth);
    out.color = vec4<f32>(rgb, alpha);
    return out;
}
