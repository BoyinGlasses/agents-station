use crate::atomic::{write_bytes_atomic, write_json_atomic};
use crate::config::home_dir;
use crate::state::sessions::{now_ms, one_line};
use crate::store::codex_accounts::{AiAccountSlot, is_safe_id};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

const SQLITE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_SQLITE_STDOUT: u64 = 16 * 1024 * 1024;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const KEY_TOKEN: &str = "antigravityUnifiedStateSync.oauthToken";
pub const KEY_STATUS: &str = "antigravityUnifiedStateSync.userStatus";
pub const KEY_PREFS: &str = "antigravityUnifiedStateSync.modelPreferences";

#[derive(Debug, Clone)]
pub enum PbVal<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
}

#[derive(Debug, Clone)]
pub struct PbField<'a> {
    pub f: u32,
    pub v: PbVal<'a>,
}

fn read_varint(buf: &[u8], mut i: usize) -> Option<(u64, usize)> {
    let mut n: u64 = 0;
    let mut shift = 0u32;
    while i < buf.len() {
        let c = buf[i];
        i += 1;
        n |= u64::from(c & 0x7f).checked_shl(shift)?;
        if c < 0x80 {
            return Some((n, i));
        }
        shift += 7;
        if shift >= 64 {
            return None;
        }
    }
    None
}

/// Parses wire-format protobuf fields without a schema (matching Oracle `pbFields`).
pub fn pb_fields(buf: &[u8]) -> Option<Vec<PbField<'_>>> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < buf.len() {
        let (k, next) = read_varint(buf, i)?;
        i = next;
        let f = (k >> 3) as u32;
        let w = (k & 7) as u8;
        if f == 0 {
            return None;
        }
        match w {
            0 => {
                let (v, next) = read_varint(buf, i)?;
                i = next;
                out.push(PbField {
                    f,
                    v: PbVal::Varint(v),
                });
            }
            1 => {
                if i + 8 > buf.len() {
                    return None;
                }
                out.push(PbField {
                    f,
                    v: PbVal::Bytes(&buf[i..i + 8]),
                });
                i += 8;
            }
            2 => {
                let (len, next) = read_varint(buf, i)?;
                i = next;
                let end = i.checked_add(len as usize)?;
                if end > buf.len() {
                    return None;
                }
                out.push(PbField {
                    f,
                    v: PbVal::Bytes(&buf[i..end]),
                });
                i = end;
            }
            5 => {
                if i + 4 > buf.len() {
                    return None;
                }
                out.push(PbField {
                    f,
                    v: PbVal::Bytes(&buf[i..i + 4]),
                });
                i += 4;
            }
            _ => return None,
        }
    }
    Some(out)
}

