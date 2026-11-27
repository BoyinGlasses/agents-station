# Agents Station — Windows 100% E2E Parity Certification Report

- **Date:** 2026-11-27 / 2026-11-28
- **Repository:** `d:\mystation\agents-station` (Windows Native Rust: Bevy + wgpu + egui + tokio + windows-sys)
- **Golden Oracle:** `d:\mystation\my-station` (read-only reference)
- **Ledger Score:** **587 / 587 `[x]` verified** (`0` `[~]` partial, `0` `[ ]` unported)

## 1. Locked Architectural Decisions Verified

1. **Default Graphics Quality (`Medium`):**
   - `prefs["quality"]` defaults to `"medium"` (`station_ui::shell::topbar::tests::plan_pill_uses_real_quota_not_usd_and_settings_defaults_to_medium`).
   - Full `Auto | High | Medium | Low` tier profiles and dynamic 42 ms frame-time auto-stepdown wired end-to-end (`station_3d::quality::tests::default_quality_is_medium_and_all_four_tiers_resolve_exact_profiles`, `auto_stepdown_triggers_after_sustained_42ms_frames_and_syncs_shadow_and_msaa`).
   - Full 4-tab Settings UI (`Office`, `Characters`, `Display`, `More`) implemented and tested in English, Vietnamese, and Thai.
2. **Displayed Brand Identity:**
   - UI surfaces retain `"Agents Station"` across `TopBar`, `/panel`, `/phone`, `Wrapped`, and `PhotoBar` (`assets/i18n/{en,vi,th}.json`, `topbar.rs`, `panel_view.rs`).
3. **Zero Hidden Shell/FFmpeg Spawns:**
   - `rg -n 'Command::new.*(powershell|wmic|ffmpeg)' crates/` returned `0` matches.
   - Weather fetch (`Open-Meteo`), win32 polyphonic audio (`waveOut` 48 kHz), battery telemetry (`GetSystemPowerStatus`), and MP4 H.264+AAC muxing run natively in-process.

## 2. Final Sequential Test Gate Results (`-j 1 -- --test-threads=1`)

All 6 workspace crates plus integration tests passed cleanly after the final code edit:

| Target | Passed | Failed | Ignored | Duration |
| :--- | ---: | ---: | ---: | ---: |
| `station-core --lib` | 202 | 0 | 0 | 16.02s |
| `station-launcher --lib` | 12 | 0 | 0 | 0.04s |
| `station-canvas2d --lib` | 20 | 0 | 0 | 2.81s |
| `station-3d --lib` | 129 | 0 | 0 | 78.93s |
| `station-ui --lib` | 82 | 0 | 0 | 0.71s |
| `station-app --bin agents-station` | 73 | 0 | 0 | 33.98s |
| `station-app --test capture_smoke` | 2 | 0 | 0 | 1.95s |
| **Total** | **520** | **0** | **0** | **134.44s** |

## 3. Single-Scene 3D/HUD Visual Captures & Media Foundation MP4

Each scene rendered cleanly in its own dedicated process invocation (`--capture-scene <scene> --out <path>`) and exited cleanly with zero leaks:

| Scene | Resolution | Size (bytes) | Visual Inspection Status |
| :--- | :---: | ---: | :--- |
| `native-cozy.png` | 1280x720 | 1,697,473 | Matched `oracle-cozy.png` (10 desks, wainscot, server rack, street terrain) |
| `native-pro.png` | 1280x720 | 1,837,293 | Matched `oracle-pro.png` (Boss room, War room, Library, Dining, Lounge, WC) |
| `native-hq.png` | 1280x720 | 1,928,134 | Matched `oracle-hq.png` (44 desks, 4 colored team zones, city grid) |
| `native-pro-night.png` | 1280x720 | 1,407,608 | Matched `oracle-pro-night.png` (warm lamps, string lights, night skyline) |
| `native-pro-country.png` | 1280x720 | 1,823,489 | Matched `oracle-pro-country.png` (paddy dikes, bamboo, river, bridge, buffalo) |
| `native-pro-beach.png` | 1280x720 | 1,400,348 | Matched `oracle-pro-beach.png` (animated waves, lighthouse, boats, bamboo huts) |
| `native-street-shops.png` | 1280x720 | 1,716,127 | Matched `oracle-street-shops.png` (GS25 walk-in room, utility wires, delivery bike) |
| `native-chibi-closeup.png` | 1280x720 | 1,244,362 | Matched `oracle-chibi-closeup.png` (distinct hairs, specs, cups, headsets) |
| `native-hud-pro-vi.png` | 1280x720 | 1,008,177 | Matched `oracle-hud-pro-vi.png` (recaptured post-HUD overlap polish, zero overlap) |
| `native-lite-2d-vi.png` | 1280x720 | 213,707 | Matched `oracle-lite-2d-vi.png` (7-col tabular table, hidden rail, `"Agents Station"`) |
| `native-timeline-gantt.png` | 1280x720 | 562,964 | Interactive Gantt swimlanes, summary strip, CSV export, post-polish clean |
| `native-settings-4tab.png` | 1280x720 | 947,232 | 4-tab Settings (`Office \| Characters \| Display \| More`), `Medium` selected |

- **Native MP4 Export (`artifacts/timelapse-1080p.mp4`):**
  - Generated directly via Win32 Media Foundation `IMFSinkWriter` (`crates/station-app/src/mp4_mux.rs`) with NV12 BT.709 H.264 video (`1080x1080` / `1080x1920` @ 30 fps) and 48 kHz stereo AAC lo-fi audio (`crates/station-app/src/clip_music.rs`).
  - Verified artifact size: **694,921 bytes**; confirmed ISO BMFF boxes: `ftyp`, `moov`, `avc1`, `mp4a`.
