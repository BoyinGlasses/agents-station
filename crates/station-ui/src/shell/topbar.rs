use crate::i18n::I18nStore;
use crate::icons::{self, IconKind};
use crate::shell::ShellLayout;
use crate::state::{
    ActiveDrawer, AiAccountEntry, AiAccountsState, GpuPrefUi, TopBarPopover, UiAction, UiState,
    ViewMode,
};
use crate::theme::{
    self, ACCENT_HI, AMBER, BAR, BLUE, CARD, CARD_2, CARD_3, FAINT, GREEN, INK, LINE, LINE_2,
    LOGO, MUTED, RED, SIDE, heading_bold,
};
use bevy_egui::egui::{
    self, Align, Color32, CornerRadius, FontFamily, FontId, Margin, Rect, RichText, Sense, Stroke,
    StrokeKind, vec2,
};
use station_3d::{BackdropKind, ChibiLook, EffectiveQuality, OfficeLayout, QualityTier};
use station_launcher::HarnessStatus;

const ACCENT_SOFT: Color32 = Color32::from_rgba_premultiplied(0x1F, 0x12, 0x0C, 33);
const ACCENT_LINE: Color32 = Color32::from_rgba_premultiplied(0x90, 0x53, 0x39, 153);
const GREEN_SOFT: Color32 = Color32::from_rgba_premultiplied(0x0B, 0x26, 0x17, 28);
const AMBER_SOFT: Color32 = Color32::from_rgba_premultiplied(0x2E, 0x22, 0x0D, 31);
const RED_SOFT: Color32 = Color32::from_rgba_premultiplied(0x31, 0x12, 0x12, 31);
const DEMO_BG: Color32 = Color32::from_rgba_premultiplied(0x0F, 0x18, 0x24, 36);
const DEMO_BORDER: Color32 = Color32::from_rgba_premultiplied(0x35, 0x57, 0x80, 128);
const DEMO_INK: Color32 = Color32::from_rgb(0xBF, 0xDC, 0xFF);
const POPOVER_BG: Color32 = Color32::from_rgb(0x15, 0x1C, 0x27);

const WEATHER_CITIES: &[(&str, &str)] = &[
    ("", "Off"),
    ("hcm", ""),
    ("hn", "Hà Nội"),
    ("dn", "Đà Nẵng"),
    ("hue", "Huế"),
    ("hp", "Hải Phòng"),
    ("ct", "Cần Thơ"),
    ("dl", "Đà Lạt"),
    ("nt", "Nha Trang"),
];

#[derive(Debug, Clone, Copy, Default)]
pub struct TopBarMetrics {
    pub left_max_x: f32,
    pub right_min_x: f32,
}

pub fn draw_topbar(
    ctx: &egui::Context,
    state: &mut UiState,
    i18n: &I18nStore,
    layout: &ShellLayout,
) {
    let _ = draw_topbar_with_metrics(ctx, state, i18n, layout);
}

pub fn draw_topbar_with_metrics(
    ctx: &egui::Context,
    state: &mut UiState,
    i18n: &I18nStore,
    layout: &ShellLayout,
) -> TopBarMetrics {
    let narrow = layout.topbar_height <= 52.0;
    let mut metrics = TopBarMetrics::default();
    egui::TopBottomPanel::top("station_shell_topbar")
        .exact_height(layout.topbar_height)
        .frame(
            egui::Frame::NONE
                .fill(BAR)
                .inner_margin(Margin::symmetric(if narrow { 10 } else { 14 }, 0)),
        )
        .show(ctx, |ui| {
            let panel_rect = ui.max_rect();
            ui.painter().line_segment(
                [panel_rect.left_bottom(), panel_rect.right_bottom()],
                Stroke::new(1.0_f32, LINE),
            );

            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = if narrow { 6.0 } else { 8.0 };

                // Brand logo (#F08A3E) + bold "Agents Station"
                let (logo_rect, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                icons::paint_icon(ui.painter(), logo_rect, IconKind::Logo, LOGO);
                ui.label(heading_bold(
                    i18n.tr("station.brand"),
                    if narrow { 14.0 } else { 15.5 },
                ));

                // Combined HH:MM + weather clock chip (#clock)
                if !narrow {
                    let clock_text = if !state.weather_city.is_empty() {
                        format!(
                            "{} · {}°C {}",
                            state.clock_label, state.weather_temp_c, state.weather_city
                        )
                    } else {
                        state.clock_label.clone()
                    };
                    let clock_tip = if state.weather_desc.is_empty() {
                        i18n.tr("ui.topBar.weather")
                    } else {
                        format!("{}: {}", i18n.tr("ui.topBar.weather"), state.weather_desc)
                    };
                    let resp = draw_clickable_compact_chip(
                        ui,
                        CARD,
                        LINE,
                        CornerRadius::same(7),
                        RichText::new(clock_text)
                            .font(FontId::new(11.5, FontFamily::Monospace))
                            .color(MUTED),
                    );
                    if !state.weather_city.is_empty() && resp.on_hover_text(clock_tip).clicked() {
                        state.settings_tab = 0;
                        state.open_popover = Some(TopBarPopover::Settings);
                    }
                }

                // Single DEMO chip + optional REPLAY chip
                if state.demo_running {
                    draw_compact_chip(
                        ui,
                        DEMO_BG,
                        DEMO_BORDER,
                        CornerRadius::same(99),
                        heading_bold(i18n.tr("station.demoChip"), 10.5).color(DEMO_INK),
                    );
                }
                if state.replay_playing && !narrow {
                    draw_compact_chip(
                        ui,
                        AMBER_SOFT,
                        AMBER,
                        CornerRadius::same(99),
                        heading_bold(i18n.tr("station.replayChip"), 10.5).color(AMBER),
                    );
                }

                // 3D | 2D segmented switch
                draw_view_switch(ui, state, i18n);
                metrics.left_max_x = ui.cursor().left();

                // Right-aligned control-room action cluster (Harnesses moved to SessionRail '+' header)
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = if narrow { 5.0 } else { 7.0 };

                    // Night moon/sun icon button
                    let night_icon = if state.night {
                        IconKind::Moon
                    } else {
                        IconKind::Sun
                    };
                    if topbar_icon_button(ui, night_icon, state.night, 0)
                        .on_hover_text(i18n.tr("ui.topBar.nightTitle"))
                        .clicked()
                    {
                        state.night = !state.night;
                        state.push_action(UiAction::ToggleNight(state.night));
                    }

                    let show_phone = !narrow;
                    if show_phone {
                        let phone_on = state.active_drawer == ActiveDrawer::PhoneQr;
                        if topbar_icon_button(ui, IconKind::Phone, phone_on, 0)
                            .on_hover_text(i18n.tr("ui.topBar.phoneTitle"))
                            .clicked()
                        {
                            state.open_popover = None;
                            state.toggle_drawer(ActiveDrawer::PhoneQr);
                        }
                    }

                    // Settings gear button (popover)
                    let settings_on = state.open_popover == Some(TopBarPopover::Settings);
                    let settings_lbl = (!layout.compact_topbar_labels)
                        .then(|| i18n.tr("ui.topBar.settings"));
                    if topbar_action_button(
                        ui,
                        IconKind::Gear,
                        settings_lbl.as_deref(),
                        settings_on,
                        0,
                    )
                    .on_hover_text(i18n.tr("ui.topBar.settingsTitle"))
                    .clicked()
                    {
                        toggle_popover(state, TopBarPopover::Settings);
                    }

                    // Replay button
                    let replay_lbl = (!layout.compact_topbar_labels)
                        .then(|| i18n.tr("ui.topBar.replay"));
                    if topbar_action_button(
                        ui,
                        IconKind::Rewind,
                        replay_lbl.as_deref(),
                        state.replay_playing,
                        0,
                    )
                    .on_hover_text(i18n.tr("ui.topBar.replayTitle"))
                    .clicked()
                    {
                        state.push_action(UiAction::ToggleReplay);
                    }

                    // Chat button (with numeric red unread badge 1..4 / 5+)
                    let chat_on = state.active_drawer == ActiveDrawer::GroupChat;
                    let chat_lbl =
                        (!layout.compact_topbar_labels).then(|| i18n.tr("chat.open"));
                    if topbar_action_button(
                        ui,
                        IconKind::Chat,
                        chat_lbl.as_deref(),
                        chat_on,
                        state.unread_chat,
                    )
                    .on_hover_text(i18n.tr("chat.openTitle"))
                    .clicked()
                    {
                        state.open_popover = None;
                        state.unread_chat = 0;
                        state.chat_peek_ttl_secs = 0.0;
                        state.toggle_drawer(ActiveDrawer::GroupChat);
                    }

                    // PC / RAM pill (84x6 bar)
                    draw_ram_pill(ui, state, i18n, narrow);

                    // Plan quota pill (84x6 bar + Claude|Codex|Antigravity popover)
                    draw_plan_pill(ui, state, i18n, narrow);

                    metrics.right_min_x = ui.cursor().right();
                });
            });
        });

    draw_active_popover(ctx, state, i18n, layout.topbar_height);
    let _ = draw_chat_peek_toast(ctx, state, layout);
    metrics
}

