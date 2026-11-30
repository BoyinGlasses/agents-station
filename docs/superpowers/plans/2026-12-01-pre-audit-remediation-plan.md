# Pre-Audit Comprehensive Remediation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Remediate all 20 verified pre-audit findings across all 6 crates (`station-core`, `station-launcher`, `station-canvas2d`, `station-3d`, `station-ui`, `station-app`), organized into 3 executable release waves so a fast-release cut (Wave 1) or a full audit-clean cut (Waves 1–3) can be executed strictly task-by-task by workhorse coding agents.

**Architecture:** Fixes remain surgical inside existing module boundaries with zero new architectural layers. Cross-crate contract fixes (`station-core` ↔ `station-ui` ↔ `station-app` ↔ `station-3d`) lock exact wire keys, enum variants, and helper signatures in each task's `Interfaces` block so tasks execute cleanly in order without guesswork.

**Tech Stack:** Rust 2024 workspace (6 crates), Axum 0.8 + Tokio 1.44, Bevy 0.16 (`wgpu`) + `bevy_egui` 0.34, `tiny-skia` + `cosmic-text`, Win32 FFI (`windows-sys` 0.59), JSON i18n (`assets/i18n/{en,vi,th}.json`).

**Spec:** [docs/superpowers/specs/2026-11-28-my-office-100pct-multi-agent-spec.md](../specs/2026-11-28-my-office-100pct-multi-agent-spec.md) and baseline HEAD `0bb0a57` ([docs/certification/2026-11-28-my-office-100pct-multi-agent-cert.md](../../certification/2026-11-28-my-office-100pct-multi-agent-cert.md)).

## Global Constraints

- **8 GB RAM / Windows Build Guardrails (HARD BAN):** NEVER run `cargo test --workspace`, `cargo check --workspace`, or two concurrent `cargo` processes (even across worktrees/subagents). Every build/test command MUST target a single crate with `-j 1` and `-- --test-threads=1`.
- **Swap Gate Before Heavy Links:** Before building/testing `station-3d` or `station-app`, verify `FreeSwap_MB >= 2048` via PowerShell: `Get-CimInstance Win32_OperatingSystem | Select-Object FreePhysicalMemory, FreeSpaceInPagingFiles`.
- **Special `station-3d` Test Command:** Always compile `station-3d` tests via `cargo rustc -j 1 -p station-3d --lib --profile test -- -C codegen-units=64`, then execute the newest `D:/mystation/cargo-target/debug/deps/station_3d-*.exe <filter> --test-threads=1` (and run `cargo check -j 1 -p station-3d --lib` for non-test Win32 code).
- **4 First-Class Agents Only:** Active agents are `claude`, `codex`, `opencode`, `antigravity`. Do not reintroduce `zcode` into UI defaults, discovery, or active contract checks.
- **No Uncommitted Work / Atomic Commits:** Each task ends with a passing single-crate test run and one clean Conventional Commit (`type(scope): imperative summary`, <=72 chars). Never squash distinct task commits.
- **Wave Cut Rules:**
  - **Wave 1 (Tasks 1–10):** Minimum safe release blockers (security, data loss, crashes, default-mode freeze, ACP hang, replay/Win32 FFI). Can ship v0.1.0 immediately after Task 10 + Task 20 gate.
  - **Wave 2 (Tasks 11–15):** High-visibility UI, multi-agent hooks/accounts/vault, 3D transform/pathing/VRAM leaks, settings persistence, Tokio non-blocking & tunnel/phone fixes.
  - **Wave 3 (Tasks 16–20):** Launcher/core parity, low-severity security hardening, 3D/FPS/canvas2d polish, unused Cargo dependency & doc cleanup, and final 6-crate certification gate.
- **Parallel Execution Rule for Workhorses:** Agents editing **different crates** may edit files concurrently in isolated worktrees ONLY IF they NEVER run `cargo` concurrently (serialize all `cargo` runs through one build lock / sequential queue). Within the same crate, run tasks sequentially in numerical order.

## Review Focus

1. **Hostile tunnel payload on `/api/tasks` and `/api/models`:** A remote caller passing `text: "--dangerously-skip-permissions"`, `sid: "--settings=evil"`, or `dir: "\\\\attacker\\share"` MUST be rejected or neutralized without flag injection or outbound SMB connections (pinned in Tasks 1 & 2).
2. **Vietnamese/Unicode user text & filenames across core/canvas2d/3d:** Prompts containing `"mn"` or `"ntn"`, 6-byte non-ASCII hex strings like `"Việt"`, and non-ASCII 16-byte `.jsonl` filenames MUST never panic (pinned in Task 5).
3. **Default desktop runtime (`run_tray_parent -> --gui-worker` over `AttachedHttp`):** After >12 live events, Activity feed, 3D live effects, Timeline range filters, and Replay recording MUST keep updating live instead of freezing (pinned in Tasks 8, 9, 10).
4. **Multi-agent non-Claude sessions (`codex:`, `opencode:`, `antigravity:`):** Interactive ACP turns, `/hook/permission`, `/api/log`, `/api/vault?sid=`, and `StopFailure` auto-resume MUST work identically to Claude without 600s hangs or empty logs/400 errors (pinned in Tasks 6, 8, 12, 16).
5. **Repeated layout/backdrop/chibi-look rebuilds on 8 GB RAM:** Switching layouts, backdrops, and `ChibiLook` MUST preserve user prefs (`quarterlyDrill`, `chibiLook`, `timeMode`), avoid despawned-entity panics, and purge `ShopInteriorMaterial`, headshot textures, and prop-boost materials (pinned in Tasks 10, 13, 14).

---

## Wave 1 — Release Blockers (Tasks 1–10)

### Task 1: Fix CLI Argument Injection in `POST /api/tasks` & `build_work_command` (Audit #1)

**Files:**
- Modify: `crates/station-core/src/state/tasks.rs:434-517`
- Modify: `crates/station-core/src/http/api.rs:2001-2075`
- Test: `crates/station-core/src/state/tasks.rs` (`mod tests`), `crates/station-core/src/http/api.rs` (`mod tests`)

**Interfaces:**
- Consumes: `crate::store::transcripts::is_valid_id(id: &str) -> bool` (`[A-Za-z0-9_-]{1,120}` and never starts with `-`).
- Produces: Safe `build_work_command` (emits `"--"` before `prompt` in non-bg Claude branch; rejects invalid `resume_sid` starting with `-` or failing `is_valid_id`), and `post_tasks` returning `StatusCode::BAD_REQUEST` on invalid `sid`.

- [ ] **Step 1: Write the failing tests**

In `crates/station-core/src/state/tasks.rs` (`mod tests`), add:
```rust
#[test]
fn build_work_command_separates_claude_non_bg_prompt_and_rejects_flag_sid() {
    let cli = ResolvedCli {
        file: PathBuf::from("claude"),
        args: vec![],
        protocol: None,
    };
    let req = WorkRequest {
        dir: ".".into(),
        text: "--dangerously-skip-permissions pwn".into(),
        agent: "claude".into(),
        use_bg: false,
        ..Default::default()
    };
    let spec = build_work_command(&cli, &req, &[]).expect("valid spec");
    let dash_pos = spec.args.iter().position(|a| a == "--").expect("must include --");
    assert_eq!(spec.args.get(dash_pos + 1).map(String::as_str), Some("--dangerously-skip-permissions pwn"));

    let bad_sid_req = WorkRequest {
        dir: ".".into(),
        text: "hello".into(),
        agent: "claude".into(),
        resume_sid: Some("--dangerously-skip-permissions".into()),
        ..Default::default()
    };
    assert!(build_work_command(&cli, &bad_sid_req, &[]).is_none());
}
```
In `crates/station-core/src/http/api.rs` (`mod tests`), add `post_tasks_rejects_flag_like_sid` posting `{"dir": ".", "text": "hi", "sid": "--settings=evil"}` and asserting `StatusCode::BAD_REQUEST`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -j 1 -p station-core --lib build_work_command_separates_claude_non_bg_prompt_and_rejects_flag_sid -- --test-threads=1`
Expected: FAIL (`must include --` / `Some(...)` instead of `None`).

- [ ] **Step 3: Implement validation and `--` separator**

1. Add helper `fn is_valid_resume_sid(sid: &str) -> bool` in `crates/station-core/src/state/tasks.rs` that accepts `!sid.is_empty() && !sid.starts_with('-') && sid.len() <= 120 && sid.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':'))` (strip optional `agent:` prefix before verifying remainder is non-empty and doesn't start with `-`).
2. In `build_work_command` (`tasks.rs:434-495`):
   - Before matching `agent`, if `let Some(sid) = req.resume_sid.as_deref().filter(|s| !s.is_empty())` fails `is_valid_resume_sid(sid)`, return `None`.
   - Also reject `!req.model.is_empty() && req.model.starts_with('-')` (return `None`).
   - In the `claude` `use_bg == false` branch (`tasks.rs:453-476`), push all flags first (`--output-format`, `stream-json`, `--verbose`, `--model`, `--resume`, `--fork-session`, `--settings`), then finish with `args.push("-p".into()); args.push("--".into()); args.push(prompt);`.
3. In `post_tasks` (`api.rs:2003`), validate `if let Some(s) = sid && !s.is_empty() && !crate::state::tasks::is_valid_resume_sid(s) { return Err(StatusCode::BAD_REQUEST); }` (make `is_valid_resume_sid` `pub(crate)`).

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -j 1 -p station-core --lib build_work_command_separates_claude_non_bg_prompt_and_rejects_flag_sid -- --test-threads=1`
Run: `cargo test -j 1 -p station-core --lib post_tasks_rejects_flag_like_sid -- --test-threads=1`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/station-core/src/state/tasks.rs crates/station-core/src/http/api.rs
git commit -m "fix(core): prevent cli flag injection in /api/tasks and build_work_command"
```

---

### Task 2: Harden `GET /api/models` & Move Live CLI Model Probing Safely (Audit #2)

**Files:**
- Modify: `crates/station-core/src/http/api.rs:2342-2410`
- Modify: `crates/station-core/src/state/models.rs:181-246`
- Modify: `crates/station-core/src/http/mod.rs:392-403` (if remote phone needs live models via POST; check callers first)
- Test: `crates/station-core/src/http/api.rs` (`mod tests`), `crates/station-core/src/state/models.rs` (`mod tests`)

**Interfaces:**
- Consumes: `is_dir_allowed_for_remote(&AppState, &str) -> bool`, `enforce_same_origin_post_with_transport`.
- Produces: `pub(crate) fn is_unc_or_network_path(p: &str) -> bool`; `fetch_live_agent_models` rejects UNC paths (`\\` / `//`) and caches results by `(agent, canonical_dir)` for 30s with a concurrency semaphore of `2`; `GET /api/models` enforces `is_dir_allowed_for_remote` + UNC check + rejects unguarded remote `dir` (and `POST /api/models` supports `{ "op": "probe", "agent": ..., "dir": ... }` with same-origin CSRF check; keep `GET /api/models?agent=...` safe by denying `dir` on GET if `!local && !is_dir_allowed_for_remote`, always rejecting UNC, and rejecting cross-site `Origin`/`Sec-Fetch-Site: cross-site` headers on GET when probing).

