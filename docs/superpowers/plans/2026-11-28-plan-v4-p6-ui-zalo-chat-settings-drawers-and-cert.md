# Plan 6: 100% UI Shell, 2D Lite, Light Zalo GroupChat, 4-Tab Settings, Drawers, Typography, i18n & Low-RAM Visual Certification Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans (STRICTLY SEQUENTIAL — NEVER concurrent `cargo` or GPU captures). Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Achieve 100% pixel, interaction, and functional parity with `khanh020905/my-office` (`v0.6.0`) across `station-ui` and `station-app/src/bridge/`, fixing every layout collision, restoring Light Zalo Desktop `GroupChat` (all 9 subsystems), compact 7-col 2D Lite, all 7 missing `Settings -> More` controls, `MacDrawer` Verdict/sparklines/stacked bar, `SessionDrawer`, local-TZ `Timeline`, `/panel` hover card, 5-weight typography, i18n sync, and closing with single-scene low-RAM E2E certification.

**Architecture:** Keep `station-ui` pure immediate-mode `egui` over `UiState` + `UiAction`, keeping TopBar strictly collision-free at `1280×720` (moving native GUI Harnesses launcher to `SessionRail` header `+` button / Settings menu), matching Web CSS tokens/weights (`400, 500, 600, 700, 800`), eliminating all 3 dead `UiAction` variants and unpersisted toggles, and certifying each benchmark PNG one process at a time under the 7.32 GB host RAM guard.

**Tech Stack:** Rust 2024, `bevy_egui` 0.34, `egui`, `station-canvas2d`, `assets/fonts/*.ttf`, `assets/i18n/{en,vi,th}.json`.

**Spec:** `docs/superpowers/specs/2026-11-28-my-office-100pct-multi-agent-spec.md` (§1–§4)

## Global Constraints

- **Ultra-Low-RAM Rule:** `.cargo/config.toml` `jobs = 1`, `codegen-units = 4`. During `station-ui` tasks, run ONLY `cargo test -j 1 -p station-ui --lib <filter> -- --test-threads=1` (zero Bevy linking!). Run `station-app` link/captures ONLY at final certification, ONE scene per process invocation after checking free RAM/swap.
- **Brand & 4-Agent Scope:** Brand = `"Agents Station"`, 4 first-class agents (`Claude Code`, `Codex`, `Antigravity`, `OpenCode`), 100% `khanh020905/my-office` visual/layout fidelity.
- **Ultra-Atomic Commits:** 1 concern per Conventional Commit (`<= 72 chars`).

## Review Focus

1. **`1280×720` TopBar & 2D Lite Overlap-Free Invariant:** Left cluster and right cluster in `topbar.rs` MUST NEVER overlap at `1280px` in `en`, `vi`, or `th`, and `draw_chat_peek_toast` / `labels3d` MUST NEVER render when `view_mode == ViewMode::Lite2D` (pinned in Task 1).
2. **Zalo Peek Self-Message & Auto-Hide:** `draw_chat_peek_toast` MUST skip `m.from == "me"`, `m.kind == "sys"`, and `m.kind == "work"`, display as a `340 px` white `#FFFFFF` Zalo card with `2×2` avatar cluster, and auto-hide after `4.2 s` (pinned in Task 1).
3. **Persisted `streamer_mode` & 3D Whiteboard Redaction:** Toggling `streamer_mode` MUST emit `UiAction::SetStreamerMode(bool)`, persist to `prefs.json`, and immediately trigger 3D whiteboard redaction redraw in `bridge` (pinned in Task 4).
4. **Local-Timezone Gantt Axis & Non-Global Session Todos:** `TimelinePanel` MUST format time ticks in `chrono::Local` (not UTC!), and `SessionDrawer`'s `Steps` tab MUST display the selected session's `TodoWrite` list (never global whiteboard sticky notes!) (pinned in Task 5).
5. **Zero Hardcoded English & Zero Missing i18n Keys:** Every `i18n.tr(...)` call across `station-ui` and `station-app` (replacing broken `"common.copy"` with `"drawer.copy"`, localizing `whereabouts` and CSGT *Biên bản*) MUST resolve in all 3 locales (`en`, `vi`, `th`) with float-safe plurals (pinned in Task 6).

