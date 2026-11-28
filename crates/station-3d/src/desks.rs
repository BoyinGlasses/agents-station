use crate::chibi::{ChibiWorker, WorkerAnim};
use crate::layout::LayoutSpec;
use crate::lights::LightingState;
use crate::palette::{
    WorldEntity, WorldPalette, spawn_box_rot, spawn_cone_rot, spawn_cyl, spawn_cyl_rot,
    spawn_quad, spawn_sphere, spawn_torus_rot,
};
use crate::people::{LiveSessionWorker, PreviewCastWorker};
use crate::rooms::{PlantKind, spawn_typed_plant};
use bevy::asset::RenderAssetUsages;
use bevy::math::Affine2;
use bevy::prelude::*;
use bevy::render::mesh::{Indices, PrimitiveTopology};
use station_canvas2d::FontEngine;
use station_canvas2d::office_surfaces::{
    ALL_SCREEN_KINDS, ScreenKind, draw_blanket_plaid, draw_desk_screen, draw_framed_photo,
    draw_pod_name_tab, draw_team_area_rug,
};
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Exact Oracle `desks.js:98` laptop lid tilt angle in radians.
pub const LAPTOP_LID_TILT_RAD: f32 = 0.28;
/// Exact Oracle `desks.js:155` uncommitted git file thresholds for the 4 desk-mess stages.
pub const MESS_THRESHOLDS: [usize; 4] = [1, 6, 16, 41];

/// Exact Oracle `desks.js:50-51` worker coat & backpack palette.
pub const COAT_COLORS: [&str; 8] = [
    "#2F3B52", "#6B4F3A", "#46553F", "#7D2E3A", "#C2A97E", "#26292E", "#4F6D8F", "#8A8F98",
];
pub const BAG_COLORS: [&str; 7] = [
    "#2B2F36", "#3F7CC4", "#E8742A", "#5E7A3A", "#8C4FA8", "#A0A8B2", "#C8553D",
];
/// Exact Oracle `bedding.js:31` nap blanket colors.
pub const BLANKET_COLORS: [&str; 6] = [
    "#F4C95D", "#F28FA8", "#F7A05A", "#9ED9A8", "#C7A6F2", "#7FD3D9",
];

/// Inactive task chair upholstery hex matching Oracle `desks.js:28`.
pub const CHAIR_IDLE: &str = "#596170";