- [ ] **Step 1: Write the failing tests**

In `crates/station-core/src/http/api.rs` (`mod tests`), add:
- `get_models_rejects_unc_dir_and_cross_site_probe`: sends `GET /api/models?agent=codex&dir=\\attacker.example\share` (expect `400 BAD_REQUEST`) and `GET /api/models?agent=codex` with `Sec-Fetch-Site: cross-site` (expect `403 FORBIDDEN`).
- `get_models_enforces_remote_dir_allowlist`: remote authenticated call with `dir=/unlisted/path` returns `403 FORBIDDEN`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -j 1 -p station-core --lib get_models_rejects_unc -- --test-threads=1`
Expected: FAIL (currently returns 200 and passes UNC straight to `fetch_live_agent_models`).

- [ ] **Step 3: Implement UNC rejection, allowlist, cross-site guard, and 30s cache + concurrency cap**

1. In `crates/station-core/src/state/models.rs`:
   - Add `pub fn is_unc_or_network_path(p: &str) -> bool` returning true when `p.starts_with("\\\\") || p.starts_with("//") || p.starts_with("\\??\\")`.
   - Guard `cwd` in `fetch_live_agent_models` so UNC paths are dropped before `p.is_dir()` or `Command::current_dir`.
   - Add a `OnceLock<tokio::sync::Semaphore>` (`permits = 2`) + `OnceLock<Mutex<HashMap<(String, String), (Instant, Vec<Value>)>>>` with 30s TTL in `fetch_live_agent_models`.
2. In `crates/station-core/src/http/api.rs:2342-2368` (`get_models`):
   - Reject cross-site browser probes: if `headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) == Some("cross-site")` or `headers.get("origin")` is present and does not match the request `Host`, return `Err(StatusCode::FORBIDDEN)`.
   - If `let Some(dir) = q.get("dir").filter(|s| !s.is_empty())`: reject UNC with `StatusCode::BAD_REQUEST`, and if `!local && !is_dir_allowed_for_remote(&state, dir)` return `Err(StatusCode::FORBIDDEN)`.
   - Remove `"zcode"` from `matches!(agent, ...)` at `api.rs:2353`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -j 1 -p station-core --lib get_models_ -- --test-threads=1`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/station-core/src/state/models.rs crates/station-core/src/http/api.rs
git commit -m "fix(core): block unc paths, cross-site probes, and unthrottled spawns in /api/models"
```

---

### Task 3: Block `Key::A` ("Always Allow") on Dangerous Permissions (Audit #3)

**Files:**
- Modify: `crates/station-ui/src/shell/stage_overlays.rs:279-309`
- Modify: `crates/station-ui/src/lite_view.rs:170-195`
- Test: `crates/station-ui/src/shell/stage_overlays.rs` or `crates/station-ui/src/lite_view.rs` (`mod tests`)

**Interfaces:**
- Consumes: `PendingPermView.danger: Option<String>`, `UiAction::DecidePermission { id, decision }`.
- Produces: Keyboard shortcut `Key::A` is a no-op whenever `is_danger == true` in both 3D overlays and 2D Lite.

- [ ] **Step 1: Write the failing test**

Add unit tests in `crates/station-ui/src/lite_view.rs` (`mod tests`) and `crates/station-ui/src/shell/stage_overlays.rs` (`mod tests`):
- `danger_perm_blocks_key_a_always_shortcut`: seed a `PendingPermView` with `danger: Some("rm_rf".into())`, press `Key::A` twice via `egui::RawInput`, assert `state.drain_actions()` is empty and `pending_perms` still contains the perm.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -j 1 -p station-ui --lib danger_perm_blocks_key_a -- --test-threads=1`
Expected: FAIL (second `Key::A` emits `DecidePermission { decision: "always" }`).

- [ ] **Step 3: Guard `"always"` shortcut with `if is_danger { return; }`**

- In `crates/station-ui/src/shell/stage_overlays.rs:305-309`: in the `"always"` match arm, `if is_danger { return; }` before calling `try_arm_or_confirm_perm`.
- In `crates/station-ui/src/lite_view.rs:181-187`: immediately after `let is_danger = ...;`, add `if decision == "always" && is_danger { return LiteShortcutOutcome::None; }`.

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -j 1 -p station-ui --lib danger_perm_blocks_key_a -- --test-threads=1`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/station-ui/src/shell/stage_overlays.rs crates/station-ui/src/lite_view.rs
git commit -m "fix(ui): block Key::A always-allow shortcut on dangerous permissions"
```

---

### Task 4: Fix `UndoManager::reject` Backup Filename Collision (Audit #4)

**Files:**
- Modify: `crates/station-core/src/state/undo.rs:150-290`
- Test: `crates/station-core/src/state/undo.rs` (`mod tests`)

**Interfaces:**
- Consumes: `UndoTurn` internal struct in `crates/station-core/src/state/undo.rs`.
- Produces: Monotonic `next_file_seq: usize` on `UndoTurn` so backup filenames (`1`, `2`, `3`, ...) are never reused after `UndoManager::reject`.

- [ ] **Step 1: Write the failing test**

In `crates/station-core/src/state/undo.rs` (`mod tests`), add:
```rust
#[test]
fn reject_does_not_cause_backup_filename_collision_on_next_before() {
    // 1. start turn; create file_a ("AAA"), file_b ("BBB"), file_c ("CCC")
    // 2. before(file_a), before(file_b), confirm(file_b), reject(file_a)
    // 3. before(file_c), confirm(file_c); overwrite file_b="BBB2", file_c="CCC2"
    // 4. execute undo -> assert file_b == "BBB" AND file_c == "CCC"
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -j 1 -p station-core --lib reject_does_not_cause_backup_filename_collision -- --test-threads=1`
Expected: FAIL (`file_b` gets restored to `"CCC"` instead of `"BBB"`).

- [ ] **Step 3: Add `next_file_seq: usize` to `UndoTurn` and increment in `before()`**

1. Add `next_file_seq: usize` (initialized to `0`) to `UndoTurn`.
2. In `UndoManager::before` (`undo.rs:202-248`), reserve `let seq = { t.next_file_seq += 1; t.next_file_seq };` (or compute `t.next_file_seq + 1` and increment when pushing `rec`), and write backup to `td.join(seq.to_string())`.

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -j 1 -p station-core --lib state::undo::tests -- --test-threads=1`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/station-core/src/state/undo.rs
git commit -m "fix(core): use monotonic backup sequence in UndoTurn after reject"
```

---

### Task 5: Fix UTF-8 & OOB Slice Panics Across `station-core`, `station-canvas2d`, `station-3d` (Audit #5)

**Files:**
- Modify: `crates/station-core/src/shared/prompt_coach.rs:285-330`
- Modify: `crates/station-core/src/store/wrapped.rs:58-92`
- Modify: `crates/station-canvas2d/src/canvas.rs:54-120, 350-370`
- Modify: `crates/station-canvas2d/src/vn_shop_brands.rs:229-245`
- Modify: `crates/station-canvas2d/src/wrapped_card.rs:405-432`
- Modify: `crates/station-3d/src/palette.rs:72-86`
- Test: unit tests in each modified module

**Interfaces:**
- Produces: Panic-free `split_tasks`, `build_wrapped`, `hex_rgba`, `parse_hex_rgb`, `crop_surface`, `downsample_half`, `blit_rgba`, `blit_cover_rounded`, and clamped `Canvas2d::new`.

- [ ] **Step 1: Write the failing tests**

1. `crates/station-core/src/shared/prompt_coach.rs`: `split_tasks_does_not_panic_on_vietnamese_shorthand_mn_ntn` calling `coach("mn fix bug, ntn rồi")` and asserting no panic.
2. `crates/station-core/src/store/wrapped.rs`: `wrapped_ignores_non_ascii_16byte_jsonl_filename` creating `replay/tếttt.jsonl` (16 UTF-8 bytes) and calling `build_wrapped`.
3. `crates/station-canvas2d/src/canvas.rs`: `hex_rgba_and_surfaces_handle_non_ascii_and_oob_safely` calling `hex_rgba("Việt", 255)` (6 UTF-8 bytes), `crop_surface(&empty, 10, 10, 4, 4)`, and `downsample_half` on truncated `RgbaSurface`.
4. `crates/station-3d/src/palette.rs`: `parse_hex_rgb_handles_6byte_utf8_without_panic` calling `parse_hex_rgb("Việt")`.

- [ ] **Step 2: Run tests to verify they fail**

Run:
- `cargo test -j 1 -p station-core --lib split_tasks_does_not_panic_on_vietnamese_shorthand -- --test-threads=1`
- `cargo test -j 1 -p station-canvas2d --lib hex_rgba_and_surfaces_handle_non_ascii -- --test-threads=1`
Expected: PANIC (`slice index starts at 2 but ends at 0` / `byte index is not a char boundary`).

- [ ] **Step 3: Implement bounds & ASCII guards**

