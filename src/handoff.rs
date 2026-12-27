//! A handoff is a request to prepare a saved revision, never an RPC to run a task.
//! Both ends recheck the selected revision. Only a local user can open it.
use crate::{
    engine::{Core, Event},
    files,
    library::Library,
    native::Server,
    store::*,
    transport::SecureChannel,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap as Map,
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::Command,
};
use uuid::Uuid;

#[derive(Default, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Workspace {
    missing: bool,
    dirty: Option<bool>,
    signature: Option<String>,
    files: bool,
    count: usize,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Request {
    nonce: Uuid,
    thread: String,
    revision: String,
    prepare: bool,
    source: Workspace,
}
struct Outgoing {
    request: Request,
    created: u64,
    answer: Option<Value>,
}
#[derive(Default)]
pub struct Queue {
    jobs: Map<String, Outgoing>,
    recent: Map<String, (Uuid, Value)>,
}

pub fn unfinished(home: &Path, path: Option<&Path>) -> bool {
    let Some(path) = path else { return false };
    let read = || -> Result<bool> {
        let real = path.canonicalize()?;
        let root = home.canonicalize()?;
        ensure!(
            real.starts_with(root.join("sessions"))
                || real.starts_with(root.join("archived_sessions")),
            "Not a rollout"
        );
        let mut f = fs::File::open(real)?;
        let len = f.metadata()?.len();
        let start = len.saturating_sub(512 * 1024);
        f.seek(SeekFrom::Start(start))?;
        let mut data = Vec::new();
        f.take(512 * 1024).read_to_end(&mut data)?;
        for line in data.rsplit(|c| *c == b'\n') {
            if line.is_empty() {
                continue;
            }
            let Ok(row) = serde_json::from_slice::<Value>(line) else {
                continue;
            };
            if row["type"] != "event_msg" {
                continue;
            }
            match row["payload"]["type"].as_str() {
                Some("task_complete" | "turn_aborted" | "task_aborted") => return Ok(false),
                Some("task_started" | "turn_started") => return Ok(true),
                _ => (),
            }
        }
        Ok(false)
    };
    read().unwrap_or(false)
}

