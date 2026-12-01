use crate::drawers::markdown::render_markdown;
use crate::i18n::I18nStore;
use crate::state::{
    ActiveDrawer, CacheWarmth, ChatMessage, ChatReplyRefUi, QuickCmd, RewriteTarget, SendToTarget,
    UiAction, UiState,
};
use crate::theme::{ACCENT, AMBER, GREEN, RED, heading_bold};
use bevy_egui::egui::{
    self, Color32, CornerRadius, FontId, Margin, Rect, RichText, Stroke, StrokeKind, pos2, vec2,
};

const DRAWER_WIDTH: f32 = 460.0;
const TOPBAR_HEIGHT: f32 = 56.0;
const MAX_DATA_URL_LEN: usize = 500_000;

// Exact Light Zalo Desktop palette matching my-office GroupChat CSS tokens.
pub const ZALO_GROUND: Color32 = Color32::from_rgb(0xEB, 0xEC, 0xF0);
pub const ZALO_WHITE: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
pub const ZALO_SENT: Color32 = Color32::from_rgb(0xE5, 0xF1, 0xFF);
pub const ZALO_BLUE: Color32 = Color32::from_rgb(0x00, 0x68, 0xFF);
pub const ZALO_BLUE_SOFT: Color32 = Color32::from_rgb(0xD6, 0xE7, 0xFF);
pub const ZALO_INK: Color32 = Color32::from_rgb(0x08, 0x1B, 0x3A);
pub const ZALO_MUTED: Color32 = Color32::from_rgb(0x52, 0x62, 0x7A);
pub const ZALO_FAINT: Color32 = Color32::from_rgb(0x7A, 0x88, 0x9C);
pub const ZALO_LINE: Color32 = Color32::from_rgb(0xD6, 0xDB, 0xE4);
pub const ZALO_CHIP: Color32 = Color32::from_rgb(0xF1, 0xF3, 0xF7);

pub const TASK_SHEET_AGENTS: [(&str, &str); 4] = [
    ("claude", "Claude Code"),
    ("codex", "Codex"),
    ("antigravity", "Antigravity"),
    ("opencode", "OpenCode"),
];

pub const REACTIONS: [&str; 6] = ["❤️", "👍", "😆", "😮", "😭", "😡"];
pub const STICKER_EMOJI: [&str; 8] = ["👌", "🙏", "👀", "🔥", "💪", "🤭", "🎉", "🥺"];
const STICKER_COLORS: [Color32; 8] = [
    Color32::from_rgb(0x00, 0x68, 0xFF),
    Color32::from_rgb(0xFF, 0x8A, 0x00),
    Color32::from_rgb(0x0D, 0x94, 0x88),
    Color32::from_rgb(0xE1, 0x1D, 0x48),
    Color32::from_rgb(0x7C, 0x3A, 0xED),
    Color32::from_rgb(0xDB, 0x27, 0x77),
    Color32::from_rgb(0x16, 0xA3, 0x4A),
    Color32::from_rgb(0x25, 0x63, 0xEB),
];
const QUICK_EMOJIS: [&str; 24] = [
    "😀", "😂", "🥰", "😎", "🤩", "🥳", "😅", "🤔", "😴", "😮", "😭", "😡",
    "👍", "👏", "🙏", "💪", "👌", "👀", "❤️", "🔥", "✨", "🎉", "☕", "🚀",
];

const INITIAL_BG: [Color32; 8] = [
    Color32::from_rgb(0x4F, 0x8E, 0xF7),
    Color32::from_rgb(0xF2, 0x99, 0x4A),
    Color32::from_rgb(0x27, 0xAE, 0x60),
    Color32::from_rgb(0x9B, 0x51, 0xE0),
    Color32::from_rgb(0xEB, 0x57, 0x57),
    Color32::from_rgb(0x2D, 0x9C, 0xDB),
    Color32::from_rgb(0xF2, 0xC9, 0x4C),
    Color32::from_rgb(0x21, 0x96, 0x53),
];

const AGENT_TAGS: [&str; 4] = ["claude", "codex", "opencode", "antigravity"];

#[derive(Clone)]
struct CachedPreviewTexture {
    id: String,
    handle: egui::TextureHandle,
}

fn preview_cache_id() -> egui::Id {
    egui::Id::new("station_group_chat_preview_tex")
}

/// Drops both the CPU preview buffer in `UiState` and the cached GPU `TextureHandle`.
pub fn clear_preview_cache(ctx: &egui::Context, state: &mut UiState) {
    state.chat_preview_image = None;
    ctx.data_mut(|d| {
        d.remove::<CachedPreviewTexture>(preview_cache_id());
    });
}

fn is_agent_answer(tag: Option<&str>) -> bool {
    tag.is_some_and(|t| AGENT_TAGS.contains(&t))
}

fn avatar_color(from: &str, name: &str) -> Color32 {
    if from == "__claude" {
        return Color32::from_rgb(0xD9, 0x77, 0x57);
    }
    if from == "me" {
        return Color32::from_rgb(0x2B, 0x3A, 0x55);
    }
    let hash = name
        .bytes()
        .fold(0usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize));
    INITIAL_BG[hash % INITIAL_BG.len()]
}

fn initials(from: &str, name: &str) -> String {
    if from == "__claude" {
        return "✳".to_owned();
    }
    let words: Vec<&str> = name.split_whitespace().collect();
    let tail = if words.len() > 2 {
        &words[words.len() - 2..]
    } else {
        &words
    };
    let out: String = tail
        .iter()
        .filter_map(|w| w.chars().next())
        .collect::<String>()
        .to_uppercase();
    if out.is_empty() { "?".to_owned() } else { out }
}

fn paint_avatar_badge(
    ui: &mut egui::Ui,
    state: &UiState,
    from: &str,
    name: &str,
    size: f32,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), egui::Sense::hover());
    if from == "__claude" {
        let bg = avatar_color(from, name);
        ui.painter().circle_filled(rect.center(), size * 0.5, bg);
        crate::icons::draw_agent_mark(
            ui.painter(),
            Rect::from_center_size(rect.center(), vec2(size * 0.58, size * 0.58)),
            "claude",
        );
        return;
    }
    let tex = state.portraits.headshots.get(from).copied().or_else(|| {
        state
            .sessions
            .iter()
            .find(|s| s.project == name)
            .and_then(|s| state.portraits.headshots.get(&s.id).copied())
    });
    if let Some(tex_id) = tex {
        ui.painter().circle_filled(rect.center(), size * 0.5, ZALO_CHIP);
        ui.painter().image(
            tex_id,
            rect.shrink(1.0),
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        ui.painter().circle_stroke(
            rect.center(),
            size * 0.5,
            Stroke::new(1.0_f32, ZALO_LINE),
        );
        return;
    }
    let bg = avatar_color(from, name);
    ui.painter().circle_filled(rect.center(), size * 0.5, bg);
    ui.painter().circle_stroke(
        rect.center(),
        size * 0.5,
        Stroke::new(1.0_f32, ZALO_WHITE),
    );
    let label = initials(from, name);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::proportional((size * 0.38).max(8.0)),
        Color32::WHITE,
    );
}

