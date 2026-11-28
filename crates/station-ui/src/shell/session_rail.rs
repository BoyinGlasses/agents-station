use crate::i18n::I18nStore;
use crate::icons::{self, IconKind};
use crate::shell::ShellLayout;
use crate::state::{ActiveDrawer, SessionCard, UiState};
use crate::theme::{
    AMBER, BLUE, CARD, CARD_2, CARD_3, FAINT, GREEN, INK, LINE, LINE_2, MUTED, RED, SIDE,
    heading_bold,
};
use bevy_egui::egui::{
    self, Align, Color32, CornerRadius, FontFamily, FontId, Margin, Rect, RichText, Sense, Shape,
    Stroke, StrokeKind, pos2, vec2,
};

const ACCENT_SOFT: Color32 = Color32::from_rgba_premultiplied(0x1F, 0x12, 0x0C, 33);
const ACCENT_LINE: Color32 = Color32::from_rgba_premultiplied(0x90, 0x53, 0x39, 153);
const GREEN_SOFT: Color32 = Color32::from_rgba_premultiplied(0x0B, 0x26, 0x17, 28);
const GREEN_INK: Color32 = Color32::from_rgb(0x8F, 0xED, 0xB8);
const AMBER_SOFT: Color32 = Color32::from_rgba_premultiplied(0x2E, 0x22, 0x0D, 31);
const RED_SOFT: Color32 = Color32::from_rgba_premultiplied(0x31, 0x12, 0x12, 36);
const WORK_DOING: Color32 = Color32::from_rgb(0xC8, 0xD0, 0xDD);
const BADGE_BG: Color32 = Color32::from_rgba_premultiplied(0x18, 0x18, 0x18, 16);

fn agent_accent(agent: &str) -> Color32 {
    match agent.to_ascii_lowercase().as_str() {
        "claude" => Color32::from_rgb(0xEF, 0x8A, 0x5F),
        "codex" => BLUE,
        "antigravity" | "gemini" => GREEN,
        "opencode" => Color32::from_rgb(0xB7, 0x94, 0xF4),
        "zcode" => AMBER,
        _ => Color32::from_rgb(0x7C, 0xB4, 0xFF),
    }
}

fn status_dot_color(status: &str) -> Color32 {
    match status {
        "work" => GREEN,
        "wait" => AMBER,
        _ => FAINT,
    }
}