fn toggle_popover(state: &mut UiState, target: TopBarPopover) {
    state.open_popover = if state.open_popover == Some(target) {
        None
    } else {
        Some(target)
    };
}

fn draw_compact_chip(
    ui: &mut egui::Ui,
    fill: Color32,
    border: Color32,
    cr: CornerRadius,
    text: RichText,
) {
    let _ = draw_clickable_compact_chip(ui, fill, border, cr, text);
}

fn draw_clickable_compact_chip(
    ui: &mut egui::Ui,
    fill: Color32,
    border: Color32,
    cr: CornerRadius,
    text: RichText,
) -> egui::Response {
    let galley = egui::WidgetText::from(text).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::FontSelection::Default,
    );
    let size = vec2(galley.size().x + 16.0, 22.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    ui.painter()
        .rect(rect, cr, fill, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    ui.painter().galley(
        egui::pos2(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        INK,
    );
    resp
}

fn draw_view_switch(ui: &mut egui::Ui, state: &mut UiState, i18n: &I18nStore) {
    egui::Frame::NONE
        .fill(SIDE)
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::same(2))
        .stroke(Stroke::new(1.0_f32, LINE_2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let is_3d = state.view_mode == ViewMode::Mode3D;
                for (active, label_key, tip_key, target) in [
                    (is_3d, "station.view3d", "ui.topBar.view3d", ViewMode::Mode3D),
                    (
                        !is_3d,
                        "station.view2d",
                        "ui.topBar.view2d",
                        ViewMode::Lite2D,
                    ),
                ] {
                    let fill = if active { CARD_3 } else { Color32::TRANSPARENT };
                    let txt_col = if active { INK } else { MUTED };
                    let btn = egui::Button::new(
                        heading_bold(i18n.tr(label_key), 11.5).color(txt_col),
                    )
                    .fill(fill)
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(7))
                    .min_size(vec2(30.0, 24.0));
                    if ui
                        .add(btn)
                        .on_hover_text(i18n.tr(tip_key))
                        .clicked()
                        && state.view_mode != target
                    {
                        state.view_mode = target;
                        state.push_action(UiAction::SetViewMode(target));
                    }
                }
            });
        });
}

fn paint_unread_badge(ui: &egui::Ui, btn_rect: Rect, count: usize) {
    if count == 0 {
        return;
    }
    let label = if count >= 5 {
        "5+".to_owned()
    } else {
        count.to_string()
    };
    let g = ui.painter().layout_no_wrap(
        label,
        FontId::new(9.0, FontFamily::Name(theme::FONT_BOLD.into())),
        Color32::WHITE,
    );
    let bw = (g.size().x + 7.0).max(15.0);
    let bh = 15.0;
    let center = btn_rect.right_top() + vec2(-3.0, 4.0);
    let r = Rect::from_center_size(center, vec2(bw, bh));
    ui.painter().rect_filled(r, CornerRadius::same(8), RED);
    ui.painter()
        .rect_stroke(r, CornerRadius::same(8), Stroke::new(1.5_f32, BAR), StrokeKind::Outside);
    ui.painter().galley(
        egui::pos2(r.center().x - g.size().x * 0.5, r.center().y - g.size().y * 0.5),
        g,
        Color32::WHITE,
    );
}

fn topbar_icon_button(
    ui: &mut egui::Ui,
    kind: IconKind,
    active: bool,
    badge_count: usize,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
    let fill = if active {
        ACCENT_SOFT
    } else if resp.hovered() {
        CARD_2
    } else {
        CARD
    };
    let border = if active { ACCENT_LINE } else { LINE_2 };
    ui.painter()
        .rect(rect, CornerRadius::same(10), fill, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    let icon_rect = Rect::from_center_size(rect.center(), vec2(16.0, 16.0));
    let icon_col = if active { ACCENT_HI } else { INK };
    icons::paint_icon(ui.painter(), icon_rect, kind, icon_col);
    paint_unread_badge(ui, rect, badge_count);
    resp
}

fn topbar_action_button(
    ui: &mut egui::Ui,
    kind: IconKind,
    label: Option<&str>,
    active: bool,
    badge_count: usize,
) -> egui::Response {
    let Some(text) = label else {
        return topbar_icon_button(ui, kind, active, badge_count);
    };
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        FontId::new(12.0, FontFamily::Name(theme::FONT_BOLD.into())),
        INK,
    );
    let w = (12.0 + 16.0 + 7.0 + galley.size().x + 12.0).ceil();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
    let fill = if active {
        ACCENT_SOFT
    } else if resp.hovered() {
        CARD_2
    } else {
        CARD
    };
    let border = if active { ACCENT_LINE } else { LINE_2 };
    ui.painter()
        .rect(rect, CornerRadius::same(10), fill, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    let icon_rect = Rect::from_min_size(
        egui::pos2(rect.left() + 12.0, rect.center().y - 8.0),
        vec2(16.0, 16.0),
    );
    icons::paint_icon(
        ui.painter(),
        icon_rect,
        kind,
        if active { ACCENT_HI } else { INK },
    );
    ui.painter().galley(
        egui::pos2(icon_rect.right() + 7.0, rect.center().y - galley.size().y * 0.5),
        galley,
        INK,
    );
    paint_unread_badge(ui, rect, badge_count);
    resp
}

fn level_colors(pct: f32) -> (Color32, Color32) {
    if pct >= 0.88 {
        (RED, RED_SOFT)
    } else if pct >= 0.70 {
        (AMBER, AMBER_SOFT)
    } else {
        (GREEN, GREEN_SOFT)
    }
}

fn draw_metric_pill(
    ui: &mut egui::Ui,
    dot: Color32,
    halo: Color32,
    label: Option<String>,
    val_text: String,
    pct: f32,
    show_bar: bool,
    active: bool,
) -> egui::Response {
    let label_galley = label.map(|s| {
        ui.painter().layout_no_wrap(
            s,
            FontId::new(12.0, FontFamily::Name(theme::FONT_BOLD.into())),
            INK,
        )
    });
    let val_galley = ui.painter().layout_no_wrap(
        val_text,
        FontId::new(11.5, FontFamily::Proportional),
        MUTED,
    );

    let compact = ui.ctx().screen_rect().width() < 1360.0;
    let pad_x = if compact { 8.0 } else { 12.0 };
    let gap = if compact { 5.0 } else { 8.0 };
    let bar_w = if compact { 44.0 } else { 84.0 };
    let mut w = pad_x + 12.0 + gap; // dot
    if let Some(g) = &label_galley {
        w += g.size().x + gap;
    }
    w += val_galley.size().x;
    if show_bar {
        w += gap + bar_w;
    }
    w += pad_x;

    let (rect, resp) = ui.allocate_exact_size(vec2(w.ceil(), 36.0), Sense::click());
    let fill = if active {
        ACCENT_SOFT
    } else if resp.hovered() {
        CARD_2
    } else {
        CARD
    };
    let border = if active { ACCENT_LINE } else { LINE_2 };
    ui.painter()
        .rect(rect, CornerRadius::same(10), fill, Stroke::new(1.0_f32, border), StrokeKind::Inside);

    let cy = rect.center().y;
    let mut x = rect.left() + pad_x;

    // Status dot + halo
    let dot_center = egui::pos2(x + 6.0, cy);
    ui.painter().circle_filled(dot_center, 6.2, halo);
    ui.painter().circle_filled(dot_center, 3.8, dot);
    x += 12.0 + gap;

    // Label
    if let Some(g) = label_galley {
        let gw = g.size().x;
        let gh = g.size().y;
        ui.painter()
            .galley(egui::pos2(x, cy - gh * 0.5), g, INK);
        x += gw + gap;
    }

    // Value
    let vw = val_galley.size().x;
    let vh = val_galley.size().y;
    ui.painter()
        .galley(egui::pos2(x, cy - vh * 0.5), val_galley, MUTED);
    x += vw + gap;

    // progress bar (84x6 on wide viewports, 44x6 on compact 1280px control room)
    if show_bar {
        let bar_rect = Rect::from_min_size(egui::pos2(x, cy - 3.0), vec2(bar_w, 6.0));
        ui.painter()
            .rect_filled(bar_rect, CornerRadius::same(3), CARD_3);
        let clamped = pct.clamp(0.0, 1.0);
        if clamped > 0.0 {
            let fill_r = Rect::from_min_size(
                bar_rect.min,
                vec2((bar_rect.width() * clamped).max(4.0), 6.0),
            );
            ui.painter()
                .rect_filled(fill_r, CornerRadius::same(3), dot);
        }
    }

    resp
}

fn draw_ram_pill(ui: &mut egui::Ui, state: &mut UiState, i18n: &I18nStore, narrow: bool) {
    let total = state.sys.mem_total_gb;
    let pct = if total > 0.0 {
        (state.sys.mem_used_gb / total).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (dot, halo) = level_colors(pct);
    let active = state.active_drawer == ActiveDrawer::System;
    let val_text = if total > 0.0 {
        let free_gb = (total - state.sys.mem_used_gb).max(0.0);
        let pct_int = (pct * 100.0).round() as u32;
        let pct_s = pct_int.to_string();
        let free_s = format!("{free_gb:.1}");
        i18n.tr_vars(
            "station.ramMini",
            &[("pct", pct_s.as_str()), ("free", free_s.as_str())],
        )
    } else {
        i18n.tr("ui.topBar.measuring")
    };

    let mac_tip = if total > 0.0 {
        let pressure = if state.mac_drawer.mem_pressure.is_empty() {
            if pct >= 0.85 {
                "warn"
            } else {
                "normal"
            }
        } else {
            state.mac_drawer.mem_pressure.as_str()
        };
        format!(
            "{:.1}/{:.1} GB · Swap {:.1}/{:.1} GB · {}\n{}",
            state.sys.mem_used_gb,
            total,
            state.mac_drawer.swap_used_gb,
            state.mac_drawer.swap_total_gb,
            pressure,
            i18n.tr("ui.topBar.macTitle"),
        )
    } else {
        i18n.tr("ui.topBar.macTitle")
    };

    if draw_metric_pill(
        ui,
        dot,
        halo,
        (!narrow).then(|| i18n.tr("ui.topBar.mac")),
        val_text,
        pct,
        !narrow,
        active,
    )
    .on_hover_text(mac_tip)
    .clicked()
    {
        state.open_popover = None;
        state.toggle_drawer(ActiveDrawer::System);
    }
}

fn draw_plan_pill(ui: &mut egui::Ui, state: &mut UiState, i18n: &I18nStore, narrow: bool) {
    let quotas = ProviderQuotas::from_accounts(&state.ai_accounts);
    let Some((pct_u8, win)) = compute_tightest_plan_pct(&quotas) else {
        return;
    };
    let pct = (pct_u8 as f32 / 100.0).clamp(0.0, 1.0);
    let (dot, halo) = level_colors(pct);
    let active = state.open_popover == Some(TopBarPopover::Plan);
    let val_text = format!("{pct_u8}% {win}");

    if draw_metric_pill(
        ui,
        dot,
        halo,
        (!narrow).then(|| i18n.tr("ui.topBar.plan")),
        val_text,
        pct,
        !narrow,
        active,
    )
    .on_hover_text(i18n.tr("ui.topBar.planLimits"))
    .clicked()
    {
        toggle_popover(state, TopBarPopover::Plan);
    }
}

fn draw_active_popover(
    ctx: &egui::Context,
    state: &mut UiState,
    i18n: &I18nStore,
    topbar_height: f32,
) {
    let Some(pop) = state.open_popover else {
        return;
    };
    let anchor_y = topbar_height + 8.0;
    let width = match pop {
        TopBarPopover::Settings => 408.0,
        TopBarPopover::Plan => 340.0,
        TopBarPopover::Apps => 310.0,
    };

    egui::Area::new(egui::Id::new("station_topbar_popover"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::RIGHT_TOP, vec2(-12.0, anchor_y))
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(POPOVER_BG)
                .corner_radius(CornerRadius::same(16))
                .inner_margin(Margin::same(14))
                .stroke(Stroke::new(1.0_f32, LINE_2))
                .show(ui, |ui| {
                    ui.set_width(width);
                    match pop {
                        TopBarPopover::Apps => draw_apps_popover(ui, state, i18n),
                        TopBarPopover::Plan => draw_plan_popover(ui, state, i18n),
                        TopBarPopover::Settings => draw_settings_popover(ui, state, i18n),
                    }
                });
        });
}

fn harness_status_visual<'a>(status: HarnessStatus, i18n: &I18nStore) -> (Color32, String) {
    match status {
        HarnessStatus::RunningHooked => (GREEN, i18n.tr("station.status.running")),
        HarnessStatus::InstalledHooked => (BLUE, i18n.tr("station.status.ready")),
        HarnessStatus::NeedsHook => (AMBER, i18n.tr("station.status.needsHook")),
        HarnessStatus::NotInstalled => (FAINT, i18n.tr("station.status.missing")),
    }
}

