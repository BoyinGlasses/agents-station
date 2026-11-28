use crate::cast::{CastClock, MealsBreaksState};
use crate::furniture::ClockTimeOverride;
use crate::interact::{InteractiveProp, PropActivated};
use crate::layout::{LayoutSpec, OfficeLayout};
use crate::palette::{WorldEntity, WorldPalette, spawn_box, spawn_cyl_rot, spawn_quad};
use crate::shaders::CupSteamMaterial;
use crate::SharedFontEngine;
use bevy::ecs::event::EventCursor;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use chrono::{Local, Timelike};
use station_canvas2d::office_surfaces::draw_microwave_note;
use station_canvas2d::{Canvas2d, FontEngine, RgbaSurface, TextAlign, hex};
use std::f32::consts::FRAC_PI_2;

/// Oracle `microwave.js:206`: only Pro & HQ have pantry microwaves (`0` in Cozy).
pub fn should_spawn_microwaves(layout: OfficeLayout) -> bool {
    layout.is_pro()
}

fn draw_microwave_led(label: &str, fonts: &mut FontEngine) -> RgbaSurface {
    let mut c = Canvas2d::new(128, 48);
    c.fill(hex("#0A120E"));
    fonts.draw_text(
        &mut c,
        label,
        64.0,
        10.0,
        28.0,
        hex("#5BE37D"),
        TextAlign::Center,
        None,
        true,
        true,
    );
    c.into_surface()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LunchboxKind {
    Blue,
    Green,
    Pink,
    Glass,
    Inox,
}

pub const ALL_LUNCHBOX_KINDS: [LunchboxKind; 5] = [
    LunchboxKind::Blue,
    LunchboxKind::Green,
    LunchboxKind::Pink,
    LunchboxKind::Glass,
    LunchboxKind::Inox,
];

impl LunchboxKind {
    pub fn lid_hex(self) -> &'static str {
        match self {
            Self::Blue => "#2F7FD0",
            Self::Green => "#3FA35B",
            Self::Pink => "#E06B9A",
            Self::Glass => "#2E86C1",
            Self::Inox => "#C9CED6",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MicrowaveStage {
    #[default]
    Idle,
    Run,
    Done,
}

#[derive(Component, Debug, Clone)]
pub struct MicrowaveOven {
    pub index: usize,
    pub stage: MicrowaveStage,
    pub open: f32,
    pub open_goal: f32,
    pub time_left: f32,
    pub smell: f32,
    pub pop_at: f32,
    pub popped: bool,
    pub lunchbox: LunchboxKind,
    pub box_ent: Entity,
    pub lid_ent: Entity,
    pub door_pivot: Entity,
    pub plate: Entity,
    pub window_ent: Entity,
    pub liner_mat: Handle<StandardMaterial>,
    pub win_run_mat: Handle<StandardMaterial>,
    pub win_idle_mat: Handle<StandardMaterial>,
    pub timer_ent: Entity,
    pub timer_mat: Handle<StandardMaterial>,
    pub last_disp: i32,
    pub steam_mats: [Option<Handle<CupSteamMaterial>>; 2],
    pub steam_ents: [Entity; 2],
}

#[derive(Component, Debug, Clone, Copy)]
pub struct MicrowaveDoorPivot {
    pub oven_index: usize,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct MicrowavePlate {
    pub oven_index: usize,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct MicrowaveLunchbox {
    pub kind: LunchboxKind,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct MicrowaveSmellWisp {
    pub oven_index: usize,
    pub phase: f32,
    pub base_pos: Vec3,
}

/// Spawns one of the 5 exact Oracle `microwave.js:26-48` lunchbox variants (`blue`/`green`/`pink`/`glass`/`inox`)
/// as a `ChildOf(parent)` entity.
pub fn spawn_lunchbox_child(
    commands: &mut Commands,
    palette: &mut WorldPalette,
    materials: &mut Assets<StandardMaterial>,
    parent: Option<Entity>,
    kind: LunchboxKind,
    local_pos: Vec3,
    scale: f32,
) -> Entity {
    spawn_lunchbox_with_lid(commands, palette, materials, parent, kind, local_pos, scale).0
}

fn spawn_lunchbox_with_lid(
    commands: &mut Commands,
    palette: &mut WorldPalette,
    materials: &mut Assets<StandardMaterial>,
    parent: Option<Entity>,
    kind: LunchboxKind,
    local_pos: Vec3,
    scale: f32,
) -> (Entity, Entity) {
    let lid_m = palette.mat(materials, kind.lid_hex(), 0.42, if kind == LunchboxKind::Inox { 0.55 } else { 0.05 });
    let root = commands
        .spawn((
            WorldEntity,
            MicrowaveLunchbox { kind },
            Transform::from_translation(local_pos).with_scale(Vec3::splat(scale)),
            Visibility::default(),
        ))
        .id();
    if let Some(p) = parent {
        commands.entity(root).insert(ChildOf(p));
    }

    let mut lid_ent = Entity::PLACEHOLDER;
    if kind == LunchboxKind::Inox {
        let steel = palette.mat(materials, "#D7DBE0", 0.3, 0.72);
        let seam = palette.mat(materials, "#AEB4BC", 0.35, 0.65);
        let handle = palette.mat(materials, "#8E949C", 0.35, 0.65);
        commands.entity(root).with_children(|c| {
            // Tier 1 + seam + Tier 2 + arched handle + top lid (`microwave.js:31-35`)
            c.spawn((
                WorldEntity,
                Mesh3d(palette.unit_cyl.clone()),
                MeshMaterial3d(steel.clone()),
                Transform::from_xyz(0.0, 0.025, 0.0).with_scale(Vec3::new(0.118, 0.05, 0.118)),
            ));
            c.spawn((
                WorldEntity,
                Mesh3d(palette.unit_cyl.clone()),
                MeshMaterial3d(seam),
                Transform::from_xyz(0.0, 0.05, 0.0).with_scale(Vec3::new(0.122, 0.006, 0.122)),
            ));
            c.spawn((
                WorldEntity,
                Mesh3d(palette.unit_cyl.clone()),
                MeshMaterial3d(steel),
                Transform::from_xyz(0.0, 0.076, 0.0).with_scale(Vec3::new(0.114, 0.045, 0.114)),
            ));
            c.spawn((
                WorldEntity,
                Mesh3d(palette.unit_torus.clone()),
                MeshMaterial3d(handle),
                Transform::from_xyz(0.0, 0.105, 0.0)
                    .with_rotation(Quat::from_rotation_x(FRAC_PI_2))
                    .with_scale(Vec3::new(0.075, 0.028, 0.068)),
            ));
            lid_ent = c
                .spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_cyl.clone()),
                    MeshMaterial3d(lid_m),
                    Transform::from_xyz(0.0, 0.104, 0.0).with_scale(Vec3::new(0.12, 0.012, 0.12)),
                ))
                .id();
        });
    } else {
        let body_hex = if kind == LunchboxKind::Glass {
            "#DCEFF3"
        } else {
            "#EEF1F2"
        };
        let body_m = palette.mat(materials, body_hex, 0.35, 0.05);
        let rice_m = palette.mat(materials, "#F4EFE2", 0.85, 0.0);
        let braised_m = palette.mat(materials, "#8B4A26", 0.65, 0.0);
        commands.entity(root).with_children(|c| {
            // Container base, rice, braised dish, lid + 4 Lock&Lock side clips (`microwave.js:40-44`)
            c.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(body_m),
                Transform::from_xyz(0.0, 0.0275, 0.0).with_scale(Vec3::new(0.17, 0.055, 0.12)),
            ));
            c.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(rice_m),
                Transform::from_xyz(0.0, 0.038, 0.0).with_scale(Vec3::new(0.15, 0.026, 0.10)),
            ));
            c.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(braised_m),
                Transform::from_xyz(0.035, 0.052, 0.0).with_scale(Vec3::new(0.06, 0.012, 0.08)),
            ));
            lid_ent = c
                .spawn((
                    WorldEntity,
                    Transform::default(),
                    Visibility::default(),
                ))
                .with_children(|l| {
                    l.spawn((
                        WorldEntity,
                        Mesh3d(palette.unit_box.clone()),
                        MeshMaterial3d(lid_m.clone()),
                        Transform::from_xyz(0.0, 0.062, 0.0)
                            .with_scale(Vec3::new(0.176, 0.014, 0.126)),
                    ));
                    for (cx, cz, sx, sz) in [
                        (0.0_f32, 0.066_f32, 0.05_f32, 0.01_f32),
                        (0.0, -0.066, 0.05, 0.01),
                        (0.091, 0.0, 0.01, 0.05),
                        (-0.091, 0.0, 0.01, 0.05),
                    ] {
                        l.spawn((
                            WorldEntity,
                            Mesh3d(palette.unit_box.clone()),
                            MeshMaterial3d(lid_m.clone()),
                            Transform::from_xyz(cx, 0.054, cz).with_scale(Vec3::new(sx, 0.022, sz)),
                        ));
                    }
                })
                .id();
        });
    }
    (root, lid_ent)
}

