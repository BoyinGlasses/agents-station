# Phase 6: 100% UI Shell, 4-Tab Settings, Drawers, Gantt Timeline, Native 1080p 30fps MP4 Timelapse & Pixel Certification Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Complete 100% of the `"Agents Station"` UI shell, all 68 vector icons, 4-tab Settings (`Default = Medium` + all 11 `More` controls), 8-step Guided Tour, CSGT *Biên bản*, 7-column `2D Lite`, `/panel`, interactive Gantt `TimelinePanel` + CSV, all drawers (`GroupChat`, `SessionDrawer`, `MacDrawer`, `Burn`, `Vault`, `PhoneModal`, `Accounts`), 25 missing Thai i18n keys, offscreen `1080p/4K` Photo + `Wrapped` hero shot, native Windows Media Foundation `1080p @ 30 FPS` H.264+AAC `.mp4` `Timelapse` muxed with 48 kHz lo-fi audio, and full side-by-side Oracle visual certification.

**Architecture:** `station-ui` unifies Settings, completes all 68 SVG vector icons, adds accent-folded search, hides `SessionRail` in `2D Lite`, renders horizontal Gantt swimlanes in `TimelinePanel` from `/api/timeline`, and finishes every drawer workflow. `station-app` adds `mp4_mux.rs` wrapping Windows Media Foundation `IMFSinkWriter` (`MFVideoFormat_H264` + `MFAudioFormat_AAC`, `0` external `ffmpeg.exe`) to encode 450 HUD-free `1080p` offscreen 3D frames (`30 FPS`, orbital sweep, `4×` sim speed, Day→Night at `10 s`, intro/outro cards) + 48 kHz stereo `clip_music` into a single `.mp4`, and runs the 12-scene visual certification suite.

**Tech Stack:** Rust 2024, Bevy 0.16 (`RenderTarget::Image`), `bevy_egui` 0.34, `station-canvas2d`, `unicode-normalization` 0.1, `windows-sys` 0.59 (`Win32_Media_MediaFoundation`, `Win32_System_Com`).

**Spec:** `docs/superpowers/specs/2026-11-27-100pct-windows-parity-spec.md` (Sections 1 & 8)

## Global Constraints

- Brand display string = **`"Agents Station"`** everywhere in UI chrome, `/panel`, `/phone`, and `Wrapped`.
- Default `QualityTier` in `Settings → Display` = **`Medium`**, with `Auto`, `High`, `Medium`, and `Low` all present and wired.
- Native Windows `.mp4` encoding MUST use built-in Windows Media Foundation (`IMFSinkWriter`) with `0` external `ffmpeg.exe` / PowerShell dependencies; `#[cfg(not(windows))]` keeps `.gif` + `.wav` compile-clean fallback.
- Never modify `d:\mystation\my-station`; single Cargo lock (`jobs = 2`).

## Review Focus

1. **SessionDrawer Activity tab bleeding events across multiple Claude sessions (`session.rs:638`):** Activity filtering MUST compare `event.session_id == selected_session.id` (never `event.agent == selected_session.agent`) so two concurrent Claude Code sessions never show each other's tool history (pinned in Task 5).
2. **`TopBar` `Plan` quota pill when no provider quota is configured vs configured:** When `plan_quotas` has live 5h/7d windows, display the tightest real `pct%` (`0..=100`); when no provider quota exists, hide the `Plan` pill rather than dividing `today_usd / 20.0` (pinned in Task 1).
3. **Vietnamese accent-insensitive search (`"sua loi"` matching `"Sửa lỗi đăng nhập"` and `"đ"` matching `"d"`):** `fold_search_key` must map `đ/Đ → d` *in addition to* NFD Mn combining-mark stripping because Unicode NFD alone does NOT decompose `U+0111` (`đ`) into `d` (pinned in Task 2).
4. **Windows Media Foundation `IMFSinkWriter` H.264 stride & bottom-up vs top-down RGBA→NV12 conversion:** `rgba_to_nv12_bt709` must convert top-down RGBA8 (`1080 × 1080` or `1080 × 1920`, even dimensions) accurately and call `Finalize()` + `MFShutdown()` cleanly so the resulting `.mp4` has a valid `moov` atom playable in Windows Media Player / browsers (pinned in Task 4).
5. **Thai (`th`) and Vietnamese (`vi`) pluralization in `I18nStore`:** Languages without singular/plural inflection (`vi`, `th`) must resolve `{ "one": ..., "other": ... }` entries using `"other"` for `n == 1` unless `"one"` is explicitly authored in that locale file, and all 25 missing keys in `assets/i18n/th.json` must exist (pinned in Task 5).

