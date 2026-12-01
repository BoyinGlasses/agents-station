# Final Pre-Audit Closure Mini-Plan (14 Re-Review Findings -> 100% Audit-Ready)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Close all 14 remaining findings (8 Must-Fix blockers + 6 Should-Fix items) identified in the independent re-review of `0be5dae..e6e887a` so the workspace passes external audit and ships v0.1.0 with zero security holes, zero panics/deadlocks, and zero doc/contract drift.

**Architecture:** Strictly surgical, minimal patches inside existing modules across 9 sequential tasks. Every subtle concurrency, Win32, ECS, and security algorithm is pinned verbatim below alongside explicit **Anti-Regression Traps** so workhorse agents cannot re-introduce regressions.

**Tech Stack:** Rust 2024 (6 crates), Axum 0.8 + Tokio 1.44, Bevy 0.16 + `bevy_egui` 0.34, Win32 FFI (`windows-sys` 0.59), JSON i18n (`assets/i18n/{en,vi,th}.json`), Node contract script.

**Baseline HEAD:** `e6e887a` ([docs/certification/2026-11-28-my-office-100pct-multi-agent-cert.md](../../certification/2026-11-28-my-office-100pct-multi-agent-cert.md)).

## Global Constraints (HARD RULES — NEVER VIOLATE)

- **8 GB RAM / Windows Build Guardrails:** NEVER run `cargo test --workspace`, `cargo check --workspace`, or two concurrent `cargo` processes. Always target a single crate with `-j 1` and `-- --test-threads=1`.
- **Swap Gate:** Before building/testing `station-3d` or `station-app`, run `powershell -Command "Get-CimInstance Win32_OperatingSystem | Select-Object @{n='FreeRAM_MB';e={[int]($_.FreePhysicalMemory/1024)}}, @{n='FreeSwap_MB';e={[int]($_.FreeSpaceInPagingFiles/1024)}}"` and verify `FreeSwap_MB >= 2048`.
- **Special `station-3d` Test Command:** Compile via `cargo rustc -j 1 -p station-3d --lib --profile test -- -C codegen-units=64`, then run newest `D:/mystation/cargo-target/debug/deps/station_3d-*.exe <filter> --test-threads=1`, plus `cargo check -j 1 -p station-3d --lib`.
- **4 First-Class Agents Only:** `claude`, `codex`, `opencode`, `antigravity`. NEVER re-add `zcode` to `README.md`, `station-launcher` built-ins, or `scripts/run-oracle-contract-tests.mjs`.
- **Real-Path Tests Only:** Every regression test MUST exercise the real failing code path (e.g., valid 36-char UUIDs for Claude `StopFailure`, calling `process_ui_actions` outside Tokio for `InProcess StopSessionTask`, sending >64 replay notifications for ACP `session/load`). Never bypass the tested entry point.
- **Atomic Commits:** Commit immediately after each task passes its single-crate verification. Never squash, never push to remote.

## Review Focus

1. **Windows mixed-slash / NT-prefix UNC paths:** `"/\\attacker.example\\share"`, `"\\/attacker.example/share"`, `"/??/UNC/attacker.example/share"`, and `"\\Device\\Mup\\attacker\\share"` MUST be rejected BEFORE any `canonicalize()` or `is_dir()` call across `/api/models`, `/api/tasks`, and `InProcess StartTaskSheet` (Tasks 1 & 6).
2. **Tokio runtime boundary on Bevy render thread:** `InProcess StopSessionTask` MUST run `on_done` inside `rt.spawn(...)`, NEVER synchronously on Bevy's thread where `tokio::spawn` panics (Task 6).
3. **ACP/Codex resume channel backpressure:** `session/load` / `thread/resume` MUST drain `events_rx` concurrently while awaiting the RPC response so >64 replay updates never deadlock or pollute the new turn's output (Task 2).
4. **Secondary Claude seat credentials:** Switching to or saving a secondary Claude seat MUST populate `dir_for(target)/.credentials.json` so `CLAUDE_CONFIG_DIR = active_dir()` authenticates cleanly (Task 3).
5. **In-flight 3D portrait render targets & Countryside scale:** Invalidating headshots while a stage is rendering MUST defer `images.remove()` until despawn and block stale completions via generation ID; Countryside rigged kids MUST carry `ChibiScale(0.6)` (Task 5).

---

### Task 1: Harden UNC Detection & Fix `/api/models` Same-Site CSRF + Tunnel/LAN `POST` Probe (Re-review #2, #7)

**Files:**
- Modify: `crates/station-core/src/state/models.rs:182-186`
- Modify: `crates/station-core/src/http/api.rs:2482-2525`
- Modify: `crates/station-core/src/http/mod.rs:411-423`
- Test: `crates/station-core/src/state/models.rs`, `crates/station-core/src/http/api.rs`