#[allow(clippy::too_many_arguments)]
fn spawn_single_hollow_oven(
    commands: &mut Commands,
    palette: &mut WorldPalette,
    materials: &mut Assets<StandardMaterial>,
    timer_mat: Handle<StandardMaterial>,
    index: usize,
    pos: Vec3,
    ry: f32,
    big: f32,
    lunchbox: LunchboxKind,
) {
    let running = false;
    // Exact Oracle `microwave.js:84` dimensions
    const W: f32 = 0.46;
    const H: f32 = 0.27;
    const D: f32 = 0.36;
    const CAV_X0: f32 = -0.215;
    const CAV_X1: f32 = 0.08;
    const CAV_Y0: f32 = 0.035;
    const CAV_Y1: f32 = 0.235;
    const CAV_Z0: f32 = -0.15;
    const CAV_Z1: f32 = D * 0.5 - 0.004;

    let white = palette.mat(materials, "#ECEDEE", 0.5, 0.05);
    let grey = palette.mat(materials, "#3A3F46", 0.4, 0.15);
    let key_m = palette.mat(materials, "#5B626B", 0.5, 0.1);
    let start_m = palette.mat(materials, "#4C8A5E", 0.5, 0.05);
    let dial_m = palette.mat(materials, "#C9CED6", 0.3, 0.5);
    let frame_m = palette.mat(materials, "#E3E5E7", 0.45, 0.05);
    let handle_m = palette.mat(materials, "#9AA1A9", 0.4, 0.35);
    let plate_m = palette.mat(materials, "#CFE3E8", 0.15, 0.05);
    let liner_mat = palette.owned_emissive(materials, "#FFC870", if running { 1.4 } else { 0.0 });
    let win_run_mat = palette.glass(materials, "#141A20", 0.30);
    let win_idle_mat = palette.glass(materials, "#141A20", 0.85);
    let wisp_mat = palette.glass(materials, "#9DB87A", 0.45);

    let oven_ent = commands
        .spawn((
            WorldEntity,
            InteractiveProp::new("microwave", "pantry", "Microwave Oven"),
            Transform::from_translation(pos)
                .with_rotation(Quat::from_rotation_y(ry))
                .with_scale(Vec3::splat(big)),
            Visibility::default(),
        ))
        .id();

    let mut timer_ent = Entity::PLACEHOLDER;
    let mut steam_ents = [Entity::PLACEHOLDER; 2];
    commands.entity(oven_ent).with_children(|g| {
        // 5-piece hollow outer shell around interior cavity (`microwave.js:89-93`)
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(white.clone()),
            Transform::from_xyz(0.0, 0.0175, 0.0).with_scale(Vec3::new(W, 0.035, D)),
        ));
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(white.clone()),
            Transform::from_xyz(0.0, (H + CAV_Y1) * 0.5, 0.0).with_scale(Vec3::new(W, H - CAV_Y1, D)),
        ));
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(white.clone()),
            Transform::from_xyz((CAV_X0 + CAV_X1) * 0.5, (CAV_Y0 + CAV_Y1) * 0.5, (-D * 0.5 + CAV_Z0) * 0.5)
                .with_scale(Vec3::new(CAV_X1 - CAV_X0, CAV_Y1 - CAV_Y0, D * 0.5 + CAV_Z0 + 0.002)),
        ));
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(white.clone()),
            Transform::from_xyz((-W * 0.5 + CAV_X0) * 0.5, H * 0.5, 0.0)
                .with_scale(Vec3::new(W * 0.5 + CAV_X0 + 0.002, H, D)),
        ));
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(white.clone()),
            Transform::from_xyz((CAV_X1 + W * 0.5) * 0.5, H * 0.5, 0.0)
                .with_scale(Vec3::new(W * 0.5 - CAV_X1, H, D)),
        ));

        // Glowing back/top/side interior cavity liner panels
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(liner_mat.clone()),
            Transform::from_xyz((CAV_X0 + CAV_X1) * 0.5, (CAV_Y0 + CAV_Y1) * 0.5, CAV_Z0 + 0.004)
                .with_scale(Vec3::new(CAV_X1 - CAV_X0 - 0.006, CAV_Y1 - CAV_Y0 - 0.006, 0.004)),
        ));
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(liner_mat.clone()),
            Transform::from_xyz((CAV_X0 + CAV_X1) * 0.5, CAV_Y1 - 0.004, (CAV_Z0 + CAV_Z1) * 0.5)
                .with_scale(Vec3::new(CAV_X1 - CAV_X0 - 0.006, 0.004, CAV_Z1 - CAV_Z0 - 0.01)),
        ));

        // Control panel dark strip, 3x3 keypad, start button, dial, side vents (`microwave.js:95-100`)
        let px = (CAV_X1 + W * 0.5) * 0.5;
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(grey.clone()),
            Transform::from_xyz(px, H * 0.5, D * 0.5 + 0.002)
                .with_scale(Vec3::new(W * 0.5 - CAV_X1 - 0.02, H - 0.05, 0.004)),
        ));
        for r in 0..3 {
            for c in 0..3 {
                g.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_box.clone()),
                    MeshMaterial3d(key_m.clone()),
                    Transform::from_xyz(
                        CAV_X1 + 0.045 + c as f32 * 0.032,
                        0.165 - r as f32 * 0.022,
                        D * 0.5 + 0.005,
                    )
                    .with_scale(Vec3::new(0.026, 0.014, 0.006)),
                ));
            }
        }
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(start_m),
            Transform::from_xyz(CAV_X1 + 0.077, 0.09, D * 0.5 + 0.005)
                .with_scale(Vec3::new(0.09, 0.02, 0.006)),
        ));
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_cyl.clone()),
            MeshMaterial3d(dial_m),
            Transform::from_xyz(CAV_X1 + 0.077, 0.05, D * 0.5 + 0.007)
                .with_rotation(Quat::from_rotation_x(FRAC_PI_2))
                .with_scale(Vec3::new(0.044, 0.012, 0.044)),
        ));
        for k in 0..6 {
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(grey.clone()),
                Transform::from_xyz(W * 0.5 + 0.001, 0.17 - k as f32 * 0.018, -0.05)
                    .with_scale(Vec3::new(0.004, 0.01, 0.06)),
            ));
        }

        // LED clock / countdown / "End" readout quad (`microwave.js:122`)
        timer_ent = g
            .spawn((
                WorldEntity,
                Mesh3d(palette.unit_plane.clone()),
                MeshMaterial3d(timer_mat.clone()),
                Transform::from_xyz(CAV_X1 + 0.077, 0.218, D * 0.5 + 0.006)
                    .with_scale(Vec3::new(0.10, 0.032, 1.0)),
            ))
            .id();

        // Crossed steam planes + 6 rising olive-green (#80965C) smell wisps above the oven (`microwave.js:68-77`)
        let smell_mat = palette.mat_blend(materials, "#80965C", 0.42, true);
        for (j, rot_y) in [0.0_f32, FRAC_PI_2].into_iter().enumerate() {
            let bx = (CAV_X0 + CAV_X1) * 0.5;
            let base_pos = Vec3::new(bx, H + 0.14, 0.0);
            steam_ents[j] = g
                .spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_plane.clone()),
                    MeshMaterial3d(wisp_mat.clone()),
                    Transform::from_translation(base_pos)
                        .with_rotation(Quat::from_rotation_y(rot_y))
                        .with_scale(Vec3::new(0.14, 0.26, 1.0)),
                    Visibility::Hidden,
                ))
                .id();
        }
        for k in 0..6 {
            let bx = (CAV_X0 + CAV_X1) * 0.5 + ((k % 3) as f32 - 1.0) * 0.07;
            let bz = if k < 3 { -0.04 } else { 0.04 };
            let base_pos = Vec3::new(bx, H + 0.08, bz);
            g.spawn((
                WorldEntity,
                MicrowaveSmellWisp {
                    oven_index: index,
                    phase: k as f32 / 6.0,
                    base_pos,
                },
                Mesh3d(palette.unit_plane.clone()),
                MeshMaterial3d(smell_mat.clone()),
                Transform::from_translation(base_pos)
                    .with_rotation(Quat::from_rotation_y((k as f32) * 0.52))
                    .with_scale(Vec3::new(0.09, 0.18, 1.0)),
                Visibility::Hidden,
            ));
        }
    });

    // Rotating glass turntable plate + child lunchbox (starts hidden while Idle, `microwave.js:106-109`)
    let plate_ent = commands
        .spawn((
            WorldEntity,
            MicrowavePlate { oven_index: index },
            Transform::from_xyz(
                (CAV_X0 + CAV_X1) * 0.5,
                CAV_Y0 + 0.004,
                (CAV_Z0 + CAV_Z1) * 0.5 - 0.005,
            ),
            Visibility::default(),
            ChildOf(oven_ent),
        ))
        .with_children(|p| {
            p.spawn((
                WorldEntity,
                Mesh3d(palette.unit_cyl.clone()),
                MeshMaterial3d(plate_m),
                Transform::from_xyz(0.0, 0.004, 0.0).with_scale(Vec3::new(0.245, 0.008, 0.245)),
            ));
        })
        .id();
    let (box_ent, lid_ent) = spawn_lunchbox_with_lid(
        commands,
        palette,
        materials,
        Some(plate_ent),
        lunchbox,
        Vec3::new(0.0, 0.008, 0.0),
        0.92,
    );
    commands.entity(box_ent).insert(Visibility::Hidden);

    // Hinged door pivot at left edge (`microwave.js:111-120`)
    let dw = CAV_X1 - (-W * 0.5) + 0.004;
    let dh = H - 0.02;
    let fx = dw * 0.5;
    let mut window_ent = Entity::PLACEHOLDER;
    let door_pivot = commands
        .spawn((
            WorldEntity,
            MicrowaveDoorPivot { oven_index: index },
            Transform::from_xyz(-W * 0.5, 0.0, D * 0.5),
            Visibility::default(),
            ChildOf(oven_ent),
        ))
        .with_children(|h| {
            // 4-part door frame + vertical handle
            h.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(frame_m.clone()),
                Transform::from_xyz(fx, 0.03, 0.01).with_scale(Vec3::new(dw, 0.04, 0.02)),
            ));
            h.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(frame_m.clone()),
                Transform::from_xyz(fx, dh - 0.01, 0.01).with_scale(Vec3::new(dw, 0.04, 0.02)),
            ));
            h.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(frame_m.clone()),
                Transform::from_xyz(0.0175, dh * 0.5 + 0.01, 0.01)
                    .with_scale(Vec3::new(0.035, dh - 0.06, 0.02)),
            ));
            h.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(frame_m),
                Transform::from_xyz(dw - 0.025, dh * 0.5 + 0.01, 0.01)
                    .with_scale(Vec3::new(0.05, dh - 0.06, 0.02)),
            ));
            h.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(handle_m),
                Transform::from_xyz(dw - 0.022, dh * 0.5 + 0.01, 0.03)
                    .with_scale(Vec3::new(0.016, 0.16, 0.022)),
            ));
            window_ent = h
                .spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_plane.clone()),
                    MeshMaterial3d(if running {
                        win_run_mat.clone()
                    } else {
                        win_idle_mat.clone()
                    }),
                    Transform::from_xyz(0.035 + (dw - 0.085) * 0.5, dh * 0.5 + 0.01, 0.012)
                        .with_scale(Vec3::new(dw - 0.085, dh - 0.06, 1.0)),
                ))
                .id();
        })
        .id();

    commands.entity(oven_ent).insert(MicrowaveOven {
        index,
        stage: MicrowaveStage::Idle,
        open: 0.0,
        open_goal: 0.0,
        time_left: 0.0,
        smell: 0.0,
        pop_at: 0.0,
        popped: false,
        lunchbox,
        box_ent,
        lid_ent,
        door_pivot,
        plate: plate_ent,
        window_ent,
        liner_mat,
        win_run_mat,
        win_idle_mat,
        timer_ent,
        timer_mat,
        last_disp: -1,
        steam_mats: [None, None],
        steam_ents,
    });
}

