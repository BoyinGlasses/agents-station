use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const MAIN_MODELS: [&str; 3] = ["opus", "sonnet", ""];
pub const SUB_MODELS: [&str; 4] = ["", "sonnet", "haiku", "opus"];
pub const DEFAULT_SPLIT_NOTE: &str = "When a task has independent parts, delegate them to subagents in parallel so the main session stays focused.";
const SUB_KEY: &str = "CLAUDE_CODE_SUBAGENT_MODEL";
const FORCE_KEY: &str = "CLAUDE_CODE_SUBAGENT_MODEL_FORCE";
const OPEN_MARK: &str = "<!-- my-office:subagents -->";
const CLOSE_MARK: &str = "<!-- /my-office:subagents -->";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelConfigView {
    pub main: String,
    pub sub: String,
    pub force: bool,
}

pub fn models_of(settings: &Value) -> ModelConfigView {
    let main = settings
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let env = settings.get("env").and_then(Value::as_object);
    let sub_raw = env
        .and_then(|e| e.get(SUB_KEY))
        .and_then(Value::as_str)
        .unwrap_or("");
    let sub = if sub_raw == "inherit" { "" } else { sub_raw }.to_owned();
    let force_val = env
        .and_then(|e| e.get(FORCE_KEY))
        .and_then(Value::as_str)
        .unwrap_or("");
    let force = !sub.is_empty()
        && (force_val == "1" || force_val.eq_ignore_ascii_case("true"));
    ModelConfigView { main, sub, force }
}

pub fn with_models(
    settings: &Value,
    main: Option<&str>,
    sub: Option<&str>,
    force: Option<bool>,
) -> Value {
    let mut out = settings.as_object().cloned().unwrap_or_default();
    let mut env = out
        .get("env")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    if let Some(m) = main {
        if m.is_empty() {
            out.remove("model");
        } else {
            out.insert("model".to_owned(), Value::String(m.to_owned()));
        }
    }
    if let Some(s) = sub {
        if s.is_empty() {
            env.remove(SUB_KEY);
        } else {
            env.insert(SUB_KEY.to_owned(), Value::String(s.to_owned()));
        }
    }
    if force.is_some() || sub.is_some() {
        let eff_force = force.unwrap_or_else(|| models_of(settings).force);
        if eff_force && env.contains_key(SUB_KEY) {
            env.insert(FORCE_KEY.to_owned(), Value::String("1".to_owned()));
        } else {
            env.remove(FORCE_KEY);
        }
    }
    if env.is_empty() {
        out.remove("env");
    } else {
        out.insert("env".to_owned(), Value::Object(env));
    }
    Value::Object(out)
}

pub fn has_split(md: &str) -> bool {
    md.contains(OPEN_MARK)
}

pub fn with_split(md: &str, on: bool, note: &str) -> String {
    static BLOCK_RE: OnceLock<Regex> = OnceLock::new();
    let re = BLOCK_RE.get_or_init(|| {
        Regex::new(r"(?s)\n*<!-- my-office:subagents -->.*?<!-- /my-office:subagents -->\n?")
            .unwrap()
    });
    let stripped = re.replace_all(md, "\n");
    let trimmed = stripped.trim_end_matches('\n');
    if !on {
        if trimmed.trim().is_empty() {
            return String::new();
        }
        return format!("{trimmed}\n");
    }
    let body = format!("{OPEN_MARK}\n{}\n{CLOSE_MARK}\n", note.trim());
    if trimmed.trim().is_empty() {
        body
    } else {
        format!("{trimmed}\n\n{body}")
    }
}

pub fn default_claude_models() -> Vec<Value> {
    ["opus", "sonnet", "haiku"]
        .into_iter()
        .map(|id| {
            let mut m = Map::new();
            m.insert("id".to_owned(), Value::String(id.to_owned()));
            let mut chars = id.chars();
            let name = match chars.next() {
                Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
                None => String::new(),
            };
            m.insert("name".to_owned(), Value::String(name));
            Value::Object(m)
        })
        .collect()
}

/// Parses `opencode models` plain-text stdout into `[{ id, name }]`.
pub fn parse_opencode_models_output(stdout: &str) -> Vec<Value> {
    let mut out = Vec::new();
    for raw in stdout.lines() {
        let line = raw.trim();
        if line.is_empty()
            || line.starts_with('#')
            || line.contains(' ')
            || !line.contains('/')
        {
            continue;
        }
        let mut m = Map::new();
        m.insert("id".to_owned(), Value::String(line.to_owned()));
        m.insert("name".to_owned(), Value::String(line.to_owned()));
        out.push(Value::Object(m));
    }
    out
}