#[derive(Component, Debug, Clone)]
pub struct DeskSlot {
    pub index: usize,
    pub base_pos: Vec3,
    pub rot: Quat,
    pub slam_until: f32,
    pub uv_offset_y: f32,
    pub emissive_intensity: f32,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct LaptopLid {
    pub desk_index: usize,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct DeskScreen {
    pub desk_index: usize,
    pub is_laptop: bool,
}

/// Dynamic bordered project carpet under Cozy desk rows and Pro/HQ half-pods (`net/live.js:79-100`).
#[derive(Component, Debug, Clone)]
pub struct TeamAreaRug {
    pub unit_index: usize,
    pub desk_indices: Vec<usize>,
    pub material: Handle<StandardMaterial>,
}

/// Name tab clipped onto Pro/HQ pod divider top rails (`hr.js:118-175`, `0.26 × 0.065 m` at `y = 1.255`).
#[derive(Component, Debug, Clone)]
pub struct PodNameTab {
    pub desk_index: usize,
    pub material: Handle<StandardMaterial>,
    pub last_label: String,
}

impl DeskScreen {
    /// Maps `(tool, status, occupied)` -> `(ScreenKind, scroll_speed)` matching Oracle `screens.js:85-99`.
    pub fn from_tool_and_status(tool: &str, status: &str, occupied: bool) -> (ScreenKind, f32) {
        if !occupied {
            return (ScreenKind::Off, 0.0);
        }
        let tool_opt = if tool.trim().is_empty() {
            None
        } else {
            Some(tool)
        };
        let kind = screen_kind_for_session(status, tool_opt, tool_opt);
        let speed = screen_scroll_speed(kind, status, occupied);
        (kind, speed)
    }
}

/// Returns vertical UV scroll speed for a desk monitor (`screens.js:99`: only when busy working).
pub fn screen_scroll_speed(kind: ScreenKind, status: &str, occupied: bool) -> f32 {
    if !occupied || !matches!(status, "work" | "working") {
        return 0.0;
    }
    match kind {
        ScreenKind::Term => 0.090,
        ScreenKind::Web => 0.020,
        ScreenKind::Read => 0.032,
        ScreenKind::Chat => 0.038,
        ScreenKind::Code => 0.045,
        ScreenKind::Off | ScreenKind::Wait | ScreenKind::Sleep => 0.0,
    }
}

#[derive(Component, Debug, Clone, Copy)]
pub struct ChairBackPivot {
    pub desk_index: usize,
    pub angle_x: f32,
}

#[derive(Component, Debug, Clone)]
pub struct DeskKit {
    pub desk_index: usize,
    pub coat_root: Entity,
    pub bag_root: Entity,
    pub chair_mat: Handle<StandardMaterial>,
    pub coat_mat: Handle<StandardMaterial>,
    pub bag_mat: Handle<StandardMaterial>,
    pub occupied: bool,
    pub coat_hex: &'static str,
    pub bag_hex: &'static str,
    pub chair_hex: &'static str,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct DeskBedding {
    pub desk_index: usize,
    pub pillow: Entity,
    pub blanket: Entity,
    pub folded: Entity,
    pub napping: bool,
    pub folding: bool,
    pub progress: f32,
}

#[derive(Component, Debug, Clone)]
pub struct DeskMess {
    pub desk_index: usize,
    pub dirty_files: usize,
    pub level: usize,
    pub stage_roots: [Entity; 4],
}

#[derive(Component, Debug, Clone)]
pub struct DeskLampBulb {
    pub material: Handle<StandardMaterial>,
}

#[derive(Resource, Default)]
pub struct ScreenMaterials {
    pub by_kind: HashMap<ScreenKind, Handle<StandardMaterial>>,
    pub images_by_kind: HashMap<ScreenKind, Handle<Image>>,
    pub per_desk: Vec<Handle<StandardMaterial>>,
}

/// Exact Oracle `people/bedding.js:8-28` arched nap blanket drape mesh (`(cols + 1) * (rows + 1)` vertices).
pub fn build_nap_blanket_mesh(cols: usize, rows: usize) -> Mesh {
    const PROF: [[f32; 2]; 8] = [
        [0.12, 0.85],
        [0.24, 0.81],
        [0.36, 0.77],
        [0.46, 0.745],
        [0.53, 0.68],
        [0.565, 0.55],
        [0.575, 0.42],
        [0.58, 0.31],
    ];
    let su = cols.max(2);
    let sv = rows.max(2);
    let mut arc_len = [0.0_f32; 8];
    for i in 1..PROF.len() {
        let dz = PROF[i][0] - PROF[i - 1][0];
        let dy = PROF[i][1] - PROF[i - 1][1];
        arc_len[i] = arc_len[i - 1] + dz.hypot(dy);
    }
    let total = arc_len[PROF.len() - 1];
    let sample_at = |d: f32| -> (f32, f32) {
        let mut i = 1usize;
        while i < PROF.len() - 1 && arc_len[i] < d {
            i += 1;
        }
        let span = (arc_len[i] - arc_len[i - 1]).max(1e-6);
        let k = ((d - arc_len[i - 1]) / span).clamp(0.0, 1.0);
        (
            PROF[i - 1][0] + (PROF[i][0] - PROF[i - 1][0]) * k,
            PROF[i - 1][1] + (PROF[i][1] - PROF[i - 1][1]) * k,
        )
    };

    const W: f32 = 0.82;
    let vcount = (su + 1) * (sv + 1);
    let mut positions = Vec::with_capacity(vcount);
    let mut uvs = Vec::with_capacity(vcount);
    let mut indices = Vec::with_capacity(su * sv * 6);

    for j in 0..=sv {
        let v = j as f32 / sv as f32;
        let (z, y) = sample_at(v * total);
        let lap = ((0.55 - (v - 0.35).abs()) / 0.35).clamp(0.0, 1.0);
        for i in 0..=su {
            let u_frac = i as f32 / su as f32;
            let u = u_frac * 2.0 - 1.0;
            let a = u.abs();
            let fall = if a > 0.42 {
                ((a - 0.42) / 0.58).powf(1.6)
            } else {
                0.0
            } * (0.06 + 0.22 * lap);
            let fold = 0.011 * (v * 21.0 + u * 2.4).sin() * (1.0 - a * 0.4)
                + 0.008 * (u * 9.0 + v * 5.0).sin();
            positions.push([
                u * (W * 0.5) * (1.0 - 0.06 * fall),
                y - fall + fold,
                z - fall * 0.18,
            ]);
            uvs.push([u_frac, 1.0 - v]);
        }
    }
    for j in 0..sv {
        for i in 0..su {
            let a = (j * (su + 1) + i) as u32;
            let b = a + (su + 1) as u32;
            indices.extend_from_slice(&[a, b, a + 1, b, b + 1, a + 1]);
        }
    }

    let mut acc = vec![Vec3::ZERO; vcount];
    for tri in indices.chunks_exact(3) {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        let p0 = Vec3::from_array(positions[i0]);
        let p1 = Vec3::from_array(positions[i1]);
        let p2 = Vec3::from_array(positions[i2]);
        let fnrm = (p1 - p0).cross(p2 - p0);
        acc[i0] += fnrm;
        acc[i1] += fnrm;
        acc[i2] += fnrm;
    }
    let normals: Vec<[f32; 3]> = acc
        .into_iter()
        .map(|n| n.normalize_or(Vec3::Y).to_array())
        .collect();

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

/// Evaluates the exact Oracle `room-update.js:133-145` `1.75 s` 4-stage fold-to-drawer trajectory
/// `(translation, scale, rotation)` for the folded blanket parcel (`chair_root` local space).
pub fn fold_blanket_stage(progress: f32) -> (Vec3, Vec3, Quat) {
    let t = progress.clamp(0.0, 1.75);
    let smooth = |k: f32| {
        let c = k.clamp(0.0, 1.0);
        c * c * (3.0 - 2.0 * c)
    };
    if t < 0.35 {
        let k = smooth(t / 0.35);
        (Vec3::new(0.0, 0.72, 0.20), Vec3::splat(k.max(0.01)), Quat::IDENTITY)
    } else if t < 0.95 {
        let k = smooth((t - 0.35) / 0.60);
        (
            Vec3::new(
                -0.42 * k,
                0.72 + 0.14 * k + 0.25 * (k * PI).sin(),
                0.20 + 0.62 * k,
            ),
            Vec3::ONE,
            Quat::from_rotation_y(0.5 * k),
        )
    } else if t < 1.40 {
        (
            Vec3::new(-0.42, 0.86, 0.82),
            Vec3::ONE,
            Quat::from_rotation_y(0.5),
        )
    } else {
        let k = smooth((t - 1.40) / 0.35);
        (
            Vec3::new(-0.42, 0.86 - 0.30 * k, 0.82),
            Vec3::splat((1.0 - k).max(0.01)),
            Quat::from_rotation_y(0.5),
        )
    }
}

/// Returns the 0..=4 desk mess level for `dirty` uncommitted git files (`desks.js:178`).
pub fn mess_level_for_dirty(dirty: usize) -> usize {
    MESS_THRESHOLDS.iter().filter(|&&th| dirty >= th).count()
}

/// Toggles the 4 `DeskMess` stage roots strictly according to `MESS_THRESHOLDS` (`desks.js:179-183`).
pub fn sync_desk_mess(
    mess: &mut DeskMess,
    dirty: usize,
    vis_q: &mut Query<&mut Visibility>,
) {
    let lv = mess_level_for_dirty(dirty);
    mess.dirty_files = dirty;
    if mess.level == lv {
        return;
    }
    mess.level = lv;
    for (k, &root) in mess.stage_roots.iter().enumerate() {
        if let Ok(mut vis) = vis_q.get_mut(root) {
            *vis = if k < lv {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
        }
    }
}

const PILLOW_SCALE: Vec3 = Vec3::new(0.42, 0.24, 0.16);
const FOLDED_SCALE: Vec3 = Vec3::new(0.36, 0.12, 0.28);

fn session_seed(session_id: &str, desk_index: usize) -> usize {
    session_id
        .bytes()
        .fold(desk_index, |acc, b| acc.wrapping_mul(31).wrapping_add(b as usize))
}

fn worker_kit_colors(agent: &str, seed: usize) -> (&'static str, &'static str, &'static str) {
    let cfg = crate::chibi::ChibiConfig::for_agent(agent, "", seed);
    (
        COAT_COLORS[seed % COAT_COLORS.len()],
        BAG_COLORS[seed % BAG_COLORS.len()],
        cfg.shirt,
    )
}

/// Toggles worker coat/backpack visibility and tints chair upholstery, coat, and backpack
/// per worker color (`desks.js:67-72`), resetting vacant chair upholstery to `CHAIR_IDLE`.
pub fn sync_kit(
    kit: &mut DeskKit,
    occupied: bool,
    coat_hex: &'static str,
    bag_hex: &'static str,
    chair_hex: &'static str,
    materials: &mut Assets<StandardMaterial>,
    vis_q: &mut Query<&mut Visibility>,
) {
    if kit.occupied != occupied {
        kit.occupied = occupied;
        let vis = if occupied {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if let Ok(mut v) = vis_q.get_mut(kit.coat_root) {
            *v = vis;
        }
        if let Ok(mut v) = vis_q.get_mut(kit.bag_root) {
            *v = vis;
        }
    }

    let next_chair = if occupied { chair_hex } else { CHAIR_IDLE };
    if kit.chair_hex != next_chair {
        kit.chair_hex = next_chair;
        if let Some(mat) = materials.get_mut(&kit.chair_mat) {
            mat.base_color = crate::palette::srgb_hex(next_chair);
        }
    }
    if occupied {
        if kit.coat_hex != coat_hex {
            kit.coat_hex = coat_hex;
            if let Some(mat) = materials.get_mut(&kit.coat_mat) {
                mat.base_color = crate::palette::srgb_hex(coat_hex);
            }
        }
        if kit.bag_hex != bag_hex {
            kit.bag_hex = bag_hex;
            if let Some(mat) = materials.get_mut(&kit.bag_mat) {
                mat.base_color = crate::palette::srgb_hex(bag_hex);
            }
        }
    }
}

/// Maps a live session's canonical status (`"work"`/`"wait"`/`"rest"`/`"approve"`/`"error"`)
/// and active tool to the corresponding desk monitor `ScreenKind`.
pub fn screen_kind_for_session(
    status: &str,
    tool_kind: Option<&str>,
    tool_label: Option<&str>,
) -> ScreenKind {
    match status {
        "wait" | "waiting" | "approve" | "approval" | "error" | "err" => return ScreenKind::Wait,
        "rest" | "idle" | "sleep" => return ScreenKind::Sleep,
        _ => {}
    }
    let kind_l = tool_kind.unwrap_or("").to_ascii_lowercase();
    let label_l = tool_label.unwrap_or("").to_ascii_lowercase();
    match kind_l.as_str() {
        "bash" | "term" | "terminal" | "shell" | "cmd" | "exec" | "deploy" => ScreenKind::Term,
        "web" | "fetch" | "webfetch" | "websearch" | "mcp" => ScreenKind::Web,
        "read" | "grep" | "glob" | "search" | "skill" => ScreenKind::Read,
        "chat" | "plan" | "ask" | "agent" | "task" => ScreenKind::Chat,
        "err" | "error" | "fail" | "approve" | "wait" => ScreenKind::Wait,
        "edit" | "write" | "multiedit" | "code" => ScreenKind::Code,
        "idle" | "sleep" | "rest" => ScreenKind::Sleep,
        _ => {
            if label_l.contains("bash")
                || label_l.contains("cargo")
                || label_l.contains("npm")
                || label_l.contains("term")
                || label_l.contains("deploy")
            {
                ScreenKind::Term
            } else if label_l.contains("web") || label_l.contains("http") || label_l.contains("fetch")
            {
                ScreenKind::Web
            } else if label_l.contains("err")
                || label_l.contains("fail")
                || label_l.contains("approve")
                || label_l.contains("ask")
            {
                ScreenKind::Wait
            } else if label_l.contains("read")
                || label_l.contains("grep")
                || label_l.contains("search")
                || label_l.contains("inspect")
            {
                ScreenKind::Read
            } else if label_l.contains("plan") || label_l.contains("chat") {
                ScreenKind::Chat
            } else {
                ScreenKind::Code
            }
        }
    }
}

/// Deterministic seeded PRNG matching `trinkets.js:12-14` (`propSeed = 77`).
struct TrinketRng(u64);
impl TrinketRng {
    fn next_f32(&mut self) -> f32 {
        self.0 = (self.0 * 16_807) % 2_147_483_647;
        self.0 as f32 / 2_147_483_647.0
    }
    fn pick<'a, T>(&mut self, slice: &'a [T]) -> &'a T {
        let idx = ((self.next_f32() * slice.len() as f32).floor() as usize).min(slice.len() - 1);
        &slice[idx]
    }
}

#[derive(Clone, Copy)]
enum DeskTrinketKind {
    Duck,
    Cactus,
    Frame,
    Can,
    Robot,
    Donut,
    Books,
}

const ALL_DESK_TRINKETS: [DeskTrinketKind; 7] = [
    DeskTrinketKind::Duck,
    DeskTrinketKind::Cactus,
    DeskTrinketKind::Frame,
    DeskTrinketKind::Can,
    DeskTrinketKind::Robot,
    DeskTrinketKind::Donut,
    DeskTrinketKind::Books,
];

/// Exact Oracle `desks.js:31-45` armless 5-caster reclining office chair (shared with Pro meeting/CEO/Reception!).
/// Returns `(chair_root, backrest_pivot)`.
pub fn spawn_office_chair(
    commands: &mut Commands,
    palette: &mut WorldPalette,
    materials: &mut Assets<StandardMaterial>,
    pos: Vec3,
    ry: f32,
    seat_mat: Handle<StandardMaterial>,
    desk_index: Option<usize>,
) -> (Entity, Entity) {
    spawn_office_chair_sized(commands, palette, materials, pos, ry, seat_mat, desk_index, 0.56)
}

/// Exact Oracle 5-star caster office chair supporting custom backrest height (e.g. `0.78 m` executive CEO).
pub fn spawn_office_chair_sized(
    commands: &mut Commands,
    palette: &mut WorldPalette,
    materials: &mut Assets<StandardMaterial>,
    pos: Vec3,
    ry: f32,
    seat_mat: Handle<StandardMaterial>,
    desk_index: Option<usize>,
    back_height: f32,
) -> (Entity, Entity) {
    let metal = palette.mat(materials, "#2B2F36", 0.35, 0.65);
    let mut back_pivot = Entity::PLACEHOLDER;

    let chair_root = commands
        .spawn((
            WorldEntity,
            Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(ry)),
            Visibility::default(),
        ))
        .with_children(|c| {
            // 5 star legs + 5 sphere casters (`desks.js:33-37`)
            for k in 0..5 {
                let a = (k as f32 / 5.0) * TAU;
                c.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_box.clone()),
                    MeshMaterial3d(metal.clone()),
                    Transform::from_xyz(a.sin() * 0.13, 0.07, a.cos() * 0.13)
                        .with_rotation(Quat::from_rotation_y(a))
                        .with_scale(Vec3::new(0.045, 0.035, 0.27)),
                ));
                c.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_sphere.clone()),
                    MeshMaterial3d(metal.clone()),
                    Transform::from_xyz(a.sin() * 0.26, 0.035, a.cos() * 0.26)
                        .with_scale(Vec3::splat(0.07)),
                ));
            }
            // Gas cylinder + seat cushion + spine bar (armless matching Oracle `desks.js:38-43`)
            c.spawn((
                WorldEntity,
                Mesh3d(palette.unit_cyl.clone()),
                MeshMaterial3d(metal.clone()),
                Transform::from_xyz(0.0, 0.25, 0.0).with_scale(Vec3::new(0.064, 0.32, 0.064)),
            ));
            c.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(seat_mat.clone()),
                Transform::from_xyz(0.0, 0.445, 0.0).with_scale(Vec3::new(0.54, 0.09, 0.52)),
            ));
            c.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(metal.clone()),
                Transform::from_xyz(0.0, 0.56, -0.25).with_scale(Vec3::new(0.06, 0.3, 0.05)),
            ));

            // Reclining backrest pivot (`desks.js:40-41`)
            let mut bp = c.spawn((
                WorldEntity,
                Transform::from_xyz(0.0, 0.50, -0.26).with_rotation(Quat::from_rotation_x(-0.10)),
                Visibility::default(),
            ));
            if let Some(idx) = desk_index {
                bp.insert(ChairBackPivot {
                    desk_index: idx,
                    angle_x: -0.10,
                });
            }
            let back_w = if back_height > 0.70 { 0.575 } else { 0.50 };
            bp.with_children(|p| {
                p.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_box.clone()),
                    MeshMaterial3d(seat_mat),
                    Transform::from_xyz(0.0, back_height * 0.5 + 0.02, 0.0)
                        .with_scale(Vec3::new(back_w, back_height, 0.09)),
                ));
            });
            back_pivot = bp.id();
        })
        .id();

    (chair_root, back_pivot)
}

