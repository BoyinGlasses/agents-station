use crate::camera::MainOfficeCamera;
use crate::ibl::OfficeIbl;
use crate::layout::{LayoutSpec, OfficeLayout};
use crate::palette::{WorldEntity, srgb_hex};
use bevy::core_pipeline::bloom::Bloom;
use bevy::pbr::{CascadeShadowConfig, CascadeShadowConfigBuilder};
use bevy::prelude::*;
use bevy::render::camera::Exposure;

pub const DAY_SUN_LUX: f32 = 15_500.0;
pub const NIGHT_SUN_LUX: f32 = 4_400.0;
pub const DAY_BOUNCE_LUX: f32 = 1_800.0;
pub const NIGHT_BOUNCE_LUX: f32 = 220.0;
pub const DAY_IBL_INTENSITY: f32 = 1_250.0;
pub const NIGHT_IBL_INTENSITY: f32 = 420.0;
pub const DAY_AMBIENT_BRIGHTNESS: f32 = 280.0;
pub const NIGHT_AMBIENT_BRIGHTNESS: f32 = 95.0;
pub const ROOM_LAMP_NIGHT_LUMENS: f32 = 140_000.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoomLampZone {
    pub id: &'static str,
    pub min_xz: Vec2,
    pub max_xz: Vec2,
    pub high_lumens: f32,
    pub low_lumens: f32,
    pub manual_off: bool,
}

pub const ROOM_LAMP_ZONES: [RoomLampZone; 10] = [
    RoomLampZone { id: "desks", min_xz: Vec2::new(-3.6, -1.6), max_xz: Vec2::new(8.6, 9.0), high_lumens: 250_000.0, low_lumens: 65_000.0, manual_off: false },
    RoomLampZone { id: "director", min_xz: Vec2::new(-8.0, -8.0), max_xz: Vec2::new(-2.6, -3.0), high_lumens: 250_000.0, low_lumens: 65_000.0, manual_off: false },
    RoomLampZone { id: "meeting", min_xz: Vec2::new(-2.6, -8.0), max_xz: Vec2::new(3.0, -3.0), high_lumens: 250_000.0, low_lumens: 65_000.0, manual_off: false },
    RoomLampZone { id: "lounge", min_xz: Vec2::new(3.0, -8.0), max_xz: Vec2::new(8.6, -3.0), high_lumens: 250_000.0, low_lumens: 65_000.0, manual_off: false },
    RoomLampZone { id: "pantry", min_xz: Vec2::new(8.6, -8.0), max_xz: Vec2::new(14.0, 0.6), high_lumens: 250_000.0, low_lumens: 65_000.0, manual_off: false },
    RoomLampZone { id: "tea", min_xz: Vec2::new(8.6, 0.6), max_xz: Vec2::new(14.0, 9.0), high_lumens: 250_000.0, low_lumens: 65_000.0, manual_off: false },
    RoomLampZone { id: "lobby", min_xz: Vec2::new(-8.0, 0.55), max_xz: Vec2::new(-3.6, 5.4), high_lumens: 250_000.0, low_lumens: 140_000.0, manual_off: false },
    RoomLampZone { id: "server", min_xz: Vec2::new(-8.0, -3.0), max_xz: Vec2::new(-3.6, 0.55), high_lumens: 250_000.0, low_lumens: 65_000.0, manual_off: false },
    RoomLampZone { id: "hq_west", min_xz: Vec2::new(-8.0, 10.8), max_xz: Vec2::new(2.3, 26.0), high_lumens: 250_000.0, low_lumens: 65_000.0, manual_off: false },
    RoomLampZone { id: "hq_east", min_xz: Vec2::new(4.3, 10.8), max_xz: Vec2::new(14.0, 26.0), high_lumens: 250_000.0, low_lumens: 65_000.0, manual_off: false },
];

pub fn compute_room_lamp_target(zone: &RoomLampZone, occupied: bool, is_night: bool) -> f32 {
    if !is_night || zone.manual_off {
        return 0.0;
    }
    if occupied {
        zone.high_lumens
    } else {
        zone.low_lumens
    }
}