fn popover_header(ui: &mut egui::Ui, title: String, state: &mut UiState, i18n: &I18nStore) {
    ui.horizontal(|ui| {
        ui.label(heading_bold(title, 14.5));
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
            if resp.hovered() {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(8), CARD_2);
            }
            icons::paint_icon(
                ui.painter(),
                Rect::from_center_size(rect.center(), vec2(14.0, 14.0)),
                IconKind::Close,
                MUTED,
            );
            if resp.on_hover_text(i18n.tr("common.close")).clicked() {
                state.open_popover = None;
            }
        });
    });
    ui.add_space(6.0);
}

fn draw_apps_popover(ui: &mut egui::Ui, state: &mut UiState, i18n: &I18nStore) {
    popover_header(ui, i18n.tr("station.appsTitle"), state, i18n);

    if state.harnesses.is_empty() {
        ui.label(RichText::new(i18n.tr("station.noApps")).size(12.0).color(MUTED));
    } else {
        let items = state.harnesses.clone();
        for item in items {
            let (dot_col, status_lbl) = harness_status_visual(item.status, i18n);
            let frame_resp = egui::Frame::NONE
                .fill(CARD)
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(10, 8))
                .stroke(Stroke::new(1.0_f32, LINE))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        theme::status_dot(ui, dot_col, 4.0);
                        ui.label(heading_bold(&item.label, 12.5));
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(status_lbl).size(11.0).color(dot_col));
                        });
                    });
                });
            if frame_resp
                .response
                .interact(Sense::click())
                .on_hover_text(i18n.tr("station.clickToOpen"))
                .clicked()
            {
                state.push_action(UiAction::LaunchHarness(item.id.clone()));
                state.open_popover = None;
            }
            ui.add_space(4.0);
        }
    }

    ui.add_space(6.0);
    let add_btn = egui::Button::new(heading_bold(i18n.tr("station.addApp"), 12.0).color(ACCENT_HI))
        .fill(ACCENT_SOFT)
        .stroke(Stroke::new(1.0_f32, ACCENT_LINE))
        .corner_radius(CornerRadius::same(10))
        .min_size(vec2(ui.available_width(), 32.0));
    if ui.add(add_btn).clicked() {
        state.open_popover = None;
        state.active_drawer = ActiveDrawer::AddHarness;
    }
}

fn draw_plan_popover(ui: &mut egui::Ui, state: &mut UiState, i18n: &I18nStore) {
    popover_header(ui, i18n.tr("ai.title"), state, i18n);
    egui::ScrollArea::vertical().max_height(460.0).show(ui, |ui| {
        crate::drawers::accounts::draw_accounts_panel(ui, state, i18n);
    });
}

fn is_peekable_chat_message(m: &crate::state::ChatMessage) -> bool {
    if m.recalled {
        return false;
    }
    let from = m.from.trim().to_ascii_lowercase();
    let role = m.role.trim().to_ascii_lowercase();
    let tag = m.tag.as_deref().unwrap_or("").trim().to_ascii_lowercase();
    if matches!(from.as_str(), "me" | "you" | "sys" | "system")
        || matches!(role.as_str(), "sys" | "system" | "work" | "me")
        || matches!(tag.as_str(), "sys" | "system" | "work")
    {
        return false;
    }
    !m.text.trim().is_empty() || m.sticker.is_some() || m.photo.is_some()
}