fn pb_bytes<'a>(fields: &'a [PbField<'a>], num: u32) -> Option<&'a [u8]> {
    fields.iter().find_map(|x| match (&x.v, x.f == num) {
        (PbVal::Bytes(b), true) => Some(*b),
        _ => None,
    })
}

fn pb_varint(fields: &[PbField<'_>], num: u32) -> Option<u64> {
    fields.iter().find_map(|x| match (&x.v, x.f == num) {
        (PbVal::Varint(n), true) => Some(*n),
        _ => None,
    })
}

fn pb_text(fields: &[PbField<'_>], num: u32) -> String {
    pb_bytes(fields, num)
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_default()
}

pub fn unwrap_sync_value(value: &str) -> HashMap<String, Vec<u8>> {
    let mut map = HashMap::new();
    let Ok(raw) = STANDARD.decode(value.trim()) else {
        return map;
    };
    let Some(root) = pb_fields(&raw) else {
        return map;
    };
    for entry in root {
        if entry.f != 1 {
            continue;
        }
        let PbVal::Bytes(eb) = entry.v else {
            continue;
        };
        let Some(ef) = pb_fields(eb) else {
            continue;
        };
        let name = pb_text(&ef, 1);
        let Some(val_wrap) = pb_bytes(&ef, 2).and_then(pb_fields) else {
            continue;
        };
        let inner_b64 = pb_text(&val_wrap, 1);
        if let Ok(decoded) = STANDARD.decode(inner_b64.trim()) {
            map.insert(name, decoded);
        }
    }
    map
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgToken {
    pub access: String,
    pub refresh: String,
    pub expires: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgModelQuota {
    pub id: String,
    pub remaining: Option<u64>,
    pub reset_at: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgStatus {
    pub name: String,
    pub email: String,
    pub tier: String,
    pub tier_name: String,
    pub models: Vec<AgModelQuota>,
}

pub fn token_of(value: &str) -> Option<AgToken> {
    let map = unwrap_sync_value(value);
    let raw = map.get("oauthTokenInfoSentinelKey")?;
    if raw.is_empty() {
        return None;
    }
    let fields = pb_fields(raw)?;
    let expires = pb_bytes(&fields, 4)
        .and_then(pb_fields)
        .and_then(|ef| pb_varint(&ef, 1))
        .unwrap_or(0)
        .saturating_mul(1000);
    Some(AgToken {
        access: pb_text(&fields, 1),
        refresh: pb_text(&fields, 3),
        expires,
    })
}

pub fn status_of(value: &str) -> Option<AgStatus> {
    let map = unwrap_sync_value(value);
    let raw = map.get("userStatusSentinelKey")?;
    if raw.is_empty() {
        return None;
    }
    let fields = pb_fields(raw)?;
    let plan_fields = pb_bytes(&fields, 36).and_then(pb_fields).unwrap_or_default();
    let mut models = Vec::new();
    for entry in &fields {
        if entry.f != 33 {
            continue;
        }
        let PbVal::Bytes(mb) = entry.v else {
            continue;
        };
        let Some(mf) = pb_fields(mb) else {
            continue;
        };
        let id = pb_text(&mf, 1);
        if id.is_empty() {
            continue;
        }
        let remaining = pb_varint(&mf, 2);
        let reset_at = pb_bytes(&mf, 3)
            .and_then(pb_fields)
            .and_then(|rf| pb_varint(&rf, 1))
            .or_else(|| pb_varint(&mf, 3));
        models.push(AgModelQuota {
            id,
            remaining,
            reset_at,
        });
    }
    Some(AgStatus {
        name: pb_text(&fields, 3),
        email: pb_text(&fields, 7),
        tier: pb_text(&plan_fields, 1),
        tier_name: pb_text(&plan_fields, 2),
        models,
    })
}

fn sha256_prefix(bytes: &[u8], hex_chars: usize) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let take = (hex_chars / 2).min(digest.len());
    let mut out = String::with_capacity(take * 2);
    for byte in &digest[..take] {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn sha256_file_prefix(path: &Path, hex_chars: usize) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let take = (hex_chars / 2).min(digest.len());
    let mut out = String::with_capacity(take * 2);
    for byte in &digest[..take] {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    Ok(out)
}

fn copy_file_atomic(src: &Path, dst: &Path) -> std::io::Result<()> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let name = dst
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("state.vscdb");
    let tmp = dst.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    std::fs::copy(src, &tmp)?;
    if let Err(err) = std::fs::rename(&tmp, dst) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

fn sql_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn is_sqlite_header(bytes: &[u8]) -> bool {
    bytes.starts_with(b"SQLite format 3\0")
}

/// Checks the 16-byte SQLite magic header without loading the entire file into RAM.
pub fn has_sqlite_magic(path: &Path) -> bool {
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let mut header = [0u8; 16];
    f.read_exact(&mut header).is_ok() && is_sqlite_header(&header)
}

fn wait_with_timeout(child: &mut Child, timeout: Duration) -> Option<ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => return None,
        }
    }
}

fn sqlite_read_args() -> [&'static str; 4] {
    ["-readonly", "-json", "-cmd", ".timeout 2000"]
}

fn sqlite_write_args() -> [&'static str; 2] {
    ["-cmd", ".timeout 2000"]
}

fn resolve_sqlite3_bin_with(
    path_lookup: Option<PathBuf>,
    winget_packages: Option<&Path>,
    extra_candidates: &[&Path],
) -> Option<PathBuf> {
    if let Some(p) = path_lookup.filter(|p| p.is_file()) {
        return Some(p);
    }
    if let Some(pkg_dir) = winget_packages
        && let Ok(entries) = std::fs::read_dir(pkg_dir)
    {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let pt = p.join("platform-tools").join("sqlite3.exe");
            if pt.is_file() {
                return Some(pt);
            }
            let name = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if name.contains("sqlite") {
                let direct = p.join("sqlite3.exe");
                if direct.is_file() {
                    return Some(direct);
                }
            }
        }
    }
    extra_candidates
        .iter()
        .copied()
        .find(|p| p.is_file())
        .map(Path::to_path_buf)
}

fn resolve_sqlite3_bin() -> Option<PathBuf> {
    let from_path = crate::store::cli_command::find_in_path(&["sqlite3.exe", "sqlite3"])
        .map(|r| r.file);
    #[cfg(windows)]
    {
        let winget = std::env::var_os("LOCALAPPDATA")
            .map(|l| PathBuf::from(l).join("Microsoft").join("WinGet").join("Packages"));
        let extra = [Path::new(r"C:\sqlite\sqlite3.exe")];
        resolve_sqlite3_bin_with(from_path, winget.as_deref(), &extra)
    }
    #[cfg(not(windows))]
    {
        resolve_sqlite3_bin_with(from_path, None, &[])
    }
}

fn sqlite_read_keys(vscdb: &Path, keys: &[&str]) -> Option<HashMap<String, String>> {
    let bin = resolve_sqlite3_bin()?;
    let key_list = keys.iter().map(|k| sql_quote(k)).collect::<Vec<_>>().join(", ");
    let query = format!(
        "SELECT key, CAST(value AS TEXT) AS value FROM ItemTable WHERE key IN ({key_list})"
    );
    let mut cmd = Command::new(&bin);
    cmd.args(sqlite_read_args())
        .arg(vscdb)
        .arg(&query)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd.spawn().ok()?;
    let stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.take(MAX_SQLITE_STDOUT).read_to_end(&mut buf);
        buf
    });

    let status = wait_with_timeout(&mut child, SQLITE_TIMEOUT)?;
    let out_bytes = reader.join().ok()?;
    if !status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out_bytes);
    let rows: Vec<Value> = if text.trim().is_empty() {
        Vec::new()
    } else {
        serde_json::from_str(text.trim()).ok()?
    };
    let mut map = HashMap::new();
    for row in rows {
        if let (Some(k), Some(v)) = (
            row.get("key").and_then(Value::as_str),
            row.get("value").and_then(Value::as_str),
        ) {
            map.insert(k.to_owned(), v.to_owned());
        }
    }
    Some(map)
}

