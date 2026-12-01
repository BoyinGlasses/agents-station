use crate::i18n::I18nStore;
use crate::icons::{self, IconKind};
use crate::state::{
    ActiveDrawer, CacheWarmth, PendingPermCard, SessionCard, UiAction, UiState, is_perm_armed,
    normalize_status, try_arm_or_confirm_perm,
};
use crate::theme::{
    ACCENT, AMBER, BLUE, CARD, CARD_2, CARD_3, FAINT, GREEN, INK, LINE, LINE_2, MUTED, RED, SIDE,
    heading_bold,
};
use bevy_egui::egui::{
    self, Align, Color32, CornerRadius, FontFamily, FontId, Key, Margin, Rect, RichText, Sense,
    Shape, Stroke, pos2, vec2,
};

const AMBER_SOFT: Color32 = Color32::from_rgba_premultiplied(0x2E, 0x22, 0x0D, 34);
const GREEN_SOFT: Color32 = Color32::from_rgba_premultiplied(0x0B, 0x26, 0x17, 28);
const RED_SOFT: Color32 = Color32::from_rgba_premultiplied(0x31, 0x12, 0x12, 31);
const BADGE_BG: Color32 = Color32::from_rgba_premultiplied(0x18, 0x18, 0x18, 22);
const CODE_BG: Color32 = Color32::from_rgb(0x0A, 0x0E, 0x14);
const ON_GREEN: Color32 = Color32::from_rgb(0x07, 0x13, 0x0C);

#[derive(Debug, Default)]
pub struct GroupedSessions<'a> {
    pub wait: Vec<&'a SessionCard>,
    pub work: Vec<&'a SessionCard>,
    pub rest: Vec<&'a SessionCard>,
}

impl<'a> GroupedSessions<'a> {
    pub fn total(&self) -> usize {
        self.wait.len() + self.work.len() + self.rest.len()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiteShortcutOutcome {
    None,
    FocusSearch,
    SelectSession(String),
    OpenSession(String),
    DecidePerm {
        id: String,
        decision: &'static str,
    },
}

/// Resolves a session's effective group (`"wait" | "work" | "rest"`), elevating any session
/// with an active pending permission to `"wait"`.
pub fn effective_status(s: &SessionCard, perms: &[PendingPermCard]) -> &'static str {
    let norm = normalize_status(&s.status);
    if norm == "wait" || perms.iter().any(|p| p.session_id == s.id) {
        "wait"
    } else {
        norm
    }
}

fn matches_query(s: &SessionCard, query: &str) -> bool {
    let q = crate::fold_search_key(query.trim());
    if q.is_empty() {
        return true;
    }
    let branch = s.git_branch.as_deref().unwrap_or("");
    let hay = crate::fold_search_key(&format!(
        "{} {} {} {} {} {}",
        s.project, s.agent, s.id, s.dir, branch, s.last_prompt
    ));
    q.split_whitespace().all(|word| hay.contains(word))
}

/// Groups sessions into `wait`, `work`, and `rest` buckets after applying optional status tab
/// filter and multi-token search query (matching `lite.js`).
pub fn group_sessions<'a>(
    sessions: &'a [SessionCard],
    perms: &[PendingPermCard],
    filter: Option<&str>,
    query: &str,
) -> GroupedSessions<'a> {
    let mut out = GroupedSessions::default();
    for s in sessions {
        let st = effective_status(s, perms);
        if let Some(f) = filter
            && st != f
        {
            continue;
        }
        if !matches_query(s, query) {
            continue;
        }
        match st {
            "wait" => out.wait.push(s),
            "work" => out.work.push(s),
            _ => out.rest.push(s),
        }
    }
    out
}

/// Flattens grouped sessions into top-to-bottom keyboard navigation order (`wait -> work -> rest`).
pub fn ordered_session_ids(grouped: &GroupedSessions<'_>) -> Vec<String> {
    grouped
        .wait
        .iter()
        .chain(grouped.work.iter())
        .chain(grouped.rest.iter())
        .map(|s| s.id.clone())
        .collect()
}

/// Handles `Up` / `Down` / `Enter` / `Y` / `N` / `/` keyboard shortcuts for 2D Lite & Panel.
/// Strictly disabled whenever any text input/search box has focus (`ctx.wants_keyboard_input()`).
pub fn handle_lite_keyboard(
    ctx: &egui::Context,
    state: &mut UiState,
    ordered_ids: &[String],
    search_has_focus: bool,
) -> LiteShortcutOutcome {
    if search_has_focus
        || state.input_lost_focus_this_frame
        || state.active_drawer != ActiveDrawer::None
        || state.open_popover.is_some()
        || ctx.wants_keyboard_input()
    {
        return LiteShortcutOutcome::None;
    }
    let has_mod = ctx.input(|i| i.modifiers.ctrl || i.modifiers.alt || i.modifiers.command);
    if has_mod {
        return LiteShortcutOutcome::None;
    }

    if ctx.input(|i| i.key_pressed(Key::Slash)) {
        state.lite_focus_search_req = true;
        return LiteShortcutOutcome::FocusSearch;
    }

    if ctx.input(|i| i.key_pressed(Key::ArrowDown)) {
        if let Some(next_id) = step_selection(ordered_ids, state.selected_session.as_deref(), 1) {
            state.selected_session = Some(next_id.clone());
            return LiteShortcutOutcome::SelectSession(next_id);
        }
        return LiteShortcutOutcome::None;
    }

    if ctx.input(|i| i.key_pressed(Key::ArrowUp)) {
        if let Some(prev_id) = step_selection(ordered_ids, state.selected_session.as_deref(), -1) {
            state.selected_session = Some(prev_id.clone());
            return LiteShortcutOutcome::SelectSession(prev_id);
        }
        return LiteShortcutOutcome::None;
    }

    if ctx.input(|i| i.key_pressed(Key::Enter)) {
        let target = state
            .selected_session
            .as_ref()
            .filter(|id| ordered_ids.iter().any(|x| x == *id))
            .cloned()
            .or_else(|| ordered_ids.first().cloned());
        if let Some(id) = target {
            state.selected_session = Some(id.clone());
            state.active_drawer = ActiveDrawer::Session;
            return LiteShortcutOutcome::OpenSession(id);
        }
        return LiteShortcutOutcome::None;
    }

    let decide = if ctx.input(|i| i.key_pressed(Key::Y)) {
        Some("allow")
    } else if ctx.input(|i| i.key_pressed(Key::A)) {
        Some("always")
    } else if ctx.input(|i| i.key_pressed(Key::N)) {
        Some("deny")
    } else {
        None
    };

    if let Some(decision) = decide
        && let Some(perm) = pick_target_perm(state)
    {
        let is_danger = perm.danger.as_deref().is_some_and(|s| !s.is_empty());
        if decision == "always" && is_danger {
            return LiteShortcutOutcome::None;
        }
        let now = std::time::Instant::now();
        if matches!(decision, "allow" | "always")
            && !try_arm_or_confirm_perm(&mut state.perm_danger_armed, &perm.id, is_danger, now)
        {
            return LiteShortcutOutcome::None;
        }
        if decision == "deny"
            && matches!(state.perm_danger_armed.as_ref(), Some((id, _)) if id == &perm.id)
        {
            state.perm_danger_armed = None;
        }
        let perm_id = perm.id;
        state.pending_perms.retain(|p| p.id != perm_id);
        state.push_action(UiAction::DecidePermission {
            id: perm_id.clone(),
            decision: decision.to_owned(),
        });
        return LiteShortcutOutcome::DecidePerm {
            id: perm_id,
            decision,
        };
    }

    LiteShortcutOutcome::None
}

fn step_selection(ordered_ids: &[String], current: Option<&str>, delta: isize) -> Option<String> {
    if ordered_ids.is_empty() {
        return None;
    }
    let idx = current.and_then(|cur| ordered_ids.iter().position(|id| id == cur));
    let next = match (idx, delta > 0) {
        (None, _) => 0,
        (Some(i), true) => (i + 1).min(ordered_ids.len() - 1),
        (Some(i), false) => i.saturating_sub(1),
    };
    ordered_ids.get(next).cloned()
}

