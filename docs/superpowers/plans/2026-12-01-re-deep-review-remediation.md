# Re-Deep-Review Remediation Implementation Plan

> **For agentic workers:** Use superpowers:executing-plans task by task, with dispatching-parallel-agents for independent file ownership. Only the coordinator runs Cargo and commits.

**Goal:** Close all eleven Must-Fix findings and three accompanying Should-Fix items, then replace the v0.1.0 package and refresh certification §8.

**Architecture:** Preserve the existing core HTTP, auth, task, and desktop bridge ownership. Normalize permission inputs before policy checks; serialize persistent task metadata; propagate desktop failures through existing toast/cancellation channels.

**Tech Stack:** Rust, Tokio/Axum, Bevy, Win32, Media Foundation, PowerShell.

**Spec:** User's 2026-12-01 Re-Deep-Review request (findings 1–11, Should-Fix, release gates).

## Global Constraints

- Windows, 7.32 GB RAM. Never run Cargo workspace commands or concurrent Cargo processes.
- Every Cargo invocation uses `CARGO_TARGET_DIR=D:/mystation/cargo-target`, `-j 1`; test runners use `--test-threads=1`.
- station-3d: `cargo check -j 1 -p station-3d --lib`, then `cargo rustc -j 1 -p station-3d --lib --profile test -- -C codegen-units=64`, then direct test binary.
- Work on requested main branch; independent concern commits include regression tests. Do not push or tag during this task.
- No new dependencies, unrelated changes, or leftover untracked scratch files.

## Review Focus

- Null aliases and multi-path changes must not bypass remote danger policy.
- PIN changes must invalidate persisted old pairing credentials; QR navigation must remove token queries.
- Failed tool/spawn attempts must not create undo or task bookkeeping for another operation.
- Win32 callbacks must not retain mutable controller references across IPC.
- Media/HTTP failures must stop work and report an accurate failure, including finalization failures.

## Tasks and checks

For each code task: trace callers and invariants, add a regression test, demonstrate its failure where practical, implement the narrow fix, run its focused test, review the diff, commit independently.

- [x] 1. Permission normalization and danger policy: `agent_events.rs`, `shared/danger.rs`, `store/agent_rpc.rs`, `http/hooks.rs`, `http/api.rs`, `state/overlap.rs`. Tests: Codex aliases/nulls, MultiEdit .env, RPC command arrays/parsedCmd/changes maps/grantRoot null, drive-relative sensitive files.
- [x] 2. Pairing rotation and QR redirect: `auth.rs`, `http/guard.rs`, `http/phone.rs`. Tests: old tokens return 401 after set/regenerate PIN; clean redirect carries cookie.
- [x] 3. CLI discovery: `store/cli_command.rs`. Test relative PATH and APPDATA candidates ignored.
- [x] 4. Hook loop ordering: `http/hooks.rs`. Test denied new Write absent from undo plan.
- [x] 5. Malformed hook settings: `hooks_cli.rs`. Tests Claude/Codex/Zcode object/null hook arrays return errors without panic or writes.
- [x] 6. Port-independent Antigravity ownership: `hooks_cli.rs`. Test install 4310, upgrade 4311, uninstall old/new ports while preserving unrelated hooks.
- [x] 7. Task bookkeeping: `state/tasks.rs`. Tests completion metadata preserves independent tasks and failed spawn removes only its own rate-limit reservation.
- [x] 8. Tray lifecycle/language/IPC: `tray.rs`, `main.rs`. Tests minimized/closed worker clearing and language argument forwarding.
- [x] 9. Parent HTTP startup: `main.rs`. Tests Started/AttachedExternal/BindFailed decisions; failure exits tray parent.
- [x] 10. Capture failure cleanup: `bridge/capture_media.rs`. Tests encoder failure cancels, deletes incomplete output, emits error; pending capture honors cancellation.
- [x] 11. Bridge parity: `bridge/remote.rs`, `bridge/actions_chat_tasks.rs`. Tests remote status/JSON errors, prompt spawn/resume/config/card/permission wiring, busy/idle steering guards and audit.
- [x] 12. Should-Fix: quick-task authorization (`http/api.rs`), effective LAN and no proxy (`commands.rs`), empty-only hook fallback (`hook_client.rs`); focused regression coverage.
- [x] 13. Sequential full gates: core, launcher, canvas2d, 3d constrained procedure, ui, app bin, capture_smoke. Record counts and zero failures.
- [x] 14. Release build/package: replace staged exe, recreate zip and SHA256SUMS; standalone version/help/doctor/smoke/missing-assets from TEMP; update certification §8 and commit docs.

## Evidence

Initial state: clean `main`, HEAD `cfa06e8`, no `.codegraph` directory. Progress and verification results will be recorded here before final certification.

- Core baseline regression run: 310 passed / 23 failed; final core gate: 335 passed / 0 failed / 0 ignored.
- Desktop regression run: 64 passed / 6 failed (bridge filter); initial complete desktop GREEN: 114 passed / 0 failed / 0 ignored. Final toast refinement gate also passed 114/114.
- Independent review found and closed real Codex `fileChanges` / `move_path` variants, and suppressed unsolicited success toasts for presence/preferences. Both scoped re-reviews passed.
- All Cargo invocations remain serial; `rtk proxy cargo` preserves the exact test-runner arguments after an early filtered RTK wrapper run was excluded from evidence.

Final evidence: launcher 15/15, canvas2d 28/28, constrained 3d 194/194, UI 103/103, integration smoke 2/2; all 789 unit + 2 smoke tests passed with zero failed/ignored/filtered tests. Release build and all five standalone checks passed; final package hashes and concern commits are recorded in certification §8.
