use super::*;

/// Converts a logical `egui::Rect` into a physical `Viewport` safely clamped within `target_phys`.
/// Returns `None` when the target or resulting stage rect is smaller than 4x4 physical pixels.
pub fn compute_camera_viewport(
    logical: egui::Rect,
    scale_factor: f32,
    target_phys: UVec2,
) -> Option<Viewport> {
    if target_phys.x < 4 || target_phys.y < 4 {
        return None;
    }
    if !scale_factor.is_finite()
        || scale_factor <= 0.0
        || !logical.min.x.is_finite()
        || !logical.min.y.is_finite()
        || !logical.max.x.is_finite()
        || !logical.max.y.is_finite()
    {
        return None;
    }
    let max_x = target_phys.x as f32;
    let max_y = target_phys.y as f32;
    let x0 = (logical.min.x * scale_factor).floor().clamp(0.0, max_x) as u32;
    let y0 = (logical.min.y * scale_factor).floor().clamp(0.0, max_y) as u32;
    let x1 = (logical.max.x * scale_factor).ceil().clamp(0.0, max_x) as u32;
    let y1 = (logical.max.y * scale_factor).ceil().clamp(0.0, max_y) as u32;
    let w = x1.saturating_sub(x0);
    let h = y1.saturating_sub(y0);
    if w < 4 || h < 4 {
        return None;
    }
    Some(Viewport {
        physical_position: UVec2::new(x0, y0),
        physical_size: UVec2::new(w, h),
        ..default()
    })
}


pub(crate) fn is_night_for_hour(hour: u32) -> bool {
    !(6..18).contains(&hour)
}

pub(crate) fn fp_prop_i18n_key(prop_id: &str, prop_place: &str) -> &'static str {
    match prop_id {
        "cat" => "fp.petCat",
        "whiteboard" => "places.chip.board",
        "printer" => "places.chip.printer",
        "tv" | "dev-servers" => "places.chip.server",
        "duty-board" => "places.chip.dining",
        _ => match prop_place {
            "pantry" | "coffee" => "places.chip.dining",
            "server" => "places.chip.server",
            "lounge" => "places.chip.lounge",
            "meeting" => "places.chip.meeting",
            "library" => "places.chip.library",
            "director" => "places.chip.director",
            "deploy" => "places.chip.deploy",
            "board" => "places.chip.board",
            "printer" => "places.chip.printer",
            "door" => "places.chip.lobby",
            "wc" => "places.chip.wc",
            "window" => "places.chip.window",
            _ => "places.chip.desks",
        },
    }
}

pub(crate) fn fp_prompt_to_label(
    prompt: &station_3d::FirstPersonPrompt,
    i18n: &I18nStore,
) -> String {
    use station_3d::{FirstPersonController, FirstPersonPrompt};
    match prompt {
        FirstPersonPrompt::LiftToStreet { stairs } => {
            i18n.tr(if *stairs { "fp.toStreetStairs" } else { "fp.toStreet" })
        }
        FirstPersonPrompt::LiftToOffice => i18n.tr("fp.toOffice"),
        FirstPersonPrompt::ShopTake {
            item_id, price_k, ..
        } => {
            let item = i18n.tr(&format!("fp.items.{item_id}"));
            let price = FirstPersonController::format_vnd(*price_k);
            i18n.tr_vars("fp.take", &[("item", &item), ("price", &price)])
        }
        FirstPersonPrompt::ShopPay {
            default_item_id,
            default_price_k,
            basket_count,
            basket_total_k,
            ..
        } => {
            if *basket_count > 0 {
                let total = FirstPersonController::format_vnd(*basket_total_k);
                let n = basket_count.to_string();
                let key = if *basket_count == 1 { "fp.pay.one" } else { "fp.pay.other" };
                i18n.tr_vars(key, &[("n", &n), ("total", &total)])
            } else {
                let item = i18n.tr(&format!("fp.items.{default_item_id}"));
                let price = FirstPersonController::format_vnd(*default_price_k);
                i18n.tr_vars("fp.order", &[("item", &item), ("price", &price)])
            }
        }
        FirstPersonPrompt::ShopSit { is_stool, .. } => {
            i18n.tr(if *is_stool { "fp.sitStool" } else { "fp.sit" })
        }
        FirstPersonPrompt::ShopClosed {
            shop_name,
            opens_at,
        } => i18n.tr_vars("fp.closed", &[("shop", shop_name), ("at", opens_at)]),
        FirstPersonPrompt::BilliardsPlay => i18n.tr("props.billiards.name"),
        FirstPersonPrompt::TvGamesPlay => i18n.tr("props.gametv.name"),
        FirstPersonPrompt::OfficeProp { id, place } => i18n.tr(fp_prop_i18n_key(id, place)),
        FirstPersonPrompt::OfficeWorker { name, asleep, .. } => {
            let key = if *asleep { "fp.wake" } else { "fp.watch" };
            i18n.tr_vars(key, &[("name", name)])
        }
    }
}