fn spawn_coat_on_back(
    commands: &mut Commands,
    palette: &mut WorldPalette,
    materials: &mut Assets<StandardMaterial>,
    back_pivot: Entity,
    coat_hex: &str,
    visible: bool,
) -> (Entity, Handle<StandardMaterial>) {
    let coat_m = palette.add_owned_material(
        materials,
        StandardMaterial {
            base_color: crate::palette::srgb_hex(coat_hex),
            perceptual_roughness: 0.86,
            ..default()
        },
    );
    let trim_m = palette.mat(materials, "#242830", 0.86, 0.0);
    let vis = if visible {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };

    let coat_root = commands
        .spawn((WorldEntity, Transform::IDENTITY, vis))
        .with_children(|g| {
            // Back drape + shoulder roll + collar (`desks.js:124-132`)
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(coat_m.clone()),
                Transform::from_xyz(0.0, 0.35, -0.066).with_scale(Vec3::new(0.50, 0.44, 0.03)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_cyl.clone()),
                MeshMaterial3d(coat_m.clone()),
                Transform::from_xyz(0.0, 0.585, -0.012)
                    .with_rotation(Quat::from_rotation_z(FRAC_PI_2))
                    .with_scale(Vec3::new(0.10, 0.50, 0.10)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_cyl.clone()),
                MeshMaterial3d(trim_m.clone()),
                Transform::from_xyz(0.0, 0.592, -0.018)
                    .with_rotation(Quat::from_rotation_z(FRAC_PI_2))
                    .with_scale(Vec3::new(0.112, 0.20, 0.112)),
            ));
            // 2 hanging sleeves + cuffs
            for sx in [-1.0_f32, 1.0] {
                g.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_cyl.clone()),
                    MeshMaterial3d(coat_m.clone()),
                    Transform::from_xyz(sx * 0.215, 0.33, -0.088)
                        .with_rotation(Quat::from_rotation_z(sx * 0.10))
                        .with_scale(Vec3::new(0.076, 0.34, 0.076)),
                ));
                g.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_cyl.clone()),
                    MeshMaterial3d(trim_m.clone()),
                    Transform::from_xyz(sx * 0.232, 0.13, -0.088)
                        .with_scale(Vec3::new(0.082, 0.04, 0.082)),
                ));
            }
        })
        .id();
    commands.entity(back_pivot).add_child(coat_root);
    (coat_root, coat_m)
}

fn spawn_backpack(
    commands: &mut Commands,
    palette: &mut WorldPalette,
    materials: &mut Assets<StandardMaterial>,
    pos: Vec3,
    rot: Quat,
    bag_hex: &str,
    visible: bool,
) -> (Entity, Handle<StandardMaterial>) {
    let bag_m = palette.add_owned_material(
        materials,
        StandardMaterial {
            base_color: crate::palette::srgb_hex(bag_hex),
            perceptual_roughness: 0.70,
            ..default()
        },
    );
    let strap_m = palette.mat(materials, "#2B2F36", 0.75, 0.0);
    let vis = if visible {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };

    let bag_root = commands
        .spawn((
            WorldEntity,
            Transform::from_translation(pos)
                .with_rotation(rot * Quat::from_euler(EulerRot::YXZ, 0.4, -0.06, 0.0)),
            vis,
        ))
        .with_children(|g| {
            // Exact Oracle `desks.js:133-139` backpack silhouette
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(bag_m.clone()),
                Transform::from_xyz(0.0, 0.19, 0.0).with_scale(Vec3::new(0.30, 0.38, 0.15)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(bag_m.clone()),
                Transform::from_xyz(0.0, 0.12, 0.085).with_scale(Vec3::new(0.22, 0.15, 0.05)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(strap_m.clone()),
                Transform::from_xyz(0.0, 0.21, 0.111).with_scale(Vec3::new(0.23, 0.012, 0.012)),
            ));
            // Vertical half-torus top carry handle (`desks.js:137`: Quat::IDENTITY in XY)
            g.spawn((
                WorldEntity,
                Mesh3d(palette.bag_handle_mesh.clone()),
                MeshMaterial3d(strap_m.clone()),
                Transform::from_xyz(0.0, 0.375, 0.0),
            ));
            for sx in [-1.0_f32, 1.0] {
                g.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_box.clone()),
                    MeshMaterial3d(strap_m.clone()),
                    Transform::from_xyz(sx * 0.08, 0.20, -0.083)
                        .with_scale(Vec3::new(0.045, 0.30, 0.02)),
                ));
            }
        })
        .id();
    (bag_root, bag_m)
}

fn spawn_nap_bedding(
    commands: &mut Commands,
    palette: &mut WorldPalette,
    materials: &mut Assets<StandardMaterial>,
    chair_root: Entity,
    back_pivot: Entity,
    blanket_mat: Handle<StandardMaterial>,
) -> (Entity, Entity, Entity) {
    let pillow_m = palette.mat(materials, "#F6F1E7", 0.95, 0.0);

    // Pillow attached to chair backrest (`bedding.js:43`)
    let pillow = commands
        .spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(pillow_m),
            Transform::from_xyz(0.0, 0.52, 0.13).with_scale(Vec3::new(0.42, 0.24, 0.16)),
            Visibility::Hidden,
        ))
        .id();
    commands.entity(back_pivot).add_child(pillow);

    // Arched 20×26 curved nap blanket mesh over lap/knees/shins (`bedding.js:8-28, 41-42`)
    let blanket = commands
        .spawn((
            WorldEntity,
            Mesh3d(palette.nap_blanket_mesh.clone()),
            MeshMaterial3d(blanket_mat.clone()),
            Transform::IDENTITY,
            Visibility::Hidden,
        ))
        .id();
    commands.entity(chair_root).add_child(blanket);

    // Folded blanket parcel (`bedding.js:44`)
    let folded = commands
        .spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(blanket_mat),
            Transform::from_xyz(0.0, 0.72, 0.20).with_scale(Vec3::new(0.36, 0.12, 0.28)),
            Visibility::Hidden,
        ))
        .id();
    commands.entity(chair_root).add_child(folded);

    (pillow, blanket, folded)
}

/// Spawns the 4 uncommitted-git mess stage roots (`desks.js:158-176`) hidden initially.
fn spawn_desk_mess_stages(
    commands: &mut Commands,
    palette: &mut WorldPalette,
    materials: &mut Assets<StandardMaterial>,
    desk_pos: Vec3,
    desk_rot: Quat,
) -> [Entity; 4] {
    let paper_m = palette.mat(materials, "#FBFBF7", 0.85, 0.0);
    let stack_m = palette.mat(materials, "#F2F0E8", 0.85, 0.0);
    let ball_m = palette.mat(materials, "#EDEAE2", 0.9, 0.0);
    let note_y = palette.mat(materials, "#FFE787", 0.85, 0.0);
    let note_p = palette.mat(materials, "#FFB3C7", 0.85, 0.0);
    let cup_m = palette.mat(materials, "#C8A27C", 0.75, 0.0);
    let lid_m = palette.mat(materials, "#3B3B3B", 0.65, 0.0);
    let can_teal = palette.mat(materials, "#2EC4B6", 0.4, 0.25);
    let can_red = palette.mat(materials, "#E63946", 0.4, 0.25);
    let nb_blue = palette.mat(materials, "#3F7CC4", 0.8, 0.0);
    let pizza_box = palette.mat(materials, "#D9A066", 0.88, 0.0);
    let pizza_stripe = palette.mat(materials, "#C8553D", 0.85, 0.0);

    let s = 1.25_f32; // Oracle 1.25x visibility scale (`desks.js:161`)

    // Stage 0 (1..=5 dirty files): loose paper sheet + 2 sticky notes on desk
    let stage0 = commands
        .spawn((
            WorldEntity,
            Transform::from_translation(desk_pos).with_rotation(desk_rot),
            Visibility::Hidden,
        ))
        .with_children(|g| {
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(paper_m.clone()),
                Transform::from_xyz(-0.45, 0.779, -0.17)
                    .with_rotation(Quat::from_rotation_y(0.35))
                    .with_scale(Vec3::new(0.21 * s, 0.004 * s, 0.29 * s)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(note_y),
                Transform::from_xyz(0.33, 0.779, -0.30)
                    .with_rotation(Quat::from_rotation_y(0.2))
                    .with_scale(Vec3::new(0.07 * s, 0.003 * s, 0.07 * s)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(note_p),
                Transform::from_xyz(0.40, 0.779, -0.20)
                    .with_rotation(Quat::from_rotation_y(-0.3))
                    .with_scale(Vec3::new(0.07 * s, 0.003 * s, 0.07 * s)),
            ));
        })
        .id();

    // Stage 1 (6..=15 dirty files): paper stack + crumpled ball + coffee cup
    let stage1 = commands
        .spawn((
            WorldEntity,
            Transform::from_translation(desk_pos).with_rotation(desk_rot),
            Visibility::Hidden,
        ))
        .with_children(|g| {
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(stack_m.clone()),
                Transform::from_xyz(-0.63, 0.784, 0.04)
                    .with_rotation(Quat::from_rotation_y(-0.15))
                    .with_scale(Vec3::new(0.21 * s, 0.014 * s, 0.29 * s)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(paper_m.clone()),
                Transform::from_xyz(-0.62, 0.793, 0.05)
                    .with_rotation(Quat::from_rotation_y(0.10))
                    .with_scale(Vec3::new(0.21 * s, 0.004 * s, 0.29 * s)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_sphere.clone()),
                MeshMaterial3d(ball_m.clone()),
                Transform::from_xyz(0.24, 0.81, -0.31).with_scale(Vec3::splat(0.07 * s)),
            ));
            // Takeaway coffee cup
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_cyl.clone()),
                MeshMaterial3d(cup_m.clone()),
                Transform::from_xyz(-0.24, 0.835, -0.29)
                    .with_scale(Vec3::new(0.068 * s, 0.11 * s, 0.068 * s)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_cyl.clone()),
                MeshMaterial3d(lid_m.clone()),
                Transform::from_xyz(-0.24, 0.896, -0.29)
                    .with_scale(Vec3::new(0.076 * s, 0.012 * s, 0.076 * s)),
            ));
        })
        .id();

    // Stage 2 (16..=40 dirty files): 3 floor paper balls + 2 soda cans + open notebook
    let stage2 = commands
        .spawn((
            WorldEntity,
            Transform::from_translation(desk_pos).with_rotation(desk_rot),
            Visibility::Hidden,
        ))
        .with_children(|g| {
            for &(bx, by, bz, r) in &[
                (0.36_f32, 0.035_f32, -0.78_f32, 0.08_f32),
                (0.52, 0.035, -0.60, 0.08),
                (-0.32, 0.035, -0.92, 0.076),
            ] {
                g.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_sphere.clone()),
                    MeshMaterial3d(ball_m.clone()),
                    Transform::from_xyz(bx, by, bz).with_scale(Vec3::splat(r * s)),
                ));
            }
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_cyl.clone()),
                MeshMaterial3d(can_teal),
                Transform::from_xyz(0.17, 0.83, 0.12)
                    .with_scale(Vec3::new(0.06 * s, 0.11 * s, 0.06 * s)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_cyl.clone()),
                MeshMaterial3d(can_red),
                Transform::from_xyz(0.08, 0.83, 0.21)
                    .with_scale(Vec3::new(0.06 * s, 0.11 * s, 0.06 * s)),
            ));
            let nb_rot = Quat::from_euler(EulerRot::YXZ, 0.15, 0.08, 0.0);
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(nb_blue),
                Transform::from_xyz(-0.66, 0.79, -0.24)
                    .with_rotation(nb_rot)
                    .with_scale(Vec3::new(0.16 * s, 0.012 * s, 0.22 * s)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(paper_m.clone()),
                Transform::from_xyz(-0.66, 0.80, -0.24)
                    .with_rotation(nb_rot)
                    .with_scale(Vec3::new(0.15 * s, 0.008 * s, 0.21 * s)),
            ));
        })
        .id();

    // Stage 3 (41+ dirty files): floor sheets + floor balls + tall desk stack + 2nd cup + pizza box
    let stage3 = commands
        .spawn((
            WorldEntity,
            Transform::from_translation(desk_pos).with_rotation(desk_rot),
            Visibility::Hidden,
        ))
        .with_children(|g| {
            for &(sx, sz, ry) in &[
                (0.20_f32, -0.98_f32, 0.7_f32),
                (-0.46, -0.76, -0.4),
                (0.58, -0.92, 1.1),
                (-0.10, -1.12, -1.2),
            ] {
                g.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_box.clone()),
                    MeshMaterial3d(paper_m.clone()),
                    Transform::from_xyz(sx, 0.003, sz)
                        .with_rotation(Quat::from_rotation_y(ry))
                        .with_scale(Vec3::new(0.21 * s, 0.004 * s, 0.29 * s)),
                ));
            }
            for &(bx, by, bz, r) in &[
                (0.05_f32, 0.035_f32, -1.08_f32, 0.08_f32),
                (-0.62, 0.04, -1.02, 0.09),
                (0.70, 0.03, -0.70, 0.07),
                (0.12, 0.81, -0.33, 0.07),
                (0.03, 0.805, -0.27, 0.06),
            ] {
                g.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_sphere.clone()),
                    MeshMaterial3d(ball_m.clone()),
                    Transform::from_xyz(bx, by, bz).with_scale(Vec3::splat(r * s)),
                ));
            }
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(stack_m),
                Transform::from_xyz(-0.65, 0.81, -0.27)
                    .with_rotation(Quat::from_rotation_y(0.3))
                    .with_scale(Vec3::new(0.21 * s, 0.05 * s, 0.29 * s)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_cyl.clone()),
                MeshMaterial3d(cup_m),
                Transform::from_xyz(0.30, 0.835, 0.20)
                    .with_scale(Vec3::new(0.068 * s, 0.11 * s, 0.068 * s)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_cyl.clone()),
                MeshMaterial3d(lid_m),
                Transform::from_xyz(0.30, 0.896, 0.20)
                    .with_scale(Vec3::new(0.076 * s, 0.012 * s, 0.076 * s)),
            ));
            // Pizza box on floor beside desk (`desks.js:173`)
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(pizza_box),
                Transform::from_xyz(0.75, 0.023, -0.45)
                    .with_rotation(Quat::from_rotation_y(0.3))
                    .with_scale(Vec3::new(0.36 * s, 0.045 * s, 0.36 * s)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(pizza_stripe),
                Transform::from_xyz(0.75, 0.052, -0.45)
                    .with_rotation(Quat::from_rotation_y(0.3))
                    .with_scale(Vec3::new(0.20 * s, 0.005 * s, 0.06 * s)),
            ));
        })
        .id();

    [stage0, stage1, stage2, stage3]
}

