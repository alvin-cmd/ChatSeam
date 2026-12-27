use crate::{actions, config::*, engine::Core, store::*, transport::Identity};
use anyhow::{Context, Result, bail, ensure};
use rand::{RngCore, rngs::OsRng};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    thread,
    time::Duration,
};
use zeroize::Zeroizing;

const MAX_REQUEST: usize = 64 * 1024;
const MAX_RESPONSE: usize = 192 * 1024 * 1024;

fn frame(stream: &mut TcpStream, b: &[u8]) -> Result<()> {
    stream.write_all(&(b.len() as u32).to_be_bytes())?;
    stream.write_all(b)?;
    Ok(())
}
fn read(stream: &mut TcpStream, max: usize) -> Result<Vec<u8>> {
    let mut size = [0; 4];
    stream.read_exact(&mut size)?;
    let len = u32::from_be_bytes(size) as usize;
    ensure!(len <= max, "Local request too large");
    let mut b = vec![0; len];
    stream.read_exact(&mut b)?;
    Ok(b)
}
fn handle(mut stream: TcpStream, core: &Core, key: &[u8]) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.set_write_timeout(Some(Duration::from_secs(20)))?;
    let mut token = [0; 32];
    stream.read_exact(&mut token)?;
    ensure!(token == key, "Local authorization failed");
    let v: Value = serde_json::from_slice(&read(&mut stream, MAX_REQUEST)?)?;
    let response = match core.action(&v) {
        Ok(x) => json!({"ok":x}),
        Err(e) => json!({"error":e.to_string()}),
    };
    frame(&mut stream, &serde_json::to_vec(&response)?)?;
    Ok(())
}
fn connect(v: &Vault) -> Result<TcpStream> {
    let auth = secret(v, "control", None)?;
    ensure!(auth.len() == 34, "Invalid local control state");
    let port = u16::from_be_bytes([auth[0], auth[1]]);
    let mut s =
        TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(150))?;
    s.set_read_timeout(Some(Duration::from_secs(60)))?;
    s.set_write_timeout(Some(Duration::from_secs(5)))?;
    s.write_all(&auth[2..])?;
    Ok(s)
}
fn launch(v: &Vault, home: &Path) -> Result<TcpStream> {
    if let Ok(s) = connect(v) {
        return Ok(s);
    }
    private_dir(&v.0)?;
    let source = std::env::current_exe()?;
    let bytes = fs::read(&source)?;
    let name = format!("helper-{}.exe", &hash(&bytes)[..16]);
    let helper = v.0.join(name);
    if !helper.try_exists()? || hash(fs::read(&helper)?) != hash(&bytes) {
        atomic(&helper, &bytes)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&helper, fs::Permissions::from_mode(0o700))?;
        }
    }
    let mut cmd = Command::new(helper);
    cmd.arg("serve")
        .arg(source)
        .env("CODEX_HOME", home)
        .env("CHATSEAM_DATA", &v.0)
        .current_dir(&v.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
        // The helper outlives the stdio server. Do not retain the caller's MCP
        // pipe handles when creating it, even if its parent marked them inheritable.
        for handle in [
            std::io::stdin().as_raw_handle(),
            std::io::stdout().as_raw_handle(),
            std::io::stderr().as_raw_handle(),
        ] {
            // SAFETY: handles are borrowed from the current process and never closed here.
            unsafe {
                SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0);
            }
        }
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn()?;
    for _ in 0..100 {
        thread::sleep(Duration::from_millis(50));
        if let Ok(s) = connect(v) {
            return Ok(s);
        }
        if child.try_wait()?.is_some() && v.0.join("startup-error.txt").is_file() {
            break;
        }
    }
    if let Ok(msg) = fs::read_to_string(v.0.join("startup-error.txt")) {
        bail!("{msg}")
    }
    bail!("ChatSeam could not start. Check the local port and storage permissions.")
}

