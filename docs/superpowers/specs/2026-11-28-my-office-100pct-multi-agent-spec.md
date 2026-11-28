# Agents Station — 100% `my-office v0.6.0` Parity + First-Class Multi-Agent Architecture Spec

- **Date:** 2026-11-28
- **Status:** Approved by Master (Approach 1 locked)
- **Target Repository:** `d:\mystation\agents-station` (Native Rust: Bevy 0.16 + wgpu + `bevy_egui` 0.34 + Axum 0.8 + Tokio + `windows-sys` 0.59)
- **Visual/UX/3D Golden Base:** `https://github.com/khanh020905/my-office` (`v0.6.0`, commit `b682288`)
- **Multi-Agent Reference:** Unified real adapters for **4 first-class agents** (`Claude Code`, `Codex`, `Antigravity`, `OpenCode`) — dropping unused `ZCode` clutter from primary UI while keeping custom GUI harness entries in `station-launcher`.

---

## 1. Locked Master Decisions & Product Contract

1. **Brand & Multi-Agent Positioning:**
   - Displayed desktop brand remains **`"Agents Station"`** across `TopBar`, window title, `/panel`, `/phone`, tray tooltip, and `Wrapped` header.
   - In-world 3D Vietnamese signage, reception/office props, and `"MY OFFICE · LIVE"` TV / `"Công ty My Office"` locale semantics match `khanh020905/my-office` (`b682288`) conventions cleanly.
2. **100% Visual, 3D Modeling, Shader, Lighting & UX Parity with `khanh020905/my-office` (`b682288`):**
   - Desktop default graphics tier is **`High`** (matching `scene/quality.js:32`: `2048×2048` soft shadows, `4×` MSAA, Night `Bloom` enabled, `160×40` smooth chibi `hair_shell`, `11×11` city grid, `166` traffic pool) with automatic frame-time step-down (`> 42 ms` sustained `4 s` → `Medium` → `Low`) and full 4-tier selector (`Auto | High | Medium | Low`).
   - Restore **`Ministop`** chain (`ministop.svg`, `#003894/#FFD200/#E60012`, `softserve` + `fryer`, `hold('chicken')` drumstick prop, mother + child soft-serve vignette) and `hold('phone')` pickleball filming prop removed by the intermediate fork.
   - Keep TopBar 100% collision-free at `1280×720` (move `station-launcher` GUI Harnesses launcher out of the TopBar collision path into the `SessionRail` header `+` button / Settings menu, never overlapping `[3D | 2D]`).
3. **First-Class 4-Agent Engine (Approach 1 — Zero Passive/Empty Stubs):**
   - **`Claude Code`**: Native hooks (`agents-station.exe hook`), `~/.claude/projects/**/*.jsonl` + `subagents/*.jsonl` tailer, `~/.claude/sessions/*.json` desk/inbox poller, `statusLine` rate-limit & context sync, OTLP `/v1/metrics` + `/v1/logs` (with `gzip` & project `cwd`), `claude --bg`, `--resume`, `steer`, OAuth `api.anthropic.com/api/oauth/usage` + 98% auto-switch + `Auto-Resume` + token-expiry renewal (`PR #85/#86`).
   - **`Codex`**: `~/.codex/hooks.json`, real `~/.codex/sessions/**/*.jsonl` (`response_item` array content parser), live **`codex app-server` NDJSON RPC** (`AgentRpcClient` wired into `tasks.rs` & `models.rs`) for multi-turn threads, interactive `execCommandApproval`/`applyPatchApproval`, model list, and `account/rateLimits/read` 98% auto-switch.
   - **`Antigravity`**: `~/.gemini/config/hooks.json`, live `~/.gemini/antigravity*/conversations/*.db` watcher (`PR #98` **actually pushing `antigravity:<id>` sessions into `OfficeState`**!), `~/.gemini/antigravity/brain/<id>/.system_generated/logs/transcript.jsonl` transcript & subagent reader for `SessionDrawer`, `agy --acp` (`initialize → session/new → session/prompt` + `session/request_permission`), and safe `state.vscdb` seat swap (never mutating live DB while IDE is open unless user confirms `"Restart now"`).
   - **`OpenCode`**: OpenCode v1 + v2 plugin (`createOfficePlugin` + `createOpenCode2Plugin` with blocking `permission.asked`, `question.asked`, `session.tool.*`, `session.error`, `session.interrupted`), local OpenCode session history reader for `/api/log`, and `opencode acp` / `opencode run` task execution + model list.
   - **Shared Control Plane Across All 4 Agents**: Unified `OfficeState` approval queue (`45s` desktop hold, `keepForPhone` up to `600s` when away, `5s` `watchBack` OS-idle release back to IDE, `"always"` `updatedPermissions` forwarding), 12-pattern Windows+POSIX `danger.rs` guard (blocking `Remove-Item -Recurse`, `rmdir /s`, `del /f`, `rm -r`, `irm|iex`, `git push +ref`, `git restore .`), Undo `confirm`/`reject`, Stuck-loop breaker, GroupChat `Task Sheet` / `Send To` / `A)/B)` quick replies, and `/phone` `"Tổng quan"` responsive mobile experience.