/// Exact Oracle `trinkets.js:16-52` spawning all 7 deterministic desk trinkets.
#[allow(clippy::too_many_arguments)]
fn spawn_desk_trinket(
    commands: &mut Commands,
    palette: &mut WorldPalette,
    materials: &mut Assets<StandardMaterial>,
    photo_mat: &Handle<StandardMaterial>,
    rng: &mut TrinketRng,
    kind: DeskTrinketKind,
    pos: Vec3,
    rot: Quat,
) {
    let at = |lx: f32, ly: f32, lz: f32| pos + rot * Vec3::new(lx, ly, lz);
    match kind {
        DeskTrinketKind::Duck => {
            let yel = palette.mat(materials, "#FFD43B", 0.45, 0.0);
            let beak = palette.mat(materials, "#F08A24", 0.45, 0.0);
            let eye = palette.mat(materials, "#141414", 0.3, 0.0);
            commands.spawn((
                WorldEntity,
                Mesh3d(palette.unit_sphere.clone()),
                MeshMaterial3d(yel.clone()),
                Transform::from_translation(at(0.0, 0.05, 0.0))
                    .with_rotation(rot)
                    .with_scale(Vec3::new(0.14, 0.112, 0.175)),
            ));
            spawn_sphere(commands, palette, yel, at(0.0, 0.13, 0.045), Vec3::splat(0.096));
            spawn_cone_rot(
                commands,
                palette,
                beak,
                at(0.0, 0.125, 0.10),
                Vec3::new(0.044, 0.05, 0.044),
                rot * Quat::from_rotation_x(FRAC_PI_2),
            );
            for s in [-1.0_f32, 1.0] {
                spawn_sphere(commands, palette, eye.clone(), at(s * 0.022, 0.145, 0.085), Vec3::splat(0.016));
            }
        }
        DeskTrinketKind::Cactus => {
            let pot = palette.mat(materials, "#C96F4A", 0.5, 0.0);
            let grn = palette.mat(materials, "#4F8A4A", 0.48, 0.0);
            let flw = palette.mat(materials, "#FF6F91", 0.45, 0.0);
            spawn_cyl(commands, palette, pot, at(0.0, 0.035, 0.0), 0.09, 0.07);
            spawn_cyl(commands, palette, grn.clone(), at(0.0, 0.13, 0.0), 0.06, 0.12);
            spawn_cyl_rot(
                commands,
                palette,
                grn,
                at(0.035, 0.13, 0.0),
                0.032,
                0.06,
                rot * Quat::from_rotation_z(-0.9),
            );
            spawn_sphere(commands, palette, flw, at(0.0, 0.20, 0.0), Vec3::splat(0.028));
        }
        DeskTrinketKind::Frame => {
            let fm = palette.mat(materials, "#2B2F36", 0.45, 0.0);
            let tilt = rot * Quat::from_rotation_x(-0.22);
            spawn_box_rot(commands, palette, fm, at(0.0, 0.065, 0.0), Vec3::new(0.15, 0.115, 0.016), tilt);
            spawn_quad(commands, palette, photo_mat.clone(), at(0.0, 0.066, 0.01), Vec2::new(0.12, 0.088), tilt);
        }
        DeskTrinketKind::Can => {
            let col = *rng.pick(&["#2EC4B6", "#E63946", "#F4A261", "#6C5CE7"]);
            let body = palette.mat(materials, col, 0.4, 0.15);
            let rim = palette.mat(materials, "#C8CDD2", 0.3, 0.7);
            spawn_cyl(commands, palette, body, at(0.0, 0.058, 0.0), 0.064, 0.115);
            spawn_cyl(commands, palette, rim, at(0.0, 0.12, 0.0), 0.06, 0.012);
        }
        DeskTrinketKind::Robot => {
            let dark = palette.mat(materials, "#2B2F36", 0.45, 0.2);
            let torso = palette.mat(materials, "#B8C2CC", 0.4, 0.4);
            let head = palette.mat(materials, "#D9E1E8", 0.4, 0.3);
            let eye = palette.emissive(materials, "#66F0FF", 1.8);
            let tip = palette.emissive(materials, "#FF5F5F", 1.4);
            spawn_cyl(commands, palette, dark.clone(), at(0.0, 0.008, 0.0), 0.105, 0.015);
            spawn_box_rot(commands, palette, torso, at(0.0, 0.055, 0.0), Vec3::new(0.07, 0.07, 0.05), rot);
            spawn_box_rot(commands, palette, head, at(0.0, 0.125, 0.0), Vec3::new(0.075, 0.06, 0.06), rot);
            for s in [-1.0_f32, 1.0] {
                spawn_sphere(commands, palette, eye.clone(), at(s * 0.018, 0.13, 0.031), Vec3::splat(0.022));
            }
            spawn_cyl(commands, palette, dark, at(0.0, 0.18, 0.0), 0.008, 0.05);
            spawn_sphere(commands, palette, tip, at(0.0, 0.205, 0.0), Vec3::splat(0.02));
        }
        DeskTrinketKind::Donut => {
            let plate = palette.mat(materials, "#FFFFFF", 0.35, 0.0);
            let dough = palette.mat(materials, "#C68B59", 0.55, 0.0);
            let icing_col = *rng.pick(&["#F28AB2", "#7B4B2A", "#FFF1C1"]);
            let icing = palette.mat(materials, icing_col, 0.4, 0.0);
            spawn_cyl(commands, palette, plate, at(0.0, 0.005, 0.0), 0.16, 0.01);
            spawn_torus_rot(
                commands,
                palette,
                dough,
                at(0.0, 0.03, 0.0),
                Vec3::new(0.11, 0.09, 0.11),
                rot,
            );
            spawn_torus_rot(
                commands,
                palette,
                icing,
                at(0.0, 0.04, 0.0),
                Vec3::new(0.105, 0.045, 0.105),
                rot,
            );
        }
        DeskTrinketKind::Books => {
            let cols = ["#C8553D", "#3E8EDE", "#2A9D8F", "#F2B33D", "#6C5CE7"];
            for k in 0..3 {
                let col = *rng.pick(&cols);
                let bm = palette.mat(materials, col, 0.45, 0.0);
                let ox = (rng.next_f32() - 0.5) * 0.02;
                let yaw = (rng.next_f32() - 0.5) * 0.3;
                spawn_box_rot(
                    commands,
                    palette,
                    bm,
                    at(ox, 0.016 + k as f32 * 0.031, 0.0),
                    Vec3::new(0.17 - k as f32 * 0.015, 0.03, 0.12),
                    rot * Quat::from_rotation_y(yaw),
                );
            }
        }
    }
}