**Interfaces:**
- Produces:
  - `pub fn is_unc_or_network_path(p: &str) -> bool` normalizing `/` -> `\` and inspecting `Path::components()`.
  - `GET /api/models` rejects any `Sec-Fetch-Site` value other than `"same-origin"` or `"none"`.
  - `TUNNEL_POST_ALLOWLIST` includes `"/api/models"`; `post_models` accepts `Query(q): Query<HashMap<String, String>>` and passes `&q` to `require_auth` in the `op == "probe"` branch.

**Anti-Regression Traps:**
- DO NOT allow non-`probe` `POST /api/models` payloads over tunnel — line 2523 MUST remain `require_local_post(peer, via_tunnel, &headers)?;`.
- DO NOT call `std::fs::canonicalize` or `Path::is_dir` anywhere before `is_unc_or_network_path` runs.

- [ ] **Step 1: Write the failing tests**

1. In `crates/station-core/src/state/models.rs` (`mod tests`), add `is_unc_rejects_mixed_slash_and_nt_prefixes` asserting `true` for `r"/\attacker.example\share"`, `r"\/attacker.example/share"`, `"/??/UNC/attacker.example/share"`, `r"\?\UNC\attacker\share"`, `r"\Device\Mup\attacker\share"` and `false` for `r"D:\mystation\agents-station"` and `"/tmp/work"`.
2. In `crates/station-core/src/http/api.rs` (`mod tests`), add:
   - `get_models_rejects_same_site_and_mixed_slash_unc`: sends `GET /api/models?agent=codex` with `Sec-Fetch-Site: same-site` -> `403`, and `GET /api/models?agent=codex&dir=%2F%5Cattacker.example%5Cshare` -> `400`.
   - `post_models_probe_works_over_tunnel_and_lan_qr_key`: sends `POST /api/models` with `{"op":"probe","agent":"claude"}` (a) with `ViaTunnel(true)` + valid tunnel Host/Origin/cookie -> `200`, and (b) non-loopback peer with `?k=<qr_token>` -> `200`; verifies non-probe `POST /api/models` with `{"main":"sonnet"}` over tunnel still returns `403`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -j 1 -p station-core --lib is_unc_rejects_mixed_slash -- --test-threads=1`
Run: `cargo test -j 1 -p station-core --lib get_models_rejects_same_site -- --test-threads=1`
Expected: FAIL.

- [ ] **Step 3: Implement exact fixes**

1. Replace `is_unc_or_network_path` in `crates/station-core/src/state/models.rs:182-185`:
```rust
pub fn is_unc_or_network_path(p: &str) -> bool {
    use std::path::{Component, Path, Prefix};
    let trimmed = p.trim();
    let norm: String = trimmed.chars().map(|c| if c == '/' { '\\' } else { c }).collect();
    let low = norm.to_ascii_lowercase();
    if norm.starts_with("\\\\")
        || low.starts_with("\\??\\")
        || low.starts_with("\\?\\")
        || low.starts_with("\\device\\")
    {
        return true;
    }
    matches!(
        Path::new(trimmed).components().next(),
        Some(Component::Prefix(pr))
            if matches!(
                pr.kind(),
                Prefix::UNC(_, _) | Prefix::VerbatimUNC(_, _) | Prefix::DeviceNS(_)
            )
    )
}
```
2. In `crates/station-core/src/http/api.rs:2484-2490`, tighten `Sec-Fetch-Site`:
```rust
        if headers
            .get("sec-fetch-site")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| {
                !v.eq_ignore_ascii_case("same-origin") && !v.eq_ignore_ascii_case("none")
            })
        {
            return Err(StatusCode::FORBIDDEN);
        }
```
3. In `crates/station-core/src/http/mod.rs:411-423`, add `"/api/models",` to `TUNNEL_POST_ALLOWLIST`.
4. In `crates/station-core/src/http/api.rs:2505-2522`, add `Query(q): Query<HashMap<String, String>>,` parameter to `post_models` and pass `&q` (not `&HashMap::new()`) to `require_auth`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -j 1 -p station-core --lib is_unc_rejects_mixed_slash -- --test-threads=1`
Run: `cargo test -j 1 -p station-core --lib get_models_rejects_same_site -- --test-threads=1`
Run: `cargo test -j 1 -p station-core --lib post_models_probe_works_over_tunnel -- --test-threads=1`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/station-core/src/state/models.rs crates/station-core/src/http/api.rs crates/station-core/src/http/mod.rs
git commit -m "fix(core): block mixed-slash UNC bypass and harden /api/models CSRF and tunnel probe"
```

---

### Task 2: Fix ACP/Codex Resume Channel Deadlock, Prefixed `rec.sid` & Task Spawn/Stop Races (Re-review #3, #5)

**Files:**
- Modify: `crates/station-core/src/state/tasks.rs:108-147, 843-895, 1013-1240, 1345-1385, 1398-1520, 1595-1710`
- Test: `crates/station-core/src/state/tasks.rs` (`mod tests`)

**Interfaces:**
- Produces:
  - Helper `async fn request_while_draining_events(rpc: &AgentRpcClient, method: &str, params: Value, timeout: Duration, events_rx: &mut tokio::sync::mpsc::Receiver<RpcSessionEvent>) -> anyhow::Result<Value>` used for Codex `thread/resume` and ACP `session/load`.
  - Non-Claude `rec.sid` stored with `{agent}:{sid}` prefix in `tasks.rs:1105-1114`.
  - `done_callbacks` registered in Lock 1 (removed on spawn error); Lock 2 verifies `guard.running.contains_key(&task_id)` before spawning watcher (if stopped during spawn, immediately kills/drops child/`rpc`, takes `take_recently_stopped` + `take_done_callback`, and invokes `cb` once); `Finished`/`TimedOut`/RPC completion branches fall back to `guard.take_recently_stopped(&id_bg)` if `guard.complete(...)` returns `None`.
  - `save_task_images` runs OUTSIDE `tasks.lock()`.
  - `build_command_for_cli` (`tasks.rs:113`) rejects `!req.model.is_empty() && !valid_model_id(&req.model)`.

**Anti-Regression Traps:**
- DO NOT hold `tasks.lock()` across `save_task_images`, `AgentRpcClient::spawn`, `cmd.spawn()`, or `cb(rec)`.
- DO NOT call `cb(rec)` twice: `take_done_callback(&id)` removes it atomically under lock so only the winning branch invokes `cb`.
- In `request_while_draining_events`, discard `MessageChunk`, `Step`, and `StepDone` during resume so replayed history does NOT pollute the new turn's output; if `events_rx` returns `None` or `Closed`, still let `req_fut` settle (it will return an error if peer died).

- [ ] **Step 1: Write the failing tests**