---

## File Structure

- Modify: `crates/station-ui/src/fonts.rs`, `crates/station-ui/src/theme.rs`, `crates/station-ui/src/icons.rs` — load all 5 font weights (`400, 500, 600, 700, 800` + `JetBrainsMono-600`), fix `IconKind::Chat` speech bubble geometry (`icons.js:48`).
- Modify: `crates/station-ui/src/shell/topbar.rs`, `crates/station-ui/src/shell/session_rail.rs`, `crates/station-ui/src/shell/activity_panel.rs`, `crates/station-ui/src/labels3d.rs`, `crates/station-app/src/bridge/labels.rs` — collision-free TopBar (move Harnesses to `SessionRail` header `+`, embed weather in `#clock`, single `DEMO · <sampleData>` chip, hide Phone button when LAN/Tunnel off, responsive label collapse), numeric red `1..5+` chat badge, `340px` white `#FFFFFF` Zalo peek card with `2×2` chibi cluster & `4.2s` auto-hide (hidden in 2D Lite), clean `agentMark` rail tiles + `.ri-rc` + blue unseen-done badge + stuck red row + persisted resting fold + subagent model badge, multi-select `ActivityPanel` filters + 4-min `.fg-card` grouping + `.fa` alert CTAs + hidden closed-session alerts (`PR #97`) + image thumbs, 3D worker tags hiding `· agent` & resting tags + localized event speech bubbles + `.tag--lost` dev-server pill + `.team-tag` + ambient bubbles.
- Modify: `crates/station-ui/src/lite_view.rs`, `crates/station-ui/src/shell/mod.rs` — compact single-container `.v2-rows` 7-column 1-line table rows matching `oracle-lite-2d-vi.png`, 2-row header (title row 1, tabs + `320px` search row 2), clickable todo popover, `.v2-subrow` indented subagents, unified top `.v2-perms` stack.
- Modify: `crates/station-ui/src/drawers/group_chat.rs`, `crates/station-app/src/bridge/actions_chat_tasks.rs` — Light Zalo Desktop theme (`#EBECF0` / `#FFFFFF` / `#E5F1FF` / `#0068FF` / `#081B3A`) + all 9 missing subsystems: `Task Sheet` (`4 agents + model + 4 photos`), `Send To` target bar (group / live session + cache chip + `📜` inline log / new conversation), `Quick Commands` bar & editor, `Prompt Coach + ✨ Rewrite`, inline `workCard`/`loopCard`/`denyCard`/`ciCard`, clickable `A)/B)` `quickChoices` (`PR #96`), 8 painted canvas stickers, `•••` menu + `👍` quick-like + unread divider + `✓✓ Đã xem` chibi faces, real 3D office photo capture & full-screen image lightbox.
- Modify: `crates/station-ui/src/shell/topbar.rs:920-1310`, `crates/station-ui/src/drawers/{accounts,burn,mac_sys,session,vault,whiteboard,modals}.rs`, `crates/station-ui/src/shell/stage_overlays.rs`, `crates/station-ui/src/panel_view.rs`, `crates/station-ui/src/state.rs` — remove duplicate Settings modal & 3 dead `UiAction` variants; move Time to `Office` tab + layout `.jpg` thumbs + `#wx-now`; add all 7 missing `Settings -> More` sections (`Notify`, `Prompt helper`, `#st-models`, `#st-loop`, `#st-macapprove`, `#st-farewell`, `#st-cache`) + persisted `streamer_mode`/`auto_close_tray`; `MacDrawer` Verdict Hero + 30m RAM/Swap sparklines + 6-cat `"Who holds RAM"` bar + IDE breakdown + Stranded `"Give to Claude"`; `SessionDrawer` 6 KPIs + collapsed `<details>` tool steps + real `TodoWrite` + `drawer.copy` + 2-click close RAM + QR + 4-photo compose + 2-step steer; `BurnDrawer` 2 tabs (`Today|7d`) + `% of weekly plan` + exact Opus/Sonnet colors + rollup row; `Accounts` provider dots + OAuth code paste + AGY `"When closed" / "Restart now"`; `PhoneModal` all 4 toggles + Tailscale; `WrappedModal` live 3D banner; `TimelinePanel` local TZ + hatches/markers/now line; `PhotoBar` `KeyP` + shutter flash; `ReplayBar` `[x10,x30,x60,x120]` + `#rp-rec` + `Space`; `Permissions` `.pc-bar` countdown + 2-click `StuckCard` stop + `DeniedCard` copy/timer + `CiCard` link; 3D-anchored `Whiteboard` + `PlaceCard` deploy/trophy/meeting; 3D-anchored cream-paper `#FBF8EE` Decree 168 `CsgtCard` with 8-step tracker; `/panel` hover `sessionCard` + 3 provider quota pills + `Enter` focus IDE.
- Modify: `scripts/sync-assets.mjs`, `assets/i18n/{en,vi,th}.json`, `crates/station-ui/src/i18n.rs`, `PARITY_LEDGER.md`, `docs/certification/` — regenerate `{en,vi,th}.json` from upstream + sync 23 Thai strings, float-safe plural rules + locale `num()`, eliminate all hardcoded English `whereabouts`/labels, run sequential single-scene certification & verify `PARITY_LEDGER.md`.

