use crate::{config::Settings, files, store::*, transport::SecureChannel};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::{BTreeMap as Map, BTreeSet as Set};
use uuid::Uuid;

const PROTOCOL: u32 = 2;
const MAX_MANIFEST: usize = 32 * 1024 * 1024;
type Manifest = Map<String, Revision>;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    version: u32,
    conversations: bool,
    projects: bool,
    attachments: bool,
    files: Set<String>,
}
impl Policy {
    fn new(index: &Index, s: &Settings) -> Self {
        let mut files = Set::new();
        if s.files {
            for (k, m) in &index.maps {
                if let Some(id) = k.strip_prefix("p:")
                    && m.files
                    && m.path.as_ref().is_some_and(|p| p.is_dir())
                {
                    files.insert(id.to_owned());
                }
            }
        }
        Self {
            version: PROTOCOL,
            conversations: s.conversations,
            projects: s.projects,
            attachments: s.conversations && s.attachments,
            files,
        }
    }
    fn allows(&self, k: &str) -> bool {
        let Some((kind, id)) = k.split_once(':') else {
            return false;
        };
        match kind {
            "t" | "a" => {
                (if kind == "t" {
                    self.conversations
                } else {
                    self.attachments
                }) && Uuid::parse_str(id).is_ok_and(|u| u.to_string() == id)
            }
            "s" | "p" => self.projects && digest(id),
            "o" => self.projects && (id == "projects" || self.conversations && digest(id)),
            "f" => id
                .split_once(':')
                .is_some_and(|(p, path)| self.files.contains(p) && digest(p) && files::safe(path)),
            _ => false,
        }
    }
}

fn send<T: Serialize>(ch: &mut SecureChannel, x: &T) -> Result<()> {
    let b = serde_json::to_vec(x)?;
    ensure!(b.len() <= MAX_MANIFEST, "Manifest size exceeded");
    ch.send(&(b.len() as u32).to_be_bytes())?;
    for c in b.chunks(BLOCK) {
        ch.send(c)?
    }
    Ok(())
}
fn recv<T: DeserializeOwned>(ch: &mut SecureChannel) -> Result<T> {
    let n = u32::from_be_bytes(ch.recv()?.try_into().ok().context("Expected length")?) as usize;
    ensure!(n <= MAX_MANIFEST, "Oversized manifest");
    let mut b = Vec::with_capacity(n);
    while b.len() < n {
        let c = ch.recv()?;
        ensure!(!c.is_empty() && c.len() <= n - b.len(), "Invalid segment");
        b.extend(c)
    }
    Ok(serde_json::from_slice(&b)?)
}

fn send_delta(v: &Vault, ch: &mut SecureChannel, ours: &Manifest) -> Result<()> {
    send(ch, ours)?;
    let wanted: Set<String> = recv(ch)?;
    let available: Set<&String> = ours.values().flat_map(|r| &r.blob.blocks).collect();
    ensure!(
        wanted.iter().all(|id| available.contains(id)),
        "Unadvertised content requested"
    );
    for id in wanted {
        ch.send(&v.block(&id)?)?
    }
    Ok(())
}
fn receive_delta(
    v: &Vault,
    ch: &mut SecureChannel,
    index: &Index,
    allowed: &impl Fn(&str) -> bool,
) -> Result<Manifest> {
    let mut offered: Manifest = recv(ch)?;
    // Exclusions can differ between paired computers. Decline those items without
    // stopping unrelated conversation transfers or requesting their data blocks.
    offered.retain(|k, _| allowed(k));
    for r in offered.values() {
        r.validate()?
    }
    offered.retain(|k, r| {
        index.records.get(k).is_none_or(|l| {
            !(l.head.clock == r.clock && l.head.blob.hash == r.blob.hash
                || l.head.clock != r.clock && dominates(&l.head.clock, &r.clock)
                || l.conflicts
                    .iter()
                    .any(|c| c.clock == r.clock && c.blob.hash == r.blob.hash))
        })
    });
    let mut need = Set::new();
    for r in offered.values() {
        for id in &r.blob.blocks {
            if v.block(id).is_err() {
                need.insert(id);
            }
        }
    }
    ensure!(need.len() <= 131072, "Too many new blocks in one batch");
    send(ch, &need)?;
    for id in need {
        v.put(id, &ch.recv()?)?
    }
    for (key, r) in &offered {
        let data = v.read(&r.blob)?;
        if key.starts_with("f:") {
            ensure!(files::inspect(&data), "Blocked private or binary content");
        } else {
            let value: serde_json::Value = serde_json::from_slice(&data)?;
            ensure!(value.is_object() || value.is_array(), "Invalid item");
            if key.starts_with("t:") {
                ensure!(
                    value["data"]["messages"].is_array() && value["data"].get("images").is_none(),
                    "Invalid conversation"
                )
            }
        }
    }
    Ok(offered)
}

pub fn exchange(
    v: &Vault,
    ch: &mut SecureChannel,
    initiator: bool,
    index: &Index,
    s: &Settings,
) -> Result<Map<String, Revision>> {
    let policy = Policy::new(index, s);
    send(ch, &policy)?;
    let peer: Policy = recv(ch)?;
    ensure!(peer.version == PROTOCOL, "Incompatible ChatSeam versions");
    let allowed = |k: &str| {
        if !policy.allows(k) || !peer.allows(k) {
            return false;
        }
        if let Some((id, rel)) = k.strip_prefix("f:").and_then(|s| s.split_once(':')) {
            return index
                .maps
                .get(&format!("p:{id}"))
                .and_then(|m| m.path.as_deref())
                .is_some_and(|root| files::destination(root, rel, &s.excludes).is_ok());
        }
        true
    };
    let mut ours = Manifest::new();
    for (k, r) in &index.records {
        if !r.missing && allowed(k) {
            ours.insert(k.clone(), r.head.clone());
        }
    }
    let summary = hash(serde_json::to_vec(&ours)?);
    send(ch, &summary)?;
    if recv::<String>(ch)? == summary {
        return Ok(Map::new());
    }
    let received = if initiator {
        send_delta(v, ch, &ours)?;
        receive_delta(v, ch, index, &allowed)?
    } else {
        let d = receive_delta(v, ch, index, &allowed)?;
        send_delta(v, ch, &ours)?;
        d
    };
    Ok(received)
}

pub fn commit_ack(ch: &mut SecureChannel) -> Result<()> {
    ch.send(b"saved")?;
    ensure!(ch.recv()? == b"saved", "Peer did not confirm storage");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_policy_never_grants_files() {
        let mut i = Index::default();
        let k = hash("shared");
        i.maps.insert(
            format!("p:{k}"),
            Mapping {
                files: true,
                path: Some(std::env::temp_dir()),
                ..Default::default()
            },
        );
        let mut s = Settings::default();
        let f = format!("f:{k}:src/lib.rs");
        assert!(!Policy::new(&i, &s).allows(&f));
        s.files = true;
        assert!(Policy::new(&i, &s).allows(&f));
        assert!(!Policy::new(&i, &s).allows(&format!("f:{k}:../auth.json")));
        assert!(!Policy::new(&i, &s).allows("t:../../path"));
    }
}