In `crates/station-core/src/state/tasks.rs` (`mod tests`), add:
1. `acp_session_load_drains_over_64_replay_events_without_deadlock_or_pollution`: mock ACP server handles `initialize`, on `session/load` writes **100** `session/update` (`agent_message_chunk: "OLD "`) notifications BEFORE sending the `session/load` JSON-RPC response, then on `session/prompt` sends `"NEW"` + response. Assert `run_interactive_rpc_turn` succeeds in `< 3s` AND returns `"NEW"` (does NOT contain `"OLD"`).
2. `interactive_rpc_prefixes_non_claude_rec_sid`: verify helper `normalize_task_sid("codex", "019c-abc") == "codex:019c-abc"`, `normalize_task_sid("codex", "codex:019c-abc") == "codex:019c-abc"`, `normalize_task_sid("claude", "uuid-1") == "uuid-1"`.
3. `stop_vs_finished_race_fires_on_done_exactly_once`: register task with `on_done` counting via `Arc<AtomicUsize>`, call `guard.stop(&id)` (simulating `stop()` while child exits into `Finished`), then run the `complete().or_else(|| take_recently_stopped())` + `take_done_callback` sequence and assert counter == `1`.
4. `build_command_for_cli_rejects_flag_model`: assert `build_command_for_cli` returns `None` for `model: "--dangerously-skip-permissions"`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -j 1 -p station-core --lib acp_session_load_drains_over_64 -- --test-threads=1`
Expected: FAIL (times out at 10s due to bounded 64-item channel deadlock).

- [ ] **Step 3: Implement exact fixes**

1. Add `request_while_draining_events` in `tasks.rs`:
```rust
async fn request_while_draining_events(
    rpc: &AgentRpcClient,
    method: &str,
    params: Value,
    timeout: Duration,
    events_rx: &mut tokio::sync::mpsc::Receiver<RpcSessionEvent>,
) -> anyhow::Result<Value> {
    let req_fut = rpc.request(method, params, Some(timeout));
    tokio::pin!(req_fut);
    loop {
        tokio::select! {
            biased;
            res = &mut req_fut => return res,
            ev = events_rx.recv() => {
                if ev.is_none() {
                    return req_fut.await;
                }
                // Discard historical replay notifications emitted during session/load or thread/resume.
            }
        }
    }
}
```
Use it for `thread/resume` (`tasks.rs:1605`) and `session/load` (`tasks.rs:1666`). Also drain any residual buffered events with `while events_rx.try_recv().is_ok() {}` immediately after `session/load` / `thread/resume` returns `Ok(_)`.
2. Add `fn normalize_task_sid(agent: &str, sid: &str) -> String`: if `agent == "claude"` or `sid.starts_with(&format!("{agent}:"))` return `sid.to_owned()`, else `format!("{agent}:{sid}")`. Call it at `tasks.rs:1112` using `let agent_sid = req.agent.clone();`.
3. In `dispatch_work_with_permissions` (both interactive RPC and subprocess branches) and `start_and_spawn`:
   - Reject invalid non-empty `req.resume_sid` (`!is_valid_resume_sid(s)`) in Lock 1 returning `json!({ "ok": false, "code": "badSid" })` instead of silently stripping it.
   - Insert `on_done` into `guard.done_callbacks` inside **Lock 1** immediately after `validate_and_register` succeeds; remove `done_callbacks.remove(&task_id)` if `resolve_agent_cli`, `build_work_command`, or `spawn` fails.
   - Run `save_task_images(...)` **after** releasing Lock 1 (before `build_work_command` / `spawn`).
   - In **Lock 2** (right after `spawn` succeeds), check `if !guard.running.contains_key(&task_id)`: drop Lock 2, kill/drop the newly spawned `child`/`rpc`, take `(take_recently_stopped(&task_id), take_done_callback(&task_id))`, and if both `Some` run `tokio::spawn(async move { cb(rec); })`, then return `res` without spawning the watcher loop.
   - In `Finished` (`1348`, `1510`), `TimedOut` (`1362`), and RPC `Ok`/`Err` completion blocks, compute `let rec = guard.complete(...).or_else(|| guard.take_recently_stopped(&id_bg));`.
4. In `build_command_for_cli` (`tasks.rs:113`), add `if !req.model.is_empty() && !valid_model_id(&req.model) { return None; }`.

- [ ] **Step 4: Run `station-core` tasks tests**

Run: `cargo test -j 1 -p station-core --lib state::tasks::tests -- --test-threads=1`
Expected: ALL PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/station-core/src/state/tasks.rs
git commit -m "fix(core): drain ACP resume events, prefix rpc rec.sid, and close task spawn/stop races"
```

---

### Task 3: Fix Secondary Claude Seat Credentials, `vault.rs:488` Archive Path & `hooks.rs` Agent Case (Re-review #4, #14a)

**Files:**
- Modify: `crates/station-core/src/store/claude_accounts.rs:236-248, 345-360, 392-415`
- Modify: `crates/station-core/src/store/vault.rs:485-492`
- Modify: `crates/station-core/src/http/hooks.rs:747-755, 1975-2040`
- Modify: `crates/station-core/src/http/api.rs:267` (`is_opencode` prefix check)
- Test: `crates/station-core/src/store/claude_accounts.rs`, `crates/station-core/src/store/vault.rs`, `crates/station-core/src/http/hooks.rs`

**Interfaces:**
- Produces:
  - `ClaudeAccounts::copy_seat_to_snapshot(&self, name: &str) -> bool`: chooses the newer mtime file between `self.main_dir.join(CREDENTIALS_FILE)` and (when `!name.is_empty()`) `self.dir_for(name).join(CREDENTIALS_FILE)`.
  - `ClaudeAccounts::save_seat` & `switch_to`: when `!target.is_empty()`, also atomically writes `.credentials.json` into `self.dir_for(&target).join(CREDENTIALS_FILE)` (creating parent dir if needed).
  - `VaultStore::scan_claude_projects` (`vault.rs:488`): uses `let Some(gz_path) = self.archive_path(sid) else { continue; };`.
  - `hooks.rs:normalize_hook_sid`: lowercases `agent` via `.to_ascii_lowercase()`.