pub(super) fn place_title_i18n_key(place_id: &str) -> &'static str {
    match place_id {
        "meeting" => "places.meeting.title",
        "coffee" | "pantry" => "places.coffee.title",
        "lounge" => "places.lounge.title",
        "deploy" => "places.deploy.title",
        "library" => "places.library.title",
        "director" => "places.director.title",
        "printer" => "places.printer.title",
        "door" => "places.door.title",
        "wc" => "places.wc.title",
        "window" => "places.window.title",
        _ => "places.desks.title",
    }
}

pub(super) fn zone_specs_for_layout(spec: &LayoutSpec) -> Vec<(&'static str, IconKind, &'static str, Vec3)> {
    if spec.layout.is_pro() {
        vec![
            ("director", IconKind::Home, "places.chip.director", Vec3::new(-5.4, 2.7, -6.2)),
            ("meeting", IconKind::Users, "places.chip.meeting", Vec3::new(0.2, 2.7, -5.6)),
            ("library", IconKind::Book, "places.chip.libraryPro", Vec3::new(5.8, 2.85, -6.6)),
            ("window", IconKind::Globe, "places.chip.window", Vec3::new(2.5, 3.4, -7.85)),
            ("coffee", IconKind::Coffee, "places.chip.dining", Vec3::new(11.3, 1.4, -3.0)),
            ("lounge", IconKind::Sparkle, "places.chip.lounge", Vec3::new(11.2, 1.3, 6.2)),
            (
                "deploy",
                IconKind::Rocket,
                "places.chip.deploy",
                Vec3::new(spec.rocket[0], 0.16, spec.rocket[1] + 0.7),
            ),
            ("server", IconKind::Server, "places.chip.serverPro", Vec3::new(-5.8, 2.75, -1.0)),
            ("door", IconKind::Door, "places.chip.lobby", Vec3::new(-7.0, 3.2, spec.door_z)),
            ("wc", IconKind::Door, "places.chip.wc", Vec3::new(-5.8, 2.1, 7.2)),
            (
                "board",
                IconKind::List,
                "places.chip.board",
                Vec3::new(-3.4, 3.15, spec.board[2]),
            ),
        ]
    } else {
        vec![
            ("library", IconKind::Book, "places.chip.library", Vec3::new(-5.2, 2.8, -5.3)),
            ("window", IconKind::Globe, "places.chip.window", Vec3::new(0.9, 3.66, -5.86)),
            ("server", IconKind::Server, "places.chip.server", Vec3::new(5.5, 2.58, -5.08)),
            ("deploy", IconKind::Rocket, "places.chip.deploy", Vec3::new(7.25, 0.16, -2.9)),
            ("board", IconKind::List, "places.chip.board", Vec3::new(-7.86, 3.4, -2.6)),
            ("door", IconKind::Door, "places.chip.door", Vec3::new(-7.86, 2.86, spec.door_z)),
            ("coffee", IconKind::Coffee, "places.chip.coffee", Vec3::new(-5.55, 1.02, 5.74)),
            ("meeting", IconKind::Users, "places.chip.meeting", Vec3::new(5.2, 0.9, 2.4)),
        ]
    }
}

pub(super) fn place_world_anchor(spec: &LayoutSpec, place_id: &str) -> Vec3 {
    if let Some((_, _, _, pos)) = zone_specs_for_layout(spec)
        .into_iter()
        .find(|(id, _, _, _)| *id == place_id)
    {
        return pos;
    }
    match place_id {
        "printer" => Vec3::new(spec.prn[0], 1.1, spec.prn[1]),
        "desks" => spec
            .desks
            .first()
            .map(|d| Vec3::new(d.x, 1.0, d.z))
            .unwrap_or(spec.home),
        _ => spec.home,
    }
}

pub(super) fn zone_live_subtitle(place_id: &str, ui: &UiState, i18n: &I18nStore) -> Option<String> {
    match place_id {
        "coffee" | "lounge" => {
            let n = ui.resting_count();
            (n > 0).then(|| i18n.tr_count("places.live.resting", n))
        }
        "meeting" => {
            let n: usize = ui.sessions.iter().map(|s| s.subagents.len()).sum();
            (n > 0).then(|| i18n.tr_count("places.live.subagents", n))
        }
        "server" => {
            if ui.sys.mem_total_gb > 0.0 {
                let pct = ((ui.sys.mem_used_gb / ui.sys.mem_total_gb) * 100.0).round() as u32;
                Some(format!("RAM {pct}%"))
            } else {
                None
            }
        }
        "library" => {
            let n = ui
                .sessions
                .iter()
                .filter(|s| s.status == "work" && matches!(s.tool_kind.as_deref(), Some("read" | "grep" | "glob")))
                .count();
            (n > 0).then(|| i18n.tr_count("places.live.reading", n))
        }
        "board" => {
            let n = ui.sessions.iter().filter(|s| s.status != "rest").count();
            (n > 0).then(|| i18n.tr_count("places.live.tasks", n))
        }
        _ => None,
    }
}