/// Spawns all 9 (Cozy) / 12 (Pro) / 44 (HQ) desks, tilted laptop lids + screens, 5-caster
/// reclining chairs, coats/backpacks, nap bedding, 4-stage git mess, and 7 desk trinkets.
pub fn spawn_desks(
    commands: &mut Commands,
    palette: &mut WorldPalette,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    fonts: &mut FontEngine,
    spec: &LayoutSpec,
) -> ScreenMaterials {
    let mut screen_mats = ScreenMaterials::default();
    for kind in ALL_SCREEN_KINDS {
        let surf = draw_desk_screen(kind, fonts);
        let tex = palette.upload_repeating_screen_image(images, surf);
        screen_mats.images_by_kind.insert(kind, tex.clone());
        let mat = palette.add_owned_material(
            materials,
            StandardMaterial {
                base_color_texture: Some(tex),
                unlit: true,
                uv_transform: Affine2::from_scale(Vec2::new(1.0, 0.5)),
                ..default()
            },
        );
        screen_mats.by_kind.insert(kind, mat);
    }

    // Shared trinket photo + shared plaid blanket texture (`RENDER_WORLD`, 0 leaks)
    let photo_mat = palette.textured_unlit(images, materials, draw_framed_photo());
    let blanket_tex = palette.upload_surface(images, draw_blanket_plaid());
    let blanket_mats: Vec<Handle<StandardMaterial>> = BLANKET_COLORS
        .iter()
        .map(|hex| palette.tinted_textured_double_sided(materials, blanket_tex.clone(), hex, 0.98))
        .collect();

    let desk_top = palette.mat(materials, "#F4F0E8", 0.45, 0.0);
    let desk_mat = palette.mat(materials, "#2C323C", 0.8, 0.0);
    let metal = palette.mat(materials, "#2B2F36", 0.35, 0.65);
    let laptop_m = palette.mat(materials, "#C9CED6", 0.35, 0.5);
    let emblem_m = palette.mat(materials, "#F7F3EA", 0.35, 0.0);
    let monitor_m = palette.mat(materials, "#1B1F26", 0.4, 0.1);
    let ped_m = palette.mat(materials, "#D8D3CA", 0.6, 0.0);
    let mug_m = palette.mat(materials, "#FFFFFF", 0.35, 0.0);
    let divider_m = palette.mat(materials, "#5F6E80", 0.95, 0.0);
    let lamp_shade_m = palette.mat_double_sided(materials, "#2B2F36", 0.78, 0.0);

    // Pod fabric screens between facing pairs on Pro/HQ (`pro/floor.js:291-293`: 3.06 m wide)
    for &[cx, cz] in &spec.pods {
        spawn_box_rot(
            commands,
            palette,
            divider_m.clone(),
            Vec3::new(cx, 0.985, cz),
            Vec3::new(3.06, 0.42, 0.05),
            Quat::IDENTITY,
        );
    }

    // Dynamic `areaRug` team project carpets at exact y = 0.012 (`net/live.js:79-100`)
    let team_rug_tex = palette.upload_surface(images, draw_team_area_rug());
    const TEAM_PALETTE: [&str; 6] = [
        "#D97757", "#3E9B74", "#5E9BF0", "#A66BCB", "#E0AE2A", "#4E9CA8",
    ];
    if spec.layout.is_pro() {
        for (pod_i, &[cx, cz]) in spec.pods.iter().enumerate() {
            for (half_i, sz) in [-1.0_f32, 1.0].into_iter().enumerate() {
                let unit_index = pod_i * 2 + half_i;
                let base_d = pod_i * 4 + half_i * 2;
                let desk_indices: Vec<usize> = (base_d..(base_d + 2).min(spec.desks.len())).collect();
                let preview_vis = desk_indices.iter().any(|&d| d < 6);
                let col = crate::palette::srgb_hex(TEAM_PALETTE[unit_index % TEAM_PALETTE.len()]);
                let mat = palette.add_owned_material(
                    materials,
                    StandardMaterial {
                        base_color: col,
                        base_color_texture: Some(team_rug_tex.clone()),
                        alpha_mode: AlphaMode::Blend,
                        perceptual_roughness: 0.92,
                        ..default()
                    },
                );
                commands.spawn((
                    WorldEntity,
                    TeamAreaRug {
                        unit_index,
                        desk_indices,
                        material: mat.clone(),
                    },
                    Mesh3d(palette.unit_plane.clone()),
                    MeshMaterial3d(mat),
                    Transform::from_xyz(cx, 0.012, cz + sz * 0.62)
                        .with_rotation(Quat::from_rotation_x(-FRAC_PI_2))
                        .with_scale(Vec3::new(3.06, 1.48, 1.0)),
                    if preview_vis {
                        Visibility::Inherited
                    } else {
                        Visibility::Hidden
                    },
                ));
            }
        }
    } else {
        // Cozy: 3 rows of 3 desks
        let mut rows_z: Vec<f32> = Vec::new();
        for d in &spec.desks {
            if !rows_z.iter().any(|&rz| (rz - d.z).abs() < 0.25) {
                rows_z.push(d.z);
            }
        }
        for (unit_index, rz) in rows_z.into_iter().enumerate() {
            let desk_indices: Vec<usize> = spec
                .desks
                .iter()
                .enumerate()
                .filter(|(_, d)| (d.z - rz).abs() < 0.25)
                .map(|(i, _)| i)
                .collect();
            let preview_vis = desk_indices.iter().any(|&d| d < 6);
            let col = crate::palette::srgb_hex(TEAM_PALETTE[unit_index % TEAM_PALETTE.len()]);
            let mat = palette.add_owned_material(
                materials,
                StandardMaterial {
                    base_color: col,
                    base_color_texture: Some(team_rug_tex.clone()),
                    alpha_mode: AlphaMode::Blend,
                    perceptual_roughness: 0.92,
                    ..default()
                },
            );
            commands.spawn((
                WorldEntity,
                TeamAreaRug {
                    unit_index,
                    desk_indices,
                    material: mat.clone(),
                },
                Mesh3d(palette.unit_plane.clone()),
                MeshMaterial3d(mat),
                Transform::from_xyz(0.0, 0.012, rz - 0.12)
                    .with_rotation(Quat::from_rotation_x(-FRAC_PI_2))
                    .with_scale(Vec3::new(5.8, 1.65, 1.0)),
                if preview_vis {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                },
            ));
        }
    }

    // HR pod name tabs clipped onto Pro/HQ divider rails (`hr.js:118-175`: 0.26 × 0.065 m at y = 1.255)
    if spec.layout.is_pro() {
        const PREVIEW_TABS: [&str; 6] = [
            "Claude Code", "Codex", "Antigravity", "OpenCode", "Dev 5", "Dev 6",
        ];
        for (i, d) in spec.desks.iter().enumerate() {
            let rot = Quat::from_rotation_y(d.ry);
            let base = Vec3::new(d.x, 0.0, d.z) + rot * Vec3::new(0.42, 1.255, 0.375);
            let init_label = if i < PREVIEW_TABS.len() {
                PREVIEW_TABS[i].to_owned()
            } else {
                String::new()
            };
            let tab_surf = draw_pod_name_tab(
                if init_label.is_empty() { " " } else { &init_label },
                fonts,
            );
            let tab_mat = palette.textured_lit(images, materials, tab_surf, 0.80);
            let fwd = rot * Vec3::Z;
            let vis = if init_label.is_empty() {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
            for side in [-1.0_f32, 1.0] {
                let face_rot = rot * if side < 0.0 { Quat::from_rotation_y(PI) } else { Quat::IDENTITY };
                commands.spawn((
                    WorldEntity,
                    PodNameTab {
                        desk_index: i,
                        material: tab_mat.clone(),
                        last_label: init_label.clone(),
                    },
                    Mesh3d(palette.unit_plane.clone()),
                    MeshMaterial3d(tab_mat.clone()),
                    Transform::from_translation(base + fwd * (side * 0.004))
                        .with_rotation(face_rot)
                        .with_scale(Vec3::new(0.26, 0.065, 1.0)),
                    vis,
                ));
            }
        }
    }

    let preview_kinds = [
        ScreenKind::Code,
        ScreenKind::Term,
        ScreenKind::Read,
        ScreenKind::Chat,
        ScreenKind::Web,
        ScreenKind::Wait,
        ScreenKind::Code,
        ScreenKind::Sleep,
    ];
    let mut rng = TrinketRng(77);

    for (i, d) in spec.desks.iter().enumerate() {
        let desk_pos = Vec3::new(d.x, 0.0, d.z);
        let rot = Quat::from_rotation_y(d.ry);
        let at = |lx: f32, ly: f32, lz: f32| desk_pos + rot * Vec3::new(lx, ly, lz);

        // Desk top (filleted RoundedBox), legs + side runner bars, modesty panel, desk mat (`desks.js:90-96`)
        let desk_ent = commands
            .spawn((
                WorldEntity,
                Mesh3d(palette.desk_top_rounded.clone()),
                MeshMaterial3d(desk_top.clone()),
                Transform::from_translation(at(0.0, 0.75, 0.0)).with_rotation(rot),
            ))
            .id();

        for sx in [-0.68_f32, 0.68] {
            spawn_box_rot(commands, palette, metal.clone(), at(sx, 0.37, 0.3), Vec3::new(0.05, 0.72, 0.05), rot);
            spawn_box_rot(commands, palette, metal.clone(), at(sx, 0.37, -0.3), Vec3::new(0.05, 0.72, 0.05), rot);
            spawn_box_rot(commands, palette, metal.clone(), at(sx, 0.04, 0.0), Vec3::new(0.05, 0.05, 0.64), rot);
        }
        spawn_box_rot(commands, palette, metal.clone(), at(0.0, 0.56, 0.33), Vec3::new(1.36, 0.3, 0.025), rot);
        spawn_box_rot(commands, palette, desk_mat.clone(), at(0.0, 0.778, -0.08), Vec3::new(0.95, 0.008, 0.42), rot);

        // Laptop base + tilted `LaptopLid` parent with child `DeskScreen`, emblem, & sticky notes
        spawn_box_rot(commands, palette, laptop_m.clone(), at(0.0, 0.795, -0.04), Vec3::new(0.56, 0.03, 0.38), rot);

        let scr_kind = if i < 6 {
            preview_kinds[i % preview_kinds.len()]
        } else {
            ScreenKind::Off
        };
        let scr_img = screen_mats.images_by_kind[&scr_kind].clone();
        let v_offset = (i as f32 * 0.137).fract();
        let init_emissive = if scr_kind == ScreenKind::Off { 0.04 } else { 0.55 };
        let scr_mat = palette.add_owned_material(
            materials,
            StandardMaterial {
                base_color: Color::WHITE,
                base_color_texture: Some(scr_img.clone()),
                emissive: LinearRgba::rgb(init_emissive, init_emissive, init_emissive),
                emissive_texture: Some(scr_img),
                perceptual_roughness: 0.3,
                uv_transform: Affine2::from_scale_angle_translation(
                    Vec2::new(1.0, 0.5),
                    0.0,
                    Vec2::new(0.0, v_offset),
                ),
                ..default()
            },
        );
        screen_mats.per_desk.push(scr_mat.clone());
        let lid_rot = rot * Quat::from_rotation_x(LAPTOP_LID_TILT_RAD);

        // Pre-pick sticky note presence & colors from seeded RNG (`trinkets.js:62-67`)
        let note_specs = [
            (-0.14_f32, 0.28_f32, "#FFE787"),
            (0.12, 0.22, *rng.pick(&["#FFB3C7", "#B9F2C9", "#BFDDF7"])),
        ];
        let mut lid_notes: Vec<(f32, f32, Handle<StandardMaterial>, f32)> = Vec::new();
        for (ox, oy, col) in note_specs {
            if rng.next_f32() >= 0.35 {
                let tilt_z = (rng.next_f32() - 0.5) * 0.25;
                let nm = palette.mat(materials, col, 0.9, 0.0);
                lid_notes.push((ox, oy, nm, tilt_z));
            }
        }

        commands
            .spawn((
                WorldEntity,
                LaptopLid { desk_index: i },
                Transform::from_translation(at(0.0, 0.81, 0.15)).with_rotation(lid_rot),
                Visibility::default(),
            ))
            .with_children(|lid| {
                // Tilted aluminum lid shell (z spans [-0.0125, +0.0125])
                lid.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_box.clone()),
                    MeshMaterial3d(laptop_m.clone()),
                    Transform::from_xyz(0.0, 0.19, 0.0).with_scale(Vec3::new(0.56, 0.38, 0.025)),
                ));
                // Screen quad sitting strictly in front of lid front face (`z = -0.014 < -0.0125`)
                // and rotated by PI around Y so its +Z normal points along lid `-Z` (dot == 1.0).
                lid.spawn((
                    WorldEntity,
                    DeskScreen {
                        desk_index: i,
                        is_laptop: true,
                    },
                    Mesh3d(palette.unit_plane.clone()),
                    MeshMaterial3d(scr_mat.clone()),
                    Transform::from_xyz(0.0, 0.19, -0.014)
                        .with_rotation(Quat::from_rotation_y(PI))
                        .with_scale(Vec3::new(0.50, 0.32, 1.0)),
                ));
                // Back-of-lid emblem dot (`desks.js:102`)
                lid.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_cyl.clone()),
                    MeshMaterial3d(emblem_m.clone()),
                    Transform::from_xyz(0.0, 0.20, 0.014)
                        .with_rotation(Quat::from_rotation_x(FRAC_PI_2))
                        .with_scale(Vec3::new(0.075, 0.004, 0.075)),
                ));
                // Back-of-lid pastel sticky notes (`trinkets.js:61-67`)
                for (ox, oy, nm, tilt_z) in lid_notes {
                    lid.spawn((
                        WorldEntity,
                        Mesh3d(palette.unit_plane.clone()),
                        MeshMaterial3d(nm),
                        Transform::from_xyz(ox, oy, 0.0155)
                            .with_rotation(Quat::from_rotation_z(tilt_z))
                            .with_scale(Vec3::new(0.075, 0.075, 1.0)),
                    ));
                }
            });

        // Ceramic mug (`desks.js:104`)
        spawn_cyl(commands, palette, mug_m.clone(), at(0.52, 0.83, 0.16), 0.105, 0.11);

        // Pro/HQ: secondary monitor & drawer pedestal with 3 handles (`desks.js:105-111`)
        if spec.layout.is_pro() {
            let mon_rot = rot * Quat::from_rotation_y(0.45);
            let mon_at = |lx: f32, ly: f32, lz: f32| at(-0.5, 0.775, 0.2) + mon_rot * Vec3::new(lx, ly, lz);
            spawn_box_rot(commands, palette, metal.clone(), mon_at(0.0, 0.01, 0.0), Vec3::new(0.2, 0.02, 0.14), mon_rot);
            spawn_box_rot(commands, palette, metal.clone(), mon_at(0.0, 0.13, 0.02), Vec3::new(0.04, 0.24, 0.03), mon_rot);
            commands.spawn((
                WorldEntity,
                Mesh3d(palette.monitor_rounded.clone()),
                MeshMaterial3d(monitor_m.clone()),
                Transform::from_translation(mon_at(0.0, 0.33, 0.0)).with_rotation(mon_rot),
            ));
            let mon_scr = spawn_quad(
                commands,
                palette,
                scr_mat,
                mon_at(0.0, 0.33, -0.017),
                Vec2::new(0.46, 0.27),
                mon_rot * Quat::from_rotation_y(PI),
            );
            commands.entity(mon_scr).insert(DeskScreen {
                desk_index: i,
                is_laptop: false,
            });
            spawn_box_rot(commands, palette, ped_m.clone(), at(0.45, 0.29, 0.04), Vec3::new(0.4, 0.58, 0.55), rot);
            for hy in [0.18_f32, 0.36, 0.52] {
                spawn_box_rot(commands, palette, metal.clone(), at(0.45, hy, -0.24), Vec3::new(0.1, 0.015, 0.02), rot);
            }
        } else if i % 3 == 0 {
            let p = at(-0.58, 0.775, -0.18);
            spawn_typed_plant(
                commands,
                palette,
                materials,
                p.x,
                p.y,
                p.z,
                0.32,
                if i % 2 == 1 { PlantKind::Snake } else { PlantKind::Bush },
            );
        }

        // Desk lamp on every 3rd desk (`desks.js:113-119`: open double-sided matte cone shade)
        if i % 3 == 2 {
            spawn_cyl(commands, palette, metal.clone(), at(0.6, 0.79, -0.2), 0.17, 0.03);
            spawn_cyl(commands, palette, metal.clone(), at(0.6, 0.96, -0.2), 0.03, 0.34);
            commands.spawn((
                WorldEntity,
                Mesh3d(palette.lamp_shade_mesh.clone()),
                MeshMaterial3d(lamp_shade_m.clone()),
                Transform::from_translation(at(0.6, 1.15, -0.2))
                    .with_scale(Vec3::new(0.305, 0.368, 0.305)),
            ));
            let bulb_mat = palette.owned_emissive(materials, "#EDE6D6", 0.35);
            let bulb_ent = spawn_sphere(commands, palette, bulb_mat.clone(), at(0.6, 1.09, -0.2), Vec3::splat(0.09));
            commands.entity(bulb_ent).insert(DeskLampBulb { material: bulb_mat });
        }

        // Deterministic desk trinkets (`trinkets.js:56-59`)
        let t_kind = *rng.pick(&ALL_DESK_TRINKETS);
        let t_ry = rng.next_f32() * 0.8 - 0.4;
        spawn_desk_trinket(
            commands,
            palette,
            materials,
            &photo_mat,
            &mut rng,
            t_kind,
            at(0.5, 0.775, -0.22),
            rot * Quat::from_rotation_y(t_ry),
        );
        if !spec.layout.is_pro() && rng.next_f32() < 0.6 {
            let t2 = *rng.pick(&ALL_DESK_TRINKETS);
            let t2_ry = rng.next_f32() * 0.8 - 0.4;
            spawn_desk_trinket(
                commands,
                palette,
                materials,
                &photo_mat,
                &mut rng,
                t2,
                at(-0.33, 0.775, 0.26),
                rot * Quat::from_rotation_y(t2_ry),
            );
        }

        // 5-caster reclining office chair + draped coat + backpack + nap bedding + 4-stage mess
        let chair_m = palette.add_owned_material(
            materials,
            StandardMaterial {
                base_color: crate::palette::srgb_hex(CHAIR_IDLE),
                perceptual_roughness: 0.88,
                metallic: 0.0,
                ..default()
            },
        );
        let (chair_root, back_pivot) = spawn_office_chair(
            commands,
            palette,
            materials,
            at(0.0, 0.0, -0.66),
            d.ry,
            chair_m.clone(),
            Some(i),
        );
        let preview_occupied = i < 6;
        let init_coat_hex = COAT_COLORS[i % COAT_COLORS.len()];
        let init_bag_hex = BAG_COLORS[i % BAG_COLORS.len()];
        let (coat_root, coat_mat) = spawn_coat_on_back(
            commands,
            palette,
            materials,
            back_pivot,
            init_coat_hex,
            preview_occupied,
        );
        let (bag_root, bag_mat) = spawn_backpack(
            commands,
            palette,
            materials,
            at(-0.52, 0.0, -0.56),
            rot,
            init_bag_hex,
            preview_occupied,
        );
        let (pillow, blanket, folded) = spawn_nap_bedding(
            commands,
            palette,
            materials,
            chair_root,
            back_pivot,
            blanket_mats[i % blanket_mats.len()].clone(),
        );
        let stage_roots = spawn_desk_mess_stages(commands, palette, materials, desk_pos, rot);

        commands.entity(desk_ent).insert((
            DeskSlot {
                index: i,
                base_pos: at(0.0, 0.75, 0.0),
                rot,
                slam_until: 0.0,
                uv_offset_y: v_offset,
                emissive_intensity: init_emissive,
            },
            DeskKit {
                desk_index: i,
                coat_root,
                bag_root,
                chair_mat: chair_m,
                coat_mat,
                bag_mat,
                occupied: preview_occupied,
                coat_hex: init_coat_hex,
                bag_hex: init_bag_hex,
                chair_hex: CHAIR_IDLE,
            },
            DeskBedding {
                desk_index: i,
                pillow,
                blanket,
                folded,
                napping: false,
                folding: false,
                progress: 0.0,
            },
            DeskMess {
                desk_index: i,
                dirty_files: 0,
                level: 0,
                stage_roots,
            },
        ));
    }

    screen_mats
}