**Anti-Regression Traps:**
- DO NOT stop writing `self.main_dir.join(CREDENTIALS_FILE)` in `switch_to` (desktop CLI without `CLAUDE_CONFIG_DIR` still reads `main_dir`). Write BOTH `main_dir` AND `dir_for(&target)` when `!target.is_empty()`.
- In `hooks.rs:1975-2040` test, use a real 36-char UUID (e.g. `"11111111-2222-3333-4444-555555555555"`) AND verify `post_event` actually spawns the resume task (using `command_override` on `TaskManager`) with `CLAUDE_CONFIG_DIR` pointing to the active secondary seat.

- [ ] **Step 1: Write the failing tests**

1. In `crates/station-core/src/store/claude_accounts.rs` (`mod tests`): `secondary_seat_switch_writes_active_dir_credentials_and_preserves_refresh`:
   - `prepare("work")`, write token A to `main_dir/.credentials.json`, `save_seat("work")` -> assert `dir_for("work").join(".credentials.json")` exists with token A.
   - Switch to `""` (main), then switch back to `"work"` -> assert `dir_for("work").join(".credentials.json")` exists.
   - Write refreshed token B (with newer mtime / +2s or distinct write) to `dir_for("work").join(".credentials.json")`, switch back to `""` -> assert `snapshot_cred_path("work")` now contains token B (NOT stale token A from `main_dir`).
2. In `crates/station-core/src/http/hooks.rs` (`mod tests`): update `stop_failure_auto_resume_forwards_active_claude_config_dir` to use UUID `"11111111-2222-3333-4444-555555555555"`, set `tasks.command_override` to a shell echo/env print (or verify `tasks.list()` / spawned `WorkRequest`), and assert `post_event` triggers auto-resume with active secondary `dir_for`.
3. In `crates/station-core/src/http/hooks.rs`: assert `normalize_hook_sid(&json!({"agent": "Claude", "session_id": "s1"}))` returns `("claude", "s1")` (not `"Claude:s1"`).

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -j 1 -p station-core --lib secondary_seat_switch_writes_active_dir -- --test-threads=1`
Expected: FAIL (`dir_for("work").join(".credentials.json")` does not exist).

- [ ] **Step 3: Implement exact fixes**

1. In `claude_accounts.rs:236-243`: pick the fresher of `self.main_dir.join(CREDENTIALS_FILE)` and `(!name.is_empty()).then(|| self.dir_for(name).join(CREDENTIALS_FILE))` (comparing `metadata().and_then(|m| m.modified())`, falling back to whichever file exists).
2. In `claude_accounts.rs:350` (`save_seat`): if `saved_cred && !target.is_empty()`, read snapshot bytes and call `let _ = std::fs::create_dir_all(self.dir_for(&target)); let _ = write_bytes_atomic(&self.dir_for(&target).join(CREDENTIALS_FILE), &bytes);`.
3. In `claude_accounts.rs:404-407` (`switch_to`): right after writing `main_dir/.credentials.json`, if `!target.is_empty()` also create `self.dir_for(&target)` and write `self.dir_for(&target).join(CREDENTIALS_FILE)` atomically (return `seatFailed` on error). Also do this if `self.data.active == target && !target.is_empty()` and `dir_for(&target)/.credentials.json` is missing while `snapshot_cred_path(&target)` exists.
4. In `vault.rs:488`: replace `let gz_path = self.archive_dir.join(format!("{sid}.jsonl.gz"));` with `let Some(gz_path) = self.archive_path(sid) else { continue; };`.
5. In `hooks.rs:747-754`: lowercase `agent` via `.to_ascii_lowercase()`.
6. In `api.rs:267`: change `let is_opencode = sess_agent == "opencode";` to `let is_opencode = sess_agent == "opencode" || sid.starts_with("opencode:");`.

- [ ] **Step 4: Run tests**

Run: `cargo test -j 1 -p station-core --lib store::claude_accounts::tests -- --test-threads=1`
Run: `cargo test -j 1 -p station-core --lib store::vault::tests -- --test-threads=1`
Run: `cargo test -j 1 -p station-core --lib http::hooks::tests -- --test-threads=1`
Expected: ALL PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/station-core/src/store/claude_accounts.rs crates/station-core/src/store/vault.rs crates/station-core/src/http/hooks.rs crates/station-core/src/http/api.rs
git commit -m "fix(core): sync secondary claude seat credentials into active_dir, use vault archive_path, and normalize agent checks"
```

---

### Task 4: Fix `GitTracker` Timeout Join, `TunnelManager` Revoke/TOCTOU, `sync_lan` Race & `post_sys_action`/`get_panel` Blocking (Re-review #9, #10, #13c)

**Files:**
- Modify: `crates/station-core/src/state/git.rs:70-78`
- Modify: `crates/station-core/src/store/tunnel.rs:140-170, 346-372, 493-568`
- Modify: `crates/station-core/src/http/mod.rs:95-115, 160-210, 241-325`
- Modify: `crates/station-core/src/http/api.rs:1010-1085`
- Test: `crates/station-core/src/store/tunnel.rs`, `crates/station-core/src/state/git.rs`, `crates/station-core/src/http/api.rs`

**Interfaces:**
- Produces:
  - `git.rs:72-76`: checks `let st = status?; if !st.success() { return None; }` BEFORE `reader.join()`.
  - `TunnelManager`: `start_inner(..., expected_gen: Option<u64>)` verifies `if let Some(eg) = expected_gen && guard.generation != eg { return guard.snapshot(); }` inside the lock at `L356`; tracks `registered_at: Option<Instant>` and resets `guard.revoke_restarts = 0` when a tunnel ran registered `>= 60s` before revoking.
  - `AppState` adds `lan_sync_lock: tokio::sync::Mutex<()>` held inside `sync_lan` so concurrent `sync_lan(true)` calls serialize cleanly without `EADDRINUSE` self-cancellation.
  - `post_sys_action` and `get_panel` wrap `state.sys.action_with_sids(...)` and `state.sys.snapshot()` in `tokio::task::spawn_blocking`.