---

### Task 1: Fix TopBar Collisions, `IconKind::Chat`, White `340px` Zalo Peek, `SessionRail`, `ActivityPanel` & 3D Stage Labels

**Files:**
- Modify: `crates/station-ui/src/fonts.rs`
- Modify: `crates/station-ui/src/icons.rs:320-345`
- Modify: `crates/station-ui/src/shell/topbar.rs:60-245, 345-415, 810-870`
- Modify: `crates/station-ui/src/shell/session_rail.rs:245-530`
- Modify: `crates/station-ui/src/shell/activity_panel.rs:135-280, 505-560`
- Modify: `crates/station-ui/src/labels3d.rs`
- Modify: `crates/station-app/src/bridge/labels.rs`

**Interfaces:**
- Produces:
  - 5 loaded font families/weights (`400, 500, 600, 700, 800`, `JetBrainsMono-400/600`).
  - Collision-free TopBar (Harnesses moved to `SessionRail` header `+` button; weather inside clock chip; `Phone` button hidden unless LAN/Tunnel on; numeric red `1..5+` chat badge; speech bubble `IconKind::Chat` with bottom-left tail).
  - `draw_chat_peek_toast`: white `#FFFFFF` `340px` Zalo card with `2×2` chibi avatar cluster, skips `"me"`/`"sys"`/`"work"`, auto-hides after `4.2s`, hidden in `Lite2D`.
  - `SessionRail` clean brand `agentMark` tile + `.ri-rc` + blue unseen-done + stuck red + subagent model badge; `ActivityPanel` multi-select `HashSet` filters + 4-min `.fg-card` + `.fa` CTAs + hides closed-session alerts (`PR #97`); clean 3D worker tags & localized event speech bubbles + `.tag--lost` dev-server pill.

- [ ] **Step 1: Write failing tests in `topbar.rs`, `activity_panel.rs`, and `fonts.rs`**
  - `fonts::tests::loads_all_five_ui_weights_and_mono_600`
  - `shell::topbar::tests::chat_peek_ignores_self_me_auto_hides_and_hides_in_lite2d`
  - `shell::topbar::tests::topbar_1280px_vi_has_zero_left_right_overlap`
  - `shell::activity_panel::tests::multi_select_filters_and_hides_closed_session_alerts`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-ui --lib "loads_all_five|chat_peek_ignores|zero_left_right_overlap|hides_closed_session" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement font weights, `IconKind::Chat`, TopBar, Zalo peek, `SessionRail`, `ActivityPanel`, and 3D labels**
- [ ] **Step 4: Run tests to verify pass & commit atomically**
  Run: `cargo test -j 1 -p station-ui --lib "fonts::|icons::|shell::" -- --test-threads=1` -> PASS.

---

### Task 2: Rewrite `2D Lite` Into Compact Grouped 7-Column `.v2-rows` Table (`oracle-lite-2d-vi.png` Parity)