1. `prompt_coach.rs:286,312`: in `cut`, guard `let raw = if from <= to && sent.is_char_boundary(from) && sent.is_char_boundary(to) { &sent[from..to] } else { "" };`; at L312 guard `toks[i - 1].end <= toks[i].at && d.comma_re.is_match(&sent[toks[i - 1].end..toks[i].at])`.
2. `wrapped.rs:59,87`: replace `&f[..10]` with `let Some(day) = f.strip_suffix(".jsonl") else { continue; }; if day.len() != 10 || !day.is_ascii() { continue; }`.
3. `canvas.rs:89` & `palette.rs:75`: change `if s.len() == 6` to `if s.len() == 6 && s.is_ascii()`.
4. `vn_shop_brands.rs:229-244` (`crop_surface`): check `src.width > 0 && src.height > 0 && rx < src.width && ry < src.height` and validate `src.rgba.len() >= (src.width as usize).saturating_mul(src.height as usize).saturating_mul(4)`; otherwise return a `1x1` transparent `RgbaSurface`.
5. `canvas.rs:54-76, 115, 355-365` & `wrapped_card.rs:407-430`: validate `rgba.len() >= checked_mul(w * h * 4)` before indexing; clamp `Canvas2d::new` dimensions to `1..=16384`.

- [ ] **Step 4: Run tests per crate (sequentially, `-j 1`)**

Run:
- `cargo test -j 1 -p station-core --lib prompt_coach -- --test-threads=1`
- `cargo test -j 1 -p station-core --lib store::wrapped -- --test-threads=1`
- `cargo test -j 1 -p station-canvas2d --lib -- --test-threads=1`
- `cargo rustc -j 1 -p station-3d --lib --profile test -- -C codegen-units=64` then run newest `station_3d-*.exe parse_hex_rgb --test-threads=1`
Expected: PASS.

- [ ] **Step 5: Commit (split by crate for atomic commits)**

```bash
git add crates/station-core/src/shared/prompt_coach.rs crates/station-core/src/store/wrapped.rs
git commit -m "fix(core): guard utf8 and expanded-token slice boundaries in coach and wrapped"

git add crates/station-canvas2d/src/canvas.rs crates/station-canvas2d/src/vn_shop_brands.rs crates/station-canvas2d/src/wrapped_card.rs
git commit -m "fix(canvas2d): guard non-ascii hex and oob surface slicing"

git add crates/station-3d/src/palette.rs
git commit -m "fix(3d): require ascii before slicing 6-byte hex color strings"
```

---

### Task 6: Fix ACP Interactive RPC Hang (600s), Plumbed `WorkRequest` Fields & Codex `requestUserInput` (Audit #6)

**Files:**
- Modify: `crates/station-core/src/store/agent_rpc.rs:23-60, 449-530`
- Modify: `crates/station-core/src/state/tasks.rs:924-1035, 1410-1522`
- Modify: `crates/station-core/src/http/api.rs:1721-1807`
- Test: `crates/station-core/src/state/tasks.rs` (`mod tests`), `crates/station-core/src/http/api.rs` (`mod tests`)

**Interfaces:**
- Consumes: `save_task_images`, `TaskManager::bind` / `running.get_mut(&id).sid`, `ApprovalReply::Answers(Value)` (`agent_rpc.rs:27`), `PendingPerm { kind: "ask", ... }`.
- Produces:
  - `run_interactive_rpc_turn` accepts an `InteractiveTurnOpts { cwd, prompt, model, resume_sid, on_sid, on_step }` struct (or explicit params), sends ACP `session/prompt` as a **JSON-RPC request** (`rpc.request("session/prompt", ...)` raced concurrently with the event loop using `tokio::select!`) so turn completion is signaled by the `session/prompt` response (no `turn/completed` required for ACP!).
  - `dispatch_work_with_permissions` calls `save_task_images`, appends saved image paths to prompt (matching `build_work_command`), writes `thread_id`/`session_id` back to `rec.sid`, forwards `Step`/`StepDone` to `on_step`, and uses `thread/resume` (Codex) / `session/load` (ACP) when `resume_sid` is present.
  - `on_permission` in `api.rs:1721` inspects `method == "item/tool/requestUserInput"`: registers `PendingPerm { kind: "ask", ... }` with `tool_input = input` and returns `ApprovalReply::Answers(answers_map)` when resolved via `updatedInput.answers`.

- [ ] **Step 1: Write the failing tests**

In `crates/station-core/src/state/tasks.rs` (`mod tests`), add:
- `acp_interactive_turn_completes_on_session_prompt_response_without_turn_completed`: mock ACP server that responds to `initialize`, `session/new`, sends `session/update` (`agent_message_chunk`), and responds `{"id": 3, "result": {"stopReason": "end_turn"}}` to `session/prompt` **without** sending `turn/completed`; assert `run_interactive_rpc_turn` returns `Ok(text)` in `< 2s` and invokes `on_sid` + `on_step`.
- `codex_request_user_input_maps_to_ask_perm_and_returns_answers`: in `api.rs` tests, simulate `method = "item/tool/requestUserInput"`, resolve via `/api/perm` with answers, and assert `ApprovalReply::Answers(...)` contains the submitted answers.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -j 1 -p station-core --lib acp_interactive_turn_completes_on_session_prompt_response -- --test-threads=1`
Expected: FAIL (times out waiting for `turn/completed`).

- [ ] **Step 3: Implement ACP request completion, `WorkRequest` plumbing, and Codex `requestUserInput`**

1. In `tasks.rs:1410-1522` (`run_interactive_rpc_turn`):
   - For `RpcProtocolKind::CodexAppServer`: if `resume_sid` is non-empty, call `thread/resume` (fallback `thread/start` on error); pass `"model": model` if non-empty; call `on_sid(thread_id.clone())`; start turn via `turn/start` and wait for `RpcSessionEvent::TurnCompleted`.
   - For `RpcProtocolKind::Acp`: if `resume_sid` is non-empty, call `session/load` (fallback `session/new` on error); call `on_sid(session_id.clone())`; start `let prompt_fut = rpc.request("session/prompt", json!({ "sessionId": session_id, "cwd": cwd, "prompt": [{ "type": "text", "text": prompt }] }), Some(timeout)); tokio::pin!(prompt_fut);` and run `tokio::select!` between `&mut prompt_fut` (on `Ok(_) => return Ok(text)`, on `Err(e) => bail!(e)`) and `events_rx.recv()` (handling `MessageChunk`, `PermissionRequest`, `Step`/`StepDone` -> `on_step`, `Closed`).
2. In `tasks.rs:939-1035`: call `save_task_images`, append image instructions identically to `build_work_command`, wire `on_sid` to set `guard.running.get_mut(&id_bg).sid = Some(sid)`, and forward `on_step`.
3. In `api.rs:1721-1806`: match `method == "item/tool/requestUserInput"` -> register `kind: "ask"`, `tool_type: "ask"`, `label: "Question"`, and on `Ok(Ok(val))` extract `val.pointer("/hookSpecificOutput/updatedInput/answers").cloned().unwrap_or_else(|| json!({}))` into `ApprovalReply::Answers(...)`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -j 1 -p station-core --lib state::tasks::tests -- --test-threads=1`
Run: `cargo test -j 1 -p station-core --lib codex_request_user_input -- --test-threads=1`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/station-core/src/store/agent_rpc.rs crates/station-core/src/state/tasks.rs crates/station-core/src/http/api.rs
git commit -m "fix(core): complete acp session/prompt on rpc response and plumb work fields"
```

---

### Task 7: Fix `stop_with_meta` vs `mark_backgrounded`/Completion Race & `start_and_spawn` Killed Callback (Audit #7)

**Files:**
- Modify: `crates/station-core/src/state/tasks.rs:593-633, 790-831, 985-1035, 1182-1250, 1388-1396`
- Modify: `crates/station-core/src/http/api.rs:2184-2205` (callers of `stop_with_meta`)
- Test: `crates/station-core/src/state/tasks.rs` (`mod tests`)

**Interfaces:**
- Produces:
  - `TaskManager` owns `done_callbacks: HashMap<String, OnTaskDone>` inserted at registration time and removed **exactly once** by `complete_with_status`, `stop_with_meta`, or `poll_bg_rows_with_completions` -> zero double-fire, zero lost work-card finalizations.
  - `mark_backgrounded(...) -> bool`: returns `false` (without inserting into `bg_watcher`/`bg_callbacks`) if `self.running.get_mut(task_id)` is `None`; caller immediately invokes `bg_sessions::stop_claude_bg(&bg_info.id)` when `false`.
  - `start_and_spawn` invokes `on_done` on `Outcome::Killed`.

- [ ] **Step 1: Write the failing tests**

In `crates/station-core/src/state/tasks.rs` (`mod tests`), add:
- `stop_before_mark_backgrounded_does_not_leak_bg_watcher_and_fires_on_done_once`
- `start_and_spawn_invokes_on_done_when_killed`

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -j 1 -p station-core --lib stop_before_mark_backgrounded -- --test-threads=1`
Run: `cargo test -j 1 -p station-core --lib start_and_spawn_invokes_on_done_when_killed -- --test-threads=1`
Expected: FAIL.

- [ ] **Step 3: Implement single-owner `done_callbacks` and guarded `mark_backgrounded`**

1. Store `on_done` in `TaskManager::done_callbacks` (or unify with `bg_callbacks`) as soon as a task registers in `dispatch_work_with_permissions` and `start_and_spawn`.
2. Make `stop_with_meta` return `done_callbacks.remove(id).or_else(|| bg_callbacks.remove(id).map(|x| x.0))` alongside `stopped_rec`, and have `complete_with_status` / `take_recently_stopped` return `(Option<TaskRecord>, Option<OnTaskDone>)` (or expose `take_done_callback(&mut self, id: &str) -> Option<OnTaskDone>`).
3. In `mark_backgrounded`, check `let Some(rec) = self.running.get_mut(task_id) else { return false; };` BEFORE `bg_watcher.track(...)` and `bg_callbacks.insert(...)`. When `false`, in `tasks.rs:1203` call `tokio::task::spawn_blocking(move || crate::state::bg_sessions::stop_claude_bg(&job_id));`.
4. In `start_and_spawn` (`tasks.rs:1388-1394`), call `take_recently_stopped` + fire `on_done` once on `Outcome::Killed`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -j 1 -p station-core --lib state::tasks::tests -- --test-threads=1`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/station-core/src/state/tasks.rs crates/station-core/src/http/api.rs
git commit -m "fix(core): prevent task stop/background race and invoke on_done on kill"
```