pub(crate) fn draw_chat_peek_toast(
    ctx: &egui::Context,
    state: &mut UiState,
    layout: &ShellLayout,
) -> bool {
    if state.view_mode == ViewMode::Lite2D
        || state.unread_chat == 0
        || state.active_drawer == ActiveDrawer::GroupChat
        || state.open_popover.is_some()
    {
        return false;
    }
    let Some(msg) = state
        .chat
        .iter()
        .rev()
        .find(|m| is_peekable_chat_message(m))
        .cloned()
    else {
        return false;
    };
    if state.chat_peek_last_id.as_deref() != Some(msg.id.as_str()) {
        state.chat_peek_last_id = Some(msg.id.clone());
        state.chat_peek_ttl_secs = 4.2;
    }
    if state.chat_peek_ttl_secs <= 0.0 {
        return false;
    }

    const ZALO_WHITE: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
    const ZALO_INK: Color32 = Color32::from_rgb(0x08, 0x1B, 0x3A);
    const ZALO_MUTED: Color32 = Color32::from_rgb(0x52, 0x62, 0x7A);
    const ZALO_BLUE: Color32 = Color32::from_rgb(0x00, 0x68, 0xFF);
    const ZALO_BORDER: Color32 = Color32::from_rgba_premultiplied(0x08, 0x1B, 0x3A, 32);

    egui::Area::new(egui::Id::new("station_chat_peek_toast"))
        .order(egui::Order::Foreground)
        .anchor(
            egui::Align2::RIGHT_TOP,
            vec2(-12.0, layout.topbar_height + 10.0),
        )
        .show(ctx, |ui| {
            let resp = egui::Frame::NONE
                .fill(ZALO_WHITE)
                .corner_radius(CornerRadius::same(14))
                .inner_margin(Margin::symmetric(12, 10))
                .stroke(Stroke::new(1.0_f32, ZALO_BORDER))
                .shadow(egui::Shadow {
                    offset: [0, 4],
                    blur: 14,
                    spread: 0,
                    color: Color32::from_black_alpha(48),
                })
                .show(ui, |ui| {
                    ui.set_width(340.0 - 24.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        // 2x2 chibi avatar cluster matching Zalo Desktop group notification
                        let (cluster_r, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
                        let palette = [
                            Color32::from_rgb(0xEF, 0x8A, 0x5F),
                            Color32::from_rgb(0x00, 0x68, 0xFF),
                            Color32::from_rgb(0x2E, 0xB8, 0x72),
                            Color32::from_rgb(0x8B, 0x5C, 0xF6),
                        ];
                        for (idx, (dx, dy)) in [
                            (9.0, 9.0),
                            (27.0, 9.0),
                            (9.0, 27.0),
                            (27.0, 27.0),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            let c = cluster_r.min + vec2(dx, dy);
                            ui.painter().circle_filled(c, 8.2, palette[idx]);
                            ui.painter().circle_stroke(c, 8.2, Stroke::new(1.2_f32, ZALO_WHITE));
                            let ch = state
                                .sessions
                                .get(idx)
                                .and_then(|s| s.project.chars().next())
                                .unwrap_or(['C', 'X', 'A', 'O'][idx]);
                            let g = ui.painter().layout_no_wrap(
                                ch.to_uppercase().to_string(),
                                FontId::new(8.5, FontFamily::Name(theme::FONT_BOLD.into())),
                                Color32::WHITE,
                            );
                            ui.painter().galley(
                                egui::pos2(c.x - g.size().x * 0.5, c.y - g.size().y * 0.5),
                                g,
                                Color32::WHITE,
                            );
                        }

                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(heading_bold(&msg.sender, 12.0).color(ZALO_INK));
                                if !msg.ts.is_empty() {
                                    ui.label(
                                        RichText::new(&msg.ts)
                                            .font(FontId::new(10.0, FontFamily::Monospace))
                                            .color(ZALO_MUTED),
                                    );
                                }
                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                    let badge = if state.unread_chat >= 5 {
                                        "5+".to_owned()
                                    } else {
                                        state.unread_chat.to_string()
                                    };
                                    egui::Frame::NONE
                                        .fill(ZALO_BLUE)
                                        .corner_radius(CornerRadius::same(9))
                                        .inner_margin(Margin::symmetric(6, 1))
                                        .show(ui, |ui| {
                                            ui.label(
                                                heading_bold(badge, 9.5).color(Color32::WHITE),
                                            );
                                        });
                                });
                            });
                            let raw_body = if !msg.text.trim().is_empty() {
                                msg.text.as_str()
                            } else if msg.sticker.is_some() {
                                "[Sticker]"
                            } else {
                                "[Photo]"
                            };
                            let preview: String = raw_body.chars().take(68).collect();
                            let preview = if raw_body.chars().count() > 68 {
                                format!("{preview}…")
                            } else {
                                preview
                            };
                            ui.label(RichText::new(preview).size(11.5).color(ZALO_MUTED));
                        });
                    });
                })
                .response
                .interact(Sense::click());
            if resp.clicked() {
                state.unread_chat = 0;
                state.chat_peek_ttl_secs = 0.0;
                state.open_popover = None;
                state.active_drawer = ActiveDrawer::GroupChat;
            }
        });
    true
}

fn draw_settings_popover(ui: &mut egui::Ui, state: &mut UiState, i18n: &I18nStore) {
    popover_header(ui, i18n.tr("ui.topBar.settings"), state, i18n);
    egui::ScrollArea::vertical()
        .id_salt("settings_popover_scroll")
        .max_height(460.0)
        .show(ui, |ui| {
            draw_settings_content(ui, state, i18n);
        });
}

/// Shared 4-tab Settings body used by both TopBar Settings popover and `Settings` modal drawer.
pub fn draw_settings_content(ui: &mut egui::Ui, state: &mut UiState, i18n: &I18nStore) {
    // 4 tabs matching SettingsPanel.tsx: Office | Characters | Display | More
    egui::Frame::NONE
        .fill(CARD)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(4))
        .stroke(Stroke::new(1.0_f32, LINE))
        .show(ui, |ui| {
            ui.columns(4, |cols| {
                for (idx, key) in [
                    (0u8, "settings.tabs.office"),
                    (1u8, "settings.tabs.people"),
                    (2u8, "settings.tabs.display"),
                    (3u8, "settings.tabs.more"),
                ] {
                    let active = state.settings_tab == idx;
                    let btn = egui::Button::new(
                        heading_bold(i18n.tr(key), 11.5).color(if active { INK } else { MUTED }),
                    )
                    .fill(if active { ACCENT_SOFT } else { Color32::TRANSPARENT })
                    .stroke(if active {
                        Stroke::new(1.0_f32, ACCENT_LINE)
                    } else {
                        Stroke::NONE
                    })
                    .corner_radius(CornerRadius::same(9))
                    .min_size(vec2(cols[idx as usize].available_width(), 30.0));
                    if cols[idx as usize].add(btn).clicked() {
                        state.settings_tab = idx;
                    }
                }
            });
        });

    ui.add_space(10.0);
    match state.settings_tab {
        0 => draw_settings_office_tab(ui, state, i18n),
        1 => draw_settings_people_tab(ui, state, i18n),
        2 => draw_settings_display_tab(ui, state, i18n),
        _ => draw_settings_more_tab(ui, state, i18n),
    }
}

fn section_heading(ui: &mut egui::Ui, text: String) {
    ui.label(heading_bold(text.to_uppercase(), 10.5).color(FAINT));
    ui.add_space(4.0);
}

fn choice_card(ui: &mut egui::Ui, title: String, sub: String, active: bool) -> egui::Response {
    let frame = egui::Frame::NONE
        .fill(if active { ACCENT_SOFT } else { CARD })
        .corner_radius(CornerRadius::same(11))
        .inner_margin(Margin::symmetric(8, 8))
        .stroke(Stroke::new(1.0_f32, if active { ACCENT_LINE } else { LINE }));
    let resp = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(heading_bold(title, 12.0));
        if !sub.is_empty() {
            ui.label(RichText::new(sub).size(10.5).color(MUTED));
        }
    });
    resp.response.interact(Sense::click())
}