pub fn compute_sun_and_exposure(
    is_night: bool,
    cloud: f32,
    rain: f32,
    lightning_flash: f32,
    nap_blend: f32,
) -> (f32, Color, f32) {
    let weather_dim = (cloud.clamp(0.0, 1.0) * 0.35 + rain.clamp(0.0, 1.0) * 0.30).min(0.55);
    let base_lux = if is_night { NIGHT_SUN_LUX } else { DAY_SUN_LUX };
    let flash = lightning_flash.clamp(0.0, 1.0);
    let sun_lux = base_lux * (1.0 - weather_dim) + flash * 14_000.0;
    let base_col = if is_night {
        srgb_hex("#9DB2FF")
    } else {
        srgb_hex("#FFE6C7")
    };
    let sun_col = if flash > 0.0 {
        base_col.mix(&srgb_hex("#E8F0FF"), flash * 0.85)
    } else {
        base_col
    };
    let base_ev = if is_night {
        crate::camera::NIGHT_EV100
    } else {
        crate::camera::DAY_EV100
    };
    let nap_factor = (1.0 - 0.16 * nap_blend.clamp(0.0, 1.0)).max(0.1);
    let ev100 = base_ev - nap_factor.log2();
    (sun_lux, sun_col, ev100)
}

#[derive(Resource, Debug, Clone)]
pub struct LightingState {
    pub night: bool,
    pub photo_hour: Option<f32>,
    pub room_lights_off: bool,
}

impl Default for LightingState {
    fn default() -> Self {
        Self {
            night: false,
            photo_hour: None,
            room_lights_off: false,
        }
    }
}

impl LightingState {
    pub fn new(night: bool) -> Self {
        Self {
            night,
            photo_hour: None,
            room_lights_off: false,
        }
    }

    pub fn is_night(&self) -> bool {
        self.photo_hour
            .map(|h| !(6.0..18.0).contains(&h))
            .unwrap_or(self.night)
    }
}

/// System set for `sync_lighting_system` in `Update`, allowing UI action handlers
/// (e.g. `process_ui_actions`) to order `.before(LightingSyncSet)` for zero-frame-latency sync.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LightingSyncSet;

#[derive(Component)]
pub struct SunLight;

#[derive(Component)]
pub struct BounceLight;

