use crate::{config::*, engine::*, files, library::Library, native::Server, store::*};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::path::PathBuf;

pub fn disabled() -> Value {
    json!({"status":{"enabled":false,"state":"off","paused":false,"lastSync":null},"settings":Settings::default(),"device":{"name":"This computer"},"devices":[],"projects":[],"conflicts":[]})
}
fn kind(k: &str) -> &'static str {
    match k.split(':').next().unwrap_or("") {
        "t" => "Conversation",
        "p" => "Project",
        "s" => "Section",
        "a" => "Images",
        "f" => "File",
        _ => "Order",
    }
}
fn stamp(t: u64) -> Value {
    if t == 0 { Value::Null } else { json!(t) }
}
fn required<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str()
        .filter(|s| !s.is_empty())
        .context("Missing action parameter")
}
fn update(c: &mut Config, patch: &Value) -> Result<()> {
    let mut s = serde_json::to_value(&c.settings)?;
    for (k, v) in patch.as_object().context("Specify settings")? {
        s[k] = v.clone()
    }
    c.settings = serde_json::from_value(s)?;
    files::validate_rules(&c.settings.excludes)
}
fn name_for(v: &Vault, i: &Index, k: &str) -> String {
    if k.starts_with("f:") {
        return k.splitn(3, ':').last().unwrap_or(k).to_owned();
    }
    if k.starts_with("o:") {
        return "Sidebar order".into();
    }
    if k.starts_with("a:") {
        return "Inline images".into();
    }
    i.records
        .get(k)
        .and_then(|r| v.json(&r.head.blob).ok())
        .and_then(|x| {
            x["name"]
                .as_str()
                .or(x["title"].as_str())
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

// Only an explicit review requests excerpts. Regular status and version
// listings never include message or project-file content.
fn review_token(record: &Record) -> Result<String> {
    Ok(hash(serde_json::to_vec(&(
        &record.head,
        &record.conflicts,
    ))?))
}
fn compare(v: &Vault, key: &str, record: &Record) -> Result<Value> {
    let a = &record.head;
    let b = record
        .conflicts
        .first()
        .context("This conflict has already been resolved")?;
    let mut result = json!({"revision":review_token(record)?, "alternatives":record.conflicts.len(),
        "local":{"time":a.time,"size":a.blob.len},"remote":{"time":b.time,"size":b.blob.len}});
    if a.blob.len.max(b.blob.len) > 8 * 1024 * 1024 {
        result["note"] = json!("Preview unavailable for versions larger than 8 MiB.");
        return Ok(result);
    }
    let short = |text: &str| {
        let snippet: String = text.chars().take(200).collect();
        let more = snippet.len() < text.len();
        let mut clean = crate::native::redact(&snippet);
        if more {
            clean.push('…')
        }
        clean
    };
    if key.starts_with("f:") {
        let left = String::from_utf8(v.read(&a.blob)?)?;
        let right = String::from_utf8(v.read(&b.blob)?)?;
        let mut lines_a = left.split('\n');
        let mut lines_b = right.split('\n');
        for n in 1.. {
            let pair = (lines_a.next(), lines_b.next());
            if pair == (None, None) {
                break;
            }
            if pair.0 != pair.1 {
                result["note"] = json!(format!("First difference on line {n}"));
                result["local"]["excerpt"] =
                    json!(pair.0.map(short).unwrap_or_else(|| "End of file".into()));
                result["remote"]["excerpt"] =
                    json!(pair.1.map(short).unwrap_or_else(|| "End of file".into()));
                break;
            }
        }
    } else if key.starts_with("t:") {
        let left = v.json(&a.blob)?;
        let right = v.json(&b.blob)?;
        let messages_a = left["data"]["messages"]
            .as_array()
            .context("Unreadable local messages")?;
        let messages_b = right["data"]["messages"]
            .as_array()
            .context("Unreadable incoming messages")?;
        let n = messages_a
            .iter()
            .zip(messages_b)
            .take_while(|(l, r)| l == r)
            .count();
        let excerpt = |items: &[Value]| {
            items
                .get(n)
                .and_then(|x| x["text"].as_str())
                .map(short)
                .unwrap_or_else(|| "End of conversation".into())
        };
        if n < messages_a.len().max(messages_b.len()) {
            result["note"] = json!(format!("First difference at message {}", n + 1));
            result["local"]["excerpt"] = json!(excerpt(messages_a));
            result["remote"]["excerpt"] = json!(excerpt(messages_b));
        } else {
            result["note"] = json!("The saved text matches. Conversation details differ.");
            for (side, item) in [("local", &left), ("remote", &right)] {
                result[side]["excerpt"] = json!(short(
                    item["title"].as_str().unwrap_or("Untitled conversation")
                ));
            }
        }
    }
    Ok(result)
}
impl Core {
    fn describe(&self) -> Value {
        let l = self.live.lock().unwrap();
        let c = &l.config;
        if !c.enabled {
            return disabled();
        }
        let mut last = 0;
        let mut devices = vec![];
        for (id, p) in &c.peers {
            last = last.max(p.last);
            let state = if l.syncing.contains(id) {
                "syncing"
            } else if c.paused {
                "paused"
            } else if p.last + 75 > now() {
                "online"
            } else {
                "offline"
            };
            let kind = if p.name.to_lowercase().contains("laptop") {
                "laptop"
            } else {
                "desktop"
            };
            devices.push(
                json!({"id":id,"name":p.name,"state":state,"kind":kind,"lastSync":stamp(p.last)}),
            );
        }
        let state = if c.paused {
            "paused"
        } else if l.refreshing || !l.syncing.is_empty() {
            "syncing"
        } else if l.warning.is_some() || l.net_error.is_some() {
            "error"
        } else if last + 75 > now() {
            "online"
        } else {
            "offline"
        };
        let pairing = if l.pair.until > now() {
            json!({"code":l.pair.request.as_ref().map(|r|&r.code),"name":l.pair.request.as_ref().map(|r|&r.peer.name),"expiresAt":l.pair.until,"approved":l.pair.approved})
        } else {
            Value::Null
        };
        let mut out = json!({"status":{"enabled":true,"state":state,"paused":c.paused,"lastSync":stamp(last),"warning":l.warning.as_ref().or(l.net_error.as_ref())},
            "settings":c.settings,"device":{"id":self.id,"name":c.name,"port":self.listen.port()},"devices":devices,"pairing":pairing});
        drop(l);
        out["handoffs"] = self.inbox();
        let Ok(i) = self.index.try_lock() else {
            out["status"]["refreshing"] = json!(true);
            let cached = self.summary.lock().unwrap();
            for key in ["count", "projects", "conflicts"] {
                out[key] = cached[key].clone()
            }
            return out;
        };
        let mut projects = vec![];
        let mut conflicts = vec![];
        let mut total = 0;
        for (k, r) in &i.records {
            if k.starts_with("t:") {
                total += 1
            }
            if let Some(id) = k.strip_prefix("p:") {
                let m = i.maps.get(k);
                projects.push(json!({"id":id,"name":name_for(&self.v,&i,k),"files":m.is_some_and(|x|x.files),"path":m.and_then(|m|m.path.as_ref())}));
            }
            if !r.conflicts.is_empty() {
                conflicts.push(json!({"id":k,"kind":kind(k),"title":name_for(&self.v,&i,k),"localTime":r.head.time,"remoteTime":r.conflicts[0].time}));
            }
        }
        out["projects"] = json!(projects);
        out["conflicts"] = json!(conflicts);
        out["count"] = json!(total);
        *self.summary.lock().unwrap() =
            json!({"count":total,"projects":projects,"conflicts":conflicts});
        out
    }
    fn configure(&self, a: &str, x: &Value) -> Result<()> {
        let mut l = self.live.lock().unwrap();
        let mut c = l.config.clone();
        let mut event = Event::Control;
        match a {
            "enable" => {
                c.enabled = true;
                c.paused = false;
                if let Some(name) = x["name"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    ensure!(
                        name.len() <= 80 && !name.chars().any(|c| c.is_control()),
                        "Use a short device name"
                    );
                    c.name = name.into()
                }
                event = Event::Refresh;
            }
            "disable" => {
                c.enabled = false;
                c.peers.clear();
                l.pair = Pairing::default();
                event = Event::Stop;
            }
            "pause" => {
                c.paused = x["value"].as_bool().context("Specify pause or resume")?;
                l.pair = Pairing::default();
                if !c.paused {
                    event = Event::Refresh
                }
            }
            "settings" => {
                update(&mut c, &x["settings"])?;
                event = Event::Refresh
            }
            "pair" => {
                ensure!(!c.paused, "Resume synchronization before pairing");
                let target = x["address"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|a| a.parse().or_else(|_| format!("{a}:48329").parse()))
                    .transpose()
                    .context("Enter a local IP address and optional port")?;
                l.pair = Pairing {
                    until: now() + 120,
                    target,
                    ..Default::default()
                };
                l.net_error = None;
            }
            "cancel_pair" => l.pair = Pairing::default(),
            "approve" => {
                let code = required(x, "code")?.replace(' ', "");
                ensure!(
                    l.pair.until > now()
                        && l.pair
                            .request
                            .as_ref()
                            .is_some_and(|r| r.code.replace(' ', "") == code),
                    "Verification code expired or changed"
                );
                l.pair.approved = true;
            }
            "disconnect" => {
                ensure!(
                    c.peers.remove(required(x, "id")?).is_some(),
                    "Device is already disconnected"
                );
                l.pair = Pairing::default();
                l.net_error = None;
            }
            "sync" => {
                ensure!(!c.paused, "Resume synchronization first");
                event = Event::Refresh;
            }
            _ => bail!("Unknown ChatSeam action"),
        }
        c.save(&self.v)?;
        l.config = c;
        self.signal.notify_all();
        let _ = self.tx.try_send(event);
        Ok(())
    }
    fn project(&self, x: &Value) -> Result<()> {
        let key = format!("p:{}", required(x, "id")?);
        let mut i = self.index.lock().unwrap();
        let m = i
            .maps
            .get_mut(&key)
            .context("This project is unavailable")?;
        if let Some(path) = x["path"].as_str().filter(|s| !s.trim().is_empty()) {
            let root = PathBuf::from(path);
            files::validate_root(&root, &self.home, &self.v.0)?;
            ensure!(
                !m.native.is_empty(),
                "Wait for the project to appear in Codex"
            );
            let mut s = Server::start(&self.home)?;
            let previous = s.call("project/read", json!({"projectId":m.native}))?;
            ensure!(
                previous["project"]["roots"]
                    .as_array()
                    .is_some_and(|r| r.len() <= 1),
                "Multi-root projects must be mapped in Codex"
            );
            s.call(
                "project/update",
                json!({"projectId":m.native,"roots":[{"path":root}]}),
            )?;
            if m.path.as_ref() != Some(&root) {
                m.files = false
            }
            m.path = Some(root);
        }
        if let Some(files) = x["files"].as_bool() {
            if files {
                files::validate_root(
                    m.path
                        .as_deref()
                        .context("Map a local project folder first")?,
                    &self.home,
                    &self.v.0,
                )?;
            }
            m.files = files;
        }
        self.v.save(&i)?;
        let _ = self.tx.try_send(Event::Refresh);
        Ok(())
    }
    fn browse(&self, query: &str) -> Result<Value> {
        let i = self.index.lock().unwrap();
        let mut rows = vec![];
        let q = query.to_lowercase();
        for (k, r) in &i.records {
            if !k.starts_with("t:") {
                continue;
            }
            let x = match i.maps.get(k).and_then(|m| m.summary.as_ref()) {
                Some(summary) if summary["hash"] == r.head.blob.hash => summary.clone(),
                _ => self.v.json(&r.head.blob)?,
            };
            let group = |f: &str, prefix: &str| {
                x[f].as_str()
                    .map(|id| name_for(&self.v, &i, &format!("{prefix}:{id}")))
                    .unwrap_or_default()
            };
            let project = group("project", "p");
            if !q.is_empty()
                && !format!("{} {}", x["title"], project)
                    .to_lowercase()
                    .contains(&q)
                && !self.v.json(&r.head.blob)?["data"]["messages"]
                    .to_string()
                    .to_lowercase()
                    .contains(&q)
            {
                continue;
            }
            let section = group("section", "s");
            rows.push(json!({"id":k,"title":x["title"],"project":project,"section":section,"pinned":section=="Pinned","archived":x["archived"],"updatedAt":x["updatedAt"],"pending":r.pending,"forkedFromId":x["forkedFromId"]}));
        }
        rows.sort_by_key(|r| std::cmp::Reverse((r["pinned"].as_bool(), r["updatedAt"].as_u64())));
        Ok(json!(rows))
    }
    pub fn action(&self, x: &Value) -> Result<Value> {
        let a = required(x, "action")?;
        let id = x["id"].as_str().unwrap_or("");
        let mut extras = json!({});
        match a {
            "status" => (),
            "handoff_check" | "handoff_prepare" => {
                extras["handoff"] =
                    self.switch(id, required(x, "target")?, a == "handoff_prepare")?
            }
            "open_prepared" => self.open_prepared(id)?,
            "project" => self.project(x)?,
            "browse" => extras["conversations"] = self.browse(x["query"].as_str().unwrap_or(""))?,
            "versions" | "open" | "continue" => {
                let settings = self.live.lock().unwrap().config.settings.clone();
                let mut i = self.index.lock().unwrap();
                let r = i.records.get(id).context("Item is no longer available")?;
                if a == "versions" {
                    if x["version"] == "compare" {
                        extras["comparison"] = compare(&self.v, id, r)?;
                    }
                    extras["versions"] = json!(
                        r.conflicts
                            .iter()
                            .chain(r.history.iter().rev())
                            .map(|v| json!({"id":v.blob.hash,"createdAt":v.time,"size":v.blob.len}))
                            .collect::<Vec<_>>()
                    );
                } else if a == "open" {
                    let tid = id.strip_prefix("t:").context("Choose a conversation")?;
                    let v = self.v.json(&r.head.blob)?;
                    extras["conversation"] = json!({"id":id,"title":v["title"],"messages":v["data"]["messages"],"pending":r.pending});
                    if settings.attachments
                        && let Some(images) = i.records.get(&format!("a:{tid}"))
                    {
                        extras["conversation"]["images"] = self.v.json(&images.head.blob)?;
                    }
                } else {
                    let lib = Library {
                        index: &mut i,
                        v: &self.v,
                        home: &self.home,
                        device: &self.id,
                        settings: &settings,
                    };
                    let (tid, context_only) = lib.continue_copy(id)?;
                    extras["threadId"] = json!(tid);
                    extras["message"] = if context_only {
                        json!(format!(
                            "Context prepared. Open codex://threads/{tid} in Codex. The original messages stay in ChatSeam. The new thread appears in the sidebar after your first turn."
                        ))
                    } else {
                        json!("Open the new conversation in Codex. The original remains available.")
                    };
                }
            }
            "resolve" | "restore" => {
                let choice = required(x, if a == "resolve" { "choice" } else { "version" })?;
                ensure!(
                    if a == "resolve" {
                        matches!(choice, "local" | "remote")
                    } else {
                        digest(choice)
                    },
                    "Invalid version choice"
                );
                let mut i = self.index.lock().unwrap();
                let mut next = i.clone();
                let record = next.records.get_mut(id).context("Item is unavailable")?;
                if a == "resolve" {
                    ensure!(
                        !record.conflicts.is_empty(),
                        "This conflict has already been resolved."
                    );
                    if let Some(reviewed) = x["version"].as_str() {
                        ensure!(
                            review_token(record)? == reviewed,
                            "A new change arrived. Review the conflict again before choosing."
                        );
                    }
                }
                record.resolve(&self.id, choice)?;
                self.v.cache_summary(&mut next, id)?;
                self.v.save(&next)?;
                *i = next;
                extras["message"] = if id.starts_with("t:") {
                    json!("Version saved. Use Continue to open the saved conversation.")
                } else {
                    json!("Version saved. Other versions remain in recovery history.")
                };
                let _ = self.tx.try_send(Event::Refresh);
            }
            _ => {
                self.configure(a, x)?;
                if a == "sync" {
                    extras["message"] = json!("Synchronization queued.")
                }
            }
        }
        let mut out = self.describe();
        out.as_object_mut()
            .unwrap()
            .append(extras.as_object_mut().unwrap());
        Ok(out)
    }
}