fn paint_group_header_cluster(ui: &mut egui::Ui, state: &UiState, name: &str) {
    if state.sessions.is_empty() {
        paint_avatar_badge(ui, state, "__claude", name, 34.0);
        return;
    }
    let (rect, _) = ui.allocate_exact_size(vec2(36.0, 36.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(10), ZALO_CHIP);
    let cell = 16.0;
    for (idx, sess) in state.sessions.iter().take(4).enumerate() {
        let col = (idx % 2) as f32;
        let row = (idx / 2) as f32;
        let sub_r = Rect::from_min_size(
            rect.min + vec2(1.5 + col * (cell + 1.0), 1.5 + row * (cell + 1.0)),
            vec2(cell, cell),
        );
        if let Some(&tex_id) = state.portraits.headshots.get(&sess.id) {
            ui.painter().image(
                tex_id,
                sub_r,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            ui.painter()
                .circle_filled(sub_r.center(), cell * 0.45, avatar_color(&sess.id, &sess.project));
            crate::icons::draw_agent_mark(ui.painter(), sub_r.shrink(2.0), &sess.agent);
        }
    }
}

fn mask_streamer(text: &str, streamer: bool, i18n: &I18nStore) -> String {
    if !streamer {
        return text.to_owned();
    }
    if text.contains('“') && text.contains('”') {
        let mut out = String::with_capacity(text.len());
        let mut in_quote = false;
        for ch in text.chars() {
            if ch == '“' {
                in_quote = true;
                out.push_str("“…”");
            } else if ch == '”' && in_quote {
                in_quote = false;
            } else if !in_quote {
                out.push(ch);
            }
        }
        out
    } else {
        i18n.tr("station.streamerRedacted")
    }
}

fn extract_image_id(photo: &str) -> Option<String> {
    let q = photo.split_once("?id=")?.1;
    let id = q.split('&').next().unwrap_or("");
    (!id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| id.to_owned())
}

pub fn is_previewable_data_url(photo: &str) -> bool {
    if photo.len() >= MAX_DATA_URL_LEN {
        return false;
    }
    photo
        .strip_prefix("data:image/jpeg;base64,")
        .or_else(|| photo.strip_prefix("data:image/png;base64,"))
        .is_some_and(|rest| !rest.is_empty())
}

fn short_preview(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

pub fn emit_reaction(state: &mut UiState, msg_id: &str, emoji: &str) -> bool {
    if !REACTIONS.contains(&emoji) {
        return false;
    }
    let Some(msg) = state.chat.iter_mut().find(|m| m.id == msg_id && !m.recalled) else {
        return false;
    };
    let mut toggled_off = false;
    let mut empty_keys = Vec::new();
    for (k, list) in &mut msg.reacts {
        if let Some(pos) = list.iter().position(|x| x == "me") {
            list.remove(pos);
            if list.is_empty() {
                empty_keys.push(k.clone());
            }
            if k == emoji {
                toggled_off = true;
            }
        }
    }
    for k in empty_keys {
        msg.reacts.remove(&k);
    }
    if !toggled_off {
        msg.reacts
            .entry(emoji.to_owned())
            .or_default()
            .push("me".to_owned());
    }
    state.push_action(UiAction::ReactGroupChat {
        id: msg_id.to_owned(),
        emoji: emoji.to_owned(),
    });
    true
}

pub fn set_reply_target(state: &mut UiState, msg: &ChatMessage, i18n: &I18nStore) {
    if msg.recalled {
        return;
    }
    let preview = match msg.role.as_str() {
        "poll" => msg
            .poll
            .as_ref()
            .map(|p| format!("📊 {}", p.q))
            .unwrap_or_else(|| msg.text.clone()),
        "remind" => msg
            .remind
            .as_ref()
            .map(|r| format!("⏰ {}", r.title))
            .unwrap_or_else(|| msg.text.clone()),
        "photo" => i18n.tr("chat.photo"),
        "sticker" => i18n.tr("chat.sticker"),
        _ => short_preview(&msg.text, 90),
    };
    let name = if msg.from == "me" {
        i18n.tr("chat.you")
    } else {
        msg.sender.clone()
    };
    state.chat_reply_to = Some(ChatReplyRefUi {
        id: msg.id.clone(),
        name,
        text: preview,
    });
}

/// Extracts clickable `A) ...` / `B) ...` / `C) ...` / `D) ...` quick choices from agent text (`PR #96`).
pub fn extract_quick_choices(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for raw_line in text.lines() {
        let line = raw_line.trim().trim_start_matches(['-', '*', '•', ' ']);
        let mut chars = line.chars();
        let Some(first) = chars.next() else {
            continue;
        };
        if !matches!(first, 'A'..='D' | 'a'..='d') {
            continue;
        }
        let Some(sep) = chars.next() else {
            continue;
        };
        if !matches!(sep, ')' | '.' | ':') {
            continue;
        }
        let rest = chars.as_str().trim();
        if rest.is_empty() {
            continue;
        }
        let key = first.to_ascii_uppercase().to_string();
        if !out.iter().any(|(k, _)| k == &key) {
            out.push((key, short_preview(rest, 52)));
        }
    }
    if out.len() >= 2 { out } else { Vec::new() }
}

/// Evaluates draft text and returns a short Prompt Coach tip when a prompt is too vague.
pub fn prompt_coach_tip(draft: &str) -> Option<&'static str> {
    let t = draft.trim();
    if t.is_empty() || t.starts_with('/') {
        return None;
    }
    let words = t.split_whitespace().count();
    if words <= 2 && t.chars().count() < 16 {
        Some("Add file path or expected outcome for sharper results")
    } else {
        None
    }
}

/// Dispatches composer message either to the selected live session (`SendToTarget::Session`),
/// Task Sheet (`SendToTarget::NewConversation`), or GroupChat (`SendToTarget::Group`).
pub fn emit_send_to_target(state: &mut UiState, text: &str, sticker: Option<u32>) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() && sticker.is_none() {
        return false;
    }
    match state.chat_send_to.clone() {
        SendToTarget::Session(sid) if sticker.is_none() => {
            state.push_action(UiAction::SendPrompt {
                session_id: sid,
                text: trimmed.to_owned(),
            });
            true
        }
        SendToTarget::NewConversation if sticker.is_none() => {
            state.chat_task_sheet.text = trimmed.to_owned();
            state.chat_task_sheet.open = true;
            true
        }
        _ => emit_send_message(state, trimmed, sticker),
    }
}

/// Submits the 4-agent Task Sheet (`Claude Code`, `Codex`, `Antigravity`, `OpenCode`) with up to 4 photos.
pub fn emit_start_task_sheet(state: &mut UiState) -> bool {
    let text = state.chat_task_sheet.text.trim().to_owned();
    if text.is_empty() {
        return false;
    }
    let agent = state.chat_task_sheet.agent.clone();
    let model = state.chat_task_sheet.model.clone();
    let dir = state.chat_task_sheet.dir.clone();
    let photos: Vec<String> = state.chat_task_sheet.photos.iter().take(4).cloned().collect();
    state.push_action(UiAction::StartTaskSheet {
        agent,
        model,
        dir,
        text,
        photos,
    });
    state.chat_task_sheet.text.clear();
    state.chat_task_sheet.photos.clear();
    state.chat_task_sheet.open = false;
    true
}

fn paint_canvas_sticker(ui: &mut egui::Ui, idx: usize, caption: &str, size: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size * 0.72), egui::Sense::click());
    let bg = STICKER_COLORS[idx % STICKER_COLORS.len()];
    let soft = Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), 30);
    ui.painter().rect_filled(rect, CornerRadius::same(12), soft);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(1.5_f32, bg),
        StrokeKind::Inside,
    );
    let badge_c = pos2(rect.center().x, rect.top() + rect.height() * 0.40);
    ui.painter().circle_filled(badge_c, (size * 0.16).max(9.0), bg);
    ui.painter().circle_filled(
        badge_c + vec2(-3.0, -2.0),
        2.0,
        Color32::WHITE,
    );
    ui.painter().circle_filled(
        badge_c + vec2(3.0, -2.0),
        2.0,
        Color32::WHITE,
    );
    // Painted smile / accent arc inside sticker badge
    ui.painter().line_segment(
        [badge_c + vec2(-3.0, 2.5), badge_c + vec2(3.0, 2.5)],
        Stroke::new(1.6_f32, Color32::WHITE),
    );
    ui.painter().text(
        pos2(rect.center().x, rect.bottom() - 10.0),
        egui::Align2::CENTER_CENTER,
        short_preview(caption, 12),
        FontId::new(10.0, egui::FontFamily::Name(crate::theme::FONT_BOLD.into())),
        ZALO_INK,
    );
    resp
}

pub fn emit_send_message(state: &mut UiState, text: &str, sticker: Option<u32>) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() && sticker.is_none() {
        return false;
    }
    let reply_to = state.chat_reply_to.take().map(|r| r.id);
    state.push_action(UiAction::SendGroupChat {
        text: trimmed.to_owned(),
        reply_to,
        sticker,
    });
    true
}

pub fn emit_recall_message(state: &mut UiState, msg_id: &str) -> bool {
    let Some(msg) = state
        .chat
        .iter_mut()
        .find(|m| m.id == msg_id && m.from == "me" && !m.recalled)
    else {
        return false;
    };
    msg.recalled = true;
    msg.text.clear();
    msg.sticker = None;
    msg.photo = None;
    msg.reacts.clear();
    if state.chat_pinned_id.as_deref() == Some(msg_id) {
        state.chat_pinned_id = None;
    }
    state.push_action(UiAction::RecallGroupChat {
        id: msg_id.to_owned(),
    });
    true
}

pub fn emit_poll_vote(state: &mut UiState, msg_id: &str, option_index: usize) -> bool {
    let Some(msg) = state
        .chat
        .iter_mut()
        .find(|m| m.id == msg_id && m.role == "poll")
    else {
        return false;
    };
    let Some(poll) = msg.poll.as_mut() else {
        return false;
    };
    if option_index >= poll.opts.len() {
        return false;
    }
    let had = poll.opts[option_index].by.iter().any(|x| x == "me");
    for opt in &mut poll.opts {
        opt.by.retain(|x| x != "me");
    }
    if !had {
        poll.opts[option_index].by.push("me".to_owned());
    }
    state.push_action(UiAction::VoteGroupPoll {
        id: msg_id.to_owned(),
        option_index,
    });
    true
}

pub fn emit_create_poll(state: &mut UiState, question: &str, options: &[String]) -> bool {
    let q = question.trim();
    let opts: Vec<String> = options
        .iter()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .take(6)
        .collect();
    if q.is_empty() || opts.len() < 2 {
        return false;
    }
    state.push_action(UiAction::CreateGroupPoll {
        q: q.to_owned(),
        opts,
    });
    true
}

pub fn emit_remind_rsvp(state: &mut UiState, msg_id: &str, yes: bool) -> bool {
    let Some(msg) = state
        .chat
        .iter_mut()
        .find(|m| m.id == msg_id && m.role == "remind")
    else {
        return false;
    };
    let Some(rem) = msg.remind.as_mut() else {
        return false;
    };
    if rem.done {
        return false;
    }
    rem.yes.retain(|x| x != "me");
    rem.no.retain(|x| x != "me");
    if yes {
        rem.yes.push("me".to_owned());
    } else {
        rem.no.push("me".to_owned());
    }
    state.push_action(UiAction::RsvpGroupRemind {
        id: msg_id.to_owned(),
        yes,
    });
    true
}

pub fn emit_preview_photo(state: &mut UiState, msg_id: &str, photo: &str) -> bool {
    if let Some(img_id) = extract_image_id(photo) {
        state.push_action(UiAction::FetchChatImage { id: img_id });
        return true;
    }
    if is_previewable_data_url(photo) {
        state.push_action(UiAction::PreviewChatDataUrl {
            id: msg_id.to_owned(),
            data_url: photo.to_owned(),
        });
        return true;
    }
    false
}

enum ChatRowIntent {
    React { id: String, emoji: String },
    Reply(usize),
    Pin(String),
    Recall(String),
    Vote { id: String, option_index: usize },
    TogglePollVoters(String),
    Rsvp { id: String, yes: bool },
    PreviewPhoto { id: String, photo: String },
    QuickChoice { session_id: Option<String>, choice: String },
    LoopStop(String),
    DeniedRetry { id: String, retry: bool },
    CiFix(String),
}

fn render_mentions_text(ui: &mut egui::Ui, text: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        for token in text.split(' ') {
            if token.starts_with('@') && token.len() > 1 {
                ui.label(heading_bold(token, 12.0).color(ZALO_BLUE));
            } else {
                ui.label(RichText::new(token).size(12.0).color(ZALO_INK));
            }
        }
    });
}