pub fn draw_session_rail(
    ctx: &egui::Context,
    state: &mut UiState,
    i18n: &I18nStore,
    layout: &ShellLayout,
) {
    egui::SidePanel::left("station_shell_session_rail")
        .exact_width(layout.left_width)
        .resizable(false)
        .frame(egui::Frame::NONE.fill(SIDE).inner_margin(Margin::ZERO))
        .show(ctx, |ui| {
            let panel_rect = ui.max_rect();
            ui.painter().line_segment(
                [panel_rect.right_top(), panel_rect.right_bottom()],
                Stroke::new(1.0_f32, LINE),
            );

            // Header section (.lp-head)
            egui::Frame::NONE
                .inner_margin(Margin {
                    left: 14,
                    right: 14,
                    top: 14,
                    bottom: 8,
                })
                .show(ui, |ui| {
                    // Title + Harnesses '+' button + live connection indicator
                    ui.horizontal(|ui| {
                        ui.label(heading_bold(i18n.tr("ui.sessionRail.title"), 16.0));
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let apps_open =
                                state.open_popover == Some(crate::state::TopBarPopover::Apps);
                            let plus_btn = egui::Button::new(
                                heading_bold("+", 13.0)
                                    .color(if apps_open { INK } else { MUTED }),
                            )
                            .min_size(vec2(24.0, 24.0))
                            .fill(if apps_open { ACCENT_SOFT } else { CARD })
                            .stroke(Stroke::new(
                                1.0_f32,
                                if apps_open { ACCENT_LINE } else { LINE_2 },
                            ))
                            .corner_radius(CornerRadius::same(7));
                            if ui
                                .add(plus_btn)
                                .on_hover_text(i18n.tr("station.appsTitle"))
                                .clicked()
                            {
                                state.open_popover = if apps_open {
                                    None
                                } else {
                                    Some(crate::state::TopBarPopover::Apps)
                                };
                            }
                            let (conn_col, conn_key) = if state.connected {
                                (GREEN, "activity.live.on")
                            } else {
                                (RED, "activity.live.off")
                            };
                            ui.label(RichText::new(i18n.tr(conn_key)).size(11.0).color(if state.connected {
                                MUTED
                            } else {
                                RED
                            }));
                            let (dot_r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                            ui.painter().circle_filled(dot_r.center(), 3.2, conn_col);
                        });
                    });

                    // Active session summary (.lp-sub)
                    ui.add_space(2.0);
                    let count_text = if state.sessions.is_empty() {
                        i18n.tr("activity.noSessions")
                    } else {
                        i18n.tr_count("activity.sessions", state.sessions.len())
                    };
                    ui.label(RichText::new(count_text).size(11.5).color(MUTED));

                    ui.add_space(8.0);

                    // 3 status filter tiles (work / wait / rest)
                    let work_n = state.working_count();
                    let wait_n = state.waiting_count();
                    let rest_n = state.resting_count();
                    ui.columns(3, |cols| {
                        draw_status_tile(
                            &mut cols[0],
                            "work",
                            work_n,
                            i18n.tr("ui.sessionRail.work"),
                            GREEN,
                            GREEN_SOFT,
                            state,
                        );
                        draw_status_tile(
                            &mut cols[1],
                            "wait",
                            wait_n,
                            i18n.tr("ui.sessionRail.wait"),
                            AMBER,
                            AMBER_SOFT,
                            state,
                        );
                        draw_status_tile(
                            &mut cols[2],
                            "rest",
                            rest_n,
                            i18n.tr("ui.sessionRail.rest"),
                            FAINT,
                            Color32::TRANSPARENT,
                            state,
                        );
                    });

                    ui.add_space(8.0);

                    // Search input (.search)
                    egui::Frame::NONE
                        .fill(SIDE)
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(10, 6))
                        .stroke(Stroke::new(1.0_f32, LINE_2))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 7.0;
                                let (ic_r, _) =
                                    ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                icons::paint_icon(ui.painter(), ic_r, IconKind::Search, FAINT);
                                let search_resp = ui.add(
                                    egui::TextEdit::singleline(&mut state.session_search)
                                        .frame(false)
                                        .desired_width(f32::INFINITY)
                                        .font(FontId::new(12.0, FontFamily::Proportional))
                                        .hint_text(
                                            RichText::new(i18n.tr("ui.sessionRail.search"))
                                                .color(FAINT),
                                        ),
                                );
                                if search_resp.lost_focus() {
                                    state.input_lost_focus_this_frame = true;
                                }
                            });
                        });
                });

            // Scrollable session list (.sess-list)
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Frame::NONE
                        .inner_margin(Margin {
                            left: 8,
                            right: 8,
                            top: 2,
                            bottom: 12,
                        })
                        .show(ui, |ui| {
                            let query = crate::fold_search_key(state.session_search.trim());
                            let filter = state.session_filter_status.clone();
                            let sessions = state.sessions.clone();

                            let matching: Vec<SessionCard> = sessions
                                .into_iter()
                                .filter(|s| {
                                    if let Some(st) = &filter
                                        && s.status != *st
                                    {
                                        return false;
                                    }
                                    if !query.is_empty() {
                                        let hay = crate::fold_search_key(&format!(
                                            "{} {} {} {} {}",
                                            s.project, s.dir, s.agent, s.id, s.last_prompt
                                        ));
                                        if !hay.contains(&query) {
                                            return false;
                                        }
                                    }
                                    true
                                })
                                .collect();

                            if matching.is_empty() {
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    ui.add_space(8.0);
                                    ui.label(
                                        RichText::new(i18n.tr("activity.noSessions"))
                                            .size(12.0)
                                            .color(MUTED),
                                    );
                                });
                                return;
                            }

                            for (group_status, title_key, is_wait) in [
                                ("wait", "activity.group.wait", true),
                                ("work", "activity.group.work", false),
                                ("rest", "activity.group.rest", false),
                            ] {
                                let group_items: Vec<&SessionCard> = matching
                                    .iter()
                                    .filter(|s| s.status == group_status)
                                    .collect();
                                if group_items.is_empty() {
                                    continue;
                                }

                                // Group header (.grp-btn; collapsible when status == "rest")
                                let is_rest = group_status == "rest";
                                let collapsed = is_rest && state.resting_collapsed;
                                ui.add_space(6.0);
                                let hdr_resp = ui.horizontal(|ui| {
                                    ui.add_space(6.0);
                                    let title_txt = if is_rest {
                                        let chev = if collapsed { "▸" } else { "▾" };
                                        format!("{chev} {}", i18n.tr(title_key).to_uppercase())
                                    } else {
                                        i18n.tr(title_key).to_uppercase()
                                    };
                                    ui.label(
                                        heading_bold(title_txt, 10.0)
                                            .color(if is_wait { AMBER } else { FAINT }),
                                    );
                                    egui::Frame::NONE
                                        .fill(CARD)
                                        .corner_radius(CornerRadius::same(99))
                                        .inner_margin(Margin::symmetric(6, 1))
                                        .show(ui, |ui| {
                                            ui.label(
                                                heading_bold(group_items.len().to_string(), 10.0)
                                                    .color(MUTED),
                                            );
                                        });
                                });
                                if is_rest && hdr_resp.response.interact(Sense::click()).clicked() {
                                    state.resting_collapsed = !state.resting_collapsed;
                                }
                                ui.add_space(3.0);

                                if !collapsed {
                                    for sess in group_items {
                                        draw_session_row(ui, sess, state, i18n);
                                        if !sess.subagents.is_empty() {
                                            draw_subagent_rows(ui, sess, state);
                                        }
                                        ui.add_space(2.0);
                                    }
                                }
                            }
                        });
                });
        });
}