fn pick_target_perm(state: &UiState) -> Option<PendingPermCard> {
    if let Some(sel) = state.selected_session.as_deref()
        && let Some(p) = state
            .pending_perms
            .iter()
            .find(|p| p.session_id == sel && !crate::shell::stage_overlays::is_rich_perm_kind(&p.kind))
    {
        return Some(p.clone());
    }
    state
        .pending_perms
        .iter()
        .find(|p| !crate::shell::stage_overlays::is_rich_perm_kind(&p.kind))
        .cloned()
}

#[cfg(test)]
fn pick_target_perm_id(state: &UiState) -> Option<String> {
    pick_target_perm(state).map(|p| p.id)
}

fn agent_accent(agent: &str) -> Color32 {
    match agent.to_ascii_lowercase().as_str() {
        "claude" => ACCENT,
        "codex" => BLUE,
        "antigravity" | "gemini" => GREEN,
        "opencode" => Color32::from_rgb(0xB7, 0x94, 0xF4),
        "zcode" => AMBER,
        _ => Color32::from_rgb(0x7C, 0xB4, 0xFF),
    }
}

fn tool_icon(tool_kind: Option<&str>) -> IconKind {
    match tool_kind.unwrap_or("") {
        "edit" | "write" | "patch" => IconKind::Pencil,
        "read" | "grep" | "glob" => IconKind::File,
        "web" | "fetch" | "browse" => IconKind::Globe,
        "agent" | "subagent" => IconKind::Users,
        "bash" | "cmd" | "shell" => IconKind::Terminal,
        _ => IconKind::Sparkle,
    }
}

fn strip_leading_coffee_emoji(raw: &str) -> &str {
    raw.trim_start_matches('☕').trim_start()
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

fn folder_tail(dir: &str) -> &str {
    dir.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(dir)
}

/// Renders the 2D Lite board inside the central stage column (between `TopBar` and `ActivityPanel`),
/// matching `my-station/src/office/ui/lite.js` and `oracle-lite-2d-vi.png`.
pub fn render_lite_stage_center(ui: &mut egui::Ui, state: &mut UiState, i18n: &I18nStore) {
    let _ = render_lite_stage_center_with_row_heights(ui, state, i18n);
}

pub fn render_lite_stage_center_with_row_heights(
    ui: &mut egui::Ui,
    state: &mut UiState,
    i18n: &I18nStore,
) -> Vec<f32> {
    let sessions_snapshot = state.sessions.clone();
    let perms_snapshot = state.pending_perms.clone();

    // Unfiltered counts for the status tabs.
    let all_grouped = group_sessions(&sessions_snapshot, &perms_snapshot, None, "");
    let counts = (
        sessions_snapshot.len(),
        all_grouped.wait.len(),
        all_grouped.work.len(),
        all_grouped.rest.len(),
    );

    // Filtered & grouped lists for display + keyboard navigation.
    let filter_ref = state.lite_filter.clone();
    let search_ref = state.lite_search.clone();
    let grouped = group_sessions(
        &sessions_snapshot,
        &perms_snapshot,
        filter_ref.as_deref(),
        &search_ref,
    );
    let ordered_ids = ordered_session_ids(&grouped);

    // 2-row header matching oracle-lite-2d-vi.png:
    // Row 1: bold page title (`Phiên Claude` / `Sessions`).
    ui.label(heading_bold(i18n.tr("lite.title"), 17.0));
    ui.add_space(8.0);

    // Row 2: `.v2-tabs` on the left, `320px` search input on the right (`/` focuses, `Esc` clears).
    let mut search_focused = false;
    let row2_w = ui.available_width();
    let search_w = 320.0_f32.min((row2_w * 0.44).max(160.0));
    ui.horizontal(|ui| {
        draw_filter_tabs(ui, state, i18n, counts);
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            egui::Frame::NONE
                .fill(SIDE)
                .corner_radius(CornerRadius::same(9))
                .inner_margin(Margin::symmetric(10, 5))
                .stroke(Stroke::new(1.0_f32, LINE_2))
                .show(ui, |ui| {
                    ui.set_width((search_w - 20.0).max(120.0));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;
                        let (ic_r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                        icons::paint_icon(ui.painter(), ic_r, IconKind::Search, FAINT);
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut state.lite_search)
                                .id(egui::Id::new("lite_stage_search_input"))
                                .frame(false)
                                .desired_width(f32::INFINITY)
                                .font(FontId::new(12.0, FontFamily::Proportional))
                                .hint_text(RichText::new(i18n.tr("lite.search")).color(FAINT)),
                        );
                        if state.lite_focus_search_req {
                            state.lite_focus_search_req = false;
                            resp.request_focus();
                        }
                        if (resp.has_focus() || resp.lost_focus())
                            && ui.input(|i| i.key_pressed(Key::Escape))
                        {
                            state.lite_search.clear();
                            resp.surrender_focus();
                        }
                        search_focused = resp.has_focus() || resp.lost_focus();
                    });
                });
        });
    });

    // Keyboard shortcuts strictly gated against active text input focus.
    handle_lite_keyboard(ui.ctx(), state, &ordered_ids, search_focused);

    ui.add_space(10.0);

    let mut row_heights = Vec::new();

    // Scrollable unified `.v2-perms` stack + grouped `.v2-rows` tables
    egui::ScrollArea::vertical()
        .id_salt("station_lite_stage_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Unified top `.v2-perms` stack: rich cards (ask/plan/denied/stuck/ci) + simple perms.
            crate::shell::stage_overlays::draw_rich_perm_cards_inline(ui, state, i18n);
            let simple_perms: Vec<&PendingPermCard> = perms_snapshot
                .iter()
                .filter(|p| !crate::shell::stage_overlays::is_rich_perm_kind(&p.kind))
                .collect();
            for perm in simple_perms {
                draw_v2_perm_card(ui, perm, state, i18n);
                ui.add_space(7.0);
            }

            if grouped.total() == 0 {
                ui.add_space(20.0);
                let empty_msg = if sessions_snapshot.is_empty() {
                    i18n.tr("lite.empty")
                } else {
                    i18n.tr_vars("lite.none", &[("q", search_ref.as_str())])
                };
                ui.label(RichText::new(empty_msg).size(12.5).color(MUTED));
                return;
            }

            let sections: [(&str, &str, &[&SessionCard]); 3] = [
                ("wait", "lite.wait", &grouped.wait),
                ("work", "lite.work", &grouped.work),
                ("rest", "lite.rest", &grouped.rest),
            ];

            for (sec_key, title_key, rows) in sections {
                if rows.is_empty() {
                    continue;
                }
                let heading = format!("{} · {}", i18n.tr(title_key).to_uppercase(), rows.len());
                let heading_col = if sec_key == "wait" { AMBER } else { FAINT };
                ui.label(heading_bold(heading, 10.5).color(heading_col));
                ui.add_space(5.0);

                // Single shared `.v2-rows` rounded card container with 1px row dividers.
                egui::Frame::NONE
                    .fill(CARD)
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::ZERO)
                    .stroke(Stroke::new(
                        1.0_f32,
                        if sec_key == "wait" {
                            Color32::from_rgba_unmultiplied(0xF2, 0xB5, 0x44, 110)
                        } else {
                            LINE_2
                        },
                    ))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for (idx, sess) in rows.iter().enumerate() {
                            if idx > 0 {
                                let sep_y = ui.cursor().top();
                                let r = ui.available_rect_before_wrap();
                                ui.painter().line_segment(
                                    [pos2(r.left() + 12.0, sep_y), pos2(r.right() - 12.0, sep_y)],
                                    Stroke::new(1.0_f32, LINE),
                                );
                            }
                            let h = draw_lite_table_row(ui, sess, sec_key, state, i18n);
                            row_heights.push(h);

                            if !sess.subagents.is_empty() && sec_key != "rest" {
                                draw_v2_subagent_rows(ui, sess, state.streamer_mode);
                            }
                        }
                    });
                ui.add_space(12.0);
            }
        });

    row_heights
}