---

### Task 8: Fix Default `AttachedHttp` Feed Freeze, Timeline Range, Task Photos & Multi-Agent Logs (Audit #8)

**Files:**
- Modify: `crates/station-app/src/bridge/parse.rs:703-715`
- Modify: `crates/station-app/src/bridge/remote.rs:417-436`
- Modify: `crates/station-app/src/bridge/actions_chat_tasks.rs:346-392, 988-1026`
- Modify: `crates/station-core/src/state/sessions.rs:734-742`
- Modify: `crates/station-core/src/agent_events.rs:199-206`
- Test: `crates/station-app/src/bridge/tests_b.rs`, `crates/station-core/src/state/sessions.rs` (`mod tests`), `crates/station-core/src/http/api.rs` (`mod tests`)

**Interfaces:**
- Consumes: `timeline_range_bounds(range, now_ms)` in `station-app/src/bridge/` (reuse the same bounds helper used by `InProcess`), `WorkRequest` in `station-core::state::tasks`, `transcripts::read_structured_log*`, `read_antigravity_transcript`, `read_opencode_history`, `read_codex_history`.
- Produces:
  - `parse_feed_from_json` returns up to 30 newest entries (`arr.iter().rev().take(30)`), matching `InProcess`.
  - `RemoteQueryCmd::FetchTimeline(range)` sends `GET /api/timeline?from=<from>&to=<to>`.
  - `UiAction::StartTaskSheet` sends `"images": photo_list` in `AttachedHttp` and uses `WorkRequest { images: photo_list, .. }` (or `spawn_work_with_card`) in `InProcess`.
  - `ingest_raw_event` reads `transcript_path` OR `codex_transcript_path` OR `opencode_transcript_path` (and `agent_events.rs` preserves `opencode_transcript_path` for OpenCode).
  - `FetchSessionLog` in `InProcess` dispatches by `session.agent` matching `api.rs:get_log`.

- [ ] **Step 1: Write the failing tests**

1. In `crates/station-app/src/bridge/tests_b.rs`:
   - `parse_feed_from_json_returns_newest_30_items`: feed JSON with 40 items `0..40` -> asserts `out.len() == 30 && out[0].label == "ev-39"`.
   - `fetch_timeline_remote_sends_from_and_to_query_params`: asserts URL query contains `from=` and `to=` matching `TimelineRange::OneHour`.
2. In `crates/station-core/src/state/sessions.rs`:
   - `ingest_codex_and_opencode_preserves_transcript_path`: ingest normalized Codex & OpenCode events with `transcript_path` -> asserts `sess.transcript_path.is_some()`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -j 1 -p station-core --lib ingest_codex_and_opencode_preserves_transcript_path -- --test-threads=1`
Run: `cargo test -j 1 -p station-app --bin agents-station parse_feed_from_json_returns_newest -- --test-threads=1`
Expected: FAIL.

- [ ] **Step 3: Implement the 4 fixes**

1. `crates/station-app/src/bridge/parse.rs:707-708`: replace `arr.iter().take(12)` with `arr.iter().rev().take(30)`.
2. `crates/station-app/src/bridge/remote.rs:418-425`: compute `(from, to)` via `timeline_range_bounds(range, now_ms())` and pass `.query(&[("from", from.to_string()), ("to", to.to_string())])`.
3. `crates/station-app/src/bridge/actions_chat_tasks.rs:998` & `1014-1025`: rename `"photos"` to `"images"` in JSON payload; in `InProcess`, build `WorkRequest` with `images: photo_list` and call `TaskManager::dispatch_work_with_permissions` (or `spawn_work_with_card`).
4. `crates/station-core/src/agent_events.rs:200-205` & `sessions.rs:734-741`: preserve `opencode_transcript_path` when `agent_raw == "opencode"`, and in `ingest_raw_event` read `.get("transcript_path").or_else(|| .get("codex_transcript_path")).or_else(|| .get("opencode_transcript_path"))`.
5. `crates/station-app/src/bridge/actions_chat_tasks.rs:346-392`: dispatch `FetchSessionLog` by `session.agent` (`"claude"` -> `transcripts::read_structured_log_path`/`read_structured_log`, `"antigravity"` -> `read_antigravity_transcript`, `"opencode"` -> `read_opencode_history`, `"codex"` -> `read_codex_history_verified`/`read_codex_history`).

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -j 1 -p station-core --lib state::sessions::tests -- --test-threads=1`
Run: `cargo test -j 1 -p station-app --bin agents-station -- --test-threads=1`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/station-core/src/agent_events.rs crates/station-core/src/state/sessions.rs
git commit -m "fix(core): preserve codex and opencode transcript paths on hook ingest"

git add crates/station-app/src/bridge/parse.rs crates/station-app/src/bridge/remote.rs crates/station-app/src/bridge/actions_chat_tasks.rs crates/station-app/src/bridge/tests_b.rs
git commit -m "fix(app): fix AttachedHttp feed order, timeline query, task images, and multi-agent logs"
```

---

### Task 9: Fix Replay Record Double-Toggle, Replay Speed Clamp (`120.0`) & GroupChat Rewrite Target (Audit #9)

**Files:**
- Modify: `crates/station-ui/src/state.rs:1075, 1136-1145`
- Modify: `crates/station-ui/src/shell/stage_overlays.rs:1292-1295`
- Modify: `crates/station-ui/src/drawers/group_chat.rs:1979-1988`
- Modify: `crates/station-ui/src/drawers/session.rs` (caller of `UiAction::RewritePrompt`)
- Modify: `crates/station-app/src/bridge/actions_office.rs:480-555, 825-840, 1034-1039`
- Modify: `crates/station-app/src/bridge/capture_media.rs:18-30, 420-461`
- Modify: `crates/station-app/src/bridge/actions_chat_tasks.rs` & `remote.rs` & `sync.rs:770-795`
- Test: `crates/station-app/src/bridge/tests_b.rs`, `crates/station-ui/src/shell/stage_overlays.rs`

**Interfaces:**
- Produces:
  - `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum RewriteTarget { Compose, GroupChat }` in `station_ui::state`.
  - `UiAction::RewritePrompt { text: String, lang: String, target: RewriteTarget }`.
  - `BridgeAsyncResult::RewriteResult { target: RewriteTarget, res: Result<String, String> }`.
  - `PendingTimelapseJob` adds `is_timelapse: bool` (true for TimelapseClip, false for ReplayRecord).

- [ ] **Step 1: Write the failing tests**

In `crates/station-app/src/bridge/tests_b.rs`, add:
- `replay_speed_accepts_all_ui_presets_up_to_120`: emit `UiAction::ReplaySetSpeed(120.0)` and assert `ui.replay_speed == 120.0` and `replay.speed == 120.0`.
- `group_chat_rewrite_writes_to_chat_draft_not_compose_draft`: deliver `BridgeAsyncResult::RewriteResult { target: RewriteTarget::GroupChat, res: Ok("rewritten".into()) }` with `ui.compose_draft = "keep"` and assert `ui.chat_draft == "rewritten"` && `ui.compose_draft == "keep"`.
- In `station-ui` tests: clicking `● Rec` emits `UiAction::ToggleReplayRecord` without pre-flipping `state.replay_recording` (so bridge cleanly transitions `false -> true`).

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -j 1 -p station-app --bin agents-station replay_speed_accepts_all_ui_presets -- --test-threads=1`
Expected: FAIL (`8.0 != 120.0`).

- [ ] **Step 3: Implement the 3 fixes**

1. `stage_overlays.rs:1292-1295`: remove `state.replay_recording = !state.replay_recording;` so `actions_office.rs:480` owns the state transition.
2. `capture_media.rs:18-30, 426-455`: add `pub(super) is_timelapse: bool` to `PendingTimelapseJob`; set `is_timelapse: false` in `ToggleReplayRecord` (`actions_office.rs:506`) and `is_timelapse: true` in `TriggerTimelapseClip` (`actions_office.rs:828`). In `drive_pending_timelapse_capture`, only orbit `rig.yaw` and override `lighting.night` when `job.is_timelapse`, compute elapsed secs from `job.total_frames * job.frame_interval_sec`, and on completion (`captured_frames >= total_frames`) also set `ui.replay_recording = false` when `!job.is_timelapse`.
3. `actions_office.rs:1035`: change `speed.clamp(1.0, 8.0)` to `speed.clamp(1.0, 120.0)`.
4. Add `RewriteTarget` to `UiAction::RewritePrompt`, `RemoteQueryCmd::RewritePrompt`, and `BridgeAsyncResult::RewriteResult`; in `sync.rs:778` write to `ui.chat_draft` when `RewriteTarget::GroupChat` else `ui.compose_draft`.

- [ ] **Step 4: Run tests per crate**

Run: `cargo test -j 1 -p station-ui --lib -- --test-threads=1`
Run: `cargo test -j 1 -p station-app --bin agents-station -- --test-threads=1`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/station-ui/src/state.rs crates/station-ui/src/shell/stage_overlays.rs crates/station-ui/src/drawers/group_chat.rs crates/station-ui/src/drawers/session.rs
git commit -m "fix(ui): remove replay record double-toggle and add RewriteTarget"

