use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap as Map,
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use tempfile::NamedTempFile;

pub const BLOCK: usize = 48 * 1024;
pub const LIMIT: usize = 128 * 1024 * 1024;
pub const SCHEMA: u32 = 1;
pub type Clock = Map<String, u64>;

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
pub fn hash(b: impl AsRef<[u8]>) -> String {
    hex::encode(Sha256::digest(b))
}
pub fn digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}
pub fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().context("missing parent")?;
    fs::create_dir_all(dir)?;
    let mut tmp = NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    #[cfg(unix)]
    fs::File::open(dir)?.sync_all()?;
    Ok(())
}

#[derive(Clone, Debug)]
pub struct Vault(pub PathBuf);
impl Vault {
    pub fn path(&self, id: &str) -> Result<PathBuf> {
        ensure!(digest(id), "Invalid object ID");
        Ok(self.0.join("objects").join(&id[..2]).join(id))
    }
    pub fn block(&self, id: &str) -> Result<Vec<u8>> {
        let path = self.path(id)?;
        ensure!(path.metadata()?.len() <= BLOCK as u64, "Oversized block");
        let b = fs::read(path)?;
        ensure!(hash(&b) == id, "Damaged block");
        Ok(b)
    }
    pub fn put(&self, id: &str, b: &[u8]) -> Result<()> {
        ensure!(
            b.len() <= BLOCK && hash(b) == id,
            "Block failed integrity check"
        );
        if self.block(id).is_err() {
            atomic(&self.path(id)?, b)?
        }
        Ok(())
    }
    pub fn store(&self, b: &[u8]) -> Result<Blob> {
        ensure!(b.len() <= LIMIT, "Item exceeds the transfer limit");
        let mut blocks = Vec::new();
        for part in b.chunks(BLOCK) {
            let id = hash(part);
            self.put(&id, part)?;
            blocks.push(id);
        }
        Ok(Blob {
            hash: hash(b),
            len: b.len(),
            blocks,
        })
    }
    pub fn read(&self, b: &Blob) -> Result<Vec<u8>> {
        b.validate()?;
        let mut data = Vec::with_capacity(b.len);
        for id in &b.blocks {
            data.extend(self.block(id)?)
        }
        ensure!(
            data.len() == b.len && hash(&data) == b.hash,
            "Incomplete item"
        );
        Ok(data)
    }
    pub fn json(&self, b: &Blob) -> Result<Value> {
        Ok(serde_json::from_slice(&self.read(b)?)?)
    }
    pub fn cache_summary(&self, index: &mut Index, k: &str) -> Result<()> {
        if !k.starts_with("t:") {
            return Ok(());
        }
        let blob = &index.records[k].head.blob;
        let mut v = self.json(blob)?;
        let obj = v.as_object_mut().context("Missing conversation metadata")?;
        obj.retain(|name, _| {
            matches!(
                name.as_str(),
                "title"
                    | "section"
                    | "project"
                    | "archived"
                    | "updatedAt"
                    | "forkedFromId"
                    | "interrupted"
            )
        });
        obj.insert("hash".into(), Value::String(blob.hash.clone()));
        index.maps.entry(k.into()).or_default().summary = Some(v);
        Ok(())
    }
    pub fn load(&self) -> Result<Index> {
        let path = self.0.join("index.json");
        if !path.try_exists()? {
            ensure!(
                !self.0.join("index.prev").try_exists()?,
                "Index missing. Restore your backup first."
            );
            return Ok(Index::default());
        }
        decode(&fs::read(path)?)
    }
    pub fn rollback(&self) -> Result<()> {
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.0.join("active.lock"))?;
        lock.try_lock()
            .context("Stop the helper before restoring the index")?;
        let data = fs::read(self.0.join("index.prev"))?;
        let old = decode(&data)?;
        for r in old.records.values() {
            for rev in std::iter::once(&r.head)
                .chain(&r.history)
                .chain(&r.conflicts)
            {
                self.read(&rev.blob)?;
            }
        }
        let current = self.0.join("index.json");
        if current.try_exists()? {
            let original = fs::read(&current)?;
            atomic(
                &self
                    .0
                    .join(format!("index-{}.before-restore", uuid::Uuid::now_v7())),
                &original,
            )?;
        }
        atomic(&current, &data)
    }
    pub fn save(&self, index: &Index) -> Result<()> {
        let path = self.0.join("index.json");
        if path.try_exists()? {
            let old = fs::read(&path)?;
            decode(&old)?;
            atomic(&self.0.join("index.prev"), &old)?;
        }
        let bytes = serde_json::to_vec(index)?;
        let mut out = hash(&bytes).into_bytes();
        out.push(b'\n');
        out.extend(bytes);
        atomic(&path, &out)
    }
}