pub(super) fn tool_icon_kind(tool_kind: Option<&str>) -> IconKind {
    match tool_kind.unwrap_or("") {
        "edit" | "write" | "patch" => IconKind::Pencil,
        "read" | "grep" | "glob" => IconKind::File,
        "web" | "fetch" | "browse" => IconKind::Globe,
        "agent" | "subagent" => IconKind::Users,
        _ => IconKind::Terminal,
    }
}

pub struct PlaceCardModel {
    pub kind_key: String,
    pub info: PlaceCardInfo,
}

pub fn build_place_card_model(place_id: &str, ui: &UiState) -> PlaceCardModel {
    let i18n = I18nStore::default();
    build_place_card_model_with_i18n(place_id, ui, &i18n)
}

pub(super) fn build_place_card_model_with_i18n(
    place_id: &str,
    ui: &UiState,
    i18n: &I18nStore,
) -> PlaceCardModel {
    let (kind_key, info) = match place_id {
        "meeting" => {
            let mut rows = Vec::new();
            for s in &ui.sessions {
                for sub in &s.subagents {
                    rows.push(PlaceCardRow {
                        title: sub.label.clone(),
                        subtitle: sub.doing.clone(),
                        session_id: Some(s.id.clone()),
                        accent_tone: Some("blue".to_owned()),
                    });
                }
            }
            (
                "meeting",
                PlaceCardInfo {
                    place_id: place_id.to_owned(),
                    icon: IconKind::Users,
                    title: i18n.tr("places.meeting.title"),
                    subtitle: i18n.tr("places.meeting.sub"),
                    rows,
                    empty_text: i18n.tr("places.meeting.empty"),
                    footer_note: None,
                    actions: vec![PlaceCardAction {
                        id: "focus_meeting".to_owned(),
                        label: i18n.tr("ui.cameraToolbar.meeting"),
                        primary: true,
                    }],
                    screen_anchor: None,
                },
            )
        }
        "coffee" => {
            let rows = ui
                .sessions
                .iter()
                .filter(|s| s.status == "rest")
                .map(|s| PlaceCardRow {
                    title: s.project.clone(),
                    subtitle: if s.last_prompt.is_empty() {
                        i18n.tr("places.coffee.noPrompt")
                    } else {
                        s.last_prompt.clone()
                    },
                    session_id: Some(s.id.clone()),
                    accent_tone: Some("amber".to_owned()),
                })
                .collect();
            (
                "coffee",
                PlaceCardInfo {
                    place_id: place_id.to_owned(),
                    icon: IconKind::Coffee,
                    title: i18n.tr("places.coffee.title"),
                    subtitle: i18n.tr("places.coffee.sub"),
                    rows,
                    empty_text: i18n.tr("places.coffee.empty"),
                    footer_note: Some(i18n.tr("places.coffee.hint")),
                    actions: vec![PlaceCardAction {
                        id: "brew".to_owned(),
                        label: i18n.tr("places.coffee.brew"),
                        primary: true,
                    }],
                    screen_anchor: None,
                },
            )
        }
        "lounge" => {
            let rows = ui
                .sessions
                .iter()
                .filter(|s| s.status == "rest")
                .map(|s| PlaceCardRow {
                    title: s.project.clone(),
                    subtitle: s.model.clone(),
                    session_id: Some(s.id.clone()),
                    accent_tone: Some("green".to_owned()),
                })
                .collect();
            (
                "lounge",
                PlaceCardInfo {
                    place_id: place_id.to_owned(),
                    icon: IconKind::Sparkle,
                    title: i18n.tr("places.lounge.title"),
                    subtitle: i18n.tr("places.lounge.sub"),
                    rows,
                    empty_text: i18n.tr("places.lounge.empty"),
                    footer_note: None,
                    actions: vec![
                        PlaceCardAction {
                            id: "cat".to_owned(),
                            label: i18n.tr("places.lounge.cat"),
                            primary: false,
                        },
                        PlaceCardAction {
                            id: "rocket".to_owned(),
                            label: i18n.tr("places.lounge.rocket"),
                            primary: true,
                        },
                    ],
                    screen_anchor: None,
                },
            )
        }
        "deploy" => (
            "deploy",
            PlaceCardInfo {
                place_id: place_id.to_owned(),
                icon: IconKind::Rocket,
                title: i18n.tr("places.deploy.title"),
                subtitle: i18n.tr("places.deploy.sub"),
                rows: ui
                    .sessions
                    .iter()
                    .map(|s| PlaceCardRow {
                        title: s.project.clone(),
                        subtitle: s.tool.clone().unwrap_or_else(|| s.model.clone()),
                        session_id: Some(s.id.clone()),
                        accent_tone: Some(if s.status == "work" { "green" } else { "amber" }.to_owned()),
                    })
                    .collect(),
                empty_text: i18n.tr("places.deploy.empty"),
                footer_note: None,
                actions: vec![PlaceCardAction {
                    id: "test_launch".to_owned(),
                    label: i18n.tr("places.deploy.test"),
                    primary: true,
                }],
                screen_anchor: None,
            },
        ),
        "library" => (
            "library",
            PlaceCardInfo {
                place_id: place_id.to_owned(),
                icon: IconKind::Book,
                title: i18n.tr("places.library.title"),
                subtitle: i18n.tr("places.library.sub"),
                rows: ui
                    .sessions
                    .iter()
                    .filter(|s| matches!(s.tool_kind.as_deref(), Some("read" | "grep" | "glob")))
                    .map(|s| PlaceCardRow {
                        title: s.project.clone(),
                        subtitle: s.tool.clone().unwrap_or_default(),
                        session_id: Some(s.id.clone()),
                        accent_tone: Some("blue".to_owned()),
                    })
                    .collect(),
                empty_text: i18n.tr("places.library.empty"),
                footer_note: Some(i18n.tr_count("places.library.today", ui.kpi_reads as usize)),
                actions: Vec::new(),
                screen_anchor: None,
            },
        ),
        "director" => (
            "director",
            PlaceCardInfo {
                place_id: place_id.to_owned(),
                icon: IconKind::Home,
                title: i18n.tr("places.director.title"),
                subtitle: i18n.tr("places.director.sub"),
                rows: ui
                    .sessions
                    .iter()
                    .filter(|s| !s.last_prompt.is_empty())
                    .map(|s| PlaceCardRow {
                        title: s.project.clone(),
                        subtitle: s.last_prompt.clone(),
                        session_id: Some(s.id.clone()),
                        accent_tone: Some("green".to_owned()),
                    })
                    .collect(),
                empty_text: i18n.tr("places.director.empty"),
                footer_note: None,
                actions: Vec::new(),
                screen_anchor: None,
            },
        ),
        "window" => {
            let mut rows: Vec<PlaceCardRow> = ui
                .sessions
                .iter()
                .filter(|s| matches!(s.tool_kind.as_deref(), Some("web" | "fetch" | "browse" | "mcp")))
                .map(|s| PlaceCardRow {
                    title: s.project.clone(),
                    subtitle: s.tool.clone().unwrap_or_default(),
                    session_id: Some(s.id.clone()),
                    accent_tone: Some("blue".to_owned()),
                })
                .collect();
            for f in ui.feed.iter().rev().filter(|e| e.kind == "web").take(6) {
                rows.push(PlaceCardRow {
                    title: f.message.clone(),
                    subtitle: format!("{} · {}", f.agent, f.ts_label),
                    session_id: None,
                    accent_tone: Some("blue".to_owned()),
                });
            }
            let web_cnt = rows.len();
            (
                "window",
                PlaceCardInfo {
                    place_id: place_id.to_owned(),
                    icon: IconKind::Globe,
                    title: i18n.tr("places.window.title"),
                    subtitle: i18n.tr("places.window.sub"),
                    rows,
                    empty_text: i18n.tr("places.window.empty"),
                    footer_note: Some(i18n.tr_count("places.window.today", web_cnt)),
                    actions: Vec::new(),
                    screen_anchor: None,
                },
            )
        }
        "door" => {
            let is_lift = ui.layout.is_pro();
            let rows: Vec<PlaceCardRow> = ui
                .feed
                .iter()
                .rev()
                .filter(|e| e.kind == "info")
                .take(8)
                .map(|e| PlaceCardRow {
                    title: e.message.clone(),
                    subtitle: format!("{} · {}", e.agent, e.ts_label),
                    session_id: None,
                    accent_tone: Some("green".to_owned()),
                })
                .collect();
            (
                "door",
                PlaceCardInfo {
                    place_id: place_id.to_owned(),
                    icon: IconKind::Door,
                    title: i18n.tr(if is_lift { "places.door.titleLift" } else { "places.door.title" }),
                    subtitle: i18n.tr(if is_lift { "places.door.subLift" } else { "places.door.sub" }),
                    rows,
                    empty_text: i18n.tr("places.door.empty"),
                    footer_note: Some(i18n.tr_count("places.door.open", ui.sessions.len())),
                    actions: Vec::new(),
                    screen_anchor: None,
                },
            )
        }
        "printer" => {
            let rows: Vec<PlaceCardRow> = ui
                .sessions
                .iter()
                .filter(|s| s.status == "rest" && !s.last_prompt.is_empty())
                .map(|s| PlaceCardRow {
                    title: s.last_prompt.clone(),
                    subtitle: s.project.clone(),
                    session_id: Some(s.id.clone()),
                    accent_tone: Some("green".to_owned()),
                })
                .collect();
            (
                "printer",
                PlaceCardInfo {
                    place_id: place_id.to_owned(),
                    icon: IconKind::File,
                    title: i18n.tr("places.printer.title"),
                    subtitle: i18n.tr("places.printer.sub"),
                    rows,
                    empty_text: i18n.tr("places.printer.empty"),
                    footer_note: Some(i18n.tr("places.printer.hint")),
                    actions: vec![PlaceCardAction {
                        id: "reprint".to_owned(),
                        label: i18n.tr("places.printer.reprint"),
                        primary: false,
                    }],
                    screen_anchor: None,
                },
            )
        }
        "wc" => (
            "wc",
            PlaceCardInfo {
                place_id: place_id.to_owned(),
                icon: IconKind::Door,
                title: i18n.tr("places.wc.title"),
                subtitle: i18n.tr("places.wc.sub"),
                rows: Vec::new(),
                empty_text: i18n.tr("places.wc.empty"),
                footer_note: None,
                actions: Vec::new(),
                screen_anchor: None,
            },
        ),
        _ => (
            "desks",
            PlaceCardInfo {
                place_id: place_id.to_owned(),
                icon: IconKind::Monitor,
                title: i18n.tr("places.desks.title"),
                subtitle: i18n.tr("places.desks.sub"),
                rows: ui
                    .sessions
                    .iter()
                    .map(|s| PlaceCardRow {
                        title: i18n.tr_vars(
                            "places.desks.row",
                            &[("n", &(s.desk + 1).to_string()), ("name", &s.project)],
                        ),
                        subtitle: s.tool.clone().unwrap_or_else(|| s.model.clone()),
                        session_id: Some(s.id.clone()),
                        accent_tone: Some(
                            match s.status.as_str() {
                                "work" => "green",
                                "wait" => "amber",
                                _ => "blue",
                            }
                            .to_owned(),
                        ),
                    })
                    .collect(),
                empty_text: i18n.tr("places.desks.empty"),
                footer_note: Some(i18n.tr_count("places.desks.edits", ui.kpi_edits as usize)),
                actions: vec![PlaceCardAction {
                    id: "focus_desks".to_owned(),
                    label: i18n.tr("ui.cameraToolbar.desks"),
                    primary: true,
                }],
                screen_anchor: None,
            },
        ),
    };
    PlaceCardModel {
        kind_key: kind_key.to_owned(),
        info,
    }
}