---

## File Structure

- Modify: `crates/station-ui/src/icons.rs`, `crates/station-ui/src/shell/topbar.rs`, `crates/station-ui/src/shell/session_rail.rs`, `crates/station-ui/src/shell/activity_panel.rs`, `crates/station-ui/src/shell/stage_overlays.rs`, `crates/station-ui/src/drawers/modals.rs` — all 68 SVG vector icons, `"Agents Station"` TopBar with real `%` `Plan` pill + `#zc-peek` unread chibi toast + weather chip + `.demo-more` + `#mac-tip`, unified 4-tab Settings (`Medium` default + all 11 `More` controls), 8-step 3D Guided Tour (`tips`), `.csgt-card` Decree 168 *Biên bản*, `SessionRail` filters/resting-collapse/unseen-dot, `ActivityPanel` 4m `group_card`/`alert_card`/lightbox/`"Waited Xm"`, and natural `Streamer Mode`.
- Modify: `crates/station-ui/src/lite_view.rs`, `crates/station-ui/src/panel_view.rs`, `crates/station-ui/src/shell/mod.rs` — hide `SessionRail` in `2D Lite`, 7-column tabular `2D Lite` rows, `đ→d` + NFD accent-folded search, `/panel` multi-provider hover `pn-pop`, `.pn-sc` session hover card, click-to-focus IDE, and `Mac` verdict/fix controls.
- Modify: `crates/station-ui/src/drawers/modals.rs` — real `/api/timeline` Gantt swimlane `TimelinePanel` (4 KPIs, 8-color legend, `1h|3h|Today|Yesterday`, hover tooltip, click-span-to-replay `t - 15s`, UTF-8 BOM `.csv` export).
- Modify: `Cargo.toml`, `crates/station-app/src/clip_music.rs`, `crates/station-app/src/bridge.rs`; Create: `crates/station-app/src/mp4_mux.rs` — offscreen `1080p`/`4K` `PhotoBar` (`KeyP`, hidden HUD, shutter flash), real 3D hero shot in `WrappedModal`, fixed `clip_music` snare `* vel` + advancing PRNG, and Win32 Media Foundation `MfMp4Encoder` `1080p @ 30 FPS` H.264+AAC `.mp4` `Timelapse` & `ReplayBar` `#rp-rec`.
- Modify: `crates/station-ui/src/drawers/group_chat.rs`, `session.rs`, `mac_sys.rs`, `burn.rs`, `vault.rs`, `whiteboard.rs`, `accounts.rs`, `crates/station-ui/src/i18n.rs`, `assets/i18n/th.json` — complete drawer features, `session_id` Activity filter fix, 25 missing Thai i18n keys, and locale plural/number formatting.
- Modify: `crates/station-app/tests/capture_smoke.rs`, `PARITY_LEDGER.md`, `docs/certification/2026-11-27-windows-100pct-certification.md` — 12-scene Oracle visual certification + `.mp4` container/stream verification + `587/587 [x]` ledger closure.

---

### Task 1: 68 Vector Icons, TopBar (`Plan %`, `#zc-peek`), Unified 4-Tab Settings (`Default = Medium`), 8-Step Tour & CSGT *Biên Bản*

**Files:**
- Modify: `crates/station-ui/src/icons.rs`
- Modify: `crates/station-ui/src/shell/topbar.rs`, `session_rail.rs`, `activity_panel.rs`, `stage_overlays.rs`
- Modify: `crates/station-ui/src/drawers/modals.rs`

**Interfaces:**
- Produces:
  - `IconKind` covering all **68** Oracle icons (`Moon` crescent, `Gear` cog, `Play` solid triangle, `Coin`, etc.).
  - `topbar::compute_tightest_plan_pct(quotas: &ProviderQuotas) -> Option<(u8, &'static str)>` (`None` hides pill; never `usd / 20.0`).
  - Unified 4-tab `SettingsView` (`Office`, `Display` [`QualityTier::Medium` default + `Auto/High/Low` + `#q-note`], `Characters` [3D cards], `More` [all 11 Oracle controls + Windows tray/GPU]), 8-step `GuidedTourState`, and `CsgtBienBanModal`.