git add crates/station-app/src/bridge/actions_office.rs crates/station-app/src/bridge/capture_media.rs crates/station-app/src/bridge/actions_chat_tasks.rs crates/station-app/src/bridge/remote.rs crates/station-app/src/bridge/sync.rs crates/station-app/src/bridge/tests_b.rs
git commit -m "fix(app): fix replay speed clamp, replay capture lifecycle, and groupchat rewrite routing"
```

---

### Task 10: Fix Win32 FFI Safety (`tray.rs`, `audio.rs`, `mp4_mux.rs`) & Hover Despawn Panic (`interact.rs`) (Audit #11, #12c)

**Files:**
- Modify: `crates/station-app/src/tray.rs:489-508`
- Modify: `crates/station-app/src/mp4_mux.rs:430-460, 513-536`
- Modify: `crates/station-3d/src/audio.rs:765-780, 835-985, 1055-1088`
- Modify: `crates/station-3d/src/interact.rs:66-72`
- Test: `crates/station-3d/src/audio.rs` (`mod tests`), `crates/station-app/src/mp4_mux.rs` (`mod tests`)

**Interfaces:**
- Produces:
  - `TrayDaemon` keeps `NIF_ICON | NIF_MESSAGE | NIF_TIP` intact in `ctrl.nid`, passing a local `mut update_nid = nid; update_nid.uFlags = NIF_TIP;` to `NIM_MODIFY` and updating only `ctrl.nid`'s `szTip`.
  - `audio.rs`: uses `std::ptr::read_volatile` + `fence(Ordering::Acquire)` for `WHDR_DONE`; resets `stream_started = false` and clears `voices` on `waveOutOpen`/thread spawn error; checks `self.replay_muted` in `play_karaoke_phrase`; sanitizes `gain` (`if gain.is_finite() { gain.clamp(0.0, 1.0) } else { 0.0 }`).
  - `mp4_mux.rs`: uses `u32::try_from(payload.len())?`, `sample_rate.checked_mul(4)`, and rejects odd `stereo_samples.len() % 2 != 0`.
  - `interact.rs:70`: `commands.entity(ent).try_insert(MeshMaterial3d(orig))`.

- [ ] **Step 1: Write the failing tests**

1. In `crates/station-3d/src/audio.rs` (`mod tests`):
   - `nan_volume_does_not_poison_mixer_and_karaoke_respects_replay_muted`: set `sfx.volume = f32::NAN`, trigger voice, render PCM -> assert all samples are `0` (not NaN-corrupted); set `sfx.replay_muted = true`, call `play_karaoke_phrase` -> assert no voice queued.
2. In `crates/station-3d/src/interact.rs` (`mod tests`):
   - `clear_prop_outline_does_not_panic_on_despawned_entity`: spawn entity, record in `boosted_mats`, despawn it, call `clear_prop_outline` + `world.flush()` -> assert no panic.
3. In `crates/station-app/src/mp4_mux.rs` (`mod tests`):
   - `odd_stereo_pcm_slice_is_rejected`: assert `validate_stereo_pcm(&[0i16; 3]).is_err()`.

- [ ] **Step 2: Run tests to verify they fail**

Run:
- `cargo rustc -j 1 -p station-3d --lib --profile test -- -C codegen-units=64` then run newest `station_3d-*.exe nan_volume_does_not_poison -- --test-threads=1`
Expected: FAIL.

- [ ] **Step 3: Implement all 4 FFI / panic fixes**

Apply exact changes to `tray.rs:493-505`, `audio.rs:769,839,872-913,945,1060,1069`, `mp4_mux.rs:432,455,518`, and `interact.rs:70`.

- [ ] **Step 4: Run verification (including non-test `cargo check` for Win32 `waveOut`)**

Run:
- `cargo check -j 1 -p station-3d --lib`
- `cargo rustc -j 1 -p station-3d --lib --profile test -- -C codegen-units=64` then newest `station_3d-*.exe --test-threads=1`
- `cargo test -j 1 -p station-app --bin agents-station -- --test-threads=1`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/station-3d/src/audio.rs crates/station-3d/src/interact.rs
git commit -m "fix(3d): use volatile waveOut flag read, guard NaN/replay_muted, and use try_insert on outline clear"

git add crates/station-app/src/tray.rs crates/station-app/src/mp4_mux.rs
git commit -m "fix(app): preserve tray nid flags across explorer restart and validate mp4 buffer bounds"
```

---

## Wave 2 — High-Visibility UX, Multi-Agent, 3D & Settings (Tasks 11–15)

### Task 11: Fix 6 High-Visibility UI Defects & Missing i18n Keys (Audit #15)

**Files:**
- Modify: `crates/station-ui/src/lite_view.rs:689-705`
- Modify: `crates/station-ui/src/shell/topbar.rs:161-176, 1726-1731`
- Modify: `crates/station-ui/src/panel_view.rs:1003-1006`
- Modify: `crates/station-ui/src/drawers/accounts.rs:357-379`
- Modify: `crates/station-ui/src/drawers/session.rs:358-380`
- Modify: `crates/station-ui/src/drawers/group_chat.rs:1387-1396` (replace fake `"photo-1"` stub button with disabled/tooltip or real picker)
- Modify: `assets/i18n/en.json`, `assets/i18n/vi.json`, `assets/i18n/th.json`
- Test: `crates/station-ui/src/lite_view.rs`, `topbar.rs`, `i18n.rs` (`mod tests`)

**Interfaces:**
- Produces:
  - `assets/i18n/{en,vi,th}.json` all define `"chat.reply"` (`"Reply"` / `"Trả lời"` / `"ตอบกลับ"`) and `"drawer.todosEmpty"` (`"No tasks yet"` / `"Chưa có việc nào"` / `"ยังไม่มีงาน"`).
  - `ProviderQuotas::from_accounts` matches `k == "session" || k.contains("5h") || k.contains("five")`.
  - TopBar Phone icon always visible when `!narrow` (reachable with 0 sessions and LAN/Tunnel off).
  - `/panel` Mac button emits `state.push_action(UiAction::SetViewMode(ViewMode::Mode3D))`.
  - 2D Lite todo popover reads `state.session_todo_lists.get(&sess.id)`.
  - Accounts `"renew"` button renders ONLY when `provider == AiProviderTab::Claude`.
  - SessionDrawer button at `session.rs:358-380` uses localized `i18n.tr("chat.loop.stop")` (no misleading hardcoded `"Close (RAM)"`).

- [ ] **Step 1: Write the failing tests**

1. In `crates/station-ui/src/i18n.rs`: assert `en`, `vi`, `th` all contain `"chat.reply"` and `"drawer.todosEmpty"`.
2. In `crates/station-ui/src/shell/topbar.rs`: `provider_quotas_recognizes_session_key_as_5h` passing `QuotaWindowUi { key: "session", pct: 42.0, .. }` and asserting `claude_5h == Some(42)`.
3. In `crates/station-ui/src/panel_view.rs`: clicking Mac button emits `UiAction::SetViewMode(ViewMode::Mode3D)`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -j 1 -p station-ui --lib provider_quotas_recognizes_session_key -- --test-threads=1`
Expected: FAIL (`None != Some(42)`).

- [ ] **Step 3: Implement UI & i18n fixes**

Apply the 7 targeted edits above across `assets/i18n/{en,vi,th}.json` and `crates/station-ui/src/{lite_view,shell/topbar,panel_view,drawers/accounts,drawers/session,drawers/group_chat}.rs`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -j 1 -p station-ui --lib -- --test-threads=1`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add assets/i18n/en.json assets/i18n/vi.json assets/i18n/th.json
git commit -m "fix(i18n): add missing chat.reply and drawer.todosEmpty keys"

git add crates/station-ui/src/lite_view.rs crates/station-ui/src/shell/topbar.rs crates/station-ui/src/panel_view.rs crates/station-ui/src/drawers/accounts.rs crates/station-ui/src/drawers/session.rs crates/station-ui/src/drawers/group_chat.rs crates/station-ui/src/i18n.rs
git commit -m "fix(ui): fix lite todos, session 5h quota, phone button reachability, panel mode switch, and claude-only renew"
```

---

### Task 12: Fix 98% Auto-Switch Rotation/Token, Multi-Agent Hook Prefix, Redacted `AskUserQuestion`, 24h Hold & Vault `:` SID (Audit #10)

**Files:**
- Modify: `crates/station-core/src/store/claude_accounts.rs:860-899`
- Modify: `crates/station-core/src/store/codex_accounts.rs:782-803`
- Modify: `crates/station-core/src/http/hooks.rs:208-241, 720-775, 798-875, 880-915`
- Modify: `crates/station-core/src/state/mac_hold.rs:36-52`
- Modify: `crates/station-core/src/state/sessions.rs:30, 390-440, 1185-1195`
- Modify: `crates/station-core/src/http/api.rs:2575-2600`
- Modify: `crates/station-core/src/store/vault.rs:41-55, 580-610`
- Test: unit tests in `claude_accounts.rs`, `codex_accounts.rs`, `hooks.rs`, `sessions.rs`, `api.rs`, `vault.rs`

**Interfaces:**
- Produces:
  - `ClaudeAccounts::auto_switch_at_98pct` & `CodexAccounts::auto_switch_at_98pct`: rotate from `(active_idx + 1) % len`, require `snapshot_cred_path(s).is_file()` for Claude, and skip seats switched within the last 10 minutes (avoiding 2-seat ping-pong).
  - `ClaudeAccounts::active_oauth_access_token`: reads `self.main_dir.join(CREDENTIALS_FILE)` first (live refreshed token), falling back to `dir_for(active)` then `snapshot_cred_path(active)`.
  - `hooks.rs`: helper `fn normalize_hook_sid(body: &Value) -> (String, String)` applies `{agent}:{sid}` for non-Claude in `post_hook_permission`, `post_hook_question`, `post_hook_denied`; removes redundant `|| rate_limited` at `hooks.rs:213` (updating test `api.rs:5431` to register a second snapshotted seat or pass `seat_switched: true`).
  - `mac_hold::wait_header_ms_with_cap(wait_header: Option<&str>, max_ms: u64)` allows `BG_HOLD_SECS * 1000` when `is_long == true`; `HoldEntry` stores `expires_at: u64` checked by `reap_stale()`.
  - `parse_answers_map` (`api.rs:2589`) matches either `obj.get(q_text)` or `obj.get(&crate::redact::redact(q_text))` and maps back to `q_text`.
  - `vault::is_valid_sid` accepts `:` (up to 120 chars, no `..`, `/`, `\`) while `archive_path` sanitizes `:` -> `_`.

- [ ] **Step 1: Write the failing tests**

Add focused unit tests:
1. `claude_auto_switch_rotates_past_second_account_to_third` (`[A, B, C]` -> A switches to B, B switches to C).
2. `claude_active_oauth_reads_main_dir_before_stale_snapshot`.
3. `hook_permission_prefixes_codex_session_id`.
4. `parse_answers_map_accepts_redacted_question_key` (question containing `"127.0.0.1"`).
5. `long_bg_hold_survives_reap_stale_past_10_minutes`.
6. `vault_accepts_prefixed_codex_sid_and_sanitizes_archive_filename`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -j 1 -p station-core --lib claude_auto_switch_rotates -- --test-threads=1`
Run: `cargo test -j 1 -p station-core --lib vault_accepts_prefixed_codex_sid -- --test-threads=1`
Expected: FAIL.

