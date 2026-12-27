use crate::{
    config::Settings,
    files,
    native::{self, Server, redact},
    store::*,
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap as Map, BTreeSet as Set},
    fs,
    path::{Path, PathBuf},
};
use uuid::Uuid;

const PIN: &str = "01984de2-8f74-7c91-a3b2-5c5e937cf318";
fn list(server: &mut Server, method: &str, mut params: Value) -> Result<Vec<Value>> {
    let mut result = Vec::new();
    params["limit"] = json!(100);
    loop {
        let page = server.call(method, params.clone())?;
        let rows = page["data"]
            .as_array()
            .context("Unsupported list response")?;
        result.extend(rows.iter().cloned());
        let Some(next) = page["nextCursor"].as_str() else {
            break;
        };
        ensure!(
            result.len() < 100_000 && params["cursor"] != next,
            "Invalid pagination"
        );
        params["cursor"] = json!(next);
    }
    Ok(result)
}
fn leaf(s: &str) -> String {
    s.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|n| files::safe(n))
        .unwrap_or("")
        .into()
}
fn label(v: &Value) -> String {
    redact(
        &v.as_str()
            .unwrap_or("")
            .chars()
            .take(500)
            .collect::<String>(),
    )
}
fn appearance(v: &Value) -> Value {
    let mut x = json!({});
    for f in ["color", "icon", "appearance.color", "appearance.marker"] {
        if v[f].is_string() {
            x[f] = json!(label(&v[f]))
        }
    }
    x
}
fn native_key<'a>(i: &'a Index, kind: &str, id: &str) -> Option<&'a str> {
    if id.is_empty() {
        return None;
    }
    i.maps
        .iter()
        .find(|(k, m)| k.starts_with(kind) && m.native == id)
        .map(|(k, _)| &k[2..])
}
fn local_id<'a>(i: &'a Index, k: &str) -> Option<&'a str> {
    i.maps
        .get(k)
        .map(|m| m.native.as_str())
        .filter(|s| !s.is_empty())
}
fn mapped_folder(i: &Index, name: &str) -> Option<PathBuf> {
    if !files::safe(name) || name.contains('/') {
        return None;
    }
    let mut found = Set::new();
    for (k, m) in &i.maps {
        if k.starts_with("p:")
            && let Some(root) = &m.path
            && let Some(parent) = root.parent()
        {
            let candidate = parent.join(name);
            if candidate.is_dir() && !candidate.is_symlink() {
                found.insert(candidate);
            }
        }
    }
    if found.len() == 1 {
        found.pop_first()
    } else {
        None
    }
}