pub(super) fn build_place_card_info(place_id: &str, ui: &UiState, i18n: &I18nStore) -> PlaceCardInfo {
    build_place_card_model_with_i18n(place_id, ui, i18n).info
}

/// Projects 3D worker tags, speech bubbles, permission alerts, subagents, and zone chips through
/// `Camera::world_to_viewport` into `UiState::projected_labels`, culling behind-camera points.
#[allow(clippy::too_many_arguments)]
pub fn project_stage_labels_to_ui(
    stage_viewport: Res<StageViewportRect>,
    i18n: Res<I18nStore>,
    mut ui: ResMut<UiState>,
    rig: Option<Res<station_3d::camera::CameraRig>>,
    mut fp_ctrl: Option<ResMut<station_3d::FirstPersonController>>,
    place_state: Option<Res<station_3d::interact::PlaceCardState>>,
    cams: Query<(&Camera, &GlobalTransform), With<station_3d::camera::MainOfficeCamera>>,
    live_workers: Query<(&station_3d::people::LiveSessionWorker, &GlobalTransform)>,
    props_q: Query<(&station_3d::interact::InteractiveProp, &GlobalTransform)>,
) {
    if let Some(rig) = rig.as_deref() {
        ui.camera_zoom_pct = rig.zoom_pct();
        ui.first_person = rig.first_person;
        ui.camera_preset = rig.active_preset;

        if let Some(fp) = fp_ctrl.as_deref_mut() {
            ui.fp_fade_alpha = fp.fade_alpha;
            for toast in fp.pending_toasts.drain(..) {
                let resolved_vars: Vec<(&str, String)> = toast
                    .vars
                    .iter()
                    .map(|(k, v)| {
                        let val = if v.starts_with("fp.items.") {
                            i18n.tr(v)
                        } else {
                            v.clone()
                        };
                        (*k, val)
                    })
                    .collect();
                let borrowed: Vec<(&str, &str)> = resolved_vars
                    .iter()
                    .map(|(k, v)| (*k, v.as_str()))
                    .collect();
                let body = if borrowed.is_empty() {
                    i18n.tr(toast.i18n_key)
                } else {
                    i18n.tr_vars(toast.i18n_key, &borrowed)
                };
                ui.push_toast(i18n.tr("ui.firstPersonHud.title"), body);
            }

            if rig.first_person {
                ui.fp_near_label = fp
                    .near_prompt
                    .as_ref()
                    .map(|p| fp_prompt_to_label(p, &i18n));
                ui.fp_billiards = match fp.activity {
                    station_3d::FirstPersonActivity::PlayingBilliards {
                        power, potted, ..
                    } => {
                        let n_s = potted.to_string();
                        let left_s = 15u32.saturating_sub(potted).to_string();
                        Some(BilliardsHudState {
                            score_label: i18n.tr_vars(
                                "fp.bil.soloScore",
                                &[("n", &n_s), ("left", &left_s)],
                            ),
                            turn_label: i18n.tr("fp.bil.yourTurn"),
                            power,
                        })
                    }
                    _ => None,
                };
            } else {
                ui.fp_near_label = None;
                ui.fp_billiards = None;
                ui.fp_fade_alpha = 0.0;
            }
        } else if rig.first_person {
            let mut nearest: Option<(f32, String)> = None;
            for (prop, gtf) in &props_q {
                let d = rig.fp_pos.distance(gtf.translation());
                if d < 3.2 && nearest.as_ref().is_none_or(|(best, _)| d < *best) {
                    let key = fp_prop_i18n_key(prop.id, prop.place);
                    nearest = Some((d, i18n.tr(key)));
                }
            }
            for (w, gtf) in &live_workers {
                let d = rig.fp_pos.distance(gtf.translation());
                if d < 3.0 && nearest.as_ref().is_none_or(|(best, _)| d < *best) {
                    let key = if w.status == "rest" { "fp.wake" } else { "fp.watch" };
                    nearest = Some((d, i18n.tr_vars(key, &[("name", &w.name)])));
                }
            }
            ui.fp_near_label = nearest.map(|(_, label)| label);
            ui.fp_fade_alpha = 0.0;
        } else {
            ui.fp_near_label = None;
            ui.fp_billiards = None;
            ui.fp_fade_alpha = 0.0;
        }
    } else {
        ui.first_person = false;
        ui.fp_near_label = None;
        ui.fp_billiards = None;
        ui.fp_fade_alpha = 0.0;
    }

    let Some(stage_rect) = stage_viewport.0 else {
        ui.projected_labels.clear();
        ui.hovered_prop_tip = None;
        return;
    };
    let Ok((cam, cam_tf)) = cams.single() else {
        ui.projected_labels.clear();
        ui.hovered_prop_tip = None;
        return;
    };

    let spec = LayoutSpec::for_layout(ui.layout);
    let mut live_positions: HashMap<&str, Vec3> = HashMap::new();
    for (w, gtf) in &live_workers {
        live_positions.insert(w.session_id.as_str(), gtf.translation());
    }

    let mut labels = Vec::with_capacity(ui.sessions.len() * 2 + 12);

    // 1. Workers, speech bubbles, permission badges, and meeting-room subagents
    for s in &ui.sessions {
        let base_pos = live_positions.get(s.id.as_str()).copied().or_else(|| {
            spec.desks.get(s.desk).map(|desk| {
                let rot = Quat::from_rotation_y(desk.ry);
                Vec3::new(desk.x, 0.0, desk.z) + rot * Vec3::new(0.0, 0.0, -0.62)
            })
        });
        let Some(anchor) = base_pos else {
            continue;
        };

        let head_world = anchor + Vec3::Y * 1.95;
        if let Some((screen_pos, depth)) = project_world_to_stage(head_world, cam, cam_tf, stage_rect)
        {
            let tag_id = format!("worker:{}", s.id);
            let is_hot = ui.hovered_label_id.as_deref() == Some(tag_id.as_str())
                || ui.selected_session.as_deref() == Some(s.id.as_str());
            let perm = ui.pending_perms.iter().find(|p| p.session_id == s.id);

            // Hide resting worker tags unless hovered/selected or holding a pending alert (my-office parity).
            if s.status == "rest" && !is_hot && perm.is_none() {
                continue;
            }

            let lost_srv = ui.mac_drawer.dev_servers.iter().find(|d| {
                !d.dir.is_empty() && !s.dir.is_empty() && s.dir.eq_ignore_ascii_case(&d.dir)
            });
            let tag_text = s.project.clone();
            let tag_sub = lost_srv
                .and_then(|d| d.ports.first().copied())
                .map(|port| format!(":{port}"));
            let tag_size =
                estimate_label_size(ProjectedLabelKind::WorkerTag, &tag_text, tag_sub.as_deref());
            let tag_status = if s.status == "err" {
                "lost".to_owned()
            } else {
                s.status.clone()
            };

            labels.push(ProjectedLabel {
                id: tag_id,
                kind: ProjectedLabelKind::WorkerTag,
                priority: if is_hot {
                    LabelPriority::Hovered
                } else {
                    LabelPriority::WorkingSession
                },
                screen_pos,
                depth,
                behind_camera: false,
                size: tag_size,
                text: tag_text,
                subtitle: tag_sub,
                accent: accent_for_status(&tag_status),
                status: Some(tag_status),
                session_id: Some(s.id.clone()),
                place_id: None,
                icon: None,
            });

            if let Some(p) = perm {
                let p_text = format!("{} · {}", i18n.tr("station.approval"), p.tool);
                let p_size =
                    estimate_label_size(ProjectedLabelKind::PermissionBadge, &p_text, None);
                let p_accent = if p.kind == "denied" { RED } else { AMBER };
                let min_badge_y = stage_rect.top() + 22.0;
                let max_badge_y = (stage_rect.bottom() - 82.0).max(min_badge_y);
                let badge_y = (screen_pos.y - 32.0).clamp(min_badge_y, max_badge_y);
                labels.push(ProjectedLabel {
                    id: format!("perm:{}", p.id),
                    kind: ProjectedLabelKind::PermissionBadge,
                    priority: LabelPriority::Permission,
                    screen_pos: egui::pos2(screen_pos.x, badge_y),
                    depth: (depth - 0.1).max(0.0),
                    behind_camera: false,
                    size: p_size,
                    text: p_text,
                    subtitle: None,
                    accent: p_accent,
                    status: Some("wait".to_owned()),
                    session_id: Some(s.id.clone()),
                    place_id: None,
                    icon: Some(IconKind::Alert),
                });
            } else if s.status == "work"
                && let Some(tool) = s.tool.as_deref().filter(|t| !t.is_empty())
            {
                let short: String = tool.chars().take(30).collect();
                let b_size = estimate_label_size(ProjectedLabelKind::SpeechBubble, &short, None);
                labels.push(ProjectedLabel {
                    id: format!("bubble:{}", s.id),
                    kind: ProjectedLabelKind::SpeechBubble,
                    priority: LabelPriority::WorkingSession,
                    screen_pos: egui::pos2(screen_pos.x, screen_pos.y - 34.0),
                    depth,
                    behind_camera: false,
                    size: b_size,
                    text: short,
                    subtitle: None,
                    accent: GREEN,
                    status: Some("work".to_owned()),
                    session_id: Some(s.id.clone()),
                    place_id: None,
                    icon: Some(tool_icon_kind(s.tool_kind.as_deref())),
                });
            }
        }

        // Subagents seated around the meeting room table
        for (sub_idx, sub) in s.subagents.iter().enumerate() {
            let sub_world = Vec3::new(
                spec.meet[0] + (sub_idx as f32 - 0.5) * 0.9,
                1.65,
                spec.meet[1] + 0.4,
            );
            if let Some((screen_pos, depth)) =
                project_world_to_stage(sub_world, cam, cam_tf, stage_rect)
            {
                let sz = estimate_label_size(ProjectedLabelKind::SubagentTag, &sub.label, None);
                labels.push(ProjectedLabel {
                    id: format!("sub:{}", sub.id),
                    kind: ProjectedLabelKind::SubagentTag,
                    priority: LabelPriority::Subagent,
                    screen_pos,
                    depth,
                    behind_camera: false,
                    size: sz,
                    text: sub.label.clone(),
                    subtitle: None,
                    accent: BLUE,
                    status: Some("sub".to_owned()),
                    session_id: Some(s.id.clone()),
                    place_id: None,
                    icon: None,
                });
            }
        }
    }

    // 2. Office zone chips
    for (place_id, icon, i18n_key, world_pos) in zone_specs_for_layout(&spec) {
        let Some((screen_pos, depth)) = project_world_to_stage(world_pos, cam, cam_tf, stage_rect)
        else {
            continue;
        };
        let label_id = format!("zone:{place_id}");
        let is_open = ui
            .active_place_card
            .as_ref()
            .is_some_and(|c| c.place_id == place_id);
        let is_hot = is_open || ui.hovered_label_id.as_deref() == Some(label_id.as_str());
        let text = i18n.tr(i18n_key);
        let live = zone_live_subtitle(place_id, &ui, &i18n);
        let sz = estimate_label_size(ProjectedLabelKind::ZoneChip, &text, live.as_deref());
        labels.push(ProjectedLabel {
            id: label_id,
            kind: ProjectedLabelKind::ZoneChip,
            priority: if is_hot {
                LabelPriority::Hovered
            } else {
                LabelPriority::ZoneChip
            },
            screen_pos,
            depth,
            behind_camera: false,
            size: sz,
            text,
            subtitle: live,
            accent: ACCENT,
            status: None,
            session_id: None,
            place_id: Some(place_id.to_owned()),
            icon: Some(icon),
        });
    }

    ui.projected_labels = labels;
    ui.hovered_prop_tip = place_state.as_deref().and_then(|ps| {
        match (&ps.hovered_label, ps.hovered_prop_pos) {
            (Some(lbl), Some(pos)) => {
                project_world_to_stage(pos + Vec3::Y * 0.85, cam, cam_tf, stage_rect)
                    .map(|(p, _)| (lbl.clone(), p))
            }
            _ => None,
        }
    });
    if let Some(ref mut card) = ui.active_place_card
        && card.screen_anchor.is_none()
    {
        let anchor_world = place_world_anchor(&spec, &card.place_id);
        card.screen_anchor =
            project_world_to_stage(anchor_world, cam, cam_tf, stage_rect).map(|(p, _)| p);
    }
}