- [ ] **Step 3: Implement all 5 fixes**

Apply each scoped edit cleanly per the Interfaces block above.

- [ ] **Step 4: Run `station-core` test suite**

Run: `cargo test -j 1 -p station-core --lib -- --test-threads=1`
Expected: ALL PASS (update test at `api.rs:5431` if `|| rate_limited` removal requires a second snapshotted seat).

- [ ] **Step 5: Commit (2 atomic commits: accounts/hooks vs hold/vault)**

```bash
git add crates/station-core/src/store/claude_accounts.rs crates/station-core/src/store/codex_accounts.rs crates/station-core/src/http/hooks.rs crates/station-core/src/http/api.rs
git commit -m "fix(core): rotate 98pct accounts, prefix multi-agent hooks, and accept redacted question keys"

git add crates/station-core/src/state/mac_hold.rs crates/station-core/src/state/sessions.rs crates/station-core/src/store/vault.rs
git commit -m "fix(core): preserve 24h bg holds in reap_stale and allow prefixed agent sids in vault"
```

---

### Task 13: Fix 3D Transform Overwrites, Indoor Wall-Clipping, Countryside Chibi Spawn & GPU VRAM Leaks (Audit #12, #13)

**Files:**
- Modify: `crates/station-3d/src/people.rs:1441-1463`
- Modify: `crates/station-3d/src/camera.rs:555-570, 2090-2116`
- Modify: `crates/station-3d/src/life_systems/drill_lift.rs:535-545, 875-882, 908-920, 1025-1038`
- Modify: `crates/station-3d/src/life_systems/workflow_life.rs:815-825, 1412-1426`
- Modify: `crates/station-3d/src/cast/meals_breaks.rs:105-115`
- Modify: `crates/station-3d/src/cast/street_outings.rs:100-110`
- Modify: `crates/station-3d/src/lib.rs:380-410, 478-484`
- Modify: `crates/station-3d/src/backdrops.rs:464-478`
- Modify: `crates/station-3d/src/portraits.rs:160-175` (and callers of `invalidate_headshots` in `station-app`)
- Test: `crates/station-3d/src/lib.rs`, `nav.rs`, `backdrops.rs`, `portraits.rs` (`mod tests`)

**Interfaces:**
- Produces:
  - `#[derive(Component)] pub struct ManualChibiTransform;` (attached to `FirstPersonAvatar`, `LiftTechPart`, `PostmanActor`; `animate_chibis_system` skips overwriting `root_tf.translation`/`rotation` for entities with `ManualChibiTransform`).
  - `pub fn is_outside_layout(layout: OfficeLayout, pos: Vec3) -> bool` using `!LayoutSpec::for_layout(layout).inside(pos.x, pos.z, -0.35)` — used in `meals_breaks.rs`, `street_outings.rs`, and both `DrillPhase::Back` & `DrillPhase::Idle` in `drill_lift.rs`.
  - `unload_backdrop` queues purging `Assets<crate::shaders::ShopInteriorMaterial>`.
  - `PortraitStudio::invalidate_headshots(&mut self, images: &mut Assets<Image>)` removes all old headshot handles from `images` and `tracked_images`.
  - `unload_full_office_world` removes `PlaceCardState.temp_boost_mats` from `materials` before inserting `PlaceCardState::default()`.
  - `spawn_full_office_world_with_life_and_quality` inserts `BackdropAssets`, `ChibiMeshCache`, `WorldPalette` (or passes `&ChibiMeshCache` directly into `spawn_countryside_backdrop`) BEFORE deferred Countryside chibi kid spawning runs.

- [ ] **Step 1: Write the failing tests**

1. `is_outside_layout_treats_pro_and_hq_wings_as_indoor`: assert `!is_outside_layout(OfficeLayout::Pro, Vec3::new(11.0, 0.0, 4.0))` and `!is_outside_layout(OfficeLayout::Hq, Vec3::new(4.0, 0.0, 20.0))` and `is_outside_layout(OfficeLayout::Pro, Vec3::new(-9.6, 0.0, 12.0))`.
2. `unload_backdrop_purges_shop_interior_materials`: spawn City backdrop, call `unload_backdrop` + `world.flush()`, assert `Assets<ShopInteriorMaterial>::len() == 0`.
3. `invalidate_headshots_removes_images_from_assets`: insert dummy headshot handle, call `invalidate_headshots(&mut images)`, assert `images.len() == 0`.
4. `countryside_initial_spawn_creates_chibi_kids`: run `spawn_full_office_world_with_life_and_quality` with `BackdropKind::Countryside` + `world.flush()`, assert countryside chibi kids exist.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo rustc -j 1 -p station-3d --lib --profile test -- -C codegen-units=64` then newest `station_3d-*.exe unload_backdrop_purges_shop_interior -- --test-threads=1`
Expected: FAIL (12 `ShopInteriorMaterial`s remain).

- [ ] **Step 3: Implement all 4 3D fixes**

Implement `ManualChibiTransform`, `is_outside_layout`, Countryside spawn ordering, and the 3 asset purges (`ShopInteriorMaterial`, `invalidate_headshots(&mut images)`, `temp_boost_mats`). Update any `invalidate_headshots` call sites in `crates/station-app/src/`.

- [ ] **Step 4: Run `station-3d` & `station-app` tests**

Check `FreeSwap_MB >= 2048`, then run sequentially:
- `cargo rustc -j 1 -p station-3d --lib --profile test -- -C codegen-units=64` + newest `station_3d-*.exe --test-threads=1`
- `cargo test -j 1 -p station-app --bin agents-station -- --test-threads=1`
Expected: ALL PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/station-3d/src/people.rs crates/station-3d/src/camera.rs crates/station-3d/src/life_systems/drill_lift.rs crates/station-3d/src/life_systems/workflow_life.rs crates/station-3d/src/cast/meals_breaks.rs crates/station-3d/src/cast/street_outings.rs
git commit -m "fix(3d): stop chibi transform fights and fix Pro/HQ indoor return pathing"

git add crates/station-3d/src/lib.rs crates/station-3d/src/backdrops.rs crates/station-3d/src/portraits.rs crates/station-3d/src/street/country_beach.rs crates/station-app/src/
git commit -m "fix(3d): spawn countryside chibis on boot and purge leaked backdrop, headshot, and outline materials"
```

---

### Task 14: Close Settings Hydration, Rebuild & Tray Poller Gaps (Audit #14)

**Files:**
- Modify: `crates/station-3d/src/lib.rs:485-530` (`OfficeWorldPlugin.chibi_look`)
- Modify: `crates/station-app/src/main.rs:525-545, 615-635, 930-972`
- Modify: `crates/station-app/src/bridge/actions_office.rs:95-103`
- Modify: `crates/station-app/src/bridge/actions_sys_accounts.rs:708-728`
- Modify: `crates/station-app/src/bridge/parse.rs:1852-1887`
- Test: `crates/station-app/src/main.rs` (`mod tests`), `crates/station-app/src/bridge/tests_b.rs`