**Anti-Regression Traps:**
- In `get_panel` (`api.rs:1046-1085`), drop ALL `std::sync::MutexGuard`s (`office`, `claude_accounts`, `otel`, `tasks`, `prefs`) BEFORE `.await`ing `tokio::task::spawn_blocking(move || sys.snapshot())`. Never hold a `std::sync::MutexGuard` across `.await`!

- [ ] **Step 1: Write the failing tests**

1. In `crates/station-core/src/store/tunnel.rs` (`mod tests`):
   - `restart_after_revoke_with_stale_generation_does_not_override_stop`: call `stop()` (bumps generation), then call `start_inner(..., Some(old_gen))` -> assert state stays `"off"` (does NOT restart).
   - `revoke_counter_resets_after_healthy_uptime`: simulate `registered_at = Some(Instant::now() - Duration::from_secs(65))` and `revoke_restarts = 3` -> assert helper `should_reset_revoke_counter(registered_at, now)` returns `true` so recovery is allowed.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -j 1 -p station-core --lib restart_after_revoke_with_stale_generation -- --test-threads=1`
Expected: FAIL.

- [ ] **Step 3: Implement exact fixes**

1. `git.rs:72-77`:
```rust
    let st = status?;
    if !st.success() {
        return None;
    }
    let bytes = reader.join().unwrap_or_default();
    Some(String::from_utf8_lossy(&bytes).into_owned())
```
2. `tunnel.rs`:
   - Add `expected_gen: Option<u64>` to `start_inner` (pass `None` from `start`/`start_with_command`, pass `Some(my_gen)` from `restart_after_revoke(state, my_gen)`). Inside the `L356` lock, add:
     ```rust
     if let Some(eg) = expected_gen && guard.generation != eg {
         return guard.snapshot();
     }
     ```
   - Track `let mut registered_at: Option<std::time::Instant> = None;` in the stderr reader loop; set `if registered_at.is_none() { registered_at = Some(std::time::Instant::now()); }` on `is_tunnel_registered_line(&line)`. When `revoked` at `L544`, if `registered_at.is_some_and(|t| t.elapsed() >= std::time::Duration::from_secs(60))`, reset `guard.revoke_restarts = 0;` BEFORE checking `guard.revoke_restarts < 3`.
3. `http/mod.rs`: add `lan_sync_lock: tokio::sync::Mutex<()>` on `AppState` and acquire `let _sync_guard = self.lan_sync_lock.lock().await;` at the top of `sync_lan`.
4. `api.rs:1015` (`post_sys_action`) & `api.rs:1074` (`get_panel`): clone `Arc::clone(&state.sys)` and run `action_with_sids` / `snapshot()` inside `tokio::task::spawn_blocking(...).await`.

- [ ] **Step 4: Run `station-core` full suite**

Run: `cargo test -j 1 -p station-core --lib -- --test-threads=1`
Expected: ALL PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/station-core/src/state/git.rs crates/station-core/src/store/tunnel.rs crates/station-core/src/http/mod.rs crates/station-core/src/http/api.rs
git commit -m "fix(core): fix git timeout join, tunnel revoke TOCTOU/reset, sync_lan lock, and sys blocking"
```

---

### Task 5: Fix Countryside `ChibiScale(0.6)`, `PortraitStudio` In-Flight Gen & Gradient Cache, and `downsample_half` Guard (Re-review #6, #12b, #14d)

**Files:**
- Modify: `crates/station-canvas2d/src/canvas.rs:63-75`
- Modify: `crates/station-3d/src/street/country_beach.rs:1060-1115`
- Modify: `crates/station-3d/src/portraits.rs:54-95, 160-250, 320-345`
- Modify: `crates/station-app/src/bridge/actions_office.rs:63-68` (handle returned `Vec<Handle<Image>>` for `EguiUserTextures` in Task 6 or keep return type compatible)
- Test: `crates/station-canvas2d/src/canvas.rs`, `crates/station-3d/src/street/country_beach.rs`, `crates/station-3d/src/portraits.rs`

**Interfaces:**
- Produces:
  - `RgbaSurface::downsample_half(&self) -> Self`: checks `if !self.has_valid_len()` FIRST and returns `1×1` transparent surface without allocating `(nw*nh*4)`.
  - `spawn_rigged_countryside_kids`: inserts `crate::people::ChibiScale(0.6)` alongside `BackdropEntity` and `Transform`.
  - `enqueue_countryside_chibi_kids`: verifies `world.get_resource::<BackdropAssets>().and_then(|ba| ba.active) == Some(BackdropKind::Countryside)` AND `world.get_resource::<BackdropKind>().copied() == Some(BackdropKind::Countryside)` before spawning.
  - `PortraitStudio`:
    - Adds `headshot_gen: u64`, `deferred_remove_images: Vec<Handle<Image>>`, `gradient_mats: HashMap<usize, Handle<StandardMaterial>>`.
    - `PortraitJobKind::Headshot(String, u64)` and `ActivePortraitStage { kind, roots, frames_left, target_handle: Handle<Image> }`.
    - `pub fn invalidate_headshots(&mut self, images: &mut Assets<Image>) -> Vec<Handle<Image>>`: increments `self.headshot_gen += 1`; skips immediate `images.remove(&h)` for `h == active.target_handle` (pushing it to `deferred_remove_images` instead); returns all removed/invalidated handles so callers can remove them from `EguiUserTextures`.
    - `step_portrait_studio_system`: when `done` finishes, despawns `done.roots`, drains `deferred_remove_images` calling `images.remove(&h)`, and only inserts `k` into `ready_headshots` when `done_gen == studio.headshot_gen && studio.headshots.contains_key(&k)`.
    - Reuses cached `gradient_mats` per `bg_idx` (0..7), cleared in `purge()`.

