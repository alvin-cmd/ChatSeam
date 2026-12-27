use crate::{native::redact, store::*};
use anyhow::{Context, Result, bail, ensure};
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Reparse points include junctions and cloud placeholders.
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        meta.is_symlink() || meta.is_file() && meta.nlink() != 1
    }
}

#[cfg(windows)]
fn unique_file(path: &Path) -> Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let f = fs::File::open(path)?;
    let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    // SAFETY: the File owns the open handle. The structure is read only after a successful call.
    unsafe {
        ensure!(
            GetFileInformationByHandle(f.as_raw_handle(), info.as_mut_ptr()) != 0,
            "File information unavailable"
        );
        ensure!(
            info.assume_init().nNumberOfLinks == 1,
            "Hard-linked files are excluded"
        );
    }
    Ok(())
}
pub fn safe(rel: &str) -> bool {
    !rel.is_empty()
        && rel.len() <= 1024
        && rel.split('/').all(|name| {
            let n = name.to_lowercase();
            let base = n.split('.').next().unwrap_or("").trim_end();
            let ext = n.rsplit('.').next().unwrap_or("");
            !name.is_empty()
                && !name.ends_with([' ', '.'])
                && !name.contains(['\\', ':', '*', '?', '<', '>', '|', '"'])
                && !name.chars().any(|c| c.is_control())
                && !matches!(base, "con" | "prn" | "aux" | "nul" | "conin$" | "conout$")
                && !((base.starts_with("lpt") || base.starts_with("com"))
                    && base.chars().count() == 4)
                && !n.starts_with(".env")
                && !n.starts_with(".git")
                && !n.starts_with(".chatseam")
                && !n.contains("secret")
                && !n.contains("credential")
                && !n.contains("password")
                && !n.starts_with("id_")
                && !n.starts_with("auth.")
                && !n.contains("token")
                && !matches!(
                    n.as_str(),
                    "target"
                        | "node_modules"
                        | "build"
                        | "dist"
                        | "out"
                        | ".ssh"
                        | ".aws"
                        | ".gnupg"
                        | ".kube"
                        | ".npmrc"
                        | ".netrc"
                        | ".pypirc"
                        | ".docker"
                        | ".config"
                        | ".codex"
                        | ".agents"
                        | ".vscode"
                        | ".idea"
                        | ".next"
                        | ".nuxt"
                        | ".cache"
                        | "vendor"
                        | ".venv"
                        | "venv"
                        | "__pycache__"
                        | "coverage"
                        | "bin"
                        | "obj"
                        | ".terraform"
                        | ".gradle"
                        | "desktop.ini"
                        | "autorun.inf"
                        | "agents.md"
                        | "config.toml"
                        | "local.settings.json"
                        | "appsettings.json"
                )
                && !matches!(
                    ext,
                    "env"
                        | "pem"
                        | "key"
                        | "der"
                        | "pfx"
                        | "p12"
                        | "p8"
                        | "ppk"
                        | "jks"
                        | "gpg"
                        | "kdbx"
                        | "keystore"
                        | "tfstate"
                        | "sqlite"
                        | "sqlite3"
                        | "db"
                        | "log"
                        | "lnk"
                        | "url"
                        | "exe"
                        | "dll"
                        | "scr"
                        | "msi"
                        | "zip"
                        | "tar"
                        | "gz"
                        | "7z"
                        | "rar"
                        | "iso"
                        | "cmd"
                        | "bat"
                        | "ps1"
                )
        })
}