/// Parses Codex `model/list` JSON-RPC result into `[{ id, name }]`.
pub fn parse_codex_model_list(result: &Value) -> Vec<Value> {
    let arr = result
        .get("data")
        .or_else(|| result.get("models"))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut out = Vec::new();
    for item in arr {
        let Some(id) = item
            .get("id")
            .or_else(|| item.get("model"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let name = item
            .get("displayName")
            .or_else(|| item.get("name"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(id);
        let mut m = Map::new();
        m.insert("id".to_owned(), Value::String(id.to_owned()));
        m.insert("name".to_owned(), Value::String(name.to_owned()));
        out.push(Value::Object(m));
    }
    out
}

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

/// Queries live model list for `codex` (`codex app-server` `model/list`) or `opencode` (`opencode models`).
pub async fn fetch_live_agent_models(agent: &str, cwd: Option<&std::path::Path>) -> Vec<Value> {
    if let Some(p) = cwd
        && is_unc_or_network_path(&p.to_string_lossy())
    {
        return Vec::new();
    }
    if agent == "claude" {
        return default_claude_models();
    }
    if !matches!(agent, "codex" | "opencode") {
        return Vec::new();
    }

    static PROBE_SEM: OnceLock<tokio::sync::Semaphore> = OnceLock::new();
    static PROBE_CACHE: OnceLock<Mutex<HashMap<(String, String), (Instant, Vec<Value>)>>> =
        OnceLock::new();
    const CACHE_TTL: Duration = Duration::from_secs(30);

    let safe_cwd = cwd.filter(|p| {
        let s = p.to_string_lossy();
        !is_unc_or_network_path(&s) && p.is_dir()
    });
    let canonical_dir = safe_cwd
        .and_then(|p| std::fs::canonicalize(p).ok())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let cache_key = (agent.to_owned(), canonical_dir);
    let cache = PROBE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some((at, vals)) = guard.get(&cache_key)
        && at.elapsed() < CACHE_TTL
    {
        return vals.clone();
    }

    let sem = PROBE_SEM.get_or_init(|| tokio::sync::Semaphore::new(2));
    let Ok(_permit) = sem.acquire().await else {
        return Vec::new();
    };
    if let Ok(guard) = cache.lock()
        && let Some((at, vals)) = guard.get(&cache_key)
        && at.elapsed() < CACHE_TTL
    {
        return vals.clone();
    }

    let result = match agent {
        "codex" => {
            let Some(cli) = crate::state::tasks::resolve_agent_cli("codex") else {
                return Vec::new();
            };
            let (tx, _rx) = tokio::sync::mpsc::channel(8);
            let mut args = cli.args.clone();
            args.push("app-server".to_owned());
            let dir = safe_cwd
                .map(std::path::Path::to_path_buf)
                .unwrap_or_else(crate::config::home_dir);
            let Ok(rpc) = crate::store::agent_rpc::AgentRpcClient::spawn(
                crate::store::agent_rpc::RpcProtocolKind::CodexAppServer,
                &cli.file,
                &args,
                &dir,
                &[],
                tx,
            ) else {
                return Vec::new();
            };
            let timeout = Duration::from_secs(4);
            let _ = rpc
                .request(
                    "initialize",
                    serde_json::json!({ "clientInfo": { "name": "agents-station", "version": "0.1.0" } }),
                    Some(timeout),
                )
                .await;
            let _ = rpc.notify("initialized", None).await;
            let res = rpc
                .request("model/list", serde_json::json!({}), Some(timeout))
                .await
                .ok();
            rpc.close().await;
            res.as_ref().map(parse_codex_model_list).unwrap_or_default()
        }
        "opencode" => {
            let Some(cli) = crate::state::tasks::resolve_agent_cli("opencode") else {
                return Vec::new();
            };
            let mut args = cli.args;
            args.push("models".to_owned());
            let cwd_opt = safe_cwd.map(std::path::Path::to_path_buf);
            tokio::task::spawn_blocking(move || {
                let (code, out, _) = crate::state::bg_sessions::run_claude_cmd(
                    &cli.file,
                    &args,
                    cwd_opt.as_deref(),
                    &[],
                    Duration::from_secs(5),
                );
                if code == 0 {
                    parse_opencode_models_output(&out)
                } else {
                    Vec::new()
                }
            })
            .await
            .unwrap_or_default()
        }
        _ => Vec::new(),
    };

    if let Ok(mut guard) = cache.lock() {
        guard.retain(|_, (at, _)| at.elapsed() < CACHE_TTL);
        guard.insert(cache_key, (Instant::now(), result.clone()));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn model_settings_and_claude_md_split_round_trip() {
        let base = json!({ "other": 1 });
        let updated = with_models(&base, Some("opus"), Some("sonnet"), Some(true));
        let view = models_of(&updated);
        assert_eq!(view, ModelConfigView { main: "opus".into(), sub: "sonnet".into(), force: true });
        assert_eq!(updated["other"], 1);

        let cleared = with_models(&updated, Some(""), Some(""), None);
        assert!(cleared.get("model").is_none());
        assert!(cleared.get("env").is_none());

        let md = with_split("# My notes\n", true, "Use subagents.");
        assert!(has_split(&md));
        let removed = with_split(&md, false, "Use subagents.");
        assert!(!has_split(&removed));
        assert_eq!(removed, "# My notes\n");
    }

    #[tokio::test]
    async fn unc_paths_detected_and_rejected_by_fetch_live_agent_models() {
        assert!(is_unc_or_network_path(r"\\attacker\share"));
        assert!(is_unc_or_network_path("//attacker/share"));
        assert!(is_unc_or_network_path(r"\??\UNC\attacker\share"));
        assert!(!is_unc_or_network_path(r"D:\mystation\agents-station"));
        let out = fetch_live_agent_models("codex", Some(std::path::Path::new(r"\\attacker\share"))).await;
        assert!(out.is_empty());
    }

    #[test]
    fn is_unc_rejects_mixed_slash_and_nt_prefixes() {
        assert!(is_unc_or_network_path(r"/\attacker.example\share"));
        assert!(is_unc_or_network_path(r"\/attacker.example/share"));
        assert!(is_unc_or_network_path("/??/UNC/attacker.example/share"));
        assert!(is_unc_or_network_path(r"\?\UNC\attacker\share"));
        assert!(is_unc_or_network_path(r"\Device\Mup\attacker\share"));
        assert!(!is_unc_or_network_path(r"D:\mystation\agents-station"));
        assert!(!is_unc_or_network_path("/tmp/work"));
    }
}