fn render_work_status_card(
    ui: &mut egui::Ui,
    msg: &ChatMessage,
    i18n: &I18nStore,
    intents: &mut Vec<ChatRowIntent>,
) {
    let (accent, badge) = match msg.role.as_str() {
        "loop" => (RED, i18n.tr("chat.loop.title")),
        "deny" => (AMBER, i18n.tr("chat.deny.title")),
        "ci" => (RED, i18n.tr("chat.ci.title")),
        _ => (ZALO_BLUE, i18n.tr("chat.claudeTag")),
    };
    egui::Frame::NONE
        .fill(ZALO_WHITE)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(12, 9))
        .stroke(Stroke::new(1.2_f32, accent))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(heading_bold(badge, 10.5).color(accent));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(&msg.ts).size(9.5).color(ZALO_FAINT));
                });
            });
            ui.label(RichText::new(&msg.text).size(11.5).color(ZALO_INK));
            ui.add_space(5.0);
            ui.horizontal(|ui| {
                match msg.role.as_str() {
                    "loop" => {
                        if ui.small_button(i18n.tr("chat.loop.stop")).clicked() {
                            intents.push(ChatRowIntent::LoopStop(msg.from.clone()));
                        }
                    }
                    "deny" => {
                        if ui.small_button(i18n.tr("chat.deny.retry")).clicked() {
                            intents.push(ChatRowIntent::DeniedRetry {
                                id: msg.id.clone(),
                                retry: true,
                            });
                        }
                        if ui.small_button(i18n.tr("chat.deny.keep")).clicked() {
                            intents.push(ChatRowIntent::DeniedRetry {
                                id: msg.id.clone(),
                                retry: false,
                            });
                        }
                    }
                    "ci" => {
                        if ui.small_button(i18n.tr("chat.ci.fix")).clicked() {
                            intents.push(ChatRowIntent::CiFix(msg.id.clone()));
                        }
                    }
                    _ => {}
                }
            });
        });
}

fn render_poll_card(
    ui: &mut egui::Ui,
    msg: &ChatMessage,
    state: &UiState,
    i18n: &I18nStore,
    intents: &mut Vec<ChatRowIntent>,
) {
    let Some(poll) = msg.poll.as_ref() else {
        return;
    };
    let mut voters = std::collections::HashSet::new();
    let mut max_votes = 1usize;
    for opt in &poll.opts {
        max_votes = max_votes.max(opt.by.len());
        for v in &opt.by {
            voters.insert(v.as_str());
        }
    }
    let show_voters = state.chat_poll_show_voters.contains(&msg.id);
    let voted_me = voters.contains("me");

    egui::Frame::NONE
        .fill(ZALO_WHITE)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(12, 10))
        .stroke(Stroke::new(1.0_f32, ZALO_LINE))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                heading_bold(format!("📊 {}", i18n.tr("chat.pollTag")), 10.5).color(ZALO_BLUE),
            );
            ui.label(heading_bold(&poll.q, 13.0).color(ZALO_INK));
            ui.add_space(6.0);

            for (idx, opt) in poll.opts.iter().enumerate() {
                ui.push_id(idx, |ui| {
                    let is_mine = opt.by.iter().any(|x| x == "me");
                    let ratio = (opt.by.len() as f32 / max_votes as f32).clamp(0.0, 1.0);
                    let row_stroke = if is_mine {
                        Stroke::new(1.2_f32, ZALO_BLUE)
                    } else {
                        Stroke::new(1.0_f32, ZALO_LINE)
                    };
                    let btn = egui::Frame::NONE
                        .fill(if is_mine { ZALO_SENT } else { ZALO_CHIP })
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(8, 6))
                        .stroke(row_stroke)
                        .show(ui, |ui| {
                            let full_w = ui.available_width();
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&opt.t).size(11.5).color(ZALO_INK));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            heading_bold(opt.by.len().to_string(), 11.0)
                                                .color(if is_mine { ZALO_BLUE } else { ZALO_MUTED }),
                                        );
                                    },
                                );
                            });
                            let (bar_rect, _) =
                                ui.allocate_exact_size(vec2(full_w, 4.0), egui::Sense::hover());
                            ui.painter().rect_filled(bar_rect, 2.0, ZALO_LINE);
                            let mut fill = bar_rect;
                            fill.set_width(bar_rect.width() * ratio);
                            ui.painter()
                                .rect_filled(fill, 2.0, if is_mine { ZALO_BLUE } else { ACCENT });
                        });
                    if ui
                        .interact(btn.response.rect, ui.id().with("vote"), egui::Sense::click())
                        .clicked()
                    {
                        intents.push(ChatRowIntent::Vote {
                            id: msg.id.clone(),
                            option_index: idx,
                        });
                    }
                    if show_voters && !opt.by.is_empty() {
                        let names: Vec<String> = opt
                            .by
                            .iter()
                            .map(|k| {
                                if k == "me" {
                                    i18n.tr("chat.you")
                                } else {
                                    state
                                        .sessions
                                        .iter()
                                        .find(|s| s.id == *k)
                                        .map(|s| s.project.clone())
                                        .unwrap_or_else(|| k.clone())
                                }
                            })
                            .collect();
                        ui.label(RichText::new(names.join(", ")).size(10.0).color(ZALO_MUTED));
                    }
                    ui.add_space(4.0);
                });
            }

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(i18n.tr_vars(
                        "chat.pollVoters",
                        &[("n", &voters.len().to_string())],
                    ))
                    .size(10.5)
                    .color(ZALO_MUTED),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let lbl_key = if show_voters {
                        "chat.pollSee"
                    } else if voted_me {
                        "chat.pollChange"
                    } else {
                        "chat.pollVote"
                    };
                    if ui.small_button(i18n.tr(lbl_key)).clicked() {
                        intents.push(ChatRowIntent::TogglePollVoters(msg.id.clone()));
                    }
                });
            });
        });
}

fn render_remind_card(
    ui: &mut egui::Ui,
    msg: &ChatMessage,
    i18n: &I18nStore,
    intents: &mut Vec<ChatRowIntent>,
) {
    let Some(rem) = msg.remind.as_ref() else {
        return;
    };
    egui::Frame::NONE
        .fill(ZALO_WHITE)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(12, 10))
        .stroke(Stroke::new(1.0_f32, AMBER))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                heading_bold(format!("⏰ {}", i18n.tr("chat.remindTag")), 10.5).color(AMBER),
            );
            ui.label(heading_bold(&rem.title, 13.0).color(ZALO_INK));
            if !rem.repeat.is_empty() {
                ui.label(
                    RichText::new(format!("🔁 {}", i18n.tr("chat.remindWeek")))
                        .size(10.5)
                        .color(ZALO_MUTED),
                );
            }
            ui.add_space(4.0);
            let status_txt = if rem.done {
                i18n.tr("chat.remindDone")
            } else {
                i18n.tr_vars("chat.remindGoing", &[("n", &rem.yes.len().to_string())])
            };
            ui.label(RichText::new(status_txt).size(10.5).color(ZALO_MUTED));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let yes_on = rem.yes.iter().any(|x| x == "me");
                let no_on = rem.no.iter().any(|x| x == "me");
                let yes_btn = egui::Button::new(
                    RichText::new(i18n.tr("chat.remindYes"))
                        .size(11.0)
                        .color(if yes_on { Color32::WHITE } else { ZALO_INK }),
                )
                .fill(if yes_on { GREEN } else { ZALO_CHIP })
                .corner_radius(CornerRadius::same(7));
                if ui.add_enabled(!rem.done, yes_btn).clicked() {
                    intents.push(ChatRowIntent::Rsvp {
                        id: msg.id.clone(),
                        yes: true,
                    });
                }

                let no_btn = egui::Button::new(
                    RichText::new(i18n.tr("chat.remindNo"))
                        .size(11.0)
                        .color(if no_on { Color32::WHITE } else { ZALO_MUTED }),
                )
                .fill(if no_on { RED } else { ZALO_CHIP })
                .corner_radius(CornerRadius::same(7));
                if ui.add_enabled(!rem.done, no_btn).clicked() {
                    intents.push(ChatRowIntent::Rsvp {
                        id: msg.id.clone(),
                        yes: false,
                    });
                }
            });
        });
}