fn git(path: &Path, args: &[&str]) -> Option<Vec<u8>> {
    if !path.join(".git").exists() {
        return None;
    }
    let mut cmd = Command::new("git");
    cmd.env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args([
            "--no-pager",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
            "-C",
        ])
        .arg(path)
        .args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let out = cmd.output().ok()?;
    out.status.success().then_some(out.stdout)
}
fn workspace(
    root: Option<&Path>,
    required: bool,
    files_enabled: bool,
    rules: &[String],
) -> Workspace {
    let mut w = Workspace {
        files: files_enabled,
        ..Default::default()
    };
    let Some(root) = root.filter(|p| p.is_dir()) else {
        w.missing = required;
        return w;
    };
    w.dirty = git(
        root,
        &[
            "status",
            "--short",
            "--ignore-submodules=all",
            "--untracked-files=normal",
        ],
    )
    .map(|data| !data.is_empty());
    let mut entries = Map::new();
    let mut bytes = 0;
    let walk = ignore::WalkBuilder::new(root)
        .hidden(false)
        .parents(false)
        .git_global(false)
        .git_exclude(false)
        .require_git(false)
        .follow_links(false)
        .filter_entry(|e| {
            e.depth() == 0
                || e.file_name().to_str().is_some_and(files::safe) && !e.path().is_symlink()
        })
        .build();
    for entry in walk {
        let Ok(entry) = entry else { return w };
        if !entry.file_type().is_some_and(|f| f.is_file()) {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(root) else {
            continue;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        if files::destination(root, &rel, rules).is_err() {
            continue;
        }
        let Ok(m) = entry.path().metadata() else {
            return w;
        };
        bytes += m.len();
        if bytes > LIMIT as u64 || entries.len() >= 10000 {
            return w;
        }
        let Ok(data) = fs::read(entry.path()) else {
            return w;
        };
        entries.insert(rel, hash(data));
    }
    w.count = entries.len();
    let head = git(root, &["rev-parse", "--verify", "HEAD"]);
    // Only an aggregate comparison digest is shared. Never send local paths or Git output.
    w.signature = Some(hash(
        serde_json::to_vec(&(head, entries)).unwrap_or_default(),
    ));
    w
}

fn result(name: &str, status: &str, message: &str) -> Value {
    json!({"name":name,"status":status,"online":status!="offline","message":message,"ready":status=="ready","active":false})
}

impl Core {
    pub fn inbox(&self) -> Value {
        fs::read(self.v.0.join("handoffs.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<Value>>(&b).ok())
            .map(Value::Array)
            .unwrap_or_else(|| json!([]))
    }
    fn remember_prepared(
        &self,
        key: &str,
        rev: &str,
        tid: &str,
        title: &str,
        msg: &str,
    ) -> Result<()> {
        let mut inbox = self.inbox();
        let entries = inbox.as_array_mut().unwrap();
        entries.retain(|v| v["id"] != key || v["revision"] != rev);
        entries.insert(0,json!({"id":key,"revision":rev,"threadId":tid,"title":title,"message":msg,"createdAt":now()}));
        entries.truncate(20);
        atomic(
            &self.v.0.join("handoffs.json"),
            &serde_json::to_vec(&inbox)?,
        )
    }
    pub fn open_prepared(&self, id: &str) -> Result<()> {
        let tid = Uuid::parse_str(id)?;
        ensure!(
            self.inbox()
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["threadId"] == id),
            "Prepare this conversation on this computer first"
        );
        ensure!(
            std::env::var_os("CHATSEAM_LOOPBACK").is_none(),
            "Opening the desktop is disabled in isolated tests"
        );
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            Command::new("explorer.exe")
                .arg(format!("codex://threads/{tid}"))
                .creation_flags(0x08000000)
                .spawn()?;
        }
        #[cfg(not(windows))]
        anyhow::bail!("Open codex://threads/{tid} in Codex");
        #[cfg(windows)]
        Ok(())
    }

    fn location(&self, key: &str) -> Result<(String, Option<PathBuf>, Workspace, bool)> {
        let settings = self.live.lock().unwrap().config.settings.clone();
        let i = self.index.lock().unwrap();
        let r = i.records.get(key).context("Choose a saved conversation")?;
        ensure!(
            r.conflicts.is_empty(),
            "Resolve this conversation's conflicting versions first"
        );
        let v = self.v.json(&r.head.blob)?;
        let p = v["project"].as_str().unwrap_or("");
        let m = i.maps.get(&format!("p:{p}"));
        let path = m.and_then(|m| m.path.clone());
        let files = settings.files && m.is_some_and(|m| m.files);
        let active = unfinished(
            &self.home,
            i.maps.get(key).and_then(|m| m.rollout.as_deref()),
        );
        let rev = r.head.blob.hash.clone();
        drop(i);
        let validated = path
            .as_deref()
            .and_then(|p| files::validate_root(p, &self.home, &self.v.0).ok());
        let info = workspace(
            validated.as_deref(),
            !p.is_empty(),
            files,
            &settings.excludes,
        );
        Ok((rev, path, info, active))
    }

    pub fn switch(&self, key: &str, target: &str, prepare: bool) -> Result<Value> {
        Uuid::parse_str(key.strip_prefix("t:").context("Choose a conversation")?)?;
        let local = target == "local" || target == self.id;
        let l = self.live.lock().unwrap();
        let name = if local {
            l.config.name.clone()
        } else {
            ensure!(
                l.config.settings.conversations,
                "Enable conversation synchronization for remote preparation"
            );
            let peer = l
                .config
                .peers
                .get(target)
                .context("Pair this computer first")?;
            if l.config.paused || peer.last + 75 < now() {
                return Ok(result(
                    &peer.name,
                    "offline",
                    "Computer unavailable. Continue on this PC using your saved copy.",
                ));
            }
            peer.name.clone()
        };
        drop(l);
        if !prepare {
            let q = self.switches.lock().unwrap();
            if let Some(job) = q.jobs.get(target)
                && job.request.thread == key
                && job.created + if job.request.prepare { 30 } else { 4 } > now()
            {
                if let Some(v) = &job.answer {
                    return Ok(v.clone());
                }
                return Ok(result(
                    &name,
                    "pending",
                    "Checking the destination workspace…",
                ));
            }
        }
        let (revision, _, source, active) = self.location(key)?;
        if active {
            let mut r = result(
                &name,
                "blocked",
                "A turn appears to be running or unfinished. Wait for it to finish or stop it in Codex before switching.",
            );
            r["active"] = json!(true);
            return Ok(r);
        }
        let r = Request {
            nonce: Uuid::now_v7(),
            thread: key.into(),
            revision,
            prepare,
            source,
        };
        if local {
            let v = self.destination(&r, true)?;
            if prepare && v["status"] == "prepared" {
                self.switches.lock().unwrap().jobs.insert(
                    target.to_owned(),
                    Outgoing {
                        request: r,
                        created: now(),
                        answer: Some(v.clone()),
                    },
                );
            }
            return Ok(v);
        }
        let mut q = self.switches.lock().unwrap();
        if prepare {
            let job = q
                .jobs
                .get(target)
                .context("Check the destination before confirming")?;
            ensure!(
                job.request.thread == key
                    && job.request.revision == r.revision
                    && job.created + 90 > now()
                    && job.answer.as_ref().is_some_and(|a| a["ready"] == true),
                "The saved conversation changed. Check the destination again."
            );
        }
        q.jobs.insert(
            target.to_owned(),
            Outgoing {
                request: r,
                created: now(),
                answer: None,
            },
        );
        let _ = self.tx.try_send(Event::Control);
        Ok(result(
            &name,
            "pending",
            if prepare {
                "Preparing the saved conversation…"
            } else {
                "Checking the destination workspace…"
            },
        ))
    }

    fn destination(&self, r: &Request, local: bool) -> Result<Value> {
        let (name, settings) = {
            let l = self.live.lock().unwrap();
            (l.config.name.clone(), l.config.settings.clone())
        };
        let k = &r.thread;
        let tid = k.strip_prefix("t:").context("Missing thread ID")?;
        Uuid::parse_str(tid)?;
        let (rev, path, w, active) = self.location(k)?;
        ensure!(
            rev == r.revision,
            "The two saved versions differ. Synchronize and resolve conflicts first."
        );
        let mut i = self.index.lock().unwrap();
        let record = i.records.get(k).context("Conversation missing")?;
        ensure!(
            record.head.blob.hash == rev && record.conflicts.is_empty(),
            "Saved version changed"
        );
        let x = self.v.json(&record.head.blob)?;
        let project = x["project"].as_str().unwrap_or("");
        let dirty = w.dirty == Some(true) || r.source.dirty == Some(true);
        let differences =
            !local && (w.signature != r.source.signature || w.count != r.source.count);
        let missing = w.missing || !local && w.count < r.source.count;
        let mut output = json!({"name":name,"local":local,"online":true,"active":active,"project":project,
            "path":if local{path.clone()}else{None},"files":w.files && r.source.files,
            "dirty":dirty,"differences":differences,"missing":missing,"folderMissing":w.missing,"status":"ready","ready":true});
        let mut msg = vec![];
        if active {
            msg.push("A turn appears unfinished. Wait or stop it in Codex first.")
        }
        if w.missing {
            msg.push("Choose the matching project folder on the destination in Projects.")
        }
        if dirty {
            msg.push("Uncommitted changes detected. Review them before continuing.")
        }
        if differences {
            msg.push("Workspace contents differ. File sync requires both computers to opt in.")
        }
        if w.signature.is_none() && !project.is_empty() && !w.missing {
            msg.push("Full workspace comparison unavailable.")
        }
        if !local && w.signature.is_some() && !w.missing && !differences && !dirty && !active {
            msg.push("No differences detected in the files checked.")
        }
        if active || w.missing {
            output["ready"] = json!(false);
            output["status"] = json!("blocked");
        } else if r.prepare {
            let mut server = Server::start(&self.home)?;
            let previous = self.inbox();
            let saved = previous
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["id"] == *k && e["revision"] == rev)
                .and_then(|e| e["threadId"].as_str());
            let mut found = None;
            for candidate in [saved, (!record.pending).then_some(tid)]
                .into_iter()
                .flatten()
            {
                if let Ok(existing) = server.call(
                    "thread/read",
                    json!({"threadId":candidate,"includeTurns":false}),
                ) {
                    let cwd = existing["thread"]["cwd"].as_str().map(Path::new);
                    if path.as_ref().is_none_or(|p| {
                        Some(p.as_path()) == cwd
                            || p.canonicalize().ok() == cwd.and_then(|p| p.canonicalize().ok())
                    }) {
                        found = Some(candidate.to_owned());
                        break;
                    }
                }
            }
            let (new_id, context_only) = if let Some(id) = found {
                (id, false)
            } else {
                let lib = Library {
                    index: &mut i,
                    v: &self.v,
                    home: &self.home,
                    device: &self.id,
                    settings: &settings,
                };
                lib.continue_copy(k)?
            };
            let how = if context_only {
                "Only model context could be prepared. Saved messages stay in ChatSeam."
            } else if new_id == tid {
                "The existing conversation is ready."
            } else {
                "A new conversation is ready. The original is unchanged."
            };
            self.remember_prepared(
                k,
                &rev,
                &new_id,
                x["title"].as_str().unwrap_or("Conversation"),
                how,
            )?;
            msg.clear();
            msg.push(how);
            msg.push(if local {
                "Open it here to run your next task on this computer."
            } else {
                "Open ChatSeam on the selected computer and choose Prepared conversations. This chat still runs on the original computer."
            });
            output["threadId"] = json!(new_id);
            output["status"] = json!("prepared");
            output["ready"] = json!(false);
        } else {
            msg.push("Preparing a conversation does not run a task or interrupt the original.");
        }
        output["message"] = json!(msg.join(" "));
        Ok(output)
    }

    pub fn switch_exchange(&self, peer: &str, ch: &mut SecureChannel) -> Result<()> {
        let enabled = self.live.lock().unwrap().config.settings.conversations;
        let job = self
            .switches
            .lock()
            .unwrap()
            .jobs
            .get(peer)
            .filter(|j| enabled && j.answer.is_none() && j.created + 90 > now())
            .map(|j| j.request.clone());
        ch.send(&serde_json::to_vec(&job)?)?;
        let incoming: Option<Request> = serde_json::from_slice(&ch.recv()?)?;
        let response = if let Some(r) = incoming.filter(|_| enabled) {
            let existing = self
                .switches
                .lock()
                .unwrap()
                .recent
                .get(peer)
                .filter(|(id, _)| *id == r.nonce)
                .map(|(_, v)| v.clone());
            let v = if let Some(v) = existing {
                v
            } else {
                let outcome=self.destination(&r,false).unwrap_or_else(|_|result("Destination","blocked","The destination is not ready. Check for pending changes, conflicts or an unmapped folder."));
                self.switches
                    .lock()
                    .unwrap()
                    .recent
                    .insert(peer.into(), (r.nonce, outcome.clone()));
                outcome
            };
            json!({"nonce":r.nonce,"result":v})
        } else {
            Value::Null
        };
        ch.send(&serde_json::to_vec(&response)?)?;
        let answer: Value = serde_json::from_slice(&ch.recv()?)?;
        if let Some(job) = job
            && let Some(slot) = self.switches.lock().unwrap().jobs.get_mut(peer)
            && job.nonce == slot.request.nonce
            && answer["nonce"] == job.nonce.to_string()
        {
            let mut v = answer["result"].clone();
            ensure!(v.is_object(), "Invalid destination reply");
            v["local"] = json!(false);
            slot.answer = Some(v)
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_active_turn_and_respects_boundaries() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("sessions/thread.jsonl");
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        let sample = |s| json!({"type":"event_msg","payload":{"type":s}}).to_string();
        fs::write(&p, sample("task_started")).unwrap();
        assert!(unfinished(d.path(), Some(&p)));
        fs::write(
            &p,
            format!("{}\n{}", sample("task_started"), sample("task_complete")),
        )
        .unwrap();
        assert!(!unfinished(d.path(), Some(&p)));
    }
}