**Files:**
- Modify: `crates/station-ui/src/lite_view.rs:300-720`
- Modify: `crates/station-ui/src/shell/mod.rs:75-145`

**Interfaces:**
- Produces:
  - Header row 1 (`Phiên Claude` / `Sessions`), row 2 (`.v2-tabs` left + `320px` search right).
  - Single shared `.v2-rows` rounded table card per status group with `1px` dividers and compact 1-row 7-col grid (`8px dot | title+1 subline | icon+doing | todo popover | 44px ctx bar+% | time | $cost`) + indented `.v2-subrow` subagents + unified top `.v2-perms` stack.

- [ ] **Step 1: Write failing layout test in `lite_view.rs`**
  - `lite_view::tests::renders_compact_single_row_height_le_52px_and_hides_3d_overlays`
- [ ] **Step 2: Run test to verify failure**
  Run: `cargo test -j 1 -p station-ui --lib renders_compact_single_row -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement `.v2-rows` 7-column tabular layout & todo popover**
- [ ] **Step 4: Run tests to verify pass & commit**
  Run: `cargo test -j 1 -p station-ui --lib lite_view:: -- --test-threads=1` -> PASS.

---

### Task 3: Upgrade `GroupChat` to Light Zalo Desktop Theme + All 9 Interactive Subsystems

**Files:**
- Modify: `crates/station-ui/src/drawers/group_chat.rs`
- Modify: `crates/station-ui/src/state.rs` (remove dead `PostGroupChat`, add `TaskSheetState`, `SendToTarget`, `QuickCmd`)
- Modify: `crates/station-app/src/bridge/actions_chat_tasks.rs` (real 3D viewport capture for `SendGroupPhoto`, quick-reply `A)/B)` dispatch to target session, quick commands CRUD)

**Interfaces:**
- Produces:
  - Floating `460px` Light Zalo panel (`#EBECF0` ground, `#FFFFFF` header/received, `#E5F1FF` sent, `#0068FF` blue accent, `#081B3A` ink).
  - Full 9 subsystems: `Task Sheet` (`4 agents + model + 4 photos`), `Send To` target selector + cache chip + `📜` inline transcript, `Quick Commands` bar + editor, `Prompt Coach + ✨ Rewrite`, inline `workCard`/`loopCard`/`denyCard`/`ciCard`, clickable `A)/B)` `quickChoices` (`PR #96`), 8 painted canvas stickers, `•••` menu + `👍` quick-like + unread divider + `✓✓ Đã xem` chibi faces, inline photo thumbnails + full-screen lightbox.

- [ ] **Step 1: Write failing tests in `group_chat.rs`**
  - `drawers::group_chat::tests::uses_light_zalo_palette_and_renders_quick_choice_buttons`
  - `drawers::group_chat::tests::task_sheet_supports_all_4_agents_and_send_to_routes_session`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-ui --lib "uses_light_zalo_palette|task_sheet_supports_all_4" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement Light Zalo `GroupChat` & wire bridge actions**
- [ ] **Step 4: Run tests to verify pass & commit atomically**
  Run: `cargo test -j 1 -p station-ui --lib drawers::group_chat:: -- --test-threads=1` -> PASS.

---

### Task 4: Complete All 4 `Settings` Tabs (All 7 Missing `More` Sections + Persisted Toggles) & Remove Dead `UiAction`s

**Files:**
- Modify: `crates/station-ui/src/shell/topbar.rs:920-1310`
- Modify: `crates/station-ui/src/drawers/modals.rs:965-1040` (remove duplicate Settings window)
- Modify: `crates/station-ui/src/state.rs:978-1215` (remove dead `TriggerPhoto`, `PostGroupChat`, `SaveWhiteboard`; add `SetStreamerMode`, `SetAutoCloseTray`, `SaveModelPolicy`, `SaveLoopPolicy`, `SetFarewellDays`, `SetCacheAlert`)
- Modify: `crates/station-app/src/bridge/actions_office.rs`