/// Spawns dual idle hollow microwaves strictly on Pro & HQ pantry cabinets (`microwave.js:206`).
pub fn spawn_microwaves(
    commands: &mut Commands,
    palette: &mut WorldPalette,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    fonts: &mut FontEngine,
    spec: &LayoutSpec,
) {
    if !should_spawn_microwaves(spec.layout) {
        return;
    }
    let note_mat = palette.textured_lit(images, materials, draw_microwave_note(fonts), 0.9);
    let roll_m = palette.mat(materials, "#F7F6F2", 0.9, 0.0);
    let soap_m = palette.mat(materials, "#F2C230", 0.3, 0.05);
    let soap_cap = palette.mat(materials, "#E84A2A", 0.4, 0.0);

    // Exact Oracle `microwave.js:208-221`: low pantry cabinet against library partition wall
    const X: f32 = 8.68;
    const Z0: f32 = -4.95;
    const Z1: f32 = -3.65;
    const TOP: f32 = 0.90;
    const BIG: f32 = 1.2;
    const H: f32 = 0.27;

    let cab_body = palette.mat(materials, "#E6E1D8", 0.7, 0.0);
    let cab_top = palette.mat(materials, "#3B3F46", 0.35, 0.15);
    let cab_door = palette.mat(materials, "#D9D2C6", 0.7, 0.0);

    spawn_box(
        commands,
        palette,
        cab_body,
        Vec3::new(X + 0.21, (TOP - 0.03) * 0.5, (Z0 + Z1) * 0.5),
        Vec3::new(0.42, TOP - 0.03, Z1 - Z0),
    );
    spawn_box(
        commands,
        palette,
        cab_top,
        Vec3::new(X + 0.23, TOP - 0.02, (Z0 + Z1) * 0.5),
        Vec3::new(0.46, 0.04, Z1 - Z0 + 0.04),
    );
    for z in [Z0 + 0.32, Z1 - 0.32] {
        spawn_box(
            commands,
            palette,
            cab_door.clone(),
            Vec3::new(X + 0.425, 0.44, z),
            Vec3::new(0.02, 0.62, 0.60),
        );
    }

    // Kitchen paper roll + dish soap bottle on top of ovens (`microwave.js:216-217`)
    spawn_cyl_rot(
        commands,
        palette,
        roll_m,
        Vec3::new(X + 0.16, TOP + H * BIG + 0.055, Z1 - 0.38),
        0.11,
        0.22,
        Quat::from_rotation_x(FRAC_PI_2),
    );
    spawn_cyl_rot(
        commands,
        palette,
        soap_m,
        Vec3::new(X + 0.12, TOP + H * BIG + 0.075, Z0 + 0.20),
        0.065,
        0.15,
        Quat::IDENTITY,
    );
    spawn_cyl_rot(
        commands,
        palette,
        soap_cap,
        Vec3::new(X + 0.12, TOP + H * BIG + 0.16, Z0 + 0.20),
        0.028,
        0.025,
        Quat::IDENTITY,
    );

    // Taped A5 red rule note on cabinet front (`microwave.js:218`)
    spawn_quad(
        commands,
        palette,
        note_mat,
        Vec3::new(X + 0.438, 0.58, Z1 - 0.32),
        Vec2::new(0.25, 0.176),
        Quat::from_rotation_y(FRAC_PI_2),
    );

    // Dual idle hollow ovens side-by-side displaying real clock (`microwave.js:221, 227`)
    for (idx, z, kind) in [
        (0usize, Z0 + 0.32, LunchboxKind::Blue),
        (1usize, Z0 + 0.96, LunchboxKind::Inox),
    ] {
        let timer_mat = palette.textured_unlit(images, materials, draw_microwave_led("12:00", fonts));
        spawn_single_hollow_oven(
            commands,
            palette,
            materials,
            timer_mat,
            idx,
            Vec3::new(X + 0.2, TOP, z),
            FRAC_PI_2,
            BIG,
            kind,
        );
    }
}