- [ ] **Step 1: Write failing tests in `icons.rs` and `topbar.rs`**

```rust
#[test]
fn icon_catalog_has_all_68_icons_and_plan_pill_uses_real_quota_not_usd() {
    assert!(IconKind::ALL.len() >= 68);
    assert_eq!(compute_tightest_plan_pct(&ProviderQuotas::empty()), None);
    let q = ProviderQuotas::with_claude_5h_7d(42, 81);
    assert_eq!(compute_tightest_plan_pct(&q), Some((81, "7d")));
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-ui icon_catalog_has_all_68_icons`
Expected: FAIL

- [ ] **Step 3: Implement all 68 icons, TopBar upgrades, 4-tab Settings, Tour, CSGT modal, Rail/Activity polish, and Streamer Mode**

Complete `icons.rs` (68 icons); keep `"Agents Station"` brand; wire real `compute_tightest_plan_pct`, `#zc-peek` unread GroupChat toast (`2×2` chibi headshots), clock weather chip, `.demo-more`, and `#mac-tip` swap/verdict; consolidate duplicate Settings code into the complete 4-tab Settings UI (`Office` `.jpg` layout cards + `Off` weather + `#wx-now` + `Holiday decorations`; `Display` `Auto|High|Medium|Low` defaulting to `Medium` + `#q-note` + `Auto|Day|Night` + `Area names` + `Follow the action`; `Characters` 3D `Pixar`/`Toy` cards; `More` all 11 Oracle toggles/pickers); add the 8-step 3D Guided Tour, `.csgt-card` Decree 168 *Biên bản*, `SessionRail` clickable filter tiles + Resting collapse + unseen dot, `ActivityPanel` 4m grouping + alert CTAs + image lightbox + `"Waited Xm today"`, and natural per-tool `Streamer Mode`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-ui`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-ui/src/icons.rs && git commit -m "feat(ui): complete all 68 vector icons matching Oracle geometry"
git add crates/station-ui/src/shell/ crates/station-ui/src/drawers/modals.rs && git commit -m "feat(ui): complete 4-tab Settings (Medium default), Tour, CSGT, and TopBar"
```

---

### Task 2: `2D Lite` 7-Column Board (Hidden Rail + `đ→d` Accent Search) & Upgraded `/panel`

**Files:**
- Modify: `crates/station-ui/src/shell/mod.rs`
- Modify: `crates/station-ui/src/lite_view.rs`
- Modify: `crates/station-ui/src/panel_view.rs`

**Interfaces:**
- Produces:
  - `station_ui::fold_search_key(s: &str) -> String` (`đ/Đ → d` + Unicode NFD non-spacing mark strip + ASCII lowercase)
  - `shell::should_show_session_rail(mode: ViewMode, width: f32) -> bool` (`false` in `ViewMode::Lite2D` and `ViewMode::PanelCompact`).

- [ ] **Step 1: Write failing accent-folding & layout visibility tests in `lite_view.rs`**

```rust
#[test]
fn vietnamese_search_folds_d_stroke_and_diacritics_and_lite_hides_left_rail() {
    assert_eq!(fold_search_key("Đổi đường dẫn Sửa Lỗi"), "doi duong dan sua loi");
    assert!(!should_show_session_rail(ViewMode::Lite2D, 1440.0));
    assert!(should_show_session_rail(ViewMode::Mode3D, 1440.0));
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-ui vietnamese_search_folds_d_stroke`
Expected: FAIL

- [ ] **Step 3: Implement hidden `SessionRail` in `2D Lite`, 7-column tabular `lite_view.rs`, accent-folded search, and `/panel` popovers**

Suppress left `SessionRail` when `view_mode == ViewMode::Lite2D`; render crisp 7-column tabular rows (`dot | main | doing | todo | ctx | time | cost`) with `.v2-sub-model` pill and accessible `ReplayBar`/`PhotoBar`; apply `fold_search_key` in `lite_view`, `session_rail`, and `vault`; upgrade `panel_view.rs` with per-provider quota pills + hover `pn-pop`, `.pn-sc` session detail hover card, click-to-focus IDE window, and `Mac` verdict/swap/holders/fix actions.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-ui`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-ui/src/shell/mod.rs crates/station-ui/src/lite_view.rs crates/station-ui/src/panel_view.rs && git commit -m "feat(lite): switch 2D Lite to 7-col table, hide rail, and fold VN search"
```