pub struct Library<'a> {
    pub index: &'a mut Index,
    pub v: &'a Vault,
    pub home: &'a Path,
    pub device: &'a str,
    pub settings: &'a Settings,
}
impl Library<'_> {
    fn publish(&mut self, key: &str, value: &Value, fingerprint: String) -> Result<()> {
        if self
            .index
            .maps
            .get(key)
            .is_some_and(|m| m.fingerprint == fingerprint)
        {
            return Ok(());
        }
        let b = self.v.store(&serde_json::to_vec(value)?)?;
        self.index.local(key, b, self.device);
        self.v.cache_summary(self.index, key)?;
        self.index.maps.entry(key.into()).or_default().fingerprint = fingerprint;
        Ok(())
    }
    fn capture_group(&mut self, kind: &str, g: &Value) -> Result<String> {
        let id = g["id"].as_str().context("Unknown group schema")?;
        let name = label(&g["name"]);
        let root = g["roots"][0]["path"].as_str();
        let folder = leaf(root.unwrap_or(""));
        let proposed = if id == PIN {
            hash(PIN)
        } else {
            hash(format!("{name}\n{folder}").to_lowercase())
        };
        let gid = native_key(self.index, kind, id)
            .map(str::to_string)
            .unwrap_or_else(|| {
                let k = format!("{kind}{proposed}");
                if local_id(self.index, &k).is_some() {
                    hash(id)
                } else {
                    proposed
                }
            });
        let key = format!("{kind}{gid}");
        let m = self.index.maps.entry(key.clone()).or_default();
        m.native = id.to_owned();
        if let Some(path) = root {
            if m.path.as_deref().is_some_and(|p| p != Path::new(path)) {
                m.files = false
            }
            m.path = Some(path.into());
        } else if kind == "p:" {
            m.path = None;
            m.files = false;
        }
        let mut group = json!({"name":name});
        if kind == "p:" {
            group["appearance"] = appearance(&g["metadata"]);
            group["folder"] = json!(redact(&folder));
        } else {
            group["appearance"] = appearance(&g["appearance"])
        }
        let fingerprint = hash(serde_json::to_vec(&group)?);
        if kind == "p:"
            && let Some(r) = self.index.records.get(&key)
        {
            let existing = self.v.json(&r.head.blob)?;
            group["folder"] = existing["folder"].clone();
        }
        self.publish(&key, &group, fingerprint)?;
        Ok(gid)
    }
    fn capture_thread(&mut self, t: &Value, archived: bool, groups_ok: bool) -> Result<()> {
        let id = t["id"].as_str().context("Missing thread ID")?;
        Uuid::parse_str(id)?;
        if t["ephemeral"] == true
            || t["status"]["type"] == "active"
            || !t["parentThreadId"].is_null()
        {
            return Ok(());
        }
        let key = format!("t:{id}");
        let m = self.index.maps.entry(key.clone()).or_default();
        m.rollout = t["path"].as_str().map(PathBuf::from);
        let get = |v: &Value, kind: &str| {
            v.as_str()
                .and_then(|id| native_key(self.index, kind, id))
                .map(str::to_string)
        };
        let project = get(&t["projectId"], "p:");
        let section = get(&t["section"]["id"], "s:");
        let title = if t["name"].is_string() {
            label(&t["name"])
        } else {
            label(&t["preview"])
        };
        let mut meta =
            json!({"title":title,"project":project,"section":section,"archived":archived});
        if (!groups_ok || !self.settings.projects)
            && let Some(r) = self.index.records.get(&key)
        {
            let previous = match self.index.maps.get(&key).and_then(|m| m.summary.as_ref()) {
                Some(summary) if summary["hash"] == r.head.blob.hash => summary.clone(),
                _ => self.v.json(&r.head.blob)?,
            };
            for field in ["project", "section"] {
                meta[field] = previous[field].clone();
            }
        }
        let stat = fs::metadata(t["path"].as_str().context("Unavailable thread")?)?;
        let stamp = format!(
            "{}:{:?}:{}:{}",
            stat.len(),
            stat.modified()?,
            meta,
            self.settings.attachments
        );
        if self.index.maps.get(&key).is_some_and(|m| m.stamp == stamp) {
            return Ok(());
        }
        let rollout = t["path"].as_str().map(Path::new);
        if crate::handoff::unfinished(self.home, rollout) && self.index.records.contains_key(&key) {
            return Ok(());
        }
        let mut data = native::export(self.home, t, self.settings.attachments)?;
        if data["messages"].as_array().is_none_or(Vec::is_empty) {
            return Ok(());
        }
        let images = data
            .as_object_mut()
            .context("Unknown session layout")?
            .remove("images");
        if let Some(images) = images
            && images.as_array().is_some_and(|v| !v.is_empty())
        {
            self.publish(
                &format!("a:{id}"),
                &images,
                hash(serde_json::to_vec(&images)?),
            )?;
        }
        let fp = hash(serde_json::to_vec(&(&meta, &data["messages"]))?);
        let mut value = meta;
        value["data"] = data;
        value["createdAt"] = t["createdAt"].clone();
        value["updatedAt"] = t["updatedAt"].clone();
        value["forkedFromId"] = t["forkedFromId"].clone();
        value["folder"] = json!(redact(&leaf(t["cwd"].as_str().unwrap_or(""))));
        self.publish(&key, &value, fp)?;
        let m = self.index.maps.entry(key).or_default();
        m.native = id.into();
        m.stamp = stamp;
        Ok(())
    }
    fn order(&mut self, key: &str, order: Vec<String>) -> Result<()> {
        if !order.is_empty() && !self.index.records.get(key).is_some_and(|r| r.pending) {
            self.publish(key, &json!(order), hash(serde_json::to_vec(&order)?))?;
        }
        Ok(())
    }
    fn capture_groups(&mut self, s: &mut Server) -> Result<()> {
        let projects = list(s, "project/list", json!({}))?;
        let sections = list(s, "threadSection/list", json!({}))?;
        let mut ids = Vec::new();
        for p in projects {
            ids.push(self.capture_group("p:", &p)?)
        }
        self.order("o:projects", ids)?;
        for section in sections {
            let key = self.capture_group("s:", &section)?;
            if self.settings.conversations {
                let entries = list(
                    s,
                    "thread/list",
                    json!({"sectionId":section["id"],"sortKey":"section_position","sortDirection":"asc","modelProviders":[]}),
                )?;
                self.order(
                    &format!("o:{key}"),
                    entries
                        .iter()
                        .filter_map(|t| t["id"].as_str().map(str::to_owned))
                        .collect(),
                )?;
            }
        }
        Ok(())
    }
    fn capture(&mut self, s: &mut Server, issues: &mut usize) -> Result<bool> {
        // Older app-servers may expose threads without the two organization APIs.
        // Keep the text library usable, but withhold projections on an incomplete scan.
        let groups_ok = !self.settings.projects || self.capture_groups(s).is_ok();
        if !groups_ok {
            *issues += 1;
        }
        if self.settings.conversations {
            for archived in [false, true] {
                let threads = list(
                    s,
                    "thread/list",
                    json!({"archived":archived,"modelProviders":[],"sourceKinds":["cli","vscode","appServer","exec"],"currentAccountOnly":true}),
                )?;
                for t in threads {
                    if let Err(_e) = self.capture_thread(&t, archived, groups_ok) {
                        *issues += 1
                    }
                }
            }
        }
        Ok(groups_ok)
    }
    fn group(&mut self, s: &mut Server, k: &str, v: &Value) -> Result<()> {
        let project = k.starts_with("p:");
        let mut native = local_id(self.index, k).map(str::to_string);
        let name = label(&v["name"]);
        ensure!(!name.trim().is_empty(), "Unnamed group");
        let style = appearance(&v["appearance"]);
        let mut actual = v.clone();
        if project {
            let mut fields = json!({"name":name,"metadata":style});
            if let Some(id) = &native {
                let current = s.call("project/read", json!({"projectId":id}))?;
                let mut meta = current["project"]["metadata"].clone();
                for f in ["color", "icon", "appearance.color", "appearance.marker"] {
                    if let Some(m) = meta.as_object_mut() {
                        m.remove(f);
                    }
                    if style[f].is_string() {
                        meta[f] = style[f].clone()
                    }
                }
                fields["projectId"] = json!(id);
                fields["metadata"] = meta;
                s.call("project/update", fields)?;
            } else {
                let folder = v["folder"].as_str().unwrap_or("");
                let path = self
                    .index
                    .maps
                    .get(k)
                    .and_then(|m| m.path.clone())
                    .or_else(|| mapped_folder(self.index, folder));
                fields["roots"] = json!(path.iter().map(|p| json!({"path":p})).collect::<Vec<_>>());
                fields["idempotencyKey"] = json!(format!("chatseam-{k}"));
                let r = s.call("project/create", fields)?;
                native = r["project"]["id"].as_str().map(str::to_string);
                self.index.maps.entry(k.into()).or_default().path = path;
            }
            actual["folder"] = json!(
                self.index
                    .maps
                    .get(k)
                    .and_then(|m| m.path.as_deref())
                    .map(|p| leaf(&p.to_string_lossy()))
                    .unwrap_or_default()
            );
        } else if k[2..] == hash(PIN) {
            native = Some(PIN.into());
        } else if let Some(id) = &native {
            s.call(
                "threadSection/update",
                json!({"sectionId":id,"name":name,"appearance":style}),
            )?;
        } else {
            let result = s.call(
                "threadSection/create",
                json!({"name":name,"appearance":style}),
            )?;
            native = result["section"]["id"].as_str().map(str::to_string);
        }
        let m = self.index.maps.entry(k.into()).or_default();
        m.native = native.context("No group returned")?;
        m.fingerprint = hash(serde_json::to_vec(&actual)?);
        Ok(())
    }
    fn metadata(&self, s: &mut Server, id: &str, v: &Value) -> Result<()> {
        let title = label(&v["title"]);
        if !title.trim().is_empty() {
            s.call("thread/name/set", json!({"threadId":id,"name":title}))?;
        }
        if self.settings.projects {
            if let Some(project) = v["project"]
                .as_str()
                .and_then(|p| local_id(self.index, &format!("p:{p}")))
            {
                s.call(
                    "thread/metadata/update",
                    json!({"threadId":id,"projectId":project}),
                )?;
            }
            if let Some(section) = v["section"]
                .as_str()
                .and_then(|p| local_id(self.index, &format!("s:{p}")))
            {
                s.call(
                    "thread/section/move",
                    json!({"threadId":id,"sectionId":section}),
                )?;
            }
        }
        Ok(())
    }
    pub fn resume(&self, s: &mut Server, id: &str, v: &Value) -> Result<String> {
        let mapped = v["project"]
            .as_str()
            .and_then(|p| self.index.maps.get(&format!("p:{p}")))
            .and_then(|m| m.path.clone())
            .filter(|p| p.is_dir());
        let cwd = mapped
            .or_else(|| mapped_folder(self.index, v["folder"].as_str().unwrap_or("")))
            .unwrap_or_else(|| self.v.0.join("Unmapped"));
        fs::create_dir_all(&cwd)?;
        let new_id = native::import(s, self.home, &v["data"], id, &cwd)?;
        self.metadata(s, &new_id, v)?;
        Ok(new_id)
    }
    fn thread(&mut self, s: &mut Server, k: &str, v: &Value) -> Result<bool> {
        let id = &k[2..];
        Uuid::parse_str(id)?;
        let old = self.index.records[k]
            .seen
            .as_ref()
            .map(|rev| self.v.json(&rev.blob))
            .transpose()?;
        if let Some(old) = old {
            // Existing sessions are owned by a different app-server. Never replace or truncate them.
            if old["data"]["messages"] != v["data"]["messages"] {
                return Ok(false);
            }
            self.metadata(s, id, v)?;
            if self.settings.projects {
                if !old["section"].is_null() && v["section"].is_null() {
                    s.call(
                        "thread/section/move",
                        json!({"threadId":id,"sectionId":null}),
                    )?;
                }
                if !old["project"].is_null() && v["project"].is_null() {
                    s.call(
                        "thread/metadata/update",
                        json!({"threadId":id,"projectId":""}),
                    )?;
                }
            }
            if old["archived"] == true && v["archived"] != true {
                s.call("thread/unarchive", json!({"threadId":id}))?;
            }
        } else {
            self.resume(s, id, v)?;
        }
        if v["archived"] == true {
            s.call("thread/archive", json!({"threadId":id}))?;
        }
        let m = self.index.maps.entry(k.to_owned()).or_default();
        m.native = id.to_owned();
        let meta = json!({"title":v["title"],"project":v["project"],"section":v["section"],"archived":v["archived"]});
        m.fingerprint = hash(serde_json::to_vec(&(meta, &v["data"]["messages"]))?);
        m.stamp.clear();
        Ok(true)
    }
    fn reorder(&self, s: &mut Server, k: &str, order: &Value) -> Result<()> {
        let items = order.as_array().context("Unknown sidebar order")?;
        ensure!(items.len() <= 10000, "Order size exceeded");
        let mut before: Option<String> = None;
        for item in items.iter().rev() {
            let id = item.as_str().context("Invalid group order")?;
            if k == "o:projects" {
                let Some(native) = local_id(self.index, &format!("p:{id}")) else {
                    continue;
                };
                s.call(
                    "project/move",
                    json!({"projectId":native,"beforeProjectId":before}),
                )?;
                before = Some(native.into());
            } else {
                let Some(section) = local_id(self.index, &format!("s:{}", &k[2..])) else {
                    continue;
                };
                let Some(r) = self.index.records.get(&format!("t:{id}")) else {
                    continue;
                };
                if r.seen.is_none() || self.v.json(&r.head.blob)?["section"] != k[2..] {
                    continue;
                }
                s.call(
                    "thread/section/move",
                    json!({"sectionId":section,"threadId":id,"beforeThreadId":before}),
                )?;
                before = Some(id.into());
            }
        }
        Ok(())
    }

    pub fn refresh(&mut self) -> Result<usize> {
        let mut issues = 0;
        let mut server = if self.settings.projects || self.settings.conversations {
            let mut s = Server::start(self.home)?;
            self.capture(&mut s, &mut issues)?.then_some(s)
        } else {
            None
        };
        if self.settings.files {
            let dirs = self
                .index
                .maps
                .iter()
                .filter(|(k, m)| k.starts_with("p:") && m.files)
                .filter_map(|(k, m)| Some((k[2..].to_string(), m.path.clone()?)))
                .collect::<Map<_, _>>();
            for (id, path) in dirs {
                let Ok(root) = files::validate_root(&path, self.home, &self.v.0) else {
                    issues += 1;
                    continue;
                };
                if files::scan(
                    self.v,
                    self.index,
                    self.device,
                    &id,
                    &root,
                    &self.settings.excludes,
                )
                .is_err()
                {
                    issues += 1;
                    continue;
                }
                let prefix = format!("f:{id}:");
                for (k, r) in &mut self.index.records {
                    if r.pending
                        && !r.missing
                        && r.conflicts.is_empty()
                        && let Some(rel) = k.strip_prefix(&prefix)
                        && files::apply(self.v, r, &root, rel, &self.settings.excludes).is_err()
                    {
                        issues += 1
                    }
                }
            }
        }
        let Some(mut s) = server.take() else {
            return Ok(issues);
        };
        self.v.save(self.index)?;
        for kind in ["p:", "s:", "t:", "o:"] {
            if (kind == "t:" && !self.settings.conversations)
                || (kind != "t:" && !self.settings.projects)
            {
                continue;
            }
            let keys = self
                .index
                .records
                .iter()
                .filter(|(k, r)| {
                    k.starts_with(kind) && r.pending && r.conflicts.is_empty() && !r.missing
                })
                .map(|(k, _)| k.clone())
                .collect::<Vec<_>>();
            for k in keys {
                let v = self.v.json(&self.index.records[&k].head.blob)?;
                let result = match kind {
                    "t:" => self.thread(&mut s, &k, &v),
                    "o:" => self.reorder(&mut s, &k, &v).map(|_| true),
                    _ => self.group(&mut s, &k, &v).map(|_| true),
                };
                match result {
                    Ok(true) => self.index.records.get_mut(&k).unwrap().projected(),
                    Ok(false) => (),
                    Err(e) => {
                        if std::env::var_os("CHATSEAM_TEST_DIAGNOSTICS").is_some() {
                            eprintln!("Projection {kind}: {e:#}")
                        }
                        issues += 1;
                    }
                }
            }
        }
        Ok(issues)
    }

    pub fn continue_copy(&self, key: &str) -> Result<(String, bool)> {
        if !key.starts_with("t:") {
            bail!("Choose a conversation")
        }
        let v = self.v.json(
            &self
                .index
                .records
                .get(key)
                .context("Conversation missing")?
                .head
                .blob,
        )?;
        let mut server = Server::start(self.home)?;
        let mapped = v["project"]
            .as_str()
            .and_then(|p| self.index.maps.get(&format!("p:{p}")))
            .and_then(|m| m.path.clone())
            .filter(|p| p.is_dir());
        let cwd = mapped
            .or_else(|| mapped_folder(self.index, v["folder"].as_str().unwrap_or("")))
            .unwrap_or_else(|| self.v.0.join("Unmapped"));
        fs::create_dir_all(&cwd)?;
        let (id, context_only) = native::recover(
            &mut server,
            self.home,
            &v["data"],
            &Uuid::now_v7().to_string(),
            &cwd,
        )?;
        if !context_only {
            self.metadata(&mut server, &id, &v)?;
        }
        Ok((id, context_only))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn map_across_drives_and_users() {
        assert_eq!(leaf(r"D:\Users\other\Code\canvas\"), "canvas");
        assert_eq!(leaf("/Users/olivia/Code/canvas"), "canvas");
        assert!(leaf("D:\\").is_empty());
        let d = tempfile::tempdir().unwrap();
        let mut i = Index::default();
        for p in ["a", "b"] {
            fs::create_dir_all(d.path().join(p).join("canvas")).unwrap();
            i.maps.insert(
                format!("p:{p}"),
                Mapping {
                    path: Some(d.path().join(p).join("other")),
                    ..Default::default()
                },
            );
            if p == "a" {
                assert!(mapped_folder(&i, "canvas").is_some())
            }
        }
        assert!(mapped_folder(&i, "canvas").is_none());
        assert!(mapped_folder(&i, "missing").is_none());
    }
}