/// Synchronizes the main 3D office camera viewport to the central stage rect reported by `station-ui`.
pub fn sync_camera_viewport_to_stage(
    stage_rect: Res<StageViewportRect>,
    windows: Query<&Window>,
    mut cams: Query<&mut Camera, With<station_3d::camera::MainOfficeCamera>>,
) {
    let win = windows.iter().next();
    for mut cam in &mut cams {
        let (scale, target_phys) = match &cam.target {
            RenderTarget::Image(_) => match cam.physical_target_size() {
                Some(sz) => (1.0_f32, sz),
                None => {
                    cam.is_active = false;
                    continue;
                }
            },
            _ => match win {
                Some(w) => (
                    w.scale_factor(),
                    UVec2::new(w.physical_width(), w.physical_height()),
                ),
                None => match cam.physical_target_size() {
                    Some(sz) => (1.0_f32, sz),
                    None => {
                        cam.is_active = false;
                        continue;
                    }
                },
            },
        };

        if target_phys.x < 4 || target_phys.y < 4 {
            cam.is_active = false;
            continue;
        }

        match stage_rect.0 {
            Some(rect) => match compute_camera_viewport(rect, scale, target_phys) {
                Some(vp) => {
                    cam.viewport = Some(vp);
                    cam.is_active = true;
                }
                None => {
                    cam.is_active = false;
                }
            },
            None => {
                cam.viewport = None;
                cam.is_active = true;
            }
        }
    }
}