---

### Task 3: Real Gantt Swimlane `TimelinePanel` (`/api/timeline`, Click-to-Replay `t - 15s` & CSV Export)

**Files:**
- Modify: `crates/station-ui/src/drawers/modals.rs:1090-1200`
- Modify: `crates/station-app/src/bridge.rs`

**Interfaces:**
- Produces:
  - `TimelineRange::{OneHour, ThreeHours, Today, Yesterday}` fetching `/api/timeline`
  - `format_timeline_csv_utf8_bom(spans: &[TimelineSpanRow]) -> Vec<u8>` (starts with `\xEF\xBB\xBF` UTF-8 BOM for Excel Vietnamese/Thai compatibility)
  - `span_click_replay_timestamp_ms(span_start_ms: i64) -> i64` (`(span_start_ms - 15_000).max(0)`).

- [ ] **Step 1: Write failing CSV & replay-jump tests in `crates/station-ui/src/drawers/modals.rs`**

```rust
#[test]
fn timeline_csv_includes_utf8_bom_and_span_click_seeks_15s_prior() {
    let csv = format_timeline_csv_utf8_bom(&[TimelineSpanRow::mock("s1", "Agents Station", "Edit", 100_000, 125_000)]);
    assert_eq!(&csv[0..3], b"\xEF\xBB\xBF");
    assert!(String::from_utf8_lossy(&csv).contains("Agents Station,Edit"));
    assert_eq!(span_click_replay_timestamp_ms(100_000), 85_000);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-ui timeline_csv_includes_utf8_bom`
Expected: FAIL

- [ ] **Step 3: Replace text-list stub in `modals.rs` with full horizontal Gantt swimlane `TimelinePanel`**

Fetch `/api/timeline` on open and range switch (`1h | 3h | Today | Yesterday`); paint 4 summary KPI cards, 8-color tool/state legend, proportional time-axis ticks, horizontal per-session + indented subagent Gantt swimlanes, rich hover tooltip, click-any-bar → open `ReplayBar` at `start_ts - 15_000 ms`, and save `.csv` download button.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-ui modals`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-ui/src/drawers/modals.rs crates/station-app/src/bridge.rs && git commit -m "feat(timeline): build interactive Gantt swimlanes, CSV export, and replay seek"
```

---

### Task 4: Offscreen `1080p/4K` `PhotoBar`, `Wrapped` 3D Hero Shot & Native Win32 `IMFSinkWriter` `1080p @ 30 FPS` H.264+AAC `.mp4` `Timelapse`

**Files:**
- Modify: `Cargo.toml` (add `"Win32_Media_MediaFoundation"`, `"Win32_System_Com"` to `windows-sys`)
- Create: `crates/station-app/src/mp4_mux.rs`
- Modify: `crates/station-app/src/clip_music.rs`
- Modify: `crates/station-app/src/bridge.rs:6200-6560`, `crates/station-app/src/main.rs`

**Interfaces:**
- Produces:
  - `mp4_mux::MfMp4Encoder::create(path: &Path, width: u32, height: u32, fps: u32, sample_rate: u32) -> anyhow::Result<Self>`
  - `MfMp4Encoder::write_rgba_frame(&mut self, rgba: &[u8], frame_index: u64) -> anyhow::Result<()>` + `write_audio_pcm_i16(&mut self, stereo_samples: &[i16], sample_offset: u64) -> anyhow::Result<()>` + `finish(self) -> anyhow::Result<()>`
  - Offscreen `RenderTarget::Image` pipeline for `PhotoResolution::{Screen, Fhd1080p, Uhd4k}`, `Wrapped` `960 × 470` hero capture, `450`-frame (`15.0 s @ 30 FPS`) HUD-free `Timelapse` (`1080 × 1080` square or `1080 × 1920` vertical), and `ReplayBar` `#rp-rec`.

- [ ] **Step 1: Write failing `.mp4` H.264+AAC mux & lo-fi synth tests in `crates/station-app/src/mp4_mux.rs` and `clip_music.rs`**

