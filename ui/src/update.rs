//! Clover updater. Keep desktop-only consent separate from a system transaction.
mod ota;
use ring::digest::{digest, SHA256};
use serde_json::Value;
use std::{
    env, fs,
    io::{Read, Write},
    os::unix::fs::{symlink, OpenOptionsExt, PermissionsExt},
    path::Path,
    process::Command,
};
const ROOT: &str = "/usr/local/lib/clover";
const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));
const REPO: &str = "GaryChangCN/clover-nura-pc";
const ASSET: &str = "cloverlte-system-v1.bin";
const PARTS: [&str; 7] = [
    "clover-ui",
    "clover-rotate",
    "clover-wallpaper",
    "clover-lte",
    "clover-bt-unblock",
    "clover-data",
    "clover-update",
];
const LIMIT: usize = 80 << 20;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn version(s: &str) -> Result<[u32; 3]> {
    let v: Vec<u32> = s
        .strip_prefix('v')
        .ok_or("tag")?
        .split('.')
        .map(str::parse)
        .collect::<std::result::Result<_, _>>()?;
    if v.len() != 3 || format!("v{}.{}.{}", v[0], v[1], v[2]) != s {
        return Err("version".into());
    }
    Ok([v[0], v[1], v[2]])
}
#[derive(Debug)]
struct Asset {
    tag: String,
    sha: String,
    size: usize,
    full: bool,
    id: Option<u64>,
}
fn release(bytes: &[u8]) -> Result<Asset> {
    let data: Value = serde_json::from_slice(bytes)?;
    if data["draft"] != false || data["prerelease"] != false {
        return Err("not stable".into());
    }
    let tag = data["tag_name"].as_str().ok_or("tag")?.to_owned();
    version(&tag)?;
    let list = data["assets"].as_array().ok_or("assets")?;
    let full = list.iter().any(|a| a["name"] == ota::NAME);
    let name = if full { ota::NAME } else { ASSET };
    let mut assets = list.iter().filter(|a| a["name"] == name);
    let mut out = Asset {
        tag,
        sha: String::new(),
        size: 0,
        full,
        id: None,
    };
    if let Some(a) = assets.next() {
        let sha = a["digest"]
            .as_str()
            .and_then(|v| v.strip_prefix("sha256:"))
            .ok_or("digest")?;
        let size = usize::try_from(a["size"].as_u64().ok_or("size")?)?;
        if assets.next().is_some()
            || a["state"] != "uploaded"
            || !(1..=LIMIT).contains(&size)
            || sha.len() != 64
            || !sha.bytes().all(|c| c.is_ascii_hexdigit())
        {
            return Err("invalid release".into());
        }
        out.id = a["id"].as_u64();
        out.sha = sha.into();
        out.size = size;
    }
    Ok(out)
}
fn get(url: &str, limit: usize) -> Result<Vec<u8>> {
    // Do not inherit curlrc, proxy overrides or alternate trust roots from callers.
    let out = Command::new("/usr/bin/curl")
        .env_clear()
        .args([
            "-q",
            "-fsSL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "4",
            "--connect-timeout",
            "12",
            "--max-time",
            "30",
            "--retry",
            "2",
            "--retry-all-errors",
            "--retry-max-time",
            "45",
            "--max-filesize",
            &limit.to_string(),
            "-A",
            "Clover-Nura-PC",
            url,
        ])
        .output()?;
    if !out.status.success() || out.stdout.len() > limit {
        return Err("download".into());
    }
    Ok(out.stdout)
}
fn latest() -> Result<Asset> {
    release(&get(
        &format!("https://api.github.com/repos/{REPO}/releases/latest"),
        1 << 20,
    )?)
}
fn hash(bytes: &[u8]) -> String {
    digest(&SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn pack(dir: &Path) -> Result<()> {
    let mut data = format!("CLOVER-LTE-1 {VERSION}\n").into_bytes();
    for name in PARTS {
        let file = fs::read(dir.join(name))?;
        data.extend_from_slice(&u32::try_from(file.len())?.to_le_bytes());
        data.extend(file);
    }
    unpack(&data, VERSION)?;
    fs::write(dir.join(ASSET), data)?;
    Ok(())
}
fn unpack<'a>(data: &'a [u8], tag: &str) -> Result<Vec<&'a [u8]>> {
    version(tag)?;
    if data.len() > LIMIT {
        return Err("oversize".into());
    }
    let mut rest = data
        .strip_prefix(format!("CLOVER-LTE-1 {tag}\n").as_bytes())
        .ok_or("header")?;
    let mut parts = Vec::new();
    for _ in PARTS {
        let mut count = [0; 4];
        rest.read_exact(&mut count)?;
        let size = u32::from_le_bytes(count) as usize;
        let bytes = rest.get(..size).ok_or("truncated")?;
        if !bytes.starts_with(b"\x7fELF\x02\x01") || bytes.get(18..20) != Some(&[183, 0]) {
            return Err("not arm64".into());
        }
        parts.push(bytes);
        rest = &rest[size..];
    }
    if !rest.is_empty() {
        return Err("unexpected data".into());
    }
    Ok(parts)
}
fn slots(root: &Path) -> Result<(&'static str, &'static str)> {
    match fs::read_link(root.join("current"))?.to_str() {
        Some("slot-a") => Ok(("slot-a", "slot-b")),
        Some("slot-b") => Ok(("slot-b", "slot-a")),
        _ => Err("slot".into()),
    }
}
fn installed(root: &Path) -> Result<String> {
    let tag = fs::read_to_string(root.join("current/version"))?;
    version(tag.trim())?;
    Ok(tag.trim().into())
}
fn previous(root: &Path) -> Result<String> {
    let (_, other) = slots(root)?;
    let dir = root.join(other);
    if !dir.symlink_metadata()?.is_dir() {
        return Err("slot".into());
    }
    let old = fs::read_to_string(dir.join("version"))?;
    let current = installed(root)?;
    if root.join("current/ota-from").try_exists()? {
        if fs::read_to_string(root.join("current/ota-from"))? != old.trim()
            || version(old.trim())? > version(&current)?
        {
            return Err("invalid prior slot".into());
        }
    } else if version(old.trim())? >= version(&current)? {
        return Err("not older".into());
    }
    Ok(old.trim().into())
}
fn write_file(path: &Path, bytes: &[u8], mode: u32) -> Result<()> {
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(path)?;
    f.write_all(bytes)?;
    f.set_permissions(fs::Permissions::from_mode(mode))?;
    f.sync_all()?;
    Ok(())
}
fn switch(root: &Path, slot: &str) -> Result<()> {
    let temp = root.join("current.new");
    if temp.is_symlink() {
        fs::remove_file(&temp)?;
    }
    symlink(slot, &temp)?;
    fs::rename(temp, root.join("current"))?;
    fs::File::open(root)?.sync_all()?;
    Ok(())
}
fn verify(dir: &Path) -> Result<()> {
    for name in PARTS {
        let exe = dir.join(name);
        if !exe.symlink_metadata()?.is_file() {
            return Err("invalid program".into());
        }
        let output = Command::new(exe).env_clear().arg("--verify").output()?;
        if !output.status.success() {
            return Err("incompatible runtime".into());
        }
        if name == "clover-update"
            && std::str::from_utf8(&output.stdout)?.trim()
                != fs::read_to_string(dir.join("version"))?.trim()
        {
            return Err("inconsistent version".into());
        }
    }
    Ok(())
}
fn install(
    root: &Path,
    asset: &Asset,
    bytes: &[u8],
    validate: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    if asset.size != bytes.len()
        || hash(bytes) != asset.sha
        || version(&asset.tag)? <= version(&installed(root)?)?
    {
        return Err("release mismatch".into());
    }
    let files = unpack(bytes, &asset.tag)?;
    let (_, other) = slots(root)?;
    let stage = root.join("incoming");
    if stage.try_exists()? {
        fs::remove_dir_all(&stage)?;
    }
    fs::create_dir(&stage)?;
    fs::set_permissions(&stage, fs::Permissions::from_mode(0o755))?;
    let result = (|| {
        for (name, bytes) in PARTS.into_iter().zip(files) {
            write_file(&stage.join(name), bytes, 0o755)?;
        }
        write_file(&stage.join("version"), asset.tag.as_bytes(), 0o644)?;
        validate(&stage)?;
        fs::File::open(&stage)?.sync_all()?;
        let dest = root.join(other);
        if dest.try_exists()? {
            fs::remove_dir_all(&dest)?;
        }
        fs::rename(&stage, dest)?;
        fs::File::open(root)?.sync_all()?;
        switch(root, other)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(stage);
    }
    result
}
fn admin(root: &Path, args: &[String]) -> Result<()> {
    if unsafe { libc::geteuid() } != 0 || !cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        return Err("permission".into());
    }
    if env::var_os("CLOVER_OTA_INHIBITED").is_none()
        && args.first().is_some_and(|op| {
            matches!(
                op.as_str(),
                "install-system" | "rollback" | "test-candidate"
            )
        })
    {
        let status = Command::new("/usr/sbin/elogind-inhibit")
            .env_clear()
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .env("CLOVER_OTA_INHIBITED", "1")
            .args([
                "--what=sleep:shutdown",
                "--mode=block",
                "--who=Clover",
                "--why=System update",
            ])
            .arg(env::current_exe()?)
            .args(args)
            .status()?;
        if !status.success() {
            return Err("protected update".into());
        }
        return Ok(());
    }
    let lock = fs::File::open(root)?;
    lock.try_lock()?;
    if matches!(args, [op] if op == "recover") {
        return ota::recover(root);
    }
    if root.join("ota-pending").try_exists()? {
        return Err("reboot required".into());
    }
    // A root-staged Actions build can exercise the same transaction before
    // publication. Never accept a candidate from the desktop or an arbitrary URL.
    if let [op, sha] = args {
        if op == "test-candidate" {
            return ota::candidate(root, sha);
        }
    }
    if installed(root)? != VERSION
        || env::current_exe()?.canonicalize()?
            != root.join("current/clover-update").canonicalize()?
    {
        return Err("stale updater".into());
    }
    match args {
        [op, tag] if op == "rollback" && previous(root)? == *tag => {
            let (_, other) = slots(root)?;
            verify(&root.join(other))?;
            if root.join("current/ota-from").try_exists()? {
                return ota::rollback(root);
            }
            switch(root, other)
        }
        [op, tag, sha] if op == "install" || op == "install-system" => {
            // Resolve and pin again after polkit, including the digest shown to the UI.
            let a = latest()?;
            if a.size == 0
                || a.tag != *tag
                || a.sha != *sha
                || a.full != (op == "install-system")
                || !available(root, &a)?
            {
                return Err("release changed".into());
            }
            let data = ota::download(root, &a)?;
            let _ = writeln!(std::io::stdout(), "verified");
            if a.full {
                ota::upgrade(root, &a, &data)
            } else {
                install(root, &a, &data, verify)
            }
        }
        _ => Err("invalid request".into()),
    }
}
fn available(root: &Path, a: &Asset) -> Result<bool> {
    let v = version(&a.tag)?;
    Ok(v > version(VERSION)?
        || (a.full && a.tag == VERSION && !root.join("current/ota-abi").try_exists()?))
}
fn run() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let root = Path::new(ROOT);
    match args.as_slice() {
        [op] if op == "--verify" => {
            println!("{VERSION}");
        }
        [op, path] if op == "pack-ota" => ota::pack(Path::new(path), VERSION)?,
        [op, path] if op == "pack" => pack(Path::new(path))?,
        [op] if op == "previous" => println!("{}", previous(root)?),
        [op] if op == "check" => {
            let a = latest()?;
            if !available(root, &a)? {
                println!("current {}", a.tag)
            } else if a.size == 0 {
                println!("manual {}", a.tag)
            } else {
                println!(
                    "{} {} {} {}",
                    if a.full { "system" } else { "ready" },
                    a.tag,
                    a.sha,
                    a.size
                )
            }
        }
        _ => admin(root, &args)?,
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("Clover update: {e}");
        std::process::exit(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn official_stable_only() {
        assert!(version("v0.10.1").unwrap() > version("v0.9.9").unwrap());
        for s in ["v1.2", "v1.2.3-rc.1", "v01.2.3", "../v1.2.3", "1.2.3"] {
            assert!(version(s).is_err());
        }
        let mut metadata =
            json!({"draft":false,"prerelease":false,"tag_name":"v1.2.3","assets":[]});
        let parse = |x: &Value| release(x.to_string().as_bytes());
        assert_eq!(parse(&metadata).unwrap().size, 0);
        let item = json!({"state":"uploaded","name":ASSET,"digest":format!("sha256:{}","a".repeat(64)),"size":37});
        metadata["assets"] = json!([item]);
        assert_eq!(parse(&metadata).unwrap().size, 37);
        let mut full = item.clone();
        full["name"] = json!(ota::NAME);
        metadata["assets"] = json!([item, full]);
        assert!(parse(&metadata).unwrap().full);
        metadata["assets"][1]["digest"] = json!(null);
        assert!(parse(&metadata).is_err());
        metadata["prerelease"] = json!(true);
        assert!(parse(&metadata).is_err());
        metadata["prerelease"] = json!(false);
        metadata["assets"] = json!([item, item]);
        assert!(parse(&metadata).is_err());
        metadata["assets"] = json!([item]);
        metadata["assets"][0]["digest"] = json!(null);
        assert!(parse(&metadata).is_err());
    }
    #[test]
    fn release_transaction() {
        let root = env::temp_dir().join(format!(
            "clover-upgrade-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let guard = fs::File::open(&root).unwrap();
        guard.try_lock().unwrap();
        assert!(fs::File::open(&root).unwrap().try_lock().is_err());
        let first = root.join("slot-a");
        fs::create_dir(&first).unwrap();
        fs::write(first.join("version"), "v0.1.0").unwrap();
        fs::write(root.join("private"), "untouched").unwrap();
        switch(&root, "slot-a").unwrap();
        let src = root.join("build");
        fs::create_dir(&src).unwrap();
        for name in PARTS {
            let mut data = vec![0; 32];
            data[..6].copy_from_slice(b"\x7fELF\x02\x01");
            data[18] = 183;
            data.extend(name.as_bytes());
            fs::write(src.join(name), data).unwrap();
        }
        let from = env::var_os("CLOVER_TEST_BINS")
            .map(std::path::PathBuf::from)
            .unwrap_or(src);
        pack(&from).unwrap();
        let data = fs::read(from.join(ASSET)).unwrap();
        let asset = Asset {
            tag: VERSION.to_owned(),
            sha: hash(&data),
            size: data.len(),
            full: false,
            id: None,
        };
        assert!(unpack(&data[..data.len() - 1], VERSION).is_err());
        assert!(unpack(&data, "v1.2.3").is_err());
        let mut bad = data.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(install(&root, &asset, &bad, |_| panic!()).is_err());
        assert!(install(&root, &asset, &data, |_| Err("failure".into())).is_err());
        assert_eq!(installed(&root).unwrap(), "v0.1.0");
        assert!(!root.join("incoming").exists());
        install(&root, &asset, &data, |stage| {
            if cfg!(all(target_arch = "aarch64", target_os = "linux"))
                && env::var_os("CLOVER_TEST_BINS").is_some()
            {
                verify(stage)?;
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(installed(&root).unwrap(), VERSION);
        assert_eq!(previous(&root).unwrap(), "v0.1.0");
        for name in PARTS {
            assert_eq!(
                fs::read(root.join("current").join(name)).unwrap(),
                fs::read(from.join(name)).unwrap()
            );
        }
        assert!(install(&root, &asset, &data, |_| panic!()).is_err());
        switch(&root, slots(&root).unwrap().1).unwrap();
        assert_eq!(installed(&root).unwrap(), "v0.1.0");
        assert!(previous(&root).is_err());
        assert_eq!(fs::read(root.join("private")).unwrap(), b"untouched");
        fs::remove_dir_all(root).unwrap();
    }
}
