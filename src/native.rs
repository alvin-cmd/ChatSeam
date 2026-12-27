use anyhow::{Context, Result, bail, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use regex::Regex;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        OnceLock,
        mpsc::{self, Receiver},
    },
    thread,
    time::Duration,
};
use uuid::Uuid;

const VERSION: &str = "0.180.0-alpha.5.1";
const MAX_ROLLOUT: u64 = 128 * 1024 * 1024;
const MAX_IMAGE: usize = 8 * 1024 * 1024;

fn codex() -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new("codex");
        cmd.creation_flags(0x08000000);
        cmd
    }
    #[cfg(not(windows))]
    Command::new("codex")
}

/// A local app-server connection. Its output is never forwarded to the MCP client.
pub struct Server {
    child: Child,
    input: ChildStdin,
    output: Receiver<String>,
    next_id: u64,
    version: Option<String>,
}
impl Server {
    pub fn start(home: &Path) -> Result<Self> {
        let mut child = codex()
            .args(["--disable", "plugins", "app-server", "--listen", "stdio://"])
            .env("CODEX_HOME", home)
            .env("CHATSEAM_CHILD", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("Start Codex app-server. Install Codex CLI and ensure it is on PATH")?;
        let input = child.stdin.take().context("Missing app-server input")?;
        let stdout = child.stdout.take().context("Missing app-server output")?;
        let (tx, output) = mpsc::sync_channel(256);
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if line.len() > MAX_ROLLOUT as usize || tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut s = Self {
            child,
            input,
            output,
            next_id: 0,
            version: None,
        };
        s.call(
            "initialize",
            json!({
                "clientInfo":{"name":"chatseam","version":env!("CARGO_PKG_VERSION")},
                "capabilities":{"experimentalApi":true}
            }),
        )?;
        s.send(&json!({"method":"initialized","params":{}}))?;
        Ok(s)
    }
    fn send(&mut self, value: &Value) -> Result<()> {
        serde_json::to_writer(&mut self.input, value)?;
        self.input.write_all(b"\n")?;
        self.input.flush()?;
        Ok(())
    }
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({"id":id,"method":method,"params":params}))?;
        let deadline = std::time::Instant::now() + Duration::from_secs(45);
        loop {
            let line = self
                .output
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                .context("Codex app-server stopped or did not respond")?;
            let reply: Value =
                serde_json::from_str(&line).context("Invalid app-server response")?;
            if reply["id"].as_u64() == Some(id) {
                if let Some(err) = reply.get("error") {
                    bail!("Codex {method} failed: {}", redact(&err.to_string()));
                }
                return reply
                    .get("result")
                    .cloned()
                    .context("Missing app-server result");
            }
        }
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn patterns() -> &'static Vec<Regex> {
    static PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
    PATTERNS.get_or_init(|| [
        r"(?s)-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----.*?-----END (?:[A-Z0-9 ]+ )?PRIVATE KEY-----",
        r"(?i)\b(?:bearer|basic)\s+[A-Za-z0-9+/_=.-]{8,}",
        r"\b(?:sk-(?:proj-|svcacct-)?[A-Za-z0-9_-]{16,}|gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|xox[baprs]-[A-Za-z0-9-]{15,}|AKIA[A-Z0-9]{16})\b",
        r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\b",
        r"(?i)\b[a-z][a-z0-9+.-]*://[^\s/:@]+:[^\s/@]+@",
        r#"(?i)[?&](?:access_token|refresh_token|token|api_key|apikey|password|secret|signature|sig)=[^&\s"'<>]+"#,
        r#"(?i)\b(?:[a-z0-9]+[_-])*(?:api[_-]?key|access[_-]?key(?:[_-]?id)?|secret[_-]?access[_-]?key|access[_-]?token|refresh[_-]?token|auth[_-]?token|password|passwd|secret|client[_-]?secret|token|authorization|private[_-]?key)\b["']?\s*[:=]\s*(?:"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|[^\s,;}\]]+)"#,
    ].iter().map(|s| Regex::new(s).expect("constant pattern")).collect())
}

