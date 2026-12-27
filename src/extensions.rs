//! Native plugin details and composer mentions for hosts implementing
//! https://github.com/openai/mcp-extensions/blob/main/docs/spec.md
//! Discovery and settings reads never open a session or start a helper.
use crate::{
    config::{self, Config},
    native::redact,
    service,
    store::{hash, now},
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

const READ: &str = "chatseam_settings_read";
const UPDATE: &str = "chatseam_settings_update";
const MENTIONS: &str = "chatseam_mentions";
const HOME: &str = "chatseam://help/devices";
const PREFIX: &str = "chatseam://devices/";

pub fn capabilities() -> Value {
    json!({
        "openai/settings":{"readTool":READ,"updateTool":UPDATE},
        "openai/mentions":{"searchTool":MENTIONS,"searchHint":"computers"}
    })
}

pub fn tools() -> [Value; 3] {
    let private = json!({"ui":{"visibility":["app"]}});
    let read = json!({"readOnlyHint":true,"openWorldHint":false});
    [
        json!({"name":READ, "title":"ChatSeam preferences",
            "description":"Read synchronization choices for the native plugin settings page.",
            "inputSchema":{"type":"object","properties":{},"additionalProperties":false},
            "outputSchema":{"type":"object","required":["schema","values"],"properties":{
                "schema":{"type":"object"},"values":{"type":"object"},"layout":{"type":"array","items":{"type":"object"}}}},
            "annotations":read,"_meta":private}),
        json!({"name":UPDATE,"title":"Change synchronization preferences",
            "description":"Change selected options after setup. Per-project file permission remains separate.",
            "inputSchema":{"type":"object","required":["set"],"additionalProperties":false,"properties":{"set":{
                "type":"object","properties":properties(),"minProperties":1,"additionalProperties":false}}},
            "outputSchema":{"type":"object","required":["values"],"properties":{"values":{"type":"object"}}},
            "annotations":{"readOnlyHint":false,"idempotentHint":true,"destructiveHint":false,"openWorldHint":true},"_meta":private}),
        json!({"name":MENTIONS,"title":"Find a ChatSeam computer",
            "description":"Search paired computer names. Selecting a result never runs or transfers a task.",
            "inputSchema":{"type":"object","required":["query"],"properties":{"query":{"type":"string"}},"additionalProperties":false},
            "outputSchema":{"type":"object","required":["items"],"properties":{"items":{"type":"array","items":{"type":"object"}}}},
            "annotations":read,"_meta":private}),
    ]
}

fn properties() -> Value {
    json!({
        "conversations":{"type":"boolean","title":"Conversations","description":"Saved user and assistant messages and titles"},
        "projects":{"type":"boolean","title":"Projects","description":"Project organization, sections and pins"},
        "attachments":{"type":"boolean","title":"Attachments","description":"Supported inline images in synchronized conversations"},
        "files":{"type":"boolean","title":"Project files","description":"Only for projects enabled separately on both computers"}
    })
}

fn values(settings: &Value) -> Value {
    json!({"conversations":settings["conversations"],"projects":settings["projects"],
           "attachments":settings["attachments"],"files":settings["files"]})
}

fn settings(c: &Config) -> Value {
    let mut groups = vec![];
    let mut fields = json!({});
    let mut current = json!({});
    if c.enabled {
        fields = properties();
        current = values(&json!(c.settings));
        let items = ["conversations", "projects", "attachments", "files"]
            .map(|property| json!({"kind":"property","property":property}));
        groups.push(json!({"kind":"group","title":"Synchronization","items":items}));
    }
    groups.push(json!({"kind":"group","title":if c.enabled{"Devices and projects"}else{"Get started"},
        "items":[{"kind":"tool","tool":"chatseam_dashboard",
            "description":if c.enabled{"Manage paired computers, folders and recovery."}else{"Review permissions and set up this computer."}}]}));
    json!({"schema":{"type":"object","properties":fields},"values":current,"layout":groups})
}

fn load() -> Result<Config> {
    let (vault, _) = config::paths()?;
    Config::load(&vault)
}

fn uri(key: &str) -> String {
    format!("{PREFIX}{}", &hash(key)[..24])
}

fn links(c: &Config) -> Vec<Value> {
    let mut items = vec![
        json!({"type":"resource_link","name":"ChatSeam","uri":HOME,"mimeType":"text/plain","description":"Devices and synchronization"}),
    ];
    if c.enabled {
        items.push(json!({"type":"resource_link","name":format!("{} · This PC",redact(&c.name)),"uri":format!("{PREFIX}local"),"mimeType":"text/plain"}));
        for (key, peer) in &c.peers {
            let state = if c.paused {
                "Paused"
            } else if peer.last.saturating_add(75) > now() {
                "Recently connected"
            } else {
                "Offline"
            };
            items.push(json!({"type":"resource_link","name":redact(&peer.name),"description":state,"uri":uri(key),"mimeType":"text/plain"}));
        }
    }
    items
}

pub fn target(value: &str) -> Result<String> {
    if !value.starts_with(PREFIX) {
        return Ok(value.to_string());
    }
    if value == format!("{PREFIX}local") {
        return Ok("local".into());
    }
    load()?
        .peers
        .into_keys()
        .find(|k| uri(k) == value)
        .context("This computer is no longer paired")
}

pub fn resource(value: &str) -> Result<Value> {
    let text = if value == HOME {
        "Open the ChatSeam dashboard to review devices, saved conversations and synchronization settings."
    } else {
        target(value)?;
        ensure!(value.starts_with(PREFIX), "Unknown computer");
        "A ChatSeam device reference. It can identify a target for a workspace check. Mentioning it does not switch the execution host, authorize a transfer or run a command."
    };
    Ok(json!({"contents":[{"uri":value,"mimeType":"text/plain","text":text}]}))
}

pub fn handles(name: &str) -> bool {
    matches!(name, READ | UPDATE | MENTIONS)
}

pub fn needs_consent(p: &Value) -> bool {
    p["name"] == UPDATE && p["arguments"]["set"]["files"] == true
}

pub fn call(p: &Value) -> Result<Value> {
    let args = &p["arguments"];
    let result = match p["name"].as_str().unwrap_or("") {
        READ => settings(&load()?),
        UPDATE => {
            let patch = args["set"]
                .as_object()
                .context("Specify which settings to change")?;
            let schema = properties();
            ensure!(
                !patch.is_empty()
                    && patch
                        .iter()
                        .all(|(k, v)| schema.get(k).is_some() && v.is_boolean()),
                "Choose valid synchronization options"
            );
            let data = service::request(&json!({"action":"settings","settings":patch}))?;
            json!({"values":values(&data["settings"])})
        }
        MENTIONS => {
            let q = args["query"]
                .as_str()
                .context("Specify search text")?
                .trim()
                .trim_start_matches('@')
                .to_lowercase();
            let items = links(&load()?)
                .into_iter()
                .filter(|x| x["name"].as_str().unwrap_or("").to_lowercase().contains(&q))
                .take(40)
                .collect::<Vec<_>>();
            json!({"items":items})
        }
        _ => bail!("Unknown extension tool"),
    };
    Ok(json!({"content":[],"structuredContent":result}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_settings_and_mentions_expose_only_public_choices() {
        let mut c = Config::default();
        assert_eq!(settings(&c)["values"], json!({}));
        c.enabled = true;
        c.settings.excludes = vec!["private-rule".into()];
        c.peers.insert(
            "private-id".into(),
            config::Device {
                name: "Laptop".into(),
                address: "192.168.1.5:48329".parse().unwrap(),
                last: now(),
            },
        );
        let s = settings(&c);
        assert_eq!(s["values"]["files"], false);
        assert_eq!(s["values"]["conversations"], true);
        assert!(!s.to_string().contains("private-rule"));
        let results = links(&c);
        assert_eq!(results.len(), 3);
        assert_eq!(results[2]["name"], "Laptop");
        let text = json!(results).to_string();
        assert!(!text.contains("private-id") && !text.contains("192.168.1.5"));
    }
}