---

## 2. MANDATORY Ultra-Low-RAM Execution Protocol (7.32 GB Multi-Process Windows Host)

> **Hard Safety Rule:** The host runs multiple active desktop workloads with **`7.32 GB` total physical RAM** (frequently **`< 1.0 GB` free physical RAM**). Any plan execution step that triggers parallel `rustc`, parallel `link.exe`, multi-threaded Bevy test suites, or concurrent GPU captures WILL crash the host. Every plan and executor MUST obey all 6 rules below without exception:

1. **Cargo Concurrency & Codegen Cap (`.cargo/config.toml` & `Cargo.toml`):**
   - Pin `.cargo/config.toml` to `jobs = 1` (single `rustc` process max) and `[env]` `CARGO_BUILD_JOBS = "1"`, `RAYON_NUM_THREADS = "1"`, `TOKIO_WORKER_THREADS = "2"`.
   - Pin `[profile.dev]` to `debug = 0`, `codegen-units = 4`, `incremental = true`, `split-debuginfo = "packed"` (prevents 16–256 simultaneous LLVM codegen workers from spiking RAM during compiles).
   - Pin `[profile.release]` to `lto = false`, `codegen-units = 2`, `strip = "symbols"` (avoids multi-GB MSVC thin-LTO link spikes on 8 GB hosts).
2. **Modularize the `625 KB` `bridge.rs` Monolith FIRST (Plan 1 Task 1):**
   - Split `crates/station-app/src/bridge.rs` (~15,000 lines in 1 compilation unit!) into focused `< 120 KB` submodules under `crates/station-app/src/bridge/` (`mod.rs`, `sync.rs`, `actions_office.rs`, `actions_chat_tasks.rs`, `actions_sys_accounts.rs`, `labels.rs`, `capture_media.rs`) so incremental edits compile small MIR units instead of spiking `rustc` past 1.8 GB.
3. **Strict Single-Crate, Single-Test, Single-Thread Verification:**
   - **BANNED:** `cargo test --workspace`, `cargo clippy --workspace`, `cargo check --workspace`, or any two concurrent `cargo` processes.
   - **REQUIRED:**
     - During multi-slice edits: `cargo check -j 1 -p <single-crate> --lib` (zero linking RAM!).
     - For TDD red/green: `cargo test -j 1 -p <single-crate> --lib <exact_test_filter> -- --test-threads=1`.
     - Run full single-crate suite ONLY at end of that crate's plan: `cargo test -j 1 -p <single-crate> --lib -- --test-threads=1`.
     - Never compile `station-app` while working inside `station-core`, `station-launcher`, `station-canvas2d`, `station-3d`, or `station-ui`.
4. **Sequential Execution Only (`executing-plans` / Single Executor):**
   - **NEVER** dispatch parallel build/test subagents on this host. Execute strictly sequentially one task at a time; read-only inspection subagents must never invoke `cargo` or run binaries.
5. **Pre-Flight Memory Guard Before Heavy Links (`station-3d`, `station-app`) & Captures:**
   - Before linking `station-app.exe` or running `--capture-scene`, check host headroom via 1-line check:
     `powershell -NoProfile -Command "$o=Get-CimInstance Win32_OperatingSystem; Write-Output ('FreeRAM_MB=' + [math]::Round($o.FreePhysicalMemory/1024) + ' FreeSwap_MB=' + [math]::Round($o.FreeSpaceInPagingFiles/1024))"`
   - Wait if `FreeSwap_MB < 2048` (abort and notify Master rather than risking BSOD/OOM).
6. **Single-Scene Headless Capture + Immediate Exit:**
   - Run `--capture-scene <scene> --out <path>` **one scene at a time**, waiting for process termination before starting the next so GPU VRAM and Private Working Set drop back to `0 MB`.
   - Never run Node.js, Next.js, Chromium, Playwright, or FFmpeg during Rust build/test execution.

---

## 3. Six-Plan Architecture & Dependency Map

```mermaid
flowchart LR
  P1["Plan 1: Low-RAM Guard + bridge split + 4-Agent Backend & /phone"] --> P2["Plan 2: PBR Lighting, Night Mode, IBL, Fog, Shaders & Camera"]
  P2 --> P3["Plan 3: 3D Rooms, Furniture, 22 Props, Chibi Rig & Portraits"]
  P3 --> P4["Plan 4: City/Country/Beach Backdrops, Ministop, 8 VN Shops & Street"]
  P4 --> P5["Plan 5: Cast, Real Outdoor Nav, 15 Life Systems, Replay & 48kHz Audio"]
  P5 --> P6["Plan 6: TopBar, 2D Lite, Light Zalo Chat, Settings, Drawers & Cert"]
```

