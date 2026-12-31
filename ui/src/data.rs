//! Offline, single-user data handoff. No block-device or boot operations.
//! Run from a trusted rescue system, with the old system quiescent.
use ring::digest::{Context, SHA256};
use std::{
    fs::{self, DirBuilder, File},
    io::{self, Read},
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, FileTypeExt, MetadataExt},
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
type Result<T> = io::Result<T>;
const HOME: &str = "home/user";
const SHADOW: &str = "etc/shadow";
const PARTS: &[&str] = &[
    HOME,
    "etc/NetworkManager/system-connections",
    "var/lib/bluetooth",
    "etc/ssh/ssh_host_ed25519_key",
    "etc/ssh/ssh_host_ed25519_key.pub",
    "etc/ssh/ssh_host_rsa_key",
    "etc/ssh/ssh_host_rsa_key.pub",
    "etc/ssh/ssh_host_ecdsa_key",
    "etc/ssh/ssh_host_ecdsa_key.pub",
];
fn check(ok: bool, reason: &'static str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::other(reason))
    }
}
fn private(path: &Path) -> Result<()> {
    DirBuilder::new().mode(0o700).create(path)
}
fn root(path: &Path) -> Result<PathBuf> {
    let p = path.canonicalize()?;
    let metadata = p.metadata()?;
    let live = fs::metadata("/")?;
    check(
        metadata.is_dir() && (metadata.dev(), metadata.ino()) != (live.dev(), live.ino()),
        "expected offline directory",
    )?;
    Ok(p)
}
// Only follow links *inside* opaque user trees as link data. Never follow them
// when resolving a privileged destination or looking up account information.
fn path_at(base: &Path, name: &str) -> Result<PathBuf> {
    let mut p = base.to_owned();
    for part in name.split('/') {
        p.push(part);
        match p.symlink_metadata() {
            Ok(m) => check(!m.is_symlink(), "unsafe path component")?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => break,
            Err(e) => return Err(e),
        }
    }
    Ok(base.join(name))
}
fn digest(path: &Path) -> Result<Vec<u8>> {
    fn tree(p: &Path, hash: &mut Context, dev: u64) -> Result<()> {
        let m = p.symlink_metadata()?;
        check(m.dev() == dev, "unexpected mount in data tree")?;
        for value in [m.mode(), m.uid(), m.gid()] {
            hash.update(&value.to_le_bytes());
        }
        if m.is_dir() {
            let mut children = fs::read_dir(p)?.collect::<Result<Vec<_>>>()?;
            children.sort_by_key(|e| e.file_name());
            for entry in children {
                if entry.file_type()?.is_socket() {
                    continue;
                }
                hash.update(entry.file_name().as_bytes());
                hash.update(&[0]);
                tree(&entry.path(), hash, dev)?;
            }
            hash.update(&[0]);
        } else if m.is_symlink() {
            hash.update(fs::read_link(p)?.as_os_str().as_bytes());
            hash.update(&[0]);
        } else {
            check(m.is_file(), "unsupported special file")?;
            hash.update(&m.len().to_le_bytes());
            let mut f = File::open(p)?;
            let mut buf = [0; 65536];
            loop {
                let n = f.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                hash.update(&buf[..n]);
            }
        }
        Ok(())
    }
    let mut h = Context::new(&SHA256);
    tree(path, &mut h, path.symlink_metadata()?.dev())?;
    Ok(h.finish().as_ref().to_vec())
}
fn copy(from: &Path, to: &Path) -> Result<()> {
    check(!to.try_exists()?, "destination exists")?;
    let expected = digest(from)?;
    fs::create_dir_all(to.parent().unwrap())?;
    let ok = Command::new("/bin/cp")
        .arg("-a")
        .arg(from)
        .arg(to)
        .stderr(Stdio::null())
        .status()?
        .success();
    check(ok && digest(to)? == expected, "copy verification failed")
}
fn account(data: &str) -> Result<&str> {
    let mut lines = data.lines().filter(|line| line.starts_with("user:"));
    let row = lines
        .next()
        .ok_or_else(|| io::Error::other("missing user"))?;
    check(lines.next().is_none(), "ambiguous user")?;
    Ok(row)
}
fn identity(base: &Path) -> Result<String> {
    let passwd = fs::read_to_string(path_at(base, "etc/passwd")?)?;
    let fields: Vec<_> = account(&passwd)?.split(':').collect();
    check(
        fields.len() == 7
            && fields[5] == "/home/user"
            && fields[2] == "10000"
            && fields[3] == "10000",
        "unexpected UID, GID or home",
    )?;
    let shadow = fs::read_to_string(path_at(base, SHADOW)?)?;
    let user = account(&shadow)?;
    check(user.split(':').count() == 9, "invalid account data")?;
    Ok(user.to_owned())
}
fn validate(base: &Path) -> Result<()> {
    let home = path_at(base, HOME)?;
    check(
        home.is_dir() && home.metadata()?.uid() == 10000,
        "wrong home owner",
    )?;
    let cfg = path_at(&home, ".config/clover/voice.json")?;
    if !cfg.try_exists()? {
        return Ok(());
    }
    let meta = cfg.metadata()?;
    check(
        meta.uid() == 10000 && meta.mode() & 0o077 == 0,
        "unsafe voice metadata",
    )?;
    let v: serde_json::Value = serde_json::from_slice(&fs::read(cfg)?)?;
    let mut dirs = std::collections::BTreeSet::new();
    for id in ["azure", "openai", "xfyun"] {
        check(
            v[id].get("key").is_none() && v[id].get("secret").is_none(),
            "legacy plaintext credentials",
        )?;
        if v[id]["persistent"] == true {
            dirs.insert(if v[id]["vault"] == true && v[id]["auto"] == true {
                let file = path_at(&home, ".local/state/clover-voice/unlock")?;
                let m = file.metadata()?;
                check(
                    m.is_file()
                        && m.uid() == 10000
                        && m.nlink() == 1
                        && m.mode() & 0o077 == 0
                        && m.len() == 64
                        && fs::read(file)?.iter().all(u8::is_ascii_hexdigit),
                    "invalid voice unlock file",
                )?;
                ".local/share/clover/voice-auto-keyring/keyrings"
            } else if v[id]["vault"] == true {
                ".local/share/clover/voice-keyring/keyrings"
            } else {
                ".local/share/keyrings"
            });
        }
    }
    for keyrings in dirs {
        let dir = path_at(&home, keyrings)?;
        let m = dir.metadata()?;
        check(
            m.uid() == 10000 && m.mode() & 0o077 == 0,
            "unsafe keyring directory",
        )?;
        let mut found = false;
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let m = entry.metadata()?;
            check(
                m.is_file() && m.uid() == 10000 && m.mode() & 0o077 == 0,
                "unsafe keyring file",
            )?;
            found |= entry.path().extension().is_some_and(|s| s == "keyring") && m.len() > 0;
        }
        check(found, "missing persistent keyring")?;
    }
    Ok(())
}
fn save(old: &Path, dest: &Path) -> Result<()> {
    let source = root(old)?;
    let account = identity(&source)?;
    validate(&source)?;
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()?;
    check(
        !parent.starts_with(&source),
        "snapshot must be outside source",
    )?;
    private(dest)?;
    let payload = dest.join("data");
    private(&payload)?;
    for name in PARTS {
        let from = path_at(&source, name)?;
        if from.try_exists()? {
            copy(&from, &payload.join(name))?;
        }
    }
    fs::write(payload.join("account"), account)?;
    validate(&payload)?;
    let sum = digest(&payload)?;
    unsafe { libc::sync() };
    fs::write(dest.join("v1.sha256"), sum)?;
    File::open(dest.join("v1.sha256"))?.sync_all()?;
    File::open(dest)?.sync_all()
}
fn verify(snapshot: &Path) -> Result<PathBuf> {
    let dir = root(snapshot)?;
    let m = dir.metadata()?;
    check(
        m.uid() == unsafe { libc::geteuid() } && m.mode() & 0o077 == 0,
        "untrusted snapshot owner or permissions",
    )?;
    let payload = path_at(&dir, "data")?;
    check(
        digest(&payload)? == fs::read(path_at(&dir, "v1.sha256")?)?,
        "incomplete or damaged snapshot",
    )?;
    validate(&payload)?;
    Ok(payload)
}
// The image builder seals the untouched destination. Refuse an existing
// installation even when its account is locked and it contains no browser.
const SEAL: &str = "etc/clover-factory.sha256";
fn factory(base: &Path) -> Result<Vec<u8>> {
    let mut hash = Context::new(&SHA256);
    for name in PARTS.iter().copied().chain([SHADOW]) {
        let path = path_at(base, name)?;
        hash.update(name.as_bytes());
        if path.try_exists()? {
            hash.update(&digest(&path)?);
        }
    }
    Ok(hash.finish().as_ref().to_vec())
}
fn seal(base: &Path) -> Result<()> {
    use io::Write;
    let hash = factory(base)?;
    File::create_new(path_at(base, SEAL)?)?.write_all(&hash)
}
fn restore(snapshot: &Path, dest: &Path, fail_after: Option<usize>) -> Result<()> {
    let data = verify(snapshot)?;
    let target = root(dest)?;
    check(
        !data.starts_with(&target) && !target.starts_with(snapshot.canonicalize()?),
        "overlapping paths",
    )?;
    check(
        fs::read(path_at(&target, SEAL)?)? == factory(&target)?,
        "destination differs from fresh image",
    )?;
    let old = identity(&target)?;
    check(
        old.starts_with("user:!") || old.starts_with("user:*"),
        "target account must be locked",
    )?;
    let home = path_at(&target, HOME)?;
    for path in [
        ".mozilla",
        ".config/mozilla",
        ".config/clover/voice.json",
        ".local/share/keyrings",
        ".ssh/authorized_keys",
    ] {
        check(
            !path_at(&home, path)?.try_exists()?,
            "target already personalized",
        )?;
    }
    let stage = target.join(".clover-migration");
    private(&stage)?;
    let new = stage.join("incoming");
    let previous = stage.join("original");
    private(&new)?;
    private(&previous)?;
    let mut names = Vec::new();
    for &name in PARTS {
        let src = path_at(&data, name)?;
        if src.try_exists()? {
            let to = path_at(&target, name)?;
            check(to.parent().unwrap().is_dir(), "missing system parent")?;
            copy(&src, &new.join(name))?;
            names.push(name);
        }
    }
    let user = fs::read_to_string(path_at(&data, "account")?)?;
    check(
        user.starts_with("user:") && !user.contains(['\n', '\r']) && user.split(':').count() == 9,
        "invalid account",
    )?;
    let shadow = target.join(SHADOW);
    let merged = fs::read_to_string(&shadow)?
        .lines()
        .map(|line| if line == old { user.as_str() } else { line })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    copy(&shadow, &new.join(SHADOW))?;
    fs::write(new.join(SHADOW), merged)?;
    names.push(SHADOW);
    validate(&new)?;
    let mut moved = Vec::new();
    let result: Result<()> = (|| {
        for name in names {
            let live = target.join(name);
            let backup = previous.join(name);
            let src = new.join(name);
            let expected = digest(&src)?;
            fs::create_dir_all(backup.parent().unwrap())?;
            if live.try_exists()? {
                fs::rename(&live, &backup)?;
            }
            moved.push(name);
            fs::rename(&src, &live)?;
            check(
                fail_after != Some(moved.len()) && digest(&live)? == expected,
                "commit verification failed",
            )?;
        }
        validate(&target)?;
        check(identity(&target)? == user, "account verification failed")?;
        unsafe { libc::sync() };
        Ok(())
    })();
    if result.is_err() {
        for name in moved.into_iter().rev() {
            let live = target.join(name);
            let backup = previous.join(name);
            if live.try_exists()? {
                fs::rename(&live, new.join(name))?;
            }
            if backup.try_exists()? {
                fs::rename(&backup, live)?;
            }
        }
    }
    fs::remove_dir_all(stage)?;
    result?;
    fs::remove_file(target.join(SEAL))
}
fn run() -> Result<()> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if args == [Path::new("--verify")] {
        return Ok(());
    }
    check(unsafe { libc::geteuid() } == 0, "requires offline root")?;
    unsafe {
        libc::umask(0o077);
    }
    match args.split_first().map(|(verb,rest)|(verb.to_str().unwrap_or(""),rest)) {
        Some(("--seal-image",[]))=>seal(Path::new("/")),
        Some(("save",[old,snapshot]))=>save(old,snapshot),
        Some(("verify",[snapshot]))=>verify(snapshot).map(|_|()),
        Some(("restore",[snapshot,new]))=>restore(snapshot,new,None),
        Some(("upgrade",[old,snapshot,new]))=>{save(old,snapshot)?;restore(snapshot,new,None)},
        _=>Err(io::Error::other("usage: clover-data save OLD SNAP | verify SNAP | restore SNAP NEW | upgrade OLD SNAP NEW"))
    }
}
fn main() {
    if let Err(e) = run() {
        eprintln!("clover-data: {e}");
        std::process::exit(1)
    }
    println!("clover-data OK");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    #[test]
    fn refuses_live_or_ambiguous_users() {
        assert!(root(Path::new("/")).is_err());
        assert!(account("user:a\nuser:b").is_err());
        assert_eq!(account("service:x\nuser:y").unwrap(), "user:y");
    }
    #[test]
    fn handoff_and_failure_rollback() -> Result<()> {
        if unsafe { libc::geteuid() } != 0 {
            return Ok(());
        }
        let base = std::env::temp_dir().join(format!("clover-data-test-{}", std::process::id()));
        private(&base)?;
        let source = base.join("old");
        let dest = base.join("new");
        let snapshot = base.join("snapshot");
        for dir in [&source, &dest] {
            fs::create_dir_all(dir.join("etc"))?;
            fs::create_dir_all(dir.join(HOME))?;
            std::os::unix::fs::chown(dir.join(HOME), Some(10000), Some(10000))?;
            fs::write(
                dir.join("etc/passwd"),
                "user:x:10000:10000::/home/user:/bin/ash\n",
            )?;
        }
        fs::write(source.join(SHADOW), "user:sample:1:0:99999:7:::\n")?;
        fs::write(
            dest.join(SHADOW),
            "daemon:!:1:0:99999:7:::\nuser:!:1:0:99999:7:::\n",
        )?;
        let home = source.join(HOME);
        let cfg = home.join(".config/clover/voice.json");
        let key = home.join(".local/state/clover-voice/unlock");
        let ring = home.join(".local/share/clover/voice-auto-keyring/keyrings/login.keyring");
        for (p, data) in [
            (
                &cfg,
                r#"{"xfyun":{"record":"fixture","persistent":true,"vault":true,"auto":true}}"#,
            ),
            (&ring, "synthetic vault"),
            (&key, &"a".repeat(64)),
        ] {
            let dir = p.parent().unwrap();
            fs::create_dir_all(dir)?;
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
            fs::write(p, data)?;
            fs::set_permissions(p, fs::Permissions::from_mode(0o600))?;
            for owner in [dir, p.as_path()] {
                std::os::unix::fs::chown(owner, Some(10000), Some(10000))?;
            }
        }
        validate(&source)?;
        fs::set_permissions(&key, fs::Permissions::from_mode(0o644))?;
        assert!(validate(&source).is_err());
        fs::set_permissions(&key, fs::Permissions::from_mode(0o600))?;
        fs::write(source.join(HOME).join("document"), "old data")?;
        std::os::unix::fs::symlink("document", source.join(HOME).join("link"))?;
        seal(&dest)?;
        let pristine = digest(&dest)?;
        save(&source, &snapshot)?;
        assert!(restore(&snapshot, &dest, Some(2)).is_err());
        assert_eq!(pristine, digest(&dest)?);
        fs::write(dest.join(HOME).join("document"), "new data")?;
        assert!(restore(&snapshot, &dest, None).is_err());
        fs::remove_file(dest.join(HOME).join("document"))?;
        restore(&snapshot, &dest, None)?;
        assert_eq!(
            fs::read_to_string(dest.join(HOME).join("link"))?,
            "old data"
        );
        assert!(fs::read_to_string(dest.join(SHADOW))?.starts_with("daemon:!"));
        assert_eq!(identity(&dest)?, identity(&source)?);
        validate(&dest)?;
        assert!(restore(&snapshot, &dest, None).is_err());
        fs::write(snapshot.join("data/account"), "damaged")?;
        assert!(verify(&snapshot).is_err());
        fs::remove_dir_all(base)
    }
}
