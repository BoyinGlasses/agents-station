use super::*;

pub(super) fn format_hhmm_ms(ms: u64) -> String {
    if ms == 0 {
        return Local::now().format("%H:%M").to_string();
    }
    Local
        .timestamp_millis_opt(ms as i64)
        .single()
        .map(|dt| dt.format("%H:%M").to_string())
        .unwrap_or_else(|| format!("{}", (ms / 1000) % 86400))
}

pub(super) fn parse_sessions_from_json(val: &Value) -> Vec<SessionCard> {
    let Some(arr) = val.get("sessions").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .enumerate()
        .filter_map(|(idx, s)| {
            let id = s.get("id").and_then(Value::as_str)?.to_owned();
            let agent = s
                .get("agent")
                .and_then(Value::as_str)
                .unwrap_or("claude")
                .to_owned();
            let project = s
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(&agent)
                .to_owned();
            let status = normalize_status(
                s.get("status").and_then(Value::as_str).unwrap_or("rest"),
            )
            .to_owned();
            let model = s
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or("default")
                .to_owned();
            let last_prompt = s
                .get("last_prompt")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let tool = s
                .get("last")
                .and_then(|l| l.get("label"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            let tool_kind = s
                .get("last")
                .and_then(|l| l.get("type"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            let desk = s
                .get("desk")
                .and_then(Value::as_u64)
                .map(|d| d as usize)
                .unwrap_or(idx);
            let cost_usd = s.get("cost_usd").and_then(Value::as_f64).unwrap_or(0.0);
            let in_tok = s.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
            let out_tok = s.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);
            let tool_calls = s
                .get("tool_calls")
                .or_else(|| s.get("toolCalls"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let tokens = if in_tok + out_tok > 0 {
                in_tok + out_tok
            } else {
                tool_calls * 420
            };
            let ctx_tokens = s.get("ctx_tokens").and_then(Value::as_u64).unwrap_or(0);
            let ctx_max = s.get("ctx_max").and_then(Value::as_u64).unwrap_or(0);
            let ctx_pct = if ctx_max > 0 {
                (ctx_tokens as f32 / ctx_max as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let dir = s
                .get("cwd")
                .or_else(|| s.get("dir"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let git_branch = s
                .get("git")
                .and_then(|g| g.get("branch"))
                .and_then(Value::as_str)
                .filter(|b| !b.is_empty())
                .map(str::to_owned);
            let git_dirty = s
                .get("git")
                .and_then(|g| g.get("dirty"))
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize;
            let cache_warmth = s
                .get("cache")
                .and_then(|c| serde_json::from_value::<station_core::shared::cache_clock::CacheState>(c.clone()).ok())
                .map(|c| {
                    let view = station_core::shared::cache_clock::cache_clock(Some(&c), now_ms());
                    match view.state {
                        "warm" => CacheWarmth::Warm(((view.left as f64 / 60_000.0).round() as u32).max(1)),
                        "cold" => CacheWarmth::Cold,
                        _ => CacheWarmth::Unknown,
                    }
                })
                .unwrap_or(CacheWarmth::Unknown);
            let subagents = s
                .get("subs")
                .or_else(|| s.get("subagents"))
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|sub| {
                            let id = sub.get("id").and_then(Value::as_str)?.to_owned();
                            let label = sub
                                .get("type")
                                .or_else(|| sub.get("label"))
                                .and_then(Value::as_str)
                                .unwrap_or("agent")
                                .to_owned();
                            let doing = sub
                                .get("desc")
                                .or_else(|| sub.get("doing"))
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_owned();
                            Some(station_ui::state::SubagentItem { id, label, doing })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let todos_arr = s.get("todos").and_then(Value::as_array);
            let todos_total = todos_arr.map(|a| a.len()).unwrap_or(0);
            let todos_done = todos_arr
                .map(|a| {
                    a.iter()
                        .filter(|t| {
                            matches!(
                                t.get("status").and_then(Value::as_str),
                                Some("done") | Some("completed")
                            ) || t.get("done").and_then(Value::as_bool) == Some(true)
                        })
                        .count()
                })
                .unwrap_or(0);
            let last_reply = s
                .get("last_reply")
                .or_else(|| s.get("lastReply"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let ram_mb = s
                .get("ram_mb")
                .or_else(|| s.get("ramMb"))
                .and_then(Value::as_u64)
                .map(|m| m as u32);
            let whereabouts = s
                .get("whereabouts")
                .and_then(Value::as_str)
                .filter(|w| !w.is_empty())
                .map(str::to_owned);
            let mut activity_bars = [0.0_f32; 15];
            if let Some(feed_arr) = val.get("feed").and_then(Value::as_array) {
                let now = now_ms();
                for f in feed_arr {
                    if f.get("sess").and_then(Value::as_str) == Some(id.as_str())
                        && let Some(ts) = f.get("ts").and_then(Value::as_u64)
                    {
                        let ago_bins = now.saturating_sub(ts) / 120_000;
                        if ago_bins < 15 {
                            activity_bars[14 - ago_bins as usize] += 1.0;
                        }
                    }
                }
            }
            let pinned = val
                .get("pins")
                .and_then(|p| p.get(&id))
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty());
            Some(SessionCard {
                id,
                agent,
                project,
                dir,
                git_branch,
                git_dirty,
                cache_warmth,
                todos_done,
                todos_total,
                status,
                model,
                last_prompt,
                last_reply,
                tool,
                tool_kind,
                desk,
                cost_usd,
                tokens,
                ram_mb,
                activity_bars,
                whereabouts,
                pinned,
                age_label: String::new(),
                ctx_pct,
                subagents,
            })
        })
        .collect()
}

pub(super) fn parse_perms_from_json(val: &Value) -> Vec<PendingPermCard> {
    let mut out: Vec<PendingPermCard> = val
        .get("perms")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|p| {
                    let id = p.get("id").and_then(Value::as_str)?.to_owned();
                    Some(PendingPermCard {
                        id,
                        session_id: p
                            .get("sess")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        agent: p
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        // `PendingPerm::tool_type` serializes as `"type"` via `#[serde(rename = "type")]`.
                        tool: p
                            .get("type")
                            .or_else(|| p.get("tool_type"))
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        summary: p
                            .get("detail")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        kind: p
                            .get("kind")
                            .and_then(Value::as_str)
                            .unwrap_or("permission")
                            .to_owned(),
                        danger: p
                            .get("danger")
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned),
                        tool_input: p.get("tool_input").cloned(),
                        meta: p.get("meta").cloned(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    if let Some(stuck_arr) = val.get("stuck").and_then(Value::as_array) {
        for st in stuck_arr {
            let sess = st
                .get("sess")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            if sess.is_empty() {
                continue;
            }
            let id = st
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("stuck:{sess}"));
            if out.iter().any(|p| p.id == id) {
                continue;
            }
            let n = st.get("n").and_then(Value::as_u64).unwrap_or(0);
            let mins = st.get("mins").and_then(Value::as_u64).unwrap_or(0);
            let kind = st.get("kind").and_then(Value::as_str).unwrap_or("loop");
            out.push(PendingPermCard {
                id,
                session_id: sess,
                agent: st
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                tool: "loop".to_owned(),
                summary: st
                    .get("label")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                kind: "stuck".to_owned(),
                danger: None,
                tool_input: None,
                meta: Some(json!({
                    "stuck_kind": kind,
                    "stuck_n": n,
                    "stuck_next": n + 1,
                    "stuck_mins": mins,
                    "stuck_usd": st.get("usd").cloned().unwrap_or(Value::Null),
                })),
            });
        }
    }
    out
}

pub(super) fn parse_ci_alerts_from_chat_json(val: &Value) -> Vec<PendingPermCard> {
    let Some(arr) = val.get("msgs").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|m| {
            if m.get("kind").and_then(Value::as_str) != Some("ci") {
                return None;
            }
            let ci = m.get("ci")?;
            if ci.get("state").and_then(Value::as_str) != Some("red")
                || ci.get("fix").and_then(Value::as_str).is_some()
            {
                return None;
            }
            let id = m.get("id").and_then(Value::as_str)?.to_owned();
            let wf = ci.get("wf").and_then(Value::as_str).unwrap_or("CI");
            let repo = ci.get("repo").and_then(Value::as_str).unwrap_or("");
            let branch = ci.get("branch").and_then(Value::as_str).unwrap_or("");
            let sess = ci
                .get("sid")
                .or_else(|| ci.get("sess"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            Some(PendingPermCard {
                id,
                session_id: sess.to_owned(),
                agent: repo.to_owned(),
                tool: wf.to_owned(),
                summary: format!("{wf} · {repo} ({branch})"),
                kind: "ci".to_owned(),
                danger: None,
                tool_input: None,
                meta: Some(ci.clone()),
            })
        })
        .collect()
}

pub(super) fn parse_todos_from_values(arr: &[Value]) -> Vec<TodoItem> {
    arr.iter()
        .enumerate()
        .filter_map(|(idx, t)| {
            let text = t.get("text").and_then(Value::as_str)?.trim();
            if text.is_empty() {
                return None;
            }
            let id = t
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("td-{idx}"));
            let done = t.get("done").and_then(Value::as_bool).unwrap_or(false);
            let done_at = t.get("doneAt").and_then(Value::as_u64).unwrap_or(0);
            Some(TodoItem {
                id,
                text: text.to_owned(),
                done,
                done_at,
            })
        })
        .collect()
}

pub(super) fn todos_to_json_values(todos: &[TodoItem]) -> Vec<Value> {
    todos
        .iter()
        .map(|t| {
            json!({
                "id": t.id,
                "text": t.text,
                "done": t.done,
                "doneAt": t.done_at,
            })
        })
        .collect()
}

pub(super) fn parse_wrapped_from_json(val: &Value) -> WrappedSummaryUi {
    let stats = val.get("stats");
    let top_project = val
        .get("projects")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|p| {
            let name = p.get("name").and_then(Value::as_str)?.to_owned();
            let hrs = p.get("hours").and_then(Value::as_f64).unwrap_or(0.0);
            Some((name, hrs))
        });
    let busiest_day = val
        .get("busiest")
        .filter(|v| v.is_object())
        .and_then(|b| {
            let day = b.get("day").and_then(Value::as_str)?.to_owned();
            let wd = b.get("weekday").and_then(Value::as_u64).unwrap_or(0) as u32;
            let hrs = b.get("hours").and_then(Value::as_f64).unwrap_or(0.0);
            Some((day, wd, hrs))
        });
    WrappedSummaryUi {
        loading: false,
        loaded: true,
        error: None,
        from: val.get("from").and_then(Value::as_str).unwrap_or_default().to_owned(),
        to: val.get("to").and_then(Value::as_str).unwrap_or_default().to_owned(),
        days: val.get("days").and_then(Value::as_u64).unwrap_or(0) as usize,
        hours_sum: val.get("hoursSum").and_then(Value::as_f64).unwrap_or(0.0),
        hours_wall: val.get("hoursWall").and_then(Value::as_f64).unwrap_or(0.0),
        wait_hours: val.get("waitHours").and_then(Value::as_f64).unwrap_or(0.0),
        prompts: stats.and_then(|s| s.get("prompts")).and_then(Value::as_u64).unwrap_or(0),
        edits: stats.and_then(|s| s.get("edit")).and_then(Value::as_u64).unwrap_or(0),
        reads: stats.and_then(|s| s.get("read")).and_then(Value::as_u64).unwrap_or(0),
        cmds: stats.and_then(|s| s.get("cmd")).and_then(Value::as_u64).unwrap_or(0),
        deploys: stats.and_then(|s| s.get("deploy")).and_then(Value::as_u64).unwrap_or(0),
        commits: val.get("commits").and_then(Value::as_u64).unwrap_or(0),
        pushes: val.get("pushes").and_then(Value::as_u64).unwrap_or(0),
        longest_min: val.get("longestMin").and_then(Value::as_u64).unwrap_or(0),
        cost: val.get("cost").and_then(Value::as_f64).unwrap_or(0.0),
        sessions: val.get("sessions").and_then(Value::as_u64).unwrap_or(0) as usize,
        top_project,
        busiest_day,
        last_saved_path: None,
    }
}

pub(super) fn sanitize_wrapped_date_tag(raw: &str) -> String {
    let trimmed = raw.trim();
    if station_core::http::api::is_valid_day_key(trimmed) {
        return trimmed.to_owned();
    }
    let clean: String = trimmed
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(32)
        .collect();
    if clean.is_empty() {
        "latest".to_owned()
    } else {
        clean
    }
}

pub(super) fn decode_bounded_chat_preview(id: String, bytes: &[u8]) -> Result<ChatImagePreview, String> {
    if bytes.is_empty() || bytes.len() > MAX_CHAT_IMAGE_BYTES {
        return Err("image size limit exceeded".to_owned());
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().map_err(|e| e.to_string())?;
    let thumb = img.thumbnail(360, 270).to_rgba8();
    let (w, h) = (thumb.width() as usize, thumb.height() as usize);
    Ok(ChatImagePreview {
        id,
        width: w,
        height: h,
        rgba: thumb.into_raw(),
    })
}

pub(super) fn decode_chat_data_url(id: String, data_url: &str) -> Result<ChatImagePreview, String> {
    if data_url.len() >= MAX_CHAT_DATA_URL_LEN {
        return Err("image size limit exceeded".to_owned());
    }
    let rest = data_url
        .strip_prefix("data:image/jpeg;base64,")
        .or_else(|| data_url.strip_prefix("data:image/png;base64,"))
        .ok_or_else(|| "unsupported image format".to_owned())?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(rest)
        .map_err(|e| e.to_string())?;
    decode_bounded_chat_preview(id, &bytes)
}

pub(super) async fn read_response_bytes_bounded(
    mut resp: reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    if resp.content_length().is_some_and(|n| n > max_bytes as u64) {
        return Err("image size limit exceeded".to_owned());
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err("image size limit exceeded".to_owned());
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

pub(super) fn parse_accounts_from_view(val: &Value) -> Vec<AccountOption> {
    let active_slug = val.get("active").and_then(Value::as_str).unwrap_or("");
    let labels = val.get("labels").and_then(Value::as_object);
    let mut out = Vec::new();
    let mut has_main = false;

    if let Some(arr) = val.get("accounts").and_then(Value::as_array) {
        for a in arr {
            let Some(name) = a.get("name").and_then(Value::as_str) else {
                continue;
            };
            if name.is_empty() {
                has_main = true;
            }
            let fallback = if name.is_empty() { "Main" } else { name };
            let lbl = a
                .get("label")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    if name.is_empty() {
                        labels
                            .and_then(|m| m.get("_main").or_else(|| m.get("")))
                            .and_then(Value::as_str)
                    } else {
                        labels.and_then(|m| m.get(name)).and_then(Value::as_str)
                    }
                })
                .filter(|s| !s.is_empty())
                .unwrap_or(fallback)
                .to_owned();
            let active = a
                .get("active")
                .and_then(Value::as_bool)
                .unwrap_or(active_slug == name);
            out.push(AccountOption {
                slug: name.to_owned(),
                label: lbl,
                active,
                pct: None,
            });
        }
    }

    if !has_main {
        let main_lbl = labels
            .and_then(|m| m.get("_main").or_else(|| m.get("")))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("Main")
            .to_owned();
        out.insert(
            0,
            AccountOption {
                slug: String::new(),
                label: main_lbl,
                active: active_slug.is_empty(),
                pct: None,
            },
        );
    }
    out
}

pub(super) fn parse_log_items_from_json(session_id: &str, val: &Value) -> Vec<SessionLogItem> {
    if let Some(arr) = val.get("items").and_then(Value::as_array) {
        return arr
            .iter()
            .filter_map(|it| {
                let text = it.get("text").and_then(Value::as_str)?.trim();
                if text.is_empty() {
                    return None;
                }
                let role = it
                    .get("role")
                    .and_then(Value::as_str)
                    .unwrap_or("assistant")
                    .to_owned();
                let ts = it
                    .get("ts")
                    .and_then(Value::as_u64)
                    .map(format_hhmm_ms)
                    .unwrap_or_default();
                let tool_type = it
                    .get("type")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                Some(SessionLogItem {
                    role,
                    text: text.to_owned(),
                    ts,
                    tool_type,
                })
            })
            .collect();
    }
    if let Some(arr) = val.get("feed").and_then(Value::as_array) {
        return arr
            .iter()
            .filter(|f| f.get("sess").and_then(Value::as_str) == Some(session_id))
            .filter_map(|f| {
                let label = f.get("label").and_then(Value::as_str)?.trim();
                if label.is_empty() {
                    return None;
                }
                let kind = f.get("type").and_then(Value::as_str).unwrap_or("tool");
                let role = if kind == "prompt" { "user" } else { "tool" }.to_owned();
                let ts = format_hhmm_ms(f.get("ts").and_then(Value::as_u64).unwrap_or(0));
                Some(SessionLogItem {
                    role,
                    text: label.to_owned(),
                    ts,
                    tool_type: Some(kind.to_owned()),
                })
            })
            .collect();
    }
    Vec::new()
}

pub(super) fn undo_view_from_plan(
    session_id: &str,
    plan: Option<station_core::state::undo::UndoPlan>,
) -> SessionUndoView {
    match plan {
        Some(p) => SessionUndoView {
            session_id: session_id.to_owned(),
            loading: false,
            prompt: p.prompt,
            time_label: format_hhmm_ms(p.at),
            files: p
                .files
                .into_iter()
                .map(|f| {
                    let selected = matches!(f.action.as_str(), "restore" | "delete");
                    UndoFileEntry {
                        file: f.file,
                        action: f.action,
                        selected,
                    }
                })
                .collect(),
            ..Default::default()
        },
        None => SessionUndoView {
            session_id: session_id.to_owned(),
            loading: false,
            ..Default::default()
        },
    }
}

pub(super) fn parse_undo_view_from_json(session_id: &str, val: &Value) -> SessionUndoView {
    let plan = val
        .get("plan")
        .filter(|v| !v.is_null())
        .and_then(|v| serde_json::from_value::<station_core::state::undo::UndoPlan>(v.clone()).ok());
    undo_view_from_plan(session_id, plan)
}

pub(super) fn parse_undo_apply_from_json(session_id: &str, val: &Value) -> SessionUndoView {
    let done_files = val
        .get("done")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|x| {
                    let f = x.get("file").and_then(Value::as_str)?.to_owned();
                    let a = x.get("action").and_then(Value::as_str).unwrap_or("restore").to_owned();
                    Some((f, a))
                })
                .collect()
        })
        .unwrap_or_default();
    let backup_dir = val
        .get("after")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let error = if val.get("ok").and_then(Value::as_bool) == Some(false) {
        Some(
            val.get("message")
                .or_else(|| val.get("code"))
                .and_then(Value::as_str)
                .unwrap_or("undo failed")
                .to_owned(),
        )
    } else {
        None
    };
    SessionUndoView {
        session_id: session_id.to_owned(),
        loading: false,
        done_files,
        backup_dir,
        error,
        ..Default::default()
    }
}

pub(super) fn parse_feed_from_json(val: &Value) -> Vec<FeedEntry> {
    let Some(arr) = val.get("feed").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .rev()
        .take(30)
        .filter_map(|f| {
            let ts = f.get("ts").and_then(Value::as_u64).unwrap_or(0);
            // `FeedItem::kind` serializes as `"type"` via `#[serde(rename = "type")]`.
            let kind = f
                .get("type")
                .or_else(|| f.get("kind"))
                .and_then(Value::as_str)
                .unwrap_or("info");
            Some(FeedEntry {
                session_id: f
                    .get("sess")
                    .or_else(|| f.get("sid"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                ts_label: format_hhmm_ms(ts),
                agent: f.get("name").and_then(Value::as_str)?.to_owned(),
                message: f.get("label").and_then(Value::as_str)?.to_owned(),
                level: if kind == "error" || kind == "fail" {
                    "err".to_owned()
                } else if kind == "wait" {
                    "warn".to_owned()
                } else {
                    "info".to_owned()
                },
                kind: normalize_feed_kind(kind).to_owned(),
                attention: matches!(kind, "error" | "fail" | "wait"),
            })
        })
        .collect()
}

pub(super) fn parse_harnesses_from_json(val: &Value) -> Vec<HarnessDockItem> {
    let Some(arr) = val.get("harnesses").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|h| {
            let id = h.get("id").and_then(Value::as_str)?.to_owned();
            let label = h.get("label").and_then(Value::as_str)?.to_owned();
            let status = match h.get("status").and_then(Value::as_str).unwrap_or("") {
                "running_hooked" => HarnessStatus::RunningHooked,
                "installed_hooked" => HarnessStatus::InstalledHooked,
                "needs_hook" => HarnessStatus::NeedsHook,
                _ => HarnessStatus::NotInstalled,
            };
            let custom = h.get("custom").and_then(Value::as_bool).unwrap_or(false);
            let hook_agent = h
                .get("hook_agent")
                .and_then(Value::as_str)
                .map(str::to_owned);
            Some(HarnessDockItem {
                id,
                label,
                status,
                custom,
                hook_agent,
            })
        })
        .collect()
}

pub(super) fn parse_session_todo_lists_from_json(val: &Value) -> HashMap<String, Vec<TodoItem>> {
    let mut out = HashMap::new();
    let Some(arr) = val.get("sessions").and_then(Value::as_array) else {
        return out;
    };
    for s in arr {
        let Some(sid) = s.get("id").and_then(Value::as_str) else {
            continue;
        };
        let Some(tarr) = s.get("todos").and_then(Value::as_array) else {
            continue;
        };
        let items: Vec<TodoItem> = tarr
            .iter()
            .enumerate()
            .filter_map(|(idx, t)| {
                let text = t
                    .get("content")
                    .or_else(|| t.get("text"))
                    .and_then(Value::as_str)?
                    .trim();
                if text.is_empty() {
                    return None;
                }
                let done = matches!(
                    t.get("status").and_then(Value::as_str),
                    Some("done") | Some("completed")
                ) || t.get("done").and_then(Value::as_bool) == Some(true);
                Some(TodoItem {
                    id: format!("{sid}-todo-{idx}"),
                    text: text.to_owned(),
                    done,
                    done_at: 0,
                })
            })
            .collect();
        if !items.is_empty() {
            out.insert(sid.to_owned(), items);
        }
    }
    out
}

pub(super) fn parse_mac_trend_from_json(val: &Value) -> (Vec<f32>, Vec<f32>) {
    let swap_total_mb = (val
        .get("mem")
        .and_then(|m| m.get("swapTotal").or_else(|| m.get("swap_total")))
        .and_then(Value::as_u64)
        .unwrap_or(0) as f32
        / (1024.0 * 1024.0))
        .max(1024.0);
    let Some(arr) = val.get("trend").and_then(Value::as_array) else {
        return (Vec::new(), Vec::new());
    };
    let mut ram = Vec::with_capacity(arr.len());
    let mut swap = Vec::with_capacity(arr.len());
    for pt in arr {
        let rp = pt
            .get("ramPct")
            .or_else(|| pt.get("ram_pct"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0) as f32;
        let sm = pt
            .get("swapMb")
            .or_else(|| pt.get("swap_mb"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0) as f32;
        ram.push((rp / 100.0).clamp(0.0, 1.0));
        swap.push((sm / swap_total_mb).clamp(0.0, 1.0));
    }
    if ram.len() == 1 {
        ram.push(ram[0]);
        swap.push(swap[0]);
    }
    (ram, swap)
}

pub(super) fn apply_snapshot_to_remote(snap_lock: &Arc<Mutex<RemoteSnapshot>>, val: &Value) {
    let sessions = parse_sessions_from_json(val);
    let session_todo_lists = parse_session_todo_lists_from_json(val);
    let pending_perms = parse_perms_from_json(val);
    let feed = parse_feed_from_json(val);
    let (kpi_tasks, kpi_edits) = val
        .get("sessions")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter().fold((0_u64, 0_u64), |(tasks, edits), s| {
                let tc = s
                    .get("tool_calls")
                    .or_else(|| s.get("toolCalls"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let ed = s.get("edits").and_then(Value::as_u64).unwrap_or(0);
                (tasks.saturating_add(tc), edits.saturating_add(ed))
            })
        })
        .unwrap_or((0, 0));
    let (kpi_cmds, kpi_reads) = val
        .get("feed")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter().fold((0_u64, 0_u64), |(cmds, reads), f| {
                let kind = f
                    .get("type")
                    .or_else(|| f.get("kind"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                match normalize_feed_kind(kind) {
                    "cmd" => (cmds + 1, reads),
                    "read" => (cmds, reads + 1),
                    _ => (cmds, reads),
                }
            })
        })
        .unwrap_or((0, 0));
    let pin = val
        .get("pin")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let pins: Option<HashMap<String, Vec<String>>> = val
        .get("pins")
        .and_then(|p| serde_json::from_value(p.clone()).ok());
    let todos: Option<Vec<TodoItem>> = val
        .get("todos")
        .and_then(Value::as_array)
        .map(|a| parse_todos_from_values(a));
    let mut snap = snap_lock.lock().unwrap_or_else(|e| e.into_inner());
    snap.has_snapshot = true;
    snap.sessions = sessions;
    snap.session_todo_lists = session_todo_lists;
    snap.pending_perms = pending_perms;
    snap.feed = feed;
    snap.kpi_tasks = kpi_tasks;
    snap.kpi_edits = kpi_edits;
    snap.kpi_cmds = kpi_cmds;
    snap.kpi_reads = kpi_reads;
    if let Some(p) = pin {
        snap.pairing_pin = Some(p);
    }
    if let Some(pm) = pins {
        snap.has_pins = true;
        snap.pins = pm;
    }
    if let Some(t) = todos {
        snap.has_todos = true;
        snap.todos = t;
    }
}

pub(super) fn parse_chat_from_json(val: &Value) -> (Vec<ChatMessage>, Option<String>, Vec<String>) {
    let pinned = val
        .get("pinned")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let typing = val
        .get("typing")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let Some(arr) = val.get("msgs").and_then(Value::as_array) else {
        return (Vec::new(), pinned, typing);
    };
    let msgs = arr
        .iter()
        .rev()
        .take(80)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .filter_map(|m| {
            let id = m.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
            let role = m
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("text")
                .to_owned();
            let mut text = m.get("text").and_then(Value::as_str).unwrap_or("").to_owned();
            let is_structured_card = matches!(role.as_str(), "work" | "loop" | "deny" | "ci");
            if text.is_empty() && is_structured_card {
                text = super::sync::summarize_structured_chat_card(
                    &role,
                    m.get("work"),
                    m.get("loop"),
                    m.get("deny"),
                    m.get("ci"),
                );
            }
            let recalled = m.get("recalled").and_then(Value::as_bool).unwrap_or(false);
            let sticker = m.get("sticker").and_then(Value::as_u64).map(|v| v as u32);
            let photo = m
                .get("photo")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let poll = m.get("poll").and_then(|p| {
                let q = p.get("q").and_then(Value::as_str)?.to_owned();
                let opts = p
                    .get("opts")
                    .and_then(Value::as_array)?
                    .iter()
                    .filter_map(|o| {
                        let t = o.get("t").and_then(Value::as_str)?.to_owned();
                        let by = o
                            .get("by")
                            .and_then(Value::as_array)
                            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                            .unwrap_or_default();
                        Some(ChatPollOptUi { t, by })
                    })
                    .collect();
                Some(ChatPollUi { q, opts })
            });
            let remind = m.get("remind").and_then(|r| {
                let title = r.get("title").and_then(Value::as_str)?.to_owned();
                let at_ms = r.get("at").and_then(Value::as_u64).unwrap_or(0);
                let repeat = r.get("repeat").and_then(Value::as_str).unwrap_or("").to_owned();
                let yes = r
                    .get("yes")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                    .unwrap_or_default();
                let no = r
                    .get("no")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                    .unwrap_or_default();
                let done = r.get("done").and_then(Value::as_bool).unwrap_or(false);
                Some(ChatRemindUi {
                    title,
                    at_ms,
                    repeat,
                    yes,
                    no,
                    done,
                })
            });
            let reply = m.get("reply").and_then(|r| {
                Some(ChatReplyRefUi {
                    id: r.get("id").and_then(Value::as_str)?.to_owned(),
                    name: r.get("name").and_then(Value::as_str).unwrap_or("").to_owned(),
                    text: r.get("text").and_then(Value::as_str).unwrap_or("").to_owned(),
                })
            });
            let mut reacts = std::collections::BTreeMap::new();
            if let Some(obj) = m.get("reacts").and_then(Value::as_object) {
                for (k, v) in obj {
                    if let Some(list) = v.as_array() {
                        let who: Vec<String> = list
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect();
                        if !who.is_empty() {
                            reacts.insert(k.clone(), who);
                        }
                    }
                }
            }
            if text.is_empty()
                && !recalled
                && !is_structured_card
                && sticker.is_none()
                && photo.is_none()
                && poll.is_none()
                && remind.is_none()
            {
                return None;
            }
            let from = m
                .get("from")
                .and_then(Value::as_str)
                .unwrap_or("office")
                .to_owned();
            let sender = m
                .get("name")
                .and_then(Value::as_str)
                .or_else(|| m.get("from").and_then(Value::as_str))
                .unwrap_or("Office")
                .to_owned();
            let at_ms = m.get("at").and_then(Value::as_u64).unwrap_or(0);
            let ts = format_hhmm_ms(at_ms);
            let tag = m.get("tag").and_then(Value::as_str).map(str::to_owned);
            Some(ChatMessage {
                id,
                from,
                sender,
                role,
                text,
                ts,
                at_ms,
                tag,
                recalled,
                sticker,
                photo,
                reply,
                reacts,
                poll,
                remind,
            })
        })
        .collect();
    (msgs, pinned, typing)
}

pub(super) fn parse_sys_from_json(val: &Value) -> SysSnapshot {
    let gb = 1024.0 * 1024.0 * 1024.0;
    let mem_used_gb = val
        .pointer("/mem/used")
        .and_then(Value::as_u64)
        .map(|b| (b as f64 / gb) as f32)
        .unwrap_or(0.0);
    let mem_total_gb = val
        .pointer("/mem/total")
        .and_then(Value::as_u64)
        .map(|b| (b as f64 / gb) as f32)
        .unwrap_or(0.0);
    let disk_total = val.pointer("/disk/total").and_then(Value::as_u64).unwrap_or(0);
    let disk_used = val.pointer("/disk/used").and_then(Value::as_u64).unwrap_or(0);
    let disk_pct = if disk_total > 0 {
        ((disk_used as f64 / disk_total as f64) * 100.0) as f32
    } else {
        0.0
    };
    let cpu_pct = val
        .pointer("/cpu/pct")
        .or_else(|| val.pointer("/cpu/used"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0) as f32;
    let mut ports = Vec::new();
    if let Some(arr) = val.get("devServers").and_then(Value::as_array) {
        for srv in arr {
            let label = srv
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("dev")
                .to_owned();
            if let Some(ps) = srv.get("ports").and_then(Value::as_array) {
                for p in ps {
                    if let Some(port) = p.as_u64().and_then(|v| u16::try_from(v).ok()) {
                        ports.push((port, label.clone()));
                    }
                }
            }
        }
    }
    SysSnapshot {
        cpu_pct,
        mem_used_gb,
        mem_total_gb,
        disk_pct,
        ports,
        private_mb: current_process_private_mb(),
    }
}

pub(super) fn parse_burn_from_json(today_val: &Value, month_val: Option<&Value>) -> BurnSnapshot {
    let today_usd = today_val
        .pointer("/total/usd")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let month_usd = month_val
        .and_then(|v| v.pointer("/total/usd").and_then(Value::as_f64))
        .unwrap_or(today_usd);
    let input_tokens = today_val
        .pointer("/total/tok/in")
        .and_then(Value::as_f64)
        .unwrap_or(0.0) as u64;
    let output_tokens = today_val
        .pointer("/total/tok/out")
        .and_then(Value::as_f64)
        .unwrap_or(0.0) as u64;
    let cache_read_tokens = today_val
        .pointer("/total/tok/cacheRead")
        .and_then(Value::as_f64)
        .unwrap_or(0.0) as u64;
    let per_model = today_val
        .pointer("/by/model")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|row| {
                    let name = row.get("name").and_then(Value::as_str)?.to_owned();
                    let usd = row.get("usd").and_then(Value::as_f64).unwrap_or(0.0);
                    Some((name, usd))
                })
                .collect()
        })
        .unwrap_or_default();
    BurnSnapshot {
        today_usd,
        month_usd,
        input_tokens,
        output_tokens,
        cache_read_tokens,
        per_model,
    }
}

pub(super) fn parse_vault_from_json(val: &Value) -> Vec<(String, String)> {
    let Some(arr) = val.get("items").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .take(30)
        .filter_map(|e| {
            let title = e
                .get("title")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .or_else(|| e.get("sid").and_then(Value::as_str))?
                .to_owned();
            let body = e
                .get("first")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .or_else(|| e.get("cwd").and_then(Value::as_str))
                .unwrap_or("")
                .to_owned();
            Some((title, body))
        })
        .collect()
}

pub(super) fn parse_burn_detail_rows(arr: Option<&Vec<Value>>) -> Vec<BurnDetailRow> {
    arr.map(|list| {
        list.iter()
            .filter_map(|v| {
                Some(BurnDetailRow {
                    name: v.get("name").and_then(Value::as_str)?.to_owned(),
                    kind: v
                        .get("kind")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    usd: v.get("usd").and_then(Value::as_f64).unwrap_or(0.0),
                    tokens: v.get("tokens").and_then(Value::as_f64).unwrap_or(0.0),
                    share: v.get("share").and_then(Value::as_f64).unwrap_or(0.0),
                })
            })
            .collect()
    })
    .unwrap_or_default()
}

pub(super) fn parse_burn_drawer_from_json(range: BurnRange, val: &Value) -> BurnDrawerState {
    let total = val.get("total");
    let plain = val.get("plain");
    let by = val.get("by");
    let ranked = parse_burn_detail_rows(val.get("ranked").and_then(Value::as_array));
    let by_model = parse_burn_detail_rows(
        by.and_then(|b| b.get("model"))
            .and_then(Value::as_array),
    );
    let by_source = parse_burn_detail_rows(
        by.and_then(|b| b.get("source"))
            .and_then(Value::as_array),
    );
    let roles = val
        .get("roles")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| {
                    Some(BurnRoleRowUi {
                        role: v.get("role").and_then(Value::as_str)?.to_owned(),
                        model: v.get("model").and_then(Value::as_str).unwrap_or("").to_owned(),
                        usd: v.get("usd").and_then(Value::as_f64).unwrap_or(0.0),
                        tokens: v.get("tokens").and_then(Value::as_f64).unwrap_or(0.0),
                        share: v.get("share").and_then(Value::as_f64).unwrap_or(0.0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let projects = val
        .get("projects")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| {
                    Some(BurnProjectRowUi {
                        name: v.get("name").and_then(Value::as_str).unwrap_or("").to_owned(),
                        cwd: v.get("cwd").and_then(Value::as_str).unwrap_or("").to_owned(),
                        usd: v.get("usd").and_then(Value::as_f64).unwrap_or(0.0),
                        share: v.get("share").and_then(Value::as_f64).unwrap_or(0.0),
                        sessions: v.get("sessions").and_then(Value::as_u64).unwrap_or(0) as usize,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let sessions = val
        .get("sessions")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| {
                    Some(BurnSessionRowUi {
                        sid: v.get("sid").and_then(Value::as_str)?.to_owned(),
                        name: v.get("name").and_then(Value::as_str).unwrap_or("").to_owned(),
                        project: v.get("project").and_then(Value::as_str).unwrap_or("").to_owned(),
                        cwd: v.get("cwd").and_then(Value::as_str).unwrap_or("").to_owned(),
                        usd: v.get("usd").and_then(Value::as_f64).unwrap_or(0.0),
                        tokens: v.get("tokens").and_then(Value::as_f64).unwrap_or(0.0),
                        req: v.get("req").and_then(Value::as_u64).unwrap_or(0),
                        share: v.get("share").and_then(Value::as_f64).unwrap_or(0.0),
                        models: v
                            .get("models")
                            .and_then(Value::as_array)
                            .map(|m| m.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                            .unwrap_or_default(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let per_day = val
        .get("perDay")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|d| {
                    let day = d.get("day").and_then(Value::as_str)?.to_owned();
                    let usd = d.get("usd").and_then(Value::as_f64).unwrap_or(0.0);
                    let mut models: Vec<(String, f64)> = d
                        .get("models")
                        .and_then(Value::as_object)
                        .map(|m| {
                            m.iter()
                                .filter_map(|(k, v)| Some((k.clone(), v.as_f64()?)))
                                .collect()
                        })
                        .unwrap_or_default();
                    models.sort_by(|a, b| a.0.cmp(&b.0));
                    Some(BurnDayBucketUi { day, usd, models })
                })
                .collect()
        })
        .unwrap_or_default();

    BurnDrawerState {
        range,
        loading: false,
        loaded_range: Some(range),
        error: None,
        setup: val
            .get("setup")
            .and_then(Value::as_str)
            .unwrap_or("none")
            .to_owned(),
        money: val.get("money").and_then(Value::as_bool).unwrap_or(true),
        total_usd: total.and_then(|t| t.get("usd")).and_then(Value::as_f64).unwrap_or(0.0),
        total_tokens: total.and_then(|t| t.get("tokens")).and_then(Value::as_f64).unwrap_or(0.0),
        req: total.and_then(|t| t.get("req")).and_then(Value::as_u64).unwrap_or(0),
        err: total.and_then(|t| t.get("err")).and_then(Value::as_u64).unwrap_or(0),
        prompts: total.and_then(|t| t.get("prompts")).and_then(Value::as_u64).unwrap_or(0),
        plain_usd: plain.and_then(|p| p.get("usd")).and_then(Value::as_f64).unwrap_or(0.0),
        plain_share: plain.and_then(|p| p.get("share")).and_then(Value::as_f64).unwrap_or(0.0),
        ranked,
        by_model,
        by_source,
        roles,
        projects,
        sessions,
        per_day,
    }
}

pub(super) fn parse_vault_list_from_json(val: &Value) -> (Vec<VaultListItem>, usize, u64) {
    let stats = val.get("stats");
    let total_count = stats
        .and_then(|s| s.get("n"))
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let total_bytes = stats
        .and_then(|s| s.get("bytes"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let items = val
        .get("items")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|e| {
                    let sid = e.get("sid").and_then(Value::as_str)?.to_owned();
                    Some(VaultListItem {
                        sid,
                        title: e.get("title").and_then(Value::as_str).unwrap_or("").to_owned(),
                        cwd: e.get("cwd").and_then(Value::as_str).unwrap_or("").to_owned(),
                        first: e.get("first").and_then(Value::as_str).unwrap_or("").to_owned(),
                        end_ms: e.get("end").and_then(Value::as_u64).unwrap_or(0),
                        msg_count: e.get("n").and_then(Value::as_u64).unwrap_or(0) as usize,
                        gone_ms: e.get("gone").and_then(Value::as_u64).unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    (items, total_count, total_bytes)
}

pub(super) fn parse_vault_transcript_from_json(val: &Value) -> Option<VaultTranscriptUi> {
    let rec = val.get("rec")?;
    let sid = rec.get("sid").and_then(Value::as_str)?.to_owned();
    let msgs = rec
        .get("msgs")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|m| {
                    Some(VaultMsgUi {
                        role: m.get("r").and_then(Value::as_str).unwrap_or("c").to_owned(),
                        text: m.get("t").and_then(Value::as_str)?.to_owned(),
                        at_ms: m.get("at").and_then(Value::as_u64).unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(VaultTranscriptUi {
        sid,
        title: rec.get("title").and_then(Value::as_str).unwrap_or("").to_owned(),
        cwd: rec.get("cwd").and_then(Value::as_str).unwrap_or("").to_owned(),
        start_ms: rec.get("start").and_then(Value::as_u64).unwrap_or(0),
        end_ms: rec.get("end").and_then(Value::as_u64).unwrap_or(0),
        gone_ms: rec.get("gone").and_then(Value::as_u64).unwrap_or(0),
        msgs,
    })
}

pub(super) fn parse_vault_report_from_json(val: &Value) -> PromptReportUi {
    let mut by: Vec<(String, usize)> = val
        .get("by")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .map(|(k, v)| (k.clone(), v.as_u64().unwrap_or(0) as usize))
                .collect()
        })
        .unwrap_or_default();
    by.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let examples = val
        .get("examples")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|e| {
                    Some(PromptReportExampleUi {
                        text: e.get("t").and_then(Value::as_str)?.to_owned(),
                        ph: e.get("ph").and_then(Value::as_u64).unwrap_or(0) as usize,
                        hint: e.get("hint").and_then(Value::as_str).unwrap_or("vague").to_owned(),
                        phrase: e.get("phrase").and_then(Value::as_str).unwrap_or("").to_owned(),
                        n: e.get("n").and_then(Value::as_u64).unwrap_or(0) as usize,
                        at_ms: e.get("at").and_then(Value::as_u64).unwrap_or(0),
                        title: e.get("title").and_then(Value::as_str).unwrap_or("").to_owned(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    PromptReportUi {
        loaded: true,
        loading: false,
        error: None,
        n: val.get("n").and_then(Value::as_u64).unwrap_or(0) as usize,
        clear: val.get("clear").and_then(Value::as_u64).unwrap_or(0) as usize,
        pct: val.get("pct").and_then(Value::as_u64).map(|v| v as u32),
        convs: val.get("convs").and_then(Value::as_u64).unwrap_or(0) as usize,
        by,
        examples,
    }
}

pub(super) fn parse_mac_drawer_from_json(val: &Value) -> MacDrawerState {
    let gb = 1024.0 * 1024.0 * 1024.0;
    let swap_used_gb = (val
        .get("mem")
        .and_then(|m| m.get("swapUsed").or_else(|| m.get("swap_used")))
        .and_then(Value::as_u64)
        .unwrap_or(0) as f64
        / gb) as f32;
    let swap_total_gb = (val
        .get("mem")
        .and_then(|m| m.get("swapTotal").or_else(|| m.get("swap_total")))
        .and_then(Value::as_u64)
        .unwrap_or(0) as f64
        / gb) as f32;
    let mem_pressure = val
        .get("mem")
        .and_then(|m| m.get("pressure"))
        .and_then(Value::as_str)
        .unwrap_or("normal")
        .to_owned();
    let disk_free_gb = (val
        .get("disk")
        .and_then(|d| d.get("free"))
        .and_then(Value::as_u64)
        .unwrap_or(0) as f64
        / gb) as f32;
    let disk_total_gb = (val
        .get("disk")
        .and_then(|d| d.get("total"))
        .and_then(Value::as_u64)
        .unwrap_or(0) as f64
        / gb) as f32;
    let cpu_cores = val
        .get("cpu")
        .and_then(|c| c.get("cores"))
        .and_then(Value::as_u64)
        .unwrap_or(1) as usize;
    let cpu_load = val
        .get("cpu")
        .and_then(|c| c.get("load"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0) as f32;
    let auto_close_hours = val
        .get("auto")
        .and_then(|a| a.get("hours"))
        .and_then(Value::as_u64)
        .unwrap_or(0) as u8;
    let claude_procs = val
        .get("claude")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|p| {
                    Some(SysProcRow {
                        name: p
                            .get("title")
                            .or_else(|| p.get("name"))
                            .and_then(Value::as_str)?
                            .to_owned(),
                        pid: p.get("pid").and_then(Value::as_u64).unwrap_or(0) as u32,
                        start: p.get("start").and_then(Value::as_u64).unwrap_or(0),
                        count: 1,
                        cpu: p.get("cpu").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                        mem_bytes: p.get("mem").and_then(Value::as_u64).unwrap_or(0),
                        can_quit: true,
                        busy: p.get("busy").and_then(Value::as_bool).unwrap_or(false),
                        idle_sec: p.get("idle").and_then(Value::as_u64).unwrap_or(0),
                        dir: p.get("dir").and_then(Value::as_str).unwrap_or("").to_owned(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let apps = val
        .get("apps")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    Some(SysProcRow {
                        name: a.get("name").and_then(Value::as_str)?.to_owned(),
                        pid: 0,
                        start: 0,
                        count: a.get("count").and_then(Value::as_u64).unwrap_or(1) as usize,
                        cpu: a.get("cpu").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                        mem_bytes: a.get("mem").and_then(Value::as_u64).unwrap_or(0),
                        can_quit: a.get("quit").and_then(Value::as_bool).unwrap_or(false),
                        busy: false,
                        idle_sec: 0,
                        dir: String::new(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let dev_servers = val
        .get("devServers")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|d| {
                    Some(DevServerUi {
                        pid: d.get("pid").and_then(Value::as_u64).unwrap_or(0) as u32,
                        start: d.get("start").and_then(Value::as_u64).unwrap_or(0),
                        label: d.get("label").and_then(Value::as_str)?.to_owned(),
                        ports: d
                            .get("ports")
                            .and_then(Value::as_array)
                            .map(|ps| ps.iter().filter_map(Value::as_u64).map(|p| p as u16).collect())
                            .unwrap_or_default(),
                        dir: d.get("dir").and_then(Value::as_str).unwrap_or("").to_owned(),
                        up_sec: d.get("up").and_then(Value::as_u64).unwrap_or(0),
                        cpu: d.get("cpu").and_then(Value::as_i64).unwrap_or(0),
                        mem_bytes: d.get("mem").and_then(Value::as_u64).unwrap_or(0),
                        conns: d.get("conns").and_then(Value::as_u64).unwrap_or(0) as u32,
                        idle_sec: d.get("idle").and_then(Value::as_u64).unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let cleanups = val
        .get("cleanups")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|c| {
                    Some(CleanupRowUi {
                        id: c.get("id").and_then(Value::as_str)?.to_owned(),
                        title: c.get("title").and_then(Value::as_str).unwrap_or("").to_owned(),
                        note: c.get("note").and_then(Value::as_str).unwrap_or("").to_owned(),
                        size_bytes: c.get("size").and_then(Value::as_u64).unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    MacDrawerState {
        loading: false,
        swap_used_gb,
        swap_total_gb,
        mem_pressure,
        disk_free_gb,
        disk_total_gb,
        cpu_cores,
        cpu_load,
        auto_close_hours,
        claude_procs,
        apps,
        dev_servers,
        cleanups,
        ..Default::default()
    }
}

pub(super) fn parse_stranded_from_json(val: &Value) -> (Vec<StrandedItemUi>, usize) {
    let repos = val.get("repos").and_then(Value::as_u64).unwrap_or(0) as usize;
    let items = val
        .get("items")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|it| {
                    Some(StrandedItemUi {
                        id: it.get("id").and_then(Value::as_str)?.to_owned(),
                        path: it
                            .get("path")
                            .or_else(|| it.get("dir"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                        repo: it.get("repo").and_then(Value::as_str).unwrap_or("").to_owned(),
                        branch: it.get("branch").and_then(Value::as_str).unwrap_or("").to_owned(),
                        main: it.get("main").and_then(Value::as_bool).unwrap_or(false),
                        locked: it.get("locked").and_then(Value::as_bool).unwrap_or(false),
                        dirty: it.get("dirty").and_then(Value::as_u64).unwrap_or(0) as usize,
                        ahead: it.get("ahead").and_then(Value::as_u64).unwrap_or(0) as u32,
                        stashes: it.get("stashes").and_then(Value::as_u64).unwrap_or(0) as usize,
                        ok: it.get("ok").and_then(Value::as_bool).unwrap_or(true),
                        in_use: it.get("inUse").and_then(Value::as_bool).unwrap_or(false),
                        removable: it.get("removable").and_then(Value::as_bool).unwrap_or(false),
                        work: it.get("work").and_then(Value::as_bool).unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    (items, repos)
}

pub(super) fn parse_quota_windows(a: &Value) -> Vec<QuotaWindowUi> {
    let mut out = Vec::new();
    if let Some(arr) = a
        .get("windows")
        .or_else(|| a.get("rows"))
        .and_then(Value::as_array)
    {
        for item in arr {
            let Some(pct) = item
                .get("pct")
                .or_else(|| item.get("used"))
                .or_else(|| item.get("utilization"))
                .and_then(Value::as_f64)
            else {
                continue;
            };
            let key = item
                .get("key")
                .or_else(|| item.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let label = item
                .get("label")
                .or_else(|| item.get("name"))
                .and_then(Value::as_str)
                .unwrap_or(key.as_str())
                .to_owned();
            let resets_at_ms = item
                .get("resetsAt")
                .or_else(|| item.get("resets_at"))
                .or_else(|| item.get("resetAt"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            out.push(QuotaWindowUi {
                key,
                label,
                pct: pct.clamp(0.0, 100.0) as f32,
                resets_at_ms,
            });
        }
        return out;
    }

    // Fallback for object-shaped usage payloads (`usage.fiveHour` / `usage.weekly` / `pct`).
    let src = a.get("usage").or_else(|| a.get("limits")).unwrap_or(a);
    for (field, key) in [
        ("fiveHour", "session"),
        ("session", "session"),
        ("weekly", "weekly"),
        ("week", "weekly"),
    ] {
        if out.iter().any(|w| w.key == key) {
            continue;
        }
        if let Some(w) = src.get(field)
            && let Some(pct) = w
                .as_f64()
                .or_else(|| w.get("pct").or_else(|| w.get("used")).and_then(Value::as_f64))
        {
            out.push(QuotaWindowUi {
                key: key.to_owned(),
                label: key.to_owned(),
                pct: pct.clamp(0.0, 100.0) as f32,
                resets_at_ms: w
                    .get("resetsAt")
                    .or_else(|| w.get("resetAt"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
            });
        }
    }
    if out.is_empty()
        && let Some(pct) = a.get("pct").and_then(Value::as_f64)
    {
        out.push(QuotaWindowUi {
            key: "session".to_owned(),
            label: "5h".to_owned(),
            pct: pct.clamp(0.0, 100.0) as f32,
            resets_at_ms: 0,
        });
    }
    out
}

pub(super) fn parse_ai_slots(arr: Option<&Vec<Value>>) -> Vec<AiAccountEntry> {
    arr.map(|list| {
        list.iter()
            .filter_map(|a| {
                let slug = a
                    .get("slug")
                    .or_else(|| a.get("name"))
                    .and_then(Value::as_str)?
                    .to_owned();
                Some(AiAccountEntry {
                    slug,
                    label: a.get("label").and_then(Value::as_str).unwrap_or("").to_owned(),
                    email: a.get("email").and_then(Value::as_str).unwrap_or("").to_owned(),
                    plan: a.get("plan").and_then(Value::as_str).unwrap_or("").to_owned(),
                    active: a.get("active").and_then(Value::as_bool).unwrap_or(false),
                    has_credentials: a
                        .get("hasCredentials")
                        .and_then(Value::as_bool)
                        .unwrap_or(true),
                    note: a.get("note").and_then(Value::as_str).unwrap_or("").to_owned(),
                    windows: parse_quota_windows(a),
                })
            })
            .collect()
    })
    .unwrap_or_default()
}

pub(super) fn resolve_ai_error_code(i18n: &I18nStore, code: &str) -> Option<String> {
    if code.is_empty() {
        return None;
    }
    let clean: String = code
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    if clean.is_empty() {
        return None;
    }
    for prefix in ["server.ai", "server.account"] {
        let key = format!("{prefix}.{clean}");
        let val = i18n.tr_vars(&key, &[("app", "Antigravity"), ("n", "1")]);
        if val != key && !val.trim().is_empty() {
            return Some(val);
        }
    }
    None
}

pub(super) fn parse_ai_accounts_from_json(val: &Value) -> BridgeAsyncResult {
    let claude = parse_ai_slots(val.get("accounts").and_then(Value::as_array));
    let claude_auto = val.get("auto").and_then(Value::as_bool).unwrap_or(false);
    let claude_move = val.get("move").and_then(Value::as_bool).unwrap_or(false);
    let claude_resume = val.get("resume").and_then(Value::as_bool).unwrap_or(false);

    let codex_v = val.get("codex");
    let codex = parse_ai_slots(codex_v.and_then(|c| c.get("accounts")).and_then(Value::as_array));
    let codex_auto = codex_v.and_then(|c| c.get("auto")).and_then(Value::as_bool).unwrap_or(false);
    let codex_seat_note = codex_v
        .and_then(|c| c.get("seat"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();

    let ag_v = val.get("ag");
    let ag = parse_ai_slots(ag_v.and_then(|g| g.get("accounts")).and_then(Value::as_array));
    let ag_auto = ag_v.and_then(|g| g.get("auto")).and_then(Value::as_bool).unwrap_or(false);
    let ag_away = ag_v.and_then(|g| g.get("away")).and_then(Value::as_bool).unwrap_or(false);
    let ag_pending = ag_v
        .and_then(|g| g.get("pending"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let ag_note = ag_v
        .and_then(|g| g.get("note"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();

    BridgeAsyncResult::AiAccountsData {
        claude,
        claude_auto,
        claude_move,
        claude_resume,
        codex,
        codex_auto,
        codex_seat_note,
        ag,
        ag_auto,
        ag_away,
        ag_pending,
        ag_note,
    }
}

pub(super) fn parse_phone_status_from_json(tun: &Value, push: Option<&Value>) -> BridgeAsyncResult {
    BridgeAsyncResult::PhoneStatus {
        lan_on: tun.get("lanOn").and_then(Value::as_bool).unwrap_or(false),
        lan_ip: tun
            .get("lanIp")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        tunnel_on: tun.get("on").and_then(Value::as_bool).unwrap_or(false),
        tunnel_state: tun
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or("off")
            .to_owned(),
        tunnel_url: tun
            .get("url")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        tunnel_domain: tun
            .get("domain")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        tunnel_error: tun
            .get("error")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        phone_approve: tun
            .get("phoneApprove")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        push_count: push
            .and_then(|p| p.get("count"))
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize,
        pin: tun
            .get("pin")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
    }
}

pub(super) fn build_in_process_ai_accounts(app_state: &AppState) -> BridgeAsyncResult {
    let mut view = app_state
        .claude_accounts
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .view();
    let codex_view = app_state
        .codex_accounts
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .view();
    let ag_view = app_state
        .ag_accounts
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .view();
    if let Some(obj) = view.as_object_mut() {
        obj.insert("codex".to_owned(), codex_view);
        obj.insert("ag".to_owned(), ag_view);
    }
    parse_ai_accounts_from_json(&view)
}

pub(super) fn build_in_process_phone_status(app_state: &AppState) -> BridgeAsyncResult {
    let lan_on = app_state.lan_is_on();
    let (tunnel_on, tunnel_domain, phone_approve) = {
        let prefs = app_state.prefs.lock().unwrap_or_else(|e| e.into_inner());
        (
            prefs.get("tunnel").and_then(Value::as_bool).unwrap_or(false),
            prefs
                .get("tunnelDomain")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            prefs
                .get("phoneApprove")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        )
    };
    let snap = app_state.tunnel.snapshot();
    let push_count = app_state
        .push
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .count();
    BridgeAsyncResult::PhoneStatus {
        lan_on,
        lan_ip: station_core::http::api::detect_private_lan_ipv4(),
        tunnel_on,
        tunnel_state: snap.state,
        tunnel_url: snap.url,
        tunnel_domain,
        tunnel_error: snap.error,
        phone_approve,
        push_count,
        pin: Some(app_state.auth.current_pin()),
    }
}

pub(super) fn merge_mac_drawer_telemetry(dst: &mut MacDrawerState, src: MacDrawerState) {
    dst.loading = false;
    dst.swap_used_gb = src.swap_used_gb;
    dst.swap_total_gb = src.swap_total_gb;
    dst.mem_pressure = src.mem_pressure;
    dst.disk_free_gb = src.disk_free_gb;
    dst.disk_total_gb = src.disk_total_gb;
    dst.cpu_cores = src.cpu_cores;
    dst.cpu_load = src.cpu_load;
    dst.auto_close_hours = src.auto_close_hours;
    dst.claude_procs = src.claude_procs;
    dst.apps = src.apps;
    dst.dev_servers = src.dev_servers;
    dst.cleanups = src.cleanups;
}

pub(super) fn collect_in_process_stranded_dirs(app_state: &AppState) -> (Vec<String>, Vec<String>) {
    let mut dirs = Vec::new();
    let mut in_use = Vec::new();
    {
        let office = app_state.office.lock().unwrap_or_else(|e| e.into_inner());
        dirs.extend(office.known_dirs.iter().cloned());
        for s in office.sessions.values() {
            if !s.cwd.is_empty() {
                dirs.push(s.cwd.clone());
                in_use.push(s.cwd.clone());
            }
        }
    }
    {
        let tasks = app_state.tasks.lock().unwrap_or_else(|e| e.into_inner());
        for t in tasks.list() {
            if !t.dir.is_empty() {
                dirs.push(t.dir.clone());
                in_use.push(t.dir.clone());
            }
        }
    }
    (dirs, in_use)
}

pub(super) fn redact_ai_mutate_body(mut body: Value) -> Value {
    if let Some(obj) = body.as_object_mut() {
        for key in ["label", "name"] {
            if let Some(val) = obj.get_mut(key)
                && let Some(s) = val.as_str()
            {
                *val = Value::String(station_core::redact::redact(s));
            }
        }
    }
    body
}

pub(super) fn is_valid_tunnel_host_input(host: &str) -> bool {
    if host.is_empty() || host.len() > 253 || !host.contains('.') {
        return false;
    }
    host.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}

pub(super) fn current_process_private_mb() -> f32 {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct ProcessMemoryCountersEx {
            cb: u32,
            page_fault_count: u32,
            peak_working_set_size: usize,
            working_set_size: usize,
            quota_peak_paged_pool_usage: usize,
            quota_paged_pool_usage: usize,
            quota_peak_non_paged_pool_usage: usize,
            quota_non_paged_pool_usage: usize,
            pagefile_usage: usize,
            peak_pagefile_usage: usize,
            private_usage: usize,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn K32GetProcessMemoryInfo(
                process: windows_sys::Win32::Foundation::HANDLE,
                ppsmem_counters: *mut ProcessMemoryCountersEx,
                cb: u32,
            ) -> i32;
        }
        let mut counters: ProcessMemoryCountersEx = unsafe { std::mem::zeroed() };
        counters.cb = std::mem::size_of::<ProcessMemoryCountersEx>() as u32;
        let ok = unsafe {
            K32GetProcessMemoryInfo(
                windows_sys::Win32::System::Threading::GetCurrentProcess(),
                &mut counters,
                counters.cb,
            )
        };
        if ok != 0 {
            let bytes = if counters.private_usage > 0 {
                counters.private_usage
            } else {
                counters.working_set_size
            };
            return (bytes as f64 / (1024.0 * 1024.0)) as f32;
        }
        0.0
    }
    #[cfg(not(windows))]
    {
        0.0
    }
}