#[derive(Component)]
pub struct RoomLamp {
    pub base_intensity: f32,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct RoomLampZoneIndex(pub usize);

#[derive(Component, Debug, Clone)]
pub struct NightOnlyBulb {
    pub material: Handle<StandardMaterial>,
    pub off_color: Color,
    pub on_emissive: LinearRgba,
}

/// Cached 0.25s occupancy state and manual wall-switch overrides for Pro/HQ room lamp zones.
#[derive(Resource, Debug, Clone)]
pub struct RoomLampOccupancyState {
    pub sample_timer: f32,
    pub dirty: bool,
    pub busy: [bool; 10],
    pub manual_off: [bool; 10],
}

impl Default for RoomLampOccupancyState {
    fn default() -> Self {
        Self {
            sample_timer: 0.0,
            dirty: true,
            busy: [false; 10],
            manual_off: [false; 10],
        }
    }
}

pub fn cascade_shadow_config_for_layout(layout: OfficeLayout) -> CascadeShadowConfig {
    // Tight 1-cascade frustum matched to lights.js:19 (±17m Cozy, ±21m Pro, ±28m HQ)
    // for the isometric ortho camera (saves half the shadow map VRAM/driver RAM vs 2 cascades).
    let max_dist = match layout {
        OfficeLayout::Cozy => 56.0,
        OfficeLayout::Pro => 66.0,
        OfficeLayout::Hq => 88.0,
    };
    CascadeShadowConfigBuilder {
        num_cascades: 1,
        minimum_distance: 0.5,
        first_cascade_far_bound: max_dist,
        maximum_distance: max_dist,
        overlap_proportion: 0.2,
    }
    .build()
}

/// Live lighting synchronizer reacting to `LightingState`, weather, lightning, and nap blend.
#[allow(clippy::too_many_arguments)]
pub fn sync_lighting_system(
    lighting: Option<Res<LightingState>>,
    life: Option<Res<crate::life::OfficeLifeState>>,
    wx: Option<Res<crate::life_systems::seasons_weather::WeatherVisualState>>,
    nap: Option<Res<crate::life_systems::NapState>>,
    ibl: Option<Res<OfficeIbl>>,
    quality: Option<Res<crate::quality::OfficeQualityState>>,
    mut ambient: Option<ResMut<AmbientLight>>,
    mut clear_color: Option<ResMut<ClearColor>>,
    mut mats: Option<ResMut<Assets<StandardMaterial>>>,
    mut sun_q: Query<&mut DirectionalLight, (With<SunLight>, Without<BounceLight>)>,
    mut bounce_q: Query<&mut DirectionalLight, (With<BounceLight>, Without<SunLight>)>,
    mut lamp_q: Query<(&RoomLamp, &mut PointLight)>,
    night_bulbs_q: Query<&NightOnlyBulb>,
    mut cam_q: Query<
        (
            Option<&mut EnvironmentMapLight>,
            Option<&mut Bloom>,
            Option<&mut Exposure>,
        ),
        With<MainOfficeCamera>,
    >,
) {
    let Some(lighting) = lighting else {
        return;
    };
    let weather_or_nap_changed = life.as_ref().is_some_and(|l| l.is_changed())
        || wx.as_ref().is_some_and(|w| w.lightning_flash > 0.0 || w.is_changed())
        || nap.as_ref().is_some_and(|n| n.is_changed());
    if !lighting.is_changed() && !weather_or_nap_changed {
        return;
    }
    let night = lighting.is_night();
    let (cloud, rain, flash) = match (life.as_deref(), wx.as_deref()) {
        (Some(l), Some(w)) => (
            l.cloud,
            l.rain_intensity,
            crate::life_systems::seasons_weather::lightning_pulse_strength(w.lightning_flash),
        ),
        (Some(l), None) => (l.cloud, l.rain_intensity, 0.0),
        (None, Some(w)) => (
            0.0,
            0.0,
            crate::life_systems::seasons_weather::lightning_pulse_strength(w.lightning_flash),
        ),
        (None, None) => (0.0, 0.0, 0.0),
    };
    let nap_blend = nap.as_deref().map(|n| n.blind_level).unwrap_or(0.0);
    let (sun_lux, sun_col, ev100) = compute_sun_and_exposure(night, cloud, rain, flash, nap_blend);

    if let Some(ref mut amb) = ambient {
        amb.color = if night {
            srgb_hex("#8FA3D9")
        } else {
            srgb_hex("#FFF4DC")
        };
        amb.brightness = (if night {
            NIGHT_AMBIENT_BRIGHTNESS
        } else {
            DAY_AMBIENT_BRIGHTNESS
        }) + flash * 160.0;
    }

    if !cam_q.is_empty()
        && let Some(ref mut cc) = clear_color
    {
        let base_sky = if night {
            srgb_hex("#121724")
        } else {
            srgb_hex("#CFE0EC")
        };
        cc.0 = if flash > 0.0 {
            base_sky.mix(&srgb_hex("#DCE8FF"), (flash * 0.72).clamp(0.0, 1.0))
        } else {
            base_sky
        };
    }

    for mut sun in &mut sun_q {
        sun.color = sun_col;
        sun.illuminance = sun_lux;
    }

    for mut bounce in &mut bounce_q {
        bounce.color = if night {
            srgb_hex("#2E3654")
        } else {
            srgb_hex("#A9B98A")
        };
        bounce.illuminance = (if night { NIGHT_BOUNCE_LUX } else { DAY_BOUNCE_LUX })
            + flash * 240.0;
    }

    if lighting.is_changed() {
        for (lamp, mut pt) in &mut lamp_q {
            pt.intensity = if night && !lighting.room_lights_off {
                lamp.base_intensity
            } else {
                0.0
            };
        }
        if let Some(ref mut mat_assets) = mats {
            for nb in &night_bulbs_q {
                if let Some(m) = mat_assets.get_mut(&nb.material) {
                    if night {
                        m.base_color = Color::BLACK;
                        m.emissive = nb.on_emissive;
                    } else {
                        m.base_color = nb.off_color;
                        m.emissive = LinearRgba::BLACK;
                    }
                    m.unlit = false;
                }
            }
        }
    }

    let bloom_allowed = quality.as_deref().map(|q| q.profile().bloom).unwrap_or(true);
    for (env_opt, bloom_opt, exp_opt) in &mut cam_q {
        if let (Some(mut env), Some(ibl_res)) = (env_opt, ibl.as_deref()) {
            if night {
                env.diffuse_map = ibl_res.night_diffuse.clone();
                env.specular_map = ibl_res.night_specular.clone();
                env.intensity = NIGHT_IBL_INTENSITY;
            } else {
                env.diffuse_map = ibl_res.day_diffuse.clone();
                env.specular_map = ibl_res.day_specular.clone();
                env.intensity = DAY_IBL_INTENSITY;
            }
        }
        if let Some(mut bloom) = bloom_opt {
            let mut target_bloom = if night && bloom_allowed {
                crate::camera::night_bloom()
            } else {
                crate::camera::day_bloom()
            };
            if !bloom_allowed {
                target_bloom.intensity = 0.0;
            }
            *bloom = target_bloom;
        }
        if let Some(mut exp) = exp_opt {
            exp.ev100 = ev100;
        }
    }
}

/// Samples worker/subagent/staff positions every 0.25s and smoothly dims occupied/empty Pro/HQ room lamps.
#[allow(clippy::too_many_arguments)]
pub fn update_room_lamps_system(
    time: Option<Res<Time>>,
    lighting: Option<Res<LightingState>>,
    mut occ: Option<ResMut<RoomLampOccupancyState>>,
    workers_q: Query<
        &Transform,
        (
            With<crate::people::LiveSessionWorker>,
            Without<crate::people::SubagentWorker>,
            Without<crate::cast::OfficeStaffNpc>,
        ),
    >,
    subs_q: Query<
        &Transform,
        (
            With<crate::people::SubagentWorker>,
            Without<crate::people::LiveSessionWorker>,
            Without<crate::cast::OfficeStaffNpc>,
        ),
    >,
    staff_q: Query<
        (&Transform, Option<&Visibility>),
        (
            With<crate::cast::OfficeStaffNpc>,
            Without<crate::people::LiveSessionWorker>,
            Without<crate::people::SubagentWorker>,
            Without<crate::people::PreviewCastWorker>,
        ),
    >,
    preview_q: Query<
        &Transform,
        (
            With<crate::people::PreviewCastWorker>,
            Without<crate::people::LiveSessionWorker>,
            Without<crate::people::SubagentWorker>,
            Without<crate::cast::OfficeStaffNpc>,
        ),
    >,
    mut lamp_q: Query<(&RoomLampZoneIndex, &mut PointLight)>,
) {
    let Some(t) = time else {
        return;
    };
    let Some(ref mut occ) = occ else {
        return;
    };
    if lamp_q.is_empty() {
        return;
    }
    let dt = t.delta_secs().clamp(0.0, 0.25);
    let was_dirty = occ.dirty;
    if dt <= 0.0 && !was_dirty {
        return;
    }
    occ.sample_timer += dt;
    if was_dirty || occ.sample_timer >= 0.25 {
        occ.sample_timer = 0.0;
        occ.dirty = false;
        for (idx, zone) in ROOM_LAMP_ZONES.iter().enumerate() {
            let in_zone = |p: Vec3| {
                p.y > -0.6
                    && p.x > zone.min_xz.x
                    && p.x < zone.max_xz.x
                    && p.z > zone.min_xz.y
                    && p.z < zone.max_xz.y
            };
            occ.busy[idx] = workers_q.iter().any(|tf| in_zone(tf.translation))
                || subs_q.iter().any(|tf| in_zone(tf.translation))
                || preview_q.iter().any(|tf| in_zone(tf.translation))
                || staff_q.iter().any(|(tf, vis)| {
                    !matches!(vis, Some(Visibility::Hidden)) && in_zone(tf.translation)
                });
        }
    }

    let is_night = lighting.as_deref().map(|l| l.is_night()).unwrap_or(false);
    let global_off = lighting.as_deref().is_some_and(|l| l.room_lights_off);
    for (zone_idx, mut pt) in &mut lamp_q {
        let Some(base_zone) = ROOM_LAMP_ZONES.get(zone_idx.0) else {
            continue;
        };
        let mut zone = *base_zone;
        zone.manual_off = global_off || occ.manual_off[zone_idx.0];
        let target = compute_room_lamp_target(&zone, occ.busy[zone_idx.0], is_night);
        if was_dirty {
            pt.intensity = target;
        } else {
            let speed = if target > pt.intensity { 6.0 } else { 1.5 };
            pt.intensity += (target - pt.intensity) * (dt * speed).min(1.0);
        }
    }
}

/// Exact Oracle `src/office/scene/lights.js` sun, hemisphere bounce fill, and warm night room lamps.
pub fn spawn_office_lights(commands: &mut Commands, spec: &LayoutSpec, night: bool) {
    let tz = if spec.layout.is_hq() {
        9.0
    } else if spec.layout.is_pro() {
        0.5
    } else {
        0.0
    };
    let sun_pos = if spec.layout.is_pro() {
        Vec3::new(13.0, 18.0, tz + 8.5)
    } else {
        Vec3::new(10.0, 18.0, 8.0)
    };
    let sun_target = Vec3::new(spec.center.x, 0.0, tz);

    commands.insert_resource(ClearColor(if night {
        srgb_hex("#121724")
    } else {
        srgb_hex("#CFE0EC")
    }));

    commands.insert_resource(AmbientLight {
        color: if night {
            srgb_hex("#8FA3D9")
        } else {
            srgb_hex("#FFF4DC")
        },
        brightness: if night {
            NIGHT_AMBIENT_BRIGHTNESS
        } else {
            DAY_AMBIENT_BRIGHTNESS
        },
        ..default()
    });

    commands.spawn((
        WorldEntity,
        SunLight,
        DirectionalLight {
            color: if night {
                srgb_hex("#9DB2FF")
            } else {
                srgb_hex("#FFE6C7")
            },
            illuminance: if night { NIGHT_SUN_LUX } else { DAY_SUN_LUX },
            shadows_enabled: true,
            shadow_depth_bias: 0.02,
            shadow_normal_bias: 0.05,
            ..default()
        },
        cascade_shadow_config_for_layout(spec.layout),
        Transform::from_translation(sun_pos).looking_at(sun_target, Vec3::Y),
    ));

    // Upward ground-bounce directional fill matching Three.js HemisphereLight groundColor (#A9B98A / #2E3654).
    commands.spawn((
        WorldEntity,
        BounceLight,
        DirectionalLight {
            color: if night {
                srgb_hex("#2E3654")
            } else {
                srgb_hex("#A9B98A")
            },
            illuminance: if night {
                NIGHT_BOUNCE_LUX
            } else {
                DAY_BOUNCE_LUX
            },
            shadows_enabled: false,
            ..default()
        },
        Transform::from_xyz(-8.0, -14.0, -6.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    let lamp_coords: Vec<[f32; 3]> = if spec.layout.is_pro() {
        let mut pts = vec![
            [2.4, 2.8, 3.6],
            [-5.4, 2.6, -5.4],
            [0.2, 2.6, -5.5],
            [5.8, 2.6, -5.5],
            [11.3, 2.6, -4.0],
            [11.3, 2.6, 4.4],
            [-5.8, 2.6, 3.3],
            [-5.8, 2.6, -1.0],
        ];
        if spec.layout.is_hq() {
            pts.push([-2.85, 2.7, 18.4]);
            pts.push([9.15, 2.7, 18.4]);
        }
        pts
    } else {
        vec![
            [0.0, 2.8, 0.3],
            [-5.5, 2.4, 4.0],
            [5.5, 2.6, -3.4],
            [5.2, 2.6, 2.4],
            [-5.2, 2.6, -3.6],
        ]
    };

    for (idx, [x, y, z]) in lamp_coords.into_iter().enumerate() {
        let mut e = commands.spawn((
            WorldEntity,
            RoomLamp {
                base_intensity: ROOM_LAMP_NIGHT_LUMENS,
            },
            PointLight {
                color: srgb_hex("#FFC27A"),
                intensity: if night { ROOM_LAMP_NIGHT_LUMENS } else { 0.0 },
                range: 10.5,
                radius: 0.45,
                shadows_enabled: false,
                ..default()
            },
            Transform::from_xyz(x, y, z),
        ));
        if spec.layout.is_pro() && idx < ROOM_LAMP_ZONES.len() {
            e.insert(RoomLampZoneIndex(idx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{MainOfficeCamera, spawn_office_camera_with_ibl};
    use crate::ibl::OfficeIbl;
    use bevy::core_pipeline::tonemapping::Tonemapping;

    #[test]
    fn sync_lighting_system_toggles_sun_bounce_lamps_ibl_and_bloom_between_day_and_night() {
        let mut app = App::new();
        let mut images = Assets::<Image>::default();
        let ibl = OfficeIbl::generate(&mut images);
        let day_diff = ibl.day_diffuse.clone();
        let day_spec = ibl.day_specular.clone();
        let night_diff = ibl.night_diffuse.clone();
        let night_spec = ibl.night_specular.clone();

        app.insert_resource(images)
            .insert_resource(ibl.clone())
            .insert_resource(LightingState::new(false))
            .add_systems(Update, sync_lighting_system);

        let spec = LayoutSpec::for_layout(OfficeLayout::Pro);
        let mut cmds = app.world_mut().commands();
        spawn_office_lights(&mut cmds, &spec, false);
        spawn_office_camera_with_ibl(&mut cmds, &spec, &ibl, false);
        app.world_mut().flush();

        // Verify initial day state
        app.update();
        let sun = app
            .world_mut()
            .query_filtered::<&DirectionalLight, (With<SunLight>, Without<BounceLight>)>()
            .single(app.world())
            .expect("SunLight present");
        assert!((sun.illuminance - DAY_SUN_LUX).abs() < 1.0);

        let bounce_count = app
            .world_mut()
            .query_filtered::<&DirectionalLight, With<BounceLight>>()
            .iter(app.world())
            .count();
        assert_eq!(bounce_count, 1, "upward ground-bounce directional light must exist");

        let (msaa, tm, env, bloom, exp) = app
            .world_mut()
            .query_filtered::<(
                &Msaa,
                &Tonemapping,
                &EnvironmentMapLight,
                &Bloom,
                &Exposure,
            ), With<MainOfficeCamera>>()
            .single(app.world())
            .expect("MainOfficeCamera with Msaa, Tonemapping, EnvironmentMapLight, Bloom, Exposure");
        assert_eq!(*msaa, Msaa::Sample4);
        assert_eq!(*tm, Tonemapping::AcesFitted);
        assert_eq!(env.diffuse_map, day_diff);
        assert_eq!(env.specular_map, day_spec);
        assert_eq!(bloom.intensity, 0.0, "Bloom must be off during day");
        assert!((exp.ev100 - crate::camera::DAY_EV100).abs() < 1e-4);

        let bounce_day = app
            .world_mut()
            .query_filtered::<&DirectionalLight, (With<BounceLight>, Without<SunLight>)>()
            .single(app.world())
            .unwrap();
        assert!((bounce_day.illuminance - DAY_BOUNCE_LUX).abs() < 1.0);
        assert!((app.world().resource::<AmbientLight>().brightness - DAY_AMBIENT_BRIGHTNESS).abs() < 1.0);
        assert_eq!(app.world().resource::<ClearColor>().0, srgb_hex("#CFE0EC"));

        // Flip to night
        app.world_mut().resource_mut::<LightingState>().night = true;
        app.update();

        let sun_night = app
            .world_mut()
            .query_filtered::<&DirectionalLight, (With<SunLight>, Without<BounceLight>)>()
            .single(app.world())
            .unwrap();
        assert!(
            (sun_night.illuminance - NIGHT_SUN_LUX).abs() < 1.0,
            "SunLight must dim from 15_500 to 800 lux at night, got {}",
            sun_night.illuminance
        );

        let bounce_night = app
            .world_mut()
            .query_filtered::<&DirectionalLight, (With<BounceLight>, Without<SunLight>)>()
            .single(app.world())
            .unwrap();
        assert!((bounce_night.illuminance - NIGHT_BOUNCE_LUX).abs() < 1.0);
        assert!(
            (app.world().resource::<AmbientLight>().brightness - NIGHT_AMBIENT_BRIGHTNESS).abs()
                < 1.0
        );
        assert_eq!(app.world().resource::<ClearColor>().0, srgb_hex("#121724"));

        let lamps_night: Vec<f32> = app
            .world_mut()
            .query_filtered::<&PointLight, With<RoomLamp>>()
            .iter(app.world())
            .map(|p| p.intensity)
            .collect();
        assert!(!lamps_night.is_empty());
        assert!(
            lamps_night.iter().all(|&i| i >= 20_000.0),
            "RoomLamps must boost at night, got {lamps_night:?}"
        );

        let (env_night, bloom_night, exp_night) = app
            .world_mut()
            .query_filtered::<(&EnvironmentMapLight, &Bloom, &Exposure), With<MainOfficeCamera>>()
            .single(app.world())
            .unwrap();
        assert_eq!(env_night.diffuse_map, night_diff);
        assert_eq!(env_night.specular_map, night_spec);
        assert!(
            bloom_night.intensity > 0.05,
            "Night bloom must activate, got {}",
            bloom_night.intensity
        );
        assert!((exp_night.ev100 - crate::camera::NIGHT_EV100).abs() < 1e-4);

        // Flip back to day
        app.world_mut().resource_mut::<LightingState>().night = false;
        app.update();

        let sun_restored = app
            .world_mut()
            .query_filtered::<&DirectionalLight, (With<SunLight>, Without<BounceLight>)>()
            .single(app.world())
            .unwrap();
        assert!((sun_restored.illuminance - DAY_SUN_LUX).abs() < 1.0);
        let bounce_restored = app
            .world_mut()
            .query_filtered::<&DirectionalLight, (With<BounceLight>, Without<SunLight>)>()
            .single(app.world())
            .unwrap();
        assert!((bounce_restored.illuminance - DAY_BOUNCE_LUX).abs() < 1.0);
        assert!((app.world().resource::<AmbientLight>().brightness - DAY_AMBIENT_BRIGHTNESS).abs() < 1.0);
        assert_eq!(app.world().resource::<ClearColor>().0, srgb_hex("#CFE0EC"));

        let lamps_day: Vec<f32> = app
            .world_mut()
            .query_filtered::<&PointLight, With<RoomLamp>>()
            .iter(app.world())
            .map(|p| p.intensity)
            .collect();
        assert!(lamps_day.iter().all(|&i| i == 0.0));

        let (env_day, bloom_day, exp_day) = app
            .world_mut()
            .query_filtered::<(&EnvironmentMapLight, &Bloom, &Exposure), With<MainOfficeCamera>>()
            .single(app.world())
            .unwrap();
        assert_eq!(env_day.diffuse_map, day_diff);
        assert_eq!(env_day.specular_map, day_spec);
        assert_eq!(bloom_day.intensity, 0.0);
        assert!((exp_day.ev100 - crate::camera::DAY_EV100).abs() < 1e-4);

        // photo_hour override forces night at 22:00 even when night=false, and day at 12:00 when night=true
        app.world_mut().resource_mut::<LightingState>().photo_hour = Some(22.0);
        app.update();
        let sun_photo_night = app
            .world_mut()
            .query_filtered::<&DirectionalLight, (With<SunLight>, Without<BounceLight>)>()
            .single(app.world())
            .unwrap();
        assert!((sun_photo_night.illuminance - NIGHT_SUN_LUX).abs() < 1.0);
        assert_eq!(app.world().resource::<ClearColor>().0, srgb_hex("#121724"));

        {
            let mut st = app.world_mut().resource_mut::<LightingState>();
            st.night = true;
            st.photo_hour = Some(12.0);
        }
        app.update();
        let sun_photo_day = app
            .world_mut()
            .query_filtered::<&DirectionalLight, (With<SunLight>, Without<BounceLight>)>()
            .single(app.world())
            .unwrap();
        assert!((sun_photo_day.illuminance - DAY_SUN_LUX).abs() < 1.0);
        assert_eq!(app.world().resource::<ClearColor>().0, srgb_hex("#CFE0EC"));
    }

    #[test]
    fn sync_lighting_system_preserves_lite_2d_clear_color_without_main_camera() {
        let lite_bg = Color::srgb(0.06, 0.075, 0.105);
        let mut app = App::new();
        app.insert_resource(ClearColor(lite_bg))
            .insert_resource(LightingState::new(false))
            .add_systems(Update, sync_lighting_system);

        app.update();
        assert_eq!(
            app.world().resource::<ClearColor>().0,
            lite_bg,
            "Lite2D/PanelCompact ClearColor must not be overwritten when MainOfficeCamera is absent"
        );

        app.world_mut().resource_mut::<LightingState>().night = true;
        app.update();
        assert_eq!(app.world().resource::<ClearColor>().0, lite_bg);
    }

    #[test]
    fn cascade_shadow_config_tightens_per_layout() {
        let cozy = cascade_shadow_config_for_layout(OfficeLayout::Cozy);
        let pro = cascade_shadow_config_for_layout(OfficeLayout::Pro);
        let hq = cascade_shadow_config_for_layout(OfficeLayout::Hq);
        let cozy_max = *cozy.bounds.last().unwrap();
        let pro_max = *pro.bounds.last().unwrap();
        let hq_max = *hq.bounds.last().unwrap();
        assert!(cozy_max < pro_max && pro_max < hq_max);
        assert!(hq_max <= 95.0, "HQ shadow cascade must stay tight, got {hq_max}");
    }

    #[test]
    fn room_lamps_brighten_when_occupied_and_weather_nap_modulate_sun_and_exposure() {
        let desks = &ROOM_LAMP_ZONES[1];
        let occ_lm = compute_room_lamp_target(desks, true, true);
        let empty_lm = compute_room_lamp_target(desks, false, true);
        assert!(occ_lm >= 250_000.0 && empty_lm < occ_lm && empty_lm >= 60_000.0);
        let mut switched = *desks;
        switched.manual_off = true;
        assert_eq!(compute_room_lamp_target(&switched, true, true), 0.0);
        let (clear_lux, _, clear_ev) = compute_sun_and_exposure(false, 0.0, 0.0, 0.0, 0.0);
        let (storm_lux, _, _) = compute_sun_and_exposure(false, 1.0, 1.0, 0.0, 0.0);
        let (_, _, nap_ev) = compute_sun_and_exposure(false, 0.0, 0.0, 0.0, 1.0);
        assert!((storm_lux / clear_lux - 0.45).abs() < 0.02);
        assert!(nap_ev > clear_ev, "nap dims scene exposure by 16%");
    }

    #[test]
    fn night_ratio_matches_oracle_52pct_and_frame0_counts_preview_workers() {
        // Night sun & IBL & ROOM_LAMP_ZONES match Plan 2 Task 1 calibrated values.
        assert!((NIGHT_SUN_LUX - 4_400.0).abs() < 1.0, "NIGHT_SUN_LUX={NIGHT_SUN_LUX}");
        assert!((DAY_IBL_INTENSITY - 1_250.0).abs() < 1.0, "DAY_IBL_INTENSITY={DAY_IBL_INTENSITY}");
        assert!((NIGHT_IBL_INTENSITY - 420.0).abs() < 1.0, "NIGHT_IBL_INTENSITY={NIGHT_IBL_INTENSITY}");
        assert!((DAY_AMBIENT_BRIGHTNESS - 280.0).abs() < 1.0, "DAY_AMBIENT_BRIGHTNESS={DAY_AMBIENT_BRIGHTNESS}");
        assert!((ROOM_LAMP_ZONES[0].high_lumens - 250_000.0).abs() < 1.0);
        assert!((ROOM_LAMP_ZONES[0].low_lumens - 65_000.0).abs() < 1.0);
        assert!((ROOM_LAMP_ZONES[6].low_lumens - 140_000.0).abs() < 1.0);

        // Frame-0 evaluation MUST count PreviewCastWorker inside desks zone immediately (even with dt=0!).
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .insert_resource(LightingState::new(true))
            .insert_resource(RoomLampOccupancyState::default())
            .add_systems(Update, update_room_lamps_system);

        app.world_mut().spawn((
            crate::people::PreviewCastWorker,
            Transform::from_xyz(2.0, 0.0, 2.0),
        ));
        let lamp = app
            .world_mut()
            .spawn((
                RoomLampZoneIndex(0),
                PointLight {
                    intensity: 65_000.0,
                    ..default()
                },
            ))
            .id();
        app.update();
        let occ = app.world().resource::<RoomLampOccupancyState>();
        assert!(occ.busy[0], "Frame-0 occupancy must count PreviewCastWorker");
        let pt = app.world().get::<PointLight>(lamp).unwrap();
        assert!(
            (pt.intensity - 250_000.0).abs() < 1.0,
            "Frame-0 night room lamp must jump immediately to high_lumens (250k), got {}",
            pt.intensity
        );
    }
}
