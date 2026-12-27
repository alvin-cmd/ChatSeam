use crate::store::*;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    net::SocketAddr,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub conversations: bool,
    pub projects: bool,
    pub attachments: bool,
    pub files: bool,
    pub excludes: Vec<String>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            conversations: true,
            projects: true,
            attachments: true,
            files: false,
            excludes: vec![],
        }
    }
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Device {
    pub name: String,
    pub address: SocketAddr,
    pub last: u64,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Config {
    pub schema: u32,
    pub enabled: bool,
    pub paused: bool,
    pub name: String,
    pub settings: Settings,
    pub peers: BTreeMap<String, Device>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            enabled: false,
            paused: false,
            name: "This computer".into(),
            settings: Settings::default(),
            peers: BTreeMap::new(),
        }
    }
}
impl Config {
    pub fn load(v: &Vault) -> Result<Self> {
        let p = v.0.join("settings.json");
        if !p.try_exists()? {
            return Ok(Self::default());
        }
        let s: Self = serde_json::from_slice(&fs::read(p)?)?;
        ensure!(
            s.schema == SCHEMA,
            "This version cannot open the settings file"
        );
        Ok(s)
    }
    pub fn save(&self, v: &Vault) -> Result<()> {
        atomic(
            &v.0.join("settings.json"),
            &serde_json::to_vec_pretty(self)?,
        )
    }
}
pub fn paths() -> Result<(Vault, PathBuf)> {
    let base = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .context("No user home")?;
    // Some hosts give stdio plugins a minimal environment. A private profile must
    // never fall back to a different home merely because CODEX_HOME was filtered.
    let cache_home = std::env::current_exe().ok().and_then(|path| {
        let root = path.ancestors().nth(2)?;
        let cache = root.ancestors().nth(3)?;
        if cache.ends_with("plugins/cache") && root.parent()?.ends_with("chatseam/chatseam") {
            return Some(cache.parent()?.parent()?.to_path_buf());
        }
        None
    });
    let home = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or(cache_home)
        .unwrap_or_else(|| base.join(".codex"));
    let root = std::env::var_os("CHATSEAM_DATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let user = std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    base.join(if cfg!(windows) {
                        "AppData/Local"
                    } else {
                        ".local/share"
                    })
                });
            user.join("ChatSeam")
                .join(&hash(home.to_string_lossy().to_lowercase())[..16])
        });
    ensure!(
        home.is_absolute()
            && root.is_absolute()
            && !root.starts_with(&home)
            && !home.starts_with(&root),
        "Select separate absolute data and Codex directories"
    );
    Ok((Vault(root), home))
}

pub fn private_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[cfg(windows)]
fn os_protect(data: &[u8], seal: bool) -> Result<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len().try_into()?,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: DPAPI borrows the input only during the call. Its output is a LocalAlloc copy.
    unsafe {
        let ok = if seal {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        ensure!(
            ok != 0 && !output.pbData.is_null(),
            "Cannot access device identity for this Windows account"
        );
        let raw = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let b = raw.to_vec();
        zeroize::Zeroize::zeroize(raw);
        LocalFree(output.pbData.cast());
        Ok(b)
    }
}
#[cfg(not(windows))]
fn os_protect(data: &[u8], _seal: bool) -> Result<Vec<u8>> {
    Ok(data.to_vec())
}
pub fn secret(v: &Vault, name: &str, bytes: Option<&[u8]>) -> Result<zeroize::Zeroizing<Vec<u8>>> {
    let path = v.0.join(name);
    if let Some(b) = bytes {
        atomic(&path, &os_protect(b, true)?)?
    }
    Ok(zeroize::Zeroizing::new(os_protect(
        &fs::read(path)?,
        false,
    )?))
}