#[allow(clippy::too_many_arguments)]
fn draw_status_tile(
    ui: &mut egui::Ui,
    status_key: &str,
    count: usize,
    label: String,
    dot_col: Color32,
    halo_col: Color32,
    state: &mut UiState,
) {
    let active = state.session_filter_status.as_deref() == Some(status_key);
    let fill = if active { ACCENT_SOFT } else { CARD };
    let border = if active { ACCENT_LINE } else { LINE };

    let resp = egui::Frame::NONE
        .fill(fill)
        .corner_radius(CornerRadius::same(11))
        .inner_margin(Margin::symmetric(9, 7))
        .stroke(Stroke::new(1.0_f32, border))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (dot_r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                if halo_col != Color32::TRANSPARENT {
                    ui.painter().circle_filled(dot_r.center(), 5.5, halo_col);
                }
                ui.painter().circle_filled(dot_r.center(), 3.6, dot_col);
                let num_col = if status_key == "wait" && count > 0 {
                    AMBER
                } else {
                    INK
                };
                ui.label(heading_bold(count.to_string(), 14.5).color(num_col));
            });
            ui.label(RichText::new(label).size(10.5).color(MUTED));
        });

    if resp.response.interact(Sense::click()).clicked() {
        if active {
            state.session_filter_status = None;
        } else {
            state.session_filter_status = Some(status_key.to_owned());
        }
    }
}

