//! Layer-3 offscreen 3D chibi headshot (`96×96`) and `Settings → Characters`
//! duo card (`360×260` Pixar/Toy) portrait renderer (`portraits.js` & `chat-avatars.js`).

use crate::camera::DAY_EV100;
use crate::chibi::{ChibiConfig, ChibiDims, ChibiLook, WorkerAnim, spawn_chibi};
use crate::chibi_meshes::ChibiMeshCache;
use crate::palette::{WorldEntity, WorldPalette, parse_hex_rgb};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::camera::{ClearColorConfig, Exposure, RenderTarget};
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy::render::view::RenderLayers;
use std::collections::{HashMap, HashSet, VecDeque};

pub const PORTRAIT_RENDER_LAYER: usize = 3;
pub const PORTRAIT_HEADSHOT_SIZE: u32 = 96;
pub const PORTRAIT_CARD_SIZE: (u32, u32) = (360, 260);
const PORTRAIT_STAGE_POS: Vec3 = Vec3::new(0.0, 220.0, 0.0);

/// Seven saturated 2-stop vertical gradient portrait pairs (`chat-avatars.js:12`).
pub const PORTRAIT_GRADIENT_BG: [(&str, &str); 7] = [
    ("#BFD8FF", "#5E9BF0"),
    ("#FFD2B0", "#EE8A52"),
    ("#C6EDCF", "#5DB477"),
    ("#E9CDF5", "#A66BCB"),
    ("#FFEBA8", "#E0AE2A"),
    ("#C3E6EA", "#4E9CA8"),
    ("#FFC9D3", "#E26A86"),
];

pub fn portrait_gradient_pair(idx: usize) -> (&'static str, &'static str) {
    PORTRAIT_GRADIENT_BG[idx % PORTRAIT_GRADIENT_BG.len()]
}

/// Seven soft pastel portrait backgrounds (top stops of `PORTRAIT_GRADIENT_BG`).
pub const PORTRAIT_PASTEL_BG: [&str; 7] = [
    "#BFD8FF", "#FFD2B0", "#C6EDCF", "#E9CDF5", "#FFEBA8", "#C3E6EA", "#FFC9D3",
];

pub fn portrait_pastel_bg(idx: usize) -> &'static str {
    PORTRAIT_PASTEL_BG[idx % PORTRAIT_PASTEL_BG.len()]
}

pub fn portrait_headshot_key(look: ChibiLook, identity: &str) -> String {
    format!("{look:?}|{identity}")
}

#[derive(Component, Debug, Clone, Copy)]
pub struct PortraitCamera;

#[derive(Component, Debug, Clone, Copy)]
struct PortraitStageEntity;

enum PortraitJob {
    Headshot {
        key: String,
        cfg: ChibiConfig,
        bg_hex: &'static str,
        handle: Handle<Image>,
    },
    DuoCard {
        look: ChibiLook,
        handle: Handle<Image>,
    },
}

enum PortraitJobKind {
    Headshot(String, u64),
    DuoCard(ChibiLook),
}

struct ActivePortraitStage {
    kind: PortraitJobKind,
    roots: Vec<Entity>,
    frames_left: u8,
    target_handle: Handle<Image>,
}

#[derive(Resource, Default)]
pub struct PortraitStudio {
    pub headshots: HashMap<String, Handle<Image>>,
    pub cards: HashMap<ChibiLook, Handle<Image>>,
    ready_headshots: HashSet<String>,
    ready_cards: HashSet<ChibiLook>,
    queued_keys: HashSet<String>,
    pending: VecDeque<PortraitJob>,
    active: Option<ActivePortraitStage>,
    tracked_images: Vec<Handle<Image>>,
    headshot_gen: u64,
    deferred_remove_images: Vec<Handle<Image>>,
    gradient_mats: HashMap<usize, Handle<StandardMaterial>>,
}