fn draw_layout_preview_thumb(ui: &mut egui::Ui, lay: OfficeLayout, active: bool) {
    let w = ui.available_width().max(72.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
    let bg = if active {
        Color32::from_rgb(0x1E, 0x29, 0x3B)
    } else {
        Color32::from_rgb(0x13, 0x1A, 0x24)
    };
    ui.painter().rect_filled(r, CornerRadius::same(6), bg);
    let desk_col = if active { ACCENT_HI } else { MUTED };
    let rooms = match lay {
        OfficeLayout::Cozy => 2usize,
        OfficeLayout::Pro => 4usize,
        OfficeLayout::Hq => 6usize,
    };
    let cols = if rooms <= 2 { 2 } else { 3 };
    let pad = 5.0;
    let cell_w = ((r.width() - pad * (cols as f32 + 1.0)) / cols as f32).max(10.0);
    let rows = rooms.div_ceil(cols);
    let cell_h = ((r.height() - pad * (rows as f32 + 1.0)) / rows as f32).max(8.0);
    for idx in 0..rooms {
        let cx = (idx % cols) as f32;
        let ry = (idx / cols) as f32;
        let desk = Rect::from_min_size(
            egui::pos2(
                r.left() + pad + cx * (cell_w + pad),
                r.top() + pad + ry * (cell_h + pad),
            ),
            vec2(cell_w, cell_h),
        );
        ui.painter()
            .rect_filled(desk, CornerRadius::same(2), desk_col.linear_multiply(0.55));
    }
}

fn draw_quality_bars(ui: &mut egui::Ui, tier: QualityTier, active: bool) {
    let filled = match tier {
        QualityTier::Low => 1,
        QualityTier::Medium => 2,
        QualityTier::High => 3,
        QualityTier::Auto => 2,
    };
    let (r, _) = ui.allocate_exact_size(vec2(26.0, 14.0), Sense::hover());
    for i in 0..3 {
        let h = 5.0 + i as f32 * 4.0;
        let bx = r.left() + i as f32 * 7.0;
        let bar = Rect::from_min_max(
            egui::pos2(bx, r.bottom() - h),
            egui::pos2(bx + 4.5, r.bottom()),
        );
        let col = if i < filled {
            if active { ACCENT_HI } else { GREEN }
        } else {
            CARD_3
        };
        ui.painter().rect_filled(bar, CornerRadius::same(1), col);
    }
}

fn draw_settings_office_tab(ui: &mut egui::Ui, state: &mut UiState, i18n: &I18nStore) {
    section_heading(ui, i18n.tr("ui.topBar.office"));
    ui.columns(3, |cols| {
        for (i, (lay, name_k, sub_k)) in [
            (OfficeLayout::Cozy, "settings.layouts.cozy.name", "settings.layouts.cozy.sub"),
            (OfficeLayout::Pro, "settings.layouts.pro.name", "settings.layouts.pro.sub"),
            (OfficeLayout::Hq, "settings.layouts.hq.name", "settings.layouts.hq.sub"),
        ]
        .into_iter()
        .enumerate()
        {
            let active = state.layout == lay;
            let resp = egui::Frame::NONE
                .fill(if active { ACCENT_SOFT } else { CARD })
                .corner_radius(CornerRadius::same(11))
                .inner_margin(Margin::symmetric(7, 7))
                .stroke(Stroke::new(1.0_f32, if active { ACCENT_LINE } else { LINE }))
                .show(&mut cols[i], |ui| {
                    ui.set_width(ui.available_width());
                    draw_layout_preview_thumb(ui, lay, active);
                    ui.add_space(4.0);
                    ui.label(heading_bold(i18n.tr(name_k), 11.5));
                    ui.label(RichText::new(i18n.tr(sub_k)).size(10.0).color(MUTED));
                });
            if resp.response.interact(Sense::click()).clicked() {
                state.layout = lay;
                state.view_mode = ViewMode::Mode3D;
                state.push_action(UiAction::SwitchLayout(lay));
            }
        }
    });

    ui.add_space(10.0);
    section_heading(ui, i18n.tr("ui.topBar.scenery"));
    ui.columns(3, |cols| {
        for (i, (bk, name_k, sub_k)) in [
            (BackdropKind::City, "ui.topBar.scenes.city", "ui.topBar.scenes.citySub"),
            (
                BackdropKind::Countryside,
                "ui.topBar.scenes.country",
                "ui.topBar.scenes.countrySub",
            ),
            (BackdropKind::Beach, "ui.topBar.scenes.beach", "ui.topBar.scenes.beachSub"),
        ]
        .into_iter()
        .enumerate()
        {
            if choice_card(&mut cols[i], i18n.tr(name_k), i18n.tr(sub_k), state.backdrop == bk)
                .clicked()
            {
                state.backdrop = bk;
                state.push_action(UiAction::SwitchBackdrop(bk));
            }
        }
    });

    // Time (Auto | Day | Night) inside Office tab matching upstream SettingsPanel.tsx
    ui.add_space(10.0);
    section_heading(ui, i18n.tr("ui.topBar.time"));
    ui.columns(3, |cols| {
        for (i, (mode, name_k, sub_k)) in [
            (None, "settings.times.auto.name", "settings.times.auto.sub"),
            (Some(false), "settings.times.day.name", "settings.times.day.sub"),
            (Some(true), "settings.times.night.name", "settings.times.night.sub"),
        ]
        .into_iter()
        .enumerate()
        {
            if choice_card(
                &mut cols[i],
                i18n.tr(name_k),
                i18n.tr(sub_k),
                state.time_mode_override == mode,
            )
            .clicked()
            {
                state.time_mode_override = mode;
                if let Some(force_night) = mode {
                    state.night = force_night;
                }
                state.push_action(UiAction::SetTimeMode(mode));
            }
        }
    });

    ui.add_space(10.0);
    section_heading(ui, i18n.tr("ui.topBar.weather"));
    if !state.weather_city.is_empty() {
        let wx_now = if state.weather_desc.is_empty() {
            format!("{} · {}°C", state.weather_city, state.weather_temp_c)
        } else {
            format!(
                "{} · {}°C · {}",
                state.weather_city, state.weather_temp_c, state.weather_desc
            )
        };
        egui::Frame::NONE
            .fill(CARD)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(9, 5))
            .stroke(Stroke::new(1.0_f32, LINE))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(wx_now).size(11.0).color(INK));
            });
        ui.add_space(5.0);
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for &(code, fixed_name) in WEATHER_CITIES {
            let label = if code.is_empty() {
                i18n.tr("settings.weatherOff")
            } else if fixed_name.is_empty() {
                i18n.tr("life.weather.hcm")
            } else {
                fixed_name.to_owned()
            };
            let selected = state.weather_city.eq_ignore_ascii_case(code)
                || state.weather_city.eq_ignore_ascii_case(&label);
            let btn = egui::Button::new(
                heading_bold(&label, 11.0).color(if selected { INK } else { MUTED }),
            )
            .fill(if selected { ACCENT_SOFT } else { CARD })
            .stroke(Stroke::new(1.0_f32, if selected { ACCENT_LINE } else { LINE }))
            .corner_radius(CornerRadius::same(99));
            if ui.add(btn).clicked() {
                state.weather_city = label.clone();
                state.push_action(UiAction::SetWeatherCity(code.to_owned()));
            }
        }
    });

    ui.add_space(10.0);
    let mut holiday = state.holiday_decor;
    if toggle_switch_row(ui, i18n.tr("ui.topBar.toggles.season"), &mut holiday) {
        state.holiday_decor = holiday;
        state.push_action(UiAction::SetHolidayDecor(holiday));
    }
}

fn draw_settings_people_tab(ui: &mut egui::Ui, state: &mut UiState, i18n: &I18nStore) {
    section_heading(ui, i18n.tr("ui.topBar.characters"));
    ui.columns(2, |cols| {
        for (i, (look, title_k, sub_k, card_tex)) in [
            (
                ChibiLook::Pixar,
                "ui.topBar.pixar",
                "settings.looks.pixar.sub",
                state.portraits.pixar_card,
            ),
            (
                ChibiLook::Toy,
                "ui.topBar.toy",
                "settings.looks.toy.sub",
                state.portraits.toy_card,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let active = state.chibi_look == look;
            let frame = egui::Frame::NONE
                .fill(if active { ACCENT_SOFT } else { CARD })
                .corner_radius(CornerRadius::same(11))
                .inner_margin(Margin::symmetric(8, 8))
                .stroke(Stroke::new(1.0_f32, if active { ACCENT_LINE } else { LINE }));
            let resp = frame.show(&mut cols[i], |ui| {
                ui.set_width(ui.available_width());
                let card_w = ui.available_width().max(120.0);
                let card_h = (card_w * (260.0 / 360.0)).round();
                let (img_r, _) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::hover());
                ui.painter().rect_filled(img_r, CornerRadius::same(8), CARD_2);
                if let Some(tex_id) = card_tex {
                    ui.painter().image(
                        tex_id,
                        img_r,
                        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                } else {
                    icons::draw_agent_mark(
                        ui.painter(),
                        Rect::from_center_size(img_r.center(), vec2(32.0, 32.0)),
                        if look == ChibiLook::Pixar { "claude" } else { "codex" },
                    );
                }
                ui.add_space(6.0);
                ui.label(heading_bold(i18n.tr(title_k), 12.0));
                ui.label(RichText::new(i18n.tr(sub_k)).size(10.5).color(MUTED));
            });
            if resp.response.interact(Sense::click()).clicked() {
                state.chibi_look = look;
                state.push_action(UiAction::SetChibiLook(look));
            }
        }
    });
    ui.add_space(6.0);
    ui.label(RichText::new(i18n.tr("settings.lookNote")).size(11.0).color(MUTED));
}

fn draw_settings_display_tab(ui: &mut egui::Ui, state: &mut UiState, i18n: &I18nStore) {
    section_heading(ui, i18n.tr("settings.graphics"));
    let tier_cards = [
        (QualityTier::Auto, "settings.q.auto", "settings.qSub.auto"),
        (QualityTier::High, "settings.q.high", "settings.qSub.high"),
        (QualityTier::Medium, "settings.q.medium", "settings.qSub.medium"),
        (QualityTier::Low, "settings.q.low", "settings.qSub.low"),
    ];
    for row in tier_cards.chunks(2) {
        ui.columns(2, |cols| {
            for (i, &(tier, name_k, sub_k)) in row.iter().enumerate() {
                let active = state.quality_tier == tier;
                let resp = egui::Frame::NONE
                    .fill(if active { ACCENT_SOFT } else { CARD })
                    .corner_radius(CornerRadius::same(11))
                    .inner_margin(Margin::symmetric(8, 8))
                    .stroke(Stroke::new(1.0_f32, if active { ACCENT_LINE } else { LINE }))
                    .show(&mut cols[i], |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(heading_bold(i18n.tr(name_k), 12.0));
                            ui.with_layout(
                                egui::Layout::right_to_left(Align::Center),
                                |ui| {
                                    draw_quality_bars(ui, tier, active);
                                },
                            );
                        });
                        ui.label(RichText::new(i18n.tr(sub_k)).size(10.5).color(MUTED));
                    });
                if resp.response.interact(Sense::click()).clicked() {
                    state.quality_tier = tier;
                    state.effective_quality = match tier {
                        QualityTier::High => EffectiveQuality::High,
                        QualityTier::Low => EffectiveQuality::Low,
                        QualityTier::Medium | QualityTier::Auto => EffectiveQuality::Medium,
                    };
                    state.push_action(UiAction::SetQualityTier(tier));
                }
            }
        });
        ui.add_space(4.0);
    }
    let eff_lbl = match state.effective_quality {
        EffectiveQuality::High => i18n.tr("settings.q.high"),
        EffectiveQuality::Medium => i18n.tr("settings.q.medium"),
        EffectiveQuality::Low => i18n.tr("settings.q.low"),
    };
    ui.label(
        RichText::new(i18n.tr_vars("settings.qNow", &[("level", eff_lbl.as_str())]))
            .size(10.5)
            .color(MUTED),
    );

    ui.add_space(10.0);
    let mut zones = state.show_zone_chips;
    if toggle_switch_row(ui, i18n.tr("ui.topBar.toggles.zones"), &mut zones) {
        state.show_zone_chips = zones;
        state.push_action(UiAction::SetZoneChips(zones));
    }
    let follow_lbl = match i18n.lang.as_str() {
        "vi" => "Theo dõi nhân vật được chọn",
        "th" => "ติดตามตัวละครที่เลือก",
        _ => "Follow selected character",
    };
    let mut follow = state.follow_action;
    if toggle_switch_row(ui, follow_lbl.to_owned(), &mut follow) {
        state.follow_action = follow;
        state.push_action(UiAction::SetFollowAction(follow));
    }

    // Sound mute + volume slider
    let mut sound = state.sound_on;
    if toggle_switch_row(ui, i18n.tr("ui.topBar.toggles.sound"), &mut sound) {
        state.sound_on = sound;
        state.push_action(UiAction::SetSound(sound));
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new("🔊").size(11.0).color(MUTED));
        if ui
            .add(egui::Slider::new(&mut state.sfx_volume, 0.0..=1.0).show_value(false))
            .changed()
        {
            state.push_action(UiAction::SetSfxVolume(state.sfx_volume));
        }
    });

    // 2-column Language grid
    ui.add_space(8.0);
    section_heading(ui, i18n.tr("settings.language"));
    let langs = [
        ("en", "station.langNames.en"),
        ("vi", "station.langNames.vi"),
        ("th", "station.langNames.th"),
    ];
    for row in langs.chunks(2) {
        ui.columns(2, |cols| {
            for (i, &(code, name_k)) in row.iter().enumerate() {
                let active = i18n.lang == code;
                if choice_card(&mut cols[i], code.to_uppercase(), i18n.tr(name_k), active).clicked()
                {
                    state.push_action(UiAction::SetLang(code.to_owned()));
                }
            }
        });
        ui.add_space(4.0);
    }

    ui.add_space(8.0);
    section_heading(ui, i18n.tr("station.gpu"));
    ui.columns(3, |cols| {
        for (i, (pref, key)) in [
            (GpuPrefUi::Auto, "station.gpuOpt.auto"),
            (GpuPrefUi::Integrated, "station.gpuOpt.integrated"),
            (GpuPrefUi::Discrete, "station.gpuOpt.discrete"),
        ]
        .into_iter()
        .enumerate()
        {
            let active = state.gpu_pref == pref;
            if choice_card(&mut cols[i], i18n.tr(key), String::new(), active).clicked() {
                state.gpu_pref = pref;
                state.push_action(UiAction::SetGpuPref(pref));
            }
        }
    });

    ui.add_space(8.0);
    let mut streamer = state.streamer_mode;
    if toggle_switch_row(ui, i18n.tr("ui.topBar.toggles.stream"), &mut streamer) {
        state.streamer_mode = streamer;
        state.push_action(UiAction::SetStreamerMode(streamer));
    }
}