fn draw_session_row(
    ui: &mut egui::Ui,
    sess: &SessionCard,
    state: &mut UiState,
    i18n: &I18nStore,
) {
    let selected = state.selected_session.as_deref() == Some(sess.id.as_str());
    let is_wait = sess.status == "wait";
    let is_work = sess.status == "work";
    let is_stuck = state
        .pending_perms
        .iter()
        .any(|p| p.session_id == sess.id && p.kind == "stuck");

    let (fill, stroke) = if selected {
        (GREEN_SOFT, Stroke::new(1.0_f32, GREEN))
    } else if is_stuck {
        (
            RED_SOFT,
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0xFF, 0x5F, 0x5F, 145)),
        )
    } else if is_wait {
        (
            AMBER_SOFT,
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0xF2, 0xB5, 0x44, 115)),
        )
    } else {
        (Color32::TRANSPARENT, Stroke::new(1.0_f32, Color32::TRANSPARENT))
    };

    let row_resp = egui::Frame::NONE
        .fill(fill)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(8, 7))
        .stroke(stroke)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 9.0;

                // 34x34 circular avatar with 3D headshot, agent ring, agentMark badge & status dot
                draw_agent_avatar(ui, sess, state);

                // Middle info stack
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 18.0),
                        egui::Layout::right_to_left(Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            if let Some(mb) = sess.ram_mb.filter(|&m| m > 0) {
                                let txt = if mb >= 1024 {
                                    format!("{:.1}G", mb as f32 / 1024.0)
                                } else {
                                    format!("{mb}M")
                                };
                                ui.label(
                                    RichText::new(txt)
                                        .font(FontId::new(9.5, FontFamily::Monospace))
                                        .color(FAINT),
                                );
                            }
                            if is_work && sess.activity_bars.iter().any(|&v| v > 0.0) {
                                draw_activity_sparkline(ui, &sess.activity_bars, true);
                            }
                            let meta = if !sess.age_label.is_empty() {
                                sess.age_label.clone()
                            } else if sess.cost_usd > 0.0 {
                                format!("${:.2}", sess.cost_usd)
                            } else {
                                String::new()
                            };
                            if !meta.is_empty() {
                                ui.label(
                                    RichText::new(meta)
                                        .font(FontId::new(10.5, FontFamily::Monospace))
                                        .color(if is_work { GREEN_INK } else { MUTED }),
                                );
                            }

                            ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                let name_limit = if is_work { 12 } else { 15 };
                                ui.label(
                                    heading_bold(clip_chars(&sess.project, name_limit), 12.5)
                                        .color(INK),
                                );
                                if state.unseen_sessions.contains(&sess.id) {
                                    let (ud_r, _) =
                                        ui.allocate_exact_size(vec2(7.0, 7.0), Sense::hover());
                                    ui.painter().circle_filled(ud_r.center(), 3.2, BLUE);
                                }
                                let (mark_r, _) =
                                    ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                ui.painter().rect_filled(
                                    mark_r,
                                    CornerRadius::same(4),
                                    BADGE_BG,
                                );
                                icons::draw_agent_mark(
                                    ui.painter(),
                                    mark_r.shrink(2.0),
                                    &sess.agent,
                                );
                            });
                        },
                    );

                    // Doing / whereabouts line
                    let doing = if state.streamer_mode {
                        i18n.tr("station.streamerRedacted")
                    } else if is_wait {
                        i18n.tr("activity.doing.wait")
                    } else if let Some(whereabouts) = sess.whereabouts.as_deref() {
                        clip_chars(whereabouts, 28)
                    } else if let Some(tool) = &sess.tool {
                        clip_chars(tool, 28)
                    } else if is_work {
                        i18n.tr("activity.doing.working")
                    } else if !sess.age_label.is_empty() {
                        i18n.tr_vars("activity.doing.resting", &[("time", sess.age_label.as_str())])
                    } else {
                        i18n.tr("activity.doing.justDone")
                    };
                    let doing_col = if is_wait {
                        AMBER
                    } else if is_work {
                        WORK_DOING
                    } else {
                        MUTED
                    };
                    ui.label(RichText::new(doing).size(11.0).color(doing_col));
                });
            });

            // Optional 3px context meter bar (.ri-ctx)
            if sess.ctx_pct > 0.01 {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add_space(43.0);
                    let w = (ui.available_width() - 4.0).max(20.0);
                    let (bar_r, _) = ui.allocate_exact_size(vec2(w, 3.0), Sense::hover());
                    ui.painter()
                        .rect_filled(bar_r, CornerRadius::same(2), CARD_3);
                    let col = if sess.ctx_pct >= 0.85 {
                        RED
                    } else if sess.ctx_pct >= 0.65 {
                        AMBER
                    } else {
                        BLUE
                    };
                    let fill_r = Rect::from_min_size(
                        bar_r.min,
                        vec2(bar_r.width() * sess.ctx_pct.clamp(0.0, 1.0), 3.0),
                    );
                    ui.painter()
                        .rect_filled(fill_r, CornerRadius::same(2), col);
                });
            }
        });

    let interact = row_resp.response.interact(Sense::click());
    if interact.hovered() && !selected && !is_wait {
        ui.painter().rect_stroke(
            row_resp.response.rect,
            CornerRadius::same(12),
            Stroke::new(1.0_f32, LINE),
            StrokeKind::Inside,
        );
    }
    if interact.clicked() {
        state.unseen_sessions.remove(&sess.id);
        state.selected_session = Some(sess.id.clone());
        state.active_drawer = ActiveDrawer::Session;
    }
}