**Interfaces:**
- Produces:
  - Single `408px` anchored Settings popover:
    - `Office`: layout `.jpg` preview thumbnails (`layout-{cozy,pro,hq}.jpg`), backdrop, Time (`Auto|Day|Night`), weather (`#wx-now`), holidays.
    - `Characters`: `360×260` `Pixar` & `Toy` duo cards.
    - `Display`: Quality cards with `.q-bars` (`High` default), area names, 2-col language grid, volume/mute, persisted `streamer_mode` (triggers 3D whiteboard redraw!).
    - `More`: ALL 7 missing sections (`Notify` phone+bell, `Prompt helper` coach, `#st-models` main/sub/split, `#st-loop` tries/min, `#st-macapprove`, `#st-farewell` `14|30|60|90d`, `#st-cache`, quarterly `drill` toggle + trigger, persisted `close_to_tray`).

- [ ] **Step 1: Write failing tests in `topbar.rs` and `state.rs`**
  - `shell::topbar::tests::settings_more_exposes_all_7_control_groups_and_persists_streamer`
  - `state::tests::zero_dead_ui_action_variants`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-ui --lib "settings_more_exposes|zero_dead_ui_action" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement complete 4-tab Settings, remove duplicate window & dead actions, wire `bridge/actions_office.rs`**
- [ ] **Step 4: Run tests to verify pass & commit atomically**
  Run: `cargo test -j 1 -p station-ui --lib "settings_more_exposes|zero_dead_ui_action|topbar::" -- --test-threads=1` -> PASS.

---

### Task 5: Complete `MacDrawer`, `SessionDrawer`, `BurnDrawer`, `Accounts`, `Vault`, `Whiteboard`, `Modals`, `StageOverlays` & `/panel`

**Files:**
- Modify: `crates/station-ui/src/drawers/{mac_sys,session,burn,accounts,vault,whiteboard,modals}.rs`
- Modify: `crates/station-ui/src/shell/stage_overlays.rs`
- Modify: `crates/station-ui/src/panel_view.rs`

**Interfaces:**
- Produces:
  - `MacDrawer`: Verdict Hero card + dual 30-min RAM/Swap sparklines + 6-category `"Who holds RAM"` stacked bar + 9-IDE sub-breakdown card + Plan Quota meters + dev-server owner/conn badge + Stranded `"Give to Claude to finish"` form & ignored-dirs warning.
  - `SessionDrawer`: 6 KPI tiles, `drawer.copy`/`drawer.copied` (fixing `"common.copy"`), collapsed `<details>` consecutive tool steps, `role == "summary"` compaction block, real `TodoWrite` steps (not whiteboard stickies!), 2-click `"Close session (RAM)"`, Remote Control QR, 4-photo compose + sent strip + 2-step steer confirm, conditional header `Undo` button with `changedAfter`/`big` badges.
  - `BurnDrawer`: `Today | 7d` tabs, `% of weekly plan` pill, exact Opus (`#5B8DEF`) / Sonnet (`#F0883E`) / Haiku (`#3ECFA0`) colors, live dots + `"N other sessions"` rollup.
  - `Accounts`: 3 provider status dots, Claude OAuth code paste & terminal snippets, Codex `older` warning, Antigravity `"When closed"` / `"Restart now"` confirmation, `#plan-burn` top consumer callout.
  - `VaultDrawer`: week-over-week delta & `vault.goneNote`.
  - `Whiteboard` & `PlaceCard`: 3D-anchored `370px` whiteboard card with full per-session todos; `deploy` CI links & `"Test rocket"`, `director` trophy shelf, `meeting` subagent click -> `Subagents` tab.
  - `Modals` & `StageOverlays`: `PhoneModal` all 4 permission toggles + Tailscale + AC warning; `WrappedModal` live 3D banner; `TimelinePanel` `chrono::Local` ticks + diagonal wait hatches + event triangle markers + `now` line; `PhotoBar` `KeyP` + shutter flash; `ReplayBar` `[x10,x30,x60,x120]` + `#rp-rec` + `Space`; `Permissions` `.pc-bar` countdown + `DeniedCard` copy/timer + 2-click `StuckCard` stop + `CiCard` link; 3D-anchored cream-paper `#FBF8EE` Decree 168 `CsgtCard` with 8-step tracker & localized fields.
  - `/panel`: passive hover/focus `sessionCard` popover, 3 separate provider quota pills, `Enter` opening IDE window, Mac verdict/hog fixes, shortcut footer.

