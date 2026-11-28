use crate::i18n::I18nStore;
use crate::state::{ActiveDrawer, UiAction, UiState};
use crate::theme::{
    ACCENT, ACCENT_HI, AMBER, BG, BLUE, CARD, CARD_2, FAINT, GREEN, INK, LINE, LINE_2, MUTED, RED,
    SIDE, heading_bold,
};
use bevy_egui::egui::{
    self, Align, Color32, CornerRadius, Margin, Rect, RichText, Sense, Stroke, vec2,
};
use serde_json::json;

fn fmt_bytes(bytes: u64, i18n: &I18nStore) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        let s = format!("{:.1}", bytes as f64 / (1024.0 * 1024.0 * 1024.0));
        i18n.tr_vars("time.gb", &[("n", &s)])
    } else {
        let s = format!("{:.0}", (bytes as f64 / (1024.0 * 1024.0)).max(1.0));
        i18n.tr_vars("time.mb", &[("n", &s)])
    }
}

fn level_color(ratio: f32) -> Color32 {
    if ratio >= 0.88 {
        RED
    } else if ratio >= 0.70 {
        AMBER
    } else {
        GREEN
    }
}

const IDE_FAMILIES: [&str; 9] = [
    "VS Code",
    "Cursor",
    "Windsurf",
    "Antigravity",
    "Zed",
    "IntelliJ",
    "WebStorm",
    "Xcode",
    "Neovim",
];

fn draw_sparkline(ui: &mut egui::Ui, label: &str, samples: &[f32], col: Color32) {
    ui.vertical(|ui| {
        ui.label(RichText::new(label).size(9.5).color(MUTED));
        let w = ui.available_width().max(80.0);
        let (r, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
        ui.painter().rect_filled(r, 4.0, BG);
        if samples.len() >= 2 {
            let pts: Vec<egui::Pos2> = samples
                .iter()
                .enumerate()
                .map(|(i, &v)| {
                    let fx = i as f32 / (samples.len() - 1) as f32;
                    let fy = 1.0 - v.clamp(0.0, 1.0);
                    egui::pos2(r.left() + 2.0 + fx * (r.width() - 4.0), r.top() + 2.0 + fy * (r.height() - 4.0))
                })
                .collect();
            ui.painter()
                .add(egui::Shape::line(pts, Stroke::new(1.6_f32, col)));
        }
    });
}

fn draw_ram_categories_bar(ui: &mut egui::Ui, state: &UiState, i18n: &I18nStore) {
    let claude_b: u64 = state.mac_drawer.claude_procs.iter().map(|p| p.mem_bytes).sum();
    let dev_b: u64 = state.mac_drawer.dev_servers.iter().map(|d| d.mem_bytes).sum();
    let mut ide_b = 0u64;
    let mut browser_b = 0u64;
    let mut other_b = 0u64;
    for a in &state.mac_drawer.apps {
        let low = a.name.to_ascii_lowercase();
        if IDE_FAMILIES.iter().any(|n| low.contains(&n.to_ascii_lowercase())) || low.contains("code") {
            ide_b += a.mem_bytes;
        } else if low.contains("chrome") || low.contains("edge") || low.contains("firefox") || low.contains("safari") {
            browser_b += a.mem_bytes;
        } else {
            other_b += a.mem_bytes;
        }
    }
    let used_b = (state.sys.mem_used_gb.max(0.1) * 1024.0 * 1024.0 * 1024.0) as u64;
    let known = claude_b + ide_b + browser_b + dev_b + other_b;
    let sys_b = used_b.saturating_sub(known).max(1);
    let cats: [(String, u64, Color32); 6] = [
        (i18n.tr("station.mac.catAgents"), claude_b, ACCENT),
        (i18n.tr("station.mac.catIdes"), ide_b, BLUE),
        (i18n.tr("station.mac.catBrowsers"), browser_b, AMBER),
        (i18n.tr("station.mac.catDev"), dev_b, GREEN),
        (i18n.tr("station.mac.catSystem"), sys_b, Color32::from_rgb(0x8B, 0x5C, 0xF6)),
        (i18n.tr("station.mac.catOther"), other_b, MUTED),
    ];
    let total = cats.iter().map(|c| c.1).sum::<u64>().max(1) as f32;

    ui.label(heading_bold(i18n.tr("station.mac.whoHoldsRam"), 11.5).color(INK));
    ui.add_space(4.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 10.0), Sense::hover());
    ui.painter().rect_filled(r, 5.0, BG);
    let mut x = r.left();
    for (_, bytes, col) in &cats {
        if *bytes == 0 {
            continue;
        }
        let w = (r.width() * (*bytes as f32 / total)).max(3.0).min(r.right() - x);
        if w > 0.5 {
            ui.painter()
                .rect_filled(Rect::from_min_size(egui::pos2(x, r.top()), vec2(w, r.height())), 2.0, *col);
        }
        x += w;
    }
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 3.0);
        for (name, bytes, col) in &cats {
            let pct = ((*bytes as f32 / total) * 100.0).round() as u32;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                let (d, _) = ui.allocate_exact_size(vec2(7.0, 7.0), Sense::hover());
                ui.painter().circle_filled(d.center(), 3.0, *col);
                ui.label(RichText::new(format!("{name} {pct}%")).size(9.5).color(MUTED));
            });
        }
    });
}