fn draw_activity_sparkline(ui: &mut egui::Ui, bars: &[f32; 15], working: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(30.0, 12.0), Sense::hover());
    let max_v = bars.iter().copied().fold(0.0_f32, f32::max).max(1.0);
    let col_on = if working { GREEN } else { BLUE };
    for (i, &val) in bars.iter().enumerate() {
        let norm = (val / max_v).clamp(0.0, 1.0);
        let h = if val > 0.0 { 2.0 + norm * 10.0 } else { 1.5 };
        let x = rect.left() + i as f32 * 2.0;
        let bar_r = Rect::from_min_max(pos2(x, rect.bottom() - h), pos2(x + 1.4, rect.bottom()));
        ui.painter().rect_filled(
            bar_r,
            CornerRadius::same(1),
            if val > 0.0 { col_on } else { CARD_3 },
        );
    }
}

fn draw_agent_avatar(ui: &mut egui::Ui, sess: &SessionCard, state: &UiState) {
    let (rect, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
    let ring = agent_accent(&sess.agent);
    let bg = Color32::from_rgba_unmultiplied(ring.r(), ring.g(), ring.b(), 52);
    let dim = if sess.status == "rest" { 0.65 } else { 1.0 };
    let ring_col = ring.linear_multiply(dim);

    ui.painter().circle_filled(rect.center(), 16.5, bg);
    if let Some(&tex_id) = state.portraits.headshots.get(&sess.id) {
        let inner = rect.shrink(2.5);
        ui.painter().image(
            tex_id,
            inner,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE.linear_multiply(dim),
        );
    } else {
        let mark_r = Rect::from_center_size(rect.center(), vec2(17.0, 17.0));
        icons::draw_agent_mark(ui.painter(), mark_r, &sess.agent);
    }

    // Outer status/agent ring + circular context progress arc
    ui.painter()
        .circle_stroke(rect.center(), 16.0, Stroke::new(1.5_f32, ring_col));
    if sess.ctx_pct > 0.02 {
        let arc_col = if sess.ctx_pct >= 0.85 {
            RED
        } else if sess.ctx_pct >= 0.65 {
            AMBER
        } else {
            BLUE
        };
        let steps = ((sess.ctx_pct.clamp(0.0, 1.0) * 20.0).ceil() as usize).max(2);
        let a0 = -std::f32::consts::FRAC_PI_2;
        let sweep = sess.ctx_pct.clamp(0.0, 1.0) * std::f32::consts::TAU;
        let pts: Vec<egui::Pos2> = (0..=steps)
            .map(|i| {
                let a = a0 + sweep * (i as f32 / steps as f32);
                rect.center() + vec2(a.cos(), a.sin()) * 16.0
            })
            .collect();
        ui.painter()
            .add(Shape::line(pts, Stroke::new(2.0_f32, arc_col)));
    }

    // Corner agentMark badge at top-right when headshot photo is visible
    if state.portraits.headshots.contains_key(&sess.id) {
        let mark_center = pos2(rect.right() - 5.0, rect.top() + 5.0);
        ui.painter().circle_filled(mark_center, 6.0, SIDE);
        icons::draw_agent_mark(
            ui.painter(),
            Rect::from_center_size(mark_center, vec2(8.5, 8.5)),
            &sess.agent,
        );
    }

    // Bottom-right status dot
    let dot_center = pos2(rect.right() - 4.0, rect.bottom() - 4.0);
    ui.painter().circle_filled(dot_center, 6.0, SIDE);
    ui.painter()
        .circle_filled(dot_center, 4.2, status_dot_color(&sess.status));
}

fn draw_subagent_rows(ui: &mut egui::Ui, sess: &SessionCard, state: &mut UiState) {
    let start_y = ui.cursor().top();
    let x_rail = ui.min_rect().left() + 26.0;

    egui::Frame::NONE
        .inner_margin(Margin {
            left: 34,
            right: 4,
            top: 2,
            bottom: 4,
        })
        .show(ui, |ui| {
            for sub in &sess.subagents {
                let bg_idx = ui.painter().add(Shape::Noop);
                let sub_resp = egui::Frame::NONE
                    .fill(Color32::TRANSPARENT)
                    .corner_radius(CornerRadius::same(9))
                    .inner_margin(Margin::symmetric(7, 5))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 7.0;
                            let (ic_r, _) =
                                ui.allocate_exact_size(vec2(13.0, 13.0), Sense::hover());
                            icons::paint_icon(ui.painter(), ic_r, IconKind::Users, BLUE);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    ui.label(heading_bold(clip_chars(&sub.label, 18), 11.5));
                                    let short_model = short_model_badge(&sess.model);
                                    if !short_model.is_empty() {
                                        egui::Frame::NONE
                                            .fill(CARD_3)
                                            .corner_radius(CornerRadius::same(5))
                                            .inner_margin(Margin::symmetric(4, 1))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    RichText::new(short_model)
                                                        .font(FontId::new(
                                                            9.0,
                                                            FontFamily::Monospace,
                                                        ))
                                                        .color(MUTED),
                                                );
                                            });
                                    }
                                });
                                ui.label(
                                    RichText::new(clip_chars(&sub.doing, 26))
                                        .size(10.5)
                                        .color(MUTED),
                                );
                            });
                        });
                    });
                let click = sub_resp.response.interact(Sense::click());
                if click.hovered() {
                    ui.painter().set(
                        bg_idx,
                        Shape::rect_filled(sub_resp.response.rect, CornerRadius::same(9), CARD_2),
                    );
                }
                if click.clicked() {
                    state.selected_session = Some(sess.id.clone());
                    state.active_drawer = ActiveDrawer::Session;
                }
            }
        });

    let end_y = (ui.cursor().top() - 4.0).max(start_y + 6.0);
    let dashed = Shape::dashed_line(
        &[pos2(x_rail, start_y + 2.0), pos2(x_rail, end_y)],
        Stroke::new(1.0_f32, LINE_2),
        3.0,
        3.0,
    );
    ui.painter().extend(dashed);
}