fn screen_kind_for_material(
    mat: &StandardMaterial,
    images_by_kind: &HashMap<ScreenKind, Handle<Image>>,
) -> ScreenKind {
    let Some(tex) = mat.base_color_texture.as_ref() else {
        return ScreenKind::Off;
    };
    images_by_kind
        .iter()
        .find(|(_, handle)| *handle == tex)
        .map(|(&kind, _)| kind)
        .unwrap_or(ScreenKind::Off)
}

#[derive(bevy::ecs::system::SystemParam)]
pub struct TeamOverlayParams<'w, 's> {
    pub fonts: Option<ResMut<'w, crate::SharedFontEngine>>,
    pub images: Option<ResMut<'w, Assets<Image>>>,
    pub rugs_q: Query<'w, 's, (Entity, &'static TeamAreaRug)>,
    pub tabs_q: Query<'w, 's, (Entity, &'static mut PodNameTab)>,
}

/// Live `Update` system driving per-desk busy-only UV scroll & emissive curves (`screens.js:94-99`,
/// `room-update.js:68-76`), damped slam shake, worker-colored chair/coat/bag sync, and the
/// curved nap blanket unfold / `1.75 s` 4-stage fold-to-drawer trajectory (`room-update.js:121-145`).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn animate_desks_system(
    time: Res<Time>,
    lighting: Option<Res<LightingState>>,
    screen_mats: Option<Res<ScreenMaterials>>,
    mut materials: Option<ResMut<Assets<StandardMaterial>>>,
    live_workers: Query<(&LiveSessionWorker, &ChibiWorker)>,
    preview_workers: Query<Entity, With<PreviewCastWorker>>,
    mut desks_q: Query<(
        &mut DeskSlot,
        &mut DeskKit,
        &mut DeskBedding,
        &mut DeskMess,
        &mut Transform,
    )>,
    mut backs_q: Query<(&mut ChairBackPivot, &mut Transform), (Without<DeskSlot>, Without<DeskLampBulb>)>,
    mut bed_tf_q: Query<
        &mut Transform,
        (Without<DeskSlot>, Without<ChairBackPivot>, Without<DeskLampBulb>),
    >,
    mut vis_q: Query<&mut Visibility>,
    lamp_bulbs_q: Query<&DeskLampBulb>,
    mut team_overlays: TeamOverlayParams,
    mut live_by_desk: Local<HashMap<usize, (WorkerAnim, bool, String, String, usize, usize)>>,
    mut nap_by_desk: Local<HashMap<usize, bool>>,
) {
    let dt = time.delta_secs();
    let t = time.elapsed_secs();
    let night = lighting.as_ref().is_some_and(|l| l.is_night());

    // 1. Sync desk lamp bulb glow with day/night state
    if let Some(light) = &lighting
        && light.is_changed()
        && let Some(mats) = materials.as_deref_mut()
    {
        let (col, strength) = if night {
            (Color::srgb_u8(255, 224, 158), 2.4_f32)
        } else {
            (Color::srgb_u8(237, 230, 214), 0.35_f32)
        };
        let lin = col.to_linear();
        for bulb in &lamp_bulbs_q {
            if let Some(mat) = mats.get_mut(&bulb.material) {
                mat.base_color = col;
                mat.emissive = LinearRgba::new(
                    lin.red * strength,
                    lin.green * strength,
                    lin.blue * strength,
                    1.0,
                );
            }
        }
    }

    // 2. Collect live desk occupancy, sitting state, agent/seed, and git-dirty count (reusing Local maps)
    let has_preview = !preview_workers.is_empty();
    live_by_desk.clear();
    for (lw, cw) in &live_workers {
        let seed = session_seed(&lw.session_id, lw.desk_index);
        live_by_desk.insert(
            lw.desk_index,
            (cw.anim, cw.sitting, lw.agent.clone(), lw.name.clone(), seed, lw.git_dirty),
        );
    }

    nap_by_desk.clear();
    for (mut slot, mut kit, mut bed, mut mess, mut desk_tf) in &mut desks_q {
        let idx = slot.index;
        let kind = if let (Some(scr), Some(mats)) = (&screen_mats, materials.as_deref()) {
            scr.per_desk
                .get(idx)
                .and_then(|h| mats.get(h))
                .map(|m| screen_kind_for_material(m, &scr.images_by_kind))
                .unwrap_or(ScreenKind::Off)
        } else {
            ScreenKind::Off
        };

        let (occupied, busy, sleeping, napping, dirty, coat_hex, bag_hex, chair_hex) =
            if let Some((anim, sitting, agent, _name, seed, dirty)) = live_by_desk.get(&idx) {
                let (coat, bag, chair) = worker_kit_colors(agent, *seed);
                let sleep = *anim == WorkerAnim::Sleep;
                let nap = sleep && *sitting;
                let is_busy = *sitting
                    && *anim == WorkerAnim::Work
                    && !matches!(kind, ScreenKind::Off | ScreenKind::Wait | ScreenKind::Sleep);
                (true, is_busy, sleep, nap, *dirty, coat, bag, chair)
            } else if has_preview && idx < 6 {
                let coat = COAT_COLORS[idx % COAT_COLORS.len()];
                let bag = BAG_COLORS[idx % BAG_COLORS.len()];
                let sleep = kind == ScreenKind::Sleep;
                let is_busy = !matches!(kind, ScreenKind::Off | ScreenKind::Wait | ScreenKind::Sleep);
                (true, is_busy, sleep, false, 0, coat, bag, CHAIR_IDLE)
            } else {
                (false, false, false, false, 0, COAT_COLORS[0], BAG_COLORS[0], CHAIR_IDLE)
            };

        if let Some(mats) = materials.as_deref_mut() {
            sync_kit(
                &mut kit,
                occupied,
                coat_hex,
                bag_hex,
                chair_hex,
                mats,
                &mut vis_q,
            );

            // Per-desk busy-only UV scroll & state/night emissive curve (`screens.js:94-99`, `room-update.js:70-75`)
            if let Some(handle) = screen_mats.as_ref().and_then(|s| s.per_desk.get(idx))
                && let Some(mat) = mats.get_mut(handle)
            {
                let speed = screen_scroll_speed(kind, if busy { "work" } else { "idle" }, occupied);
                if speed > 0.0 {
                    slot.uv_offset_y = (slot.uv_offset_y + dt * speed).fract();
                    mat.uv_transform = Affine2::from_scale_angle_translation(
                        Vec2::new(1.0, 0.5),
                        0.0,
                        Vec2::new(0.0, slot.uv_offset_y),
                    );
                }
                let mut target_em = if !occupied || kind == ScreenKind::Off {
                    0.04
                } else if sleeping {
                    0.30
                } else if busy {
                    0.85 + (t * 30.0 + idx as f32).sin() * 0.06
                } else {
                    0.55
                };
                if night {
                    target_em *= 1.5;
                }
                slot.emissive_intensity +=
                    (target_em - slot.emissive_intensity) * (dt * 8.0).min(1.0);
                mat.emissive = LinearRgba::rgb(
                    slot.emissive_intensity,
                    slot.emissive_intensity,
                    slot.emissive_intensity,
                );
            }
        }

        // Damped desk slam shake (`room-update.js:68-69`)
        if slot.slam_until > t {
            desk_tf.translation = slot.base_pos
                + Vec3::new(
                    (t * 61.0).sin() * 0.008,
                    (t * 44.0).sin().max(0.0) * 0.018,
                    0.0,
                );
        } else if desk_tf.translation != slot.base_pos {
            desk_tf.translation = slot.base_pos;
        }

        sync_desk_mess(&mut mess, dirty, &mut vis_q);
        nap_by_desk.insert(idx, napping);

        // Animate nap pillow + arched blanket unfold / 1.75 s 4-stage fold (`room-update.js:121-145`)
        if napping != bed.napping {
            bed.napping = napping;
            if napping {
                bed.folding = false;
                bed.progress = 0.0;
                if let Ok(mut v) = vis_q.get_mut(bed.pillow) {
                    *v = Visibility::Inherited;
                }
                if let Ok(mut v) = vis_q.get_mut(bed.blanket) {
                    *v = Visibility::Inherited;
                }
                if let Ok(mut v) = vis_q.get_mut(bed.folded) {
                    *v = Visibility::Hidden;
                }
            } else {
                bed.folding = true;
                bed.progress = 0.0;
            }
        }
        bed.progress += dt;
        if bed.napping {
            let k = (bed.progress / 0.7).clamp(0.0, 1.0);
            let e = 1.0 - (1.0 - k).powi(3);
            if let Ok(mut tf) = bed_tf_q.get_mut(bed.blanket) {
                tf.scale = Vec3::new(0.3 + 0.7 * e, 1.0, 0.2 + 0.8 * e);
            }
            if let Ok(mut tf) = bed_tf_q.get_mut(bed.pillow) {
                tf.scale = PILLOW_SCALE * e.max(0.01);
            }
        } else if bed.folding {
            if let Ok(mut tf) = bed_tf_q.get_mut(bed.pillow) {
                tf.scale = PILLOW_SCALE * (1.0 - bed.progress / 0.4).max(0.01);
            }
            if bed.progress < 0.35 {
                let c = (bed.progress / 0.35).clamp(0.0, 1.0);
                let s = c * c * (3.0 - 2.0 * c);
                if let Ok(mut tf) = bed_tf_q.get_mut(bed.blanket) {
                    tf.scale = Vec3::new(1.0 - 0.6 * s, 1.0, 1.0 - 0.7 * s);
                }
                if let Ok(mut v) = vis_q.get_mut(bed.folded) {
                    *v = Visibility::Inherited;
                }
                let (pos, fold_s, rot) = fold_blanket_stage(bed.progress);
                if let Ok(mut tf) = bed_tf_q.get_mut(bed.folded) {
                    tf.translation = pos;
                    tf.scale = FOLDED_SCALE * fold_s;
                    tf.rotation = rot;
                }
            } else if bed.progress < 1.75 {
                if let Ok(mut v) = vis_q.get_mut(bed.blanket) {
                    *v = Visibility::Hidden;
                }
                if let Ok(mut v) = vis_q.get_mut(bed.pillow) {
                    *v = Visibility::Hidden;
                }
                if let Ok(mut v) = vis_q.get_mut(bed.folded) {
                    *v = Visibility::Inherited;
                }
                let (pos, fold_s, rot) = fold_blanket_stage(bed.progress);
                if let Ok(mut tf) = bed_tf_q.get_mut(bed.folded) {
                    tf.translation = pos;
                    tf.scale = FOLDED_SCALE * fold_s;
                    tf.rotation = rot;
                }
            } else {
                bed.folding = false;
                for ent in [bed.pillow, bed.blanket, bed.folded] {
                    if let Ok(mut v) = vis_q.get_mut(ent) {
                        *v = Visibility::Hidden;
                    }
                }
                if let Ok(mut tf) = bed_tf_q.get_mut(bed.blanket) {
                    tf.scale = Vec3::ONE;
                }
                if let Ok(mut tf) = bed_tf_q.get_mut(bed.pillow) {
                    tf.scale = PILLOW_SCALE;
                }
                if let Ok(mut tf) = bed_tf_q.get_mut(bed.folded) {
                    tf.translation = Vec3::new(0.0, 0.72, 0.20);
                    tf.scale = FOLDED_SCALE;
                    tf.rotation = Quat::IDENTITY;
                }
            }
        }
    }

    // 3. Smoothly recline chair backrest for napping workers (`room-update.js:124`)
    for (mut back, mut tf) in &mut backs_q {
        let napping = nap_by_desk.get(&back.desk_index).copied().unwrap_or(false);
        let goal = if napping { -0.62 } else { -0.10 };
        let rate = if napping { 1.5 } else { 4.0 };
        back.angle_x += (goal - back.angle_x) * (dt * rate).min(1.0);
        tf.rotation = Quat::from_rotation_x(back.angle_x);
    }

    // 4. Dynamic `TeamAreaRug` project carpets & HR `PodNameTab` divider clips (`net/live.js`, `hr.js`)
    for (ent, rug) in &team_overlays.rugs_q {
        let active = rug
            .desk_indices
            .iter()
            .any(|d| live_by_desk.contains_key(d) || (has_preview && *d < 6));
        if let Ok(mut v) = vis_q.get_mut(ent) {
            let want = if active { Visibility::Inherited } else { Visibility::Hidden };
            if *v != want {
                *v = want;
            }
        }
    }
    for (ent, mut tab) in &mut team_overlays.tabs_q {
        let label = if let Some((_, _, _, name, _, _)) = live_by_desk.get(&tab.desk_index) {
            name.as_str()
        } else if has_preview && tab.desk_index < 6 {
            const PREVIEW_TABS: [&str; 6] = [
                "Claude Code", "Codex", "Antigravity", "OpenCode", "Dev 5", "Dev 6",
            ];
            PREVIEW_TABS[tab.desk_index]
        } else {
            ""
        };
        if let Ok(mut v) = vis_q.get_mut(ent) {
            let want = if label.is_empty() {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
            if *v != want {
                *v = want;
            }
        }
        if !label.is_empty()
            && tab.last_label != label
            && let (Some(sf), Some(mats), Some(imgs)) = (
                team_overlays.fonts.as_deref_mut(),
                materials.as_deref_mut(),
                team_overlays.images.as_deref_mut(),
            )
        {
            let surf = draw_pod_name_tab(label, sf.get_or_init());
            if WorldPalette::update_material_surface(&tab.material, mats, imgs, surf) {
                tab.last_label = label.to_owned();
            }
        }
    }
}

pub fn count_desks_in_world(world: &mut World) -> usize {
    world.query_filtered::<&DeskSlot, With<WorldEntity>>().iter(world).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::OfficeLayout;
    use std::path::PathBuf;

    #[test]
    fn desk_laptop_screen_normal_aligns_with_tilted_lid_without_penetration() {
        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let mut fonts = FontEngine::from_assets_dir(&assets_dir);
        let mut app = App::new();
        app.add_plugins(bevy::transform::TransformPlugin);
        app.insert_resource(Assets::<Mesh>::default());
        app.insert_resource(Assets::<StandardMaterial>::default());
        app.insert_resource(Assets::<Image>::default());

        let spec = LayoutSpec::for_layout(OfficeLayout::Pro);
        app.world_mut().resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            world.resource_scope(|world, mut mats: Mut<Assets<StandardMaterial>>| {
                world.resource_scope(|world, mut imgs: Mut<Assets<Image>>| {
                    let mut pal = WorldPalette::new(&mut meshes);
                    let mut cmds = world.commands();
                    let _ = spawn_desks(&mut cmds, &mut pal, &mut mats, &mut imgs, &mut fonts, &spec);
                    cmds.insert_resource(pal);
                });
            });
        });
        app.world_mut().flush();
        app.update();

        let lids: Vec<(Entity, usize, GlobalTransform)> = app
            .world_mut()
            .query::<(Entity, &LaptopLid, &GlobalTransform)>()
            .iter(app.world())
            .map(|(e, l, g)| (e, l.desk_index, *g))
            .collect();
        assert_eq!(lids.len(), spec.desks.len(), "every desk must spawn a LaptopLid parent entity");

        let laptop_screens: Vec<(usize, &Transform, GlobalTransform, Option<Entity>)> = app
            .world_mut()
            .query::<(&DeskScreen, &Transform, &GlobalTransform, Option<&ChildOf>)>()
            .iter(app.world())
            .filter(|(ds, _, _, _)| ds.is_laptop)
            .map(|(ds, tf, gtf, parent)| (ds.desk_index, tf, *gtf, parent.map(|p| p.parent())))
            .collect();
        assert_eq!(laptop_screens.len(), spec.desks.len());

        for (desk_idx, local_tf, scr_gtf, parent_opt) in laptop_screens {
            let (lid_ent, _, lid_gtf) = lids
                .iter()
                .find(|(_, idx, _)| *idx == desk_idx)
                .expect("matching LaptopLid for desk");
            assert_eq!(
                parent_opt,
                Some(*lid_ent),
                "laptop DeskScreen must be a child of its tilted LaptopLid"
            );
            let scr_normal = scr_gtf.rotation() * Vec3::Z;
            let lid_front_normal = lid_gtf.rotation() * Vec3::NEG_Z;
            let dot = scr_normal.dot(lid_front_normal);
            assert!(
                dot > 0.99,
                "desk {desk_idx} laptop screen normal must align with tilted lid (dot={dot:.4})"
            );
            assert!(
                local_tf.translation.z <= -0.013,
                "desk {desk_idx} laptop screen must sit in front of 0.025m lid front face (-0.0125), got z={}",
                local_tf.translation.z
            );
        }
    }