fn alloc_portrait_image(images: &mut Assets<Image>, w: u32, h: u32) -> Handle<Image> {
    let mut img = Image::new_fill(
        Extent3d {
            width: w.max(1),
            height: h.max(1),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Rgba8UnormSrgb,
        default(),
    );
    img.texture_descriptor.usage |=
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC;
    images.add(img)
}

impl PortraitStudio {
    pub fn queue_headshot(
        &mut self,
        images: &mut Assets<Image>,
        key: String,
        cfg: ChibiConfig,
        bg_idx: usize,
    ) -> Handle<Image> {
        if let Some(h) = self.headshots.get(&key) {
            return h.clone();
        }
        let handle = alloc_portrait_image(images, PORTRAIT_HEADSHOT_SIZE, PORTRAIT_HEADSHOT_SIZE);
        self.tracked_images.push(handle.clone());
        self.headshots.insert(key.clone(), handle.clone());
        if self.queued_keys.insert(key.clone()) {
            self.pending.push_back(PortraitJob::Headshot {
                key,
                cfg,
                bg_hex: portrait_pastel_bg(bg_idx),
                handle: handle.clone(),
            });
        }
        handle
    }

    pub fn queue_duo_cards(&mut self, images: &mut Assets<Image>) {
        for look in [ChibiLook::Pixar, ChibiLook::Toy] {
            if self.cards.contains_key(&look) {
                continue;
            }
            let handle = alloc_portrait_image(images, PORTRAIT_CARD_SIZE.0, PORTRAIT_CARD_SIZE.1);
            self.tracked_images.push(handle.clone());
            self.cards.insert(look, handle.clone());
            self.pending.push_back(PortraitJob::DuoCard { look, handle });
        }
    }

    pub fn get_headshot(&self, key: &str) -> Option<&Handle<Image>> {
        self.headshots.get(key)
    }

    pub fn get_card(&self, look: ChibiLook) -> Option<&Handle<Image>> {
        self.cards.get(&look)
    }

    pub fn is_headshot_ready(&self, key: &str) -> bool {
        self.ready_headshots.contains(key)
    }

    pub fn is_card_ready(&self, look: ChibiLook) -> bool {
        self.ready_cards.contains(&look)
    }

    pub fn invalidate_headshots(&mut self, images: &mut Assets<Image>) -> Vec<Handle<Image>> {
        self.headshot_gen = self.headshot_gen.wrapping_add(1);
        let empty = HashSet::new();
        self.prune_headshots(images, &empty)
    }

    /// Drops cached or queued headshots whose keys are absent from `live_keys`, freeing their
    /// `Assets<Image>` entries (or deferring an active render target) and returning all removed handles.
    pub fn prune_headshots(
        &mut self,
        images: &mut Assets<Image>,
        live_keys: &HashSet<String>,
    ) -> Vec<Handle<Image>> {
        let active_target_id = self.active.as_ref().map(|a| a.target_handle.id());
        let mut removed_handles = Vec::new();
        let mut removed_ids = HashSet::new();
        let drop_keys: Vec<String> = self
            .headshots
            .keys()
            .filter(|k| !live_keys.contains(*k))
            .cloned()
            .collect();
        for k in drop_keys {
            self.ready_headshots.remove(&k);
            self.queued_keys.remove(&k);
            if let Some(handle) = self.headshots.remove(&k) {
                if removed_ids.insert(handle.id()) {
                    if Some(handle.id()) == active_target_id {
                        self.deferred_remove_images.push(handle.clone());
                    } else {
                        images.remove(&handle);
                    }
                    removed_handles.push(handle);
                }
            }
        }
        self.pending.retain(|job| match job {
            PortraitJob::Headshot { key, handle, .. } if !live_keys.contains(key) => {
                self.ready_headshots.remove(key);
                self.queued_keys.remove(key);
                if removed_ids.insert(handle.id()) {
                    if Some(handle.id()) == active_target_id {
                        self.deferred_remove_images.push(handle.clone());
                    } else {
                        images.remove(handle);
                    }
                    removed_handles.push(handle.clone());
                }
                false
            }
            _ => true,
        });
        if !removed_ids.is_empty() {
            self.tracked_images.retain(|h| !removed_ids.contains(&h.id()));
        }
        removed_handles
    }

    pub fn purge(
        &mut self,
        commands: &mut Commands,
        images: &mut Assets<Image>,
    ) -> Vec<Handle<Image>> {
        if let Some(active) = self.active.take() {
            for ent in active.roots {
                commands.entity(ent).try_despawn();
            }
        }
        self.pending.clear();
        let mut removed = Vec::new();
        let mut seen = HashSet::new();
        let mut remove_handle = |h: Handle<Image>| {
            if seen.insert(h.id()) {
                images.remove(&h);
                removed.push(h);
            }
        };
        for (_, h) in self.headshots.drain() {
            remove_handle(h);
        }
        for (_, h) in self.cards.drain() {
            remove_handle(h);
        }
        for h in self.deferred_remove_images.drain(..) {
            remove_handle(h);
        }
        for h in self.tracked_images.drain(..) {
            remove_handle(h);
        }
        self.ready_headshots.clear();
        self.ready_cards.clear();
        self.queued_keys.clear();
        self.gradient_mats.clear();
        removed
    }
}

fn isolate_subtree_to_portrait_layer(world: &mut World, root: Entity) {
    let layer = RenderLayers::layer(PORTRAIT_RENDER_LAYER);
    let mut stack = vec![root];
    while let Some(ent) = stack.pop() {
        let children: Vec<Entity> = world
            .get::<Children>(ent)
            .map(|c| c.iter().collect())
            .unwrap_or_default();
        if let Ok(mut e) = world.get_entity_mut(ent) {
            e.insert((PortraitStageEntity, layer.clone()));
            e.remove::<WorldEntity>();
        }
        stack.extend(children);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn step_portrait_studio_system(
    mut commands: Commands,
    mut studio: ResMut<PortraitStudio>,
    chibi_cache: Option<Res<ChibiMeshCache>>,
    ibl: Option<Res<crate::ibl::OfficeIbl>>,
    mut palette: Option<ResMut<WorldPalette>>,
    mut materials: Option<ResMut<Assets<StandardMaterial>>>,
    mut images: Option<ResMut<Assets<Image>>>,
) {
    if let Some(active) = studio.active.as_mut() {
        if active.frames_left > 0 {
            active.frames_left -= 1;
            return;
        }
        let done = studio.active.take().unwrap();
        match done.kind {
            PortraitJobKind::Headshot(k, done_gen) => {
                if done_gen == studio.headshot_gen
                    && studio
                        .headshots
                        .get(&k)
                        .is_some_and(|h| h.id() == done.target_handle.id())
                {
                    studio.ready_headshots.insert(k);
                }
            }
            PortraitJobKind::DuoCard(look) => {
                studio.ready_cards.insert(look);
            }
        }
        for ent in done.roots {
            commands.entity(ent).try_despawn();
        }
        if let Some(imgs) = images.as_deref_mut() {
            for h in studio.deferred_remove_images.drain(..) {
                imgs.remove(&h);
            }
        }
    }

    let Some(job) = studio.pending.pop_front() else {
        return;
    };
    let (Some(cache), Some(pal), Some(mats)) =
        (chibi_cache.as_deref(), palette.as_deref_mut(), materials.as_deref_mut())
    else {
        studio.pending.push_front(job);
        return;
    };

    let mut stage_roots = Vec::with_capacity(6);

    // Portrait key & fill lights isolated onto Layer 3 (`portraits.js:19-20`)
    let hemi = commands
        .spawn((
            PortraitStageEntity,
            RenderLayers::layer(PORTRAIT_RENDER_LAYER),
            DirectionalLight {
                color: Color::srgb(1.0, 0.96, 0.90),
                illuminance: 14_000.0,
                shadows_enabled: false,
                ..default()
            },
            Transform::from_translation(PORTRAIT_STAGE_POS + Vec3::new(-2.0, 4.0, 5.0))
                .looking_at(PORTRAIT_STAGE_POS + Vec3::Y * 0.9, Vec3::Y),
        ))
        .id();
    let fill = commands
        .spawn((
            PortraitStageEntity,
            RenderLayers::layer(PORTRAIT_RENDER_LAYER),
            PointLight {
                color: Color::srgb(0.95, 0.97, 1.0),
                intensity: 32_000.0,
                range: 16.0,
                shadows_enabled: false,
                ..default()
            },
            Transform::from_translation(PORTRAIT_STAGE_POS + Vec3::new(2.2, 2.0, 3.0)),
        ))
        .id();
    stage_roots.push(hemi);
    stage_roots.push(fill);

    let (stage_kind, target_handle) = match job {
        PortraitJob::Headshot {
            key,
            cfg,
            bg_hex,
            handle,
        } => {
            studio.queued_keys.remove(&key);
            let target_handle = handle.clone();
            let d = ChibiDims::for_look(cfg.look);
            let rig = spawn_chibi(
                &mut commands,
                cache,
                pal,
                mats,
                &cfg,
                PORTRAIT_STAGE_POS,
                0.18,
                WorkerAnim::Rest,
                0.0,
                false,
            );
            stage_roots.push(rig);

            let top_y = d.head_y + d.r * d.sy * 1.18;
            let h_fit = top_y * 0.64;
            let focus_y = top_y - h_fit * 0.47;
            let fov = 24.0_f32.to_radians();
            let dist = (h_fit * 1.05) / (2.0 * (fov * 0.5).tan());
            let bg_idx = PORTRAIT_PASTEL_BG
                .iter()
                .position(|&h| h == bg_hex)
                .unwrap_or(0)
                % PORTRAIT_PASTEL_BG.len();
            let (top_hex, bot_hex) = portrait_gradient_pair(bg_idx);
            let (r, g, b) = parse_hex_rgb(top_hex);
            // Spawn 2-stop vertical gradient backdrop behind headshot (`chat-avatars.js:37-38`)
            let bg_mat = if let Some(cached) = studio.gradient_mats.get(&bg_idx) {
                Some(cached.clone())
            } else if let Some(imgs) = images.as_deref_mut() {
                let mut c = station_canvas2d::Canvas2d::new(16, 96);
                c.linear_gradient_rect(
                    0.0,
                    0.0,
                    16.0,
                    96.0,
                    (0.0, 0.0),
                    (0.0, 96.0),
                    &[
                        (0.0, station_canvas2d::hex(top_hex)),
                        (1.0, station_canvas2d::hex(bot_hex)),
                    ],
                );
                let mat_h = pal.textured_unlit(imgs, mats, c.into_surface());
                studio.gradient_mats.insert(bg_idx, mat_h.clone());
                Some(mat_h)
            } else {
                None
            };
            if let Some(bg_mat) = bg_mat {
                let bg_ent = commands
                    .spawn((
                        PortraitStageEntity,
                        RenderLayers::layer(PORTRAIT_RENDER_LAYER),
                        Mesh3d(pal.unit_plane.clone()),
                        MeshMaterial3d(bg_mat),
                        Transform::from_translation(
                            PORTRAIT_STAGE_POS + Vec3::new(0.0, focus_y, -1.6),
                        )
                        .with_scale(Vec3::new(3.2, 3.2, 1.0)),
                        bevy::pbr::NotShadowCaster,
                    ))
                    .id();
                stage_roots.push(bg_ent);
            }
            let cam = commands
                .spawn((
                    PortraitStageEntity,
                    PortraitCamera,
                    RenderLayers::layer(PORTRAIT_RENDER_LAYER),
                    Camera {
                        hdr: true,
                        order: -10,
                        clear_color: ClearColorConfig::Custom(Color::srgb_u8(r, g, b)),
                        target: RenderTarget::Image(handle.into()),
                        ..default()
                    },
                    Camera3d::default(),
                    Projection::Perspective(PerspectiveProjection {
                        fov,
                        aspect_ratio: 1.0,
                        near: 0.05,
                        far: 30.0,
                    }),
                    Msaa::Sample4,
                    Tonemapping::AcesFitted,
                    Exposure { ev100: DAY_EV100 },
                    Transform::from_translation(
                        PORTRAIT_STAGE_POS + Vec3::new(0.0, focus_y + h_fit * 0.06, dist),
                    )
                    .looking_at(PORTRAIT_STAGE_POS + Vec3::new(0.0, focus_y, 0.0), Vec3::Y),
                ))
                .id();
            if let Some(office_ibl) = ibl.as_deref() {
                commands.entity(cam).insert(EnvironmentMapLight {
                    diffuse_map: office_ibl.day_diffuse.clone(),
                    specular_map: office_ibl.day_specular.clone(),
                    intensity: crate::lights::DAY_IBL_INTENSITY,
                    ..default()
                });
            }
            stage_roots.push(cam);
            (PortraitJobKind::Headshot(key, studio.headshot_gen), target_handle)
        }
        PortraitJob::DuoCard { look, handle } => {
            let target_handle = handle.clone();
            let spread = if look == ChibiLook::Toy { 0.42 * 1.28 } else { 0.42 };
            let mut mai = ChibiConfig::for_agent("claude", "Mai", 1);
            mai.shirt = "#E8865F";
            mai.hair = "#3B2618";
            mai.hair_style = crate::chibi_meshes::HairStyle::Ponytail;
            mai.accessory = Some("headphones");
            mai.pants = "#33415C";
            mai.look = look;

            let mut long = ChibiConfig::for_agent("codex", "Long", 2);
            long.shirt = "#5F8FD8";
            long.hair = "#1E1E24";
            long.hair_style = crate::chibi_meshes::HairStyle::Spiky;
            long.accessory = Some("glasses");
            long.pants = "#3A3A44";
            long.look = look;

            let rig_mai = spawn_chibi(
                &mut commands,
                cache,
                pal,
                mats,
                &mai,
                PORTRAIT_STAGE_POS + Vec3::new(-spread, 0.0, 0.0),
                0.32,
                WorkerAnim::Rest,
                0.0,
                false,
            );
            let rig_long = spawn_chibi(
                &mut commands,
                cache,
                pal,
                mats,
                &long,
                PORTRAIT_STAGE_POS + Vec3::new(spread, 0.0, 0.0),
                -0.32,
                WorkerAnim::Rest,
                0.4,
                false,
            );
            stage_roots.push(rig_mai);
            stage_roots.push(rig_long);

            // 0.3m soft ground shadow discs under each chibi (`portraits.js:22-28`)
            let shadow_m = pal.add_owned_material(
                mats,
                StandardMaterial {
                    base_color: Color::srgba(0.0, 0.0, 0.0, 0.16),
                    unlit: true,
                    alpha_mode: AlphaMode::Blend,
                    ..default()
                },
            );
            for sx in [-spread, spread] {
                let disc = commands
                    .spawn((
                        PortraitStageEntity,
                        RenderLayers::layer(PORTRAIT_RENDER_LAYER),
                        Mesh3d(pal.unit_cyl.clone()),
                        MeshMaterial3d(shadow_m.clone()),
                        Transform::from_translation(PORTRAIT_STAGE_POS + Vec3::new(sx, 0.002, 0.0))
                            .with_scale(Vec3::new(0.60, 0.002, 0.60)),
                        bevy::pbr::NotShadowCaster,
                    ))
                    .id();
                stage_roots.push(disc);
            }

            // Box3 auto-fit framing (`portraits.js:31-35`) + transparent alpha=0 clear
            let d = ChibiDims::for_look(look);
            let size_y = d.head_y + d.r * d.sy * 1.15;
            let size_x = (spread + d.r * d.sx * 1.1) * 2.0;
            let mid_y = size_y * 0.5;
            let aspect = PORTRAIT_CARD_SIZE.0 as f32 / PORTRAIT_CARD_SIZE.1 as f32;
            let fov = 26.0_f32.to_radians();
            let fit = (size_y * 1.12).max((size_x * 1.15) / aspect);
            let dist = fit / (2.0 * (fov * 0.5).tan());
            let cam = commands
                .spawn((
                    PortraitStageEntity,
                    PortraitCamera,
                    RenderLayers::layer(PORTRAIT_RENDER_LAYER),
                    Camera {
                        hdr: true,
                        order: -10,
                        clear_color: ClearColorConfig::Custom(Color::srgba(0.0, 0.0, 0.0, 0.0)),
                        target: RenderTarget::Image(handle.into()),
                        ..default()
                    },
                    Camera3d::default(),
                    Projection::Perspective(PerspectiveProjection {
                        fov,
                        aspect_ratio: aspect,
                        near: 0.05,
                        far: 30.0,
                    }),
                    Msaa::Sample4,
                    Tonemapping::AcesFitted,
                    Exposure { ev100: DAY_EV100 },
                    Transform::from_translation(
                        PORTRAIT_STAGE_POS + Vec3::new(0.0, mid_y + size_y * 0.12, dist),
                    )
                    .looking_at(
                        PORTRAIT_STAGE_POS + Vec3::new(0.0, mid_y + size_y * 0.02, 0.0),
                        Vec3::Y,
                    ),
                ))
                .id();
            if let Some(office_ibl) = ibl.as_deref() {
                commands.entity(cam).insert(EnvironmentMapLight {
                    diffuse_map: office_ibl.day_diffuse.clone(),
                    specular_map: office_ibl.day_specular.clone(),
                    intensity: crate::lights::DAY_IBL_INTENSITY,
                    ..default()
                });
            }
            stage_roots.push(cam);
            (PortraitJobKind::DuoCard(look), target_handle)
        }
    };

    let roots_clone = stage_roots.clone();
    commands.queue(move |world: &mut World| {
        for r in roots_clone {
            isolate_subtree_to_portrait_layer(world, r);
        }
    });

    studio.active = Some(ActivePortraitStage {
        kind: stage_kind,
        roots: stage_roots,
        frames_left: 2,
        target_handle,
    });
}

pub struct PortraitStudioPlugin;

impl Plugin for PortraitStudioPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PortraitStudio>()
            .add_systems(Update, step_portrait_studio_system);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portrait_studio_uses_isolated_render_layer_3_and_pastel_palette_cycles_7_colors() {
        assert_eq!(PORTRAIT_RENDER_LAYER, 3);
        let bg0 = portrait_pastel_bg(0);
        let bg6 = portrait_pastel_bg(6);
        assert_ne!(bg0, bg6);
        assert_eq!(portrait_pastel_bg(7), bg0);

        let mut app = App::new();
        let mut imgs = Assets::<Image>::default();
        let mut meshes = Assets::<Mesh>::default();
        let mut mats = Assets::<StandardMaterial>::default();
        let pal = WorldPalette::new(&mut meshes);
        let cache = ChibiMeshCache::build(&mut meshes, &mut mats, &mut imgs);

        let mut studio = PortraitStudio::default();
        let h = studio.queue_headshot(
            &mut imgs,
            portrait_headshot_key(ChibiLook::Pixar, "sess-1"),
            ChibiConfig::for_agent("claude", "Mai", 1),
            0,
        );
        assert_eq!(studio.get_headshot(&portrait_headshot_key(ChibiLook::Pixar, "sess-1")), Some(&h));

        app.insert_resource(imgs)
            .insert_resource(meshes)
            .insert_resource(mats)
            .insert_resource(pal)
            .insert_resource(cache)
            .insert_resource(studio)
            .add_systems(Update, step_portrait_studio_system);

        // Tick 1: spawns stage entities + recursively tags every child with Layer 3
        app.update();
        let stage_count = app
            .world_mut()
            .query_filtered::<Entity, With<PortraitStageEntity>>()
            .iter(app.world())
            .count();
        assert!(stage_count > 10, "expected portrait rig subtree, got {stage_count}");
        for (ent, layers) in app
            .world_mut()
            .query_filtered::<(Entity, &RenderLayers), With<PortraitStageEntity>>()
            .iter(app.world())
        {
            assert_eq!(
                *layers,
                RenderLayers::layer(3),
                "portrait entity {ent:?} must stay isolated on Layer 3"
            );
            assert!(
                app.world().get::<WorldEntity>(ent).is_none(),
                "portrait entity must not be tagged WorldEntity"
            );
        }

        // Finish 2 settle frames + cleanup tick
        app.update();
        app.update();
        app.update();
        let after_count = app
            .world_mut()
            .query_filtered::<Entity, With<PortraitStageEntity>>()
            .iter(app.world())
            .count();
        assert_eq!(after_count, 0, "stage entities must despawn after capture");
    }

    #[test]
    fn duo_cards_clear_transparent_and_headshots_use_vertical_gradients() {
        let (top, bot) = portrait_gradient_pair(0);
        assert_eq!((top, bot), ("#BFD8FF", "#5E9BF0"));
        assert_ne!(top, bot);

        let mut app = App::new();
        let mut imgs = Assets::<Image>::default();
        let mut meshes = Assets::<Mesh>::default();
        let mut mats = Assets::<StandardMaterial>::default();
        let pal = WorldPalette::new(&mut meshes);
        let cache = ChibiMeshCache::build(&mut meshes, &mut mats, &mut imgs);

        let mut studio = PortraitStudio::default();
        studio.queue_duo_cards(&mut imgs);

        app.insert_resource(imgs)
            .insert_resource(meshes)
            .insert_resource(mats)
            .insert_resource(pal)
            .insert_resource(cache)
            .insert_resource(studio)
            .add_systems(Update, step_portrait_studio_system);

        app.update();
        let cam = app
            .world_mut()
            .query_filtered::<&Camera, With<PortraitCamera>>()
            .single(app.world())
            .expect("DuoCard PortraitCamera must spawn");
        match cam.clear_color {
            ClearColorConfig::Custom(c) => {
                assert!(
                    c.alpha() <= 0.01,
                    "DuoCard PortraitCamera must clear transparent (alpha=0), got {:?}",
                    c
                );
            }
            other => panic!("expected transparent Custom clear color, got {other:?}"),
        }
    }

    #[test]
    fn invalidate_headshots_removes_images_from_assets() {
        let mut imgs = Assets::<Image>::default();
        let mut studio = PortraitStudio::default();
        let mut cfg = ChibiConfig::for_agent("claude", "Alice", 0);
        cfg.look = ChibiLook::Pixar;
        let _h = studio.queue_headshot(&mut imgs, "k1".to_owned(), cfg, 0);
        assert_eq!(imgs.len(), 1);
        studio.invalidate_headshots(&mut imgs);
        assert_eq!(imgs.len(), 0, "invalidate_headshots must remove old headshot images from Assets<Image>");
        assert!(studio.headshots.is_empty());
    }

    #[test]
    fn invalidate_headshots_defers_active_target_and_blocks_stale_ready() {
        let mut app = App::new();
        let mut imgs = Assets::<Image>::default();
        let mut meshes = Assets::<Mesh>::default();
        let mut mats = Assets::<StandardMaterial>::default();
        let pal = WorldPalette::new(&mut meshes);
        let cache = ChibiMeshCache::build(&mut meshes, &mut mats, &mut imgs);

        let mut studio = PortraitStudio::default();
        let mut cfg = ChibiConfig::for_agent("claude", "Alice", 0);
        cfg.look = ChibiLook::Pixar;
        let h1 = studio.queue_headshot(&mut imgs, "k1".to_owned(), cfg, 0);

        app.insert_resource(imgs)
            .insert_resource(meshes)
            .insert_resource(mats)
            .insert_resource(pal)
            .insert_resource(cache)
            .insert_resource(studio)
            .add_systems(Update, step_portrait_studio_system);

        // Tick 1 pops k1 into studio.active.
        app.update();
        assert!(app.world().resource::<PortraitStudio>().active.is_some());

        app.world_mut()
            .resource_scope(|world, mut studio: Mut<PortraitStudio>| {
                let mut imgs = world.resource_mut::<Assets<Image>>();
                studio.invalidate_headshots(&mut imgs);
            });

        assert!(
            app.world().resource::<Assets<Image>>().get(&h1).is_some(),
            "in-flight active portrait render target must stay alive until despawn"
        );

        app.update();
        app.update();
        app.update();

        assert!(
            app.world().resource::<Assets<Image>>().get(&h1).is_none(),
            "deferred target image must be removed once active stage finishes"
        );
        assert!(
            !app.world().resource::<PortraitStudio>().is_headshot_ready("k1"),
            "stale invalidated headshot must not be marked ready"
        );
    }

    #[test]
    fn purge_returns_all_removed_handles_and_empties_assets() {
        let mut app = App::new();
        let mut imgs = Assets::<Image>::default();
        let mut studio = PortraitStudio::default();
        let mut cfg = ChibiConfig::for_agent("claude", "Alice", 0);
        cfg.look = ChibiLook::Pixar;
        let h_hs = studio.queue_headshot(&mut imgs, "k1".to_owned(), cfg, 0);
        studio.queue_duo_cards(&mut imgs);
        let h_pixar = studio.get_card(ChibiLook::Pixar).unwrap().clone();
        let h_toy = studio.get_card(ChibiLook::Toy).unwrap().clone();
        let extra = imgs.add(Image::default());
        studio.deferred_remove_images.push(extra.clone());
        assert_eq!(imgs.len(), 4);

        app.insert_resource(imgs).insert_resource(studio);
        let removed: Vec<Handle<Image>> =
            app.world_mut()
                .resource_scope(|world, mut studio: Mut<PortraitStudio>| {
                    world.resource_scope(|world, mut imgs: Mut<Assets<Image>>| {
                        let mut cmds = world.commands();
                        studio.purge(&mut cmds, &mut imgs)
                    })
                });
        app.world_mut().flush();

        let removed_ids: HashSet<_> = removed.iter().map(|h| h.id()).collect();
        assert_eq!(removed_ids.len(), 4);
        assert!(removed_ids.contains(&h_hs.id()));
        assert!(removed_ids.contains(&h_pixar.id()));
        assert!(removed_ids.contains(&h_toy.id()));
        assert!(removed_ids.contains(&extra.id()));
        assert_eq!(app.world().resource::<Assets<Image>>().len(), 0);
        let studio = app.world().resource::<PortraitStudio>();
        assert!(studio.headshots.is_empty());
        assert!(studio.cards.is_empty());
    }

    #[test]
    fn prune_headshots_drops_only_stale_sessions_and_frees_images() {
        let mut imgs = Assets::<Image>::default();
        let mut studio = PortraitStudio::default();
        let mut cfg1 = ChibiConfig::for_agent("claude", "Alice", 0);
        cfg1.look = ChibiLook::Pixar;
        let mut cfg2 = ChibiConfig::for_agent("codex", "Bob", 1);
        cfg2.look = ChibiLook::Pixar;
        let h_keep = studio.queue_headshot(&mut imgs, "Pixar|s1".to_owned(), cfg1, 0);
        let h_drop = studio.queue_headshot(&mut imgs, "Pixar|s2".to_owned(), cfg2, 1);
        assert_eq!(imgs.len(), 2);

        let live = HashSet::from(["Pixar|s1".to_owned()]);
        let removed = studio.prune_headshots(&mut imgs, &live);
        assert_eq!(removed.len(), 1);
        assert_eq!(removed[0].id(), h_drop.id());
        assert!(imgs.get(&h_keep).is_some());
        assert!(imgs.get(&h_drop).is_none());
        assert!(studio.get_headshot("Pixar|s1").is_some());
        assert!(studio.get_headshot("Pixar|s2").is_none());
    }

    #[test]
    fn prune_and_requeue_during_active_render_does_not_mark_new_blank_handle_ready() {
        let mut app = App::new();
        let mut imgs = Assets::<Image>::default();
        let mut meshes = Assets::<Mesh>::default();
        let mut mats = Assets::<StandardMaterial>::default();
        let pal = WorldPalette::new(&mut meshes);
        let cache = ChibiMeshCache::build(&mut meshes, &mut mats, &mut imgs);

        let mut studio = PortraitStudio::default();
        let mut cfg = ChibiConfig::for_agent("claude", "Alice", 0);
        cfg.look = ChibiLook::Pixar;
        let h_old = studio.queue_headshot(&mut imgs, "Pixar|s1".to_owned(), cfg.clone(), 0);

        app.insert_resource(imgs)
            .insert_resource(meshes)
            .insert_resource(mats)
            .insert_resource(pal)
            .insert_resource(cache)
            .insert_resource(studio)
            .add_systems(Update, step_portrait_studio_system);

        // Tick 1 pops Pixar|s1 (h_old) into studio.active.
        app.update();
        assert!(app.world().resource::<PortraitStudio>().active.is_some());

        // Prune s1 while active, then immediately re-queue s1 with a fresh blank h_new.
        let h_new = app.world_mut().resource_scope(|world, mut studio: Mut<PortraitStudio>| {
            let mut imgs = world.resource_mut::<Assets<Image>>();
            studio.prune_headshots(&mut imgs, &HashSet::new());
            studio.queue_headshot(&mut imgs, "Pixar|s1".to_owned(), cfg, 0)
        });
        assert_ne!(h_old.id(), h_new.id());

        // Drive 3 ticks to finish active h_old and dequeue h_new (frames_left starts at 2: 2->1->0->finish).
        for _ in 0..3 {
            app.update();
            assert!(
                !app.world().resource::<PortraitStudio>().is_headshot_ready("Pixar|s1"),
                "completing pruned active stage must not mark new handle ready"
            );
        }
        assert!(app.world().resource::<Assets<Image>>().get(&h_old).is_none());

        // Drive 3 more ticks until h_new finishes rendering cleanly.
        for _ in 0..3 {
            app.update();
        }
        assert!(app.world().resource::<PortraitStudio>().is_headshot_ready("Pixar|s1"));
    }
}
