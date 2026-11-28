#import bevy_pbr::forward_io::Vertex
#import bevy_pbr::mesh_functions::{
    get_world_from_local,
    mesh_normal_local_to_world,
    mesh_position_local_to_world,
}
#import bevy_pbr::view_transformations::position_world_to_clip

struct HoverOutlineUniform {
    color: vec4<f32>,
    params: vec4<f32>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> outline: HoverOutlineUniform;

struct OutlineVertexOut {
    @builtin(position) position: vec4<f32>,
}

@vertex
fn vertex(vertex: Vertex) -> OutlineVertexOut {
    var out: OutlineVertexOut;
    let world_from_local = get_world_from_local(vertex.instance_index);
    let world_pos = mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
#ifdef VERTEX_NORMALS
    let world_normal = normalize(mesh_normal_local_to_world(vertex.normal, vertex.instance_index));
    let extruded = world_pos.xyz + world_normal * outline.params.x;
#else
    let extruded = world_pos.xyz;
#endif
    out.position = position_world_to_clip(extruded);
    return out;
}

@fragment
fn fragment() -> @location(0) vec4<f32> {
    return outline.color;
}