**Anti-Regression Traps:**
- Because `invalidate_headshots` now returns `Vec<Handle<Image>>` (ignored safely by existing callers that discard return value, or consumed by Task 6), verify `station-app` still compiles cleanly (zero unused-must-use warning).
- In `portraits.rs`, check `PortraitStudio::purge` also clears `self.gradient_mats.clear()` and drains `self.deferred_remove_images` into `images.remove`.

- [ ] **Step 1: Write the failing tests**

1. In `crates/station-canvas2d/src/canvas.rs` (`mod tests`): `downsample_half_does_not_allocate_on_invalid_huge_dims`: construct `RgbaSurface { width: 200_000, height: 200_000, rgba: Vec::new() }`, call `downsample_half()`, assert `width == 1 && height == 1 && rgba.len() == 4`.
2. In `crates/station-3d/src/street/country_beach.rs` (`mod tests`): `countryside_rigged_kids_have_chibi_scale_0_6`: assert every spawned countryside rigged kid entity has `ChibiScale` with `(s.0 - 0.6).abs() < 1e-4`.
3. In `crates/station-3d/src/portraits.rs` (`mod tests`): `invalidate_headshots_defers_active_target_and_blocks_stale_ready`:
   - Queue headshot `"k1"`, step until it becomes `studio.active` (keeping handle `h1`).
   - Call `studio.invalidate_headshots(&mut images)` -> assert `images.get(&h1).is_some()` (still alive for in-flight camera!).
   - Step until `active` finishes -> assert `images.get(&h1).is_none()` (now freed!) AND `!studio.is_headshot_ready("k1")` (stale completion blocked!).

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -j 1 -p station-canvas2d --lib downsample_half_does_not_allocate -- --test-threads=1`
Expected: FAIL (OOM or returns `100000x100000`).

- [ ] **Step 3: Implement exact fixes**

Apply changes in `canvas.rs:63-75`, `country_beach.rs:1064-1115`, and `portraits.rs:54-345`.

- [ ] **Step 4: Run `station-canvas2d` & `station-3d` tests (check `FreeSwap_MB >= 2048` first!)**

Run: `cargo test -j 1 -p station-canvas2d --lib -- --test-threads=1`
Run: `cargo check -j 1 -p station-3d --lib`
Run: `cargo rustc -j 1 -p station-3d --lib --profile test -- -C codegen-units=64` then newest `D:/mystation/cargo-target/debug/deps/station_3d-*.exe --test-threads=1`
Expected: ALL PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/station-canvas2d/src/canvas.rs
git commit -m "fix(canvas2d): check has_valid_len before allocating in downsample_half"

git add crates/station-3d/src/street/country_beach.rs crates/station-3d/src/portraits.rs
git commit -m "fix(3d): add ChibiScale(0.6) to countryside kids and guard active portrait target invalidation"
```

---

### Task 6: Fix CRITICAL `InProcess StopSessionTask` Tokio Panic + `station-app` Parity/Cancel/Tray/MP4/Texture Fixes (Re-review #1, #11, #12a, #13a/b, #14b/d)

**Files:**
- Modify: `crates/station-app/src/bridge/actions_chat_tasks.rs:375-428, 845-855, 1128-1195`
- Modify: `crates/station-app/src/bridge/actions_office.rs:61-77, 480-525, 880-893`
- Modify: `crates/station-app/src/bridge/actions_sys_accounts.rs:686-735`
- Modify: `crates/station-app/src/tray.rs:516-540`
- Modify: `crates/station-app/src/mp4_mux.rs:16-35, 487-496`
- Test: `crates/station-app/src/bridge/tests_b.rs`, `crates/station-app/src/mp4_mux.rs`

**Interfaces:**
- Consumes: `PortraitStudio::invalidate_headshots(&mut self, imgs) -> Vec<Handle<Image>>` (from Task 5), `is_unc_or_network_path` (from Task 1).
- Produces:
  - `InProcess StopSessionTask` (`actions_chat_tasks.rs:847-849`): spawns `cb(rec)` on `runtime_handle` (`rt.spawn(async move { cb(rec); })`), NEVER calling `cb(rec)` synchronously on the Bevy thread!
  - `InProcess FetchSessionLog` (`actions_chat_tasks.rs:377, 414-425`): `let is_opencode = sess_agent == "opencode" || sid.starts_with("opencode:");` and calls `read_codex_history_verified(path, &codex_root, sid.strip_prefix("codex:"), 120)` unconditionally (no unverified fallback).
  - `InProcess StartTaskSheet` (`actions_chat_tasks.rs:1130`): rejects `is_unc_or_network_path(&target_dir)` immediately with an error toast before `spawn_work_with_card` or `steer_queue`.
  - `CancelTimelapseClip` (`actions_office.rs:881`): also sets `ui.replay_recording = false;`; `ToggleReplayRecord` returns early if `pending_tl.0.is_some()` and sets `ui.replay_recording = true` ONLY when `spawn_timelapse_encoder_worker` returns `Some`.
  - `SetChibiLook` (`actions_office.rs:63-68`): calls `user_textures.remove_image(&h)` for every handle returned by `ps.invalidate_headshots(imgs)` (pass `Option<ResMut<bevy_egui::EguiUserTextures>>` if available in `world_params` or clean up in `sync_portraits_to_ui_system` when `ps.headshots` no longer contains a tracked handle).
  - `tray.rs:522-528`: on `NOTIFY_REASON_CLOSED_TO_TRAY`, clears `ctrl.worker_pid = 0; ctrl.worker_child = None;` (or calls `ctrl.reap_exited_worker()`).
  - `InProcess ToggleLan` (`actions_sys_accounts.rs:688-728`): passes both `on_msg` and `off_msg` into the spawned async block and sends the toast matching actual `state.lan_is_on()` after `state.sync_lan(on).await`.
  - `mp4_mux.rs:22, 492`: uses `w.checked_mul(h).and_then(|n| n.checked_mul(4))` + `y_len.checked_add(uv_len)` and guards `if !payload.is_empty()` with `!data_ptr.is_null()` before `copy_nonoverlapping`.