pub(super) fn handle_picking_events(
    mut ui: ResMut<UiState>,
    i18n: Res<I18nStore>,
    mut rig: Option<ResMut<station_3d::camera::CameraRig>>,
    live_workers: Query<(Entity, &station_3d::people::LiveSessionWorker)>,
    mut worker_ev: EventReader<station_3d::WorkerSelected>,
    mut prop_ev: EventReader<station_3d::interact::PropActivated>,
    mut fp_cursor: bevy::prelude::Local<'_, bevy::ecs::event::EventCursor<station_3d::FirstPersonActionEvent>>,
    fp_events: Option<Res<Events<station_3d::FirstPersonActionEvent>>>,
) {
    for ev in worker_ev.read() {
        ui.selected_session = Some(ev.session_id.clone());
        ui.active_drawer = ActiveDrawer::Session;
        if let Some(rig_mut) = rig.as_deref_mut() {
            rig_mut.state.follow_worker = live_workers
                .iter()
                .find(|(_, w)| w.session_id == ev.session_id)
                .map(|(ent, _)| ent);
        }
    }
    for ev in prop_ev.read() {
        match ev.id {
            "whiteboard" => ui.active_drawer = ActiveDrawer::Whiteboard,
            "tv" | "dev-servers" => ui.active_drawer = ActiveDrawer::System,
            _ => {
                ui.active_place_card = Some(build_place_card_info(ev.place, &ui, &i18n));
            }
        }
    }
    if let Some(ev_res) = fp_events.as_deref() {
        for ev in fp_cursor.read(ev_res) {
            match ev {
                station_3d::FirstPersonActionEvent::SelectWorker { session_id } => {
                    ui.selected_session = Some(session_id.clone());
                    ui.active_drawer = ActiveDrawer::Session;
                    if let Some(rig_mut) = rig.as_deref_mut() {
                        rig_mut.state.follow_worker = live_workers
                            .iter()
                            .find(|(_, w)| w.session_id == *session_id)
                            .map(|(ent, _)| ent);
                    }
                }
                station_3d::FirstPersonActionEvent::WakeWorker { session_id } => {
                    ui.selected_session = Some(session_id.clone());
                    ui.active_drawer = ActiveDrawer::Session;
                    ui.push_toast(i18n.tr("ui.firstPersonHud.title"), session_id.clone());
                }
                station_3d::FirstPersonActionEvent::ActivateProp { id, .. } => {
                    match *id {
                        "whiteboard" => ui.active_drawer = ActiveDrawer::Whiteboard,
                        "tv" | "dev-servers" => ui.active_drawer = ActiveDrawer::System,
                        _ => {}
                    }
                }
                station_3d::FirstPersonActionEvent::StreetVendorBuy {
                    shop_name,
                    total_k,
                    ..
                } => {
                    ui.push_toast(
                        (*shop_name).to_owned(),
                        station_3d::FirstPersonController::format_vnd(*total_k),
                    );
                }
            }
        }
    }
}