    #[test]
    fn git_dirty_desk_mess_activates_strictly_at_thresholds() {
        assert_eq!(mess_level_for_dirty(0), 0);
        assert_eq!(mess_level_for_dirty(1), 1);
        assert_eq!(mess_level_for_dirty(5), 1);
        assert_eq!(mess_level_for_dirty(6), 2);
        assert_eq!(mess_level_for_dirty(15), 2);
        assert_eq!(mess_level_for_dirty(16), 3);
        assert_eq!(mess_level_for_dirty(40), 3);
        assert_eq!(mess_level_for_dirty(41), 4);
        assert_eq!(mess_level_for_dirty(120), 4);

        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let mut fonts = FontEngine::from_assets_dir(&assets_dir);
        let mut world = World::new();
        world.insert_resource(Assets::<Mesh>::default());
        world.insert_resource(Assets::<StandardMaterial>::default());
        world.insert_resource(Assets::<Image>::default());

        let spec = LayoutSpec::for_layout(OfficeLayout::Cozy);
        world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            world.resource_scope(|world, mut mats: Mut<Assets<StandardMaterial>>| {
                world.resource_scope(|world, mut imgs: Mut<Assets<Image>>| {
                    let mut pal = WorldPalette::new(&mut meshes);
                    let mut cmds = world.commands();
                    let _ = spawn_desks(&mut cmds, &mut pal, &mut mats, &mut imgs, &mut fonts, &spec);
                    cmds.insert_resource(pal);
                });
            });
        });
        world.flush();

        let mess_ents: Vec<Entity> = world
            .query_filtered::<Entity, With<DeskMess>>()
            .iter(&world)
            .collect();
        assert_eq!(mess_ents.len(), spec.desks.len(), "every desk must have a 4-stage DeskMess component");

        let first = mess_ents[0];
        for (dirty, expected_visible) in [(0, 0), (1, 1), (6, 2), (16, 3), (41, 4), (0, 0)] {
            let mut mess = world.get::<DeskMess>(first).unwrap().clone();
            let mut st = bevy::ecs::system::SystemState::<Query<&mut Visibility>>::new(&mut world);
            {
                let mut q = st.get_mut(&mut world);
                sync_desk_mess(&mut mess, dirty, &mut q);
            }
            *world.get_mut::<DeskMess>(first).unwrap() = mess.clone();
            let vis_count = mess
                .stage_roots
                .iter()
                .filter(|&&e| *world.get::<Visibility>(e).unwrap() != Visibility::Hidden)
                .count();
            assert_eq!(
                vis_count, expected_visible,
                "dirty={dirty} must show exactly {expected_visible} mess stages"
            );
        }
    }

    #[test]
    fn desk_screen_maps_tool_to_exact_kind_and_scrolls_only_when_busy() {
        let (k_off, sp_off) = DeskScreen::from_tool_and_status("", "rest", false);
        assert_eq!(k_off, ScreenKind::Off);
        assert_eq!(sp_off, 0.0);

        let (k_term, sp_term) = DeskScreen::from_tool_and_status("Bash", "work", true);
        assert_eq!(k_term, ScreenKind::Term);
        assert!((sp_term - 0.090).abs() < 1e-6);

        let (k_web, sp_web) = DeskScreen::from_tool_and_status("WebSearch", "work", true);
        assert_eq!(k_web, ScreenKind::Web);
        assert!((sp_web - 0.020).abs() < 1e-6);

        let (k_wait, sp_wait) = DeskScreen::from_tool_and_status("AskUserQuestion", "wait", true);
        assert_eq!(k_wait, ScreenKind::Wait);
        assert_eq!(sp_wait, 0.0);

        let (k_sleep, sp_sleep) = DeskScreen::from_tool_and_status("Edit", "rest", true);
        assert_eq!(k_sleep, ScreenKind::Sleep);
        assert_eq!(sp_sleep, 0.0);

        let m = build_nap_blanket_mesh(20, 26);
        assert_eq!(m.count_vertices(), 21 * 27);

        let (p0, s0, _) = fold_blanket_stage(0.15);
        let (p1, s1, r1) = fold_blanket_stage(0.65);
        let (p2, _, _) = fold_blanket_stage(1.15);
        let (p3, s3, _) = fold_blanket_stage(1.60);
        assert!(p0.is_finite() && s0.x > 0.0 && p1.y > p0.y && r1 != Quat::IDENTITY);
        assert!((p2.x + 0.42).abs() < 1e-4 && (p2.z - 0.82).abs() < 1e-4);
        assert!(p3.y < p2.y && s3.x < s1.x);

        // Live ECS check: busy desk scrolls V, waiting/vacant desk does not, and chairs tint & reset.
        let mut app = crate::tests::minimal_3d_test_app(OfficeLayout::Pro);
        let specs = [
            crate::people::LiveWorkerSpec {
                session_id: "busy-worker".to_owned(),
                agent: "claude".to_owned(),
                name: "busy".to_owned(),
                status: "work".to_owned(),
                desk_hint: 0,
                tool_kind: Some("bash".to_owned()),
                tool_label: Some("cargo test".to_owned()),
                git_dirty: 0,
                subagents: Vec::new(),
            },
            crate::people::LiveWorkerSpec {
                session_id: "wait-worker".to_owned(),
                agent: "codex".to_owned(),
                name: "wait".to_owned(),
                status: "wait".to_owned(),
                desk_hint: 1,
                tool_kind: Some("ask".to_owned()),
                tool_label: None,
                git_dirty: 0,
                subagents: Vec::new(),
            },
        ];
        // Complete initial boot snapshot first so newly added live sessions arrive from the lift.
        crate::people::sync_live_workers_in_world(
            app.world_mut(),
            &[],
            crate::chibi::ChibiLook::Pixar,
        );
        crate::people::sync_live_workers_in_world(app.world_mut(), &specs, crate::chibi::ChibiLook::Pixar);

        for _ in 0..3 {
            app.world_mut()
                .resource_mut::<Time<()>>()
                .advance_by(std::time::Duration::from_millis(100));
            app.update();
        }
        let uv_while_walking = app
            .world_mut()
            .query::<&DeskSlot>()
            .iter(app.world())
            .find(|s| s.index == 0)
            .unwrap()
            .uv_offset_y;
        assert!(
            uv_while_walking.abs() < 1e-6,
            "desk 0 must not scroll before arriving & sitting at desk (got {uv_while_walking})"
        );

        for _ in 0..80 {
            app.world_mut()
                .resource_mut::<Time<()>>()
                .advance_by(std::time::Duration::from_millis(100));
            app.update();
        }

        let mut uv_0 = 0.0_f32;
        let mut uv_1 = 0.0_f32;
        for (slot, kit) in app.world_mut().query::<(&DeskSlot, &DeskKit)>().iter(app.world()) {
            match slot.index {
                0 => {
                    uv_0 = slot.uv_offset_y;
                    assert!(kit.occupied && kit.chair_hex == "#D97757");
                }
                1 => {
                    uv_1 = slot.uv_offset_y;
                    assert!(kit.occupied && kit.chair_hex == "#3E9B74");
                }
                2 => {
                    assert!(!kit.occupied && kit.chair_hex == CHAIR_IDLE);
                }
                _ => {}
            }
        }
        assert!(uv_0 > 0.01, "busy desk 0 must advance UV scroll offset (got {uv_0})");
        assert!((uv_1 - 0.137).abs() < 1e-4, "waiting desk 1 must keep initial UV offset (got {uv_1})");
    }

    #[test]
    fn pod_divider_matches_306cm_width_and_spawns_team_area_rugs_and_tabs() {
        let mut app = crate::tests::minimal_3d_test_app(OfficeLayout::Pro);
        app.update();

        let mut divider_count = 0usize;
        for tf in app.world_mut().query::<&Transform>().iter(app.world()) {
            if (tf.translation.y - 0.985).abs() < 0.01
                && (tf.scale.x - 3.06).abs() < 0.01
                && (tf.scale.y - 0.42).abs() < 0.01
            {
                divider_count += 1;
            }
        }
        let area_rug_count = app
            .world_mut()
            .query::<(&TeamAreaRug, &Transform)>()
            .iter(app.world())
            .filter(|(_, tf)| (tf.translation.y - 0.012).abs() < 0.001)
            .count();
        let pod_tab_count = app
            .world_mut()
            .query::<(&PodNameTab, &Transform)>()
            .iter(app.world())
            .filter(|(_, tf)| {
                (tf.translation.y - 1.255).abs() < 0.01
                    && (tf.scale.x - 0.26).abs() < 0.02
                    && (tf.scale.y - 0.065).abs() < 0.01
            })
            .count();
        assert_eq!(divider_count, 3, "Pro must have 3 pod dividers at exact 3.06m width");
        assert!(
            area_rug_count >= 6,
            "Pro must spawn dynamic TeamAreaRug carpets at y=0.012 for all 6 half-pods (got {area_rug_count})"
        );
        assert!(
            pod_tab_count >= 12,
            "Pro must spawn PodNameTab divider clips at y=1.255 (got {pod_tab_count})"
        );
    }
}