**Interfaces:**
- Produces:
  - `OfficeWorldPlugin` adds `pub chibi_look: ChibiLook` (passed from `main.rs:526`).
  - `ToggleNight(night)` updates `ui.time_mode_override = Some(night)` AND persists `"timeMode"` (`"night"` / `"day"`) alongside `"night"`.
  - `sync_camera_rig_prefs_system` also syncs `fire_drill.enabled = ui.quarterly_drill_on` so 3D rebuilds never silently re-enable quarterly drill.
  - `station-tray-panel-poller` queries `/api/live` (not `/api/panel`, so it doesn't refresh `bar_last_seen_ms`), checks `PrefsStore::load(&data_dir).get("notifyPerm")` (`!= Some(false)`), and skips balloons when GUI worker is alive and focused.
  - `InProcess ToggleLan` respects `app_state.lan_fixed` and `build_in_process_phone_status` reads `app_state.lan_is_on()`.

- [ ] **Step 1: Write the failing tests**

In `crates/station-app/src/main.rs` (`mod tests`):
- `toggle_night_updates_time_mode_so_restart_preserves_night`: save `timeMode: "day"`, apply `ToggleNight(true)`, re-hydrate from disk -> assert `ui.night == true`.
- `fire_drill_disabled_persists_after_sync_system_post_rebuild`: set `ui.quarterly_drill_on = false`, reset `FireDrillState::default()`, run `sync_camera_rig_prefs_system` -> assert `!fire_drill.enabled`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -j 1 -p station-app --bin agents-station toggle_night_updates_time_mode -- --test-threads=1`
Expected: FAIL.

- [ ] **Step 3: Implement the 5 settings/tray fixes**

Apply exact edits in `station-3d/src/lib.rs`, `station-app/src/main.rs`, `actions_office.rs`, `actions_sys_accounts.rs`, and `parse.rs`. (Update any other `OfficeWorldPlugin { ... }` struct literals found via grep.)

- [ ] **Step 4: Run tests**

Run: `cargo rustc -j 1 -p station-3d --lib --profile test -- -C codegen-units=64` + newest `station_3d-*.exe --test-threads=1`
Run: `cargo test -j 1 -p station-app --bin agents-station -- --test-threads=1`
Expected: ALL PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/station-3d/src/lib.rs crates/station-app/src/main.rs crates/station-app/src/bridge/actions_office.rs crates/station-app/src/bridge/actions_sys_accounts.rs crates/station-app/src/bridge/parse.rs crates/station-app/src/bridge/tests_b.rs
git commit -m "fix(app): persist ToggleNight/ChibiLook/quarterlyDrill across rebuilds and gate tray poller"
```

---

### Task 15: Unblock Tokio Workers, Fix `sync_lan`/`TunnelManager` Races & Fix `/phone` + `/panel` Over Tunnel (Audit #16)

**Files:**
- Modify: `crates/station-core/src/http/api.rs:690-705, 870-885, 955-968`
- Modify: `crates/station-core/src/http/hooks.rs:570-585, 675-690`
- Modify: `crates/station-core/src/state/git.rs:15-60`
- Modify: `crates/station-core/src/http/mod.rs:80-110, 241-306, 392-403`
- Modify: `crates/station-core/src/store/tunnel.rs:515-530`
- Modify: `crates/station-core/src/http/phone.rs:30-95, 905-925, 980-1005`
- Test: `crates/station-core/src/http/mod.rs`, `phone.rs`, `state/git.rs`, `store/tunnel.rs` (`mod tests`)

**Interfaces:**
- Produces:
  - `TUNNEL_POST_ALLOWLIST` includes `"/api/tasks/stop"`.
  - `AppState` adds `lan_gen: AtomicU64`; `sync_lan` checks generation before inserting bound listener (shutting down the stale listener if generation changed).
  - `TunnelManager` revoke auto-restart checks `guard.generation == my_gen` after sleep and caps consecutive revoke restarts at `3` with exponential backoff (`2s`, `4s`, `8s`).
  - `get_sys` (`scan_cleanups`), `get_vault?q=`, `post_undo`, and `idle_seconds()` run inside `tokio::task::spawn_blocking`.
  - `state/git.rs` drops lock before spawning `git` with a 3s timeout, caps caches at `256` entries, and does not permanently cache empty strings on error.
  - `phone.rs`: `get_panel_html` attaches QR cookie (`maybe_attach_qr_cookie`) and `PANEL_HTML_TEMPLATE` uses `withKey('/api/panel')` + `withKey('/stream')`; `startLongPoll` calls `loadChat()` when any event has `ev.k === 'chat'`; `render_phone_html` drops `office` lock before locking `prefs`.

- [ ] **Step 1: Write the failing tests**

1. `tunnel_allowlist_permits_post_tasks_stop`: send `POST /api/tasks/stop` with `ViaTunnel(true)` -> assert status is NOT `403` from middleware.
2. `panel_html_with_qr_key_attaches_session_cookie`: `GET /panel?k=<token>` returns `Set-Cookie`.
3. `phone_long_poll_triggers_load_chat_on_chat_event`: assert `PHONE_HTML_TEMPLATE` checks `k === 'chat'` in `startLongPoll`.
4. `tunnel_revoked_does_not_restart_after_explicit_stop`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -j 1 -p station-core --lib tunnel_allowlist_permits_post_tasks_stop -- --test-threads=1`
Expected: FAIL (`403 Forbidden`).

- [ ] **Step 3: Implement all non-blocking, race, and phone/tunnel fixes**

Apply each edit cleanly across `api.rs`, `hooks.rs`, `git.rs`, `http/mod.rs`, `tunnel.rs`, and `phone.rs`.

- [ ] **Step 4: Run `station-core` test suite**

Run: `cargo test -j 1 -p station-core --lib -- --test-threads=1`
Expected: ALL PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/station-core/src/http/api.rs crates/station-core/src/http/hooks.rs crates/station-core/src/state/git.rs
git commit -m "fix(core): offload blocking fs/git/vault calls off tokio workers"

git add crates/station-core/src/http/mod.rs crates/station-core/src/store/tunnel.rs crates/station-core/src/http/phone.rs
git commit -m "fix(core): guard sync_lan/tunnel races, allow /api/tasks/stop on tunnel, and fix /panel?k= auth"
```

---

## Wave 3 — Parity, Hardening, Polish & Lean Cleanup (Tasks 16–20)

### Task 16: Fix `station-core` Parity Gaps & `station-launcher` Windows Edge Cases (Audit #17)

**Files:**
- Modify: `crates/station-core/src/store/claude_accounts.rs` (`pub fn active_dir(&self) -> Option<PathBuf>`)
- Modify: `crates/station-core/src/http/api.rs:1020-1075, 1380-1395, 2035-2048`
- Modify: `crates/station-core/src/system.rs:1312-1326`
- Modify: `crates/station-core/src/store/codex_accounts.rs:464-470`
- Modify: `crates/station-core/src/state/auto_resume.rs:6-15`
- Modify: `crates/station-launcher/src/lib.rs:45-97, 158-245, 355-372`
- Modify: `crates/station-launcher/src/detect_win32.rs:115-158`
- Modify: `crates/station-launcher/src/focus_launch.rs:180-200`
- Modify: `crates/station-launcher/src/catalog.rs:80-92`
- Test: unit tests in `station-core` and `station-launcher`

**Interfaces:**
- Produces:
  - `ClaudeAccounts::active_dir(&self) -> Option<PathBuf>` used by `post_tasks`.
  - `get_panel` serializes `perms` via `office.perm_wire_json(p)` instead of raw `PendingPerm`.
  - `system.rs:action_with_sids("kill")` accepts targets in `snap.orphans` (`leak:*` / `hot:*`).
  - `codex_accounts` uses collision-free `n = 1..` slug loop (`codex-{n}`).
  - `auto_resume::valid_uuid_sid` strips optional `codex:`/`opencode:`/`antigravity:` prefix and accepts safe non-empty IDs.
  - `post_tenure` reads `farewellDays` from `prefs` (default `30`) and computes `live` from `office.sessions`.
  - `HarnessService` stores `data_dir: Option<PathBuf>`, passes it to `install_agent_hooks_with_data_dir`, computes `detect_builtin_harnesses()` outside `catalog` mutex, scans both even (`&bytes[..]`) and odd (`&bytes[1..]`) UTF-16LE offsets in `extract_lnk_target_exe_name`, trims/validates custom `label`/`hook_agent`, normalizes `id` case in `remove_custom`, matches `{prefix_low}_` in `resolve_msix_app_id`, and passes parent dir as `lpDirectory` in `ShellExecuteW`.

- [ ] **Step 1: Write the failing tests**

1. `system_kill_accepts_orphan_leak_and_hot_targets` (`station-core`).
2. `codex_accounts_add_after_delete_does_not_collide_slug` (`station-core`).
3. `auto_resume_accepts_prefixed_codex_and_opencode_sids` (`station-core`).
4. `extract_lnk_target_finds_odd_offset_utf16le_exe` & `remove_custom_is_case_insensitive` (`station-launcher`).

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -j 1 -p station-core --lib codex_accounts_add_after_delete -- --test-threads=1`
Run: `cargo test -j 1 -p station-launcher --lib extract_lnk_target_finds_odd_offset -- --test-threads=1`
Expected: FAIL.

- [ ] **Step 3: Implement `station-core` and `station-launcher` fixes**

Apply each scoped edit per the Interfaces block above.

- [ ] **Step 4: Run tests per crate**

Run: `cargo test -j 1 -p station-core --lib -- --test-threads=1`
Run: `cargo test -j 1 -p station-launcher --lib -- --test-threads=1`
Expected: ALL PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/station-core/src/store/claude_accounts.rs crates/station-core/src/http/api.rs crates/station-core/src/system.rs crates/station-core/src/store/codex_accounts.rs crates/station-core/src/state/auto_resume.rs
git commit -m "fix(core): wire active_dir, orphan kill targets, unique codex slugs, and multi-agent auto-resume"

git add crates/station-launcher/src/lib.rs crates/station-launcher/src/detect_win32.rs crates/station-launcher/src/focus_launch.rs crates/station-launcher/src/catalog.rs
git commit -m "fix(launcher): preserve data_dir on auto-hook, scan odd-offset lnk, and set ShellExecuteW cwd"
```

---

### Task 17: Low-Severity Security Hardening (Audit #19)

**Files:**
- Modify: `crates/station-core/src/auth.rs:141-155`
- Modify: `crates/station-core/src/store/vsix.rs:251-278`
- Modify: `crates/station-core/src/store/images.rs:170-190`
- Test: `crates/station-core/src/auth.rs`, `store/images.rs` (`mod tests`)

**Interfaces:**
- Produces:
  - `AuthStore::current_pin()` checks `if !pin_weak(trimmed)` when loading `data/pin`, auto-regenerating legacy weak PINs.
  - `install_vsix_via_cli` writes the `.vsix` inside an isolated random subdirectory of `std::env::temp_dir()` (`0o700` on Unix, removed on drop via an RAII guard) instead of a predictable filename directly in `std::env::temp_dir()`.
  - `ImageStore::save_bytes` validates `!has_any_symlink(&self.dir)` and `!has_any_symlink(&target)` BEFORE writing via `crate::atomic::write_bytes_atomic`.

- [ ] **Step 1: Write the failing test**

In `crates/station-core/src/auth.rs`: `current_pin_regenerates_persisted_weak_pin` writing `"123456"` to `pin_file` and asserting `store.current_pin() != "123456"` and `!pin_weak(&pin)`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -j 1 -p station-core --lib current_pin_regenerates_persisted_weak_pin -- --test-threads=1`
Expected: FAIL (returns `"123456"`).

- [ ] **Step 3: Implement the 3 hardening edits**

1. `auth.rs:144`: change `if is_valid_pin_format(trimmed)` to `if !pin_weak(trimmed)`.
2. `vsix.rs:251-276`: create a unique subdirectory `std::env::temp_dir().join(format!("agents-station-vsix-{}-{}", std::process::id(), rand::random::<u64>()))` via `std::fs::DirBuilder::new()` (`.mode(0o700)` on `#[cfg(unix)]`, `.create(&tmp_dir)?` — fails if pre-existing, zero new `[dependencies]` needed) with a tiny RAII `Drop` guard that calls `std::fs::remove_dir_all`, and write `tmp_dir.join("agents-station-panel.vsix")`.
3. `images.rs:175-185`: check `has_any_symlink(&self.dir)` and `symlink_metadata(&target)` before calling `crate::atomic::write_bytes_atomic(&target, bytes)`.

- [ ] **Step 4: Run tests**

Run: `cargo test -j 1 -p station-core --lib auth::tests -- --test-threads=1`
Run: `cargo test -j 1 -p station-core --lib store::images::tests -- --test-threads=1`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/station-core/src/auth.rs crates/station-core/src/store/vsix.rs crates/station-core/src/store/images.rs
git commit -m "fix(core): reject persisted weak pin, isolate vsix temp dir, and atomic-write images"
```

---

### Task 18: 3D, Canvas2D, AdaptiveFPS & Feed Watermark Polish (Audit #20)

**Files:**
- Modify: `crates/station-3d/src/life_systems/workflow_life.rs:1118-1135, 1206-1230`
- Modify: `crates/station-3d/src/camera.rs:1543-1548, 1715-1736`
- Modify: `crates/station-3d/src/street/scenes_a.rs:771-796, 828-846`
- Modify: `crates/station-3d/src/street/scenes_b.rs:1472-1486`
- Modify: `crates/station-canvas2d/src/tv_games.rs:3027-3104`
- Modify: `crates/station-app/src/fps.rs:213-220`
- Modify: `crates/station-app/src/bridge/mod.rs` & `sync.rs:1053-1098`
- Test: unit tests in `station-3d`, `station-canvas2d`, `station-app`

**Interfaces:**
- Produces:
  - Cozy trophy figurine is a child entity of `TrophyCabinetSlot` (so `q_fig_mesh` mutates its mesh on unlock).
  - Photostrip rescan hides all quads and clears `mat.base_color_texture = None` when `loaded == 0`.
  - FP elevator lock checks `matches!(ls.phase, LiftServicePhase::Work | LiftServicePhase::Wrap)`.
  - FP TV game switching uses `KeyCode::BracketLeft` / `KeyCode::BracketRight` (or `KeyQ`/`KeyE`), leaving `ArrowLeft`/`ArrowRight` strictly for steering.
  - City SFX (`play_pock`, `play_beep`, CSGT whistle) gated on non-empty City vignette entity queries.
  - `TvGamesSim::draw_title` centers/fills against `TV_W` (`384`) and `TV_H` (`216`).
  - `fps.rs:213` computes `fps_state.actors_walking = walkers.iter().any(|w| w.is_walking());` unconditionally, and sets `fps_state.replay_or_clip = replay.is_some_and(|r| r.active && r.playing) || ui.is_some_and(|u| u.timelapse_recording)`.
  - `LiveServerBridge.feed_watermark_seeded: bool` records initial watermark without replaying historical feed events into 3D/toasts.

- [ ] **Step 1: Write the failing tests**

1. `cozy_trophy_unlock_updates_figurine_mesh` (`station-3d`).
2. `tv_title_fills_full_384x216_canvas` (`station-canvas2d`: check non-black pixels at `x = 300, y = 180`).
3. `adaptive_fps_clears_actors_walking_when_no_walkers_and_boosts_timelapse` (`station-app`).

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -j 1 -p station-canvas2d --lib tv_title_fills_full_384x216 -- --test-threads=1`
Expected: FAIL (pixel at `(300, 180)` is black).

- [ ] **Step 3: Implement all 7 polish fixes**

Apply each change per the Interfaces block above.

- [ ] **Step 4: Run tests per crate**

Run sequentially:
- `cargo test -j 1 -p station-canvas2d --lib -- --test-threads=1`
- `cargo rustc -j 1 -p station-3d --lib --profile test -- -C codegen-units=64` + newest `station_3d-*.exe --test-threads=1`
- `cargo test -j 1 -p station-app --bin agents-station -- --test-threads=1`
Expected: ALL PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/station-canvas2d/src/tv_games.rs
git commit -m "fix(canvas2d): render tv title screen across full 384x216 framebuffer"

git add crates/station-3d/src/life_systems/workflow_life.rs crates/station-3d/src/camera.rs crates/station-3d/src/street/scenes_a.rs crates/station-3d/src/street/scenes_b.rs
git commit -m "fix(3d): fix cozy trophy mesh, fp elevator/tv controls, photostrip clear, and city sfx guard"

git add crates/station-app/src/fps.rs crates/station-app/src/bridge/mod.rs crates/station-app/src/bridge/sync.rs
git commit -m "fix(app): reset idle walking fps, boost timelapse fps, and seed initial feed watermark"
```

---

### Task 19: Clean Unused Dependencies, Dead Code, `vi.json` Placeholders, Scripts & Docs Drift (Audit #18)

**Files:**
- Modify: `Cargo.toml:44`
- Modify: `crates/station-canvas2d/Cargo.toml:13-20`
- Modify: `crates/station-core/Cargo.toml:26-31`
- Modify: `crates/station-ui/Cargo.toml:19-20`
- Modify: `crates/station-ui/src/shell/topbar.rs:1664-1715` (remove dead `draw_launcher_inline`)
- Modify: `crates/station-core/src/http/api.rs:296`, `crates/station-core/src/store/antigravity_runs.rs:215` (call `read_codex_history_verified` where appropriate)
- Modify: `assets/i18n/vi.json` (`drawer.date` -> `"{d}/{mon}"`)
- Modify: `scripts/run-oracle-contract-tests.mjs:14-16, 275, 358, 411`
- Modify: `README.md:10`, `PARITY_LEDGER.md:12, 149, 165, 221`, `docs/certification/2026-11-28-my-office-100pct-multi-agent-cert.md:19-20, 50`

**Interfaces:**
- Produces:
  - `station-canvas2d/Cargo.toml` drops `serde`, `station-core`, and `[dev-dependencies] tempfile`.
  - `station-core/Cargo.toml` moves `tower.workspace = true` to `[dev-dependencies]`.
  - `station-ui/Cargo.toml` makes `woff2-patched = { version = "0.4", optional = true }`, adds `[features] woff2-tool = ["dep:woff2-patched"]`, and adds `[[bin]] name = "woff2_to_ttf" required-features = ["woff2-tool"]`.
  - Root `Cargo.toml` narrows `tokio` features from `["full"]` to `["io-util", "macros", "net", "process", "rt-multi-thread", "signal", "sync", "time"]`.
  - Docs match actual code: Cozy `9` desks (3×3), `9` `StaffRole`s, `10` walk-in shops, TV `384×216` / Arcade `96×72`, Cleaner `18:30–20:15`, 3 compiled JSON locale bundles.

- [ ] **Step 1: Verify zero remaining uses of removed symbols/deps**

Grep across `crates/station-canvas2d/` for `serde::`, `station_core`, `tempfile`, and across `crates/` for `draw_launcher_inline`. Expected: 0 hits.

- [ ] **Step 2: Apply Cargo dependency & dead-code cleanups**

Update `Cargo.toml`, `crates/station-canvas2d/Cargo.toml`, `crates/station-core/Cargo.toml`, `crates/station-ui/Cargo.toml`, delete `draw_launcher_inline` in `topbar.rs`, and wire `read_codex_history_verified(path, &crate::config::home_dir().join(".codex"), sid.strip_prefix("codex:"), limit)` in `api.rs:296`.

- [ ] **Step 3: Apply i18n, script, and doc sync edits**

Fix `drawer.date` in `assets/i18n/vi.json`, replace hardcoded `D:/mystation/...` paths with `path.resolve(import.meta.dirname, ...)` in `scripts/run-oracle-contract-tests.mjs`, and sync factual counts in `README.md`, `PARITY_LEDGER.md`, and certification doc.

- [ ] **Step 4: Verify all affected crates compile & pass tests sequentially**

Run sequentially (`-j 1`):
- `cargo test -j 1 -p station-core --lib -- --test-threads=1`
- `cargo test -j 1 -p station-canvas2d --lib -- --test-threads=1`
- `cargo test -j 1 -p station-ui --lib -- --test-threads=1`
Expected: ALL PASS with zero new warnings.

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml crates/station-canvas2d/Cargo.toml crates/station-core/Cargo.toml crates/station-ui/Cargo.toml
git commit -m "chore(deps): prune unused deps, move tower to dev-deps, and gate woff2-patched"

git add crates/station-ui/src/shell/topbar.rs crates/station-core/src/http/api.rs assets/i18n/vi.json scripts/run-oracle-contract-tests.mjs README.md PARITY_LEDGER.md docs/certification/2026-11-28-my-office-100pct-multi-agent-cert.md
git commit -m "chore: remove dead draw_launcher_inline, align vi drawer.date, and sync docs/scripts"
```

---

### Task 20: Final 6-Crate Sequential Verification Gate & Certification Update

**Files:**
- Modify: `docs/certification/2026-11-28-my-office-100pct-multi-agent-cert.md`

**Interfaces:**
- Consumes: All completed Wave 1 (or Waves 1–3) commits.
- Produces: Fresh verified test counts recorded in Section 6 of the certification log, clean `git status`, zero failing tests.

- [ ] **Step 1: Check Windows memory/swap headroom**

Run: `powershell -Command "Get-CimInstance Win32_OperatingSystem | Select-Object @{n='FreeRAM_MB';e={[int]($_.FreePhysicalMemory/1024)}}, @{n='FreeSwap_MB';e={[int]($_.FreeSpaceInPagingFiles/1024)}}"`
Expected: `FreeSwap_MB >= 2048`.

- [ ] **Step 2: Run all 6 crate test suites sequentially (`-j 1`, `--test-threads=1`)**

1. `cargo test -j 1 -p station-core --lib -- --test-threads=1`
2. `cargo test -j 1 -p station-launcher --lib -- --test-threads=1`
3. `cargo test -j 1 -p station-canvas2d --lib -- --test-threads=1`
4. `cargo check -j 1 -p station-3d --lib`
5. `cargo rustc -j 1 -p station-3d --lib --profile test -- -C codegen-units=64` then run newest `D:/mystation/cargo-target/debug/deps/station_3d-*.exe --test-threads=1`
6. `cargo test -j 1 -p station-ui --lib -- --test-threads=1`
7. `cargo test -j 1 -p station-app --bin agents-station -- --test-threads=1`
8. `cargo test -j 1 -p station-app --test capture_smoke -- --test-threads=1`
Expected: `0 failed` across all 8 runs.

- [ ] **Step 3: Record exact passing counts and commit hash in certification doc**

Append `## 6. Post-Audit Wave Remediation Gate (2026-12-01)` to `docs/certification/2026-11-28-my-office-100pct-multi-agent-cert.md` listing exact waves completed, exact pass counts per crate + `capture_smoke`, and commit range.

- [ ] **Step 4: Verify clean git state & commit**

```bash
git add docs/certification/2026-11-28-my-office-100pct-multi-agent-cert.md
git commit -m "docs(cert): record fresh 6-crate and capture_smoke gate after remediation"
git status --short -b
```
Expected: Clean working tree.