/// Top-of-stage horizontal session chips shown when viewport width < 1100px collapses `SessionRail`.
pub fn draw_stage_session_chips(
    ctx: &egui::Context,
    stage_rect: Rect,
    state: &mut UiState,
    _i18n: &I18nStore,
) {
    if state.sessions.is_empty() || stage_rect.width() < 80.0 {
        return;
    }
    egui::Area::new(egui::Id::new("station_stage_session_chips"))
        .order(egui::Order::Middle)
        .fixed_pos(pos2(stage_rect.left() + 10.0, stage_rect.top() + 10.0))
        .show(ctx, |ui| {
            ui.set_max_width((stage_rect.width() - 20.0).max(40.0));
            egui::ScrollArea::horizontal()
                .id_salt("stage_chips_scroll")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;
                        let sessions = state.sessions.clone();
                        for sess in sessions {
                            let selected = state.selected_session.as_deref() == Some(&sess.id);
                            let border = if selected {
                                GREEN
                            } else if sess.status == "wait" {
                                AMBER
                            } else {
                                LINE_2
                            };
                            let fill = if selected {
                                GREEN_SOFT
                            } else {
                                Color32::from_rgba_unmultiplied(0x11, 0x17, 0x20, 224)
                            };
                            let resp = egui::Frame::NONE
                                .fill(fill)
                                .corner_radius(CornerRadius::same(99))
                                .inner_margin(Margin::symmetric(10, 6))
                                .stroke(Stroke::new(1.0_f32, border))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        let (d, _) = ui
                                            .allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                                        ui.painter().circle_filled(
                                            d.center(),
                                            3.8,
                                            status_dot_color(&sess.status),
                                        );
                                        ui.label(heading_bold(clip_chars(&sess.project, 16), 11.5));
                                    });
                                });
                            if resp.response.interact(Sense::click()).clicked() {
                                state.selected_session = Some(sess.id.clone());
                                state.active_drawer = ActiveDrawer::Session;
                            }
                        }
                    });
                });
        });
}