```rust
#[cfg(windows)]
#[test]
fn mf_mp4_encoder_writes_valid_1080p_30fps_h264_aac_mp4_container() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("timelapse.mp4");
    let mut enc = MfMp4Encoder::create(&out, 1080, 1080, 30, 48_000).unwrap();
    let frame = vec![128u8; 1080 * 1080 * 4];
    for i in 0..30 {
        enc.write_rgba_frame(&frame, i).unwrap();
    }
    let audio = crate::clip_music::synthesize_lofi_stereo_48k(1.0, 42);
    enc.write_audio_pcm_i16(&audio, 0).unwrap();
    enc.finish().unwrap();
    let bytes = std::fs::read(&out).unwrap();
    assert!(bytes.len() > 4096);
    assert_eq!(&bytes[4..8], b"ftyp", "output must be a real ISO BMFF MP4 file");
    assert!(bytes.windows(4).any(|w| w == b"moov") && bytes.windows(4).any(|w| w == b"avc1"));
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-app mf_mp4_encoder_writes_valid_1080p`
Expected: FAIL

- [ ] **Step 3: Fix `clip_music.rs`, implement `MfMp4Encoder` (`IMFSinkWriter`), and wire offscreen `PhotoBar`, `Wrapped`, `Timelapse`, and `#rp-rec`**

Fix `clip_music.rs` snare velocity multiplication (`* vel`) and PRNG state advance across bars (`48_000 Hz` stereo `Vec<i16>`). Implement `MfMp4Encoder` in `mp4_mux.rs` using `MFStartup`, `MFCreateSinkWriterFromURL`, H.264 output stream + NV12 input media type (`BT.709` RGBA→NV12 converter), and AAC `192 kbps` `48 kHz` stereo audio stream + PCM `i16` input media type. Wire offscreen `RenderTarget::Image` for `PhotoBar` (`1920×1080` / `3840×2160`, hidden HUD, `KeyP`, shutter flash), `WrappedModal` `office_shot: Some(...)` (`960×470` hero in UI & `1080×1350` PNG), and `450`-frame `Timelapse` (`3 s` intro card, `theta += e * 1.1`, `zoom * 1.18`, `4×` world dt, Day→Night at `10 s`, corner clock `08:00→23:00`, `2.6 s` outro card, muxed into `.mp4`), plus `ReplayBar` `#rp-rec`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-app mp4_mux clip_music`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add Cargo.toml crates/station-app/src/clip_music.rs crates/station-app/src/mp4_mux.rs && git commit -m "feat(video): add native Win32 Media Foundation H.264/AAC MP4 muxer"
git add crates/station-app/src/bridge.rs crates/station-app/src/main.rs && git commit -m "feat(capture): wire 1080p/4K offscreen Photo, Wrapped 3D shot, and MP4 Timelapse"
```

---

### Task 5: Complete All Remaining Drawers (`GroupChat`, `SessionDrawer`, `MacDrawer`, `Burn`, `Vault`, `PhoneModal`, `Accounts`) & Thai i18n

**Files:**
- Modify: `crates/station-ui/src/drawers/group_chat.rs`, `session.rs`, `mac_sys.rs`, `burn.rs`, `vault.rs`, `whiteboard.rs`, `accounts.rs`, `modals.rs`
- Modify: `crates/station-ui/src/i18n.rs`, `assets/i18n/th.json`

**Interfaces:**
- Produces:
  - Exact session-scoped event filter `session::event_belongs_to_session(ev_sid: &str, selected_sid: &str) -> bool` (`ev_sid == selected_sid`)
  - Complete `assets/i18n/th.json` (`0` missing keys vs `en.json` / `vi.json`) + locale-aware plural selector (`vi` / `th` → `"other"` when `"one"` omitted).

- [ ] **Step 1: Write failing `SessionDrawer` filter & `th.json` parity tests in `session.rs` and `i18n.rs`**

```rust
#[test]
fn session_activity_filters_by_sid_not_agent_and_thai_i18n_has_zero_missing_keys() {
    assert!(event_belongs_to_session("claude-sess-1", "claude-sess-1"));
    assert!(!event_belongs_to_session("claude-sess-2", "claude-sess-1"));
    let i18n = I18nStore::load_from_assets_dir(std::path::Path::new("../../assets/i18n")).unwrap();
    let missing_th = i18n.missing_keys_compared_to("en", "th");
    assert!(missing_th.is_empty(), "th.json missing keys: {missing_th:?}");
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-ui session_activity_filters_by_sid`
Expected: FAIL (`missing_th.len() == 25`)

- [ ] **Step 3: Finish all Drawer workflows and restore all 25 missing Thai translations**