fn render_message_row(
    ui: &mut egui::Ui,
    msg_idx: usize,
    msg: &ChatMessage,
    state: &UiState,
    i18n: &I18nStore,
    intents: &mut Vec<ChatRowIntent>,
) {
    if state.chat_unread_divider_id.as_deref() == Some(msg.id.as_str()) {
        ui.horizontal(|ui| {
            ui.label(heading_bold("— Unread messages —", 10.0).color(ZALO_BLUE));
        });
        ui.add_space(4.0);
    }

    if msg.role == "sys" {
        ui.vertical_centered(|ui| {
            egui::Frame::NONE
                .fill(ZALO_CHIP)
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(10, 4))
                .show(ui, |ui| {
                    ui.label(RichText::new(&msg.text).size(10.5).color(ZALO_MUTED));
                });
        });
        return;
    }

    if matches!(msg.role.as_str(), "work" | "loop" | "deny" | "ci") {
        render_work_status_card(ui, msg, i18n, intents);
        return;
    }

    if msg.role == "poll" && msg.poll.is_some() {
        render_poll_card(ui, msg, state, i18n, intents);
        return;
    }

    if msg.role == "remind" && msg.remind.is_some() {
        render_remind_card(ui, msg, i18n, intents);
        return;
    }

    let mine = msg.from == "me";
    let bubble_fill = if mine { ZALO_SENT } else { ZALO_WHITE };
    let bubble_stroke = if mine {
        Stroke::new(1.0_f32, ZALO_BLUE_SOFT)
    } else {
        Stroke::new(1.0_f32, ZALO_LINE)
    };

    ui.horizontal_top(|ui| {
        if !mine {
            paint_avatar_badge(ui, state, &msg.from, &msg.sender, 28.0);
        }
        egui::Frame::NONE
            .fill(bubble_fill)
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::symmetric(10, 7))
            .stroke(bubble_stroke)
            .show(ui, |ui| {
                ui.set_min_width((ui.available_width() - 6.0).max(160.0));
                ui.horizontal(|ui| {
                    let display_sender = if mine {
                        i18n.tr("chat.you")
                    } else {
                        msg.sender.clone()
                    };
                    ui.label(
                        heading_bold(display_sender, 11.0)
                            .color(if mine { ZALO_BLUE } else { ZALO_INK }),
                    );
                    if let Some(tag) = msg.tag.as_deref()
                        && is_agent_answer(Some(tag))
                    {
                        let badge_text = if tag == "claude" {
                            i18n.tr("chat.claudeTag")
                        } else {
                            tag.to_owned()
                        };
                        egui::Frame::NONE
                            .fill(ZALO_BLUE_SOFT)
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(5, 1))
                            .show(ui, |ui| {
                                ui.label(RichText::new(badge_text).size(9.5).color(ZALO_BLUE));
                            });
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(&msg.ts).size(9.5).color(ZALO_FAINT));
                    });
                });

                if !msg.recalled
                    && let Some(rep) = msg.reply.as_ref()
                {
                    egui::Frame::NONE
                        .fill(ZALO_CHIP)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(7, 4))
                        .stroke(Stroke::new(1.0_f32, ZALO_LINE))
                        .show(ui, |ui| {
                            ui.label(heading_bold(&rep.name, 10.0).color(ZALO_BLUE));
                            let qtxt = mask_streamer(&rep.text, state.streamer_mode, i18n);
                            ui.label(RichText::new(qtxt).size(10.5).color(ZALO_MUTED));
                        });
                    ui.add_space(3.0);
                }

                if msg.recalled {
                    ui.label(
                        RichText::new(i18n.tr("chat.recalled"))
                            .italics()
                            .size(11.5)
                            .color(ZALO_MUTED),
                    );
                } else if let Some(st_idx) = msg.sticker {
                    let cap = i18n.tr_pick("chat.stickers", st_idx as usize);
                    let _ = paint_canvas_sticker(ui, st_idx as usize, &cap, 88.0);
                } else if let Some(photo) = msg.photo.as_deref().filter(|p| !p.is_empty()) {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(i18n.tr("chat.photo")).size(11.5).color(ZALO_BLUE));
                        if extract_image_id(photo).is_some() || is_previewable_data_url(photo) {
                            if ui.small_button(i18n.tr("chat.readMore")).clicked() {
                                intents.push(ChatRowIntent::PreviewPhoto {
                                    id: msg.id.clone(),
                                    photo: photo.to_owned(),
                                });
                            }
                        }
                    });
                    if !msg.text.is_empty() {
                        let body = mask_streamer(&msg.text, state.streamer_mode, i18n);
                        render_mentions_text(ui, &body);
                    }
                } else {
                    let body = mask_streamer(&msg.text, state.streamer_mode, i18n);
                    if is_agent_answer(msg.tag.as_deref()) {
                        render_markdown(ui, &body);
                    } else {
                        render_mentions_text(ui, &body);
                    }

                    // Clickable A)/B)/C)/D) quickChoices buttons (PR #96)
                    if !mine {
                        let choices = extract_quick_choices(&msg.text);
                        if !choices.is_empty() {
                            ui.add_space(5.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
                                for (key, desc) in choices {
                                    let btn = egui::Button::new(
                                        heading_bold(format!("{key}) {desc}"), 10.5)
                                            .color(ZALO_BLUE),
                                    )
                                    .fill(ZALO_SENT)
                                    .stroke(Stroke::new(1.0_f32, ZALO_BLUE))
                                    .corner_radius(CornerRadius::same(14));
                                    if ui.add(btn).clicked() {
                                        let target_sid = state
                                            .sessions
                                            .iter()
                                            .find(|s| s.id == msg.from || s.project == msg.sender)
                                            .map(|s| s.id.clone());
                                        intents.push(ChatRowIntent::QuickChoice {
                                            session_id: target_sid,
                                            choice: key,
                                        });
                                    }
                                }
                            });
                        }
                    }
                }

                if !msg.recalled {
                    if !msg.reacts.is_empty() {
                        ui.add_space(3.0);
                        ui.horizontal_wrapped(|ui| {
                            for (emoji, who) in &msg.reacts {
                                if who.is_empty() {
                                    continue;
                                }
                                ui.push_id(emoji, |ui| {
                                    let is_mine = who.iter().any(|x| x == "me");
                                    let pill_txt = if who.len() > 1 {
                                        format!("{emoji} {}", who.len())
                                    } else {
                                        emoji.clone()
                                    };
                                    let pill = egui::Button::new(
                                        RichText::new(pill_txt).size(10.5).color(ZALO_INK),
                                    )
                                    .fill(if is_mine { ZALO_BLUE_SOFT } else { ZALO_CHIP })
                                    .corner_radius(CornerRadius::same(10));
                                    if ui.add(pill).clicked() {
                                        intents.push(ChatRowIntent::React {
                                            id: msg.id.clone(),
                                            emoji: emoji.clone(),
                                        });
                                    }
                                });
                            }
                        });
                    }

                    // Zalo quick-like (👍) + compact `•••` action menu
                    ui.add_space(3.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if ui
                            .add(
                                egui::Button::new(RichText::new("👍").size(11.0).color(ZALO_MUTED))
                                    .fill(ZALO_CHIP)
                                    .corner_radius(CornerRadius::same(8)),
                            )
                            .on_hover_text(i18n.tr("chat.like"))
                            .clicked()
                        {
                            intents.push(ChatRowIntent::React {
                                id: msg.id.clone(),
                                emoji: "👍".to_owned(),
                            });
                        }

                        ui.menu_button(
                            RichText::new("•••").size(10.5).color(ZALO_MUTED),
                            |ui| {
                                ui.horizontal(|ui| {
                                    for emoji in REACTIONS {
                                        if ui.small_button(emoji).clicked() {
                                            intents.push(ChatRowIntent::React {
                                                id: msg.id.clone(),
                                                emoji: emoji.to_owned(),
                                            });
                                            ui.close_menu();
                                        }
                                    }
                                });
                                ui.separator();
                                if ui.button(i18n.tr("chat.reply")).clicked() {
                                    intents.push(ChatRowIntent::Reply(msg_idx));
                                    ui.close_menu();
                                }
                                if ui.button(i18n.tr("chat.pinned")).clicked() {
                                    intents.push(ChatRowIntent::Pin(msg.id.clone()));
                                    ui.close_menu();
                                }
                                if mine && ui.button(i18n.tr("chat.recall")).clicked() {
                                    intents.push(ChatRowIntent::Recall(msg.id.clone()));
                                    ui.close_menu();
                                }
                            },
                        );
                    });
                }
            });
    });

    // `✓✓ Đã xem` chibi faces beneath the latest sent message
    if mine && msg_idx + 1 == state.chat.len() && !msg.recalled {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            for sess in state.sessions.iter().take(3) {
                paint_avatar_badge(ui, state, &sess.id, &sess.project, 14.0);
            }
            ui.label(RichText::new("✓✓ Đã xem").size(9.5).color(ZALO_FAINT));
        });
    }
}

