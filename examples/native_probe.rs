//! Disposable native adapter test driver. Used by scripts/probe.py.
#[path = "../src/native.rs"]
mod native;

use anyhow::{Context, Result, bail};
use serde_json::json;
use std::path::Path;

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 4 {
        bail!("Usage: native_probe HOME export FILE | HOME import FILE ID CWD");
    }
    let home = Path::new(&a[1]);
    let mut server = native::Server::start(home)?;
    match a[2].as_str() {
        "export" => {
            let v = server.call("thread/list", json!({"limit":100,"archived":false}))?;
            let thread = v["data"]
                .as_array()
                .and_then(|a| a.first())
                .context("No test thread")?;
            std::fs::write(
                &a[3],
                serde_json::to_vec(&native::export(home, thread, true)?)?,
            )?;
        }
        "import" if a.len() == 6 => {
            let data = serde_json::from_slice(&std::fs::read(&a[3])?)?;
            println!(
                "{}",
                native::import(&mut server, home, &data, &a[4], Path::new(&a[5]))?
            );
        }
        "recover" if a.len() == 6 => {
            let data = serde_json::from_slice(&std::fs::read(&a[3])?)?;
            let (id, context_only) =
                native::recover(&mut server, home, &data, &a[4], Path::new(&a[5]))?;
            println!("{id} {context_only}");
        }
        _ => bail!("Unknown operation"),
    }
    Ok(())
}