**Anti-Regression Traps:**
- For `InProcess StopSessionTask`, test with a callback that explicitly executes `tokio::spawn(async {})` while `process_ui_actions` runs OUTSIDE any Tokio runtime — proving zero runtime panic!
- In `actions_chat_tasks.rs:847-849`, if `runtime_handle` is `None` (pure unit test without runtime), keep fallback `cb(rec)` ONLY in the `else` branch so existing non-runtime tests stay green while real runtime sessions always use `rt.spawn`.

- [ ] **Step 1: Write the failing tests**

1. In `crates/station-app/src/bridge/tests_b.rs`:
   - `in_process_stop_session_task_runs_on_done_in_tokio_runtime`: create a `tokio::runtime::Runtime`, register a task whose `on_done` calls `tokio::spawn(async {})` and sets an `Arc<AtomicBool>`, run `process_ui_actions` with `UiAction::StopSessionTask` on the **non-Tokio** test thread -> assert no panic and flag becomes `true` within 500ms.
   - `cancel_timelapse_clip_resets_replay_recording`: set `ui.replay_recording = true; ui.timelapse_recording = true;`, dispatch `UiAction::CancelTimelapseClip` -> assert `!ui.replay_recording && !ui.timelapse_recording`.
   - `in_process_start_task_sheet_rejects_unc_path`: dispatch `StartTaskSheet` with `dir: "/\\attacker\\share"` -> assert `steer_queue` stays empty and `tasks.list()` stays empty.
2. In `crates/station-app/src/mp4_mux.rs` (`mod tests`):
   - `rgba_to_nv12_rejects_overflow_dimensions`: call `rgba_to_nv12_bt709(&[], 0x8000_0000, 0x8000_0000)` -> assert `Err(...)` (no panic/wrap).

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -j 1 -p station-app --bin agents-station in_process_stop_session_task_runs_on_done_in_tokio_runtime -- --test-threads=1`
Expected: PANIC (`there is no reactor running`).

- [ ] **Step 3: Implement all `station-app` fixes**

Apply exact edits in `actions_chat_tasks.rs`, `actions_office.rs`, `actions_sys_accounts.rs`, `tray.rs`, and `mp4_mux.rs`.

- [ ] **Step 4: Run `station-app` unit tests (check `FreeSwap_MB >= 2048` first!)**

Run: `cargo test -j 1 -p station-app --bin agents-station -- --test-threads=1`
Expected: ALL PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/station-app/src/bridge/actions_chat_tasks.rs crates/station-app/src/bridge/actions_office.rs crates/station-app/src/bridge/actions_sys_accounts.rs crates/station-app/src/tray.rs crates/station-app/src/mp4_mux.rs crates/station-app/src/bridge/tests_b.rs
git commit -m "fix(app): run StopSessionTask on_done in tokio runtime and close InProcess/replay/tray/mp4 gaps"
```

---

### Task 7: Fix SessionDrawer Stop Label, GroupChat Disabled Photo Tooltip & `fp.tv.sat` Key Hints (Re-review #12c, #14c)

**Files:**
- Modify: `crates/station-ui/src/drawers/session.rs:358-381`
- Modify: `crates/station-ui/src/drawers/group_chat.rs:1395-1400`
- Modify: `assets/i18n/en.json:688` (and add `chat.task.photoPhoneOnly`)
- Modify: `assets/i18n/vi.json:634` (and add `chat.task.photoPhoneOnly`)
- Modify: `assets/i18n/th.json:688` (and add `chat.task.photoPhoneOnly`)
- Test: `crates/station-ui/src/i18n.rs` (`mod tests`)

**Interfaces:**
- Produces:
  - `assets/i18n/{en,vi,th}.json`:
    - `chat.task.photoPhoneOnly`: EN `"Attach photos from /phone"`, VI `"Đính kèm ảnh từ /phone"`, TH `"แนบรูปภาพได้จาก /phone"`.
    - `fp.tv.sat`: update `←/→` -> `[/]` (keep Space/Esc/gamepad copy consistent with `camera.rs:1725-1735`, e.g. EN `"On the sofa 🎮 [/] switch game, WASD/Arrows + J/K to play, Esc to get up."`, VI `"Đã ngồi xuống sofa 🎮 [/] đổi game, WASD/Mũi tên + J/K để chơi, Esc để đứng dậy."`, TH `"นั่งบนโซฟาแล้ว 🎮 [/] เปลี่ยนเกม WASD/ลูกศร + J/K เล่น Esc ลุก"`).
  - `session.rs:361-365`: use `i18n.tr("chat.loop.stop")` when unarmed and `format!("{}?", i18n.tr("chat.loop.stop"))` (or existing confirm key) when armed so it accurately describes `StopSessionTask`.
  - `group_chat.rs:1398`: `.on_disabled_hover_text(i18n.tr("chat.task.photoPhoneOnly"))`.

- [ ] **Step 1: Write the failing test**