fn draw_filter_tabs(
    ui: &mut egui::Ui,
    state: &mut UiState,
    i18n: &I18nStore,
    counts: (usize, usize, usize, usize),
) {
    let (all_n, wait_n, work_n, rest_n) = counts;
    egui::Frame::NONE
        .fill(SIDE)
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::same(2))
        .stroke(Stroke::new(1.0_f32, LINE_2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (opt, key, n, highlight_wait) in [
                    (None, "lite.all", all_n, false),
                    (Some("wait"), "lite.wait", wait_n, wait_n > 0),
                    (Some("work"), "lite.work", work_n, false),
                    (Some("rest"), "lite.rest", rest_n, false),
                ] {
                    let active = state.lite_filter.as_deref() == opt;
                    let fill = if active { CARD_3 } else { Color32::TRANSPARENT };
                    let text_col = if active { INK } else { MUTED };
                    let count_col = if highlight_wait { AMBER } else { FAINT };

                    let resp = egui::Frame::NONE
                        .fill(fill)
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                ui.label(heading_bold(i18n.tr(key), 11.0).color(text_col));
                                ui.label(
                                    RichText::new(n.to_string())
                                        .font(FontId::new(10.5, FontFamily::Monospace))
                                        .color(count_col),
                                );
                            });
                        })
                        .response
                        .interact(Sense::click());
                    if resp.clicked() {
                        state.lite_filter = opt.map(str::to_owned);
                    }
                }
            });
        });
}

fn draw_v2_perm_card(
    ui: &mut egui::Ui,
    perm: &PendingPermCard,
    state: &mut UiState,
    i18n: &I18nStore,
) {
    egui::Frame::NONE
        .fill(AMBER_SOFT)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 9))
        .stroke(Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(0xF2, 0xB5, 0x44, 120),
        ))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (ic_r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                icons::paint_icon(ui.painter(), ic_r, IconKind::Alert, AMBER);
                ui.label(heading_bold(i18n.tr("station.approval"), 12.0).color(AMBER));
                ui.label(heading_bold(&perm.agent, 12.0).color(INK));
                ui.label(RichText::new(&perm.tool).size(11.0).color(MUTED));
            });
            if !perm.summary.is_empty() && !state.streamer_mode {
                ui.add_space(4.0);
                draw_code_snippet(ui, &perm.summary);
            }
            ui.add_space(6.0);
            draw_inline_perm_buttons(ui, perm, state, i18n);
        });
}

/// Renders one compact 1-line 7-column `.v2-row` (`<= 52px` tall) inside a shared `.v2-rows` group card.
fn draw_lite_table_row(
    ui: &mut egui::Ui,
    sess: &SessionCard,
    group_status: &str,
    state: &mut UiState,
    i18n: &I18nStore,
) -> f32 {
    let selected = state.selected_session.as_deref() == Some(sess.id.as_str());
    let is_wait = group_status == "wait";
    let is_work = group_status == "work";

    let dot_col = if is_wait {
        AMBER
    } else if is_work {
        GREEN
    } else {
        FAINT
    };
    let row_fill = if selected {
        Color32::from_rgba_unmultiplied(0xEF, 0x8A, 0x5F, 22)
    } else {
        Color32::TRANSPARENT
    };

    let mut todo_clicked = false;
    let todo_pop_id = ui.make_persistent_id(("v2_todo_pop", &sess.id));

    let row_frame = egui::Frame::NONE
        .fill(row_fill)
        .inner_margin(Margin::symmetric(12, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let avail_w = ui.available_width().max(320.0);
            let col_main_w = (avail_w * 0.27).clamp(128.0, 224.0);
            let col_doing_w = (avail_w - col_main_w - 235.0).max(80.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;

                // 1. 8px status dot
                let (dot_r, _) = ui.allocate_exact_size(vec2(10.0, 28.0), Sense::hover());
                if is_work {
                    ui.painter().circle_filled(dot_r.center(), 5.5, GREEN_SOFT);
                } else if is_wait {
                    ui.painter().circle_filled(dot_r.center(), 5.5, AMBER_SOFT);
                }
                ui.painter().circle_filled(dot_r.center(), 3.8, dot_col);

                // 2. Title + 1 compact subline (folder · branch · cache)
                ui.allocate_ui_with_layout(
                    vec2(col_main_w, 28.0),
                    egui::Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            let (mk_r, _) = ui.allocate_exact_size(vec2(11.0, 11.0), Sense::hover());
                            icons::draw_agent_mark(ui.painter(), mk_r, &sess.agent);
                            ui.label(heading_bold(clip_chars(&sess.project, 20), 12.5));
                        });
                        let subline = build_compact_subline(sess, state.streamer_mode, i18n);
                        ui.label(
                            RichText::new(clip_chars(&subline, 30))
                                .font(FontId::new(10.0, FontFamily::Monospace))
                                .color(FAINT),
                        );
                    },
                );

                // 3. Icon + single-line doing text
                ui.allocate_ui_with_layout(
                    vec2(col_doing_w, 28.0),
                    egui::Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        let (ic, text, col) =
                            resolve_now_line(sess, group_status, state.streamer_mode, i18n);
                        let (ic_r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                        icons::paint_icon(ui.painter(), ic_r, ic, col);
                        ui.add(
                            egui::Label::new(
                                RichText::new(clip_chars(&text, 44)).size(11.5).color(col),
                            )
                            .truncate(),
                        );
                    },
                );

                // 7 <- 6 <- 5 <- 4 right-aligned compact metrics: cost | time | 44px ctx+% | clickable todo
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    // 7. $cost
                    if sess.cost_usd > 0.0 {
                        ui.label(
                            RichText::new(format!("${:.2}", sess.cost_usd))
                                .font(FontId::new(10.5, FontFamily::Monospace))
                                .color(MUTED),
                        );
                    }
                    // 6. time
                    if !sess.age_label.is_empty() {
                        ui.label(
                            RichText::new(&sess.age_label)
                                .font(FontId::new(10.5, FontFamily::Monospace))
                                .color(FAINT),
                        );
                    }
                    // 5. 44px ctx bar + %
                    if sess.ctx_pct > 0.005 {
                        draw_ctx_bar(ui, sess.ctx_pct, i18n);
                    }
                    // 4. clickable todo counter + popover
                    if sess.todos_total > 0 {
                        let done_s = sess.todos_done.to_string();
                        let total_s = sess.todos_total.to_string();
                        let tip = i18n.tr_vars(
                            "lite.todoTitle",
                            &[("done", done_s.as_str()), ("n", total_s.as_str())],
                        );
                        let col = if sess.todos_done == sess.todos_total {
                            GREEN
                        } else {
                            MUTED
                        };
                        let todo_btn = egui::Button::new(
                            RichText::new(format!("{}/{}", sess.todos_done, sess.todos_total))
                                .font(FontId::new(10.5, FontFamily::Monospace))
                                .color(col),
                        )
                        .fill(BADGE_BG)
                        .stroke(Stroke::new(1.0_f32, LINE))
                        .corner_radius(CornerRadius::same(6))
                        .min_size(vec2(34.0, 20.0));
                        let resp = ui.add(todo_btn).on_hover_text(tip);
                        if resp.clicked() {
                            todo_clicked = true;
                            ui.memory_mut(|m| m.toggle_popup(todo_pop_id));
                        }
                        egui::popup_below_widget(
                            ui,
                            todo_pop_id,
                            &resp,
                            egui::PopupCloseBehavior::CloseOnClickOutside,
                            |ui| {
                                ui.set_min_width(220.0);
                                ui.label(heading_bold(
                                    format!("{} ({}/{})", sess.project, sess.todos_done, sess.todos_total),
                                    11.5,
                                ));
                                ui.add_space(4.0);
                                let todos = state
                                    .session_todo_lists
                                    .get(&sess.id)
                                    .map(Vec::as_slice)
                                    .unwrap_or(&[]);
                                if todos.is_empty() {
                                    ui.label(
                                        RichText::new(i18n.tr("drawer.todosEmpty"))
                                            .size(11.0)
                                            .color(MUTED),
                                    );
                                } else {
                                    for item in todos.iter().take(8) {
                                        let mark = if item.done { "✓" } else { "○" };
                                        let c = if item.done { GREEN } else { INK };
                                        ui.label(
                                            RichText::new(format!("{mark} {}", clip_chars(&item.text, 44)))
                                                .size(11.0)
                                                .color(c),
                                        );
                                    }
                                }
                            },
                        );
                    }
                });
            });
        });

    let rect = row_frame.response.rect;
    let row_click = row_frame.response.interact(Sense::click());
    if selected {
        let stripe = Rect::from_min_max(
            pos2(rect.left() + 1.0, rect.top() + 4.0),
            pos2(rect.left() + 4.0, rect.bottom() - 4.0),
        );
        ui.painter()
            .rect_filled(stripe, CornerRadius::same(2), agent_accent(&sess.agent));
    } else if row_click.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(255, 255, 255, 8),
        );
    }
    if row_click.clicked() && !todo_clicked {
        state.selected_session = Some(sess.id.clone());
        state.active_drawer = ActiveDrawer::Session;
    }

    rect.height()
}