fn short_model_badge(model: &str) -> &'static str {
    let m = model.to_ascii_lowercase();
    if m.contains("opus") {
        "opus"
    } else if m.contains("sonnet") {
        "sonnet"
    } else if m.contains("haiku") {
        "haiku"
    } else if m.contains("codex") || m.contains("gpt") {
        "codex"
    } else if m.contains("gemini") || m.contains("antigravity") {
        "gemini"
    } else {
        ""
    }
}

fn clip_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::SubagentItem;

    #[test]
    fn subagent_hover_background_paints_behind_icon_and_text_shapes() {
        let assets = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let bundle = crate::fonts::load_font_bundle(&assets).expect("load_font_bundle");
        let ctx = egui::Context::default();
        crate::install_egui_fonts(&ctx, &bundle);

        let sess = SessionCard {
            id: "s-1".to_owned(),
            agent: "claude".to_owned(),
            project: "agents-station".to_owned(),
            status: "work".to_owned(),
            subagents: vec![SubagentItem {
                id: "sub-1".to_owned(),
                label: "shell-inspector".to_owned(),
                doing: "cargo test".to_owned(),
            }],
            ..Default::default()
        };
        let mut state = UiState::default();

        // Frame 0: activate fonts and capture the subagent row center coordinate.
        let mut sub_center = pos2(100.0, 24.0);
        let raw0 = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(320.0, 200.0))),
            ..Default::default()
        };
        let _ = ctx.run(raw0, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let top = ui.cursor().top();
                draw_subagent_rows(ui, &sess, &mut state);
                let bottom = ui.cursor().top();
                sub_center = pos2(120.0, (top + bottom) * 0.5);
            });
        });

        // Frame 1: hover over the subagent row and inspect painted shape z-order.
        let raw1 = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(320.0, 200.0))),
            events: vec![egui::Event::PointerMoved(sub_center)],
            ..Default::default()
        };
        let out = ctx.run(raw1, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                draw_subagent_rows(ui, &sess, &mut state);
            });
        });

        let mut hover_rect_idx = None;
        let mut first_text_idx = None;
        for (idx, clipped) in out.shapes.iter().enumerate() {
            match &clipped.shape {
                Shape::Rect(r) if r.fill == CARD_2 => {
                    hover_rect_idx.get_or_insert(idx);
                }
                Shape::Text(_) => {
                    first_text_idx.get_or_insert(idx);
                }
                _ => {}
            }
        }
        let bg_i = hover_rect_idx.expect("expected hovered CARD_2 background rect");
        let txt_i = first_text_idx.expect("expected subagent label text shapes");
        assert!(
            bg_i < txt_i,
            "hover background rect (shape #{bg_i}) must paint BEFORE text (shape #{txt_i})"
        );
    }
}