fn draw_gauge(ui: &mut egui::Ui, label: &str, big: &str, sub: &str, ratio: f32, col: Color32) {
    ui.horizontal(|ui| {
        ui.label(heading_bold(label, 11.5).color(INK));
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            ui.label(heading_bold(big, 11.5).color(col));
        });
    });
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    ui.painter().rect_filled(rect, 3.0, BG);
    let clamped = ratio.clamp(0.0, 1.0);
    if clamped > 0.0 {
        let fill = Rect::from_min_size(rect.min, vec2((rect.width() * clamped).max(3.0), rect.height()));
        ui.painter().rect_filled(fill, 3.0, col);
    }
    if !sub.is_empty() {
        ui.label(RichText::new(sub).size(10.0).color(MUTED));
    }
    ui.add_space(5.0);
}

fn two_click_button(
    ui: &mut egui::Ui,
    armed: &mut Option<String>,
    key: &str,
    verb: String,
    disabled: bool,
    i18n: &I18nStore,
) -> bool {
    let is_armed = armed.as_deref() == Some(key);
    let label = if is_armed {
        i18n.tr_vars("mac.action.sure", &[("verb", &verb)])
    } else {
        verb
    };
    let btn = egui::Button::new(
        heading_bold(label, 10.5).color(if is_armed { Color32::WHITE } else { INK }),
    )
    .fill(if is_armed { RED } else { CARD_2 })
    .stroke(Stroke::new(1.0_f32, if is_armed { RED } else { LINE_2 }))
    .corner_radius(CornerRadius::same(6));
    if ui.add_enabled(!disabled, btn).clicked() {
        if is_armed {
            *armed = None;
            return true;
        }
        *armed = Some(key.to_owned());
    }
    false
}