fn sqlite_write_keys(vscdb: &Path, set: &[(&str, &str)]) -> bool {
    use std::io::Write;
    let mut sql = String::from("BEGIN;\n");
    for (k, v) in set {
        sql.push_str(&format!(
            "INSERT OR REPLACE INTO ItemTable (key, value) VALUES ({}, {});\n",
            sql_quote(k),
            sql_quote(v)
        ));
    }
    sql.push_str("COMMIT;\n");

    let Some(bin) = resolve_sqlite3_bin() else {
        return false;
    };
    let mut cmd = Command::new(&bin);
    cmd.args(sqlite_write_args())
        .arg(vscdb)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = std::thread::spawn(move || {
            let _ = stdin.write_all(sql.as_bytes());
        });
    }
    wait_with_timeout(&mut child, SQLITE_TIMEOUT).is_some_and(|s| s.success())
}

fn default_vscdb_path() -> PathBuf {
    if let Ok(ov) = std::env::var("ANTIGRAVITY_VSCDB")
        && !ov.trim().is_empty()
    {
        return PathBuf::from(ov);
    }
    let appdata = std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| home_dir().join("AppData").join("Roaming"));
    let ide_path = appdata
        .join("Antigravity IDE")
        .join("User")
        .join("globalStorage")
        .join("state.vscdb");
    if ide_path.is_file() {
        return ide_path;
    }
    appdata
        .join("Antigravity")
        .join("User")
        .join("globalStorage")
        .join("state.vscdb")
}