fn decode(data: &[u8]) -> Result<Index> {
    ensure!(
        data.len() >= 65 && hash(&data[65..]).as_bytes() == &data[..64] && data[64] == b'\n',
        "Damaged ChatSeam index. Restore the previous snapshot."
    );
    let x: Index = serde_json::from_slice(&data[65..])?;
    ensure!(x.schema == SCHEMA, "Unsupported ChatSeam storage version");
    Ok(x)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Blob {
    pub hash: String,
    pub len: usize,
    pub blocks: Vec<String>,
}
impl Blob {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.len <= LIMIT
                && self.blocks.len() == self.len.div_ceil(BLOCK)
                && digest(&self.hash)
                && self.blocks.iter().all(|id| digest(id)),
            "Malformed manifest"
        );
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Revision {
    pub blob: Blob,
    pub clock: Clock,
    pub time: u64,
}
impl Revision {
    pub fn validate(&self) -> Result<()> {
        self.blob.validate()?;
        ensure!(
            !self.clock.is_empty()
                && self.clock.len() <= 64
                && self
                    .clock
                    .iter()
                    .all(|(k, &v)| digest(k) && v > 0 && v < u64::MAX - 1_000_000),
            "Invalid revision"
        );
        Ok(())
    }
}

fn join(a: &mut Clock, b: &Clock) {
    for (k, v) in b {
        let n = a.entry(k.clone()).or_default();
        *n = (*n).max(*v)
    }
}
pub fn dominates(a: &Clock, b: &Clock) -> bool {
    b.iter().all(|(k, v)| a.get(k).unwrap_or(&0) >= v)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Record {
    pub head: Revision,
    pub history: Vec<Revision>,
    pub conflicts: Vec<Revision>,
    // The local projection may lag the newest remote head, e.g. an open native thread.
    pub seen: Option<Revision>,
    pub pending: bool,
    pub missing: bool,
}
impl Record {
    fn archive(&mut self, r: Revision) {
        if !self.history.iter().any(|v| v.blob.hash == r.blob.hash) {
            self.history.push(r)
        }
    }
    fn replace(&mut self, r: Revision, pending: bool) {
        let old = std::mem::replace(&mut self.head, r);
        self.archive(old);
        self.pending = pending;
    }
    fn receive(&mut self, mut r: Revision) {
        if self.head.blob.hash == r.blob.hash {
            join(&mut self.head.clock, &r.clock);
            self.conflicts
                .retain(|c| !dominates(&self.head.clock, &c.clock));
            if let Some(seen) = &mut self.seen
                && seen.blob.hash == r.blob.hash
            {
                seen.clock = self.head.clock.clone()
            }
            self.head.time = self.head.time.max(r.time);
        } else if dominates(&self.head.clock, &r.clock) && self.head.clock != r.clock {
            // The sender has not seen our latest change yet.
        } else if dominates(&r.clock, &self.head.clock) && self.head.clock != r.clock {
            self.conflicts.retain(|c| !dominates(&r.clock, &c.clock));
            self.replace(r, true);
        } else {
            if let Some(other) = self
                .conflicts
                .iter_mut()
                .find(|c| c.blob.hash == r.blob.hash)
            {
                join(&mut other.clock, &r.clock);
                return;
            }
            if self.conflicts.iter().any(|c| dominates(&c.clock, &r.clock)) {
                return;
            }
            self.conflicts.retain(|c| !dominates(&r.clock, &c.clock));
            r.time = r.time.min(now());
            self.conflicts.push(r)
        }
    }
    pub fn resolve(&mut self, device: &str, choice: &str) -> Result<()> {
        let chosen = match choice {
            "local" => self.head.blob.clone(),
            "remote" => self
                .conflicts
                .first()
                .context("No incoming version")?
                .blob
                .clone(),
            id => self
                .history
                .iter()
                .chain(&self.conflicts)
                .find(|r| r.blob.hash == id)
                .context("Version not found")?
                .blob
                .clone(),
        };
        let mut clock = self.head.clock.clone();
        let other = std::mem::take(&mut self.conflicts);
        for r in other {
            join(&mut clock, &r.clock);
            self.archive(r)
        }
        *clock.entry(device.to_owned()).or_default() += 1;
        let pending = self.missing
            || self
                .seen
                .as_ref()
                .is_none_or(|v| v.blob.hash != chosen.hash);
        self.replace(
            Revision {
                blob: chosen,
                clock,
                time: now(),
            },
            pending,
        );
        if !pending {
            self.seen = Some(self.head.clone())
        }
        self.missing = false;
        Ok(())
    }
    pub fn projected(&mut self) {
        self.seen = Some(self.head.clone());
        self.pending = false;
        self.missing = false;
    }
}

#[derive(Default, Serialize, Deserialize, Clone, Debug)]
pub struct Mapping {
    pub native: String,
    pub path: Option<PathBuf>,
    pub files: bool,
    pub fingerprint: String,
    pub stamp: String,
    #[serde(default)]
    pub summary: Option<Value>,
    #[serde(default)]
    pub rollout: Option<PathBuf>,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Index {
    pub schema: u32,
    pub records: Map<String, Record>,
    pub maps: Map<String, Mapping>,
}
impl Default for Index {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            records: Map::new(),
            maps: Map::new(),
        }
    }
}
impl Index {
    pub fn local(&mut self, key: &str, blob: Blob, device: &str) {
        if let Some(r) = self.records.get_mut(key)
            && r.head.blob.hash == blob.hash
        {
            r.projected();
            return;
        }
        let old = self.records.get(key);
        if old.is_some_and(|r| r.seen.as_ref().is_some_and(|v| v.blob.hash == blob.hash)) {
            return;
        }
        let mut clock = old
            .and_then(|r| r.seen.as_ref())
            .map(|r| r.clock.clone())
            .unwrap_or_default();
        let counter = clock.entry(device.into()).or_default();
        if let Some(r) = old {
            *counter = (*counter).max(*r.head.clock.get(device).unwrap_or(&0))
        }
        *counter += 1;
        let rev = Revision {
            blob,
            clock,
            time: now(),
        };
        if let Some(r) = self.records.get_mut(key) {
            // A local edit of a stale projection is a real fork, never an acknowledgement.
            if !dominates(&rev.clock, &r.head.clock) {
                r.conflicts.push(r.head.clone());
            }
            r.replace(rev, false);
            r.projected();
        } else {
            self.records.insert(
                key.into(),
                Record {
                    head: rev.clone(),
                    seen: Some(rev),
                    history: vec![],
                    conflicts: vec![],
                    pending: false,
                    missing: false,
                },
            );
        }
    }
    pub fn remote(&mut self, key: &str, r: Revision) -> Result<()> {
        r.validate()?;
        if let Some(local) = self.records.get_mut(key) {
            ensure!(
                local.conflicts.len() < 64,
                "Resolve outstanding conflicts first"
            );
            local.receive(r)
        } else {
            self.records.insert(
                key.into(),
                Record {
                    head: r,
                    seen: None,
                    history: vec![],
                    conflicts: vec![],
                    pending: true,
                    missing: false,
                },
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interrupted_and_corrupt() {
        let d = tempfile::tempdir().unwrap();
        let v = Vault(d.path().into());
        let mut i = Index::default();
        v.save(&i).unwrap();
        let b = v.store(&vec![4; BLOCK * 7 + 1]).unwrap();
        i.local("t", b.clone(), &hash("A"));
        atomic(&d.path().join("partial"), b"interrupted").unwrap();
        assert!(v.load().unwrap().records.is_empty());
        v.save(&i).unwrap();
        assert!(v.load().unwrap().records.contains_key("t"));
        assert!(
            decode(&fs::read(d.path().join("index.prev")).unwrap())
                .unwrap()
                .records
                .is_empty()
        );
        fs::write(v.path(&b.blocks[0]).unwrap(), b"damaged").unwrap();
        assert!(v.read(&b).is_err());
        fs::write(d.path().join("index.json"), b"corrupt").unwrap();
        assert!(v.save(&i).is_err());
        assert!(v.load().is_err());
        v.rollback().unwrap();
        assert!(v.load().unwrap().records.is_empty());
    }
    #[test]
    fn simultaneous_edits_converge_and_restore() {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault(dir.path().into());
        let (a, b) = (hash("A"), hash("B"));
        let mut left = Index::default();
        left.local("t", v.store(b"base").unwrap(), &a);
        let mut right = left.clone();
        left.local("t", v.store(b"left").unwrap(), &a);
        right.local("t", v.store(b"right").unwrap(), &b);
        let incoming = right.records["t"].head.clone();
        right.remote("t", left.records["t"].head.clone()).unwrap();
        for _ in 0..3 {
            left.remote("t", incoming.clone()).unwrap()
        }
        let l = left.records.get_mut("t").unwrap();
        assert_eq!(l.conflicts.len(), 1);
        l.resolve(&a, "remote").unwrap();
        right.remote("t", l.head.clone()).unwrap();
        assert!(right.records["t"].conflicts.is_empty());
        assert_eq!(v.read(&right.records["t"].head.blob).unwrap(), b"right");
        l.resolve(&a, &hash("base")).unwrap();
        assert_eq!(v.read(&l.head.blob).unwrap(), b"base");
    }
}