/// Full `MacDrawer` matching `mac-drawer.js` + `stranded.js`: CPU/RAM/swap/disk gauges,
/// top process memory table, 2-click safe cleanup/kill buttons, idle auto-close `[Off, 2h, 4h, 8h]`,
/// and Stranded uncommitted/unpushed git worktrees with `Open` / `Remove`.
pub fn draw_mac_drawer(ctx: &egui::Context, state: &mut UiState, i18n: &I18nStore) {
    if !ctx.wants_keyboard_input() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.active_drawer = ActiveDrawer::None;
        return;
    }

    if !state.mac_drawer.stranded_loaded && !state.mac_drawer.stranded_loading {
        state.mac_drawer.stranded_loading = true;
        state.push_action(UiAction::FetchStranded { fresh: false });
    }

    let win_h = (ctx.screen_rect().height() - 90.0).clamp(560.0, 1400.0);
    let mut open = true;
    egui::Window::new(heading_bold(i18n.tr("ui.macDrawer.title"), 14.0).color(INK))
        .id(egui::Id::new("station_mac_drawer"))
        .open(&mut open)
        .anchor(egui::Align2::RIGHT_TOP, vec2(-14.0, 62.0))
        .default_width(420.0)
        .default_height(win_h)
        .max_height(win_h)
        .collapsible(false)
        .resizable(false)
        .frame(
            egui::Frame::window(&ctx.style())
                .fill(SIDE)
                .stroke(Stroke::new(1.1_f32, LINE_2))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(Margin::symmetric(14, 12)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                let updated = i18n.tr_vars("mac.updated", &[("time", &state.clock_label)]);
                ui.label(RichText::new(updated).size(10.0).color(MUTED));
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let ref_btn = egui::Button::new(
                        RichText::new(i18n.tr("ui.macDrawer.refresh")).size(10.5).color(INK),
                    )
                    .fill(CARD_2)
                    .stroke(Stroke::new(1.0_f32, LINE_2))
                    .corner_radius(CornerRadius::same(6));
                    if ui.add(ref_btn).clicked() {
                        state.mac_drawer.stranded_loading = true;
                        state.push_action(UiAction::RefreshTelemetry);
                        state.push_action(UiAction::FetchStranded { fresh: true });
                    }
                });
            });
            ui.add_space(6.0);

            let sys = state.sys.clone();
            let mac = state.mac_drawer.clone();
            let streamer = state.streamer_mode;
            let redacted = i18n.tr("station.streamerRedacted");
            let mut armed = state.mac_drawer.armed_action.clone();
            let mut stranded_confirm = state.mac_drawer.stranded_confirm_id.clone();

            egui::ScrollArea::vertical()
                .min_scrolled_height((win_h - 90.0).max(460.0))
                .max_height((win_h - 80.0).max(460.0))
                .show(ui, |ui| {
                // 0. Verdict Hero card + dual 30-min RAM / Swap sparklines + 6-category "Who holds RAM" bar
                let ram_ratio = if sys.mem_total_gb > 0.0 {
                    (sys.mem_used_gb / sys.mem_total_gb).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let (verdict_title, verdict_sub, verdict_col) = if ram_ratio >= 0.88 || mac.swap_used_gb >= 6.0 {
                    (i18n.tr("station.mac.verdictHeavy"), i18n.tr("station.mac.verdictHeavySub"), RED)
                } else if ram_ratio >= 0.70 || mac.swap_used_gb >= 2.0 {
                    (i18n.tr("station.mac.verdictMod"), i18n.tr("station.mac.verdictModSub"), AMBER)
                } else {
                    (i18n.tr("station.mac.verdictCalm"), i18n.tr("station.mac.verdictCalmSub"), GREEN)
                };
                egui::Frame::NONE
                    .fill(CARD)
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(10, 9))
                    .stroke(Stroke::new(1.2_f32, verdict_col))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(heading_bold(verdict_title, 13.0).color(verdict_col));
                        ui.label(RichText::new(verdict_sub).size(10.5).color(MUTED));
                        ui.add_space(6.0);
                        ui.columns(2, |cols| {
                            draw_sparkline(&mut cols[0], &i18n.tr("station.mac.ram30m"), &state.mac_ram_history, level_color(ram_ratio));
                            draw_sparkline(&mut cols[1], &i18n.tr("station.mac.swap30m"), &state.mac_swap_history, AMBER);
                        });
                        ui.add_space(6.0);
                        draw_ram_categories_bar(ui, state, i18n);

                        // 9-IDE sub-breakdown + Plan Quota meters
                        let ide_hits: Vec<(&str, u64)> = IDE_FAMILIES
                            .iter()
                            .filter_map(|&ide| {
                                let sum: u64 = mac
                                    .apps
                                    .iter()
                                    .filter(|a| a.name.to_ascii_lowercase().contains(&ide.to_ascii_lowercase()))
                                    .map(|a| a.mem_bytes)
                                    .sum();
                                (sum > 0).then_some((ide, sum))
                            })
                            .collect();
                        if !ide_hits.is_empty() {
                            ui.add_space(5.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(heading_bold("IDEs:", 10.0).color(BLUE));
                                for (ide, bytes) in ide_hits {
                                    ui.label(
                                        RichText::new(format!("{ide} {}", fmt_bytes(bytes, i18n)))
                                            .size(10.0)
                                            .color(MUTED),
                                    );
                                }
                            });
                        }
                        let quotas = crate::shell::topbar::ProviderQuotas::from_accounts(&state.ai_accounts);
                        if quotas.claude_5h.is_some() || quotas.codex_5h.is_some() || quotas.ag_pct.is_some() {
                            ui.add_space(5.0);
                            ui.horizontal_wrapped(|ui| {
                                if let Some(p) = quotas.claude_5h {
                                    ui.label(RichText::new(format!("Claude {p}%")).size(10.0).color(ACCENT));
                                }
                                if let Some(p) = quotas.codex_5h {
                                    ui.label(RichText::new(format!("Codex {p}%")).size(10.0).color(BLUE));
                                }
                                if let Some(p) = quotas.ag_pct {
                                    ui.label(RichText::new(format!("Antigravity {p}%")).size(10.0).color(GREEN));
                                }
                            });
                        }
                    });
                ui.add_space(8.0);

                // 1. CPU / RAM / Swap / Disk gauges
                egui::Frame::NONE
                    .fill(CARD)
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(10, 9))
                    .stroke(Stroke::new(1.0_f32, LINE))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let ram_ratio = if sys.mem_total_gb > 0.0 {
                            (sys.mem_used_gb / sys.mem_total_gb).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let pressure_key = match mac.mem_pressure.as_str() {
                            "critical" => "mac.meter.pressure.critical",
                            "warn" => "mac.meter.pressure.warn",
                            _ => "mac.meter.pressure.normal",
                        };
                        let used_s = i18n.tr_vars("time.gb", &[("n", &format!("{:.1}", sys.mem_used_gb))]);
                        let total_s = i18n.tr_vars("time.gb", &[("n", &format!("{:.1}", sys.mem_total_gb))]);
                        let ram_sub = i18n.tr_vars(
                            "mac.meter.ramSub",
                            &[
                                ("used", &used_s),
                                ("total", &total_s),
                                ("pressure", &i18n.tr(pressure_key)),
                            ],
                        );
                        draw_gauge(
                            ui,
                            &i18n.tr("common.ram"),
                            &format!("{:.0}%", ram_ratio * 100.0),
                            &ram_sub,
                            ram_ratio,
                            level_color(ram_ratio),
                        );

                        let swap_ratio = if mac.swap_total_gb > 0.0 {
                            (mac.swap_used_gb / mac.swap_total_gb).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let swap_big = if mac.swap_total_gb > 0.0 {
                            i18n.tr_vars("time.gb", &[("n", &format!("{:.1}", mac.swap_used_gb))])
                        } else {
                            "0".to_owned()
                        };
                        let swap_sub = if mac.swap_total_gb > 0.0 {
                            let st = i18n.tr_vars("time.gb", &[("n", &format!("{:.1}", mac.swap_total_gb))]);
                            i18n.tr_vars("mac.meter.swapSub", &[("size", &st)])
                        } else {
                            i18n.tr("mac.meter.swapNone")
                        };
                        draw_gauge(
                            ui,
                            &i18n.tr("mac.trend.swap"),
                            &swap_big,
                            &swap_sub,
                            swap_ratio,
                            if mac.swap_used_gb > 8.0 {
                                RED
                            } else if mac.swap_used_gb > 2.0 {
                                AMBER
                            } else {
                                GREEN
                            },
                        );

                        let cpu_ratio = (sys.cpu_pct / 100.0).clamp(0.0, 1.0);
                        let cpu_sub = i18n.tr_vars(
                            "mac.meter.cpuSub",
                            &[
                                ("n", &mac.cpu_cores.max(1).to_string()),
                                ("load", &format!("{:.1}", mac.cpu_load)),
                            ],
                        );
                        draw_gauge(
                            ui,
                            &i18n.tr("station.cpu"),
                            &format!("{:.0}%", sys.cpu_pct),
                            &cpu_sub,
                            cpu_ratio,
                            if sys.cpu_pct > 85.0 {
                                RED
                            } else if sys.cpu_pct > 60.0 {
                                AMBER
                            } else {
                                BLUE
                            },
                        );

                        let disk_ratio = (sys.disk_pct / 100.0).clamp(0.0, 1.0);
                        let disk_free = i18n.tr_vars("time.gb", &[("n", &format!("{:.0}", mac.disk_free_gb))]);
                        let disk_tot = i18n.tr_vars("time.gb", &[("n", &format!("{:.0}", mac.disk_total_gb))]);
                        let disk_sub = i18n.tr_vars(
                            "mac.meter.diskSub",
                            &[("free", &disk_free), ("total", &disk_tot)],
                        );
                        draw_gauge(
                            ui,
                            &i18n.tr("mac.meter.disk"),
                            &format!("{:.0}%", sys.disk_pct),
                            &disk_sub,
                            disk_ratio,
                            if disk_ratio > 0.90 { AMBER } else { ACCENT },
                        );

                        let ws_lbl = i18n.tr_vars(
                            "station.privateWs",
                            &[("mb", &format!("{:.1}", sys.private_mb))],
                        );
                        ui.label(RichText::new(ws_lbl).size(10.5).color(GREEN));
                    });

                // 2. Idle auto-close selector [Off, 2h, 4h, 8h]
                ui.add_space(10.0);
                egui::Frame::NONE
                    .fill(CARD)
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(10, 8))
                    .stroke(Stroke::new(1.0_f32, LINE))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(heading_bold(i18n.tr("mac.auto.label"), 11.5).color(INK));
                        ui.add_space(4.0);
                        ui.columns(4, |cols| {
                            for (idx, h) in [0u8, 2, 4, 8].into_iter().enumerate() {
                                cols[idx].push_id(("auto_h", idx), |ui| {
                                    let active = mac.auto_close_hours == h;
                                    let lbl = if h == 0 {
                                        i18n.tr("mac.auto.off")
                                    } else {
                                        i18n.tr_vars("mac.auto.hours", &[("n", &h.to_string())])
                                    };
                                    let btn = egui::Button::new(
                                        heading_bold(lbl, 11.0).color(if active { INK } else { MUTED }),
                                    )
                                    .fill(if active { CARD_2 } else { BG })
                                    .stroke(Stroke::new(1.0_f32, if active { ACCENT } else { LINE }))
                                    .corner_radius(CornerRadius::same(7))
                                    .min_size(vec2(ui.available_width(), 24.0));
                                    if ui.add(btn).clicked() && !active {
                                        state.mac_drawer.auto_close_hours = h;
                                        state.push_action(UiAction::SetSysAutoClose(h));
                                    }
                                });
                            }
                        });
                        ui.add_space(3.0);
                        ui.label(RichText::new(i18n.tr("mac.auto.note")).size(10.0).color(FAINT));
                    });

                // 3. Claude sessions processes (2-click safe close)
                if !mac.claude_procs.is_empty() {
                    ui.add_space(10.0);
                    ui.label(heading_bold(i18n.tr("mac.group.sessions"), 12.0).color(INK));
                    ui.add_space(4.0);
                    for (idx, p) in mac.claude_procs.iter().enumerate() {
                        ui.push_id(("cproc", idx, p.pid), |ui| {
                            egui::Frame::NONE
                                .fill(CARD)
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(9, 6))
                                .stroke(Stroke::new(1.0_f32, LINE))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        let nm = if streamer { redacted.as_str() } else { p.name.as_str() };
                                        ui.label(heading_bold(nm, 11.5).color(INK));
                                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                            let key = format!("kill:{}", p.pid);
                                            if two_click_button(
                                                ui,
                                                &mut armed,
                                                &key,
                                                i18n.tr("common.close"),
                                                p.busy,
                                                i18n,
                                            ) {
                                                state.push_action(UiAction::SysAction {
                                                    action: "kill".to_owned(),
                                                    target: json!(p.pid),
                                                    force: false,
                                                    start: (p.start > 0).then_some(p.start),
                                                });
                                            }
                                            ui.label(
                                                RichText::new(fmt_bytes(p.mem_bytes, i18n))
                                                    .size(10.5)
                                                    .color(MUTED),
                                            );
                                        });
                                    });
                                });
                            ui.add_space(3.0);
                        });
                    }
                }

                // 4. Top process / app memory table
                if !mac.apps.is_empty() {
                    ui.add_space(10.0);
                    ui.label(heading_bold(i18n.tr("mac.apps.title"), 12.0).color(INK));
                    ui.add_space(4.0);
                    for (idx, a) in mac.apps.iter().take(6).enumerate() {
                        ui.push_id(("app", idx, &a.name), |ui| {
                            egui::Frame::NONE
                                .fill(CARD)
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(9, 6))
                                .stroke(Stroke::new(1.0_f32, LINE))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(heading_bold(&a.name, 11.5).color(INK));
                                            let sub = i18n.tr_vars(
                                                "mac.apps.procs",
                                                &[
                                                    ("n", &a.count.max(1).to_string()),
                                                    ("cpu", &format!("{:.0}", a.cpu)),
                                                ],
                                            );
                                            ui.label(RichText::new(sub).size(10.0).color(MUTED));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                            if a.can_quit {
                                                let key = format!("quit:{}", a.name);
                                                if two_click_button(
                                                    ui,
                                                    &mut armed,
                                                    &key,
                                                    i18n.tr("mac.verb.quit"),
                                                    false,
                                                    i18n,
                                                ) {
                                                    state.push_action(UiAction::SysAction {
                                                        action: "quit".to_owned(),
                                                        target: json!(a.name),
                                                        force: false,
                                                        start: None,
                                                    });
                                                }
                                            } else {
                                                ui.label(
                                                    RichText::new(i18n.tr("mac.apps.kept"))
                                                        .size(10.0)
                                                        .color(FAINT),
                                                );
                                            }
                                            ui.label(
                                                RichText::new(fmt_bytes(a.mem_bytes, i18n))
                                                    .size(10.5)
                                                    .color(INK),
                                            );
                                        });
                                    });
                                });
                            ui.add_space(3.0);
                        });
                    }
                }

                // 5. Running dev servers (2-click Stop)
                ui.add_space(10.0);
                ui.label(heading_bold(i18n.tr("mac.dev.title"), 12.0).color(INK));
                ui.add_space(4.0);
                if mac.dev_servers.is_empty() && sys.ports.is_empty() {
                    ui.label(RichText::new(i18n.tr("mac.dev.none")).size(11.0).color(MUTED));
                } else if !mac.dev_servers.is_empty() {
                    for (idx, d) in mac.dev_servers.iter().enumerate() {
                        ui.push_id(("dev", idx, d.pid), |ui| {
                            egui::Frame::NONE
                                .fill(CARD)
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(9, 6))
                                .stroke(Stroke::new(1.0_f32, LINE))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        let ports_s = d
                                            .ports
                                            .iter()
                                            .map(u16::to_string)
                                            .collect::<Vec<_>>()
                                            .join(", ");
                                        let title = i18n.tr_vars(
                                            "mac.dev.name",
                                            &[
                                                ("label", &d.label),
                                                ("ports", &ports_s),
                                                ("n", &d.ports.len().to_string()),
                                            ],
                                        );
                                        ui.label(heading_bold(title, 11.5).color(INK));
                                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                            let key = format!("dev:{}", d.pid);
                                            if two_click_button(
                                                ui,
                                                &mut armed,
                                                &key,
                                                i18n.tr("mac.verb.stop"),
                                                false,
                                                i18n,
                                            ) {
                                                state.push_action(UiAction::SysAction {
                                                    action: "kill".to_owned(),
                                                    target: json!(d.pid),
                                                    force: false,
                                                    start: (d.start > 0).then_some(d.start),
                                                });
                                            }
                                            ui.label(
                                                RichText::new(fmt_bytes(d.mem_bytes, i18n))
                                                    .size(10.5)
                                                    .color(MUTED),
                                            );
                                        });
                                    });
                                    if !d.dir.is_empty() {
                                        let dir_s = if streamer { redacted.as_str() } else { d.dir.as_str() };
                                        ui.label(RichText::new(dir_s).size(10.0).color(FAINT));
                                    }
                                });
                            ui.add_space(3.0);
                        });
                    }
                } else {
                    for (idx, (port, label)) in sys.ports.iter().enumerate() {
                        ui.push_id(("port", idx, port), |ui| {
                            ui.horizontal(|ui| {
                                ui.label(heading_bold(format!(":{port}"), 11.5).color(GREEN));
                                ui.label(RichText::new(label).size(11.0).color(MUTED));
                            });
                        });
                    }
                }

                // 6. Stranded uncommitted/unpushed git worktrees (stranded.js)
                ui.add_space(10.0);
                ui.label(heading_bold(i18n.tr("mac.stranded.title"), 12.0).color(INK));
                ui.label(RichText::new(i18n.tr("mac.stranded.hint")).size(10.0).color(MUTED));
                ui.add_space(4.0);
                if mac.stranded_loading && !mac.stranded_loaded {
                    ui.label(RichText::new(i18n.tr("mac.stranded.looking")).size(11.0).color(MUTED));
                } else if mac.stranded.is_empty() {
                    let key = if mac.stranded_repos > 0 {
                        "mac.stranded.none"
                    } else {
                        "mac.stranded.noRepos"
                    };
                    ui.label(RichText::new(i18n.tr(key)).size(11.0).color(MUTED));
                } else {
                    for (idx, it) in mac.stranded.iter().enumerate() {
                        ui.push_id(("stranded", idx, &it.id), |ui| {
                            egui::Frame::NONE
                                .fill(CARD)
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(9, 7))
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if it.work { AMBER } else { LINE },
                                ))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    let repo_disp = if streamer { redacted.as_str() } else { it.repo.as_str() };
                                    let br = if streamer {
                                        redacted.clone()
                                    } else if it.branch.is_empty() {
                                        i18n.tr_vars("mac.stranded.detached", &[("sha", "HEAD")])
                                    } else {
                                        it.branch.clone()
                                    };
                                    ui.horizontal(|ui| {
                                        ui.label(heading_bold(format!("{repo_disp} · {br}"), 11.5).color(INK));
                                        if it.main {
                                            ui.label(RichText::new(i18n.tr("mac.stranded.main")).size(9.5).color(BLUE));
                                        }
                                        if it.in_use {
                                            ui.label(RichText::new(i18n.tr("mac.stranded.inUse")).size(9.5).color(GREEN));
                                        }
                                    });
                                    let path_disp = if streamer { redacted.as_str() } else { it.path.as_str() };
                                    ui.label(RichText::new(path_disp).size(10.0).color(FAINT));

                                    let mut facts = Vec::new();
                                    if it.dirty > 0 {
                                        facts.push(i18n.tr_count("mac.stranded.dirty", it.dirty));
                                    }
                                    if it.ahead > 0 {
                                        facts.push(i18n.tr_count("mac.stranded.ahead", it.ahead as usize));
                                    }
                                    if it.main && it.stashes > 0 {
                                        facts.push(i18n.tr_count("mac.stranded.stashes", it.stashes));
                                    }
                                    if facts.is_empty() {
                                        facts.push(i18n.tr("mac.stranded.clean"));
                                    }
                                    ui.label(
                                        RichText::new(facts.join(" · "))
                                            .size(10.5)
                                            .color(if it.work { AMBER } else { MUTED }),
                                    );

                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        let open_btn = egui::Button::new(
                                            RichText::new(i18n.tr("mac.stranded.open")).size(10.5).color(INK),
                                        )
                                        .fill(CARD_2)
                                        .stroke(Stroke::new(1.0_f32, LINE_2))
                                        .corner_radius(CornerRadius::same(6));
                                        if ui.add(open_btn).clicked() {
                                            state.push_action(UiAction::OpenStranded(it.id.clone()));
                                        }
                                        let give_btn = egui::Button::new(
                                            heading_bold(i18n.tr("station.mac.giveToClaude"), 10.5)
                                                .color(Color32::from_rgb(0x2A, 0x13, 0x07)),
                                        )
                                        .fill(ACCENT)
                                        .corner_radius(CornerRadius::same(6));
                                        if ui.add(give_btn).clicked() {
                                            state.push_action(UiAction::StartTaskSheet {
                                                agent: "claude".to_owned(),
                                                model: state.model_policy_main.clone(),
                                                dir: it.path.clone(),
                                                text: format!(
                                                    "Review uncommitted changes on branch {} and finish cleanly",
                                                    it.branch
                                                ),
                                                photos: Vec::new(),
                                            });
                                        }
                                        if it.removable && !it.in_use {
                                            let confirming = stranded_confirm.as_deref() == Some(it.id.as_str());
                                            let rm_lbl = if confirming {
                                                i18n.tr_vars(
                                                    "mac.action.sure",
                                                    &[("verb", &i18n.tr("mac.stranded.remove"))],
                                                )
                                            } else {
                                                i18n.tr("mac.stranded.remove")
                                            };
                                            let rm_btn = egui::Button::new(
                                                heading_bold(rm_lbl, 10.5)
                                                    .color(if confirming { Color32::WHITE } else { RED }),
                                            )
                                            .fill(if confirming { RED } else { CARD_2 })
                                            .stroke(Stroke::new(1.0_f32, RED))
                                            .corner_radius(CornerRadius::same(6));
                                            if ui.add(rm_btn).clicked() {
                                                if confirming {
                                                    stranded_confirm = None;
                                                    state.push_action(UiAction::RemoveStranded(it.id.clone()));
                                                } else {
                                                    stranded_confirm = Some(it.id.clone());
                                                }
                                            }
                                        }
                                    });
                                });
                            ui.add_space(4.0);
                        });
                    }
                }

                // 7. Disk cleanup (2-click Clean)
                ui.add_space(10.0);
                ui.label(heading_bold(i18n.tr("mac.disk.title"), 12.0).color(INK));
                ui.add_space(4.0);
                if mac.cleanups.is_empty() {
                    ui.label(RichText::new(i18n.tr("mac.disk.none")).size(11.0).color(MUTED));
                } else {
                    for (idx, c) in mac.cleanups.iter().enumerate() {
                        ui.push_id(("clean", idx, &c.id), |ui| {
                            egui::Frame::NONE
                                .fill(CARD)
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(9, 6))
                                .stroke(Stroke::new(1.0_f32, LINE))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(heading_bold(&c.title, 11.5).color(INK));
                                            ui.label(RichText::new(&c.note).size(10.0).color(MUTED));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                            let key = format!("clean:{}", c.id);
                                            if two_click_button(
                                                ui,
                                                &mut armed,
                                                &key,
                                                i18n.tr("mac.verb.clean"),
                                                false,
                                                i18n,
                                            ) {
                                                state.push_action(UiAction::SysAction {
                                                    action: "clean".to_owned(),
                                                    target: json!(c.id),
                                                    force: false,
                                                    start: None,
                                                });
                                            }
                                            ui.label(
                                                RichText::new(fmt_bytes(c.size_bytes, i18n))
                                                    .size(10.5)
                                                    .color(ACCENT_HI),
                                            );
                                        });
                                    });
                                });
                            ui.add_space(3.0);
                        });
                    }
                }
            });

            state.mac_drawer.armed_action = armed;
            state.mac_drawer.stranded_confirm_id = stranded_confirm;
        });

    if !open {
        state.active_drawer = ActiveDrawer::None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::StrandedItemUi;
    use std::path::PathBuf;

    #[test]
    fn renders_verdict_sparklines_stacked_bar_and_stranded_assign() {
        let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let bundle = crate::fonts::load_font_bundle(&assets).expect("load_font_bundle");
        let i18n = I18nStore::load_from_assets(&assets, "en");
        let ctx = egui::Context::default();
        crate::install_egui_fonts(&ctx, &bundle);

        let mut state = UiState::with_demo_seed(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        );
        state.active_drawer = ActiveDrawer::System;
        state.mac_drawer.apps.truncate(1);
        state.mac_drawer.claude_procs.clear();
        state.mac_drawer.dev_servers.clear();
        state.mac_drawer.cleanups.clear();
        state.mac_drawer.stranded_loaded = true;
        state.mac_drawer.stranded = vec![StrandedItemUi {
            id: "str-1".to_owned(),
            repo: "agents-station".to_owned(),
            branch: "wip/fix".to_owned(),
            path: "D:\\mystation\\agents-station".to_owned(),
            dirty: 3,
            ahead: 1,
            work: true,
            ..Default::default()
        }];

        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(1280.0, 1600.0))),
            ..Default::default()
        };
        let _ = ctx.run(raw.clone(), |c| draw_mac_drawer(c, &mut state, &i18n));
        let out = ctx.run(raw.clone(), |c| draw_mac_drawer(c, &mut state, &i18n));

        fn collect(shape: &egui::Shape, buf: &mut String) {
            match shape {
                egui::Shape::Text(t) => {
                    buf.push_str(t.galley.text());
                    buf.push('\n');
                }
                egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, buf)),
                _ => {}
            }
        }
        let mut text = String::new();
        for s in &out.shapes {
            collect(&s.shape, &mut text);
        }
        assert!(text.contains("RAM 30m"), "must render 30-min RAM sparkline");
        assert!(text.contains("Swap 30m"), "must render 30-min Swap sparkline");
        assert!(text.contains("Who holds RAM"), "must render 6-category RAM bar");
        assert!(
            text.contains("Give to Claude to finish"),
            "must render Stranded assign button"
        );

        // Verify Vietnamese & Thai localization with zero raw key leaks
        for (lang, expected_bar) in [("vi", "Ai đang giữ RAM"), ("th", "ใครใช้ RAM อยู่")] {
            let li18n = I18nStore::load_from_assets(&assets, lang);
            let _ = ctx.run(raw.clone(), |c| draw_mac_drawer(c, &mut state, &li18n));
            let lout = ctx.run(raw.clone(), |c| draw_mac_drawer(c, &mut state, &li18n));
            let mut ltxt = String::new();
            for s in &lout.shapes {
                collect(&s.shape, &mut ltxt);
            }
            assert!(ltxt.contains(expected_bar), "lang={lang} missing '{expected_bar}'");
            assert!(!ltxt.contains("station.mac."), "lang={lang} leaked raw i18n key");
        }
    }
}