pub fn request(x: &Value) -> Result<Value> {
    let (v, home) = paths()?;
    let a = x["action"].as_str().context("Specify an action")?;
    let c = Config::load(&v)?;
    if !c.enabled && a != "enable" {
        if matches!(a, "status" | "disable" | "browse") {
            return Ok(actions::disabled());
        }
        bail!("Enable ChatSeam on this computer first")
    }
    if a == "enable" && !c.enabled {
        ensure!(home.is_dir(), "Open Codex at least once on this computer");
        private_dir(&v.0)?;
        let mut c = c;
        c.enabled = true;
        c.save(&v)?;
    }
    let mut client = launch(&v, &home)?;
    frame(&mut client, &serde_json::to_vec(x)?)?;
    let result: Value = serde_json::from_slice(&read(&mut client, MAX_RESPONSE)?)?;
    if let Some(msg) = result["error"].as_str() {
        bail!("{msg}")
    }
    Ok(result["ok"].clone())
}

fn serve(v: &Vault, home: PathBuf, source: PathBuf) -> Result<()> {
    let config = Config::load(v)?;
    ensure!(config.enabled, "ChatSeam is disabled");
    let _lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(v.0.join("active.lock"))?;
    if _lock.try_lock().is_err() {
        return Ok(());
    }
    let id = if v.0.join("identity").try_exists()? {
        let raw = secret(v, "identity", None)?;
        Identity::from_secret(raw.as_slice().try_into().context("Invalid identity")?)
    } else {
        ensure!(
            config.peers.is_empty(),
            "Device identity missing. Reset trust before continuing."
        );
        let id = Identity::generate();
        secret(v, "identity", Some(id.secret_key()))?;
        id
    };
    let (core, rx) = Core::new(v.clone(), home, config, &id)?;
    let socket = TcpListener::bind(("127.0.0.1", 0))?;
    let mut auth = Zeroizing::new([0u8; 34]);
    auth[..2].copy_from_slice(&socket.local_addr()?.port().to_be_bytes());
    OsRng.fill_bytes(&mut auth[2..]);
    secret(v, "control", Some(auth.as_slice()))?;
    let _ = fs::remove_file(v.0.join("startup-error.txt"));
    let controller = Arc::clone(&core);
    let auth = Arc::new(auth);
    thread::spawn(move || {
        for conn in socket.incoming().flatten() {
            if Arc::strong_count(&auth) > 8 {
                continue;
            }
            let controller = controller.clone();
            let auth = auth.clone();
            thread::spawn(move || {
                let _ = handle(conn, &controller, &auth[2..]);
            });
        }
    });
    let outcome = core.run(id, rx, source);
    let _ = fs::remove_file(v.0.join("control"));
    outcome
}
pub fn daemon(source: PathBuf) -> Result<()> {
    let (v, home) = paths()?;
    if let Err(e) = serve(&v, home, source) {
        let _ = atomic(&v.0.join("startup-error.txt"), e.to_string().as_bytes());
        return Err(e);
    }
    Ok(())
}
/// CLI uninstallation must let an in-flight app-server scan release the
/// plugin cache before Codex can detach it on Windows.
pub fn disable_and_wait() -> Result<()> {
    request(&json!({"action":"disable"}))?;
    let (v, _) = paths()?;
    let path = v.0.join("active.lock");
    if !path.try_exists()? {
        return Ok(());
    }
    let file = fs::OpenOptions::new().write(true).open(path)?;
    for _ in 0..300 {
        match file.try_lock() {
            Ok(()) => return Ok(()),
            Err(fs::TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(100)),
            Err(fs::TryLockError::Error(e)) => return Err(e.into()),
        }
    }
    bail!("Shutdown is still in progress. Try removal again once the current scan ends.")
}
pub fn wake() -> Result<()> {
    if std::env::var_os("CHATSEAM_CHILD").is_none() {
        let (v, home) = paths()?;
        if Config::load(&v)?.enabled {
            // A status request closes the control stream after authentication.
            if let Ok(mut s) = launch(&v, &home) {
                let _ = frame(&mut s, br#"{"action":"status"}"#);
                let _ = read(&mut s, MAX_RESPONSE);
            }
        }
    }
    Ok(())
}