fn build_compact_subline(sess: &SessionCard, streamer_mode: bool, i18n: &I18nStore) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(3);
    if streamer_mode {
        parts.push(sess.agent.clone());
    } else if !sess.dir.is_empty() {
        parts.push(folder_tail(&sess.dir).to_owned());
    } else {
        parts.push(sess.agent.clone());
    }
    if let Some(branch) = sess.git_branch.as_deref().filter(|b| !b.is_empty()) {
        if sess.git_dirty > 0 {
            parts.push(format!("{} •{}", clip_chars(branch, 14), sess.git_dirty));
        } else {
            parts.push(clip_chars(branch, 14));
        }
    }
    match sess.cache_warmth {
        CacheWarmth::Warm(mins) => {
            let m = mins.max(1).to_string();
            let raw = i18n.tr_vars("lite.cacheWarm", &[("n", m.as_str())]);
            parts.push(strip_leading_coffee_emoji(&raw).to_owned());
        }
        CacheWarmth::Cold => {
            let raw = i18n.tr("lite.cacheCold");
            parts.push(strip_leading_coffee_emoji(&raw).to_owned());
        }
        CacheWarmth::Unknown => {}
    }
    parts.join(" · ")
}

fn draw_meta_pill(ui: &mut egui::Ui, text: &str, color: Color32, fill: Color32, border: Color32) {
    egui::Frame::NONE
        .fill(fill)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(6, 1))
        .stroke(Stroke::new(1.0_f32, border))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .font(FontId::new(10.0, FontFamily::Monospace))
                    .color(color),
            );
        });
}

fn draw_ctx_bar(ui: &mut egui::Ui, ctx_pct: f32, i18n: &I18nStore) {
    let pct = (ctx_pct.clamp(0.0, 1.0) * 100.0).round() as u32;
    let pct_s = pct.to_string();
    let tip = i18n.tr_vars("lite.ctx", &[("pct", pct_s.as_str())]);
    let bar_col = if pct >= 85 {
        RED
    } else if pct >= 60 {
        AMBER
    } else {
        BLUE
    };

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        ui.label(
            RichText::new(format!("{pct}%"))
                .font(FontId::new(10.0, FontFamily::Monospace))
                .color(FAINT),
        )
        .on_hover_text(&tip);
        let (bar_r, bar_resp) = ui.allocate_exact_size(vec2(44.0, 4.0), Sense::hover());
        ui.painter()
            .rect_filled(bar_r, CornerRadius::same(2), CARD_3);
        let fill_w = (bar_r.width() * ctx_pct.clamp(0.0, 1.0)).max(2.0);
        ui.painter().rect_filled(
            Rect::from_min_size(bar_r.min, vec2(fill_w, 4.0)),
            CornerRadius::same(2),
            bar_col,
        );
        bar_resp.on_hover_text(tip);
    });
}

fn resolve_now_line(
    sess: &SessionCard,
    group_status: &str,
    streamer_mode: bool,
    i18n: &I18nStore,
) -> (IconKind, String, Color32) {
    if streamer_mode {
        return (IconKind::Sparkle, i18n.tr("station.streamerRedacted"), MUTED);
    }
    if group_status == "wait" {
        let text = match &sess.tool {
            Some(what) if !what.is_empty() => {
                let clipped = clip_chars(what, 64);
                i18n.tr_vars("lite.now.waitOn", &[("what", clipped.as_str())])
            }
            _ => i18n.tr("lite.now.wait"),
        };
        return (IconKind::Alert, text, AMBER);
    }
    if group_status == "rest" {
        let text = if !sess.last_reply.is_empty() {
            clip_chars(&sess.last_reply, 110)
        } else if !sess.age_label.is_empty() {
            i18n.tr_vars("activity.doing.resting", &[("time", sess.age_label.as_str())])
        } else {
            i18n.tr("lite.now.done")
        };
        return (IconKind::Check, text, MUTED);
    }
    match &sess.tool {
        Some(tool) if !tool.is_empty() => (
            tool_icon(sess.tool_kind.as_deref()),
            clip_chars(tool, 88),
            INK,
        ),
        _ => (IconKind::Sparkle, i18n.tr("activity.doing.working"), INK),
    }
}

fn draw_code_snippet(ui: &mut egui::Ui, text: &str) {
    egui::Frame::NONE
        .fill(CODE_BG)
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(8, 5))
        .stroke(Stroke::new(1.0_f32, LINE))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(clip_chars(text, 140))
                    .font(FontId::new(10.5, FontFamily::Monospace))
                    .color(INK),
            );
        });
}

fn draw_inline_perm_buttons(
    ui: &mut egui::Ui,
    perm: &PendingPermCard,
    state: &mut UiState,
    i18n: &I18nStore,
) {
    let is_danger = perm.danger.as_deref().is_some_and(|s| !s.is_empty());
    let now = std::time::Instant::now();
    let armed = is_danger && is_perm_armed(&state.perm_danger_armed, &perm.id, now);
    if let Some(dk) = perm.danger.as_deref().filter(|s| !s.is_empty()) {
        let reason = i18n.tr(&format!("perm.danger.{dk}"));
        let note = i18n.tr_vars("perm.dangerNote", &[("reason", &reason)]);
        ui.label(heading_bold(note, 10.5).color(RED));
        ui.add_space(4.0);
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        let allow_label = if armed {
            format!("{} (Y)", i18n.tr("perm.allowAgain"))
        } else {
            format!("{} (Y)", i18n.tr("perm.allow"))
        };
        let allow_fg = if armed { Color32::WHITE } else { ON_GREEN };
        let allow_btn = egui::Button::new(heading_bold(allow_label, 11.5).color(allow_fg))
            .fill(if armed { RED } else { GREEN })
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(7))
            .min_size(vec2(84.0, 26.0));
        if ui.add(allow_btn).clicked()
            && try_arm_or_confirm_perm(&mut state.perm_danger_armed, &perm.id, is_danger, now)
        {
            let id = perm.id.clone();
            state.pending_perms.retain(|x| x.id != id);
            state.push_action(UiAction::DecidePermission {
                id,
                decision: "allow".to_owned(),
            });
        }

        if !is_danger {
            let always_btn = egui::Button::new(
                heading_bold(format!("{} (A)", i18n.tr("perm.always")), 11.5).color(INK),
            )
            .fill(CARD_2)
            .stroke(Stroke::new(1.0_f32, LINE_2))
            .corner_radius(CornerRadius::same(7))
            .min_size(vec2(84.0, 26.0));
            if ui.add(always_btn).clicked() {
                if matches!(state.perm_danger_armed.as_ref(), Some((id, _)) if id == &perm.id) {
                    state.perm_danger_armed = None;
                }
                let id = perm.id.clone();
                state.pending_perms.retain(|x| x.id != id);
                state.push_action(UiAction::DecidePermission {
                    id,
                    decision: "always".to_owned(),
                });
            }
        }

        let deny_btn = egui::Button::new(
            heading_bold(format!("{} (N)", i18n.tr("perm.deny")), 11.5).color(RED),
        )
        .fill(RED_SOFT)
        .stroke(Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(0xFF, 0x5F, 0x5F, 110),
        ))
        .corner_radius(CornerRadius::same(7))
        .min_size(vec2(76.0, 26.0));
        if ui.add(deny_btn).clicked() {
            if matches!(state.perm_danger_armed.as_ref(), Some((id, _)) if id == &perm.id) {
                state.perm_danger_armed = None;
            }
            let id = perm.id.clone();
            state.pending_perms.retain(|x| x.id != id);
            state.push_action(UiAction::DecidePermission {
                id,
                decision: "deny".to_owned(),
            });
        }
    });
}