pub fn validate_root(root: &Path, home: &Path, data: &Path) -> Result<PathBuf> {
    ensure!(
        root.is_absolute() && root.is_dir() && !linked(&fs::symlink_metadata(root)?),
        "Choose an existing, local project directory"
    );
    let path = root.canonicalize()?;
    ensure!(
        path.parent().is_some(),
        "Drive roots cannot be synchronized"
    );
    #[cfg(windows)]
    ensure!(
        matches!(path.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::VerbatimDisk(_)|std::path::Prefix::Disk(_))),
        "Choose a local disk"
    );
    for protected in [home, data] {
        let p = protected.canonicalize()?;
        ensure!(
            !path.starts_with(&p) && !p.starts_with(&path),
            "Choose a directory outside Codex and ChatSeam"
        );
    }
    for key in [
        "USERPROFILE",
        "HOME",
        "APPDATA",
        "LOCALAPPDATA",
        "SystemRoot",
        "ProgramFiles",
    ] {
        if let Some(s) = std::env::var_os(key)
            && let Ok(p) = PathBuf::from(s).canonicalize()
        {
            ensure!(
                !p.starts_with(&path)
                    && (matches!(key, "USERPROFILE" | "HOME") || !path.starts_with(p)),
                "System folders and home directories cannot be shared"
            );
        }
    }
    Ok(path)
}

fn exclusions(root: &Path, rules: &[String]) -> Result<Gitignore> {
    let mut b = GitignoreBuilder::new(root);
    for rule in rules {
        ensure!(
            rule.len() <= 256 && !rule.trim_start().starts_with('!'),
            "Use exclusion patterns only"
        );
        b.add_line(None, rule)?;
    }
    Ok(b.build()?)
}
pub fn validate_rules(rules: &[String]) -> Result<()> {
    ensure!(rules.len() <= 100, "Use up to 100 exclusions");
    exclusions(Path::new("."), rules)?;
    Ok(())
}

