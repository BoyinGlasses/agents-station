use crate::audio::{SfxEngine, SfxKind};
use crate::camera::UiInputCapture;
use crate::desks::DeskSlot;
use crate::palette::{WorldEntity, WorldPalette};
use crate::people::LiveSessionWorker;
use crate::shaders::HoverOutlineMaterial;
use bevy::picking::Pickable;
use bevy::picking::events::{Click, Out, Over, Pointer};
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use std::collections::HashSet;

#[derive(Component, Debug, Clone)]
pub struct InteractiveProp {
    pub id: &'static str,
    pub place: &'static str,
    pub label: &'static str,
}

impl InteractiveProp {
    pub const fn new(id: &'static str, place: &'static str, label: &'static str) -> Self {
        Self { id, place, label }
    }
}

#[derive(Event, Debug, Clone)]
pub struct PropActivated {
    pub id: &'static str,
    pub place: &'static str,
    pub label: &'static str,
}

#[derive(Event, Debug, Clone)]
pub struct WorkerSelected {
    pub session_id: String,
    pub agent: String,
    pub name: String,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct HoverOutlineShell;

#[derive(Resource, Debug, Default, Clone)]
pub struct PlaceCardState {
    pub active_place: Option<String>,
    pub active_prop_label: Option<String>,
    pub hovered_label: Option<String>,
    pub hovered_prop_pos: Option<Vec3>,
    pub hovered_session_id: Option<String>,
    pub selected_session_id: Option<String>,
    pub outline_material: Option<Handle<HoverOutlineMaterial>>,
    hovered_root: Option<Entity>,
    hovered_parts: HashSet<Entity>,
    outlined_root: Option<Entity>,
    outline_shells: Vec<Entity>,
    boosted_mats: Vec<(Entity, Handle<StandardMaterial>)>,
    temp_boost_mats: Vec<Handle<StandardMaterial>>,
}

impl PlaceCardState {
    pub fn clear_prop_outline(
        &mut self,
        commands: &mut Commands,
        mat_assets: Option<&mut Assets<StandardMaterial>>,
    ) {
        for sh in self.outline_shells.drain(..) {
            commands.entity(sh).try_despawn();
        }
        for (ent, orig) in self.boosted_mats.drain(..) {
            commands.entity(ent).try_insert(MeshMaterial3d(orig));
        }
        if let Some(mats) = mat_assets {
            for h in self.temp_boost_mats.drain(..) {
                mats.remove(&h);
            }
        } else {
            self.temp_boost_mats.clear();
        }
        self.outlined_root = None;
    }

