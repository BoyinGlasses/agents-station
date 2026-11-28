use crate::backdrops::BackdropKind;
use crate::camera::MainOfficeCamera;
use crate::life::OfficeLifeState;
use crate::lights::LightingState;
use crate::palette::{WorldEntity, WorldPalette, srgb_hex};
use bevy::asset::RenderAssetUsages;
use bevy::pbr::{DistanceFog, FogFalloff, NotShadowCaster};
use bevy::prelude::*;
use bevy::render::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use std::f32::consts::PI;

pub const SKY_DOME_RADIUS: f32 = 260.0;

#[derive(Component, Debug, Clone)]
pub struct SkyDome {
    pub mesh: Handle<Mesh>,
    pub last_night: Option<bool>,
}

/// HDR linear pre-compensation for daytime fog so post-`AcesFitted` output renders crisp
/// pastel `#DCE4EC` / `#D6E4D3` / `#D2E6F1` matching Three.js instead of grey smog.
pub const DAY_FOG_HDR_GAIN: f32 = 1.75;

pub fn hdr_compensated_srgb(hex: &str, gain: f32) -> Color {
    let lin = srgb_hex(hex).to_linear();
    Color::LinearRgba(LinearRgba::new(
        lin.red * gain,
        lin.green * gain,
        lin.blue * gain,
        1.0,
    ))
}

/// Computes dynamic per-backdrop and weather `DistanceFog` (`weather.js:53`).
/// Note: polar-tilt distance backoff is owned exclusively by `camera::hold_above_ground`.
pub fn compute_fog_settings(
    backdrop: BackdropKind,
    is_night: bool,
    rain: f32,
    is_fog_weather: bool,
    _polar_angle: f32,
) -> DistanceFog {
    let hex = match (backdrop, is_night) {
        (BackdropKind::City, false) => "#DCE4EC",
        (BackdropKind::City, true) => "#16223E",
        (BackdropKind::Countryside, false) => "#D6E4D3",
        (BackdropKind::Countryside, true) => "#14222C",
        (BackdropKind::Beach, false) => "#D2E6F1",
        (BackdropKind::Beach, true) => "#12223A",
    };
    let (base_start, base_end) = if is_fog_weather {
        (14.0_f32, 52.0_f32)
    } else if rain > 0.01 {
        (30.0_f32, 78.0_f32)
    } else {
        (40.0_f32, 96.0_f32)
    };
    let color = if is_night {
        srgb_hex(hex)
    } else {
        hdr_compensated_srgb(hex, DAY_FOG_HDR_GAIN)
    };
    DistanceFog {
        color,
        directional_light_color: Color::NONE,
        directional_light_exponent: 8.0,
        falloff: FogFalloff::Linear {
            start: base_start,
            end: base_end,
        },
    }
}

fn sky_stop_color(ny: f32, is_night: bool) -> [f32; 4] {
    let gain = if is_night { 1.0 } else { 1.55 };
    let (top, mid, bot) = if is_night {
        (
            srgb_hex("#060A16").to_linear(),
            srgb_hex("#121B36").to_linear(),
            srgb_hex("#2A3560").to_linear(),
        )
    } else {
        (
            srgb_hex("#6F9DCC").to_linear(),
            srgb_hex("#B5CCE0").to_linear(),
            srgb_hex("#E2EAF0").to_linear(),
        )
    };
    // Remap elevation [-0.45..0.45] -> [-1..1] so isometric ortho rays sample the full 3-stop gradient.
    let t = (ny / 0.45).clamp(-1.0, 1.0);
    let mix = |a: LinearRgba, b: LinearRgba, k: f32| {
        [
            (a.red + (b.red - a.red) * k) * gain,
            (a.green + (b.green - a.green) * k) * gain,
            (a.blue + (b.blue - a.blue) * k) * gain,
            1.0,
        ]
    };
    if t >= 0.0 {
        mix(mid, top, t)
    } else {
        mix(bot, mid, t + 1.0)
    }
}