fn detect_antigravity_ide_running() -> bool {
    let mut sys = sysinfo::System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    sys.processes().values().any(|p| {
        let name = p.name().to_string_lossy().to_ascii_lowercase();
        name.contains("antigravity")
    })
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct AgAccountsFile {
    auto: bool,
    #[serde(default)]
    away: bool,
    #[serde(default)]
    pending: Option<String>,
    accounts: Vec<AiAccountSlot>,
    #[serde(default)]
    tokens: HashMap<String, String>,
    #[serde(default)]
    statuses: HashMap<String, String>,
}

pub struct AntigravityAccounts {
    file: PathBuf,
    snapshots_dir: PathBuf,
    vscdb_path: PathBuf,
    data: AgAccountsFile,
    seat_id: Option<String>,
    note: String,
    ide_running_override: Option<bool>,
}

impl AntigravityAccounts {
    pub fn load(data_dir: &Path) -> Self {
        Self::load_with_vscdb(data_dir, default_vscdb_path())
    }

    pub fn load_with_vscdb(data_dir: &Path, vscdb_path: PathBuf) -> Self {
        let file = data_dir.join("antigravity-accounts.json");
        let snapshots_dir = data_dir.join("antigravity-accounts");
        let mut data = std::fs::read_to_string(&file)
            .ok()
            .and_then(|s| serde_json::from_str::<AgAccountsFile>(&s).ok())
            .unwrap_or_default();
        data.accounts.retain(|a| is_safe_id(&a.slug));
        data.tokens.retain(|k, _| is_safe_id(k));
        data.statuses.retain(|k, _| is_safe_id(k));
        if data.pending.as_deref().is_some_and(|p| !is_safe_id(p)) {
            data.pending = None;
        }
        let seat_id = data
            .accounts
            .iter()
            .find(|a| a.active)
            .map(|a| a.slug.clone());
        let is_default_path = vscdb_path == default_vscdb_path();
        Self {
            file,
            snapshots_dir,
            vscdb_path,
            data,
            seat_id,
            note: String::new(),
            ide_running_override: if is_default_path { None } else { Some(false) },
        }
    }

    pub fn set_ide_running_for_test(&mut self, running: bool) {
        self.ide_running_override = Some(running);
    }

    fn is_ide_running(&self) -> bool {
        self.ide_running_override
            .unwrap_or_else(detect_antigravity_ide_running)
    }

    fn snapshot_file(&self, id: &str) -> Option<PathBuf> {
        is_safe_id(id).then(|| self.snapshots_dir.join(id).join("state.vscdb"))
    }

    fn backup_file(&self) -> PathBuf {
        self.snapshots_dir.join("state-before-switch.vscdb")
    }

    fn persist(&self) {
        let _ = write_json_atomic(&self.file, &self.data);
    }

    /// Reads `state.vscdb` (via `sqlite3` + protobuf if SQLite + CLI available,
    /// otherwise raw snapshot digest), records/updates the signed-in seat account,
    /// and saves a clean copy under `data_dir/antigravity-accounts/<id>/state.vscdb`.
    pub fn sync_vscdb(&mut self) {
        let Ok(meta) = std::fs::metadata(&self.vscdb_path) else {
            self.note = "noDb".to_owned();
            return;
        };
        if meta.len() == 0 {
            self.note = "noDb".to_owned();
            return;
        }
        let Ok(file_digest) = sha256_file_prefix(&self.vscdb_path, 16) else {
            self.note = "noDb".to_owned();
            return;
        };
        self.note.clear();

        let mut token_raw = String::new();
        let mut status_raw = String::new();
        let mut parsed_email = String::new();
        let mut parsed_name = String::new();
        let mut parsed_plan = String::new();
        let key: String;

        if has_sqlite_magic(&self.vscdb_path) {
            if let Some(vals) = sqlite_read_keys(&self.vscdb_path, &[KEY_TOKEN, KEY_STATUS]) {
                token_raw = vals.get(KEY_TOKEN).cloned().unwrap_or_default();
                status_raw = vals.get(KEY_STATUS).cloned().unwrap_or_default();
                if let Some(st) = status_of(&status_raw) {
                    parsed_email = st.email;
                    parsed_name = st.name;
                    parsed_plan = if st.tier_name.is_empty() {
                        st.tier
                    } else {
                        st.tier_name
                    };
                }
                if let Some(tok) = token_of(&token_raw)
                    && !tok.refresh.is_empty()
                {
                    key = sha256_prefix(tok.refresh.as_bytes(), 16);
                } else {
                    key = file_digest;
                }
            } else {
                if resolve_sqlite3_bin().is_none() {
                    self.note = "sqlite3Missing".to_owned();
                }
                key = file_digest;
            }
        } else {
            key = file_digest;
        }

        let slug = if let Some(idx) = self.data.accounts.iter().position(|a| {
            (!a.key.is_empty() && a.key == key)
                || (!parsed_email.is_empty() && a.email == parsed_email)
        }) {
            let a = &mut self.data.accounts[idx];
            a.key = key.clone();
            if !parsed_email.is_empty() {
                a.email = parsed_email;
            }
            if !parsed_name.is_empty() {
                a.name = parsed_name;
            }
            if !parsed_plan.is_empty() {
                a.plan = parsed_plan;
            }
            a.at = now_ms();
            a.slug.clone()
        } else {
            let mut s = key.chars().take(10).collect::<String>();
            while self.data.accounts.iter().any(|a| a.slug == s) {
                s.push('x');
            }
            self.data.accounts.push(AiAccountSlot {
                slug: s.clone(),
                label: String::new(),
                email: parsed_email,
                active: true,
                later: false,
                key,
                name: parsed_name,
                plan: parsed_plan,
                note: String::new(),
                at: now_ms(),
            });
            s
        };

        if !token_raw.is_empty() {
            self.data.tokens.insert(slug.clone(), token_raw);
        }
        if !status_raw.is_empty() {
            self.data.statuses.insert(slug.clone(), status_raw);
        }
        if let Some(snap_path) = self.snapshot_file(&slug) {
            let _ = copy_file_atomic(&self.vscdb_path, &snap_path);
        }

        for a in &mut self.data.accounts {
            a.active = a.slug == slug;
        }
        self.seat_id = Some(slug);
        self.persist();
    }

    pub fn view(&self) -> Value {
        json!({
            "note": self.note,
            "auto": self.data.auto,
            "away": self.data.away,
            "now": self.seat_id,
            "pending": self.data.pending,
            "accounts": self.data.accounts,
        })
    }

    fn target_id<'a>(body: &'a Value) -> &'a str {
        body.get("id")
            .or_else(|| body.get("slug"))
            .and_then(Value::as_str)
            .unwrap_or("")
    }

    pub fn mutate(&mut self, action: &str, body: &Value) -> Value {
        match action {
            "auto" => {
                if let Some(on) = body.get("on").and_then(Value::as_bool) {
                    self.data.auto = on;
                } else {
                    self.data.auto = !self.data.auto;
                }
                if let Some(away) = body.get("away").and_then(Value::as_bool) {
                    self.data.away = away;
                }
                self.persist();
                json!({ "ok": true, "auto": self.data.auto, "away": self.data.away })
            }
            "add" => {
                self.sync_vscdb();
                let label: String = one_line(
                    body.get("label")
                        .and_then(Value::as_str)
                        .unwrap_or("Antigravity"),
                )
                .chars()
                .take(24)
                .collect();
                let mut n = self.data.accounts.len() + 1;
                let slug = loop {
                    let cand = format!("ag-{n}");
                    if !self.data.accounts.iter().any(|a| a.slug == cand) {
                        break cand;
                    }
                    n += 1;
                };
                self.data.accounts.push(AiAccountSlot {
                    slug: slug.clone(),
                    label,
                    email: body
                        .get("email")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    active: self.data.accounts.is_empty(),
                    later: false,
                    at: now_ms(),
                    ..Default::default()
                });
                self.persist();
                json!({ "ok": true, "id": slug, "slug": slug })
            }
            "use" => {
                let target = Self::target_id(body).to_owned();
                if !is_safe_id(&target) {
                    return json!({ "ok": false, "code": "badId" });
                }
                if !self.data.accounts.iter().any(|a| a.slug == target) {
                    return json!({ "ok": false, "code": "noAccount" });
                }
                if self.seat_id.as_deref() == Some(target.as_str()) {
                    self.data.pending = None;
                    self.persist();
                    return json!({ "ok": true, "same": true, "id": target });
                }

                let restart = body.get("restart").and_then(Value::as_bool).unwrap_or(false);
                let when_closed = body
                    .get("when_closed")
                    .or_else(|| body.get("whenClosed"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if self.is_ide_running() && !restart {
                    if when_closed {
                        self.data.pending = Some(target.clone());
                        self.persist();
                        return json!({ "ok": true, "deferred": true, "pending": target });
                    }
                    return json!({
                        "ok": false,
                        "code": "ideOpen",
                        "id": target,
                        "pending": self.data.pending,
                    });
                }

                let snap_path = self.snapshot_file(&target);
                let has_snap = snap_path.as_ref().is_some_and(|p| p.is_file());
                let is_sqlite = has_sqlite_magic(&self.vscdb_path);
                let has_sql_token = is_sqlite && self.data.tokens.contains_key(&target);
                if !has_snap && !has_sql_token {
                    return json!({ "ok": false, "code": "noCopy" });
                }

                // Back up current state.vscdb (and save back into outgoing seat snapshot).
                if self.vscdb_path.is_file() {
                    let _ = copy_file_atomic(&self.vscdb_path, &self.backup_file());
                    if let Some(cur_id) = &self.seat_id
                        && let Some(cur_snap) = self.snapshot_file(cur_id)
                    {
                        let _ = copy_file_atomic(&self.vscdb_path, &cur_snap);
                    }
                }

                // Prefer SQLite key update when token/status + sqlite3 are available; else swap snapshot file atomically.
                let mut wrote = false;
                if has_sql_token
                    && let Some(tok) = self.data.tokens.get(&target)
                {
                    let mut pairs = vec![(KEY_TOKEN, tok.as_str())];
                    if let Some(st) = self.data.statuses.get(&target) {
                        pairs.push((KEY_STATUS, st.as_str()));
                    }
                    wrote = sqlite_write_keys(&self.vscdb_path, &pairs);
                }
                if !wrote {
                    let Some(snap) = snap_path.filter(|p| p.is_file()) else {
                        return json!({ "ok": false, "code": "writeFailed" });
                    };
                    if copy_file_atomic(&snap, &self.vscdb_path).is_err() {
                        return json!({ "ok": false, "code": "writeFailed" });
                    }
                }

                let from = self.seat_id.clone();
                self.seat_id = Some(target.clone());
                self.data.pending = None;
                for a in &mut self.data.accounts {
                    a.active = a.slug == target;
                }
                self.persist();
                json!({ "ok": true, "id": target, "from": from })
            }
            "rename" => {
                let target = Self::target_id(body);
                if !is_safe_id(target) {
                    return json!({ "ok": false, "code": "badId" });
                }
                let label: String = one_line(body.get("label").and_then(Value::as_str).unwrap_or(""))
                    .chars()
                    .take(24)
                    .collect();
                let mut found = false;
                for a in &mut self.data.accounts {
                    if a.slug == target && !label.is_empty() {
                        a.label = label.clone();
                        found = true;
                    }
                }
                self.persist();
                json!({ "ok": found })
            }
            "remove" => {
                let target = Self::target_id(body);
                if !is_safe_id(target) {
                    return json!({ "ok": false, "code": "badId" });
                }
                if !self.data.accounts.iter().any(|a| a.slug == target) {
                    return json!({ "ok": false, "code": "noAccount" });
                }
                if self.seat_id.as_deref() == Some(target) {
                    return json!({ "ok": false, "code": "inSeat" });
                }
                self.data.accounts.retain(|a| a.slug != target);
                self.data.tokens.remove(target);
                self.data.statuses.remove(target);
                if self.data.pending.as_deref() == Some(target) {
                    self.data.pending = None;
                }
                let dir = self.snapshots_dir.join(target);
                if dir.is_dir() {
                    let _ = std::fs::remove_dir_all(&dir);
                }
                self.persist();
                json!({ "ok": true })
            }
            "order" => {
                if let Some(arr) = body.get("order").and_then(Value::as_array) {
                    let order: Vec<&str> = arr.iter().filter_map(Value::as_str).collect();
                    self.data.accounts.sort_by_key(|a| {
                        order
                            .iter()
                            .position(|&s| s == a.slug)
                            .unwrap_or(usize::MAX)
                    });
                    self.persist();
                }
                json!({ "ok": true })
            }
            "later" => {
                let target = Self::target_id(body);
                if target.is_empty() {
                    self.data.pending = None;
                } else {
                    for a in &mut self.data.accounts {
                        if a.slug == target {
                            a.later = body.get("on").and_then(Value::as_bool).unwrap_or(!a.later);
                        }
                    }
                }
                self.persist();
                json!({ "ok": true })
            }
            "read" => {
                self.sync_vscdb();
                json!({ "ok": true, "now": self.seat_id, "accounts": self.data.accounts })
            }
            "cancel" => {
                self.data.pending = None;
                self.persist();
                json!({ "ok": true, "accounts": self.data.accounts })
            }
            _ => json!({ "ok": false, "error": "unknown antigravity action" }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;

    fn pb_len(field: u32, payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut tag = (field << 3) | 2;
        loop {
            let mut b = (tag & 0x7f) as u8;
            tag >>= 7;
            if tag != 0 {
                b |= 0x80;
            }
            out.push(b);
            if tag == 0 {
                break;
            }
        }
        let mut len = payload.len();
        loop {
            let mut b = (len & 0x7f) as u8;
            len >>= 7;
            if len != 0 {
                b |= 0x80;
            }
            out.push(b);
            if len == 0 {
                break;
            }
        }
        out.extend_from_slice(payload);
        out
    }

    fn wrap_sync(sentinel: &str, inner_pb: &[u8]) -> String {
        let inner_b64 = STANDARD.encode(inner_pb);
        let val_msg = pb_len(1, inner_b64.as_bytes());
        let mut entry = pb_len(1, sentinel.as_bytes());
        entry.extend_from_slice(&pb_len(2, &val_msg));
        let root = pb_len(1, &entry);
        STANDARD.encode(root)
    }

    #[test]
    fn antigravity_protobuf_decodes_token_and_status() {
        let mut tok_pb = pb_len(1, b"access-xyz");
        tok_pb.extend_from_slice(&pb_len(3, b"refresh-abc"));
        let wrapped_tok = wrap_sync("oauthTokenInfoSentinelKey", &tok_pb);
        let parsed_tok = token_of(&wrapped_tok).expect("should parse oauthToken");
        assert_eq!(parsed_tok.access, "access-xyz");
        assert_eq!(parsed_tok.refresh, "refresh-abc");

        let mut st_pb = pb_len(3, b"Alice Dev");
        st_pb.extend_from_slice(&pb_len(7, b"alice@gmail.com"));
        let wrapped_st = wrap_sync("userStatusSentinelKey", &st_pb);
        let parsed_st = status_of(&wrapped_st).expect("should parse userStatus");
        assert_eq!(parsed_st.name, "Alice Dev");
        assert_eq!(parsed_st.email, "alice@gmail.com");
    }

    #[test]
    fn antigravity_accounts_syncs_state_vscdb_backs_up_and_swaps_seats() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        let vscdb = dir.path().join("User").join("globalStorage").join("state.vscdb");
        std::fs::create_dir_all(vscdb.parent().unwrap()).unwrap();

        let seat1_bytes = b"VSCDB_STATE_ACCOUNT_ONE_TOKEN_A";
        std::fs::write(&vscdb, seat1_bytes).unwrap();

        let mut mgr = AntigravityAccounts::load_with_vscdb(&data_dir, vscdb.clone());
        mgr.sync_vscdb();
        let id1 = mgr.view()["now"].as_str().unwrap().to_owned();
        assert!(!id1.is_empty());

        // Account 2 signs in (state.vscdb changes)
        let seat2_bytes = b"VSCDB_STATE_ACCOUNT_TWO_TOKEN_B";
        std::fs::write(&vscdb, seat2_bytes).unwrap();
        mgr.sync_vscdb();
        let id2 = mgr.view()["now"].as_str().unwrap().to_owned();
        assert_ne!(id1, id2);

        // Switch back to account 1 -> backs up current vscdb & writes seat1 atomically
        let sw = mgr.mutate("use", &json!({ "id": id1 }));
        assert_eq!(sw["ok"], true);
        assert_eq!(std::fs::read(&vscdb).unwrap(), seat1_bytes);
        assert_eq!(
            std::fs::read(
                data_dir
                    .join("antigravity-accounts")
                    .join("state-before-switch.vscdb")
            )
            .unwrap(),
            seat2_bytes
        );

        // Cannot remove active seat, can remove inactive account 2
        assert_eq!(mgr.mutate("remove", &json!({ "id": id1 }))["code"], "inSeat");
        assert_eq!(mgr.mutate("remove", &json!({ "id": id2 }))["ok"], true);
        assert!(!data_dir.join("antigravity-accounts").join(&id2).exists());
    }

    #[test]
    fn antigravity_accounts_rejects_unsnapshotted_switch_and_unsafe_ids() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        let vscdb = dir.path().join("User").join("globalStorage").join("state.vscdb");
        let victim_dir = dir.path().join("victim-outside");
        std::fs::create_dir_all(vscdb.parent().unwrap()).unwrap();
        std::fs::create_dir_all(&victim_dir).unwrap();

        let seat1_bytes = b"VSCDB_STATE_ONE";
        std::fs::write(&vscdb, seat1_bytes).unwrap();

        let mut mgr = AntigravityAccounts::load_with_vscdb(&data_dir, vscdb.clone());
        mgr.sync_vscdb();
        let id1 = mgr.view()["now"].as_str().unwrap().to_owned();

        // Add manual unsnapshotted slot -> switch must return ok:false, code:noCopy without touching vscdb
        let added = mgr.mutate("add", &json!({ "label": "Empty" }));
        let empty_id = added["id"].as_str().unwrap().to_owned();
        let sw = mgr.mutate("use", &json!({ "id": empty_id }));
        assert_eq!(sw["ok"], false);
        assert_eq!(sw["code"], "noCopy");
        assert_eq!(mgr.view()["now"].as_str(), Some(id1.as_str()));
        assert_eq!(std::fs::read(&vscdb).unwrap(), seat1_bytes);
        assert!(
            !data_dir
                .join("antigravity-accounts")
                .join("state-before-switch.vscdb")
                .exists()
        );

        // Crafted state file with traversal slug must be stripped on load and rejected on mutate
        std::fs::write(
            data_dir.join("antigravity-accounts.json"),
            json!({
                "auto": false,
                "accounts": [
                    { "slug": "../../victim-outside", "label": "bad", "email": "", "active": false, "later": false }
                ]
            })
            .to_string(),
        )
        .unwrap();
        let mut reloaded = AntigravityAccounts::load_with_vscdb(&data_dir, vscdb.clone());
        assert!(reloaded.view()["accounts"].as_array().unwrap().is_empty());
        assert_eq!(
            reloaded.mutate("remove", &json!({ "id": "../../victim-outside" }))["ok"],
            false
        );
        assert!(victim_dir.is_dir(), "outside directory must never be deleted");

        // 16-byte magic check helper works cleanly
        assert!(!has_sqlite_magic(&vscdb));
        let fake_sq = dir.path().join("fake.vscdb");
        std::fs::write(&fake_sq, b"SQLite format 3\0extra-bytes").unwrap();
        assert!(has_sqlite_magic(&fake_sq));
    }

    #[test]
    fn sqlite_cli_uses_silent_dot_timeout_without_pragma_json_pollution() {
        let read_args = sqlite_read_args();
        assert!(read_args.contains(&"-json"));
        assert!(read_args.contains(&".timeout 2000"));
        assert!(
            !read_args.iter().any(|a| a.to_ascii_uppercase().contains("PRAGMA")),
            "PRAGMA emits extra row breaking -json output: {read_args:?}"
        );

        let write_args = sqlite_write_args();
        assert!(write_args.contains(&".timeout 2000"));
        assert!(
            !write_args.iter().any(|a| a.to_ascii_uppercase().contains("PRAGMA")),
            "write args should use silent .timeout: {write_args:?}"
        );
    }

    #[test]
    fn refuses_live_vscdb_write_while_ide_open_and_decodes_field_33() {
        // 1. Decode protobuf field 33 model quota entries
        let mut model_msg = pb_len(1, b"gemini-2.5-pro");
        // field 2: varint remaining=42 (tag (2<<3)|0 = 16)
        model_msg.push((2 << 3) | 0);
        model_msg.push(42);
        let mut st_pb = pb_len(3, b"Bob");
        st_pb.extend_from_slice(&pb_len(7, b"bob@example.com"));
        st_pb.extend_from_slice(&pb_len(33, &model_msg));
        let wrapped = wrap_sync("userStatusSentinelKey", &st_pb);
        let parsed = status_of(&wrapped).expect("status parsed");
        assert!(
            !parsed.models.is_empty(),
            "status_of must decode protobuf field 33 models"
        );
        assert_eq!(parsed.models[0].id, "gemini-2.5-pro");

        // 2. Refuse live state.vscdb write while Antigravity IDE is open
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        let vscdb = dir.path().join("User").join("globalStorage").join("state.vscdb");
        std::fs::create_dir_all(vscdb.parent().unwrap()).unwrap();
        std::fs::write(&vscdb, b"SEAT_ONE").unwrap();
        let mut mgr = AntigravityAccounts::load_with_vscdb(&data_dir, vscdb.clone());
        mgr.sync_vscdb();
        let id1 = mgr.view()["now"].as_str().unwrap().to_owned();
        std::fs::write(&vscdb, b"SEAT_TWO").unwrap();
        mgr.sync_vscdb();

        mgr.set_ide_running_for_test(true);
        let refused = mgr.mutate("use", &json!({ "id": id1 }));
        assert_eq!(refused["ok"], false);
        assert_eq!(refused["code"], "ideOpen");
        assert_eq!(std::fs::read(&vscdb).unwrap(), b"SEAT_TWO");

        // Deferring with when_closed records pending without touching live vscdb
        let deferred = mgr.mutate("use", &json!({ "id": id1, "when_closed": true }));
        assert_eq!(deferred["ok"], true);
        assert_eq!(deferred["deferred"], true);
        assert_eq!(mgr.view()["pending"].as_str(), Some(id1.as_str()));
        assert_eq!(std::fs::read(&vscdb).unwrap(), b"SEAT_TWO");
    }

    #[test]
    fn resolve_sqlite3_bin_discovers_winget_platform_tools_and_sqlite_dir() {
        let dir = tempfile::tempdir().unwrap();
        let pkg_dir = dir.path().join("Packages");
        let pt_exe = pkg_dir
            .join("Google.PlatformTools_123")
            .join("platform-tools")
            .join("sqlite3.exe");
        std::fs::create_dir_all(pt_exe.parent().unwrap()).unwrap();
        std::fs::write(&pt_exe, b"").unwrap();

        assert_eq!(
            resolve_sqlite3_bin_with(None, Some(&pkg_dir), &[]),
            Some(pt_exe)
        );
        assert_eq!(resolve_sqlite3_bin_with(None, None, &[]), None);
    }

    #[test]
    fn add_after_delete_generates_unique_slug_and_streams_snapshots() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        let vscdb = dir.path().join("User").join("globalStorage").join("state.vscdb");
        std::fs::create_dir_all(vscdb.parent().unwrap()).unwrap();
        std::fs::write(&vscdb, b"SEAT_STREAM_1").unwrap();

        let mut mgr = AntigravityAccounts::load_with_vscdb(&data_dir, vscdb.clone());
        let first = mgr.mutate("add", &json!({ "label": "Work" }));
        let second = mgr.mutate("add", &json!({ "label": "Personal" }));
        assert_ne!(first["id"], second["id"]);

        assert_eq!(mgr.mutate("remove", &json!({ "id": first["id"] }))["ok"], true);
        let third = mgr.mutate("add", &json!({ "label": "Extra" }));
        assert_ne!(third["id"], second["id"]);
        assert_ne!(third["id"], first["id"]);
    }
}
