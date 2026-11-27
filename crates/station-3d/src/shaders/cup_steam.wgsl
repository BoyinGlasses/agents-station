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
    let curl = sin(uv.y * 9.5 - t * 3.2 + phase) * 0.14;
    let dx = (uv.x - (0.5 + curl)) * 2.25;
    let radial = exp(-dx * dx * 3.2);
    let vert = sin(clamp(uv.y, 0.0, 1.0) * 3.14159265);
    let wisp = 0.65 + 0.35 * sin(uv.y * 14.0 - t * 4.6 + phase * 1.7);
    let alpha = clamp(radial * vert * wisp * opacity * warmth, 0.0, 0.85);
    let rgb = vec3<f32>(1.05, 0.98, 0.92) * (0.85 + 0.25 * warmth);
    out.color = vec4<f32>(rgb, alpha);
    return out;
}