/// Inverted sphere mesh (`r = 260m`, inward CCW triangles) painted with the 3-stop sky gradient.
pub fn build_sky_dome_mesh(is_night: bool) -> Mesh {
    let stacks = 16usize;
    let slices = 24usize;
    let mut positions = Vec::with_capacity((stacks + 1) * (slices + 1));
    let mut normals = Vec::with_capacity((stacks + 1) * (slices + 1));
    let mut uvs = Vec::with_capacity((stacks + 1) * (slices + 1));
    let mut colors = Vec::with_capacity((stacks + 1) * (slices + 1));
    let mut indices = Vec::with_capacity(stacks * slices * 6);

    for st in 0..=stacks {
        let v = st as f32 / stacks as f32;
        let phi = v * PI; // 0 (+Y top) -> PI (-Y bottom)
        let (sp, cp) = phi.sin_cos();
        for sl in 0..=slices {
            let u = sl as f32 / slices as f32;
            let theta = u * std::f32::consts::TAU;
            let (st_a, ct_a) = theta.sin_cos();
            let n_out = Vec3::new(sp * ct_a, cp, sp * st_a);
            positions.push((n_out * SKY_DOME_RADIUS).to_array());
            normals.push((-n_out).to_array());
            uvs.push([u, v]);
            colors.push(sky_stop_color(n_out.y, is_night));
        }
    }

    let stride = slices + 1;
    for st in 0..stacks {
        for sl in 0..slices {
            let a = (st * stride + sl) as u32;
            let b = (st * stride + sl + 1) as u32;
            let c = ((st + 1) * stride + sl + 1) as u32;
            let d = ((st + 1) * stride + sl) as u32;
            // Inward winding viewed from inside the sphere
            indices.extend_from_slice(&[a, b, c, a, c, d]);
        }
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

/// Spawns the `NotShadowCaster` 3-stop sky dome registered in `WorldPalette` so world unload leaks 0 assets.
pub fn spawn_sky_dome(
    commands: &mut Commands,
    palette: &mut WorldPalette,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    night: bool,
) {
    let mesh_h = palette.add_mesh(meshes, build_sky_dome_mesh(night));
    let mat_h = palette.add_owned_material(
        materials,
        StandardMaterial {
            base_color: Color::WHITE,
            unlit: true,
            fog_enabled: false,
            cull_mode: None,
            double_sided: true,
            ..default()
        },
    );
    commands.spawn((
        WorldEntity,
        NotShadowCaster,
        SkyDome {
            mesh: mesh_h.clone(),
            last_night: Some(night),
        },
        Mesh3d(mesh_h),
        MeshMaterial3d(mat_h),
        Transform::IDENTITY,
    ));
}

/// Syncs `DistanceFog` ONLY when backdrop/night/weather changes (so `camera::hold_above_ground`
/// owns polar backoff cleanly) and keeps `SkyDome` centered on the active 3D camera.
#[allow(clippy::too_many_arguments)]
pub fn update_sky_dome_and_fog_system(
    backdrop: Option<Res<BackdropKind>>,
    lighting: Option<Res<LightingState>>,
    life: Option<Res<OfficeLifeState>>,
    mut last_fog_key: Local<Option<(BackdropKind, bool, u8, bool)>>,
    mut meshes: Option<ResMut<Assets<Mesh>>>,
    mut dome_q: Query<(&mut SkyDome, &mut Transform), Without<MainOfficeCamera>>,
    mut cam_q: Query<(&Transform, Option<&mut DistanceFog>), With<MainOfficeCamera>>,
) {
    let kind = backdrop.as_deref().copied().unwrap_or(BackdropKind::City);
    let is_night = lighting.as_deref().is_some_and(LightingState::is_night);
    let (rain, is_fog) = life
        .as_deref()
        .map(|l| (l.rain_intensity, matches!(l.weather_code, Some(45 | 48))))
        .unwrap_or((0.0, false));
    let fog_key = (kind, is_night, (rain.clamp(0.0, 1.0) * 100.0).round() as u8, is_fog);
    let fog_dirty = *last_fog_key != Some(fog_key);
    let next_fog = if fog_dirty {
        *last_fog_key = Some(fog_key);
        Some(compute_fog_settings(kind, is_night, rain, is_fog, 0.9))
    } else {
        None
    };

    let mut cam_pos = Vec3::ZERO;
    for (tf, fog_opt) in &mut cam_q {
        cam_pos = tf.translation;
        if let (Some(mut f), Some(nf)) = (fog_opt, &next_fog) {
            *f = nf.clone();
        }
    }

    for (mut dome, mut tf) in &mut dome_q {
        tf.translation = Vec3::new(cam_pos.x, 0.0, cam_pos.z);
        if dome.last_night != Some(is_night) {
            dome.last_night = Some(is_night);
            if let Some(ref mut mesh_assets) = meshes
                && let Some(mesh) = mesh_assets.get_mut(&dome.mesh)
                && let (
                    Some(VertexAttributeValues::Float32x3(pos)),
                    Some(VertexAttributeValues::Float32x4(cols)),
                ) = (
                    mesh.attribute(Mesh::ATTRIBUTE_POSITION),
                    mesh.attribute(Mesh::ATTRIBUTE_COLOR),
                )
            {
                let updated: Vec<[f32; 4]> = pos
                    .iter()
                    .map(|p| sky_stop_color(p[1] / SKY_DOME_RADIUS, is_night))
                    .collect();
                if updated.len() == cols.len() {
                    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, updated);
                }
            }
        }
    }
}

pub struct SkyDomePlugin;

impl Plugin for SkyDomePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            update_sky_dome_and_fog_system.after(crate::lights::LightingSyncSet),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fog_range_tightens_in_rain_and_fog_and_matches_backdrop_palette() {
        let clear = compute_fog_settings(BackdropKind::City, false, 0.0, false, 0.9);
        let foggy = compute_fog_settings(BackdropKind::Countryside, false, 0.0, true, 0.9);
        let FogFalloff::Linear { start: s0, end: e0 } = clear.falloff else {
            panic!()
        };
        let FogFalloff::Linear { start: s1, end: e1 } = foggy.falloff else {
            panic!()
        };
        assert!((s0 - 40.0).abs() < 1.0 && (e0 - 96.0).abs() < 1.0);
        assert!((s1 - 14.0).abs() < 1.0 && (e1 - 52.0).abs() < 1.0);
        assert_eq!(clear.color, hdr_compensated_srgb("#DCE4EC", DAY_FOG_HDR_GAIN));
        assert_eq!(foggy.color, hdr_compensated_srgb("#D6E4D3", DAY_FOG_HDR_GAIN));
        let night_beach = compute_fog_settings(BackdropKind::Beach, true, 0.5, false, 0.9);
        assert_eq!(night_beach.color, srgb_hex("#12223A"));
    }

    #[test]
    fn daytime_beach_fog_post_aces_matches_bright_pastel_cyan() {
        let beach = compute_fog_settings(BackdropKind::Beach, false, 0.0, false, 1.45);
        let lin = beach.color.to_linear();
        // Daytime fog must be HDR-compensated (~1.75x linear) so post-ACESFitted renders bright pastel #D2E6F1
        assert!(
            lin.red > 1.0 && lin.green > 1.2 && lin.blue > 1.4,
            "daytime Beach fog must be HDR-compensated (~1.75x linear), got {lin:?}"
        );
        // compute_fog_settings must NOT add its own polar_angle extra offset (camera::hold_above_ground owns it)
        let FogFalloff::Linear { start, end } = beach.falloff else {
            panic!("expected linear fog");
        };
        assert!(
            (start - 40.0).abs() < 0.01 && (end - 96.0).abs() < 0.01,
            "compute_fog_settings must return base range without polar double-shift, got ({start}, {end})"
        );
    }
}