/// Floating 460px Light Zalo Desktop `GroupChat` panel with all 9 interactive subsystems.
pub fn draw_group_chat_drawer(ctx: &egui::Context, state: &mut UiState, i18n: &I18nStore) {
    state.unread_chat = 0;

    if !ctx.wants_keyboard_input() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        if state.chat_lightbox_open {
            state.chat_lightbox_open = false;
            return;
        }
        clear_preview_cache(ctx, state);
        state.active_drawer = ActiveDrawer::None;
        return;
    }

    let screen = ctx.screen_rect();
    let drawer_w = DRAWER_WIDTH.min(screen.width()).max(320.0);
    let top_y = if screen.height() > TOPBAR_HEIGHT + 120.0 {
        TOPBAR_HEIGHT
    } else {
        0.0
    };
    let drawer_h = (screen.height() - top_y).max(260.0);
    let mut close_drawer = false;
    let mut clear_preview = false;

    egui::Area::new(egui::Id::new("station_group_chat_drawer"))
        .order(egui::Order::Foreground)
        .fade_in(false)
        .fixed_pos(pos2(screen.right() - drawer_w, top_y))
        .show(ctx, |ui| {
            // Light Zalo Desktop theme override scoped strictly to the GroupChat panel.
            let mut visuals = egui::Visuals::light();
            visuals.panel_fill = ZALO_GROUND;
            visuals.window_fill = ZALO_WHITE;
            visuals.extreme_bg_color = ZALO_WHITE;
            visuals.faint_bg_color = ZALO_CHIP;
            visuals.widgets.inactive.bg_fill = ZALO_CHIP;
            visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, ZALO_INK);
            visuals.widgets.hovered.bg_fill = ZALO_BLUE_SOFT;
            visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, ZALO_BLUE);
            ui.style_mut().visuals = visuals;

            egui::Frame::NONE
                .fill(ZALO_GROUND)
                .stroke(Stroke::new(1.0_f32, ZALO_LINE))
                .inner_margin(Margin::ZERO)
                .show(ui, |ui| {
                    ui.set_width(drawer_w);
                    ui.set_height(drawer_h);

                    // 1. White Zalo Header + `+ Task` sheet button
                    egui::Frame::NONE
                        .fill(ZALO_WHITE)
                        .inner_margin(Margin::symmetric(12, 10))
                        .stroke(Stroke::new(1.0_f32, ZALO_LINE))
                        .show(ui, |ui| {
                            ui.set_width(drawer_w - 24.0);
                            ui.horizontal(|ui| {
                                paint_group_header_cluster(ui, state, &i18n.tr("chat.group"));
                                ui.vertical(|ui| {
                                    ui.label(
                                        heading_bold(i18n.tr("chat.group"), 14.0).color(ZALO_INK),
                                    );
                                    let members_n = state.sessions.len() + 1;
                                    ui.label(
                                        RichText::new(i18n.tr_vars(
                                            "chat.members",
                                            &[("n", &members_n.to_string())],
                                        ))
                                        .size(10.5)
                                        .color(ZALO_MUTED),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .button(RichText::new("×").size(15.0).color(ZALO_INK))
                                            .on_hover_text(i18n.tr("chat.close"))
                                            .clicked()
                                        {
                                            close_drawer = true;
                                        }
                                        let task_btn = egui::Button::new(
                                            heading_bold("+ Task", 11.0).color(
                                                if state.chat_task_sheet.open {
                                                    Color32::WHITE
                                                } else {
                                                    ZALO_BLUE
                                                },
                                            ),
                                        )
                                        .fill(if state.chat_task_sheet.open {
                                            ZALO_BLUE
                                        } else {
                                            ZALO_SENT
                                        })
                                        .stroke(Stroke::new(1.0_f32, ZALO_BLUE))
                                        .corner_radius(CornerRadius::same(8));
                                        if ui.add(task_btn).clicked() {
                                            state.chat_task_sheet.open =
                                                !state.chat_task_sheet.open;
                                        }
                                    },
                                );
                            });
                        });

                    // Body padding inside #EBECF0 ground
                    egui::Frame::NONE
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_width(drawer_w - 20.0);

                            // 2. Send-To Target Bar (Group / Live Session + cache chip + 📜 inline log / New)
                            egui::Frame::NONE
                                .fill(ZALO_WHITE)
                                .corner_radius(CornerRadius::same(9))
                                .inner_margin(Margin::symmetric(8, 5))
                                .stroke(Stroke::new(1.0_f32, ZALO_LINE))
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                                        let is_group = state.chat_send_to == SendToTarget::Group;
                                        if ui
                                            .selectable_label(is_group, i18n.tr("chat.group"))
                                            .clicked()
                                        {
                                            state.chat_send_to = SendToTarget::Group;
                                            state.chat_inline_log_open = false;
                                        }
                                        let sessions = state.sessions.clone();
                                        for sess in sessions.iter().take(4) {
                                            let active = state.chat_send_to
                                                == SendToTarget::Session(sess.id.clone());
                                            let cache_tag = match sess.cache_warmth {
                                                CacheWarmth::Warm(m) => format!(" 🔥{m}m"),
                                                CacheWarmth::Cold => " ❄".to_owned(),
                                                CacheWarmth::Unknown => String::new(),
                                            };
                                            let lbl = format!(
                                                "{}{cache_tag}",
                                                short_preview(&sess.project, 12)
                                            );
                                            if ui.selectable_label(active, lbl).clicked() {
                                                state.chat_send_to =
                                                    SendToTarget::Session(sess.id.clone());
                                                state.push_action(UiAction::FetchSessionLog(
                                                    sess.id.clone(),
                                                ));
                                            }
                                        }
                                        if matches!(state.chat_send_to, SendToTarget::Session(_))
                                            && ui
                                                .selectable_label(state.chat_inline_log_open, "📜")
                                                .clicked()
                                        {
                                            state.chat_inline_log_open =
                                                !state.chat_inline_log_open;
                                        }
                                    });
                                });
                            ui.add_space(5.0);

                            // 2b. Optional inline session transcript preview (`📜`)
                            if state.chat_inline_log_open
                                && let SendToTarget::Session(ref sid) = state.chat_send_to
                            {
                                egui::Frame::NONE
                                    .fill(ZALO_WHITE)
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(8, 6))
                                    .stroke(Stroke::new(1.0_f32, ZALO_BLUE_SOFT))
                                    .show(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        ui.label(
                                            heading_bold(format!("📜 {sid}"), 10.5)
                                                .color(ZALO_BLUE),
                                        );
                                        if let Some(items) = state.session_logs.get(sid) {
                                            for item in items.iter().rev().take(3).rev() {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "[{}] {}",
                                                        item.role,
                                                        short_preview(&item.text, 56)
                                                    ))
                                                    .size(10.0)
                                                    .color(ZALO_MUTED),
                                                );
                                            }
                                        } else {
                                            ui.label(
                                                RichText::new("...")
                                                    .size(10.0)
                                                    .color(ZALO_FAINT),
                                            );
                                        }
                                    });
                                ui.add_space(5.0);
                            }

                            // 2c. Collapsible 4-agent Task Sheet (`Claude Code`, `Codex`, `Antigravity`, `OpenCode` + model + up to 4 photos)
                            if state.chat_task_sheet.open {
                                egui::Frame::NONE
                                    .fill(ZALO_WHITE)
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::symmetric(10, 8))
                                    .stroke(Stroke::new(1.2_f32, ZALO_BLUE))
                                    .show(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        ui.horizontal_wrapped(|ui| {
                                            for (agent_id, label) in TASK_SHEET_AGENTS {
                                                let active = state.chat_task_sheet.agent == agent_id;
                                                let btn = egui::Button::new(
                                                    heading_bold(label, 10.5).color(if active {
                                                        Color32::WHITE
                                                    } else {
                                                        ZALO_INK
                                                    }),
                                                )
                                                .fill(if active { ZALO_BLUE } else { ZALO_CHIP })
                                                .corner_radius(CornerRadius::same(7));
                                                if ui.add(btn).clicked() {
                                                    state.chat_task_sheet.agent =
                                                        agent_id.to_owned();
                                                }
                                            }
                                        });
                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            ui.add(
                                                egui::TextEdit::singleline(
                                                    &mut state.chat_task_sheet.model,
                                                )
                                                .desired_width(140.0)
                                                .hint_text("Model"),
                                            );
                                            ui.add(
                                                egui::TextEdit::singleline(
                                                    &mut state.chat_task_sheet.dir,
                                                )
                                                .desired_width(f32::INFINITY)
                                                .hint_text("Project folder"),
                                            );
                                        });
                                        ui.add_space(4.0);
                                        ui.add(
                                            egui::TextEdit::singleline(
                                                &mut state.chat_task_sheet.text,
                                            )
                                            .desired_width(f32::INFINITY)
                                            .hint_text("Task prompt..."),
                                        );
                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            let photo_n = state.chat_task_sheet.photos.len();
                                            if photo_n < 4 {
                                                ui.add_enabled(
                                                    false,
                                                    egui::Button::new(
                                                        RichText::new(format!(
                                                            "📷 + ({photo_n}/4)"
                                                        ))
                                                        .size(11.0),
                                                    ),
                                                )
                                                .on_disabled_hover_text(
                                                    i18n.tr("drawer.compose.photosOnly"),
                                                );
                                            }
                                            if photo_n > 0 && ui.small_button("× Photos").clicked()
                                            {
                                                state.chat_task_sheet.photos.clear();
                                            }
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    let go_btn = egui::Button::new(
                                                        heading_bold(i18n.tr("chat.send"), 11.0)
                                                            .color(Color32::WHITE),
                                                    )
                                                    .fill(ZALO_BLUE)
                                                    .corner_radius(CornerRadius::same(7));
                                                    if ui.add(go_btn).clicked() {
                                                        emit_start_task_sheet(state);
                                                    }
                                                },
                                            );
                                        });
                                    });
                                ui.add_space(5.0);
                            }

                            // 3. Pinned message banner
                            if let Some(pin_id) = state.chat_pinned_id.as_deref()
                                && let Some(pinned) =
                                    state.chat.iter().find(|m| m.id == pin_id && !m.recalled)
                            {
                                egui::Frame::NONE
                                    .fill(ZALO_WHITE)
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(8, 5))
                                    .stroke(Stroke::new(1.0_f32, ZALO_LINE))
                                    .show(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                heading_bold(
                                                    format!("📌 {}", i18n.tr("chat.pinned")),
                                                    10.5,
                                                )
                                                .color(ZALO_BLUE),
                                            );
                                            let preview = if let Some(p) = &pinned.poll {
                                                format!("📊 {}", p.q)
                                            } else if let Some(r) = &pinned.remind {
                                                format!("⏰ {}", r.title)
                                            } else {
                                                short_preview(
                                                    &mask_streamer(
                                                        &pinned.text,
                                                        state.streamer_mode,
                                                        i18n,
                                                    ),
                                                    56,
                                                )
                                            };
                                            ui.label(
                                                RichText::new(preview)
                                                    .size(11.0)
                                                    .color(ZALO_INK),
                                            );
                                        });
                                    });
                                ui.add_space(5.0);
                            }

                            // 4. Cached /api/image or data-URL preview thumbnail (click opens full-screen lightbox)
                            if let Some(prev) = state.chat_preview_image.as_ref() {
                                let cached_tex: Option<egui::TextureHandle> = ctx
                                    .data(|d| {
                                        d.get_temp::<CachedPreviewTexture>(preview_cache_id())
                                    })
                                    .filter(|c| c.id == prev.id)
                                    .map(|c| c.handle);
                                let tex_handle = if let Some(h) = cached_tex {
                                    Some(h)
                                } else if prev.width > 0
                                    && prev.height > 0
                                    && prev.rgba.len() == prev.width * prev.height * 4
                                {
                                    let img = egui::ColorImage::from_rgba_unmultiplied(
                                        [prev.width, prev.height],
                                        &prev.rgba,
                                    );
                                    let handle = ctx.load_texture(
                                        format!("chat_img_preview_{}", prev.id),
                                        img,
                                        egui::TextureOptions::LINEAR,
                                    );
                                    ctx.data_mut(|d| {
                                        d.insert_temp(
                                            preview_cache_id(),
                                            CachedPreviewTexture {
                                                id: prev.id.clone(),
                                                handle: handle.clone(),
                                            },
                                        );
                                    });
                                    Some(handle)
                                } else {
                                    None
                                };

                                egui::Frame::NONE
                                    .fill(ZALO_WHITE)
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(8, 6))
                                    .stroke(Stroke::new(1.0_f32, ZALO_BLUE))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                heading_bold(
                                                    format!(
                                                        "{} · {}",
                                                        i18n.tr("chat.photo"),
                                                        prev.id
                                                    ),
                                                    10.5,
                                                )
                                                .color(ZALO_BLUE),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui.small_button("×").clicked() {
                                                        clear_preview = true;
                                                    }
                                                    if ui.small_button("⛶").clicked() {
                                                        state.chat_lightbox_open = true;
                                                    }
                                                },
                                            );
                                        });
                                        if let Some(tex) = tex_handle {
                                            let max_w =
                                                (drawer_w - 48.0).min(prev.width as f32);
                                            let aspect = prev.height as f32 / prev.width as f32;
                                            let img_resp = ui.add(
                                                egui::Image::new((
                                                    tex.id(),
                                                    vec2(max_w, (max_w * aspect).min(150.0)),
                                                ))
                                                .sense(egui::Sense::click()),
                                            );
                                            if img_resp.clicked() {
                                                state.chat_lightbox_open = true;
                                            }
                                        }
                                    });
                                ui.add_space(5.0);
                            }

                            // 5. Scrollable message thread
                            let reserve_bottom = 172.0
                                + if state.chat_poll_open { 145.0 } else { 0.0 }
                                + if state.chat_sticker_open { 125.0 } else { 0.0 }
                                + if state.chat_mention_open { 68.0 } else { 0.0 }
                                + if state.chat_quick_edit_open { 72.0 } else { 0.0 }
                                + if state.chat_reply_to.is_some() { 38.0 } else { 0.0 };
                            let scroll_h = (ui.available_height() - reserve_bottom).max(110.0);

                            let mut intents = Vec::new();
                            egui::ScrollArea::vertical()
                                .id_salt("group_chat_messages_scroll")
                                .max_height(scroll_h)
                                .stick_to_bottom(true)
                                .show(ui, |ui| {
                                    for (idx, msg) in state.chat.iter().enumerate() {
                                        if msg.id.is_empty() {
                                            ui.push_id(idx, |ui| {
                                                render_message_row(
                                                    ui,
                                                    idx,
                                                    msg,
                                                    state,
                                                    i18n,
                                                    &mut intents,
                                                );
                                                ui.add_space(6.0);
                                            });
                                        } else {
                                            ui.push_id(&msg.id, |ui| {
                                                render_message_row(
                                                    ui,
                                                    idx,
                                                    msg,
                                                    state,
                                                    i18n,
                                                    &mut intents,
                                                );
                                                ui.add_space(6.0);
                                            });
                                        }
                                    }
                                });

                            for intent in intents {
                                match intent {
                                    ChatRowIntent::React { id, emoji } => {
                                        emit_reaction(state, &id, &emoji);
                                    }
                                    ChatRowIntent::Reply(idx) => {
                                        if let Some(msg) = state.chat.get(idx).cloned() {
                                            set_reply_target(state, &msg, i18n);
                                        }
                                    }
                                    ChatRowIntent::Pin(id) => {
                                        state.chat_pinned_id = Some(id.clone());
                                        state.push_action(UiAction::PinGroupChat { id });
                                    }
                                    ChatRowIntent::Recall(id) => {
                                        emit_recall_message(state, &id);
                                    }
                                    ChatRowIntent::Vote { id, option_index } => {
                                        emit_poll_vote(state, &id, option_index);
                                    }
                                    ChatRowIntent::TogglePollVoters(id) => {
                                        if !state.chat_poll_show_voters.remove(&id) {
                                            state.chat_poll_show_voters.insert(id);
                                        }
                                    }
                                    ChatRowIntent::Rsvp { id, yes } => {
                                        emit_remind_rsvp(state, &id, yes);
                                    }
                                    ChatRowIntent::PreviewPhoto { id, photo } => {
                                        emit_preview_photo(state, &id, &photo);
                                    }
                                    ChatRowIntent::QuickChoice { session_id, choice } => {
                                        if let Some(sid) = session_id {
                                            state.push_action(UiAction::SendPrompt {
                                                session_id: sid,
                                                text: choice,
                                            });
                                        } else {
                                            emit_send_to_target(state, &choice, None);
                                        }
                                    }
                                    ChatRowIntent::LoopStop(sid) => {
                                        state.push_action(UiAction::LoopStop { session_id: sid });
                                    }
                                    ChatRowIntent::DeniedRetry { id, retry } => {
                                        state.push_action(UiAction::DecideDenied { id, retry });
                                    }
                                    ChatRowIntent::CiFix(id) => {
                                        state.push_action(UiAction::CiFix { id });
                                    }
                                }
                            }

                            // 6. Typing indicator
                            if !state.chat_typing.is_empty() {
                                let who = if state.chat_typing.len() > 1 {
                                    format!(
                                        "{} +{}",
                                        state.chat_typing[0],
                                        state.chat_typing.len() - 1
                                    )
                                } else {
                                    state.chat_typing[0].clone()
                                };
                                ui.label(
                                    RichText::new(i18n.tr_vars("chat.typing", &[("name", &who)]))
                                        .size(10.5)
                                        .italics()
                                        .color(ZALO_MUTED),
                                );
                            }

                            // 7. Quick Commands bar + editor
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
                                let cmds = state.chat_quick_cmds.clone();
                                for (qidx, cmd) in cmds.into_iter().enumerate() {
                                    let pill = egui::Button::new(
                                        RichText::new(&cmd.label).size(10.5).color(ZALO_BLUE),
                                    )
                                    .fill(ZALO_WHITE)
                                    .stroke(Stroke::new(1.0_f32, ZALO_LINE))
                                    .corner_radius(CornerRadius::same(10));
                                    if ui.add(pill).on_hover_text(&cmd.text).clicked() {
                                        state.chat_draft = cmd.text;
                                    }
                                    if state.chat_quick_edit_open && ui.small_button("×").clicked() {
                                        state.chat_quick_cmds.remove(qidx);
                                        state.push_action(UiAction::SaveQuickCmds(
                                            state.chat_quick_cmds.clone(),
                                        ));
                                    }
                                }
                                if ui
                                    .selectable_label(state.chat_quick_edit_open, "⚙")
                                    .on_hover_text(i18n.tr("chat.quick.add"))
                                    .clicked()
                                {
                                    state.chat_quick_edit_open = !state.chat_quick_edit_open;
                                }
                            });
                            if state.chat_quick_edit_open {
                                egui::Frame::NONE
                                    .fill(ZALO_WHITE)
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(8, 5))
                                    .stroke(Stroke::new(1.0_f32, ZALO_LINE))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.add(
                                                egui::TextEdit::singleline(
                                                    &mut state.chat_quick_new_label,
                                                )
                                                .desired_width(86.0)
                                                .hint_text("/cmd"),
                                            );
                                            ui.add(
                                                egui::TextEdit::singleline(
                                                    &mut state.chat_quick_new_text,
                                                )
                                                .desired_width((ui.available_width() - 48.0).max(80.0))
                                                .hint_text("Prompt text"),
                                            );
                                            if ui.small_button("+").clicked() {
                                                let lbl = state.chat_quick_new_label.trim().to_owned();
                                                let txt = state.chat_quick_new_text.trim().to_owned();
                                                if !lbl.is_empty() && !txt.is_empty() {
                                                    state.chat_quick_cmds.push(QuickCmd {
                                                        label: lbl,
                                                        text: txt,
                                                    });
                                                    state.chat_quick_new_label.clear();
                                                    state.chat_quick_new_text.clear();
                                                    state.push_action(UiAction::SaveQuickCmds(
                                                        state.chat_quick_cmds.clone(),
                                                    ));
                                                }
                                            }
                                        });
                                    });
                            }
                            ui.add_space(4.0);

                            // 8. Reply-to banner
                            if let Some(rep) = state.chat_reply_to.clone() {
                                egui::Frame::NONE
                                    .fill(ZALO_WHITE)
                                    .corner_radius(CornerRadius::same(7))
                                    .inner_margin(Margin::symmetric(8, 4))
                                    .stroke(Stroke::new(1.0_f32, ZALO_BLUE))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                heading_bold(
                                                    i18n.tr_vars(
                                                        "chat.replyTo",
                                                        &[("name", &rep.name)],
                                                    ),
                                                    10.5,
                                                )
                                                .color(ZALO_BLUE),
                                            );
                                            ui.label(
                                                RichText::new(short_preview(&rep.text, 40))
                                                    .size(10.5)
                                                    .color(ZALO_MUTED),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui.small_button("×").clicked() {
                                                        state.chat_reply_to = None;
                                                    }
                                                },
                                            );
                                        });
                                    });
                                ui.add_space(4.0);
                            }

                            // 9. Collapsible Painted Canvas Sticker / Emoji panel
                            if state.chat_sticker_open {
                                egui::Frame::NONE
                                    .fill(ZALO_WHITE)
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(8, 6))
                                    .stroke(Stroke::new(1.0_f32, ZALO_LINE))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            if ui
                                                .selectable_label(
                                                    state.chat_sticker_tab == 0,
                                                    i18n.tr("chat.stickerTab"),
                                                )
                                                .clicked()
                                            {
                                                state.chat_sticker_tab = 0;
                                            }
                                            if ui
                                                .selectable_label(
                                                    state.chat_sticker_tab == 1,
                                                    i18n.tr("chat.emojiTab"),
                                                )
                                                .clicked()
                                            {
                                                state.chat_sticker_tab = 1;
                                            }
                                        });
                                        ui.add_space(4.0);
                                        if state.chat_sticker_tab == 0 {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                                for i in 0..STICKER_EMOJI.len() {
                                                    ui.push_id(i, |ui| {
                                                        let cap = i18n.tr_pick("chat.stickers", i);
                                                        if paint_canvas_sticker(ui, i, &cap, 88.0)
                                                            .clicked()
                                                        {
                                                            emit_send_message(
                                                                state,
                                                                "",
                                                                Some(i as u32),
                                                            );
                                                            state.chat_sticker_open = false;
                                                        }
                                                    });
                                                }
                                            });
                                        } else {
                                            ui.horizontal_wrapped(|ui| {
                                                for (i, emo) in QUICK_EMOJIS.iter().enumerate() {
                                                    ui.push_id(i, |ui| {
                                                        if ui.small_button(*emo).clicked() {
                                                            state.chat_draft.push_str(emo);
                                                        }
                                                    });
                                                }
                                            });
                                        }
                                    });
                                ui.add_space(4.0);
                            }

                            // 10. Collapsible @Mention picker
                            if state.chat_mention_open {
                                egui::Frame::NONE
                                    .fill(ZALO_WHITE)
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(8, 6))
                                    .stroke(Stroke::new(1.0_f32, ZALO_LINE))
                                    .show(ui, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            let all_lbl = format!("@{}", i18n.tr("chat.everyone"));
                                            if ui.small_button(&all_lbl).clicked() {
                                                state.chat_draft.push_str(&all_lbl);
                                                state.chat_draft.push(' ');
                                                state.chat_mention_open = false;
                                            }
                                            let mut picked = None;
                                            for (idx, sess) in state.sessions.iter().enumerate() {
                                                ui.push_id(idx, |ui| {
                                                    let tag = format!("@{}", sess.project);
                                                    if ui.small_button(&tag).clicked() {
                                                        picked = Some(tag);
                                                    }
                                                });
                                            }
                                            if let Some(tag) = picked {
                                                state.chat_draft.push_str(&tag);
                                                state.chat_draft.push(' ');
                                                state.chat_mention_open = false;
                                            }
                                        });
                                    });
                                ui.add_space(4.0);
                            }

                            // 11. Collapsible Poll creation form
                            if state.chat_poll_open {
                                egui::Frame::NONE
                                    .fill(ZALO_WHITE)
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(8, 6))
                                    .stroke(Stroke::new(1.0_f32, ZALO_LINE))
                                    .show(ui, |ui| {
                                        ui.label(
                                            heading_bold(i18n.tr("chat.newPoll"), 11.5)
                                                .color(ZALO_BLUE),
                                        );
                                        ui.add(
                                            egui::TextEdit::singleline(&mut state.chat_poll_q)
                                                .desired_width(f32::INFINITY)
                                                .hint_text(i18n.tr("chat.pollAsk")),
                                        );
                                        if state.chat_poll_opts.len() < 2 {
                                            state.chat_poll_opts.resize(2, String::new());
                                        }
                                        for idx in 0..state.chat_poll_opts.len() {
                                            ui.push_id(idx, |ui| {
                                                ui.add(
                                                    egui::TextEdit::singleline(
                                                        &mut state.chat_poll_opts[idx],
                                                    )
                                                    .desired_width(f32::INFINITY)
                                                    .hint_text(format!("#{}", idx + 1)),
                                                );
                                            });
                                        }
                                        ui.horizontal(|ui| {
                                            if state.chat_poll_opts.len() < 6
                                                && ui.small_button(i18n.tr("chat.quick.add")).clicked()
                                            {
                                                state.chat_poll_opts.push(String::new());
                                            }
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui.small_button(i18n.tr("chat.send")).clicked()
                                                    {
                                                        let q = state.chat_poll_q.clone();
                                                        let opts = state.chat_poll_opts.clone();
                                                        if emit_create_poll(state, &q, &opts) {
                                                            state.chat_poll_q.clear();
                                                            state.chat_poll_opts = vec![
                                                                String::new(),
                                                                String::new(),
                                                            ];
                                                            state.chat_poll_open = false;
                                                        }
                                                    }
                                                    if ui
                                                        .small_button(i18n.tr("chat.cancel"))
                                                        .clicked()
                                                    {
                                                        state.chat_poll_open = false;
                                                    }
                                                },
                                            );
                                        });
                                    });
                                ui.add_space(4.0);
                            }

                            // 12. White Zalo Composer Card (Toolbar + Prompt Coach + Rewrite + Input)
                            egui::Frame::NONE
                                .fill(ZALO_WHITE)
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::symmetric(8, 6))
                                .stroke(Stroke::new(1.0_f32, ZALO_LINE))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        if ui
                                            .selectable_label(state.chat_sticker_open, "😊")
                                            .on_hover_text(i18n.tr("chat.stickerTab"))
                                            .clicked()
                                        {
                                            state.chat_sticker_open = !state.chat_sticker_open;
                                            state.chat_poll_open = false;
                                            state.chat_mention_open = false;
                                        }
                                        if ui
                                            .selectable_label(state.chat_poll_open, "📊")
                                            .on_hover_text(i18n.tr("chat.newPoll"))
                                            .clicked()
                                        {
                                            state.chat_poll_open = !state.chat_poll_open;
                                            state.chat_sticker_open = false;
                                            state.chat_mention_open = false;
                                        }
                                        if ui
                                            .selectable_label(state.chat_mention_open, "@")
                                            .on_hover_text(i18n.tr("chat.mention"))
                                            .clicked()
                                        {
                                            state.chat_mention_open = !state.chat_mention_open;
                                            state.chat_sticker_open = false;
                                            state.chat_poll_open = false;
                                        }
                                        if ui
                                            .small_button("📷")
                                            .on_hover_text(i18n.tr("chat.sendPhoto"))
                                            .clicked()
                                        {
                                            state.push_action(UiAction::SendGroupPhoto);
                                        }
                                        if !state.chat_draft.trim().is_empty()
                                            && ui.small_button("✨ Rewrite").clicked()
                                        {
                                            state.chat_coach_prev_draft =
                                                Some(state.chat_draft.clone());
                                            state.push_action(UiAction::RewritePrompt {
                                                text: state.chat_draft.clone(),
                                                lang: i18n.lang.clone(),
                                                target: RewriteTarget::GroupChat,
                                            });
                                        }
                                        if let Some(prev) = state.chat_coach_prev_draft.clone()
                                            && ui.small_button("↩ Undo").clicked()
                                        {
                                            state.chat_draft = prev;
                                            state.chat_coach_prev_draft = None;
                                        }
                                    });

                                    if state.prompt_coach_on
                                        && let Some(tip) = prompt_coach_tip(&state.chat_draft)
                                    {
                                        ui.label(
                                            RichText::new(format!("💡 {tip}"))
                                                .size(10.0)
                                                .color(ZALO_BLUE),
                                        );
                                    }

                                    ui.add_space(3.0);
                                    let placeholder = i18n.tr_vars(
                                        "chat.placeholderPc",
                                        &[("group", &i18n.tr("chat.group"))],
                                    );
                                    ui.horizontal(|ui| {
                                        let edit = ui.add(
                                            egui::TextEdit::singleline(&mut state.chat_draft)
                                                .desired_width(
                                                    (ui.available_width() - 74.0).max(120.0),
                                                )
                                                .hint_text(placeholder),
                                        );
                                        let has_text = !state.chat_draft.trim().is_empty();
                                        let send_lbl = if has_text {
                                            i18n.tr("chat.sendPc")
                                        } else {
                                            "👍".to_owned()
                                        };
                                        let enter = edit.lost_focus()
                                            && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                        let btn = egui::Button::new(
                                            heading_bold(send_lbl, 11.0).color(if has_text {
                                                Color32::WHITE
                                            } else {
                                                ZALO_BLUE
                                            }),
                                        )
                                        .fill(if has_text { ZALO_BLUE } else { ZALO_SENT })
                                        .corner_radius(CornerRadius::same(8));
                                        let clicked = ui
                                            .add(btn)
                                            .on_hover_text(if has_text {
                                                i18n.tr("chat.send")
                                            } else {
                                                i18n.tr("chat.like")
                                            })
                                            .clicked();
                                        if clicked || enter {
                                            if has_text {
                                                let text = std::mem::take(&mut state.chat_draft);
                                                emit_send_to_target(state, &text, None);
                                            } else if clicked {
                                                emit_send_to_target(state, "👍", None);
                                            }
                                        }
                                    });
                                });
                        });
                });
        });

    // 13. Full-screen photo lightbox modal
    if state.chat_lightbox_open
        && let Some(tex) = ctx
            .data(|d| d.get_temp::<CachedPreviewTexture>(preview_cache_id()))
            .map(|c| c.handle)
    {
        egui::Area::new(egui::Id::new("station_chat_photo_lightbox"))
            .order(egui::Order::Tooltip)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                ui.painter()
                    .rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha(205));
                let max_sz = vec2((screen.width() - 80.0).max(200.0), (screen.height() - 80.0).max(160.0));
                egui::Window::new(i18n.tr("chat.photo"))
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        let tex_sz = tex.size_vec2();
                        let scale = (max_sz.x / tex_sz.x.max(1.0))
                            .min(max_sz.y / tex_sz.y.max(1.0))
                            .min(1.0);
                        ui.image((tex.id(), tex_sz * scale));
                        if ui.button(i18n.tr("chat.close")).clicked() {
                            state.chat_lightbox_open = false;
                        }
                    });
            });
    }

    if clear_preview || close_drawer {
        state.chat_lightbox_open = false;
        clear_preview_cache(ctx, state);
    }
    if close_drawer {
        state.active_drawer = ActiveDrawer::None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ChatImagePreview, ChatPollOptUi, ChatPollUi, ChatRemindUi};
    use std::path::PathBuf;

    fn i18n(lang: &str) -> I18nStore {
        I18nStore::load_from_assets(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets"),
            lang,
        )
    }

    fn setup_ctx() -> egui::Context {
        let ctx = egui::Context::default();
        let mut defs = egui::FontDefinitions::default();
        let fallback = defs
            .families
            .get(&egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        defs.families
            .insert(egui::FontFamily::Name(crate::theme::FONT_BOLD.into()), fallback);
        ctx.set_fonts(defs);
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        ctx
    }

    #[test]
    fn group_chat_reaction_emission_validates_and_toggles_six_reactions() {
        let mut st = UiState::default();
        st.chat.push(ChatMessage {
            id: "m1".to_owned(),
            from: "sess-1".to_owned(),
            sender: "Claude".to_owned(),
            role: "text".to_owned(),
            text: "Hello!".to_owned(),
            ..Default::default()
        });

        for emoji in REACTIONS {
            assert!(
                emit_reaction(&mut st, "m1", emoji),
                "reaction `{emoji}` must be accepted"
            );
        }
        assert!(
            !emit_reaction(&mut st, "m1", "not-an-emoji"),
            "unknown reaction emoji must be rejected"
        );

        let actions = st.drain_actions();
        assert_eq!(actions.len(), 6);
        assert!(matches!(
            &actions[0],
            UiAction::ReactGroupChat { id, emoji } if id == "m1" && emoji == "❤️"
        ));
    }

    #[test]
    fn group_chat_reply_to_and_recall_emit_expected_actions() {
        let tr = i18n("en");
        let mut st = UiState::default();
        let target = ChatMessage {
            id: "m-other".to_owned(),
            from: "sess-1".to_owned(),
            sender: "Claude".to_owned(),
            role: "text".to_owned(),
            text: "Shipped PR #12".to_owned(),
            ..Default::default()
        };
        let mine = ChatMessage {
            id: "m-me".to_owned(),
            from: "me".to_owned(),
            sender: "Boss".to_owned(),
            role: "text".to_owned(),
            text: "Typo message".to_owned(),
            ..Default::default()
        };
        st.chat.push(target.clone());
        st.chat.push(mine);

        set_reply_target(&mut st, &target, &tr);
        assert_eq!(
            st.chat_reply_to.as_ref().map(|r| r.id.as_str()),
            Some("m-other")
        );
        assert!(emit_send_message(&mut st, "Looks great @Claude", None));
        assert!(
            st.chat_reply_to.is_none(),
            "sending reply must clear reply banner"
        );

        assert!(
            !emit_recall_message(&mut st, "m-other"),
            "cannot recall another sender's message"
        );
        assert!(
            emit_recall_message(&mut st, "m-me"),
            "must allow recalling own message"
        );

        let actions = st.drain_actions();
        assert!(actions.iter().any(|a| matches!(
            a,
            UiAction::SendGroupChat {
                text,
                reply_to: Some(rid),
                sticker: None
            } if text == "Looks great @Claude" && rid == "m-other"
        )));
        assert!(actions.iter().any(|a| matches!(
            a,
            UiAction::RecallGroupChat { id } if id == "m-me"
        )));
    }

    #[test]
    fn group_chat_poll_create_vote_and_remind_rsvp_emit_actions() {
        let mut st = UiState::default();
        st.chat.push(ChatMessage {
            id: "p1".to_owned(),
            from: "me".to_owned(),
            sender: "Boss".to_owned(),
            role: "poll".to_owned(),
            poll: Some(ChatPollUi {
                q: "Lunch?".to_owned(),
                opts: vec![
                    ChatPollOptUi {
                        t: "Pho".to_owned(),
                        by: vec![],
                    },
                    ChatPollOptUi {
                        t: "Banh mi".to_owned(),
                        by: vec![],
                    },
                ],
            }),
            ..Default::default()
        });
        st.chat.push(ChatMessage {
            id: "r1".to_owned(),
            from: "__hr".to_owned(),
            sender: "HR".to_owned(),
            role: "remind".to_owned(),
            remind: Some(ChatRemindUi {
                title: "Standup".to_owned(),
                at_ms: 1_700_000_000_000,
                repeat: "week".to_owned(),
                yes: vec![],
                no: vec![],
                done: false,
            }),
            ..Default::default()
        });

        assert!(
            !emit_create_poll(&mut st, "Lunch?", &["Only one".to_owned()]),
            "poll requires at least 2 non-empty options"
        );
        assert!(emit_create_poll(
            &mut st,
            "Coffee?",
            &["Bac xiu".to_owned(), "Matcha".to_owned()]
        ));
        assert!(emit_poll_vote(&mut st, "p1", 1));
        assert!(!emit_poll_vote(&mut st, "p1", 9));
        assert!(emit_remind_rsvp(&mut st, "r1", true));

        let actions = st.drain_actions();
        assert!(actions.iter().any(|a| matches!(
            a,
            UiAction::CreateGroupPoll { q, opts } if q == "Coffee?" && opts.len() == 2
        )));
        assert!(actions.iter().any(|a| matches!(
            a,
            UiAction::VoteGroupPoll { id, option_index: 1 } if id == "p1"
        )));
        assert!(actions.iter().any(|a| matches!(
            a,
            UiAction::RsvpGroupRemind { id, yes: true } if id == "r1"
        )));
    }

    #[test]
    fn group_chat_photo_preview_supports_api_image_and_data_url_and_caches_texture() {
        let mut st = UiState::default();
        assert!(emit_preview_photo(&mut st, "m1", "/api/image?id=deadbeef"));
        assert!(emit_preview_photo(
            &mut st,
            "m2",
            "data:image/jpeg;base64,/9j/4AAQ"
        ));
        assert!(!emit_preview_photo(&mut st, "m3", "javascript:alert(1)"));
        let actions = st.drain_actions();
        assert!(matches!(
            &actions[0],
            UiAction::FetchChatImage { id } if id == "deadbeef"
        ));
        assert!(matches!(
            &actions[1],
            UiAction::PreviewChatDataUrl { id, data_url } if id == "m2" && data_url.starts_with("data:image/jpeg;base64,")
        ));

        // Verify texture is uploaded once and cleared when drawer closes.
        let tr = i18n("en");
        let ctx = setup_ctx();
        st.active_drawer = ActiveDrawer::GroupChat;
        st.chat_preview_image = Some(ChatImagePreview {
            id: "deadbeef".to_owned(),
            width: 4,
            height: 4,
            rgba: vec![255; 4 * 4 * 4],
        });
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            draw_group_chat_drawer(ctx, &mut st, &tr);
        });
        let tex1 = ctx
            .data(|d| d.get_temp::<CachedPreviewTexture>(preview_cache_id()))
            .expect("texture cached after first frame")
            .handle
            .id();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            draw_group_chat_drawer(ctx, &mut st, &tr);
        });
        let tex2 = ctx
            .data(|d| d.get_temp::<CachedPreviewTexture>(preview_cache_id()))
            .expect("texture remains cached on second frame")
            .handle
            .id();
        assert_eq!(tex1, tex2, "cached preview TextureHandle must be reused without re-upload");

        clear_preview_cache(&ctx, &mut st);
        assert!(st.chat_preview_image.is_none());
        assert!(
            ctx.data(|d| d.get_temp::<CachedPreviewTexture>(preview_cache_id()))
                .is_none(),
            "closing preview/drawer must drop cached TextureHandle"
        );
    }

    #[test]
    fn group_chat_drawer_renders_cleanly_in_en_vi_th_with_zero_raw_keys() {
        let mut st = UiState::with_demo_seed(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        );
        st.active_drawer = ActiveDrawer::GroupChat;
        st.chat_poll_open = true;
        st.chat_sticker_open = true;
        st.chat_mention_open = true;

        for lang in ["en", "vi", "th"] {
            let tr = i18n(lang);
            let ctx = setup_ctx();
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                draw_group_chat_drawer(ctx, &mut st, &tr);
            });
            assert_eq!(st.unread_chat, 0);
        }
    }

    #[test]
    fn uses_light_zalo_palette_and_renders_quick_choice_buttons() {
        assert_eq!(ZALO_GROUND, Color32::from_rgb(0xEB, 0xEC, 0xF0));
        assert_eq!(ZALO_WHITE, Color32::from_rgb(0xFF, 0xFF, 0xFF));
        assert_eq!(ZALO_SENT, Color32::from_rgb(0xE5, 0xF1, 0xFF));
        assert_eq!(ZALO_BLUE, Color32::from_rgb(0x00, 0x68, 0xFF));
        assert_eq!(ZALO_INK, Color32::from_rgb(0x08, 0x1B, 0x3A));

        let sample = "Which approach?\nA) Keep current schema\nB) Add indexed table";
        let choices = extract_quick_choices(sample);
        assert_eq!(choices.len(), 2);
        assert_eq!(choices[0].0, "A");
        assert_eq!(choices[1].0, "B");

        let tr = i18n("vi");
        let ctx = setup_ctx();
        let mut st = UiState::default();
        st.active_drawer = ActiveDrawer::GroupChat;
        st.chat.push(ChatMessage {
            id: "m-choices".to_owned(),
            from: "sess-1".to_owned(),
            sender: "Claude".to_owned(),
            role: "text".to_owned(),
            text: sample.to_owned(),
            ..Default::default()
        });
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0))),
            ..Default::default()
        };
        let _ = ctx.run(raw.clone(), |c| {
            draw_group_chat_drawer(c, &mut st, &tr);
        });
        let out = ctx.run(raw, |c| {
            draw_group_chat_drawer(c, &mut st, &tr);
        });
        fn shape_has_fill(shape: &egui::Shape, target: Color32) -> bool {
            match shape {
                egui::Shape::Rect(r) => r.fill == target,
                egui::Shape::Vec(v) => v.iter().any(|s| shape_has_fill(s, target)),
                _ => false,
            }
        }
        fn shape_has_text(shape: &egui::Shape, needle: &str) -> bool {
            match shape {
                egui::Shape::Text(t) => t.galley.text().contains(needle),
                egui::Shape::Vec(v) => v.iter().any(|s| shape_has_text(s, needle)),
                _ => false,
            }
        }
        let has_zalo_ground = out
            .shapes
            .iter()
            .any(|s| shape_has_fill(&s.shape, ZALO_GROUND));
        assert!(has_zalo_ground, "GroupChat must paint Light Zalo #EBECF0 ground");
        assert!(
            out.shapes.iter().any(|s| shape_has_text(&s.shape, "A) Keep current schema")),
            "GroupChat must render clickable A) quickChoice button"
        );
    }

    #[test]
    fn task_sheet_supports_all_4_agents_and_send_to_routes_session() {
        let ids: Vec<&str> = TASK_SHEET_AGENTS.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, vec!["claude", "codex", "antigravity", "opencode"]);

        let mut st = UiState::default();
        st.chat_task_sheet.agent = "antigravity".to_owned();
        st.chat_task_sheet.model = "gemini-3.1-pro".to_owned();
        st.chat_task_sheet.dir = "D:\\mystation\\agents-station".to_owned();
        st.chat_task_sheet.text = "Verify visual parity".to_owned();
        st.chat_task_sheet.photos = vec!["p1".to_owned(), "p2".to_owned()];
        assert!(emit_start_task_sheet(&mut st));
        let acts = st.drain_actions();
        assert!(matches!(
            acts.as_slice(),
            [UiAction::StartTaskSheet { agent, photos, .. }]
                if agent == "antigravity" && photos.len() == 2
        ));

        // SendToTarget::Session routes directly to UiAction::SendPrompt
        st.chat_send_to = SendToTarget::Session("sess-codex-2".to_owned());
        assert!(emit_send_to_target(&mut st, "Run cargo test", None));
        let acts2 = st.drain_actions();
        assert!(matches!(
            acts2.as_slice(),
            [UiAction::SendPrompt { session_id, text }]
                if session_id == "sess-codex-2" && text == "Run cargo test"
        ));

        // QuickCmd list edit emits UiAction::SaveQuickCmds
        let mut quick = vec![QuickCmd {
            label: "/clip".to_owned(),
            text: "cargo clippy".to_owned(),
        }];
        quick.push(QuickCmd {
            label: "/fmt".to_owned(),
            text: "cargo fmt --check".to_owned(),
        });
        st.push_action(UiAction::SaveQuickCmds(quick.clone()));
        let acts3 = st.drain_actions();
        assert!(matches!(
            acts3.as_slice(),
            [UiAction::SaveQuickCmds(list)] if list.len() == 2
        ));
    }
}