pub fn destination(root: &Path, rel: &str, rules: &[String]) -> Result<PathBuf> {
    ensure!(
        safe(rel) && root.is_dir() && !linked(&fs::symlink_metadata(root)?),
        "This path is protected"
    );
    let path = root.join(rel);
    ensure!(
        !exclusions(root, rules)?
            .matched_path_or_any_parents(&path, false)
            .is_ignore(),
        "Excluded file"
    );
    let mut dir = root.to_owned();
    for item in rel.split('/') {
        let config = dir.join(".gitignore");
        if config.try_exists()? {
            let m = fs::symlink_metadata(&config)?;
            ensure!(
                m.is_file() && !linked(&m) && m.len() <= 1_048_576,
                "Unsafe .gitignore"
            );
            let mut b = GitignoreBuilder::new(&dir);
            if let Some(e) = b.add(&config) {
                bail!(e)
            }
            ensure!(
                !b.build()?
                    .matched_path_or_any_parents(&path, false)
                    .is_ignore(),
                "Ignored file"
            );
        }
        dir.push(item);
        match fs::symlink_metadata(&dir) {
            Ok(m) => ensure!(
                !linked(&m)
                    && (if dir == path { m.is_file() } else { m.is_dir() })
                    && dir.canonicalize()?.starts_with(root.canonicalize()?),
                "Linked paths are excluded"
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    #[cfg(windows)]
    if path.is_file() {
        unique_file(&path)?
    }
    Ok(path)
}

pub fn inspect(b: &[u8]) -> bool {
    // By default send only UTF-8 source and text. Media travels by the narrower attachment path.
    std::str::from_utf8(b).is_ok_and(|text| !text.contains('\0') && redact(text) == text)
}

pub fn scan(
    v: &Vault,
    index: &mut Index,
    device: &str,
    id: &str,
    root: &Path,
    rules: &[String],
) -> Result<()> {
    let prefix = format!("f:{id}:");
    let mut found = std::collections::BTreeSet::new();
    let mut walker = ignore::WalkBuilder::new(root);
    walker
        .hidden(false)
        .parents(false)
        .git_global(false)
        .git_exclude(false)
        .require_git(false)
        .follow_links(false)
        .max_filesize(Some(LIMIT as u64))
        .filter_entry(|e| {
            e.depth() == 0
                || e.file_name().to_str().is_some_and(safe)
                    && e.path().symlink_metadata().is_ok_and(|m| !linked(&m))
        });
    for entry in walker.build() {
        let entry = entry?;
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let Some(rel) = entry
            .path()
            .strip_prefix(root)?
            .to_str()
            .map(|s| s.replace('\\', "/"))
        else {
            continue;
        };
        let Ok(path) = destination(root, &rel, rules) else {
            continue;
        };
        let key = format!("{prefix}{rel}");
        let m = path.metadata()?;
        let stamp = format!("{}:{:?}", m.len(), m.modified()?);
        if index.maps.get(&key).is_some_and(|f| f.stamp == stamp)
            && index.records.get(&key).is_some_and(|r| !r.missing)
        {
            found.insert(key);
            continue;
        }
        let bytes = fs::read(&path)?;
        if !inspect(&bytes) {
            continue;
        }
        index.local(&key, v.store(&bytes)?, device);
        index.maps.entry(key.clone()).or_default().stamp = stamp;
        found.insert(key);
    }
    for (k, r) in &mut index.records {
        if k.starts_with(&prefix) && r.seen.is_some() && !found.contains(k) {
            r.missing = true
        }
    }
    Ok(())
}

pub fn apply(v: &Vault, rec: &mut Record, root: &Path, rel: &str, rules: &[String]) -> Result<()> {
    ensure!(
        !rec.missing && rec.conflicts.is_empty(),
        "Resolve local changes first"
    );
    let path = destination(root, rel, rules)?;
    let dir = path.parent().context("Missing parent")?;
    fs::create_dir_all(dir)?;
    let data = v.read(&rec.head.blob)?;
    ensure!(inspect(&data), "Blocked private or binary content");
    let mut new = tempfile::Builder::new()
        .prefix(".chatseam-")
        .tempfile_in(dir)?;
    new.write_all(&data)?;
    new.as_file().sync_all()?;
    destination(root, rel, rules)?;
    if path.try_exists()? {
        let local = hash(fs::read(&path)?);
        if local == rec.head.blob.hash {
            rec.projected();
            return Ok(());
        }
        ensure!(
            rec.seen.as_ref().is_some_and(|r| r.blob.hash == local),
            "Local file has changed"
        );
        // Claim the old name before replacement so even a last-millisecond edit is recoverable.
        let saved = dir.join(format!(".chatseam-{}.bak", uuid::Uuid::now_v7()));
        fs::rename(&path, &saved)?;
        if fs::read(&saved).map(hash).ok() != Some(local) || new.persist_noclobber(&path).is_err() {
            if !path.try_exists()? {
                fs::rename(&saved, &path)?
            }
            bail!("A local edit interrupted file replacement")
        }
        fs::remove_file(saved)?;
    } else {
        ensure!(rec.seen.is_none(), "Local file was removed");
        new.persist_noclobber(&path)?;
    }
    rec.projected();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_escapes_and_sensitive_paths() {
        for n in [
            "../x",
            "a/../x",
            "/x",
            "x\\y",
            "D:/tmp",
            "a//b",
            "a:b",
            "CON.txt",
            "nul",
            "aux. ",
            ".git/HEAD",
            "a/.Env.local",
            "id_ed25519",
            "target/debug/app",
            "src/.ssh/k",
            "foo/secret.yml",
            "a/key.pem",
            ".codex/notes",
        ] {
            assert!(!safe(n), "{n}")
        }
        assert!(safe("src/main.rs"));
    }
    #[test]
    fn two_sided_ignore_and_compare_before_write() {
        let d = tempfile::tempdir().unwrap();
        let v = Vault(d.path().join("vault"));
        let root = d.path().join("src");
        fs::create_dir(&root).unwrap();
        fs::write(root.join(".gitignore"), "*.skip\n").unwrap();
        assert!(destination(&root, "test.skip", &[]).is_err());
        assert!(destination(&root, "test.txt", &["*.txt".into()]).is_err());
        let mut i = Index::default();
        i.local("f", v.store(b"base").unwrap(), &hash("A"));
        let mut rec = i.records.remove("f").unwrap();
        rec.head.blob = v.store(b"remote").unwrap();
        fs::write(root.join("x"), b"edited").unwrap();
        assert!(apply(&v, &mut rec, &root, "x", &[]).is_err());
        assert_eq!(fs::read(root.join("x")).unwrap(), b"edited");
        fs::write(root.join("x"), b"base").unwrap();
        apply(&v, &mut rec, &root, "x", &[]).unwrap();
        assert_eq!(fs::read(root.join("x")).unwrap(), b"remote");
    }
}