#[derive(SystemParam)]
pub struct MicrowaveLiveParams<'w, 's> {
    meals: Option<Res<'w, MealsBreaksState>>,
    clock: Option<Res<'w, CastClock>>,
    clock_ov: Option<Res<'w, ClockTimeOverride>>,
    fonts: Option<ResMut<'w, SharedFontEngine>>,
    images: Option<ResMut<'w, Assets<Image>>>,
    steam_mats: Option<ResMut<'w, Assets<CupSteamMaterial>>>,
    sfx: Option<ResMut<'w, crate::audio::SfxEngine>>,
    lids: Query<
        'w,
        's,
        &'static mut Transform,
        (
            Without<MicrowaveDoorPivot>,
            Without<MicrowavePlate>,
            Without<MicrowaveSmellWisp>,
        ),
    >,
}

/// Animates microwave door hinges, rotating glass turntables, glowing interior cavities,
/// live `HH:MM`/countdown/`End` LED displays, popped lunchbox lids, `CupSteamMaterial` steam,
/// and `"microwave"` / `comnha` heating triggers.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn animate_microwaves_system(
    mut commands: Commands,
    time: Res<Time>,
    prop_ev: Option<Res<Events<PropActivated>>>,
    mut prop_cursor: bevy::prelude::Local<EventCursor<PropActivated>>,
    mut materials: Option<ResMut<Assets<StandardMaterial>>>,
    mut ovens: Query<&mut MicrowaveOven>,
    mut doors: Query<
        (&MicrowaveDoorPivot, &mut Transform),
        (Without<MicrowavePlate>, Without<MicrowaveSmellWisp>),
    >,
    mut plates: Query<
        (&MicrowavePlate, &mut Transform),
        (Without<MicrowaveDoorPivot>, Without<MicrowaveSmellWisp>),
    >,
    mut wisps: Query<
        (&MicrowaveSmellWisp, &mut Transform, &mut Visibility),
        (Without<MicrowaveDoorPivot>, Without<MicrowavePlate>),
    >,
    mut vis_q: Query<
        &mut Visibility,
        (
            Without<MicrowaveSmellWisp>,
            Without<MicrowaveDoorPivot>,
            Without<MicrowavePlate>,
        ),
    >,
    mut mat_q: Query<&mut MeshMaterial3d<StandardMaterial>>,
    mut aux: MicrowaveLiveParams,
) {
    let dt = time.delta_secs().min(0.1);
    let t = time.elapsed_secs();

    let mut clicked = false;
    if let Some(ev_res) = prop_ev.as_deref() {
        for ev in prop_cursor.read(ev_res) {
            if ev.id == "microwave" {
                clicked = true;
            }
        }
    }
    let comnha_active = aux.meals.as_deref().is_some_and(|m| m.comnha_active_count > 0);

    if clicked {
        let mut started = false;
        for mut o in &mut ovens {
            if o.stage == MicrowaveStage::Idle {
                o.stage = MicrowaveStage::Run;
                o.time_left = 45.0;
                o.pop_at = 20.0;
                o.popped = false;
                o.smell = 1.0;
                o.open_goal = 0.0;
                started = true;
                break;
            }
        }
        if !started
            && let Some(mut first) = ovens.iter_mut().next()
        {
            first.open_goal = if first.open_goal < 0.5 { 1.0 } else { 0.0 };
        }
    }

    let (hour, minute) = if let Some(ov) = aux.clock_ov.as_deref() {
        (ov.hour % 24, ov.minute % 60)
    } else if let Some(c) = aux.clock.as_deref() {
        ((c.minutes / 60) % 24, c.minutes % 60)
    } else {
        let now = Local::now();
        (now.hour(), now.minute())
    };
    let hhmm_key = (hour * 100 + minute) as i32;

    let mut oven_open = [0.0_f32; 2];
    let mut oven_run = [false; 2];
    let mut oven_smell = [0.0_f32; 2];

    for mut o in &mut ovens {
        if comnha_active && o.stage == MicrowaveStage::Idle && o.index == 0 {
            o.stage = MicrowaveStage::Run;
            o.time_left = 45.0;
            o.pop_at = 20.0;
            o.popped = false;
            o.smell = 1.0;
            o.open_goal = 0.0;
        }
        if (o.open - o.open_goal).abs() > 1e-4 {
            let dir = (o.open_goal - o.open).signum();
            o.open = (o.open + dir * dt * 2.6).clamp(0.0, 1.0);
        }
        if o.stage == MicrowaveStage::Run {
            o.time_left -= dt;
            o.smell = o.smell.max(0.8);
            if o.pop_at > 0.0 && !o.popped && o.time_left <= o.pop_at {
                o.popped = true;
            }
            if o.time_left <= 0.0 {
                o.stage = MicrowaveStage::Done;
                o.time_left = 0.0;
                o.open_goal = 1.0;
                if let Some(eng) = aux.sfx.as_deref_mut() {
                    eng.play_sfx(crate::audio::SfxKind::Micro);
                }
            }
        } else {
            o.smell = (o.smell - dt / 45.0).max(0.0);
        }

        let show_box = o.stage != MicrowaveStage::Idle;
        if let Ok(mut bv) = vis_q.get_mut(o.box_ent) {
            let want = if show_box {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            if *bv != want {
                *bv = want;
            }
        }
        if let Ok(mut ltf) = aux.lids.get_mut(o.lid_ent) {
            if o.popped && show_box {
                let s = (dt * 14.0).min(1.0);
                ltf.translation.x += (0.05 - ltf.translation.x) * s;
                ltf.translation.y += (0.05 - ltf.translation.y) * s;
                ltf.rotation = Quat::from_rotation_z(
                    ltf.rotation.to_euler(EulerRot::XYZ).2 + (0.7 - ltf.rotation.to_euler(EulerRot::XYZ).2) * s,
                );
            } else {
                ltf.translation = Vec3::ZERO;
                ltf.rotation = Quat::IDENTITY;
            }
        }

        let lit = o.stage == MicrowaveStage::Run || o.open > 0.05;
        if let Some(mats) = materials.as_deref_mut()
            && let Some(m) = mats.get_mut(&o.liner_mat)
        {
            let strength = if lit { 1.4 } else { 0.0 };
            m.emissive = LinearRgba::new(1.0 * strength, 0.62 * strength, 0.19 * strength, 1.0);
        }
        if let Ok(mut win_m) = mat_q.get_mut(o.window_ent) {
            let want = if o.stage == MicrowaveStage::Run {
                &o.win_run_mat
            } else {
                &o.win_idle_mat
            };
            if win_m.0 != *want {
                win_m.0 = want.clone();
            }
        }

        // Update digital LED display (`HH:MM` / `M:SS` / `End`)
        let (disp_key, disp_txt) = match o.stage {
            MicrowaveStage::Run => {
                let s = o.time_left.ceil().max(0.0) as u32;
                (100_000 + s as i32, format!("{}:{:02}", s / 60, s % 60))
            }
            MicrowaveStage::Done => (-2, "End".to_owned()),
            MicrowaveStage::Idle => (hhmm_key, format!("{hour}:{minute:02}")),
        };
        if o.last_disp != disp_key
            && let (Some(sf), Some(mats), Some(imgs)) = (
                aux.fonts.as_deref_mut(),
                materials.as_deref_mut(),
                aux.images.as_deref_mut(),
            )
        {
            let surf = draw_microwave_led(&disp_txt, sf.get_or_init());
            if WorldPalette::update_material_surface(&o.timer_mat, mats, imgs, surf) {
                o.last_disp = disp_key;
            }
        }

        // Update shader-driven CupSteamMaterial planes above oven
        for &sent in &o.steam_ents {
            if let Ok(mut vis) = vis_q.get_mut(sent) {
                *vis = if o.smell > 0.02 {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
            }
        }
        if o.smell > 0.02
            && let Some(smats) = aux.steam_mats.as_deref_mut()
        {
            let strength = o.smell.clamp(0.1, 1.0);
            for k in 0..2 {
                let phase = k as f32 * FRAC_PI_2;
                if let Some(ref h) = o.steam_mats[k] {
                    if let Some(sm) = smats.get_mut(h) {
                        sm.params = Vec4::new(t, strength, strength * 0.7, phase);
                    }
                } else {
                    let h = smats.add(CupSteamMaterial {
                        params: Vec4::new(t, strength, strength * 0.7, phase),
                    });
                    let target = o.steam_ents[k];
                    let mat_h = h.clone();
                    commands.queue(move |world: &mut World| {
                        if let Ok(mut e) = world.get_entity_mut(target) {
                            e.remove::<MeshMaterial3d<StandardMaterial>>();
                            e.insert(MeshMaterial3d(mat_h));
                        }
                    });
                    o.steam_mats[k] = Some(h);
                }
            }
        }

        if o.index < 2 {
            oven_open[o.index] = o.open;
            oven_run[o.index] = o.stage == MicrowaveStage::Run;
            oven_smell[o.index] = o.smell;
        }
    }

    for (door, mut tf) in &mut doors {
        if door.oven_index < 2 {
            tf.rotation = Quat::from_rotation_y(-oven_open[door.oven_index] * 1.85);
        }
    }
    for (plate, mut tf) in &mut plates {
        if plate.oven_index < 2 && oven_run[plate.oven_index] {
            tf.rotate_y(dt * 0.55);
        }
    }
    for (wisp, mut tf, mut vis) in &mut wisps {
        let smell = if wisp.oven_index < 2 {
            oven_smell[wisp.oven_index]
        } else {
            0.0
        };
        if smell <= 0.02 {
            *vis = Visibility::Hidden;
            continue;
        }
        *vis = Visibility::Inherited;
        let u = (t * 0.42 + wisp.phase).fract();
        let sway = (u * std::f32::consts::TAU + wisp.phase * 6.0).sin() * 0.05;
        tf.translation = wisp.base_pos + Vec3::new(sway, u * 0.55, sway * 0.5);
        let fade = (u * std::f32::consts::PI).sin() * smell.clamp(0.2, 1.0);
        tf.scale = Vec3::new(0.09 * (0.7 + u * 0.6), 0.18 * (0.6 + fade * 0.7), 1.0);
    }
}
