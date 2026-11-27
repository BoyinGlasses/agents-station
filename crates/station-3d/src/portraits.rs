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

/// Seven soft pastel portrait backgrounds (`chat-avatars.js:12`).
pub const PORTRAIT_PASTEL_BG: [&str; 7] = [
    "#D8EAF6", "#F7DCE4", "#E2ECD6", "#F7E5CA", "#E7DDF4", "#D6EFEA", "#F6DFE0",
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
    Headshot(String),
    DuoCard(ChibiLook),
}

struct ActivePortraitStage {
    kind: PortraitJobKind,
    roots: Vec<Entity>,
    frames_left: u8,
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

    pub fn invalidate_headshots(&mut self) {
        self.headshots.clear();
        self.ready_headshots.clear();
        self.queued_keys.clear();
    }

    pub fn purge(&mut self, commands: &mut Commands, images: &mut Assets<Image>) {
        if let Some(active) = self.active.take() {
            for ent in active.roots {
                commands.entity(ent).try_despawn();
            }
        }
        self.pending.clear();
        self.headshots.clear();
        self.cards.clear();
        self.ready_headshots.clear();
        self.ready_cards.clear();
        self.queued_keys.clear();
        for h in self.tracked_images.drain(..) {
            images.remove(&h);
        }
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
    mut palette: Option<ResMut<WorldPalette>>,
    mut materials: Option<ResMut<Assets<StandardMaterial>>>,
) {
    if let Some(active) = studio.active.as_mut() {
        if active.frames_left > 0 {
            active.frames_left -= 1;
            return;
        }
        let done = studio.active.take().unwrap();
        match done.kind {
            PortraitJobKind::Headshot(k) => {
                studio.ready_headshots.insert(k);
            }
            PortraitJobKind::DuoCard(look) => {
                studio.ready_cards.insert(look);
            }
        }
        for ent in done.roots {
            commands.entity(ent).try_despawn();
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

    let stage_kind = match job {
        PortraitJob::Headshot {
            key,
            cfg,
            bg_hex,
            handle,
        } => {
            studio.queued_keys.remove(&key);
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
            let focus_y = top_y - (top_y * 0.64) * 0.45;
            let (r, g, b) = parse_hex_rgb(bg_hex);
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
                        fov: 24.0_f32.to_radians(),
                        aspect_ratio: 1.0,
                        near: 0.05,
                        far: 30.0,
                    }),
                    Msaa::Sample4,
                    Tonemapping::AcesFitted,
                    Exposure { ev100: DAY_EV100 },
                    Transform::from_translation(
                        PORTRAIT_STAGE_POS + Vec3::new(0.0, focus_y + 0.04, 2.25),
                    )
                    .looking_at(PORTRAIT_STAGE_POS + Vec3::new(0.0, focus_y, 0.0), Vec3::Y),
                ))
                .id();
            stage_roots.push(cam);
            PortraitJobKind::Headshot(key)
        }
        PortraitJob::DuoCard { look, handle } => {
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

            let d = ChibiDims::for_look(look);
            let mid_y = (d.head_y + d.r) * 0.52;
            let dist = if look == ChibiLook::Toy { 3.3 } else { 3.0 };
            let cam = commands
                .spawn((
                    PortraitStageEntity,
                    PortraitCamera,
                    RenderLayers::layer(PORTRAIT_RENDER_LAYER),
                    Camera {
                        hdr: true,
                        order: -10,
                        clear_color: ClearColorConfig::Custom(Color::srgba(0.08, 0.10, 0.14, 1.0)),
                        target: RenderTarget::Image(handle.into()),
                        ..default()
                    },
                    Camera3d::default(),
                    Projection::Perspective(PerspectiveProjection {
                        fov: 26.0_f32.to_radians(),
                        aspect_ratio: PORTRAIT_CARD_SIZE.0 as f32 / PORTRAIT_CARD_SIZE.1 as f32,
                        near: 0.05,
                        far: 30.0,
                    }),
                    Msaa::Sample4,
                    Tonemapping::AcesFitted,
                    Exposure { ev100: DAY_EV100 },
                    Transform::from_translation(
                        PORTRAIT_STAGE_POS + Vec3::new(0.0, mid_y + 0.18, dist),
                    )
                    .looking_at(PORTRAIT_STAGE_POS + Vec3::new(0.0, mid_y, 0.0), Vec3::Y),
                ))
                .id();
            stage_roots.push(cam);
            PortraitJobKind::DuoCard(look)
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
}