- [ ] **Step 1: Write failing targeted tests in `station-ui`**
  - `drawers::session::tests::steps_tab_uses_session_todos_not_whiteboard_and_no_common_copy`
  - `drawers::modals::tests::timeline_formats_local_timezone_not_utc`
  - `shell::stage_overlays::tests::replay_bar_speeds_are_10_30_60_120_with_record_button`
  - `drawers::mac_sys::tests::renders_verdict_sparklines_stacked_bar_and_stranded_assign`
  - `panel_view::tests::enter_opens_ide_window_and_hover_opens_session_card`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-ui --lib "steps_tab_uses_session|timeline_formats_local|replay_bar_speeds|renders_verdict_sparklines|enter_opens_ide" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement fixes one drawer/module at a time, running `cargo check -j 1 -p station-ui --lib` between slices**
- [ ] **Step 4: Run `station-ui` tests sequentially & commit atomically per drawer**
  Run: `cargo test -j 1 -p station-ui --lib -- --test-threads=1` -> PASS.

---

### Task 6: Fix `sync-assets.mjs` i18n JSON Generator, Thai 23-Key Sync, Float Plurals, Localized `whereabouts` & Final Low-RAM Sequential Certification

**Files:**
- Modify: `scripts/sync-assets.mjs`
- Modify: `assets/i18n/{en,vi,th}.json`
- Modify: `crates/station-ui/src/i18n.rs:115-155`
- Modify: `crates/station-app/src/bridge/sync.rs` (localized `whereabouts` via `I18nStore`)
- Modify: `crates/station-app/src/bridge/capture_media.rs` (localized photostrip caption)
- Modify: `PARITY_LEDGER.md`, `docs/certification/2026-11-28-my-office-100pct-multi-agent-cert.md`

**Interfaces:**
- Produces:
  - `i18n.rs`: float-safe `f64` plural resolution (`"1.0"` -> `"one"`, `"0.5"` -> `"other"`) + locale `fmt_num(val, digits)`.
  - `sync-assets.mjs` regenerating `{en,vi,th}.json` cleanly (zero stale `assets/i18n/locales/*.js` dead files, all 23 Thai strings synced, `ministop.svg` synced).
  - Zero hardcoded English strings in `topbar.rs`, `stage_overlays.rs`, `bridge/sync.rs`.

- [ ] **Step 1: Write failing tests in `i18n.rs`**
  - `i18n::tests::float_plurals_and_all_ui_keys_exist_across_en_vi_th`
- [ ] **Step 2: Run test to verify failure**
  Run: `cargo test -j 1 -p station-ui --lib float_plurals_and_all_ui_keys -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Fix `i18n.rs`, `sync-assets.mjs`, `{en,vi,th}.json`, and remaining localized strings**
- [ ] **Step 4: Final Low-RAM Sequential Gate (1 crate at a time, NEVER `--workspace`!)**
  Check host free RAM/swap first (`FreeSwap_MB >= 2048`), then run ONE by ONE:
  1. `cargo test -j 1 -p station-core --lib -- --test-threads=1`
  2. `cargo test -j 1 -p station-launcher --lib -- --test-threads=1`
  3. `cargo test -j 1 -p station-canvas2d --lib -- --test-threads=1`
  4. `cargo test -j 1 -p station-3d --lib -- --test-threads=1`
  5. `cargo test -j 1 -p station-ui --lib -- --test-threads=1`
  6. `cargo test -j 1 -p station-app --bin agents-station -- --test-threads=1`
- [ ] **Step 5: Sequential Single-Scene Visual Certification & Ledger Closure**
  Run `agents-station.exe --capture-scene <scene> --out artifacts/native-<scene>.png` **strictly ONE scene per invocation**, visually inspect every PNG against `oracle-*.png` via `read_file`, confirm zero regressions, update `PARITY_LEDGER.md` to verified `[x]`, publish `docs/certification/2026-11-28-my-office-100pct-multi-agent-cert.md`, and commit atomically.