fn draw_settings_more_tab(ui: &mut egui::Ui, state: &mut UiState, i18n: &I18nStore) {
    // 1. Notify (phone + bell + tool toasts)
    section_heading(ui, "Notify".to_owned());
    let mut notify_perm = state.notify_perm;
    if toggle_switch_row(ui, i18n.tr("ui.topBar.toggles.perm"), &mut notify_perm) {
        state.notify_perm = notify_perm;
        state.push_action(UiAction::SetNotifyPerm(notify_perm));
    }
    let mut phone_approve = state.phone_modal.phone_approve;
    if toggle_switch_row(ui, "Phone approve push".to_owned(), &mut phone_approve) {
        state.phone_modal.phone_approve = phone_approve;
        state.push_action(UiAction::TogglePhoneApprove(phone_approve));
    }
    let toasts_lbl = match i18n.lang.as_str() {
        "vi" => "Hiện thông báo công cụ",
        "th" => "แสดงการแจ้งเตือนเครื่องมือ",
        _ => "Tool activity toasts",
    };
    let mut tool_toasts = state.show_tool_toasts;
    if toggle_switch_row(ui, toasts_lbl.to_owned(), &mut tool_toasts) {
        state.show_tool_toasts = tool_toasts;
        state.push_action(UiAction::SetToolToasts(tool_toasts));
    }

    // 2. Prompt helper (coach)
    ui.add_space(6.0);
    section_heading(ui, "Prompt helper".to_owned());
    let mut coach = state.prompt_coach_on;
    if toggle_switch_row(ui, "Prompt coach hints".to_owned(), &mut coach) {
        state.prompt_coach_on = coach;
        state.push_action(UiAction::SetPromptCoach(coach));
    }

    // 3. #st-models (main / sub / split policy aligned to station-core MAIN_MODELS/SUB_MODELS)
    ui.add_space(6.0);
    section_heading(ui, i18n.tr("settings.models.title"));
    egui::Frame::NONE
        .fill(CARD)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 7))
        .stroke(Stroke::new(1.0_f32, LINE))
        .show(ui, |ui| {
            let lbl_default = i18n.tr("settings.models.opt.default");
            let lbl_same = i18n.tr("settings.models.opt.same");
            let lbl_opus = i18n.tr("settings.models.opt.opus");
            let lbl_sonnet = i18n.tr("settings.models.opt.sonnet");
            let lbl_haiku = i18n.tr("settings.models.opt.haiku");
            let main_opts = [
                ("", lbl_default.as_str()),
                ("opus", lbl_opus.as_str()),
                ("sonnet", lbl_sonnet.as_str()),
            ];
            let sub_opts = [
                ("", lbl_same.as_str()),
                ("sonnet", lbl_sonnet.as_str()),
                ("haiku", lbl_haiku.as_str()),
                ("opus", lbl_opus.as_str()),
            ];
            let mut changed = false;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                ui.label(RichText::new(i18n.tr("settings.models.main")).size(10.5).color(MUTED));
                for &(val, lbl) in &main_opts {
                    if ui.selectable_label(state.model_policy_main == val, lbl).clicked() {
                        state.model_policy_main = val.to_owned();
                        changed = true;
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                ui.label(RichText::new(i18n.tr("settings.models.sub")).size(10.5).color(MUTED));
                for &(val, lbl) in &sub_opts {
                    if ui.selectable_label(state.model_policy_sub == val, lbl).clicked() {
                        state.model_policy_sub = val.to_owned();
                        changed = true;
                    }
                }
            });
            if ui.checkbox(&mut state.model_policy_split, i18n.tr("settings.models.split")).changed() {
                changed = true;
            }
            if changed {
                state.push_action(UiAction::SaveModelPolicy {
                    main: state.model_policy_main.clone(),
                    sub: state.model_policy_sub.clone(),
                    split_enabled: state.model_policy_split,
                });
            }
        });

    // 4. #st-loop (stuck loop guard tries / mins aligned to LOOP_N / LOOP_MIN)
    ui.add_space(6.0);
    section_heading(ui, i18n.tr("settings.loop.title"));
    egui::Frame::NONE
        .fill(CARD)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 7))
        .stroke(Stroke::new(1.0_f32, LINE))
        .show(ui, |ui| {
            let mut loop_changed = false;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                ui.label(RichText::new(i18n.tr("settings.loop.after")).size(10.5).color(MUTED));
                for &n in &[2u8, 3, 4, 5] {
                    if ui.selectable_label(state.loop_max_tries == n, n.to_string()).clicked() {
                        state.loop_max_tries = n;
                        loop_changed = true;
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                ui.label(RichText::new(i18n.tr("settings.loop.costAfter")).size(10.5).color(MUTED));
                for &m in &[5u16, 10, 20, 30] {
                    if ui.selectable_label(state.loop_max_mins == m, format!("{m}m")).clicked() {
                        state.loop_max_mins = m;
                        loop_changed = true;
                    }
                }
            });
            if loop_changed {
                state.push_action(UiAction::SaveLoopPolicy {
                    max_tries: state.loop_max_tries,
                    max_mins: state.loop_max_mins,
                });
            }
        });

    // 5. #st-macapprove (Desktop approve prompt)
    ui.add_space(6.0);
    section_heading(ui, "Desktop approve".to_owned());
    let mut mac_approve = state.mac_approve_on;
    if toggle_switch_row(ui, "Approve holds on desktop".to_owned(), &mut mac_approve) {
        state.mac_approve_on = mac_approve;
        state.push_action(UiAction::SetMacApprove(mac_approve));
    }

    // 6. #st-farewell (14 | 30 | 60 | 90d)
    ui.add_space(6.0);
    section_heading(ui, "Farewell retention".to_owned());
    ui.columns(4, |cols| {
        for (i, days) in [14u16, 30, 60, 90].into_iter().enumerate() {
            let active = state.farewell_days == days;
            let btn = egui::Button::new(
                heading_bold(format!("{days}d"), 11.0).color(if active { INK } else { MUTED }),
            )
            .fill(if active { ACCENT_SOFT } else { CARD })
            .stroke(Stroke::new(1.0_f32, if active { ACCENT_LINE } else { LINE }))
            .corner_radius(CornerRadius::same(8))
            .min_size(vec2(cols[i].available_width(), 26.0));
            if cols[i].add(btn).clicked() {
                state.farewell_days = days;
                state.push_action(UiAction::SetFarewellDays(days));
            }
        }
    });

    // 7. #st-cache (Cache cold warning) + behaviour & quarterly drill
    ui.add_space(6.0);
    section_heading(ui, "Cache & behaviour".to_owned());
    let mut cache_alert = state.cache_alert_on;
    if toggle_switch_row(ui, "Prompt cache expiry alert".to_owned(), &mut cache_alert) {
        state.cache_alert_on = cache_alert;
        state.push_action(UiAction::SetCacheAlert(cache_alert));
    }
    let mut close_tray = state.auto_close_tray;
    if toggle_switch_row(ui, i18n.tr("station.closeToTray"), &mut close_tray) {
        state.auto_close_tray = close_tray;
        state.push_action(UiAction::SetAutoCloseTray(close_tray));
    }
    let mut auto_cam = state.auto_cam;
    if toggle_switch_row(ui, i18n.tr("ui.topBar.toggles.autocam"), &mut auto_cam) {
        state.auto_cam = auto_cam;
        state.push_action(UiAction::SetAutoCam(auto_cam));
    }
    let mut q_drill = state.quarterly_drill_on;
    if toggle_switch_row(ui, "Quarterly fire drill".to_owned(), &mut q_drill) {
        state.quarterly_drill_on = q_drill;
        state.push_action(UiAction::SetQuarterlyDrill(q_drill));
    }

    ui.add_space(8.0);
    let action_btn = |ui: &mut egui::Ui, label: String, accent: bool| {
        ui.add(
            egui::Button::new(heading_bold(label, 12.0).color(if accent { ACCENT_HI } else { INK }))
                .fill(if accent { ACCENT_SOFT } else { CARD_2 })
                .stroke(Stroke::new(1.0_f32, if accent { ACCENT_LINE } else { LINE_2 }))
                .corner_radius(CornerRadius::same(10))
                .min_size(vec2(ui.available_width(), 32.0)),
        )
    };

    if action_btn(ui, i18n.tr("tips.again"), false).clicked() {
        state.guided_tour_active = true;
        state.guided_tour_step = 0;
        state.open_popover = None;
        state.active_drawer = ActiveDrawer::None;
        state.push_action(UiAction::FocusTourProp(0));
    }
    ui.add_space(5.0);

    let drill_label = match i18n.lang.as_str() {
        "vi" => "🔥 Diễn tập PCCC",
        "th" => "🔥 ซ้อมหนีไฟ",
        _ => "🔥 Fire drill",
    };
    if action_btn(ui, drill_label.to_owned(), false).clicked() {
        state.open_popover = None;
        state.push_action(UiAction::TriggerFireDrill);
    }
    ui.add_space(5.0);

    let demo_lbl = if state.demo_running {
        format!("● {} ({})", i18n.tr("station.demoChip"), i18n.tr("common.close"))
    } else {
        i18n.tr("station.demoChip")
    };
    if action_btn(ui, demo_lbl, state.demo_running).clicked() {
        state.open_popover = None;
        state.push_action(UiAction::ToggleDemo);
    }
    ui.add_space(5.0);

    let csgt_lbl = format!("{} — {}", i18n.tr("world.csgt.chip"), i18n.tr("world.csgt.name"));
    if action_btn(ui, csgt_lbl, false).clicked() {
        state.open_popover = None;
        state.csgt_modal_open = true;
    }
    ui.add_space(5.0);

    let panel_lbl = format!("/panel — {}", i18n.tr("ui.topBar.view2d"));
    if action_btn(ui, panel_lbl, false).clicked() {
        state.open_popover = None;
        state.view_mode = ViewMode::PanelCompact;
        state.push_action(UiAction::SetViewMode(ViewMode::PanelCompact));
    }
    ui.add_space(5.0);

    if action_btn(ui, i18n.tr("station.tray"), false).clicked() {
        state.open_popover = None;
        state.push_action(UiAction::MinimizeToTray);
    }
}