    pub fn take_temp_boost_mats(&mut self) -> Vec<Handle<StandardMaterial>> {
        std::mem::take(&mut self.temp_boost_mats)
    }
}

#[derive(Component)]
pub struct HoverRing;

#[derive(Component)]
pub struct SelectionRing {
    pub mat: Handle<StandardMaterial>,
}

/// Spawns flat people-only floor annulus rings (`HoverRing` white 0.35-alpha + pulsing `SelectionRing`).
pub fn spawn_hover_ring(
    commands: &mut Commands,
    palette: &mut WorldPalette,
    materials: &mut Assets<StandardMaterial>,
) {
    let hover_m = palette.add_owned_material(
        materials,
        StandardMaterial {
            base_color: Color::srgba(1.0, 1.0, 1.0, 0.35),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            double_sided: true,
            ..default()
        },
    );
    commands.spawn((
        WorldEntity,
        HoverRing,
        Pickable::IGNORE,
        Mesh3d(palette.flat_ring.clone()),
        MeshMaterial3d(hover_m),
        Transform::from_xyz(0.0, -50.0, 0.0),
        Visibility::Hidden,
    ));

    let sel_m = palette.add_owned_material(
        materials,
        StandardMaterial {
            base_color: Color::LinearRgba(LinearRgba::new(0.3, 2.2, 1.0, 0.9)),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            double_sided: true,
            ..default()
        },
    );
    commands.spawn((
        WorldEntity,
        SelectionRing { mat: sel_m.clone() },
        Pickable::IGNORE,
        Mesh3d(palette.flat_ring.clone()),
        MeshMaterial3d(sel_m),
        Transform::from_xyz(0.0, -50.0, 0.0),
        Visibility::Hidden,
    ));
}

#[derive(Clone)]
enum PickTarget {
    Prop {
        id: &'static str,
        place: &'static str,
        label: &'static str,
        pos: Vec3,
    },
    Worker {
        session_id: String,
        agent: String,
        name: String,
        pos: Vec3,
        is_subagent: bool,
    },
    Desk {
        index: usize,
        pos: Vec3,
    },
}

fn entity_pos(
    ent: Entity,
    g_q: &Query<&GlobalTransform>,
    t_q: &Query<&Transform, (Without<HoverRing>, Without<SelectionRing>)>,
) -> Vec3 {
    if let Ok(gt) = g_q.get(ent) {
        gt.translation()
    } else if let Ok(tf) = t_q.get(ent) {
        tf.translation
    } else {
        Vec3::ZERO
    }
}

#[derive(bevy::ecs::system::SystemParam)]
struct PickQueries<'w, 's> {
    parents_q: Query<'w, 's, &'static ChildOf>,
    props_q: Query<'w, 's, &'static InteractiveProp>,
    workers_q: Query<'w, 's, &'static LiveSessionWorker>,
    subs_q: Query<'w, 's, &'static crate::people::SubagentWorker>,
    staff_q: Query<'w, 's, &'static crate::cast::OfficeStaffNpc>,
    preview_q: Query<'w, 's, &'static crate::people::PreviewCastWorker>,
    desks_q: Query<'w, 's, &'static DeskSlot>,
    g_q: Query<'w, 's, &'static GlobalTransform>,
    t_q: Query<'w, 's, &'static Transform, (Without<HoverRing>, Without<SelectionRing>)>,
}

fn resolve_pick_target(start: Entity, q: &PickQueries) -> Option<(Entity, PickTarget)> {
    let mut cur = start;
    for _ in 0..12 {
        if let Ok(w) = q.workers_q.get(cur) {
            return Some((
                cur,
                PickTarget::Worker {
                    session_id: w.session_id.clone(),
                    agent: w.agent.clone(),
                    name: w.name.clone(),
                    pos: entity_pos(cur, &q.g_q, &q.t_q),
                    is_subagent: false,
                },
            ));
        }
        if let Ok(sub) = q.subs_q.get(cur) {
            return Some((
                cur,
                PickTarget::Worker {
                    session_id: sub.subagent_id.clone(),
                    agent: "subagent".to_owned(),
                    name: sub.label.clone(),
                    pos: entity_pos(cur, &q.g_q, &q.t_q),
                    is_subagent: true,
                },
            ));
        }
        if let Ok(npc) = q.staff_q.get(cur) {
            let role_label = format!("{:?}", npc.role);
            return Some((
                cur,
                PickTarget::Worker {
                    session_id: format!("staff:{role_label}"),
                    agent: "staff".to_owned(),
                    name: role_label,
                    pos: entity_pos(cur, &q.g_q, &q.t_q),
                    is_subagent: false,
                },
            ));
        }
        if q.preview_q.get(cur).is_ok() {
            return Some((
                cur,
                PickTarget::Worker {
                    session_id: format!("preview:{}", cur.index()),
                    agent: "agent".to_owned(),
                    name: "Agent".to_owned(),
                    pos: entity_pos(cur, &q.g_q, &q.t_q),
                    is_subagent: false,
                },
            ));
        }
        if let Ok(p) = q.props_q.get(cur) {
            return Some((
                cur,
                PickTarget::Prop {
                    id: p.id,
                    place: p.place,
                    label: p.label,
                    pos: entity_pos(cur, &q.g_q, &q.t_q),
                },
            ));
        }
        if let Ok(d) = q.desks_q.get(cur) {
            return Some((
                cur,
                PickTarget::Desk {
                    index: d.index,
                    pos: entity_pos(cur, &q.g_q, &q.t_q),
                },
            ));
        }
        let Ok(parent) = q.parents_q.get(cur) else {
            break;
        };
        cur = parent.parent();
    }
    None
}

fn collect_mesh_descendants(
    root: Entity,
    children_q: &Query<&Children>,
    mesh_q: &Query<(Option<&Mesh3d>, Option<&MeshMaterial3d<StandardMaterial>>), Without<HoverOutlineShell>>,
    out: &mut Vec<(Entity, Option<Handle<Mesh>>, Option<Handle<StandardMaterial>>)>,
) {
    let mut stack = vec![root];
    while let Some(e) = stack.pop() {
        if let Ok((m3, mat)) = mesh_q.get(e)
            && m3.is_some()
        {
            out.push((e, m3.map(|m| m.0.clone()), mat.map(|mm| mm.0.clone())));
        }
        if let Ok(kids) = children_q.get(e) {
            for k in kids.iter() {
                stack.push(k);
            }
        }
    }
}

fn sfx_for_prop(id: &str) -> SfxKind {
    match id {
        "cat" => SfxKind::Meow,
        "arcade" => SfxKind::Coin,
        "printer" | "shredder" => SfxKind::Print,
        "billiards" => SfxKind::Pock,
        "aquarium" => SfxKind::Bloop,
        "karaoke" => SfxKind::Bell,
        "microwave" => SfxKind::Micro,
        "vacuum" => SfxKind::Pop,
        "whiteboard" => SfxKind::Rustle,
        _ => SfxKind::Click,
    }
}

#[allow(clippy::too_many_arguments)]
fn on_pointer_over(
    mut trigger: Trigger<Pointer<Over>>,
    mut commands: Commands,
    ui_capture: Option<Res<UiInputCapture>>,
    mut place_card: Option<ResMut<PlaceCardState>>,
    mut mats: Option<ResMut<Assets<StandardMaterial>>>,
    mut outline_mats: Option<ResMut<Assets<HoverOutlineMaterial>>>,
    mut ring_q: Query<(&mut Transform, &mut Visibility), (With<HoverRing>, Without<SelectionRing>)>,
    children_q: Query<&Children>,
    mesh_q: Query<(Option<&Mesh3d>, Option<&MeshMaterial3d<StandardMaterial>>), Without<HoverOutlineShell>>,
    pq: PickQueries,
) {
    if ui_capture.as_ref().is_some_and(|c| c.wants_pointer) {
        return;
    }
    let hit_ent = trigger.target();
    let Some((root, target)) = resolve_pick_target(hit_ent, &pq) else {
        return;
    };
    trigger.propagate(false);
    let (is_person, pos, label, hovered_sid, ring_scale) = match target {
        PickTarget::Prop { label, pos, .. } => (false, pos, label.to_owned(), None, 1.0_f32),
        PickTarget::Worker {
            session_id,
            agent,
            name,
            pos,
            is_subagent,
        } => (
            true,
            pos,
            format!("{} · {}", agent.to_uppercase(), name),
            Some(session_id),
            if is_subagent { 0.8 } else { 1.0 },
        ),
        PickTarget::Desk { index, pos } => (false, pos, format!("Desk #{}", index + 1), None, 1.0),
    };

    for (mut tf, mut vis) in &mut ring_q {
        if is_person {
            tf.translation = Vec3::new(pos.x, 0.025, pos.z);
            tf.scale = Vec3::new(ring_scale, 1.0, ring_scale);
            *vis = Visibility::Visible;
        } else {
            *vis = Visibility::Hidden;
        }
    }

    if let Some(pc) = place_card.as_deref_mut() {
        if pc.hovered_root != Some(root) {
            pc.hovered_parts.clear();
            pc.hovered_root = Some(root);
            pc.clear_prop_outline(&mut commands, mats.as_deref_mut());
        }
        pc.hovered_parts.insert(hit_ent);
        pc.hovered_label = Some(label);
        pc.hovered_prop_pos = if !is_person { Some(pos) } else { None };
        pc.hovered_session_id = hovered_sid;

        if !is_person && pc.outlined_root != Some(root) {
            pc.outlined_root = Some(root);
            let outline_h = match (pc.outline_material.clone(), outline_mats.as_deref_mut()) {
                (Some(h), _) => Some(h),
                (None, Some(om)) => {
                    let h = om.add(HoverOutlineMaterial::default());
                    pc.outline_material = Some(h.clone());
                    Some(h)
                }
                _ => None,
            };
            let mut parts = Vec::new();
            collect_mesh_descendants(root, &children_q, &mesh_q, &mut parts);
            for (part_ent, mesh_opt, mat_opt) in parts {
                if let (Some(mesh_h), Some(out_h)) = (mesh_opt, outline_h.clone()) {
                    let shell_ent = commands
                        .spawn((
                            WorldEntity,
                            HoverOutlineShell,
                            Pickable::IGNORE,
                            bevy::pbr::NotShadowCaster,
                            Mesh3d(mesh_h),
                            MeshMaterial3d(out_h),
                            Transform::IDENTITY,
                        ))
                        .id();
                    commands.entity(part_ent).add_child(shell_ent);
                    pc.outline_shells.push(shell_ent);
                }
                if let (Some(orig_h), Some(mat_assets)) = (mat_opt, mats.as_deref_mut())
                    && let Some(orig_mat) = mat_assets.get(&orig_h).cloned()
                {
                    let mut boosted = orig_mat;
                    boosted.emissive += LinearRgba::new(0.45, 0.25, 0.05, 0.0);
                    let boost_h = mat_assets.add(boosted);
                    commands.entity(part_ent).insert(MeshMaterial3d(boost_h.clone()));
                    pc.boosted_mats.push((part_ent, orig_h));
                    pc.temp_boost_mats.push(boost_h);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn on_pointer_out(
    mut trigger: Trigger<Pointer<Out>>,
    mut commands: Commands,
    mut place_card: Option<ResMut<PlaceCardState>>,
    mut mats: Option<ResMut<Assets<StandardMaterial>>>,
    mut ring_q: Query<&mut Visibility, With<HoverRing>>,
    pq: PickQueries,
) {
    let hit_ent = trigger.target();
    let Some((root, _)) = resolve_pick_target(hit_ent, &pq) else {
        return;
    };
    trigger.propagate(false);
    if let Some(pc) = place_card.as_deref_mut() {
        if pc.hovered_root != Some(root) {
            return;
        }
        pc.hovered_parts.remove(&hit_ent);
        if !pc.hovered_parts.is_empty() {
            return;
        }
        pc.hovered_root = None;
        pc.hovered_label = None;
        pc.hovered_prop_pos = None;
        pc.hovered_session_id = None;
        pc.clear_prop_outline(&mut commands, mats.as_deref_mut());
    }
    for mut vis in &mut ring_q {
        *vis = Visibility::Hidden;
    }
}

#[allow(clippy::too_many_arguments)]
fn on_pointer_click(
    mut trigger: Trigger<Pointer<Click>>,
    ui_capture: Option<Res<UiInputCapture>>,
    mut place_card: Option<ResMut<PlaceCardState>>,
    mut sfx: Option<ResMut<SfxEngine>>,
    mut prop_events: EventWriter<PropActivated>,
    mut worker_events: EventWriter<WorkerSelected>,
    pq: PickQueries,
) {
    if ui_capture.as_ref().is_some_and(|c| c.wants_pointer) {
        return;
    }
    if trigger.event().button != PointerButton::Primary {
        return;
    }
    let Some((_, target)) = resolve_pick_target(trigger.target(), &pq) else {
        return;
    };
    trigger.propagate(false);

    match target {
        PickTarget::Prop {
            id, place, label, ..
        } => {
            if let Some(pc) = place_card.as_deref_mut() {
                pc.active_place = Some(place.to_owned());
                pc.active_prop_label = Some(label.to_owned());
            }
            prop_events.write(PropActivated { id, place, label });
            if let Some(eng) = sfx.as_deref_mut() {
                eng.play_sfx(sfx_for_prop(id));
            }
        }
        PickTarget::Worker {
            session_id,
            agent,
            name,
            ..
        } => {
            if let Some(pc) = place_card.as_deref_mut() {
                pc.active_place = Some("desk".to_owned());
                pc.active_prop_label = Some(format!("{} · {}", agent.to_uppercase(), name));
                pc.selected_session_id = Some(session_id.clone());
            }
            worker_events.write(WorkerSelected {
                session_id,
                agent,
                name,
            });
            if let Some(eng) = sfx.as_deref_mut() {
                eng.play_sfx(SfxKind::Pop);
            }
        }
        PickTarget::Desk { index, .. } => {
            if let Some(w) = pq.workers_q.iter().find(|w| w.desk_index == index) {
                if let Some(pc) = place_card.as_deref_mut() {
                    pc.active_place = Some("desk".to_owned());
                    pc.active_prop_label = Some(format!("{} · {}", w.agent.to_uppercase(), w.name));
                    pc.selected_session_id = Some(w.session_id.clone());
                }
                worker_events.write(WorkerSelected {
                    session_id: w.session_id.clone(),
                    agent: w.agent.clone(),
                    name: w.name.clone(),
                });
            } else if let Some(pc) = place_card.as_deref_mut() {
                pc.active_place = Some("desk".to_owned());
                pc.active_prop_label = Some(format!("Desk #{}", index + 1));
            }
            if let Some(eng) = sfx.as_deref_mut() {
                eng.play_sfx(SfxKind::Click);
            }
        }
    }
}

/// Pulses and tracks the flat unlit HDR cyan-green `SelectionRing` strictly beneath the selected person.
pub fn animate_selection_ring_system(
    time: Option<Res<Time>>,
    place_card: Option<Res<PlaceCardState>>,
    mut mats: Option<ResMut<Assets<StandardMaterial>>>,
    workers_q: Query<(&LiveSessionWorker, &Transform), Without<SelectionRing>>,
    subs_q: Query<(&crate::people::SubagentWorker, &Transform), Without<SelectionRing>>,
    mut sel_q: Query<(&SelectionRing, &mut Transform, &mut Visibility)>,
) {
    let selected_id = place_card
        .as_deref()
        .and_then(|pc| pc.selected_session_id.as_deref());
    let target = selected_id.and_then(|sid| {
        workers_q
            .iter()
            .find(|(w, _)| w.session_id == sid)
            .map(|(_, tf)| (tf.translation, 1.0_f32))
            .or_else(|| {
                subs_q
                    .iter()
                    .find(|(s, _)| s.subagent_id == sid)
                    .map(|(_, tf)| (tf.translation, 0.8_f32))
            })
    });
    let t = time.as_deref().map(Time::elapsed_secs).unwrap_or(0.0);
    let pulse = 1.0 + (t * 4.0).sin() * 0.06;

    for (ring, mut tf, mut vis) in &mut sel_q {
        if let Some((pos, base_s)) = target {
            tf.translation = Vec3::new(pos.x, 0.022, pos.z);
            let s = base_s * pulse;
            tf.scale = Vec3::new(s, 1.0, s);
            if *vis != Visibility::Visible {
                *vis = Visibility::Visible;
            }
            if let Some(ref mut mat_assets) = mats
                && let Some(m) = mat_assets.get_mut(&ring.mat)
            {
                m.base_color = Color::LinearRgba(LinearRgba::new(0.3, 2.2, 1.0, 0.9));
            }
        } else if *vis != Visibility::Hidden {
            *vis = Visibility::Hidden;
        }
    }
}

pub fn register_picking_observers(app: &mut App) {
    app.add_observer(on_pointer_over)
        .add_observer(on_pointer_out)
        .add_observer(on_pointer_click);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::SfxEngine;
    use crate::camera::UiInputCapture;
    use crate::people::LiveSessionWorker;
    use bevy::picking::backend::HitData;
    use bevy::picking::events::{Click, Out, Over, Pointer};
    use bevy::picking::pointer::{Location, PointerButton, PointerId};
    use bevy::render::camera::NormalizedRenderTarget;

    fn dummy_location() -> Location {
        Location {
            target: NormalizedRenderTarget::Image(Handle::default().into()),
            position: Vec2::ZERO,
        }
    }

    #[test]
    fn picking_observers_move_hover_ring_and_dispatch_prop_and_worker_selection() {
        let mut app = App::new();
        app.insert_resource(PlaceCardState::default())
            .insert_resource(UiInputCapture::default())
            .insert_resource(SfxEngine::new(false))
            .insert_resource(Assets::<StandardMaterial>::default())
            .insert_resource(Assets::<HoverOutlineMaterial>::default())
            .add_event::<PropActivated>()
            .add_event::<WorkerSelected>();
        register_picking_observers(&mut app);

        let ring = app
            .world_mut()
            .spawn((
                HoverRing,
                Transform::from_xyz(0.0, -50.0, 0.0),
                Visibility::Hidden,
            ))
            .id();

        let prop_ent = app
            .world_mut()
            .spawn((
                InteractiveProp::new("cat", "lounge", "Office Cat"),
                Transform::from_xyz(3.0, 0.2, 4.0),
                GlobalTransform::from_xyz(3.0, 0.2, 4.0),
            ))
            .id();

        let worker_ent = app
            .world_mut()
            .spawn((
                LiveSessionWorker {
                    session_id: "sess-pick-1".to_owned(),
                    agent: "claude".to_owned(),
                    name: "agents-station".to_owned(),
                    desk_index: 0,
                    status: "work".to_owned(),
                    tool_label: Some("Edit".to_owned()),
                    git_dirty: 0,
                },
                Transform::from_xyz(1.5, 0.0, 2.5),
                GlobalTransform::from_xyz(1.5, 0.0, 2.5),
            ))
            .id();

        let hit = HitData::new(Entity::PLACEHOLDER, 1.0, None, None);

        // Hover over prop -> HoverRing stays hidden (people-only!), hovered_label set
        app.world_mut().trigger_targets(
            Pointer::new(PointerId::Mouse, dummy_location(), prop_ent, Over { hit: hit.clone() }),
            prop_ent,
        );
        app.update();
        assert_eq!(*app.world().get::<Visibility>(ring).unwrap(), Visibility::Hidden);
        assert_eq!(
            app.world().resource::<PlaceCardState>().hovered_label.as_deref(),
            Some("Office Cat")
        );

        // Hover over worker -> flat HoverRing becomes Visible strictly at worker XZ
        app.world_mut().trigger_targets(
            Pointer::new(PointerId::Mouse, dummy_location(), worker_ent, Over { hit: hit.clone() }),
            worker_ent,
        );
        app.update();
        assert_eq!(*app.world().get::<Visibility>(ring).unwrap(), Visibility::Visible);
        let ring_pos = app.world().get::<Transform>(ring).unwrap().translation;
        assert!((ring_pos.x - 1.5).abs() < 1e-4 && (ring_pos.z - 2.5).abs() < 1e-4);

        // Click prop -> PlaceCardState updated + PropActivated emitted
        app.world_mut().trigger_targets(
            Pointer::new(
                PointerId::Mouse,
                dummy_location(),
                prop_ent,
                Click {
                    button: PointerButton::Primary,
                    hit: hit.clone(),
                    duration: std::time::Duration::from_millis(40),
                },
            ),
            prop_ent,
        );
        app.update();
        assert_eq!(
            app.world().resource::<PlaceCardState>().active_place.as_deref(),
            Some("lounge")
        );
        assert_eq!(
            app.world().resource::<PlaceCardState>().active_prop_label.as_deref(),
            Some("Office Cat")
        );
        assert_eq!(app.world().resource::<Events<PropActivated>>().len(), 1);

        // Click worker -> PlaceCardState.selected_session_id set + WorkerSelected emitted
        app.world_mut().trigger_targets(
            Pointer::new(
                PointerId::Mouse,
                dummy_location(),
                worker_ent,
                Click {
                    button: PointerButton::Primary,
                    hit: hit.clone(),
                    duration: std::time::Duration::from_millis(40),
                },
            ),
            worker_ent,
        );
        app.update();
        assert_eq!(
            app.world().resource::<PlaceCardState>().selected_session_id.as_deref(),
            Some("sess-pick-1")
        );
        assert_eq!(app.world().resource::<Events<WorkerSelected>>().len(), 1);

        // Pointer out -> HoverRing hides
        app.world_mut().trigger_targets(
            Pointer::new(PointerId::Mouse, dummy_location(), worker_ent, Out { hit }),
            worker_ent,
        );
        app.update();
        assert_eq!(*app.world().get::<Visibility>(ring).unwrap(), Visibility::Hidden);
    }

    #[test]
    fn picking_child_meshes_dedupes_click_and_keeps_hover_across_sibling_children() {
        let mut app = App::new();
        app.insert_resource(PlaceCardState::default())
            .insert_resource(UiInputCapture::default())
            .insert_resource(SfxEngine::new(false))
            .insert_resource(Assets::<Mesh>::default())
            .insert_resource(Assets::<StandardMaterial>::default())
            .insert_resource(Assets::<HoverOutlineMaterial>::default())
            .add_event::<PropActivated>()
            .add_event::<WorkerSelected>();
        register_picking_observers(&mut app);

        app.world_mut().resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            world.resource_scope(|world, mut mats: Mut<Assets<StandardMaterial>>| {
                let mut pal = WorldPalette::new(&mut meshes);
                let mut cmds = world.commands();
                spawn_hover_ring(&mut cmds, &mut pal, &mut mats);
            });
        });
        app.world_mut().flush();
        let (ring, pickable) = app
            .world_mut()
            .query_filtered::<(Entity, &Pickable), With<HoverRing>>()
            .single(app.world())
            .expect("HoverRing must exist with Pickable");
        assert_eq!(*pickable, Pickable::IGNORE, "HoverRing must not self-pick");

        let worker_root = app
            .world_mut()
            .spawn((
                LiveSessionWorker {
                    session_id: "sess-child-test".to_owned(),
                    agent: "claude".to_owned(),
                    name: "agents-station".to_owned(),
                    desk_index: 0,
                    status: "work".to_owned(),
                    tool_label: Some("Edit".to_owned()),
                    git_dirty: 0,
                },
                Transform::from_xyz(2.0, 0.0, 3.0),
                GlobalTransform::from_xyz(2.0, 0.0, 3.0),
            ))
            .id();
        let child_a = app.world_mut().spawn(Mesh3d(Handle::default())).id();
        let child_b = app.world_mut().spawn(Mesh3d(Handle::default())).id();
        app.world_mut()
            .entity_mut(worker_root)
            .add_children(&[child_a, child_b]);
        app.world_mut().flush();

        let hit = HitData::new(Entity::PLACEHOLDER, 1.0, None, None);

        app.world_mut().trigger_targets(
            Pointer::new(
                PointerId::Mouse,
                dummy_location(),
                child_a,
                Click {
                    button: PointerButton::Primary,
                    hit: hit.clone(),
                    duration: std::time::Duration::from_millis(40),
                },
            ),
            child_a,
        );
        app.update();
        assert_eq!(app.world().resource::<Events<WorkerSelected>>().len(), 1);

        app.world_mut().trigger_targets(
            Pointer::new(PointerId::Mouse, dummy_location(), child_a, Over { hit: hit.clone() }),
            child_a,
        );
        app.world_mut().trigger_targets(
            Pointer::new(PointerId::Mouse, dummy_location(), child_b, Over { hit: hit.clone() }),
            child_b,
        );
        app.world_mut().trigger_targets(
            Pointer::new(PointerId::Mouse, dummy_location(), child_a, Out { hit: hit.clone() }),
            child_a,
        );
        app.update();
        assert_eq!(*app.world().get::<Visibility>(ring).unwrap(), Visibility::Visible);
        assert!(app.world().resource::<PlaceCardState>().hovered_label.is_some());

        app.world_mut().trigger_targets(
            Pointer::new(PointerId::Mouse, dummy_location(), child_b, Out { hit }),
            child_b,
        );
        app.update();
        assert_eq!(*app.world().get::<Visibility>(ring).unwrap(), Visibility::Hidden);
        assert!(app.world().resource::<PlaceCardState>().hovered_label.is_none());
    }

    #[test]
    fn rapid_hover_across_multi_mesh_props_restores_materials_and_despawns_outline_shells() {
        let mut app = App::new();
        app.insert_resource(PlaceCardState::default())
            .insert_resource(UiInputCapture::default())
            .insert_resource(SfxEngine::new(false))
            .insert_resource(Assets::<Mesh>::default())
            .insert_resource(Assets::<StandardMaterial>::default())
            .insert_resource(Assets::<HoverOutlineMaterial>::default())
            .add_event::<PropActivated>()
            .add_event::<WorkerSelected>();
        register_picking_observers(&mut app);

        let orig_mat_a = app.world_mut().resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial::default());
        let orig_mat_b = app.world_mut().resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial::default());
        let prop_a = app.world_mut().spawn((
            InteractiveProp::new("coffee", "pantry", "Coffee Bar"),
            Mesh3d(Handle::default()),
            MeshMaterial3d(orig_mat_a.clone()),
            Transform::IDENTITY,
            GlobalTransform::IDENTITY,
        )).id();
        let prop_b = app.world_mut().spawn((
            InteractiveProp::new("printer", "lobby", "Printer"),
            Mesh3d(Handle::default()),
            MeshMaterial3d(orig_mat_b.clone()),
            Transform::IDENTITY,
            GlobalTransform::IDENTITY,
        )).id();
        app.world_mut().flush();

        let hit = HitData::new(Entity::PLACEHOLDER, 1.0, None, None);
        app.world_mut().trigger_targets(
            Pointer::new(PointerId::Mouse, dummy_location(), prop_a, Over { hit: hit.clone() }),
            prop_a,
        );
        app.update();
        assert_eq!(app.world_mut().query::<&HoverOutlineShell>().iter(app.world()).count(), 1);
        assert_ne!(app.world().get::<MeshMaterial3d<StandardMaterial>>(prop_a).unwrap().0, orig_mat_a);

        // Rapidly switch hover to prop_b without receiving Out on prop_a first
        app.world_mut().trigger_targets(
            Pointer::new(PointerId::Mouse, dummy_location(), prop_b, Over { hit: hit.clone() }),
            prop_b,
        );
        app.update();
        assert_eq!(app.world().get::<MeshMaterial3d<StandardMaterial>>(prop_a).unwrap().0, orig_mat_a);
        assert_ne!(app.world().get::<MeshMaterial3d<StandardMaterial>>(prop_b).unwrap().0, orig_mat_b);
        assert_eq!(app.world_mut().query::<&HoverOutlineShell>().iter(app.world()).count(), 1);

        // Pointer out on prop_b restores prop_b & leaves 0 outline shells and 0 temp materials
        app.world_mut().trigger_targets(
            Pointer::new(PointerId::Mouse, dummy_location(), prop_b, Out { hit }),
            prop_b,
        );
        app.update();
        assert_eq!(app.world().get::<MeshMaterial3d<StandardMaterial>>(prop_b).unwrap().0, orig_mat_b);
        assert_eq!(app.world_mut().query::<&HoverOutlineShell>().iter(app.world()).count(), 0);
        assert_eq!(app.world().resource::<Assets<StandardMaterial>>().len(), 2);
    }

    #[test]
    fn selection_ring_is_unlit_hdr_and_subagents_are_pickable() {
        let mut app = App::new();
        app.insert_resource(PlaceCardState::default())
            .insert_resource(UiInputCapture::default())
            .insert_resource(SfxEngine::new(false))
            .insert_resource(Assets::<Mesh>::default())
            .insert_resource(Assets::<StandardMaterial>::default())
            .insert_resource(Assets::<HoverOutlineMaterial>::default())
            .add_event::<PropActivated>()
            .add_event::<WorkerSelected>();
        register_picking_observers(&mut app);

        let mut meshes = Assets::<Mesh>::default();
        let mut pal = WorldPalette::new(&mut meshes);
        app.world_mut()
            .resource_scope(|world, mut mats: Mut<Assets<StandardMaterial>>| {
                let mut cmds = world.commands();
                spawn_hover_ring(&mut cmds, &mut pal, &mut mats);
            });
        app.world_mut().flush();

        let sel_ring = app
            .world_mut()
            .query::<&SelectionRing>()
            .single(app.world())
            .expect("SelectionRing spawned");
        let sel_mat = app
            .world()
            .resource::<Assets<StandardMaterial>>()
            .get(&sel_ring.mat)
            .unwrap();
        assert!(sel_mat.unlit, "SelectionRing must be unlit HDR");
        let lin = sel_mat.base_color.to_linear();
        assert!(lin.green > 2.0, "SelectionRing must use HDR green (2.2), got {lin:?}");

        // SubagentWorker must be pickable via on_pointer_over/click
        let sub_ent = app
            .world_mut()
            .spawn((
                crate::people::SubagentWorker {
                    subagent_id: "sub-1".into(),
                    parent_session_id: "sess-1".into(),
                    parent_entity: Entity::PLACEHOLDER,
                    label: "Explore".into(),
                    doing: "grep".into(),
                },
                Transform::from_xyz(1.0, 0.0, 2.0),
                GlobalTransform::from_xyz(1.0, 0.0, 2.0),
            ))
            .id();
        app.world_mut().flush();

        let hit = HitData::new(Entity::PLACEHOLDER, 1.0, None, None);
        app.world_mut().trigger_targets(
            Pointer::new(PointerId::Mouse, dummy_location(), sub_ent, Over { hit }),
            sub_ent,
        );
        app.update();
        assert!(
            app.world()
                .resource::<PlaceCardState>()
                .hovered_label
                .as_deref()
                .is_some_and(|l| l.contains("Explore")),
            "hovering SubagentWorker must resolve hovered_label"
        );
    }

    #[test]
    fn clear_prop_outline_does_not_panic_on_despawned_entity() {
        let mut world = World::new();
        let mut mats = Assets::<StandardMaterial>::default();
        let orig = mats.add(StandardMaterial::default());
        let ent = world.spawn(MeshMaterial3d(orig.clone())).id();
        world.despawn(ent);

        let mut pcs = PlaceCardState::default();
        pcs.boosted_mats.push((ent, orig));
        let mut cmds = world.commands();
        pcs.clear_prop_outline(&mut cmds, Some(&mut mats));
        world.flush();
    }
}