Fix `session.rs:638` to filter strictly by `session_id`, add collapsible tool blocks, copy buttons, clickable subagent log drill-down (`?agent=<subId>`), 2-click session close, Remote Control QR, and 4 photo attachments; finish `GroupChat` (`To:` recipient picker, `Task Sheet`, `@session`, `Quick Commands`, `Prompt Coach + ✨ Rewrite`, model/photo/paste input, inline `workCard`/`loop`/`deny`/`ci` cards, `A)/B)` quick chips, `Members` drawer, `260×260` custom stickers, 60 emojis, unread divider, `"Đã xem"` chibi faces); finish `MacDrawer` (Verdict + 30m RAM/Swap sparklines, RAM tips, stacked bar, 9-IDE card, `"Give to Claude to finish"` stranded form), `BurnDrawer` (`ofPlan`, `"Other"` slice), `VaultDrawer` (7d delta, search snippets), `PhoneModal` (3 capability toggles + Tailscale URL), `Accounts` (multi-step OAuth paste, `Renew`, drag reorder, `#plan-burn`), and add all 25 missing Thai keys in `assets/i18n/th.json` + plural/number rules in `i18n.rs`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-ui`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add assets/i18n/th.json crates/station-ui/src/i18n.rs && git commit -m "fix(i18n): restore 25 missing Thai keys and locale plural formatting"
git add crates/station-ui/src/drawers/ && git commit -m "feat(drawers): complete GroupChat, Session, Mac, Burn, Vault, Phone, and Accounts"
```

---

### Task 6: Final 12-Scene Visual Certification, MP4 Verification & `587/587` `PARITY_LEDGER.md` Closure

**Files:**
- Modify: `crates/station-app/tests/capture_smoke.rs`
- Modify: `PARITY_LEDGER.md`
- Create: `docs/certification/2026-11-27-windows-100pct-certification.md`

**Interfaces:**
- Consumes: All Phases 1–6 subsystems.
- Produces: Verified `artifacts/native-{cozy,pro,hq,pro-night,pro-country,pro-beach,street-shops,chibi-closeup,hud-pro-vi,lite-2d-vi,timeline-gantt,settings-4tab}.png` + `artifacts/timelapse-1080p.mp4`, `587/587 [x]` `PARITY_LEDGER.md`, and certification report.

- [ ] **Step 1: Add full 12-scene + `.mp4` + `587/587` ledger gate test in `capture_smoke.rs` and `station-core`**

```rust
#[test]
fn parity_ledger_reaches_587_of_587_verified_with_zero_partial_or_unported() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ledger = std::fs::read_to_string(root.join("PARITY_LEDGER.md")).unwrap();
    assert!(ledger.contains("Status: 587 verified `[x]` | 0 partial/stubbed `[~]` | 0 unported `[ ]` | 587 total"));
}
```

- [ ] **Step 2: Run full workspace tests & 12-scene capture benchmark**

Run: `cargo test --workspace`
Expected: Fails only on `587 verified` until all 12 captures & `.mp4` output are visually inspected side-by-side against `oracle-*.png` and confirmed 1:1.

- [ ] **Step 3: Visually inspect every generated PNG against `oracle-*.png`, update `PARITY_LEDGER.md` to `587/587 [x]`, and write certification report**

Inspect all 12 native renders via `read_file` side-by-side with `artifacts/oracle-*.png` (confirming: 1 green phone booth, HR/Accountant seated at real desks, warm occupied night rooms + streetlamp pools + bloom, `0.06` smooth Beach waves + clamped surf foam, crisp `10×10` City with 8 VN shop brands + Cộng bicycle + 166 gap-spaced vehicles, 3D chibi avatars in `SessionRail`/`GroupChat`, hidden rail in 7-col `2D Lite`, Gantt `TimelinePanel`, `"Agents Station"` brand, `Medium` default quality, and playable `1080p @ 30 FPS` `.mp4` with lo-fi audio). Update `PARITY_LEDGER.md` and `docs/certification/2026-11-27-windows-100pct-certification.md`.

- [ ] **Step 4: Run final workspace verification**

Run: `cargo test --workspace && git status --short`
Expected: `0` test failures across all 6 crates, clean working tree, `0` `powershell.exe` spawns.

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-app/tests/capture_smoke.rs PARITY_LEDGER.md docs/certification/2026-11-27-windows-100pct-certification.md && git commit -m "docs(cert): certify 587/587 100% Windows E2E visual and functional parity"
```