fn toggle_switch_row(ui: &mut egui::Ui, label: String, value: &mut bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(12.0).color(INK));
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 20.0), Sense::click());
            if resp.clicked() {
                *value = !*value;
                changed = true;
            }
            let track = if *value { GREEN } else { CARD_3 };
            ui.painter()
                .rect_filled(rect, CornerRadius::same(10), track);
            let knob_x = if *value {
                rect.right() - 10.0
            } else {
                rect.left() + 10.0
            };
            let knob_col = if *value {
                Color32::WHITE
            } else {
                Color32::from_rgb(0xC8, 0xD0, 0xDD)
            };
            ui.painter()
                .circle_filled(egui::pos2(knob_x, rect.center().y), 7.0, knob_col);
        });
    });
    ui.add_space(4.0);
    changed
}

/// Compact inline harness launcher strip for 2D Lite mode.
pub fn draw_launcher_inline(ui: &mut egui::Ui, state: &mut UiState, i18n: &I18nStore) {
    ui.horizontal_wrapped(|ui| {
        ui.label(heading_bold(i18n.tr("station.apps"), 11.5).color(MUTED));
        ui.separator();
        let items = state.harnesses.clone();
        for item in items {
            let (dot_col, status_lbl) = harness_status_visual(item.status, i18n);
            let frame_resp = egui::Frame::NONE
                .fill(CARD)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(9, 4))
                .stroke(Stroke::new(1.0_f32, LINE_2))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        theme::status_dot(ui, dot_col, 3.6);
                        ui.label(RichText::new(&item.label).size(11.5).color(INK));
                    });
                });
            if frame_resp
                .response
                .interact(Sense::click())
                .on_hover_text(format!("{} ({status_lbl})", item.label))
                .clicked()
            {
                state.push_action(UiAction::LaunchHarness(item.id.clone()));
            }
        }
        let add_btn = egui::Button::new(heading_bold(i18n.tr("station.addApp"), 11.5).color(ACCENT_HI))
            .fill(ACCENT_SOFT)
            .stroke(Stroke::new(1.0_f32, ACCENT_LINE))
            .corner_radius(CornerRadius::same(8));
        if ui.add(add_btn).clicked() {
            state.toggle_drawer(ActiveDrawer::AddHarness);
        }
    });
}

#[derive(Debug, Clone, Default)]
pub struct ProviderQuotas {
    pub claude_5h: Option<u8>,
    pub claude_7d: Option<u8>,
    pub codex_5h: Option<u8>,
    pub codex_7d: Option<u8>,
    pub ag_pct: Option<u8>,
}

impl ProviderQuotas {
    pub fn from_accounts(accts: &AiAccountsState) -> Self {
        fn pick_acct(list: &[AiAccountEntry]) -> Option<&AiAccountEntry> {
            list.iter().find(|a| a.active).or_else(|| list.first())
        }
        fn round_pct(v: f32) -> u8 {
            v.clamp(0.0, 100.0).round() as u8
        }
        fn extract_5h_7d(acct: Option<&AiAccountEntry>) -> (Option<u8>, Option<u8>) {
            let Some(acct) = acct else {
                return (None, None);
            };
            let mut w5h: Option<u8> = None;
            let mut w7d: Option<u8> = None;
            for w in &acct.windows {
                let k = w.key.to_ascii_lowercase();
                if k == "session" || k.contains("5h") || k.contains("five") {
                    w5h = Some(w5h.unwrap_or(0).max(round_pct(w.pct)));
                } else if k.contains("7d") || k.contains("week") {
                    w7d = Some(w7d.unwrap_or(0).max(round_pct(w.pct)));
                }
            }
            (w5h, w7d)
        }

        let (claude_5h, claude_7d) = extract_5h_7d(pick_acct(&accts.claude));
        let (codex_5h, codex_7d) = extract_5h_7d(pick_acct(&accts.codex));
        let ag_pct = pick_acct(&accts.ag)
            .and_then(|a| a.windows.iter().map(|w| round_pct(w.pct)).max());

        Self {
            claude_5h,
            claude_7d,
            codex_5h,
            codex_7d,
            ag_pct,
        }
    }
}