| Plan | File | Owned Crates | Independently Testable Deliverable |
|---|---|---|---|
| **Plan 1** | `docs/superpowers/plans/2026-11-28-plan-v4-p1-ram-guard-and-multi-agent-backend.md` | `.cargo`, `station-core`, `station-launcher`, `station-app` (`bridge/`, `cli`, `tray`) | Low-RAM `jobs=1` build, split `bridge/`, honest ledger, 4-agent real RPC/hooks/transcripts, Windows `danger.rs`, `45s`/`keepForPhone`/`watchBack`, OTLP `gzip`+`cwd`, named/revoked tunnel, `/phone` `"Tổng quan"` + `?since=`, Tray alerts. |
| **Plan 2** | `docs/superpowers/plans/2026-11-28-plan-v4-p2-pbr-lighting-shaders-sky-and-camera.md` | `station-3d` (`lights`, `ibl`, `sky`, `shaders`, `palette`, `quality`, `camera`, `interact`, `lib`) | Calibrated Day/Night PBR (`52%` night ratio, `250k lm` `ROOM_LAMPS`, 5th terrace light), Charlie velvet sheen, HDR-compensated fog + 2D sky, live `ShopInteriorMaterial`, world-space `hover_outline.wgsl`, particle steam/smell, exact camera/FP/picking. |
| **Plan 3** | `docs/superpowers/plans/2026-11-28-plan-v4-p3-3d-rooms-furniture-props-and-chibi.md` | `station-3d` (`rooms`, `desks`, `furniture`, `pro_floor`, `props`, `props_detail`, `chibi*`, `portraits`), `station-canvas2d` | Outward-wound lamp shades/bins, fixed GPU `update_material_surface` + live `TestsBoard`, `areaRug` & `tabsMesh`, non-shadowing Aquarium/Karaoke, baseline `WallTv`, `384×216` `GameTv` + podium/rounds, non-sleeping idle Chibis + `Capsule`/`RoundedBox` + `chicken`/`phone` props + transparent/gradient `PortraitStudio`. |
| **Plan 4** | `docs/superpowers/plans/2026-11-28-plan-v4-p4-backdrops-ministop-shops-street-life.md` | `station-3d` (`street/*`), `station-canvas2d` (`vn_shop_brands`, `street_surfaces`, `brands`) | Un-tinted City facades + RNG sync, `lampAt`/`avoid` poles, open-shop night pools, `NotShadowCaster` Countryside dikes/rice, ~35 Beach palms, restored `Ministop` + 8 VN shop interiors/decals/painted fronts, `busyAt` traffic + fixed ambulance/Grab decals + scheduled animated 12 vignettes & real CSGT. |
| **Plan 5** | `docs/superpowers/plans/2026-11-28-plan-v4-p5-cast-nav-life-replay-and-audio.md` | `station-3d` (`people`, `nav`, `cast/*`, `life_systems/*`, `demo`, `replay`, `audio`) | Zero `"Huy"`/`"An"` leak, seated initial demo, active `Wc`/`Sink` + subagent stations + real `SpotFinder` outdoor routes, workday staff routines, wired Fire Drill/Lift/Nap/Quota/Postbox/Weather/Photostrips/Trophies, midnight Replay `10x..120x` + `#rp-rec`, `12ms` exponential 48 kHz audio + `whistle()`/`clink()`. |
| **Plan 6** | `docs/superpowers/plans/2026-11-28-plan-v4-p6-ui-zalo-chat-settings-drawers-and-cert.md` | `station-ui`, `station-app` (`bridge/*`, `capture`), `scripts/sync-assets.mjs`, `assets/i18n/` | Zero-overlap TopBar + fixed Chat icon + white `340px` Zalo peek, 7-col `.v2-rows` 2D Lite, Light Zalo `GroupChat` (all 9 subsystems incl. `A)/B)` & `Task Sheet`), complete 4-tab `Settings` (all 7 `More` sections + persisted `streamer`), `MacDrawer` Verdict/sparklines/stacked bar, `SessionDrawer` 6 KPIs/collapsed tools/real todos, local-TZ `Timeline`, `/panel` hover card, 5 font weights, Thai sync & sequential single-scene 100% visual certification. |

---

## 4. Acceptance Criteria (Anti-Rubber-Stamp Gate)

No row in `PARITY_LEDGER.md` may be marked `[x]` unless ALL three proofs exist:
1. **Production Call-Site Proof:** `rg` confirms real runtime callers (0 dead-code modules like `AgentRpcClient`, `BgSessionWatcher`, `track_owners`, `ShopInteriorMaterial`, `shoot_local_page`).
2. **Targeted TDD Proof:** Single-crate, single-thread unit/integration test fails before fix and passes after fix (`cargo test -j 1 -p <crate> --lib <filter> -- --test-threads=1`).
3. **Visual / Runtime Parity Proof:** Side-by-side PNG inspection (`native-*.png` vs `khanh020905/my-office` Oracle captures) confirming zero visual regressions, zero UI overlap at `1280×720`, and Private Working Set within budgets (`Tray ≤ 45 MB`, `Lite2D ≤ 110 MB`, `3D Pro/HQ ≤ 380 MB`).
