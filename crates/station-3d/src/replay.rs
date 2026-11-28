//! Replay timeline scrubber & world-state seeker (`replay.js` + `timeline.js`):
//! Fast-forwards or rewinds deterministic world snapshots (`ReplayWorldSnapshot`) at any
//! timestamp, skips quiet stretches longer than `speed * 3000 ms`, builds per-session timeline
//! spans, and restores live state cleanly on exit.

use bevy::prelude::*;
use chrono::{DateTime, Local, NaiveTime, TimeZone};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Oracle replay playback speed presets (`replay.js`: `10x | 30x | 60x | 120x`).
pub const REPLAY_SPEEDS: [f32; 4] = [10.0, 30.0, 60.0, 120.0];
/// Character walking/animation speed multiplier while scrubbing history (`replay.js`: `REPLAY_MOTION = 2`).
pub const REPLAY_MOTION: f32 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayRangeKind {
    Today,
    Yesterday,
}

/// Computes `[start_ms, end_ms]` snapped strictly to local `00:00:00` midnight (`replay.js`).
pub fn local_midnight_range(kind: ReplayRangeKind, now: DateTime<Local>) -> (u64, u64) {
    let today_date = now.date_naive();
    let midnight = NaiveTime::from_hms_opt(0, 0, 0).expect("valid midnight");
    let today_start = Local
        .from_local_datetime(&today_date.and_time(midnight))
        .earliest()
        .unwrap_or(now);
    let now_ms = now.timestamp_millis().max(0) as u64;
    let today_ms = today_start.timestamp_millis().max(0) as u64;
    match kind {
        ReplayRangeKind::Today => (today_ms, now_ms.max(today_ms)),
        ReplayRangeKind::Yesterday => {
            let yday_date = today_date.pred_opt().unwrap_or(today_date);
            let yday_start = Local
                .from_local_datetime(&yday_date.and_time(midnight))
                .earliest()
                .unwrap_or(today_start);
            let yday_ms = yday_start.timestamp_millis().max(0) as u64;
            (yday_ms, today_ms.max(yday_ms))
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReplayHeatBin {
    pub intensity: f32,
    pub color_hex: &'static str,
    pub count: usize,
    pub has_fail: bool,
    pub has_deploy: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplayEvent {
    pub ts: u64,
    pub session_id: String,
    pub kind: String,
    pub summary: String,
    #[serde(default)]
    pub agent: String,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub tool: String,
    #[serde(default)]
    pub desk: Option<usize>,
    #[serde(default)]
    pub event_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplaySessionSnap {
    pub id: String,
    #[serde(default)]
    pub agent: String,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub tool: Option<String>,
    #[serde(default)]
    pub last_summary: String,
    #[serde(default)]
    pub desk: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReplayWorldSnapshot {
    pub cursor_ms: u64,
    pub visible_events: usize,
    pub sessions: Vec<ReplaySessionSnap>,
    pub commits: usize,
    pub pushes: usize,
    pub fails: usize,
    pub incident_active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineSpan {
    pub session_id: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub kind: String,
    pub label: String,
}

#[derive(Resource, Debug, Clone)]
pub struct ReplayState {
    pub active: bool,
    pub playing: bool,
    pub speed: f32,
    pub start_ms: u64,
    pub end_ms: u64,
    pub cursor_ms: u64,
    pub events: Vec<ReplayEvent>,
    pub snapshot: ReplayWorldSnapshot,
    pub needs_live_restore: bool,
}

impl Default for ReplayState {
    fn default() -> Self {
        Self {
            active: false,
            playing: false,
            speed: REPLAY_SPEEDS[0],
            start_ms: 0,
            end_ms: 0,
            cursor_ms: 0,
            events: Vec::new(),
            snapshot: ReplayWorldSnapshot::default(),
            needs_live_restore: false,
        }
    }
}

impl ReplayState {
    pub fn load_events(&mut self, mut events: Vec<ReplayEvent>) {
        events.sort_by_key(|e| e.ts);
        self.start_ms = events.first().map(|e| e.ts).unwrap_or(0);
        self.end_ms = events.last().map(|e| e.ts).unwrap_or(self.start_ms);
        self.cursor_ms = self.start_ms;
        self.events = events;
        self.active = !self.events.is_empty();
        self.needs_live_restore = false;
        self.snapshot = self.compute_snapshot_at(self.cursor_ms);
    }

    pub fn step(&mut self, dt_secs: f32) {
        if !self.active || !self.playing || self.end_ms <= self.start_ms {
            return;
        }
        let speed = self.speed.max(0.25);
        // Skip quiet stretches longer than `speed * 3000 ms` (`replay.js:81`)
        if let Some(next_ev) = self.events.iter().find(|e| e.ts > self.cursor_ms) {
            let quiet_threshold = (speed * 3000.0) as u64;
            if next_ev.ts.saturating_sub(self.cursor_ms) > quiet_threshold {
                let lead = (speed * 500.0) as u64;
                self.cursor_ms = next_ev.ts.saturating_sub(lead).max(self.cursor_ms);
            }
        }
        let advance = (dt_secs.max(0.0) * speed * 1000.0) as u64;
        self.cursor_ms = self.cursor_ms.saturating_add(advance).min(self.end_ms);
        if self.cursor_ms >= self.end_ms {
            self.playing = false;
        }
        self.snapshot = self.compute_snapshot_at(self.cursor_ms);
    }

    pub fn scrub(&mut self, fraction: f32) {
        let f = fraction.clamp(0.0, 1.0);
        let span = self.end_ms.saturating_sub(self.start_ms);
        let target = self.start_ms + (span as f32 * f).round() as u64;
        self.seek_to(target);
    }

    pub fn visible_count(&self) -> usize {
        self.events.iter().filter(|e| e.ts <= self.cursor_ms).count()
    }

    /// Deterministically rebuilds the office world state at `target_ms` (forward or rewind).
    pub fn seek_to(&mut self, target_ms: u64) -> ReplayWorldSnapshot {
        self.cursor_ms = target_ms.clamp(self.start_ms, self.end_ms.max(self.start_ms));
        self.snapshot = self.compute_snapshot_at(self.cursor_ms);
        self.snapshot.clone()
    }

    /// Exits replay mode cleanly and flags live-state restoration for the bridge.
    pub fn restore_live(&mut self) {
        self.active = false;
        self.playing = false;
        self.snapshot = ReplayWorldSnapshot::default();
        self.needs_live_restore = true;
    }

    /// Builds per-session activity spans across the loaded replay window (`timeline.js`).
    pub fn build_timeline_spans(&self) -> Vec<TimelineSpan> {
        let mut by_sess: BTreeMap<&str, Vec<&ReplayEvent>> = BTreeMap::new();
        for ev in &self.events {
            if !ev.session_id.is_empty() {
                by_sess.entry(ev.session_id.as_str()).or_default().push(ev);
            }
        }
        let mut spans = Vec::new();
        for (sid, evs) in by_sess {
            for (idx, ev) in evs.iter().enumerate() {
                let end_ms = evs
                    .get(idx + 1)
                    .map(|n| n.ts)
                    .unwrap_or(self.end_ms.max(ev.ts + 1_000));
                let kind = if !ev.event_type.is_empty() {
                    ev.event_type.clone()
                } else {
                    ev.kind.clone()
                };
                spans.push(TimelineSpan {
                    session_id: sid.to_owned(),
                    start_ms: ev.ts,
                    end_ms: end_ms.max(ev.ts + 1),
                    kind,
                    label: ev.summary.clone(),
                });
            }
        }
        spans
    }

    /// Builds `sqrt`-scaled activity heatmap buckets with `#FF5A5A` (`fail`) and `#FFD166` (`deploy`) highlights.
    pub fn build_heatmap_buckets(&self, bins: usize) -> Vec<ReplayHeatBin> {
        let bins = bins.max(1);
        let mut counts = vec![0usize; bins];
        let mut fails = vec![false; bins];
        let mut deploys = vec![false; bins];
        let span = self.end_ms.saturating_sub(self.start_ms).max(1);
        for ev in &self.events {
            let rel = ev.ts.saturating_sub(self.start_ms);
            let idx = ((rel as f64 / span as f64) * bins as f64)
                .floor()
                .clamp(0.0, (bins - 1) as f64) as usize;
            counts[idx] += 1;
            let ty = if ev.event_type.is_empty() {
                ev.kind.as_str()
            } else {
                ev.event_type.as_str()
            };
            if ty == "fail" || ty == "testfail" {
                fails[idx] = true;
            }
            if ty == "deploy" || ty == "release" {
                deploys[idx] = true;
            }
        }
        let max_c = counts.iter().copied().max().unwrap_or(1).max(1) as f32;
        (0..bins)
            .map(|i| {
                let intensity = (counts[i] as f32 / max_c).sqrt();
                let color_hex = if fails[i] {
                    "#FF5A5A"
                } else if deploys[i] {
                    "#FFD166"
                } else {
                    "#6BA4F8"
                };
                ReplayHeatBin {
                    intensity,
                    color_hex,
                    count: counts[i],
                    has_fail: fails[i],
                    has_deploy: deploys[i],
                }
            })
            .collect()
    }

    fn compute_snapshot_at(&self, target_ms: u64) -> ReplayWorldSnapshot {
        let mut sessions_map: BTreeMap<String, ReplaySessionSnap> = BTreeMap::new();
        let mut visible_events = 0usize;
        let mut commits = 0usize;
        let mut pushes = 0usize;
        let mut fails = 0usize;
        let mut recent_fails: Vec<u64> = Vec::new();
        let mut incident_active = false;

        for ev in &self.events {
            if ev.ts > target_ms {
                break;
            }
            visible_events += 1;
            let ev_type = if ev.event_type.is_empty() {
                ev.kind.as_str()
            } else {
                ev.event_type.as_str()
            };

            // Baseline `"snap"` records restore pre-existing sessions at playback start (`replay.js`).
            if ev.kind == "snap" {
                if ev.session_id.is_empty() && ev.summary.trim_start().starts_with('[') {
                    if let Ok(snaps) = serde_json::from_str::<Vec<ReplaySessionSnap>>(&ev.summary) {
                        for mut s in snaps {
                            if s.agent.is_empty() {
                                s.agent = "claude".to_owned();
                            }
                            if s.status.is_empty() {
                                s.status = "rest".to_owned();
                            }
                            if s.project.is_empty() {
                                s.project = s.id.clone();
                            }
                            sessions_map.insert(s.id.clone(), s);
                        }
                    }
                    continue;
                }
                if !ev.session_id.is_empty() {
                    let desk = ev.desk.unwrap_or(sessions_map.len());
                    sessions_map.insert(
                        ev.session_id.clone(),
                        ReplaySessionSnap {
                            id: ev.session_id.clone(),
                            agent: if ev.agent.is_empty() {
                                "claude".to_owned()
                            } else {
                                ev.agent.clone()
                            },
                            project: if ev.project.is_empty() {
                                ev.session_id.clone()
                            } else {
                                ev.project.clone()
                            },
                            status: if ev.status.is_empty() {
                                "rest".to_owned()
                            } else {
                                ev.status.clone()
                            },
                            tool: if ev.tool.is_empty() {
                                None
                            } else {
                                Some(ev.tool.clone())
                            },
                            last_summary: ev.summary.clone(),
                            desk,
                        },
                    );
                    continue;
                }
            }

            match ev_type {
                "commit" => commits += 1,
                "push" => pushes += 1,
                "fail" => {
                    fails += 1;
                    recent_fails.push(ev.ts);
                    recent_fails.retain(|&t| ev.ts.saturating_sub(t) <= 300_000);
                    if recent_fails.len() >= 3 {
                        incident_active = target_ms.saturating_sub(ev.ts) <= 25_000;
                    }
                }
                _ => {}
            }

            if ev.session_id.is_empty() {
                continue;
            }
            if ev.kind == "gone" || ev_type == "end" {
                sessions_map.remove(&ev.session_id);
                continue;
            }

            let next_desk = sessions_map.len();
            let entry = sessions_map
                .entry(ev.session_id.clone())
                .or_insert_with(|| ReplaySessionSnap {
                    id: ev.session_id.clone(),
                    agent: if ev.agent.is_empty() {
                        "claude".to_owned()
                    } else {
                        ev.agent.clone()
                    },
                    project: if ev.project.is_empty() {
                        ev.session_id.clone()
                    } else {
                        ev.project.clone()
                    },
                    status: "work".to_owned(),
                    tool: None,
                    last_summary: String::new(),
                    desk: ev.desk.unwrap_or(next_desk),
                });

            if !ev.agent.is_empty() {
                entry.agent = ev.agent.clone();
            }
            if !ev.project.is_empty() {
                entry.project = ev.project.clone();
            }
            if let Some(d) = ev.desk {
                entry.desk = d;
            }
            if !ev.status.is_empty() {
                entry.status = ev.status.clone();
            } else {
                entry.status = match ev_type {
                    "stop" | "rest" => "rest".to_owned(),
                    "wait" | "ask" => "wait".to_owned(),
                    _ => "work".to_owned(),
                };
            }
            if !ev.tool.is_empty() {
                entry.tool = Some(ev.tool.clone());
            } else if !ev_type.is_empty() {
                entry.tool = Some(ev_type.to_owned());
            }
            if !ev.summary.is_empty() {
                entry.last_summary = ev.summary.clone();
            }
        }

        ReplayWorldSnapshot {
            cursor_ms: target_ms,
            visible_events,
            sessions: sessions_map.into_values().collect(),
            commits,
            pushes,
            fails,
            incident_active,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_ev(ts: u64, sid: &str, kind: &str, ev_type: &str, status: &str, summary: &str) -> ReplayEvent {
        ReplayEvent {
            ts,
            session_id: sid.into(),
            kind: kind.into(),
            summary: summary.into(),
            agent: "claude".into(),
            project: "shop-api".into(),
            status: status.into(),
            tool: ev_type.into(),
            desk: Some(0),
            event_type: ev_type.into(),
        }
    }

    #[test]
    fn replay_seek_scrub_quiet_skip_snapshot_and_restore_work_authentically() {
        let mut rep = ReplayState::default();
        rep.load_events(vec![
            mk_ev(1_000, "s1", "ev", "prompt", "work", "Fix cart pagination"),
            mk_ev(2_000, "s1", "ev", "edit", "work", "src/cart.ts"),
            mk_ev(3_000, "s1", "ev", "commit", "work", "commit cart fix"),
            mk_ev(60_000, "s1", "ev", "push", "work", "main"),
            mk_ev(61_000, "s1", "ev", "stop", "rest", "Done"),
        ]);
        assert!(rep.active);
        assert_eq!(rep.visible_count(), 1);

        // Seek forward to 3_500ms -> sees 3 events, 1 commit, working session
        let snap1 = rep.seek_to(3_500);
        assert_eq!(snap1.visible_events, 3);
        assert_eq!(snap1.commits, 1);
        assert_eq!(snap1.pushes, 0);
        assert_eq!(snap1.sessions.len(), 1);
        assert_eq!(snap1.sessions[0].status, "work");

        // Quiet stretch skip: speed=4x -> threshold 12s, next event at 60_000ms (> 12s gap)
        rep.playing = true;
        rep.speed = 4.0;
        rep.step(0.1);
        assert!(rep.cursor_ms >= 58_000, "expected quiet stretch skip near 60_000ms, got {}", rep.cursor_ms);

        // Seek to end -> sees push & resting session
        let snap_end = rep.seek_to(65_000);
        assert_eq!(snap_end.visible_events, 5);
        assert_eq!(snap_end.pushes, 1);
        assert_eq!(snap_end.sessions[0].status, "rest");

        // Seek backward to 1_500ms -> rewinds cleanly (0 commits, status = work)
        let snap_back = rep.seek_to(1_500);
        assert_eq!(snap_back.visible_events, 1);
        assert_eq!(snap_back.commits, 0);
        assert_eq!(snap_back.sessions[0].status, "work");

        // Timeline spans built from events
        let spans = rep.build_timeline_spans();
        assert_eq!(spans.len(), 5);

        // Restore live clears replay & flags live restore
        rep.restore_live();
        assert!(!rep.active);
        assert!(!rep.playing);
        assert!(rep.needs_live_restore);
    }

    #[test]
    fn compute_snapshot_applies_baseline_snap_records() {
        let mut rep = ReplayState::default();
        let batch_snap = ReplayEvent {
            ts: 1_000,
            session_id: String::new(),
            kind: "snap".into(),
            summary: serde_json::to_string(&vec![
                ReplaySessionSnap {
                    id: "s-base-1".into(),
                    agent: "claude".into(),
                    project: "shop-api".into(),
                    status: "work".into(),
                    tool: Some("edit".into()),
                    last_summary: "baseline edit".into(),
                    desk: 0,
                },
                ReplaySessionSnap {
                    id: "s-base-2".into(),
                    agent: "codex".into(),
                    project: "landing".into(),
                    status: "rest".into(),
                    tool: None,
                    last_summary: "idle".into(),
                    desk: 1,
                },
            ])
            .unwrap(),
            agent: String::new(),
            project: String::new(),
            status: String::new(),
            tool: String::new(),
            desk: None,
            event_type: String::new(),
        };
        let single_snap = ReplayEvent {
            ts: 1_000,
            session_id: "s-base-3".into(),
            kind: "snap".into(),
            summary: "antigravity baseline".into(),
            agent: "antigravity".into(),
            project: "docs-site".into(),
            status: "wait".into(),
            tool: String::new(),
            desk: Some(2),
            event_type: String::new(),
        };
        rep.load_events(vec![
            batch_snap,
            single_snap,
            mk_ev(5_000, "s-base-1", "ev", "fail", "work", "ci failed"),
            mk_ev(8_000, "s-base-2", "ev", "deploy", "work", "v2.4.1"),
        ]);

        let snap0 = rep.seek_to(1_000);
        assert_eq!(snap0.sessions.len(), 3, "baseline snap records must populate all 3 pre-existing sessions");
        assert!(snap0.sessions.iter().any(|s| s.id == "s-base-1" && s.status == "work"));
        assert!(snap0.sessions.iter().any(|s| s.id == "s-base-2" && s.status == "rest"));
        assert!(snap0.sessions.iter().any(|s| s.id == "s-base-3" && s.status == "wait"));
        assert_eq!(REPLAY_SPEEDS, [10.0, 30.0, 60.0, 120.0]);
        assert!((REPLAY_MOTION - 2.0).abs() < 1e-5);

        let heat = rep.build_heatmap_buckets(8);
        assert!(heat.iter().any(|b| b.has_fail && b.color_hex == "#FF5A5A"));
        assert!(heat.iter().any(|b| b.has_deploy && b.color_hex == "#FFD166"));
    }

    #[test]
    fn today_and_yesterday_snap_to_local_midnight() {
        use chrono::Timelike;
        let now = Local::now();
        let (t_start, t_end) = local_midnight_range(ReplayRangeKind::Today, now);
        let (y_start, y_end) = local_midnight_range(ReplayRangeKind::Yesterday, now);

        let dt_t0 = Local.timestamp_millis_opt(t_start as i64).single().unwrap();
        let dt_y0 = Local.timestamp_millis_opt(y_start as i64).single().unwrap();
        assert_eq!((dt_t0.hour(), dt_t0.minute(), dt_t0.second()), (0, 0, 0));
        assert_eq!((dt_y0.hour(), dt_y0.minute(), dt_y0.second()), (0, 0, 0));
        assert_eq!(y_end, t_start, "Yesterday must end exactly at Today's local 00:00 midnight");
        assert!(t_end >= t_start);
        assert!(dt_y0.date_naive() < dt_t0.date_naive());
    }
}