In `crates/station-ui/src/i18n.rs` (`mod tests`), add `i18n_has_photo_phone_only_and_updated_tv_keys` asserting across `en`, `vi`, `th`:
- `tr("chat.task.photoPhoneOnly") != "chat.task.photoPhoneOnly"`
- `tr("fp.tv.sat").contains("[/]") && !tr("fp.tv.sat").contains("←/→")`

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -j 1 -p station-ui --lib i18n_has_photo_phone_only -- --test-threads=1`
Expected: FAIL.

- [ ] **Step 3: Implement UI & i18n updates**

Update `assets/i18n/{en,vi,th}.json`, `crates/station-ui/src/drawers/session.rs:361-365`, and `crates/station-ui/src/drawers/group_chat.rs:1398`.

- [ ] **Step 4: Run `station-ui` tests**

Run: `cargo test -j 1 -p station-ui --lib -- --test-threads=1`
Expected: ALL PASS.

- [ ] **Step 5: Commit**

```bash
git add assets/i18n/en.json assets/i18n/vi.json assets/i18n/th.json crates/station-ui/src/drawers/session.rs crates/station-ui/src/drawers/group_chat.rs crates/station-ui/src/i18n.rs
git commit -m "fix(ui): align StopSessionTask label, photo tooltip, and fp.tv.sat key hints"
```

---

### Task 8: Remove `zcode` Regression from `README.md`, `station-launcher` Built-Ins & Oracle Contract Script (Re-review #8)

**Files:**
- Modify: `README.md:10`
- Modify: `crates/station-launcher/src/detect_win32.rs:240-245, 282-290, 337, 381`
- Modify: `scripts/run-oracle-contract-tests.mjs:278-281, 362, 415-416`

**Interfaces:**
- Produces: 100% consistent **4 first-class agents** (`claude`, `codex`, `opencode`, `antigravity`) across `README.md`, `station-launcher::detect_builtin_harnesses()` (`len == 4`), and `scripts/run-oracle-contract-tests.mjs`.

**Anti-Regression Traps:**
- Before editing `detect_win32.rs`, grep `crates/` for `harnesses.len() == 5` or `builtin.*5` or `"zcode"` in `station-launcher` / `station-app` tests and update any test asserting `5` built-ins to `4`. Do NOT touch low-level `agent_events.rs` / `hooks_cli.rs` legacy compat tests unless they fail.

- [ ] **Step 1: Grep for 5-harness / `zcode` assertions across `station-launcher` and `station-app`**

Check `crates/station-launcher/src/` and `crates/station-app/src/` for `zcode` or `== 5`.

- [ ] **Step 2: Apply exact edits**

1. `README.md:10`: change `hooks (`claude`, `codex`, `opencode`, `zcode`, `antigravity`)` -> `hooks (`claude`, `codex`, `opencode`, `antigravity`)`.
2. `crates/station-launcher/src/detect_win32.rs`: remove `zcode_target` (`L240-245`) and the `zcode` `HarnessEntry` (`L282-290`) from `detect_builtin_harnesses()` so it returns the 4 built-in desktop harnesses (`claude`, `codex`, `opencode`, `antigravity`); update the two unit tests at `L337` and `L381` to assert `vec!["claude", "codex", "opencode", "antigravity"]`.
3. `scripts/run-oracle-contract-tests.mjs`:
   - L278-279: `// 2. Identical /event ingestion for all 4 agents` + `for (const agent of ['claude', 'codex', 'opencode', 'antigravity'])`
   - L362: `assert.equal(snapR.sessions.length, 4, 'Rust /api/live must show all 4 agent sessions');`
   - L415-416: `assert.equal(harnessesR.json.harnesses.length, 4, 'Rust /api/harnesses must list 4 built-in harnesses');`

- [ ] **Step 3: Run `station-launcher` and `station-app` tests**

Run: `cargo test -j 1 -p station-launcher --lib -- --test-threads=1`
Run: `cargo test -j 1 -p station-app --bin agents-station -- --test-threads=1`
Expected: ALL PASS.

- [ ] **Step 4: Commit**

```bash
git add README.md crates/station-launcher/src/detect_win32.rs scripts/run-oracle-contract-tests.mjs
git commit -m "chore: align README, launcher builtins, and oracle contract script to 4 first-class agents"
```

---

### Task 9: Final Sequential 6-Crate + `capture_smoke` Gate & Certification Section 7

**Files:**
- Modify: `docs/certification/2026-11-28-my-office-100pct-multi-agent-cert.md`

- [ ] **Step 1: Verify swap headroom (`FreeSwap_MB >= 2048`)**

Run: `powershell -Command "Get-CimInstance Win32_OperatingSystem | Select-Object @{n='FreeRAM_MB';e={[int]($_.FreePhysicalMemory/1024)}}, @{n='FreeSwap_MB';e={[int]($_.FreeSpaceInPagingFiles/1024)}}"`

- [ ] **Step 2: Run all 6 crate test suites + `capture_smoke` sequentially (`-j 1`, `--test-threads=1`)**

1. `cargo test -j 1 -p station-core --lib -- --test-threads=1`
2. `cargo test -j 1 -p station-launcher --lib -- --test-threads=1`
3. `cargo test -j 1 -p station-canvas2d --lib -- --test-threads=1`
4. `cargo check -j 1 -p station-3d --lib`
5. `cargo rustc -j 1 -p station-3d --lib --profile test -- -C codegen-units=64` + newest `D:/mystation/cargo-target/debug/deps/station_3d-*.exe --test-threads=1`
6. `cargo test -j 1 -p station-ui --lib -- --test-threads=1`
7. `cargo test -j 1 -p station-app --bin agents-station -- --test-threads=1`
8. `cargo test -j 1 -p station-app --test capture_smoke -- --test-threads=1`
Expected: `0 failed`, `0 ignored` across ALL 8 runs.

- [ ] **Step 3: Append Section 7 to certification doc & commit**

Append `## 7. Final Pre-Audit Closure Gate (2026-12-01)` with exact passing counts per crate + `capture_smoke` + commit range `e6e887a..HEAD`, then commit:
```bash
git add docs/certification/2026-11-28-my-office-100pct-multi-agent-cert.md
git commit -m "docs(cert): record final pre-audit closure gate across all 6 crates"
git status --short -b
```
Expected: Clean working tree.