/// Returns `(tightest_pct, window_label)` across configured provider quota windows.
pub fn compute_tightest_plan_pct(q: &ProviderQuotas) -> Option<(u8, &'static str)> {
    [
        q.claude_5h.map(|p| (p, "5h")),
        q.claude_7d.map(|p| (p, "7d")),
        q.codex_5h.map(|p| (p, "5h")),
        q.codex_7d.map(|p| (p, "7d")),
        q.ag_pct.map(|p| (p, "AG")),
    ]
    .into_iter()
    .flatten()
    .max_by_key(|(pct, _)| *pct)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_pill_uses_real_quota_not_usd_and_settings_defaults_to_high() {
        assert_eq!(compute_tightest_plan_pct(&ProviderQuotas::default()), None);
        let q = ProviderQuotas {
            claude_5h: Some(42),
            claude_7d: Some(81),
            ..Default::default()
        };
        assert_eq!(compute_tightest_plan_pct(&q), Some((81, "7d")));
        assert_eq!(
            UiState::default().quality_tier,
            station_3d::QualityTier::High
        );
        let demo = UiState::with_demo_seed(OfficeLayout::Pro, BackdropKind::City, false);
        assert_eq!(
            compute_tightest_plan_pct(&ProviderQuotas::from_accounts(&demo.ai_accounts)),
            Some((41, "7d"))
        );
    }

    #[test]
    fn settings_content_renders_all_four_tabs_without_panicking() {
        let assets = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let bundle = crate::fonts::load_font_bundle(&assets).expect("load_font_bundle");
        let i18n = I18nStore::load_from_assets(&assets, "en");
        let ctx = egui::Context::default();
        crate::install_egui_fonts(&ctx, &bundle);
        let mut state = UiState::with_demo_seed(OfficeLayout::Pro, BackdropKind::City, false);
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(1280.0, 720.0))),
            ..Default::default()
        };
        for tab in 0..4u8 {
            state.settings_tab = tab;
            let out = ctx.run(raw.clone(), |c| {
                egui::CentralPanel::default().show(c, |ui| {
                    draw_settings_content(ui, &mut state, &i18n);
                });
            });
            assert!(!out.shapes.is_empty(), "settings tab {tab} rendered empty");
        }
    }

    #[test]
    fn chat_peek_ignores_self_me_auto_hides_and_hides_in_lite2d() {
        let assets = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let bundle = crate::fonts::load_font_bundle(&assets).expect("load_font_bundle");
        let ctx = egui::Context::default();
        crate::install_egui_fonts(&ctx, &bundle);
        let layout = crate::shell::compute_shell_layout(1280.0, false, false);
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(1280.0, 720.0))),
            ..Default::default()
        };

        let mut state = UiState::new_live(OfficeLayout::Pro, BackdropKind::City, false);
        state.unread_chat = 2;
        state.chat = vec![
            crate::state::ChatMessage {
                id: "m-me".to_owned(),
                from: "me".to_owned(),
                sender: "Me".to_owned(),
                text: "self message".to_owned(),
                ..Default::default()
            },
            crate::state::ChatMessage {
                id: "m-sys".to_owned(),
                from: "bot".to_owned(),
                sender: "System".to_owned(),
                role: "sys".to_owned(),
                text: "sys notice".to_owned(),
                ..Default::default()
            },
            crate::state::ChatMessage {
                id: "m-work".to_owned(),
                from: "claude".to_owned(),
                sender: "Claude".to_owned(),
                tag: Some("work".to_owned()),
                text: "work card".to_owned(),
                ..Default::default()
            },
        ];
        let mut shown = true;
        let _ = ctx.run(raw.clone(), |c| {
            shown = draw_chat_peek_toast(c, &mut state, &layout);
        });
        assert!(!shown, "peek must skip me/sys/work messages");

        // Add a real peer chat message -> should show with 4.2s TTL
        state.chat.push(crate::state::ChatMessage {
            id: "m-peer".to_owned(),
            from: "an".to_owned(),
            sender: "An".to_owned(),
            role: "member".to_owned(),
            text: "Trưa nay ăn bún bò nhé!".to_owned(),
            ts: "11:45".to_owned(),
            ..Default::default()
        });
        let _ = ctx.run(raw.clone(), |c| {
            shown = draw_chat_peek_toast(c, &mut state, &layout);
        });
        assert!(shown, "peer message must show white Zalo peek toast");
        assert!((state.chat_peek_ttl_secs - 4.2).abs() < 0.01);

        // Hidden in Lite2D mode
        state.view_mode = ViewMode::Lite2D;
        let _ = ctx.run(raw.clone(), |c| {
            shown = draw_chat_peek_toast(c, &mut state, &layout);
        });
        assert!(!shown, "chat peek must never render in Lite2D");

        // Auto-hides after 4.2s
        state.view_mode = ViewMode::Mode3D;
        state.tick_toasts(4.3);
        let _ = ctx.run(raw, |c| {
            shown = draw_chat_peek_toast(c, &mut state, &layout);
        });
        assert!(!shown, "chat peek must auto-hide after 4.2s");
    }

    #[test]
    fn topbar_1280px_vi_has_zero_left_right_overlap() {
        let assets = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let bundle = crate::fonts::load_font_bundle(&assets).expect("load_font_bundle");
        let ctx = egui::Context::default();
        crate::install_egui_fonts(&ctx, &bundle);
        let layout = crate::shell::compute_shell_layout(1280.0, false, false);
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(1280.0, 720.0))),
            ..Default::default()
        };

        for lang in ["en", "vi", "th"] {
            let i18n = I18nStore::load_from_assets(&assets, lang);
            let mut state = UiState::with_demo_seed(OfficeLayout::Pro, BackdropKind::City, false);
            state.weather_city = "Hà Nội".to_owned();
            let mut metrics = TopBarMetrics::default();
            // Run 2 frames so egui font metrics settle.
            let _ = ctx.run(raw.clone(), |c| {
                let _ = draw_topbar_with_metrics(c, &mut state, &i18n, &layout);
            });
            let _ = ctx.run(raw.clone(), |c| {
                metrics = draw_topbar_with_metrics(c, &mut state, &i18n, &layout);
            });
            assert!(
                metrics.left_max_x + 8.0 <= metrics.right_min_x,
                "TopBar overlap at 1280px ({lang}): left_max_x={} right_min_x={}",
                metrics.left_max_x,
                metrics.right_min_x
            );
        }
    }

    #[test]
    fn settings_more_exposes_all_7_control_groups_and_persists_streamer() {
        let assets = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let bundle = crate::fonts::load_font_bundle(&assets).expect("load_font_bundle");
        let i18n = I18nStore::load_from_assets(&assets, "en");
        let ctx = egui::Context::default();
        crate::install_egui_fonts(&ctx, &bundle);
        let mut state = UiState::with_demo_seed(OfficeLayout::Pro, BackdropKind::City, false);
        state.settings_tab = 3;
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(460.0, 1200.0))),
            ..Default::default()
        };
        let _ = ctx.run(raw.clone(), |c| {
            egui::CentralPanel::default().show(c, |ui| {
                draw_settings_content(ui, &mut state, &i18n);
            });
        });
        let out = ctx.run(raw, |c| {
            egui::CentralPanel::default().show(c, |ui| {
                draw_settings_content(ui, &mut state, &i18n);
            });
        });

        fn collect_texts(shape: &egui::Shape, buf: &mut String) {
            match shape {
                egui::Shape::Text(t) => {
                    buf.push_str(t.galley.text());
                    buf.push('\n');
                }
                egui::Shape::Vec(v) => {
                    for s in v {
                        collect_texts(s, buf);
                    }
                }
                _ => {}
            }
        }
        let mut all_text = String::new();
        for s in &out.shapes {
            collect_texts(&s.shape, &mut all_text);
        }
        for heading in [
            "NOTIFY",
            "PROMPT HELPER",
            "MODELS: COORDINATOR AND SUBAGENTS",
            "STUCK LOOPS",
            "DESKTOP APPROVE",
            "FAREWELL RETENTION",
            "CACHE & BEHAVIOUR",
            "14d",
            "30d",
            "60d",
            "90d",
        ] {
            assert!(
                all_text.contains(heading),
                "Settings -> More missing required section/control `{heading}`"
            );
        }

        // Verify Display tab streamer toggle emits UiAction::SetStreamerMode
        let src = include_str!("topbar.rs");
        assert!(
            src.contains("UiAction::SetStreamerMode(streamer)"),
            "Display tab must persist streamer_mode via UiAction::SetStreamerMode"
        );
        assert!(
            src.contains("UiAction::SetAutoCloseTray(close_tray)"),
            "More tab must persist close_to_tray via UiAction::SetAutoCloseTray"
        );
    }

    #[test]
    fn provider_quotas_recognizes_session_key_as_5h() {
        let mut accts = AiAccountsState::default();
        accts.claude.push(AiAccountEntry {
            slug: "main".to_owned(),
            active: true,
            windows: vec![
                crate::state::QuotaWindowUi {
                    key: "session".to_owned(),
                    label: "Session".to_owned(),
                    pct: 37.0,
                    resets_at_ms: 0,
                },
                crate::state::QuotaWindowUi {
                    key: "weekly".to_owned(),
                    label: "Weekly".to_owned(),
                    pct: 12.0,
                    resets_at_ms: 0,
                },
            ],
            ..Default::default()
        });
        let q = ProviderQuotas::from_accounts(&accts);
        assert_eq!(q.claude_5h, Some(37));
        assert_eq!(q.claude_7d, Some(12));
    }
}