fn draw_v2_subagent_rows(ui: &mut egui::Ui, sess: &SessionCard, streamer_mode: bool) {
    let start_y = ui.cursor().top();
    let rail_x = ui.min_rect().left() + 26.0;
    egui::Frame::NONE
        .inner_margin(Margin {
            left: 34,
            right: 12,
            top: 2,
            bottom: 6,
        })
        .show(ui, |ui| {
            for sub in sess.subagents.iter().take(4) {
                egui::Frame::NONE
                    .fill(CARD_2)
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let (ic_r, _) =
                                ui.allocate_exact_size(vec2(11.0, 11.0), Sense::hover());
                            icons::paint_icon(ui.painter(), ic_r, IconKind::Users, BLUE);
                            ui.label(heading_bold(clip_chars(&sub.label, 22), 10.5));
                            if !sess.model.is_empty() {
                                draw_meta_pill(
                                    ui,
                                    &clip_chars(&sess.model, 14),
                                    BLUE,
                                    BADGE_BG,
                                    LINE,
                                );
                            }
                            if !streamer_mode && !sub.doing.is_empty() {
                                ui.label(
                                    RichText::new(clip_chars(&sub.doing, 52))
                                        .size(10.0)
                                        .color(MUTED),
                                );
                            }
                        });
                    });
                ui.add_space(3.0);
            }
        });
    let end_y = (ui.cursor().top() - 6.0).max(start_y + 4.0);
    let dashed = Shape::dashed_line(
        &[pos2(rail_x, start_y + 1.0), pos2(rail_x, end_y)],
        Stroke::new(1.0_f32, LINE_2),
        3.0,
        3.0,
    );
    ui.painter().extend(dashed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{CacheWarmth, PendingPermCard, SubagentItem, ViewMode};
    use bevy_egui::egui::{Key, Modifiers, Pos2, Rect, pos2, vec2};
    use std::path::PathBuf;

    fn sample_sessions() -> Vec<SessionCard> {
        vec![
            SessionCard {
                id: "s-work".to_owned(),
                agent: "claude".to_owned(),
                project: "agents-station".to_owned(),
                dir: "D:\\mystation\\agents-station".to_owned(),
                git_branch: Some("feat/lite-board".to_owned()),
                git_dirty: 3,
                cache_warmth: CacheWarmth::Warm(18),
                todos_done: 3,
                todos_total: 5,
                status: "work".to_owned(),
                model: "claude-opus-4-6".to_owned(),
                last_prompt: "Implement 2D Lite board".to_owned(),
                tool: Some("Edit lite_view.rs".to_owned()),
                tool_kind: Some("edit".to_owned()),
                ctx_pct: 0.42,
                cost_usd: 1.42,
                age_label: "2m".to_owned(),
                subagents: vec![SubagentItem {
                    id: "sub-1".to_owned(),
                    label: "shell-inspector".to_owned(),
                    doing: "cargo test -p station-ui".to_owned(),
                }],
                ..Default::default()
            },
            SessionCard {
                id: "s-wait".to_owned(),
                agent: "codex".to_owned(),
                project: "station-core".to_owned(),
                dir: "D:\\mystation\\station-core".to_owned(),
                git_branch: Some("main".to_owned()),
                git_dirty: 0,
                cache_warmth: CacheWarmth::Warm(4),
                todos_done: 1,
                todos_total: 2,
                status: "wait".to_owned(),
                model: "gpt-5.3-codex".to_owned(),
                last_prompt: "Run OTLP tests".to_owned(),
                tool: Some("cargo test -p station-core".to_owned()),
                tool_kind: Some("bash".to_owned()),
                ctx_pct: 0.66,
                cost_usd: 0.68,
                age_label: "1m".to_owned(),
                ..Default::default()
            },
            SessionCard {
                id: "s-rest".to_owned(),
                agent: "opencode".to_owned(),
                project: "station-launcher".to_owned(),
                dir: "D:\\mystation\\launcher".to_owned(),
                git_branch: Some("win32-tray".to_owned()),
                git_dirty: 1,
                cache_warmth: CacheWarmth::Cold,
                status: "rest".to_owned(),
                last_prompt: "Win32 GUI detection".to_owned(),
                last_reply: "Finished Win32 focus check".to_owned(),
                ctx_pct: 0.14,
                cost_usd: 0.19,
                age_label: "9m".to_owned(),
                ..Default::default()
            },
        ]
    }

    fn key_event(key: Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn groups_sessions_by_wait_work_rest_and_elevates_pending_perm_sessions() {
        let sessions = sample_sessions();
        let perms = vec![PendingPermCard {
            id: "p-elevate".to_owned(),
            session_id: "s-work".to_owned(),
            agent: "claude".to_owned(),
            tool: "Bash".to_owned(),
            summary: "cargo test".to_owned(),
            kind: "permission".to_owned(),
            ..Default::default()
        }];

        let grouped = group_sessions(&sessions, &perms, None, "");
        assert_eq!(
            grouped.wait.len(),
            2,
            "s-wait + s-work (with perm) must be in wait"
        );
        assert_eq!(grouped.work.len(), 0);
        assert_eq!(grouped.rest.len(), 1);

        let no_perms = group_sessions(&sessions, &[], None, "");
        assert_eq!(no_perms.wait.len(), 1);
        assert_eq!(no_perms.work.len(), 1);
        assert_eq!(no_perms.rest.len(), 1);
        assert_eq!(
            ordered_session_ids(&no_perms),
            vec!["s-wait".to_owned(), "s-work".to_owned(), "s-rest".to_owned()]
        );
    }

    #[test]
    fn filters_sessions_by_status_tab_and_multi_word_search_across_branch_and_prompt() {
        let sessions = sample_sessions();
        let only_work = group_sessions(&sessions, &[], Some("work"), "");
        assert!(only_work.wait.is_empty());
        assert_eq!(only_work.work.len(), 1);
        assert!(only_work.rest.is_empty());

        let by_branch = group_sessions(&sessions, &[], None, "feat/lite board");
        assert_eq!(by_branch.work.len(), 1);
        assert_eq!(by_branch.work[0].id, "s-work");
        assert!(by_branch.wait.is_empty());
        assert!(by_branch.rest.is_empty());
    }

    #[test]
    fn keyboard_shortcuts_focus_search_navigate_open_and_decide_perms_when_unfocused() {
        let ctx = egui::Context::default();
        let mut state = UiState::with_demo_seed(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        );
        state.selected_session = None;
        state.active_drawer = ActiveDrawer::None;
        let ids = vec![
            "sess-codex-2".to_owned(),
            "sess-claude-1".to_owned(),
            "sess-oc-4".to_owned(),
        ];

        // 1. `/` focuses search
        let mut out = LiteShortcutOutcome::None;
        let raw_slash = egui::RawInput {
            events: vec![key_event(Key::Slash)],
            ..Default::default()
        };
        let _ = ctx.run(raw_slash, |ctx| {
            out = handle_lite_keyboard(ctx, &mut state, &ids, false);
        });
        assert_eq!(out, LiteShortcutOutcome::FocusSearch);
        assert!(state.lite_focus_search_req);

        // 2. ArrowDown selects first, then second; ArrowUp steps back
        let raw_down = egui::RawInput {
            events: vec![key_event(Key::ArrowDown)],
            ..Default::default()
        };
        let _ = ctx.run(raw_down.clone(), |ctx| {
            out = handle_lite_keyboard(ctx, &mut state, &ids, false);
        });
        assert_eq!(
            out,
            LiteShortcutOutcome::SelectSession("sess-codex-2".to_owned())
        );
        assert_eq!(state.selected_session.as_deref(), Some("sess-codex-2"));

        let _ = ctx.run(raw_down, |ctx| {
            out = handle_lite_keyboard(ctx, &mut state, &ids, false);
        });
        assert_eq!(state.selected_session.as_deref(), Some("sess-claude-1"));

        let raw_up = egui::RawInput {
            events: vec![key_event(Key::ArrowUp)],
            ..Default::default()
        };
        let _ = ctx.run(raw_up, |ctx| {
            out = handle_lite_keyboard(ctx, &mut state, &ids, false);
        });
        assert_eq!(state.selected_session.as_deref(), Some("sess-codex-2"));

        // 3. Enter opens ActiveDrawer::Session
        let raw_enter = egui::RawInput {
            events: vec![key_event(Key::Enter)],
            ..Default::default()
        };
        let _ = ctx.run(raw_enter, |ctx| {
            out = handle_lite_keyboard(ctx, &mut state, &ids, false);
        });
        assert_eq!(
            out,
            LiteShortcutOutcome::OpenSession("sess-codex-2".to_owned())
        );
        assert_eq!(state.active_drawer, ActiveDrawer::Session);

        // Close drawer before testing Y/N (shortcuts are suppressed while a drawer is open).
        state.active_drawer = ActiveDrawer::None;

        // 4. Y approves pending perm and emits DecidePermission("allow")
        let raw_y = egui::RawInput {
            events: vec![key_event(Key::Y)],
            ..Default::default()
        };
        let _ = ctx.run(raw_y, |ctx| {
            out = handle_lite_keyboard(ctx, &mut state, &ids, false);
        });
        assert_eq!(
            out,
            LiteShortcutOutcome::DecidePerm {
                id: "perm-1".to_owned(),
                decision: "allow",
            }
        );
        assert!(state.pending_perms.is_empty());
        let actions = state.drain_actions();
        assert!(matches!(
            actions.as_slice(),
            [UiAction::DecidePermission { id, decision }] if id == "perm-1" && decision == "allow"
        ));

        // 5. N denies pending perm
        state.pending_perms.push(PendingPermCard {
            id: "perm-2".to_owned(),
            session_id: "sess-codex-2".to_owned(),
            agent: "codex".to_owned(),
            tool: "Bash".to_owned(),
            summary: "rm -rf tmp".to_owned(),
            kind: "permission".to_owned(),
            ..Default::default()
        });
        let raw_n = egui::RawInput {
            events: vec![key_event(Key::N)],
            ..Default::default()
        };
        let _ = ctx.run(raw_n, |ctx| {
            out = handle_lite_keyboard(ctx, &mut state, &ids, false);
        });
        assert_eq!(
            out,
            LiteShortcutOutcome::DecidePerm {
                id: "perm-2".to_owned(),
                decision: "deny",
            }
        );
    }

    #[test]
    fn keyboard_shortcuts_strictly_blocked_when_search_or_text_input_has_focus() {
        let ctx = egui::Context::default();
        let mut state = UiState::with_demo_seed(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        );
        state.selected_session = Some("sess-claude-1".to_owned());
        state.active_drawer = ActiveDrawer::None;
        let ids = vec!["sess-codex-2".to_owned(), "sess-claude-1".to_owned()];

        // Focus a real TextEdit inside egui so `ctx.wants_keyboard_input()` becomes true.
        let mut text_rect = Rect::NOTHING;
        let raw0 = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 200.0))),
            ..Default::default()
        };
        let _ = ctx.run(raw0, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let r = ui.text_edit_singleline(&mut state.lite_search);
                r.request_focus();
                text_rect = r.rect;
            });
        });

        for key in [
            Key::Y,
            Key::N,
            Key::ArrowDown,
            Key::ArrowUp,
            Key::Slash,
            Key::Enter,
        ] {
            // Re-establish focus before each key (Enter surrenders singleline focus after handling).
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 200.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let r = ui.text_edit_singleline(&mut state.lite_search);
                        r.request_focus();
                    });
                },
            );

            let mut out = LiteShortcutOutcome::FocusSearch;
            let mut input_active = false;
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 200.0))),
                events: vec![key_event(key)],
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let r = ui.text_edit_singleline(&mut state.lite_search);
                    input_active = r.has_focus() || r.lost_focus() || ctx.wants_keyboard_input();
                    out = handle_lite_keyboard(ctx, &mut state, &ids, r.has_focus() || r.lost_focus());
                });
            });
            assert!(
                input_active,
                "TextEdit must be active (has_focus/lost_focus/wants_keyboard_input) for {key:?}"
            );
            assert_eq!(
                out,
                LiteShortcutOutcome::None,
                "key {key:?} MUST be blocked when search input is focused"
            );
        }
        assert_eq!(
            state.pending_perms.len(),
            1,
            "Y/N must NOT resolve perm while typing"
        );
        assert_eq!(state.selected_session.as_deref(), Some("sess-claude-1"));
        assert_eq!(state.active_drawer, ActiveDrawer::None);
        assert!(state.drain_actions().is_empty());
        assert_ne!(text_rect, Rect::NOTHING);
        let _ = Pos2::ZERO;
    }

    #[test]
    fn lite_2d_renders_inside_center_stage_while_keeping_sidebars_visible() {
        let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let bundle = crate::fonts::load_font_bundle(&assets).expect("load_font_bundle");
        let i18n = I18nStore::load_from_assets(&assets, "vi");
        let mut state = UiState::with_demo_seed(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        );
        state.view_mode = ViewMode::Lite2D;

        let ctx = egui::Context::default();
        crate::install_egui_fonts(&ctx, &bundle);
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0))),
            ..Default::default()
        };
        let _ = ctx.run(raw.clone(), |_| {});

        let mut center_rect = Rect::NOTHING;
        let _ = ctx.run(raw, |ctx| {
            center_rect = crate::shell::draw_shell(ctx, &mut state, &i18n);
        });
        assert!(
            center_rect.left().abs() <= 1.0,
            "2D Lite MUST hide left SessionRail so table owns full left width, got left={}",
            center_rect.left()
        );
        assert!(
            (center_rect.right() - 950.0).abs() <= 1.0,
            "2D Lite MUST keep right ActivityPanel (330px at 1280w), got right={}",
            center_rect.right()
        );
        assert!(
            (center_rect.top() - 56.0).abs() <= 1.0,
            "2D Lite MUST keep TopBar (56px), got top={}",
            center_rect.top()
        );
    }

    #[test]
    fn lite_view_i18n_keys_resolve_cleanly_in_en_vi_th() {
        let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let keys = [
            "lite.title",
            "lite.all",
            "lite.wait",
            "lite.work",
            "lite.rest",
            "lite.search",
            "lite.empty",
            "lite.cacheCold",
            "lite.now.wait",
            "lite.now.done",
            "perm.allow",
            "perm.deny",
            "station.approval",
        ];
        for lang in ["en", "vi", "th"] {
            let i18n = I18nStore::load_from_assets(&assets, lang);
            for key in keys {
                let val = i18n.tr(key);
                assert!(!val.is_empty() && val != key, "lang={lang} raw key {key}");
            }
        }
    }

    fn pointer_click_events(pos: Pos2) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ]
    }

    fn find_text_center(shapes: &[egui::epaint::ClippedShape], needle: &str) -> Option<Pos2> {
        for clipped in shapes {
            if let Shape::Text(ts) = &clipped.shape
                && ts.galley.text().contains(needle)
            {
                let rect = Rect::from_min_size(ts.pos, ts.galley.size());
                return Some(rect.center());
            }
        }
        None
    }

    #[test]
    fn pointer_clicking_inline_approve_and_deny_decides_perm_without_opening_session_drawer() {
        let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let bundle = crate::fonts::load_font_bundle(&assets).expect("load_font_bundle");
        let i18n = I18nStore::load_from_assets(&assets, "en");
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(720.0, 720.0));

        // 1. Click inline Allow (Y) button
        let mut state = UiState::with_demo_seed(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        );
        state.active_drawer = ActiveDrawer::None;
        let ctx = egui::Context::default();
        crate::install_egui_fonts(&ctx, &bundle);
        let raw0 = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let _ = ctx.run(raw0.clone(), |_| {});
        let out1 = ctx.run(raw0.clone(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                render_lite_stage_center(ui, &mut state, &i18n);
            });
        });
        let allow_pos = find_text_center(&out1.shapes, "Allow (Y)")
            .expect("expected inline Allow (Y) button text in lite_view");

        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events: pointer_click_events(allow_pos),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_lite_stage_center(ui, &mut state, &i18n);
                });
            },
        );
        assert!(
            state.pending_perms.is_empty(),
            "pointer-clicking Allow (Y) must resolve pending permission"
        );
        assert_eq!(
            state.active_drawer,
            ActiveDrawer::None,
            "pointer-clicking Allow (Y) must NOT be stolen by card click to open SessionDrawer"
        );
        let actions = state.drain_actions();
        assert!(matches!(
            actions.as_slice(),
            [UiAction::DecidePermission { id, decision }] if id == "perm-1" && decision == "allow"
        ));

        // 2. Click inline Deny (N) button
        state.pending_perms.push(PendingPermCard {
            id: "perm-deny".to_owned(),
            session_id: "sess-codex-2".to_owned(),
            agent: "codex".to_owned(),
            tool: "Bash".to_owned(),
            summary: "rm -rf tmp".to_owned(),
            kind: "permission".to_owned(),
            ..Default::default()
        });
        let out2 = ctx.run(raw0, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                render_lite_stage_center(ui, &mut state, &i18n);
            });
        });
        let deny_pos = find_text_center(&out2.shapes, "Deny (N)")
            .expect("expected inline Deny (N) button text in lite_view");
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events: pointer_click_events(deny_pos),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_lite_stage_center(ui, &mut state, &i18n);
                });
            },
        );
        assert!(state.pending_perms.is_empty());
        assert_eq!(state.active_drawer, ActiveDrawer::None);
        let actions2 = state.drain_actions();
        assert!(matches!(
            actions2.as_slice(),
            [UiAction::DecidePermission { id, decision }] if id == "perm-deny" && decision == "deny"
        ));
    }

    #[test]
    fn escape_inside_lite_search_clears_query_and_surrenders_focus() {
        let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let bundle = crate::fonts::load_font_bundle(&assets).expect("load_font_bundle");
        let i18n = I18nStore::load_from_assets(&assets, "en");
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(720.0, 720.0));

        let mut state = UiState::with_demo_seed(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        );
        state.lite_search = "codex".to_owned();
        state.lite_focus_search_req = true;

        let ctx = egui::Context::default();
        crate::install_egui_fonts(&ctx, &bundle);
        let raw0 = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let _ = ctx.run(raw0.clone(), |_| {});
        // Frame 1: focus search box via `lite_focus_search_req`
        let _ = ctx.run(raw0.clone(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                render_lite_stage_center(ui, &mut state, &i18n);
            });
        });
        assert!(ctx.wants_keyboard_input(), "search box must be focused before Esc");

        // Frame 2: press Escape inside focused search box
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![key_event(Key::Escape)],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_lite_stage_center(ui, &mut state, &i18n);
                });
            },
        );
        assert!(
            state.lite_search.is_empty(),
            "Esc in lite search box must clear state.lite_search, got {:?}",
            state.lite_search
        );
        assert!(
            !ctx.wants_keyboard_input(),
            "Esc in lite search box must leave search unfocused"
        );
    }

    #[test]
    fn keyboard_shortcuts_blocked_behind_open_drawer_popover_or_session_rail_enter() {
        use crate::state::TopBarPopover;

        let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let bundle = crate::fonts::load_font_bundle(&assets).expect("load_font_bundle");
        let i18n = I18nStore::load_from_assets(&assets, "en");
        let ctx = egui::Context::default();
        crate::install_egui_fonts(&ctx, &bundle);

        let ids = vec!["sess-codex-2".to_owned(), "sess-claude-1".to_owned()];

        // 1. Open drawer suppresses shortcuts
        let mut state = UiState::with_demo_seed(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        );
        state.active_drawer = ActiveDrawer::Settings;
        let mut out = LiteShortcutOutcome::FocusSearch;
        let _ = ctx.run(
            egui::RawInput {
                events: vec![key_event(Key::Y)],
                ..Default::default()
            },
            |ctx| {
                out = handle_lite_keyboard(ctx, &mut state, &ids, false);
            },
        );
        assert_eq!(out, LiteShortcutOutcome::None);
        assert_eq!(state.pending_perms.len(), 1);

        // 2. Open TopBar popover suppresses shortcuts
        state.active_drawer = ActiveDrawer::None;
        state.open_popover = Some(TopBarPopover::Plan);
        let _ = ctx.run(
            egui::RawInput {
                events: vec![key_event(Key::N)],
                ..Default::default()
            },
            |ctx| {
                out = handle_lite_keyboard(ctx, &mut state, &ids, false);
            },
        );
        assert_eq!(out, LiteShortcutOutcome::None);
        assert_eq!(state.pending_perms.len(), 1);

        // 3. In 2D Lite mode, SessionRail is hidden so its search hint does not appear,
        //    and pressing Enter inside Lite's own search must NOT open SessionDrawer.
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0));
        let mut shell_state = UiState::with_demo_seed(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        );
        shell_state.view_mode = ViewMode::Lite2D;
        shell_state.active_drawer = ActiveDrawer::None;
        let ctx2 = egui::Context::default();
        crate::install_egui_fonts(&ctx2, &bundle);
        let raw_base = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let _ = ctx2.run(raw_base.clone(), |_| {});
        let out_frame = ctx2.run(raw_base.clone(), |ctx| {
            let _ = crate::shell::draw_shell(ctx, &mut shell_state, &i18n);
        });
        assert!(
            find_text_center(&out_frame.shapes, "Search by name or folder").is_none(),
            "SessionRail must stay hidden in 2D Lite mode"
        );
        let lite_search_pos = find_text_center(&out_frame.shapes, "Find a session, project, branch")
            .expect("expected 2D Lite search hint");
        // Focus 2D Lite search by clicking it
        let _ = ctx2.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events: pointer_click_events(lite_search_pos),
                ..Default::default()
            },
            |ctx| {
                let _ = crate::shell::draw_shell(ctx, &mut shell_state, &i18n);
            },
        );
        assert!(ctx2.wants_keyboard_input(), "2D Lite search must be focused");
        // Now press Enter in 2D Lite search
        let _ = ctx2.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![key_event(Key::Enter)],
                ..Default::default()
            },
            |ctx| {
                let _ = crate::shell::draw_shell(ctx, &mut shell_state, &i18n);
            },
        );
        assert_eq!(
            shell_state.active_drawer,
            ActiveDrawer::None,
            "Enter inside 2D Lite search MUST NOT trigger OpenSession on the same frame"
        );
    }

    #[test]
    fn rich_perm_kinds_excluded_from_simple_inline_buttons_and_yn_shortcuts() {
        use std::path::PathBuf;

        let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let bundle = crate::fonts::load_font_bundle(&assets).expect("load_font_bundle");
        let i18n = I18nStore::load_from_assets(&assets, "en");
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0));

        // Every rich kind (ask/plan/denied/stuck/ci) must be excluded from Y/N target picking
        // AND must not render duplicate inline `Allow (Y)` / `Deny (N)` buttons on the session card,
        // while still rendering its rich card via `draw_rich_perm_cards_inline`.
        for kind in ["ask", "plan", "denied", "stuck", "ci"] {
            let mut state = UiState::with_demo_seed(
                station_3d::OfficeLayout::Pro,
                station_3d::BackdropKind::City,
                false,
            );
            state.view_mode = ViewMode::Lite2D;
            state.selected_session = Some("sess-codex-2".to_owned());
            state.pending_perms = vec![PendingPermCard {
                id: format!("rich-{kind}"),
                session_id: "sess-codex-2".to_owned(),
                agent: "codex".to_owned(),
                tool: "AskUserQuestion".to_owned(),
                summary: format!("Rich summary {kind}"),
                kind: kind.to_owned(),
                tool_input: Some(serde_json::json!({
                    "questions": [{
                        "header": "Mode",
                        "question": "Which mode?",
                        "options": [{ "label": "Fast", "description": "Quick run" }]
                    }],
                    "plan": "Step 1: Verify rich card",
                    "ci": { "branch": "main", "workflow": "ci", "failed": ["test"] }
                })),
                ..Default::default()
            }];

            assert_eq!(
                pick_target_perm_id(&state),
                None,
                "kind={kind} must be excluded from Y/N pick_target_perm_id"
            );

            let ctx = egui::Context::default();
            crate::install_egui_fonts(&ctx, &bundle);
            let raw = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let _ = ctx.run(raw.clone(), |_| {});
            let out = ctx.run(raw, |ctx| {
                let _ = crate::shell::draw_shell(ctx, &mut state, &i18n);
            });
            assert!(
                find_text_center(&out.shapes, "Allow (Y)").is_none(),
                "kind={kind} must NOT render duplicate inline Allow (Y) button in 2D Lite"
            );
            assert!(
                find_text_center(&out.shapes, "Deny (N)").is_none(),
                "kind={kind} must NOT render duplicate inline Deny (N) button in 2D Lite"
            );
            if kind == "ask" {
                assert!(
                    find_text_center(&out.shapes, "Which mode?").is_some(),
                    "ask rich card must still render via draw_rich_perm_cards_inline"
                );
            }
        }

        // When both a rich card and a simple perm exist, Y/N picks the simple perm only.
        let mut mixed = UiState::with_demo_seed(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        );
        mixed.selected_session = Some("sess-codex-2".to_owned());
        mixed.pending_perms.insert(
            0,
            PendingPermCard {
                id: "rich-ask-first".to_owned(),
                session_id: "sess-codex-2".to_owned(),
                agent: "codex".to_owned(),
                tool: "AskUserQuestion".to_owned(),
                summary: "Question".to_owned(),
                kind: "ask".to_owned(),
                ..Default::default()
            },
        );
        let picked = pick_target_perm_id(&mixed);
        assert_ne!(picked.as_deref(), Some("rich-ask-first"));
        assert!(picked.is_some(), "simple perm must still be picked");
    }

    #[test]
    fn lite_danger_perm_requires_two_clicks_and_key_a_sends_always_only_when_safe_or_armed() {
        let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let bundle = crate::fonts::load_font_bundle(&assets).expect("load_font_bundle");
        let i18n = I18nStore::load_from_assets(&assets, "en");
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(720.0, 720.0));

        let mut state = UiState::new_live(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        );
        state.sessions.push(SessionCard {
            id: "s-danger".to_owned(),
            agent: "claude".to_owned(),
            project: "proj".to_owned(),
            status: "wait".to_owned(),
            ..Default::default()
        });
        state.selected_session = Some("s-danger".to_owned());
        state.pending_perms.push(PendingPermCard {
            id: "perm-d1".to_owned(),
            session_id: "s-danger".to_owned(),
            agent: "claude".to_owned(),
            tool: "Bash".to_owned(),
            summary: "rm -rf /tmp/x".to_owned(),
            kind: "permission".to_owned(),
            danger: Some("rmRf".to_owned()),
            ..Default::default()
        });

        let ctx = egui::Context::default();
        crate::install_egui_fonts(&ctx, &bundle);
        let raw0 = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let _ = ctx.run(raw0.clone(), |_| {});
        let out1 = ctx.run(raw0.clone(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                render_lite_stage_center(ui, &mut state, &i18n);
            });
        });
        // Always button must be hidden on dangerous perms.
        assert!(find_text_center(&out1.shapes, "Always allow (A)").is_none());
        let allow_pos = find_text_center(&out1.shapes, "Allow (Y)").expect("Allow (Y)");
        // 1st click arms only
        let out_armed = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events: pointer_click_events(allow_pos),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_lite_stage_center(ui, &mut state, &i18n);
                });
            },
        );
        let _ = out_armed;
        assert!(state.drain_actions().is_empty(), "1st click on danger perm must only arm");
        assert_eq!(state.pending_perms.len(), 1);
        let out2 = ctx.run(raw0, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                render_lite_stage_center(ui, &mut state, &i18n);
            });
        });
        let again_pos = find_text_center(&out2.shapes, "Click again to allow (Y)")
            .expect("armed danger Allow label");
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events: pointer_click_events(again_pos),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_lite_stage_center(ui, &mut state, &i18n);
                });
            },
        );
        let acts = state.drain_actions();
        assert!(matches!(
            acts.as_slice(),
            [UiAction::DecidePermission { id, decision }] if id == "perm-d1" && decision == "allow"
        ));

        // Safe perm responds to KeyA with "always"
        state.pending_perms.push(PendingPermCard {
            id: "perm-safe".to_owned(),
            session_id: "s-danger".to_owned(),
            agent: "claude".to_owned(),
            tool: "Read".to_owned(),
            summary: "Cargo.toml".to_owned(),
            kind: "permission".to_owned(),
            ..Default::default()
        });
        let ids = vec!["s-danger".to_owned()];
        let _ = ctx.run(
            egui::RawInput {
                events: vec![key_event(Key::A)],
                ..Default::default()
            },
            |ctx| {
                let outcome = handle_lite_keyboard(ctx, &mut state, &ids, false);
                assert_eq!(
                    outcome,
                    LiteShortcutOutcome::DecidePerm {
                        id: "perm-safe".to_owned(),
                        decision: "always"
                    }
                );
            },
        );
    }

    #[test]
    fn vietnamese_search_folds_d_stroke_and_diacritics_and_lite_hides_left_rail() {
        assert_eq!(crate::fold_search_key("Đà Nẵng 123"), "da nang 123");
        assert!(!crate::shell::should_show_session_rail(ViewMode::Lite2D, 1440.0));
        assert!(crate::shell::should_show_session_rail(ViewMode::Mode3D, 1440.0));
    }

    #[test]
    fn renders_compact_single_row_height_le_52px_and_hides_3d_overlays() {
        let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let bundle = crate::fonts::load_font_bundle(&assets).expect("load_font_bundle");
        let i18n = I18nStore::load_from_assets(&assets, "vi");
        let ctx = egui::Context::default();
        crate::install_egui_fonts(&ctx, &bundle);

        let mut state = UiState::with_demo_seed(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        );
        state.view_mode = ViewMode::Lite2D;
        state.unread_chat = 3;
        state.chat.push(crate::state::ChatMessage {
            id: "m-lite-peek".to_owned(),
            from: "an".to_owned(),
            sender: "An".to_owned(),
            role: "member".to_owned(),
            text: "Should stay hidden in Lite2D".to_owned(),
            ..Default::default()
        });
        state.projected_labels.push(crate::labels3d::ProjectedLabel {
            id: "worker:hidden".to_owned(),
            kind: crate::labels3d::ProjectedLabelKind::WorkerTag,
            priority: crate::labels3d::LabelPriority::WorkingSession,
            screen_pos: pos2(500.0, 300.0),
            depth: 5.0,
            behind_camera: false,
            size: vec2(120.0, 26.0),
            text: "HIDDEN_3D_TAG".to_owned(),
            subtitle: None,
            accent: GREEN,
            status: Some("work".to_owned()),
            session_id: Some("sess-claude-1".to_owned()),
            place_id: None,
            icon: None,
        });

        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0))),
            ..Default::default()
        };
        let mut heights = Vec::new();
        let _ = ctx.run(raw.clone(), |c| {
            egui::CentralPanel::default().show(c, |ui| {
                let _ = render_lite_stage_center_with_row_heights(ui, &mut state, &i18n);
            });
        });
        let _ = ctx.run(raw.clone(), |c| {
            egui::CentralPanel::default().show(c, |ui| {
                heights = render_lite_stage_center_with_row_heights(ui, &mut state, &i18n);
            });
        });
        assert!(!heights.is_empty(), "must render session rows");
        for (i, h) in heights.iter().enumerate() {
            assert!(
                *h <= 52.0,
                "Lite2D row #{i} height {h:.1}px exceeded 52px compact table limit"
            );
        }

        // Verify full shell in Lite2D hides 3D labels and white Zalo peek toast.
        let out_shell = ctx.run(raw, |c| {
            let _ = crate::shell::draw_shell(c, &mut state, &i18n);
        });
        assert!(
            find_text_center(&out_shell.shapes, "HIDDEN_3D_TAG").is_none(),
            "3D projected labels must never paint in Lite2D"
        );
        assert!(
            find_text_center(&out_shell.shapes, "Should stay hidden in Lite2D").is_none(),
            "Zalo chat peek toast must never paint in Lite2D"
        );
    }

    #[test]
    fn danger_perm_blocks_key_a_always_shortcut() {
        let ctx = egui::Context::default();
        let mut state = UiState::default();
        state.pending_perms.push(PendingPermCard {
            id: "perm-danger-lite".to_owned(),
            session_id: "s-1".to_owned(),
            agent: "claude".to_owned(),
            tool: "Bash".to_owned(),
            summary: "rm -rf /tmp/x".to_owned(),
            kind: "permission".to_owned(),
            danger: Some("rm_rf".to_owned()),
            ..Default::default()
        });

        for _ in 0..2 {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0))),
                events: vec![key_event(Key::A)],
                ..Default::default()
            };
            let _ = ctx.run(raw, |c| {
                let _ = handle_lite_keyboard(c, &mut state, &[], false);
            });
        }
        assert!(state.drain_actions().is_empty());
        assert_eq!(state.pending_perms.len(), 1);
    }
}