/// Removes recognizable credentials from user-visible text before it leaves the machine.
/// Arbitrary secrets cannot be identified reliably. Only message text is exported.
pub fn redact(text: &str) -> String {
    let mut out = text.to_owned();
    for re in patterns() {
        out = re.replace_all(&out, "[redacted]").into_owned();
    }
    out
}
fn safe_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
fn valid_time(s: &str) -> bool {
    static TIME: OnceLock<Regex> = OnceLock::new();
    TIME.get_or_init(|| {
        Regex::new(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(?:\.[0-9]{1,9})?Z$")
            .unwrap()
    })
    .is_match(s)
}
fn number(v: &Value, k: &str) -> Option<Value> {
    v.get(k).filter(|x| x.is_number()).cloned()
}
fn id_field(v: &Value, k: &str) -> Option<String> {
    v.get(k)?.as_str().filter(|s| safe_id(s)).map(str::to_owned)
}
fn text_content(content: &Value) -> String {
    content
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| match x["type"].as_str() {
            Some("input_text" | "output_text" | "text" | "Text") => x["text"].as_str(),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}
fn collect_images(content: &Value, images: &mut Vec<Value>) {
    for x in content.as_array().into_iter().flatten() {
        let Some(url) = x["image_url"].as_str().or_else(|| x["url"].as_str()) else {
            continue;
        };
        let Some((header, data)) = url.split_once(',') else {
            continue;
        };
        let mime = match header {
            "data:image/png;base64" => "image/png",
            "data:image/jpeg;base64" => "image/jpeg",
            "data:image/webp;base64" => "image/webp",
            _ => continue,
        };
        if data.len() > MAX_IMAGE * 4 / 3 + 4 || images.len() >= 64 {
            continue;
        }
        let Ok(bytes) = STANDARD.decode(data) else {
            continue;
        };
        let ok = match mime {
            "image/png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
            "image/jpeg" => bytes.starts_with(&[0xff, 0xd8, 0xff]),
            _ => bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"),
        };
        if ok && bytes.len() <= MAX_IMAGE {
            images.push(json!({"mime":mime,"data":data}));
        }
    }
}

// Rebuild every accepted record from individual typed fields. Both the sender
// and receiver use this function. Unknown fields and record types are discarded.
fn clean_row(row: &Value, thread_id: &str, ordinal: usize) -> Option<Value> {
    let ts = row["timestamp"].as_str()?;
    if !valid_time(ts) {
        return None;
    }
    let p = &row["payload"];
    let mut meta = None;
    let payload = match row["type"].as_str()? {
        "event_msg" => match p["type"].as_str()? {
            "task_started" => {
                let id = id_field(p, "turn_id")?;
                let mut o = json!({"type":"task_started","turn_id":id});
                if let Some(v) = id_field(p, "root_turn_id") {
                    o["root_turn_id"] = json!(v);
                }
                if let Some(v) = number(p, "started_at") {
                    o["started_at"] = v;
                }
                if let Some(v) = number(p, "model_context_window") {
                    o["model_context_window"] = v;
                }
                o
            }
            "task_complete" => {
                let mut o = json!({"type":"task_complete","turn_id":id_field(p,"turn_id")?});
                if let Some(v) = id_field(p, "root_turn_id") {
                    o["root_turn_id"] = json!(v);
                }
                for k in [
                    "started_at",
                    "completed_at",
                    "duration_ms",
                    "time_to_first_token_ms",
                ] {
                    if let Some(v) = number(p, k) {
                        o[k] = v;
                    }
                }
                if let Some(t) = p["last_agent_message"].as_str() {
                    o["last_agent_message"] = json!(redact(t));
                }
                o
            }
            "item_completed" => {
                let item = &p["item"];
                let item_id = id_field(item, "id")?;
                let item = match item["type"].as_str()? {
                    "UserMessage" => json!({"type":"UserMessage","id":item_id,"content":[
                        {"type":"text","text":redact(&text_content(&item["content"])),"text_elements":[]}
                    ]}),
                    "AgentMessage" => json!({"type":"AgentMessage","id":item_id,"content":[
                        {"type":"Text","text":redact(&text_content(&item["content"]))}
                    ]}),
                    _ => return None,
                };
                let mut o = json!({"type":"item_completed","thread_id":thread_id,
                    "turn_id":id_field(p,"turn_id")?,"item":item});
                for k in ["started_at_ms", "completed_at_ms"] {
                    if let Some(v) = number(p, k) {
                        o[k] = v;
                    }
                }
                o
            }
            _ => return None,
        },
        "response_item" => {
            if p["type"] != "message" {
                return None;
            }
            let role = p["role"].as_str()?;
            if role != "user" && role != "assistant" {
                return None;
            }
            let source = &row["metadata"]["retained_source"];
            let source_id = &source["id"];
            let message_id = id_field(source_id, "message_id")?;
            let turn_id = id_field(source_id, "turn_id")?;
            if source_id["role"] != role {
                return None;
            }
            let content_type = if role == "user" {
                "input_text"
            } else {
                "output_text"
            };
            let content =
                json!([{"type":content_type,"text":redact(&text_content(&p["content"]))}]);
            let revision = id_field(source, "revision")?;
            let retained = json!({"id":{"message_id":message_id,"turn_id":turn_id,"role":role},"complete":true,"revision":revision});
            let mut m = json!({"retained_source":retained,"client_authored":false});
            for k in [
                "history_sequence",
                "sampled_through_sequence",
                "user_input_order",
            ] {
                if let Some(v) = number(&row["metadata"], k) {
                    m[k] = v;
                }
            }
            meta = Some(m);
            json!({"type":"message","id":message_id,"role":role,"content":content})
        }
        _ => return None,
    };
    let mut result = json!({"timestamp":ts,"ordinal":ordinal,"type":row["type"],"payload":payload});
    if let Some(m) = meta {
        result["metadata"] = m;
    }
    Some(result)
}

fn rollout_path(home: &Path, path: &str) -> Result<PathBuf> {
    let path = Path::new(path)
        .canonicalize()
        .context("Conversation history is unavailable")?;
    let home = home.canonicalize()?;
    ensure!(
        path.starts_with(home.join("sessions")) || path.starts_with(home.join("archived_sessions")),
        "Conversation is outside the Codex session directories"
    );
    ensure!(
        path.extension().is_some_and(|s| s == "jsonl"),
        "Unsupported session file"
    );
    ensure!(
        fs::metadata(&path)?.len() <= MAX_ROLLOUT,
        "Conversation exceeds the transfer limit"
    );
    Ok(path)
}
pub fn export(home: &Path, thread: &Value, attachments: bool) -> Result<Value> {
    let id = thread["id"].as_str().context("Missing thread ID")?;
    Uuid::parse_str(id).context("Invalid thread ID")?;
    let path = rollout_path(
        home,
        thread["path"]
            .as_str()
            .context("Missing conversation path")?,
    )?;
    let reader = BufReader::new(File::open(path)?);
    let mut rows = Vec::new();
    let mut messages = Vec::new();
    let mut images = Vec::new();
    let mut version = String::new();
    let mut timestamp = String::new();
    let mut paginated = false;
    let mut active_start = None;
    for line in reader.lines() {
        let line = line?;
        let row: Value = serde_json::from_str(&line)
            .context("Conversation is being written or has an invalid record")?;
        let p = &row["payload"];
        if row["type"] == "session_meta" {
            ensure!(p["id"] == id, "Session ID does not match the thread");
            version = p["cli_version"].as_str().unwrap_or("").into();
            timestamp = p["timestamp"].as_str().unwrap_or("").into();
            paginated = p["history_mode"] == "paginated";
        }
        if row["type"] == "event_msg" {
            match p["type"].as_str() {
                Some("task_started" | "turn_started") => {
                    active_start = Some((rows.len(), messages.len(), images.len()))
                }
                Some("task_complete" | "turn_aborted" | "task_aborted") => active_start = None,
                _ => (),
            }
        }
        if row["type"] == "event_msg" && p["type"] == "item_completed" {
            let item = &p["item"];
            let role = match item["type"].as_str() {
                Some("UserMessage") => "user",
                Some("AgentMessage") => "assistant",
                _ => "",
            };
            if !role.is_empty() {
                let text = redact(&text_content(&item["content"]));
                if !text.is_empty() {
                    messages.push(json!({"role":role,"text":text}));
                }
            }
        }
        if row["type"] == "event_msg"
            && matches!(p["type"].as_str(), Some("user_message" | "agent_message"))
        {
            let role = if p["type"] == "user_message" {
                "user"
            } else {
                "assistant"
            };
            if let Some(text) = p["message"].as_str().filter(|s| !s.is_empty()) {
                messages.push(json!({"role":role,"text":redact(text)}));
            }
        }
        if attachments && row["type"] == "response_item" && p["role"] == "user" {
            collect_images(&p["content"], &mut images);
        }
        if let Some(clean) = clean_row(&row, id, rows.len()) {
            rows.push(clean);
        }
    }
    if let Some((r, m, i)) = active_start {
        rows.truncate(r);
        messages.truncate(m);
        images.truncate(i);
    }
    ensure!(!timestamp.is_empty(), "Missing session metadata");
    let native = if version == VERSION
        && paginated
        && valid_time(&timestamp)
        && rows.iter().any(|r| r["type"] == "response_item")
    {
        json!({"format":1,"version":VERSION,"timestamp":timestamp,"rows":rows})
    } else {
        Value::Null
    };
    Ok(json!({"messages":messages,"native":native,"images":images}))
}

fn contains_id(dir: &Path, id: &str, depth: usize) -> Result<bool> {
    if depth > 8 || !dir.try_exists()? {
        return Ok(false);
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() && contains_id(&entry.path(), id, depth + 1)? {
            return Ok(true);
        }
        if kind.is_file() && entry.file_name().to_string_lossy().contains(id) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Creates a new, sanitized rollout and asks Codex to resume it. Existing
/// sessions are never overwritten. An alternate UUID creates a recovery copy.
pub fn import(
    server: &mut Server,
    home: &Path,
    data: &Value,
    id: &str,
    cwd: &Path,
) -> Result<String> {
    Uuid::parse_str(id).context("Invalid destination thread ID")?;
    ensure!(
        cwd.is_absolute() && cwd.is_dir(),
        "Choose an existing absolute project folder"
    );
    let native = &data["native"];
    ensure!(
        native["format"] == 1 && native["version"] == VERSION,
        "This conversation cannot be restored natively with this adapter"
    );
    if server.version.is_none() {
        server.version = Some(installed_version(home)?);
    }
    ensure!(
        server.version.as_deref() == Some(VERSION),
        "Native restore requires Codex {VERSION}"
    );
    let timestamp = native["timestamp"]
        .as_str()
        .filter(|s| valid_time(s))
        .context("Invalid session timestamp")?;
    let rows = native["rows"]
        .as_array()
        .context("Missing native session records")?;
    ensure!(
        !rows.is_empty() && rows.len() <= 1_000_000,
        "Invalid native session length"
    );
    ensure!(
        !contains_id(&home.join("sessions"), id, 0)?
            && !contains_id(&home.join("archived_sessions"), id, 0)?,
        "This thread already exists. Restore as a new conversation instead."
    );
    if server
        .call("thread/read", json!({"threadId":id,"includeTurns":false}))
        .is_ok()
    {
        bail!("This thread already exists. Restore as a new conversation instead.");
    }
    let local_config = server.call("config/read", json!({}))?;
    let provider = local_config["config"]["model_provider"]
        .as_str()
        .unwrap_or("openai");
    ensure!(safe_id(provider), "Invalid local model provider");
    let mut out = Vec::new();
    let meta = json!({
        "timestamp":timestamp,"ordinal":0,"type":"session_meta",
        "payload":{
            "id":id,"session_id":id,"timestamp":timestamp,"cwd":cwd,
            "runtime_workspace_roots":[cwd],"originator":"chatseam",
            "cli_version":VERSION,"source":"vscode","history_mode":"paginated","model_provider":provider
        }
    });
    serde_json::to_writer(&mut out, &meta)?;
    out.push(b'\n');
    let mut count = 0;
    for row in rows {
        if let Some(clean) = clean_row(row, id, count + 1) {
            serde_json::to_writer(&mut out, &clean)?;
            out.push(b'\n');
            count += 1;
            ensure!(
                out.len() as u64 <= MAX_ROLLOUT,
                "Native session exceeds the restore limit"
            );
        }
    }
    ensure!(count > 0, "No supported conversation records");
    let date = &timestamp[..10];
    let time = timestamp[11..19].replace(':', "-");
    let dest_dir = home
        .join("sessions")
        .join(&date[..4])
        .join(&date[5..7])
        .join(&date[8..10]);
    fs::create_dir_all(&dest_dir)?;
    let real_home = home.canonicalize()?;
    ensure!(
        dest_dir
            .canonicalize()?
            .starts_with(real_home.join("sessions")),
        "Unsafe session directory"
    );
    let target = dest_dir.join(format!("rollout-{date}T{time}-{id}.jsonl"));
    let mut tmp = tempfile::NamedTempFile::new_in(&dest_dir)?;
    tmp.write_all(&out)?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(&target)
        .context("Could not stage session without overwriting a file")?;
    let result = server.call(
        "thread/resume",
        json!({
            "threadId":"", "path":target, "cwd":cwd,
            "approvalPolicy":"on-request", "sandbox":"read-only", "excludeTurns":true
        }),
    );
    match result {
        Ok(r) if r["thread"]["id"] == id => Ok(id.to_owned()),
        result => {
            // Remove only our unchanged staged file. Codex may have opened or
            // appended to it, in which case leave it for recovery.
            if fs::read(&target).is_ok_and(|b| b == out) {
                let _ = fs::remove_file(&target);
            }
            match result {
                Err(e) => Err(e).context("Codex could not resume the staged session"),
                Ok(_) => bail!("Codex returned a different thread ID"),
            }
        }
    }
}

/// Starts a local thread with visible-text history injected into model context.
/// No turn is started and no message is sent to the model by this operation.
/// Injected items are not visible as native turns in the Codex transcript.
#[allow(dead_code)] // The standalone probe also compiles this module.
pub fn seed_context(server: &mut Server, data: &Value, cwd: &Path) -> Result<String> {
    ensure!(
        cwd.is_absolute() && cwd.is_dir(),
        "Choose an existing absolute project folder"
    );
    let messages = data["messages"]
        .as_array()
        .context("Missing conversation messages")?;
    ensure!(
        !messages.is_empty() && messages.len() <= 100_000,
        "Invalid conversation length"
    );
    let mut items = Vec::new();
    let mut bytes = 0usize;
    for message in messages {
        let role = match message["role"].as_str() {
            Some("user") => "user",
            Some("assistant") => "assistant",
            _ => continue,
        };
        let Some(text) = message["text"].as_str() else {
            continue;
        };
        if text.is_empty() {
            continue;
        }
        let text = redact(text);
        bytes = bytes
            .checked_add(text.len())
            .context("Conversation is too large")?;
        ensure!(
            bytes <= 16 * 1024 * 1024,
            "Conversation exceeds the context recovery limit"
        );
        let kind = if role == "user" {
            "input_text"
        } else {
            "output_text"
        };
        items.push(json!({"type":"message","role":role,"content":[{"type":kind,"text":text}]}));
    }
    ensure!(!items.is_empty(), "No supported conversation messages");
    // Omit permission overrides so the thread uses the local Codex configuration.
    let started = server.call("thread/start", json!({"cwd":cwd}))?;
    let id = started["thread"]["id"]
        .as_str()
        .filter(|s| Uuid::parse_str(s).is_ok())
        .context("Codex did not return a thread ID")?
        .to_owned();
    if let Err(e) = server.call("thread/inject_items", json!({"threadId":id,"items":items})) {
        // This thread was just created by this call and has never been presented.
        let _ = server.call("thread/delete", json!({"threadId":id}));
        return Err(e).context("Could not add saved context to the new thread");
    }
    Ok(id)
}

fn installed_version(home: &Path) -> Result<String> {
    let output = codex()
        .arg("--version")
        .env("CODEX_HOME", home)
        .env("CHATSEAM_CHILD", "1")
        .output()
        .context("Check Codex version")?;
    ensure!(output.status.success(), "Could not check Codex version");
    Ok(String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .last()
        .unwrap_or("")
        .into())
}

fn timestamp_now() -> Result<(String, u64)> {
    let elapsed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
    let seconds = elapsed.as_secs();
    let mut days = seconds / 86_400;
    let mut year = 1970u64;
    let leap = |y: u64| y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    loop {
        let n = if leap(year) { 366 } else { 365 };
        if days < n {
            break;
        }
        days -= n;
        year += 1;
        ensure!(year <= 9999, "Invalid system clock");
    }
    let months = [
        31,
        if leap(year) { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let mut month = 1;
    for n in months {
        if days < n {
            break;
        }
        days -= n;
        month += 1;
    }
    let day = days + 1;
    let hour = seconds / 3600 % 24;
    let minute = seconds / 60 % 60;
    let second = seconds % 60;
    let millis = elapsed.subsec_millis();
    Ok((
        format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z"),
        elapsed.as_millis().try_into()?,
    ))
}

fn push_row(
    rows: &mut Vec<Value>,
    timestamp: &str,
    kind: &str,
    payload: Value,
    metadata: Option<Value>,
) {
    let mut row = json!({"timestamp":timestamp,"ordinal":rows.len(),"type":kind,"payload":payload});
    if let Some(m) = metadata {
        row["metadata"] = m;
    }
    rows.push(row);
}

fn finish_turn(rows: &mut Vec<Value>, timestamp: &str, seconds: u64, turn: &str) {
    push_row(
        rows,
        timestamp,
        "event_msg",
        json!({
            "type":"task_complete","turn_id":turn,"root_turn_id":turn,
            "started_at":seconds,"completed_at":seconds,"duration_ms":0
        }),
        None,
    );
}

// Converts legacy visible messages into the exact gated rollout shape. No
// instructions, tool calls, environment state, or permissions are synthesized.
fn synthesize(data: &Value, id: &str) -> Result<Value> {
    let messages = data["messages"]
        .as_array()
        .context("Missing conversation messages")?;
    ensure!(
        !messages.is_empty() && messages.len() <= 100_000,
        "Invalid conversation length"
    );
    let (timestamp, millis) = timestamp_now()?;
    let seconds = millis / 1000;
    let mut rows = Vec::new();
    let mut turn = String::new();
    let mut sequence = 0u64;
    let mut bytes = 0usize;
    for message in messages {
        let role = match message["role"].as_str() {
            Some("user") => "user",
            Some("assistant") => "assistant",
            _ => continue,
        };
        let Some(text) = message["text"].as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        let text = redact(text);
        bytes = bytes
            .checked_add(text.len())
            .context("Conversation is too large")?;
        ensure!(
            bytes <= 16 * 1024 * 1024,
            "Conversation exceeds the recovery limit"
        );
        if role == "user" || turn.is_empty() {
            if !turn.is_empty() {
                finish_turn(&mut rows, &timestamp, seconds, &turn);
            }
            turn = Uuid::now_v7().to_string();
            push_row(
                &mut rows,
                &timestamp,
                "event_msg",
                json!({
                    "type":"task_started","turn_id":turn,"root_turn_id":turn,"started_at":seconds
                }),
                None,
            );
        }
        let message_id = format!("msg_{}", Uuid::now_v7());
        sequence += 1;
        let metadata = json!({
            "history_sequence":sequence,"sampled_through_sequence":sequence-1,
            "user_input_order":sequence-1,"client_authored":false,
            "retained_source":{"complete":true,"revision":format!("retained_{}",Uuid::now_v7()),"id":{
                "message_id":message_id,"turn_id":turn,"role":role
            }}
        });
        let content_type = if role == "user" {
            "input_text"
        } else {
            "output_text"
        };
        let response = json!({"type":"message","id":message_id,"role":role,
            "content":[{"type":content_type,"text":text}]});
        let item = if role == "user" {
            json!({"type":"UserMessage","id":message_id,
                "content":[{"type":"text","text":text,"text_elements":[]}]})
        } else {
            json!({"type":"AgentMessage","id":message_id,"content":[{"type":"Text","text":text}]})
        };
        let event = json!({"type":"item_completed","thread_id":id,"turn_id":turn,
            "item":item,"started_at_ms":millis,"completed_at_ms":millis});
        if role == "user" {
            push_row(
                &mut rows,
                &timestamp,
                "response_item",
                response,
                Some(metadata),
            );
            push_row(&mut rows, &timestamp, "event_msg", event, None);
        } else {
            push_row(&mut rows, &timestamp, "event_msg", event, None);
            push_row(
                &mut rows,
                &timestamp,
                "response_item",
                response,
                Some(metadata),
            );
        }
    }
    ensure!(!turn.is_empty(), "No supported conversation messages");
    finish_turn(&mut rows, &timestamp, seconds, &turn);
    Ok(json!({"native":{"format":1,"version":VERSION,"timestamp":timestamp,"rows":rows}}))
}

/// Explicit recovery for a user-selected conversation. The boolean indicates
/// that only model context was seeded and native transcript turns are absent.
#[allow(dead_code)] // The standalone probe also compiles this module.
pub fn recover(
    server: &mut Server,
    home: &Path,
    data: &Value,
    id: &str,
    cwd: &Path,
) -> Result<(String, bool)> {
    if installed_version(home)? == VERSION {
        if data["native"]["format"] == 1 && data["native"]["version"] == VERSION {
            return Ok((import(server, home, data, id, cwd)?, false));
        }
        let synthesized = synthesize(data, id)?;
        return Ok((import(server, home, &synthesized, id, cwd)?, false));
    }
    Ok((seed_context(server, data, cwd)?, true))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Run scripts/probe.py to supply an isolated profile"]
    fn seed_context_driver() {
        let home = PathBuf::from(std::env::var_os("CHATSEAM_PROBE_HOME").expect("isolated home"));
        let cwd = PathBuf::from(std::env::var_os("CHATSEAM_PROBE_CWD").expect("isolated cwd"));
        let snapshot =
            PathBuf::from(std::env::var_os("CHATSEAM_PROBE_SNAPSHOT").expect("snapshot"));
        let output = PathBuf::from(std::env::var_os("CHATSEAM_PROBE_ID").expect("output"));
        let data: Value = serde_json::from_slice(&fs::read(snapshot).unwrap()).unwrap();
        let mut server = Server::start(&home).unwrap();
        let id = seed_context(&mut server, &data, &cwd).unwrap();
        fs::write(output, id).unwrap();
    }

    #[test]
    fn credentials_are_removed() {
        let s = redact(
            "hello API_KEY=supersecretvalue and Bearer abcdefghijklmnop and sk-proj-0123456789abcdefghijk",
        );
        assert!(!s.contains("supersecretvalue"));
        assert!(!s.contains("abcdefghijklmnop"));
        assert!(!s.contains("0123456789"));
    }
    #[test]
    fn credential_formats_are_removed() {
        let cases = [
            (r#"{"password":"synthetic-value"}"#, "synthetic-value"),
            ("OPENAI_API_KEY=synthetic-value", "synthetic-value"),
            ("AWS_SECRET_ACCESS_KEY=synthetic-value", "synthetic-value"),
            (
                "postgres://alice:synthetic-value@localhost/db",
                "synthetic-value",
            ),
            (
                "https://example.test/?access_token=synthetic-value&x=1",
                "synthetic-value",
            ),
            ("eyJabcdefghijk.abcdefghijk.abcdefghijk", "abcdefghijk"),
            (
                r#"{"client_secret":"a value with spaces"}"#,
                "a value with spaces",
            ),
            (
                "-----BEGIN PRIVATE KEY-----\nsynthetic-value\n-----END PRIVATE KEY-----",
                "synthetic-value",
            ),
        ];
        for (input, secret) in cases {
            assert!(!redact(input).contains(secret), "Failed to redact {input}");
        }
    }

    #[test]
    fn legacy_conversation_is_readable_without_native_import() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("sessions");
        fs::create_dir(&dir).unwrap();
        let id = "01984de2-8f74-7c91-a3b2-5c5e937cf318";
        let file = dir.join("legacy.jsonl");
        let records = [
            json!({"type":"session_meta","payload":{"id":id,"timestamp":"2026-01-02T03:04:05Z","cli_version":"old"}}),
            json!({"type":"event_msg","payload":{"type":"user_message","message":"hello password=synthetic-value"}}),
            json!({"type":"event_msg","payload":{"type":"agent_message","message":"hello back"}}),
        ];
        fs::write(
            &file,
            records
                .iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();
        let result = export(home.path(), &json!({"id":id,"path":file}), false).unwrap();
        assert_eq!(result["messages"].as_array().unwrap().len(), 2);
        assert!(result["native"].is_null());
        assert!(!result.to_string().contains("synthetic-value"));
    }
    #[test]
    fn large_history_omits_unfinished_tail() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("sessions");
        fs::create_dir(&dir).unwrap();
        let id = Uuid::now_v7().to_string();
        let file = dir.join("long.jsonl");
        let mut f = std::io::BufWriter::new(File::create(&file).unwrap());
        writeln!(f, "{}", json!({"type":"session_meta","payload":{"id":id,"timestamp":"2026-01-02T03:04:05Z","cli_version":"future"}})).unwrap();
        let body = "sample text ".repeat(128);
        for n in 0..2048 {
            writeln!(f,"{}",json!({"type":"event_msg","payload":{"type":"user_message","message":format!("{n} {body}")}})).unwrap();
        }
        writeln!(
            f,
            "{}",
            json!({"type":"event_msg","payload":{"type":"task_started"}})
        )
        .unwrap();
        writeln!(
            f,
            "{}",
            json!({"type":"event_msg","payload":{"type":"user_message","message":"unfinished"}})
        )
        .unwrap();
        drop(f);
        let result = export(home.path(), &json!({"id":id,"path":file}), true).unwrap();
        let messages = result["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 2048);
        assert!(
            messages.last().unwrap()["text"]
                .as_str()
                .unwrap()
                .starts_with("2047 ")
        );
        assert!(result["native"].is_null());
    }

    #[test]
    fn unknown_records_and_instructions_are_discarded() {
        let row = json!({"timestamp":"2026-01-02T03:04:05Z","type":"response_item",
            "payload":{"type":"message","role":"developer","content":[{"type":"input_text","text":"private"}]}});
        assert!(clean_row(&row, "abc", 0).is_none());
        let row = json!({"timestamp":"2026-01-02T03:04:05Z","type":"event_msg","payload":{
            "type":"item_completed","thread_id":"other","turn_id":"turn_1","item":{
                "type":"UserMessage","id":"item_1","content":[{"type":"text","text":"hello"}],
                "permissions":"private"}}});
        let clean = clean_row(&row, "destination", 0).unwrap();
        assert_eq!(clean["payload"]["thread_id"], "destination");
        assert!(!clean.to_string().contains("private"));
    }
    #[test]
    fn local_paths_cannot_escape_profile() {
        let d = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let f = other.path().join("test.jsonl");
        fs::write(&f, "{}").unwrap();
        assert!(rollout_path(d.path(), f.to_str().unwrap()).is_err());
    }
}
